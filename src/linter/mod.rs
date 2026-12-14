// SPDX-License-Identifier: MPL-2.0
/* This Source Code Form is subject to the terms of the Mozilla Public
License, v. 2.0. If a copy of the MPL was not distributed with this
file, You can obtain one at https://mozilla.org/MPL/2.0/. */


pub mod analyzer;
pub mod flow;
pub mod line_index;
pub mod modules;

use std::fmt;
use std::path::{Path, PathBuf};

use oxc_allocator::Allocator;
use oxc_diagnostics::Error as Diagnostic;
use oxc_parser::Parser;
use oxc_span::SourceType;

use crate::report::UncaughtExceptionReport;
use analyzer::UNKNOWN_ERROR;
use flow::Binding;
use line_index::LineIndex;

#[derive(Debug)]
pub enum LintError {
    Io(std::io::Error),
    UnsupportedExtension(PathBuf),
    Parse(Vec<Diagnostic>),
}

impl fmt::Display for LintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "io error: {error}"),
            Self::UnsupportedExtension(path) => {
                write!(f, "cannot infer language of `{}`", path.display())
            }
            Self::Parse(diagnostics) => {
                write!(f, "failed to parse ({})", diagnostics.len())
            }
        }
    }
}

impl std::error::Error for LintError {}

pub fn lint_str(
    source: &str,
    source_type: SourceType,
    absolute_path: PathBuf,
    relative_path: PathBuf,
) -> Result<Vec<UncaughtExceptionReport>, LintError> {
    {
        let allocator = Allocator::default();
        let ret = Parser::new(&allocator, source, source_type.clone()).parse();
        if !ret.errors.is_empty() {
            return Err(LintError::Parse(ret.errors));
        }
    }

    let module_set = modules::load(source, source_type, absolute_path, relative_path);
    Ok(run_lint(&module_set))
}

pub fn lint_path(path: &Path) -> Result<Vec<UncaughtExceptionReport>, LintError> {
    let absolute_path = std::fs::canonicalize(path).map_err(LintError::Io)?;
    let relative_path = std::env::current_dir()
        .ok()
        .and_then(|cwd| absolute_path.strip_prefix(&cwd).map(Path::to_path_buf).ok())
        .unwrap_or_else(|| absolute_path.clone());

    let source = std::fs::read_to_string(&absolute_path).map_err(LintError::Io)?;
    let source_type = SourceType::from_path(&absolute_path)
        .map_err(|_| LintError::UnsupportedExtension(absolute_path.clone()))?;

    lint_str(&source, source_type, absolute_path, relative_path)
}

pub fn lint_path_as(
    path: &Path,
    language: Language,
) -> Result<Vec<UncaughtExceptionReport>, LintError> {
    let absolute_path = std::fs::canonicalize(path).map_err(LintError::Io)?;
    let relative_path = std::env::current_dir()
        .ok()
        .and_then(|cwd| absolute_path.strip_prefix(&cwd).map(Path::to_path_buf).ok())
        .unwrap_or_else(|| absolute_path.clone());

    let source = std::fs::read_to_string(&absolute_path).map_err(LintError::Io)?;
    let source_type = match language {
        Language::TypeScript => SourceType::default().with_typescript(true),
        Language::JavaScript => SourceType::default().with_typescript(false),
    };

    lint_str(&source, source_type, absolute_path, relative_path)
}

#[derive(Default)]
pub struct LintRun {
    pub reports: Vec<UncaughtExceptionReport>,
    pub failures: Vec<(PathBuf, LintError)>,
}

type SeenSites = HashSet<(PathBuf, u32, u32, String)>;

pub fn lint_inputs(paths: &[PathBuf], language: Option<Language>) -> LintRun {
    let mut run = LintRun::default();
    let mut seen = SeenSites::default();
    for path in paths {
        if path.is_dir() {
            match collect_sources(path) {
                Ok(sources) => {
                    for source in &sources {
                        lint_one(source, None, &mut seen, &mut run);
                    }
                }
                Err(error) => run.failures.push((path.clone(), LintError::Io(error))),
            }
        } else {
            lint_one(path, language, &mut seen, &mut run);
        }
    }
    run
}

