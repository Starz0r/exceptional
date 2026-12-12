// SPDX-License-Identifier: MPL-2.0
/* This Source Code Form is subject to the terms of the Mozilla Public
License, v. 2.0. If a copy of the MPL was not distributed with this
file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::fmt;
use std::path::PathBuf;

use crate::language::Language;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UncaughtExceptionReport {
    pub line: u32,
    pub column: u32,
    pub relative_path: PathBuf,
    pub absolute_path: PathBuf,
    pub language: Language,
    pub uncaught_errors: Vec<String>,
    pub enclosing_function: Option<String>,
    pub callee: String,
}

impl fmt::Display for UncaughtExceptionReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let enclosing = match &self.enclosing_function {
            Some(name) => format!("`{name}`"),
            None => String::from("<module scope>"),
        };
        write!(
            f,
            "[{}] {}:{}:{}: Found unchecked exception from {}() inside {}(). Uncaught: {}",
            self.language,
            self.relative_path.display(),
            self.line,
            self.column,
            self.callee,
            enclosing,
            self.uncaught_errors.join(", "),
        )
    }
}
