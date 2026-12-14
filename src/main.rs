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

    /// Files or directories to check
    #[arg(required = true)]
    paths: Vec<PathBuf>,
}

pub fn main() {
    let args = Args::parse();
    let override_language = args.language.map(|arg| arg.to_language());

    let run = linter::lint_inputs(&args.paths, override_language);

    if args.verbose {
        println!("{} call site(s) flagged", run.reports.len());
    }
    for report in &run.reports {
        println!("{report}");
    }
    for (path, error) in &run.failures {
        eprintln!("{}: {error}", path.display());
    }

    if !run.failures.is_empty() {
        std::process::exit(1);
    }
}