fn lint_one(
    path: &Path,
    override_language: Option<Language>,
    seen: &mut SeenSites,
    run: &mut LintRun,
) {
    let result = match override_language {
        Some(language) => lint_path_as(path, language),
        None => lint_path(path),
    };
    match result {
        Ok(reports) => {
            for report in reports {
                let key =
                    (report.absolute_path.clone(), report.line, report.column, report.callee.clone());
                if seen.insert(key) {
                    run.reports.push(report);
                }
            }
        }
        Err(error) => run.failures.push((path.to_path_buf(), error)),
    }
}

pub fn is_eligible_source(path: &Path) -> bool {
    let file_name = match path.file_name().and_then(|name| name.to_str()) {
        Some(file_name) => file_name,
        None => return false,
    };
    if file_name.ends_with(".d.ts") || file_name.ends_with(".d.mts") || file_name.ends_with(".d.cts")
    {
        return false;
    }
    SourceType::from_path(path).is_ok()
}

pub fn collect_sources(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut sources = Vec::new();
    walk_sources(dir, &mut sources)?;
    sources.sort();
    Ok(sources)
}

fn walk_sources(dir: &Path, sources: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let file_name = entry.file_name();
        let skip = file_name.to_str().map_or(true, |name| name.starts_with('.'))
            || file_name == *"node_modules";
        if skip {
            continue;
        }
        let file_type = entry.file_type()?;
        let path = entry.path();
        if file_type.is_dir() {
            walk_sources(&path, sources)?;
        } else if file_type.is_file() && is_eligible_source(&path) {
            sources.push(path);
        }
    }
    Ok(())
}

fn run_lint(module_set: &modules::ModuleSet) -> Vec<UncaughtExceptionReport> {
    let analyses: Vec<analyzer::ModuleAnalysis> =
        module_set.modules.iter().map(|module| module.analysis.clone()).collect();
    let bindings: Vec<HashMap<String, Binding>> =
        module_set.modules.iter().map(|module| module.bindings.clone()).collect();
    let escaping = flow::escaping_sets(&flow::FlowInput { modules: &analyses, bindings: &bindings });

    let mut candidates: Vec<(u32, UncaughtExceptionReport)> = Vec::new();

    for (module_index, module) in module_set.modules.iter().enumerate() {
        if !module.owned {
            continue;
        }
        let line_index = LineIndex::new(&module.source);
        for site in &module.analysis.call_sites {
            if site.silenced {
                continue;
            }
            let mut enclosing = site.enclosing.clone();
            if let Some(promise_index) = site.executor_of {
                let promise = &module.analysis.promises[promise_index];
                if promise.handled || promise.awaited {
                    continue;
                }
                enclosing = promise.enclosing.clone();
            }
            let uncaught_errors = match &site.awaited_node {
                Some(node) => escaping
                    .get(&flow::FlowNode::Function(module_index, node.clone()))
                    .cloned()
                    .unwrap_or_default(),
                None => match module.bindings.get(&site.callee) {
                    Some(Binding::Internal(node)) => {
                        escaping.get(node).cloned().unwrap_or_default()
                    }
                    Some(Binding::External) => vec![String::from(UNKNOWN_ERROR)],
                    None => continue,
                },
            };
            if uncaught_errors.is_empty() {
                continue;
            }
            let (line, column) = line_index.line_column(site.span.start);
            candidates.push((
                site.span.start,
                UncaughtExceptionReport {
                    line,
                    column,
                    relative_path: module.relative_path.clone(),
                    absolute_path: module.absolute_path.clone(),
                    language: module.language,
                    uncaught_errors,
                    enclosing_function: enclosing,
                    callee: site.callee.clone(),
                },
            ));
        }

        // Promises whose executor can reject without a rejection handler or
        // an awaiting consumer.
        for promise in &module.analysis.promises {
            if promise.handled || promise.awaited {
                continue;
            }
            let node = flow::FlowNode::Function(module_index, promise.node.clone());
            let uncaught_errors = escaping.get(&node).cloned().unwrap_or_default();
            if uncaught_errors.is_empty() {
                continue;
            }
            let (line, column) = line_index.line_column(promise.span.start);
            candidates.push((
                promise.span.start,
                UncaughtExceptionReport {
                    line,
                    column,
                    relative_path: module.relative_path.clone(),
                    absolute_path: module.absolute_path.clone(),
                    language: module.language,
                    uncaught_errors,
                    enclosing_function: promise.enclosing.clone(),
                    callee: String::from("Promise"),
                },
            ));
        }
    }

    candidates.sort_by_key(|(start, _)| *start);
    candidates.into_iter().map(|(_, report)| report).collect()
}

