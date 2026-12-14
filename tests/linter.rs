// SPDX-License-Identifier: MPL-2.0
/* This Source Code Form is subject to the terms of the Mozilla Public
License, v. 2.0. If a copy of the MPL was not distributed with this
file, You can obtain one at https://mozilla.org/MPL/2.0/. */


use std::path::{Path, PathBuf};

use exceptional::language::Language;
use exceptional::linter;

fn fixture(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

#[test]
fn bare_call_to_throwing_function_is_reported() {
    let path = fixture("tests/000-javascript-bare/main.js");
    let reports = linter::lint_path(&path).expect("fixture lints");

    assert_eq!(reports.len(), 1, "only the bar() call inside foo is flagged");
    let report = &reports[0];
    assert_eq!(report.callee, "bar");
    assert_eq!(report.enclosing_function.as_deref(), Some("foo"));
    assert_eq!(report.line, 2);
    assert_eq!(report.column, 2);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);
    assert_eq!(report.language, Language::JavaScript);
    assert_eq!(report.relative_path, Path::new("tests/000-javascript-bare/main.js"));
    assert_eq!(report.absolute_path, path);
}

#[test]
fn nested_callers_do_not_silence_errors() {
    let path = fixture("tests/001-javascript-bare2/main.js");
    let reports = linter::lint_path(&path).expect("fixture lints");

    assert_eq!(reports.len(), 2, "errors propagate through uncaught nested callers");

    let report = &reports[0];
    assert_eq!(report.callee, "bar");
    assert_eq!(report.enclosing_function.as_deref(), Some("foo"));
    assert_eq!(report.line, 2);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);

    let report = &reports[1];
    assert_eq!(report.callee, "baz");
    assert_eq!(report.enclosing_function.as_deref(), Some("bar"));
    assert_eq!(report.line, 6);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);
}

#[test]
fn throwing_without_callers_reports_nothing() {
    let path = fixture("tests/002-javascript-bare3/main.js");
    let reports = linter::lint_path(&path).expect("fixture lints");

    assert!(reports.is_empty(), "throwing is fine when nobody calls foo");
}

#[test]
fn rethrowing_inside_try_catch_is_fine() {
    let path = fixture("tests/003-javascript-bare4/main.js");
    let reports = linter::lint_path(&path).expect("fixture lints");

    assert!(
        reports.is_empty(),
        "rethrowing in the handler is the user's explicit choice to propagate"
    );
}

#[test]
fn calling_a_rethrower_must_be_caught() {
    let path = fixture("tests/004-javascript-bare5/main.js");
    let reports = linter::lint_path(&path).expect("fixture lints");

    assert_eq!(reports.len(), 1, "bar rethrows, so foo must catch it");
    let report = &reports[0];
    assert_eq!(report.callee, "bar");
    assert_eq!(report.enclosing_function.as_deref(), Some("foo"));
    assert_eq!(report.line, 2);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()], "the rethrown type flows from baz");
}

#[test]
fn internal_module_calls_are_reported() {
    let path = fixture("tests/005-javascript-modules/main.js");
    let reports = linter::lint_path(&path).expect("fixture lints");

    assert_eq!(reports.len(), 1, "doError lives in an internal module we own");
    let report = &reports[0];
    assert_eq!(report.callee, "doError");
    assert_eq!(report.enclosing_function.as_deref(), Some("doSomething"));
    assert_eq!(report.line, 4);
    assert_eq!(report.column, 2);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);
    assert_eq!(report.relative_path, Path::new("tests/005-javascript-modules/main.js"));
}

#[test]
fn internal_nested_callers_across_modules_are_reported() {
    let path = fixture("tests/006-javascript-modules2/main.js");
    let reports = linter::lint_path(&path).expect("fixture lints");

    assert_eq!(reports.len(), 2, "the internal chain maybeError -> doError is fully reported");

    let report = &reports[0];
    assert_eq!(report.callee, "maybeError");
    assert_eq!(report.enclosing_function.as_deref(), Some("doSomething"));
    assert_eq!(report.relative_path, Path::new("tests/006-javascript-modules2/main.js"));
    assert_eq!(report.line, 4);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);

    let report = &reports[1];
    assert_eq!(report.callee, "doError");
    assert_eq!(report.enclosing_function.as_deref(), Some("maybeError"));
    assert_eq!(report.relative_path, Path::new("tests/006-javascript-modules2/someModule.js"));
    assert_eq!(report.line, 6);
    assert_eq!(report.column, 2);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);
}

