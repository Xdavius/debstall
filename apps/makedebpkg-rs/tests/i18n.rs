// SPDX-License-Identifier: GPL-3.0-or-later

use makedebpkg_rs::i18n::language_from;
use std::collections::BTreeMap;

#[test]
fn locale_detection_handles_unset_empty_and_regional_locales() {
    for (values, expected) in [
        (vec![], "en"),
        (vec![("LANG", "fr-CA")], "fr"),
        (vec![("LC_ALL", ""), ("LANG", "fr_FR.UTF-8")], "fr"),
        (vec![("LC_MESSAGES", "POSIX"), ("LANG", "fr")], "en"),
        (vec![("LANG", "fr_FR@euro")], "fr"),
    ] {
        let values: BTreeMap<_, _> = values.into_iter().collect();
        assert_eq!(language_from(|name| values.get(name).copied()), expected);
    }
}

#[test]
fn catalogs_have_identical_keys_and_interpolation_parameters() {
    let english: BTreeMap<String, String> =
        toml::from_str(include_str!("../locales/en.toml")).unwrap();
    let french: BTreeMap<String, String> =
        toml::from_str(include_str!("../locales/fr.toml")).unwrap();
    assert_eq!(
        english.keys().collect::<Vec<_>>(),
        french.keys().collect::<Vec<_>>()
    );
    for (key, text) in english {
        let parameters = |value: &str| {
            let mut names: Vec<_> = value
                .split("%{")
                .skip(1)
                .map(|part| part.split('}').next().unwrap().to_string())
                .collect();
            names.sort();
            names
        };
        assert_eq!(parameters(&text), parameters(&french[&key]), "{key}");
    }
}
