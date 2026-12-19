// SPDX-License-Identifier: GPL-3.0-or-later
fn main() -> Result<(), Box<dyn std::error::Error>> {
    makedebpkg::i18n::initialize();
    let request = serde_json::from_reader(std::io::stdin().lock())?;
    serde_json::to_writer(
        std::io::stdout().lock(),
        &makedebpkg_pacscript::handle(request),
    )?;
    Ok(())
}