#[test]
fn throwing_constructor_is_reported() {
    let path = fixture("tests/007-javascript-constructor/main.js");
    let reports = linter::lint_path(&path).expect("fixture lints");

    assert_eq!(reports.len(), 1, "constructors can error, so `new Unconstructable()` is flagged");
    let report = &reports[0];
    assert_eq!(report.callee, "Unconstructable");
    assert_eq!(report.enclosing_function.as_deref(), Some("main"));
    assert_eq!(report.line, 8);
    assert_eq!(report.column, 2);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);
    assert_eq!(report.language, Language::JavaScript);
}

#[test]
fn promise_without_rejection_handler_is_reported() {
    let path = fixture("tests/008-javascript-promise/main.js");
    let reports = linter::lint_path(&path).expect("fixture lints");

    assert_eq!(
        reports.len(),
        2,
        "the unhandled promise and its executor's doError() call both report"
    );

    // The second promise: can reject, no rejection handler.
    let report = &reports[0];
    assert_eq!(report.callee, "Promise");
    assert_eq!(report.enclosing_function.as_deref(), Some("main"));
    assert_eq!(report.line, 13);
    assert_eq!(report.column, 2);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);

    // The first promise has a rejection handler, so only the second
    // promise's executor call surfaces.
    let report = &reports[1];
    assert_eq!(report.callee, "doError");
    assert_eq!(report.enclosing_function.as_deref(), Some("main"));
    assert_eq!(report.line, 14);
    assert_eq!(report.column, 3);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);
}

#[test]
fn self_caught_promise_needs_no_rejection_handler() {
    let path = fixture("tests/009-javascript-promise2/main.js");
    let reports = linter::lint_path(&path).expect("fixture lints");

    assert_eq!(
        reports.len(),
        2,
        "only the second promise reports: it self-catches nothing and has no rejection handler"
    );

    let report = &reports[0];
    assert_eq!(report.callee, "Promise");
    assert_eq!(report.enclosing_function.as_deref(), Some("main"));
    assert_eq!(report.line, 14);
    assert_eq!(report.column, 2);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);

    let report = &reports[1];
    assert_eq!(report.callee, "doError");
    assert_eq!(report.enclosing_function.as_deref(), Some("main"));
    assert_eq!(report.line, 15);
    assert_eq!(report.column, 3);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);
}

#[test]
fn awaited_rejection_graduates_to_a_throw() {
    let path = fixture("tests/010-javascript-async/main.js");
    let reports = linter::lint_path(&path).expect("fixture lints");

    assert_eq!(
        reports.len(),
        1,
        "the rejection graduates to a throw at the await site; the promise itself needs no handler"
    );
    let report = &reports[0];
    assert_eq!(report.callee, "Promise");
    assert_eq!(report.enclosing_function.as_deref(), Some("main"));
    assert_eq!(report.line, 6);
    assert_eq!(report.column, 2);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);
    assert_eq!(report.language, Language::JavaScript);
}

#[test]
fn awaiting_async_function_reports_call_site() {
    let path = fixture("tests/011-javascript-async2/main.js");
    let reports = linter::lint_path(&path).expect("fixture lints");

    assert_eq!(reports.len(), 1, "awaiting an async thrower reports its call site");
    let report = &reports[0];
    assert_eq!(report.callee, "doError");
    assert_eq!(report.enclosing_function.as_deref(), Some("main"));
    assert_eq!(report.line, 6);
    assert_eq!(report.column, 8);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);
}

#[test]
fn awaiting_sync_thrower_is_reported() {
    let path = fixture("tests/012-javascript-async3/main.js");
    let reports = linter::lint_path(&path).expect("fixture lints");

    assert_eq!(
        reports.len(),
        1,
        "awaiting a plain function's value still requires catching its sync throw"
    );
    let report = &reports[0];
    assert_eq!(report.callee, "doError");
    assert_eq!(report.enclosing_function.as_deref(), Some("main"));
    assert_eq!(report.line, 6);
    assert_eq!(report.column, 8);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);
}

