// SPDX-License-Identifier: GPL-3.0-or-later

use std::process::ExitCode;

fn main() -> ExitCode {
    makedebpkg_rs::cli::run(std::env::args_os().skip(1))
}