use crate::language::Language;
use std::collections::{HashMap, HashSet};

#[cfg(test)]
mod tests {
    use super::lint_str;
    use crate::language::Language;
    use crate::report::UncaughtExceptionReport;
    use oxc_span::SourceType;
    use std::path::{Path, PathBuf};

    fn lint_js(source: &str) -> Vec<UncaughtExceptionReport> {
        let source_type = SourceType::from_path("fixture.js").unwrap();
        lint_str(
            source,
            source_type,
            PathBuf::from("/abs/fixture.js"),
            PathBuf::from("fixture.js"),
        )
        .expect("fixture parses")
    }

    #[test]
    fn bare_call_site_is_flagged() {
        let reports = lint_js("function foo() {\n\tbar();\n}\nfunction bar() {\n\tthrow new Error();\n}");
        assert_eq!(reports.len(), 1);
        let report = &reports[0];
        assert_eq!(report.callee, "bar");
        assert_eq!(report.enclosing_function.as_deref(), Some("foo"));
        assert_eq!(report.line, 2);
        assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);
    }

    #[test]
    fn nested_callers_propagate_errors() {
        let source = "\
function foo() {
\tbar();
}
function bar() {
\tbaz();
}
function baz() {
\tthrow new Error();
}";
        let reports = lint_js(source);
        assert_eq!(reports.len(), 2, "nested uncaught callers are both flagged");

        assert_eq!(reports[0].callee, "bar");
        assert_eq!(reports[0].enclosing_function.as_deref(), Some("foo"));
        assert_eq!(reports[0].line, 2);
        assert_eq!(reports[0].uncaught_errors, vec!["Error".to_string()]);

        assert_eq!(reports[1].callee, "baz");
        assert_eq!(reports[1].enclosing_function.as_deref(), Some("bar"));
        assert_eq!(reports[1].line, 5);
        assert_eq!(reports[1].uncaught_errors, vec!["Error".to_string()]);
    }

    #[test]
    fn throwing_without_callers_is_fine() {
        let reports = lint_js("function foo() {\n\tthrow new Error();\n}");
        assert!(reports.is_empty());
    }

    #[test]
    fn any_catch_silences() {
        let source = "\
function foo() {
\ttry {
\t\tbar();
\t} catch (error) {
\t\tconsole.log(error);
\t}
}
function bar() {
\tthrow new Error();
}";
        assert!(lint_js(source).is_empty());
    }

    #[test]
    fn finally_without_catch_does_not_silence() {
        let source = "\
function foo() {
\ttry {
\t\tbar();
\t} finally {
\t\tconsole.log(\"cleanup\");
\t}
}
function bar() {
\tthrow new Error();
}";
        assert_eq!(lint_js(source).len(), 1);
    }

    #[test]
    fn rethrowing_site_stays_silent_but_function_becomes_a_thrower() {
        let source = "\
function foo() {
\ttry {
\t\tbar();
\t} catch (error) {
\t\tthrow error;
\t}
}
function bar() {
\tthrow new Error();
}";
        assert!(lint_js(source).is_empty(), "rethrow inside the handler is fine");
    }

    #[test]
    fn caller_of_rethrower_must_catch() {
        let source = "\
function foo() {
\tbar();
}
function bar() {
\ttry {
\t\tbaz();
\t} catch (error) {
\t\tthrow error;
\t}
}
function baz() {
\tthrow new Error();
}";
        let reports = lint_js(source);
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].callee, "bar");
        assert_eq!(reports[0].enclosing_function.as_deref(), Some("foo"));
        assert_eq!(reports[0].line, 2);
        assert_eq!(reports[0].uncaught_errors, vec!["Error".to_string()]);
    }

    #[test]
    fn enclosing_rethrow_never_silences() {
        let source = "\
function foo() {
\tbar();
\tthrow new Error();
}
function bar() {
\tthrow new Error();
}";
        assert_eq!(lint_js(source).len(), 1);
        assert_eq!(lint_js(source)[0].callee, "bar");
    }

    #[test]
    fn throw_type_follows_constructor() {
        let source = "\
function foo() {
\tbar();
}
function bar() {
\tif (false) {
\t\tthrow new TypeError(\"nope\");
\t}
\tthrow \"a string\";
}";
        let reports = lint_js(source);
        assert_eq!(reports.len(), 1);
        let mut errors = reports[0].uncaught_errors.clone();
        errors.sort();
        assert_eq!(errors, vec!["TypeError".to_string(), "unknown".to_string()]);
    }

    #[test]
    fn duplicate_throw_types_are_reported_once() {
        let source = "\
function foo() {
\tbar();
}
function bar() {
\tthrow new Error(\"a\");
\tthrow new Error(\"b\");
}";
        let reports = lint_js(source);
        assert_eq!(reports[0].uncaught_errors, vec!["Error".to_string()]);
    }

    #[test]
    fn throws_belong_to_their_own_function() {
        // The throw inside the arrow belongs to `inner`; `bar` itself throws
        // and calls nothing, so the `bar()` call is not flagged.
        let source = "\
function foo() {
\tbar();
}
function bar() {
\tconst inner = () => {
\t\tthrow new Error();
\t};
}";
        assert!(lint_js(source).is_empty());
    }

    #[test]
    fn caught_own_throws_do_not_make_a_thrower() {
        let source = "\
function foo() {
\tbar();
}
function bar() {
\ttry {
\t\tthrow new Error();
\t} catch (error) {}
}";
        assert!(lint_js(source).is_empty());
    }

    #[test]
    fn suppression_does_not_cross_function_boundaries() {
        let source = "\
function foo() {
\ttry {
\t\tfunction bar() {
\t\t\tthrow new Error();
\t\t}
\t} catch (error) {}
\tbar();
}";
        let reports = lint_js(source);
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].callee, "bar");
        assert_eq!(reports[0].enclosing_function.as_deref(), Some("foo"));
    }

    #[test]
    fn top_level_call_is_flagged_without_enclosing_function() {
        let source = "bar();\nfunction bar() {\n\tthrow new Error();\n}";
        let reports = lint_js(source);
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].enclosing_function, None);
        assert_eq!(reports[0].line, 1);
    }

    #[test]
    fn recursive_call_cycles_terminate() {
        let source = "\
function a() {
\tb();
}
function b() {
\ta();
\tthrow new Error();
}
a();";
        let reports = lint_js(source);
        assert_eq!(reports.len(), 3);
        assert!(reports.iter().all(|report| report.uncaught_errors == vec!["Error".to_string()]));
    }

    #[test]
    fn throwing_constructor_is_flagged() {
        let source = "\
class Unconstructable {
\tconstructor() {
\t\tthrow new Error();
\t}
}