#[test]
fn combinator_paths_are_all_reported() {
    let path = fixture("tests/013-javascript-async4/main.js");
    let reports = linter::lint_path(&path).expect("fixture lints");

    assert_eq!(
        reports.len(),
        4,
        "every combinator argument that might run and fail reports, even under allSettled/race"
    );
    // One report per combinator await; columns shift with name length.
    let expected = [(6u32, 21u32), (7, 22), (8, 28), (9, 21)];
    for (report, (line, column)) in reports.iter().zip(expected) {
        assert_eq!(report.callee, "doError");
        assert_eq!(report.enclosing_function.as_deref(), Some("main"));
        assert_eq!(report.line, line);
        assert_eq!(report.column, column);
        assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);
    }
}

#[test]
fn rejected_return_propagates_to_both_call_sites() {
    let path = fixture("tests/014-javascript-async5/main.js");
    let reports = linter::lint_path(&path).expect("fixture lints");

    assert_eq!(
        reports.len(),
        2,
        "maybeDoWork returns doError's rejection, so both call sites report"
    );

    let report = &reports[0];
    assert_eq!(report.callee, "doError");
    assert_eq!(report.enclosing_function.as_deref(), Some("maybeDoWork"));
    assert_eq!(report.line, 6);
    assert_eq!(report.column, 9);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);

    let report = &reports[1];
    assert_eq!(report.callee, "maybeDoWork");
    assert_eq!(report.enclosing_function.as_deref(), Some("main"));
    assert_eq!(report.line, 10);
    assert_eq!(report.column, 8);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);
}

#[test]
fn typescript_files_are_parsed_and_analyzed() {
    let path = fixture("tests/015-typescript-bare/main.ts");
    let reports = linter::lint_path(&path).expect("fixture lints");

    assert_eq!(reports.len(), 1);
    let report = &reports[0];
    assert_eq!(report.callee, "doError");
    assert_eq!(report.enclosing_function.as_deref(), Some("main"));
    assert_eq!(report.line, 6);
    assert_eq!(report.column, 2);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);
    assert_eq!(report.language, Language::TypeScript);
    assert_eq!(report.relative_path, Path::new("tests/015-typescript-bare/main.ts"));
}

#[test]
fn custom_error_subclasses_report_their_names() {
    let path = fixture("tests/016-typescript-multi/main.ts");
    let reports = linter::lint_path(&path).expect("fixture lints");

    assert_eq!(reports.len(), 3);

    let report = &reports[0];
    assert_eq!(report.callee, "foo");
    assert_eq!(report.enclosing_function.as_deref(), Some("doWork"));
    assert_eq!(report.line, 37);
    assert_eq!(report.column, 3);
    assert_eq!(report.uncaught_errors, vec!["FooError".to_string()]);

    let report = &reports[1];
    assert_eq!(report.callee, "bar");
    assert_eq!(report.enclosing_function.as_deref(), Some("doWork"));
    assert_eq!(report.line, 39);
    assert_eq!(report.column, 3);
    assert_eq!(report.uncaught_errors, vec!["BarError".to_string()]);

    // doWork can throw either subclass depending on the branch, and both
    // names flow to main's uncaught call site.
    let report = &reports[2];
    assert_eq!(report.callee, "doWork");
    assert_eq!(report.enclosing_function.as_deref(), Some("main"));
    assert_eq!(report.line, 44);
    assert_eq!(report.column, 2);
    assert_eq!(
        report.uncaught_errors,
        vec!["FooError".to_string(), "BarError".to_string()]
    );
    assert_eq!(report.language, Language::TypeScript);
}

#[test]
fn workspace_dependency_constructor_is_reported() {
    let path = fixture("tests/017-npm-modules/src/main.ts");
    let reports = linter::lint_path(&path).expect("fixture lints");

    assert_eq!(
        reports.len(),
        1,
        "only the owned `new SemVer(Math.PI)` site reports; node_modules internals never do"
    );
    let report = &reports[0];
    assert_eq!(report.callee, "SemVer");
    assert_eq!(report.enclosing_function.as_deref(), Some("main"));
    assert_eq!(report.line, 4);
    assert_eq!(report.column, 14);
    assert_eq!(report.uncaught_errors, vec!["TypeError".to_string()]);
    assert_eq!(report.language, Language::TypeScript);
    assert_eq!(report.relative_path, Path::new("tests/017-npm-modules/src/main.ts"));
}

