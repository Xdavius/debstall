// SPDX-License-Identifier: GPL-3.0-or-later

use std::{os::unix::process::CommandExt, process::Command};

fn main() {
    let error = Command::new(env!("MAKEDEBPKG_APPRUN"))
        .args(std::env::args_os().skip(1))
        .exec();
    eprintln!("{}: {error}", env!("MAKEDEBPKG_APPRUN"));
    std::process::exit(127);
}
