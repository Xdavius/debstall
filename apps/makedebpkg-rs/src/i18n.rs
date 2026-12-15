// SPDX-License-Identifier: GPL-3.0-or-later

//! Select the UI language from POSIX locale variables. Catalogs are embedded.

pub fn language_from<'a>(mut lookup: impl FnMut(&str) -> Option<&'a str>) -> &'static str {
    let selected = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|name| lookup(name).filter(|value| !value.is_empty()))
        .unwrap_or("en");
    let language = selected.split(['_', '-', '.', '@']).next().unwrap_or("en");
    if language.eq_ignore_ascii_case("fr") {
        "fr"
    } else {
        "en"
    }
}

pub fn initialize() {
    let values: std::collections::BTreeMap<_, _> = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(|name| std::env::var(name).ok().map(|value| (name, value)))
        .collect();
    rust_i18n::set_locale(language_from(|name| values.get(name).map(String::as_str)));
}
