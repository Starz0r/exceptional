// SPDX-License-Identifier: MPL-2.0
/* This Source Code Form is subject to the terms of the Mozilla Public
License, v. 2.0. If a copy of the MPL was not distributed with this
file, You can obtain one at https://mozilla.org/MPL/2.0/. */

pub mod analyzer;
pub mod line_index;

use std::fmt;
use std::path::{Path, PathBuf};

use oxc_allocator::Allocator;
use oxc_diagnostics::Error as Diagnostic;
use oxc_parser::Parser;
use oxc_span::SourceType;

use crate::language::Language;
use crate::report::UncaughtExceptionReport;
use analyzer::ThrowAnalyzer;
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
    let allocator = Allocator::default();
    let ret = Parser::new(&allocator, source, source_type).parse();
    if !ret.errors.is_empty() {
        return Err(LintError::Parse(ret.errors));
    }
    let program = allocator.alloc(ret.program);

    let analysis = ThrowAnalyzer::new().analyze(program);

    let line_index = LineIndex::new(source);
    let language = Language::from_source_type(&source_type);
    let mut reports = Vec::new();
    for call in &analysis.call_sites {
        if call.silenced {
            continue;
        }
        if let Some(types) = analysis.throwers.get(&call.callee) {
            if types.is_empty() {
                continue;
            }
            let (line, column) = line_index.line_column(call.span.start);
            reports.push(UncaughtExceptionReport {
                line,
                column,
                relative_path: relative_path.clone(),
                absolute_path: absolute_path.clone(),
                language,
                uncaught_errors: dedup(types),
                enclosing_function: call.enclosing.clone(),
                callee: call.callee.clone(),
            });
        }
    }
    Ok(reports)
}

pub fn lint_path(path: &Path) -> Result<Vec<UncaughtExceptionReport>, LintError> {
    let absolute_path = std::fs::canonicalize(path).map_err(LintError::Io)?;
    let relative_path = std::env::current_dir()
        .ok()
        .and_then(|cwd| absolute_path.strip_prefix(&cwd).map(Path::to_path_buf).ok())
        .unwrap_or_else(|| absolute_path.clone());

    let source = std::fs::read_to_string(&absolute_path).map_err(LintError::Io)?;
    let source_type =
        SourceType::from_path(&absolute_path).map_err(|_| LintError::UnsupportedExtension(absolute_path.clone()))?;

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

fn dedup(types: &[String]) -> Vec<String> {
    let mut unique = Vec::with_capacity(types.len());
    for error_type in types {
        if !unique.contains(error_type) {
            unique.push(error_type.clone());
        }
    }
    unique
}

#[cfg(test)]
mod tests {
    use super::lint_str;
    use crate::language::Language;
    use crate::report::UncaughtExceptionReport;
    use oxc_span::SourceType;
    use std::path::PathBuf;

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
    fn calls_are_not_flagged_transitively() {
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
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].callee, "baz");
        assert_eq!(reports[0].enclosing_function.as_deref(), Some("bar"));
        assert_eq!(reports[0].line, 5);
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
        // nothing, so the `bar()` call is not flagged.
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
        // `foo()` itself throws nothing directly, so the top-level call is
        // not flagged under the non-transitive rule.
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].language, Language::TypeScript);
        assert_eq!(reports[0].callee, "bar");
        assert_eq!(reports[0].enclosing_function.as_deref(), Some("foo"));
        assert_eq!(reports[0].line, 5);
    }
}