#[test]
fn directory_walk_marks_only_eligible_sources() {
    let dir = fixture("tests/018-directory-walk");
    let sources = linter::collect_sources(&dir).expect("fixture walks");

    assert_eq!(
        sources,
        vec![
            dir.join("broken.js"),
            dir.join("lib/thrower.js"),
            dir.join("main.js"),
            dir.join("other.js"),
        ],
        "declaration files, hidden entries, and node_modules are skipped; the rest is sorted"
    );
}

#[test]
fn directory_walk_lints_every_site_once_and_continues_past_errors() {
    let dir = fixture("tests/018-directory-walk");
    let run = linter::lint_inputs(&[dir.clone()], None);

    // broken.js cannot parse, but the rest of the directory is still linted.
    assert_eq!(run.failures.len(), 1, "only broken.js fails");
    let (path, error) = &run.failures[0];
    assert_eq!(path, &dir.join("broken.js"));
    assert!(matches!(error, linter::LintError::Parse(_)), "broken.js is a parse failure");

    assert_eq!(
        run.reports.len(),
        4,
        "each call site reports exactly once: thrower's top-level site is shared by three entries"
    );

    // Walk order is sorted, and reports within a file follow source order.
    let report = &run.reports[0];
    assert_eq!(report.relative_path, Path::new("tests/018-directory-walk/lib/thrower.js"));
    assert_eq!(report.callee, "doThrow");
    assert_eq!(report.enclosing_function, None, "the shared site is top-level in thrower");
    assert_eq!(report.line, 5);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);

    let report = &run.reports[1];
    assert_eq!(report.relative_path, Path::new("tests/018-directory-walk/main.js"));
    assert_eq!(report.callee, "doThrow");
    assert_eq!(report.enclosing_function.as_deref(), Some("main"));
    assert_eq!(report.line, 5);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);

    // The bare `dep` import resolves through the walked directory's
    // node_modules; its real TypeError surfaces at the owned call site.
    let report = &run.reports[2];
    assert_eq!(report.relative_path, Path::new("tests/018-directory-walk/main.js"));
    assert_eq!(report.callee, "boom");
    assert_eq!(report.enclosing_function.as_deref(), Some("main"));
    assert_eq!(report.line, 6);
    assert_eq!(report.uncaught_errors, vec!["TypeError".to_string()]);

    let report = &run.reports[3];
    assert_eq!(report.relative_path, Path::new("tests/018-directory-walk/other.js"));
    assert_eq!(report.callee, "doThrow");
    assert_eq!(report.enclosing_function.as_deref(), Some("other"));
    assert_eq!(report.line, 4);
    assert_eq!(report.uncaught_errors, vec!["Error".to_string()]);
}

#[test]
fn duplicate_call_sites_are_reported_once_across_arguments() {
    let dir = fixture("tests/018-directory-walk");

    // Linting the directory plus an explicit file inside it must not repeat
    // that file's reports.
    let run = linter::lint_inputs(&[dir.clone(), dir.join("main.js")], None);
    assert_eq!(run.reports.len(), 4, "dedup spans every input argument");
}

#[test]
fn directory_input_resolves_workspace_dependencies() {
    // The 017 workspace linted as a directory: node_modules is skipped by the
    // walk, and semver still resolves for src/main.ts.
    let dir = fixture("tests/017-npm-modules");
    let run = linter::lint_inputs(&[dir], None);

    assert!(run.failures.is_empty());
    assert_eq!(
        run.reports.len(),
        1,
        "only the owned site reports; walked dependency trees contribute nothing"
    );
    assert_eq!(run.reports[0].callee, "SemVer");
    assert_eq!(run.reports[0].uncaught_errors, vec!["TypeError".to_string()]);
    assert_eq!(run.reports[0].relative_path, Path::new("tests/017-npm-modules/src/main.ts"));
}

#[test]
fn missing_inputs_fail_without_reports() {
    let missing = fixture("tests/does-not-exist.js");
    let run = linter::lint_inputs(&[missing], None);

    assert!(run.reports.is_empty());
    assert_eq!(run.failures.len(), 1);
    assert!(matches!(run.failures[0].1, linter::LintError::Io(_)));
}
