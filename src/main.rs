// SPDX-License-Identifier: MPL-2.0
/* This Source Code Form is subject to the terms of the Mozilla Public
License, v. 2.0. If a copy of the MPL was not distributed with this
file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use clap::{Parser, ValueEnum};

#[derive(Clone, Debug, ValueEnum)]
enum Language {
    Typescript,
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
    language: Option<Language>,
}

pub fn main() {
    let args = Args::parse();

    match args.language {
        Some(Language::Typescript) => {
            unimplemented!()
        }
        None => {}
    }
}
