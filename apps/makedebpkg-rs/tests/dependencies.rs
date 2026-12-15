// SPDX-License-Identifier: GPL-3.0-or-later

use makedebpkg_rs::dependencies::{Relation, valid_version};

#[test]
fn recipe_syntax_normalizes_to_debian_relations() {
    for (input, expected) in [
        ("libc6", "libc6"),
        ("rustc>=1.99", "rustc (>= 1.99)"),
        ("libfoo<<2.0", "libfoo (<< 2.0)"),
        ("libfoo<2.0", "libfoo (<< 2.0)"),
        ("libfoo>2.0", "libfoo (>> 2.0)"),
        ("libfoo<=2.0", "libfoo (<= 2.0)"),
        ("libfoo=2:1.0~rc1-2+b1", "libfoo (= 2:1.0~rc1-2+b1)"),
        ("libfoo ( >> 2.0 )", "libfoo (>> 2.0)"),
        (
            "libfoo:amd64 (>= 1.0) | libbar:any",
            "libfoo:amd64 (>= 1.0) | libbar:any",
        ),
        ("pkg-config:native", "pkg-config:native"),
    ] {
        let parsed = Relation::parse("depends", input).unwrap();
        assert_eq!(parsed.to_string(), expected);
        assert_eq!(Relation::parse("depends", expected).unwrap(), parsed);
    }
}

#[test]
fn malformed_relations_are_rejected_without_becoming_apt_arguments() {
    for value in [
        "",
        "foo |",
        "| foo",
        "foo || bar",
        "foo, bar",
        "-option",
        "Foo",
        "foo:",
        "foo:all",
        "foo:amd64:native",
        "foo!=1",
        "foo>=",
        "foo>=hello",
        "foo (>= 1",
        "foo (< 1)",
        "foo >= 1 trailing",
        "foo [amd64]",
        "foo <!nocheck>",
        "${shlibs:Depends}",
        "foo\nbar",
    ] {
        assert!(Relation::parse("depends", value).is_err(), "{value}");
    }
}

#[test]
fn relationship_fields_enforce_their_specific_rules() {
    assert!(Relation::parse("provides", "virtual-pkg=1.0").is_ok());
    assert!(Relation::parse("provides", "virtual-pkg>=1.0").is_err());
    for field in ["provides", "conflicts", "breaks", "replaces", "enhances"] {
        assert!(Relation::parse(field, "foo | bar").is_err());
    }
    for field in [
        "depends",
        "makedepends",
        "recommends",
        "suggests",
        "package.example.depends",
    ] {
        assert!(Relation::parse(field, "foo | bar").is_ok());
    }
}

#[test]
fn versions_check_epochs_upstream_and_debian_revisions() {
    for value in [
        "1",
        "1.0",
        "1:1.0-2",
        "1.0~rc1-1+debscript1",
        "1.0+git20261215",
        "1.0-beta-2",
        "1.0-0",
    ] {
        assert!(valid_version(value), "{value}");
    }
    for value in [
        "",
        "v1.0",
        "a:1.0",
        "1:",
        "1.0-",
        "1.0-hello_world",
        "1.0/2",
        "1.0>=2",
        "1.0 2",
    ] {
        assert!(!valid_version(value), "{value}");
    }
}
