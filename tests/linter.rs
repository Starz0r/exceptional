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
fn nested_callers_are_not_reported_transitively() {
    let path = fixture("tests/001-javascript-bare2/main.js");
    let reports = linter::lint_path(&path).expect("fixture lints");

    assert_eq!(reports.len(), 1, "only the baz() call inside bar is flagged");
    let report = &reports[0];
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
