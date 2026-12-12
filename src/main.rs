// SPDX-License-Identifier: MPL-2.0
/* This Source Code Form is subject to the terms of the Mozilla Public
License, v. 2.0. If a copy of the MPL was not distributed with this
file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::path::PathBuf;

use clap::{Parser, ValueEnum};
use exceptional::{language::Language, linter};

#[derive(Clone, Debug, ValueEnum)]
enum LanguageArg {
    Typescript,
    Javascript,
}

impl LanguageArg {
    fn to_language(&self) -> Language {
        match self {
            Self::Typescript => Language::TypeScript,
            Self::Javascript => Language::JavaScript,
        }
    }
}

#[derive(Parser)]
#[command(
    name = "exceptional",
    version,
    about = "Checks where exceptions can happen, and if you are catching them."
)]
struct Args {
    #[arg(short, long)]
    verbose: bool,

    /// Override on the language being checked
    #[arg(short, long, value_enum)]
    language: Option<LanguageArg>,

    /// Files to check
    #[arg(required = true)]
    paths: Vec<PathBuf>,
}

pub fn main() {
    let args = Args::parse();
    let override_language = args.language.map(|arg| arg.to_language());

    let mut had_error = false;
    for path in &args.paths {
        let result = match override_language {
            Some(language) => linter::lint_path_as(path, language),
            None => linter::lint_path(path),
        };
        match result {
            Ok(reports) => {
                if args.verbose {
                    println!("{}: {} call site(s) flagged", path.display(), reports.len());
                }
                for report in reports {
                    println!("{report}");
                }
            }
            Err(error) => {
                eprintln!("{}: {error}", path.display());
                had_error = true;
            }
        }
    }

    if had_error {
        std::process::exit(1);
    }
}