function main() {
\tnew Unconstructable();
}";
        let reports = lint_js(source);
        assert_eq!(reports.len(), 1);
        let report = &reports[0];
        assert_eq!(report.callee, "Unconstructable");
        assert_eq!(report.enclosing_function.as_deref(), Some("main"));
        assert_eq!(report.line, 8);
        assert_eq!(report.column, 2);
        assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);
    }

    #[test]
    fn promise_with_rejection_handler_is_fine() {
        let source = "\
function doError() {
\tthrow new Error();
}
function main() {
\tnew Promise(() => {
\t\tdoError();
\t}).then(
\t\t() => {},
\t\t(error) => {console.log(error);}
\t);
}";
        assert!(lint_js(source).is_empty());
    }

    #[test]
    fn promise_without_rejection_handler_is_flagged() {
        let source = "\
function doError() {
\tthrow new Error();
}
function main() {
\tnew Promise(() => {
\t\tdoError();
\t}).then(() => {});
}";
        let reports = lint_js(source);
        assert_eq!(reports.len(), 2, "the promise and its executor's call both report");

        let report = &reports[0];
        assert_eq!(report.callee, "Promise");
        assert_eq!(report.enclosing_function.as_deref(), Some("main"));
        assert_eq!(report.line, 5);
        assert_eq!(report.column, 2);
        assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);

        let report = &reports[1];
        assert_eq!(report.callee, "doError");
        assert_eq!(report.line, 6);
        assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);
    }

    #[test]
    fn catch_chain_counts_as_rejection_handler() {
        let source = "\
function doError() {
\tthrow new Error();
}
function main() {
\tnew Promise(() => {
\t\tdoError();
\t}).then(() => {}).catch((error) => {console.log(error);});
}";
        assert!(lint_js(source).is_empty());
    }

    #[test]
    fn self_caught_executor_needs_no_rejection_handler() {
        let source = "\
function doError() {
\tthrow new Error();
}
function main() {
\tnew Promise(() => {
\t\ttry {
\t\t\tdoError();
\t\t} catch (error) {
\t\t\tconsole.log(error);
\t\t}
\t}).then(() => {});
}";
        assert!(lint_js(source).is_empty());
    }

    #[test]
    fn promise_that_never_rejects_is_not_flagged() {
        let source = "function main() {\n\tnew Promise(() => {\n\t\tconsole.log(\"fine\");\n\t}).then(() => {});\n}";
        assert!(lint_js(source).is_empty());
    }

    #[test]
    fn awaited_rejection_graduates_to_a_throw() {
        let source = "\
async function main() {
\tawait new Promise(() => {
\t\tdoError();
\t});
}
function doError() {
\tthrow new Error();
}";
        let reports = lint_js(source);
        assert_eq!(reports.len(), 1);
        let report = &reports[0];
        assert_eq!(report.callee, "Promise");
        assert_eq!(report.enclosing_function.as_deref(), Some("main"));
        assert_eq!(report.line, 2);
        assert_eq!(report.column, 2);
        assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);
    }

    #[test]
    fn awaited_rejection_is_catchable_in_current_context() {
        let source = "\
async function main() {
\ttry {
\t\tawait new Promise(() => {
\t\t\tdoError();
\t\t});
\t} catch (error) {
\t\tconsole.log(error);
\t}
}
function doError() {
\tthrow new Error();
}";
        assert!(lint_js(source).is_empty(), "the graduated throw is caught in main");
    }

    #[test]
    fn graduated_throw_propagates_to_callers() {
        let source = "\
async function main() {
\tawait new Promise(() => {
\t\tdoError();
\t});
}
function doError() {
\tthrow new Error();
}
main();";
        let reports = lint_js(source);
        assert_eq!(reports.len(), 2, "main escapes Error, so its caller is flagged too");

        assert_eq!(reports[0].callee, "Promise");
        assert_eq!(reports[0].line, 2);

        assert_eq!(reports[1].callee, "main");
        assert_eq!(reports[1].enclosing_function, None);
        assert_eq!(reports[1].line, 9);
        assert_eq!(reports[1].uncaught_errors, vec!["Error".to_string()]);
    }

    #[test]
    fn awaiting_a_plain_call_reports_normally() {
        let source = "\
async function main() {
\tawait doError();
}
function doError() {
\tthrow new Error();
}";
        let reports = lint_js(source);
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].callee, "doError");
        assert_eq!(reports[0].line, 2);
    }

    #[test]
    fn typescript_is_recognized() {
        let source = "function bar(): never {\n\tthrow new Error();\n}\nfunction foo() {\n\tbar();\n}\nfoo();";
        let source_type = SourceType::from_path("fixture.ts").unwrap();
        let reports = super::lint_str(
            source,
            source_type,
            PathBuf::from("/abs/fixture.ts"),
            PathBuf::from("fixture.ts"),
        )
        .expect("parses");
        // `bar()` inside foo, and `foo()` at the top level now that foo
        // propagates bar's error.
        assert_eq!(reports.len(), 2);
        assert_eq!(reports[0].language, Language::TypeScript);
        assert_eq!(reports[0].callee, "bar");
        assert_eq!(reports[0].enclosing_function.as_deref(), Some("foo"));
        assert_eq!(reports[0].line, 5);
        assert_eq!(reports[1].callee, "foo");
        assert_eq!(reports[1].enclosing_function, None);
        assert_eq!(reports[1].line, 7);
    }

    #[test]
    fn eligibility_follows_parseable_extensions() {
        use super::is_eligible_source;
        for name in ["a.js", "a.mjs", "a.cjs", "a.jsx", "a.ts", "a.mts", "a.cts", "a.tsx"] {
            assert!(is_eligible_source(Path::new(name)), "{name} is eligible");
        }
        for name in [
            "a.txt",
            "a.json",
            "a.md",
            "a.d.ts",
            "a.d.mts",
            "a.d.cts",
            "a.js.bak",
            "no-extension",
        ] {
            assert!(!is_eligible_source(Path::new(name)), "{name} is not eligible");
        }
    }
}
