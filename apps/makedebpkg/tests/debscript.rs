// SPDX-License-Identifier: GPL-3.0-or-later

use makedebpkg::debscript::Recipe;
use std::path::Path;

fn parse(text: &str) -> Result<Recipe, String> {
    Recipe::parse(Path::new("example.debscript"), text).map_err(|error| error.to_string())
}

const BASE: &str = "pkgname = 'example'\nsource = 'https://example.org/project.git'\nfrom = 'git'\npkgver = 'latest'\n";

#[test]
fn root_and_main_optional_binary_outputs_are_independent() {
    let single = parse(BASE).unwrap();
    assert_eq!(single.pkgname, "example");
    assert_eq!(single.primary_packages(), ["example"]);
    let split = parse(&format!("{BASE}packages=['example-bin']\npackage.optional=['example-doc']\n[package.example-doc]\npkgdesc='Documentation'\n")).unwrap();
    assert_eq!(split.pkgname, "example");
    assert_eq!(split.primary_packages(), ["example-bin"]);
    assert_eq!(split.binary_names(), ["example-bin", "example-doc"]);
    assert_eq!(split.optional_packages, ["example-doc"]);
    assert_eq!(
        split.package["example-doc"].pkgdesc.as_deref(),
        Some("Documentation")
    );
    assert_eq!(
        serde_json::from_value::<Recipe>(serde_json::to_value(&split).unwrap()).unwrap(),
        split
    );
    for fields in [
        "packages=[]",
        "packages=['example-bin', 'example-bin']",
        "packages=['example-bin']\npackage.optional=['example-bin']",
        "package.optional=['example']",
        "package.optional=['Bad Name']",
        "package.optional='example-doc'",
    ] {
        assert!(parse(&format!("{BASE}{fields}\n")).is_err(), "{fields}");
    }
    let legacy = parse("pkgbase='example'\npkgname=['example-bin','example-doc']\nsource='https://example.org/project.git'\nfrom='git'\npkgver='latest'\n").unwrap();
    assert_eq!(legacy.pkgname, "example");
    assert_eq!(legacy.primary_packages(), ["example-bin", "example-doc"]);
}

#[test]
fn only_native_sources_discover_outputs_when_packages_is_absent() {
    for source in ["source='example'\nfrom='sid'", "source='example.dsc'"] {
        let native = parse(&format!("pkgname='source-name'\n{source}\npackage.optional=['example-dev']\n[package.example-bin]\npkgdesc='Binary'\n")).unwrap();
        assert!(native.automatic_packages());
        assert!(native.primary_packages().is_empty());
        assert_eq!(native.binary_names(), ["example-dev", "example-bin"]);
    }
    let explicit = parse("pkgname='source-name'\nsource='example.dsc'\npackages=['example-bin']\npackage.optional=['example-dev']\n").unwrap();
    assert!(!explicit.automatic_packages());
    assert_eq!(explicit.primary_packages(), ["example-bin"]);
}

#[test]
fn optional_groups_are_named_and_may_share_binary_members() {
    let recipe = parse(&format!("{BASE}package.optional.dev=['example-dev','example-common']\npackage.optional.tests=['example-common','example-tests']\n[package.example-dev]\npkgdesc='Development files'\n")).unwrap();
    assert_eq!(recipe.primary_packages(), ["example"]);
    assert_eq!(
        recipe.optional_groups["dev"],
        ["example-dev", "example-common"]
    );
    assert_eq!(
        recipe.optional_names(),
        ["example-dev", "example-common", "example-tests"]
    );
    assert_eq!(
        recipe.binary_names(),
        ["example", "example-dev", "example-common", "example-tests"]
    );
    for fields in [
        "package.optional.dev=[]",
        "package.optional.dev=['example-dev','example-dev']",
        "package.optional.dev=['example']",
        "package.optional.dev='example-dev'",
        "package.optional.'bad group'=['example-dev']",
        "package.optional=['example-doc']\npackage.optional.dev=['example-dev']",
    ] {
        assert!(parse(&format!("{BASE}{fields}\n")).is_err(), "{fields}");
    }
}

#[test]
fn coinstallable_files_are_exact_git_debscript_paths_with_package_additions() {
    let recipe = parse(&format!("{BASE}coinstallable = true\ncoinstallable_files = ['usr/share/probe/common']\n[package.example]\ncoinstallable_files = ['usr/share/probe/extra']\n")).unwrap();
    assert_eq!(
        serde_json::to_value(recipe.coinstallable_files).unwrap(),
        serde_json::json!(["usr/share/probe/common"])
    );
    assert_eq!(
        serde_json::to_value(&recipe.package["example"].coinstallable_files).unwrap(),
        serde_json::json!(["usr/share/probe/extra"])
    );
    for path in [
        "",
        "/etc/probe",
        "../probe",
        "usr/../probe",
        "usr/./probe",
        "usr//probe",
        "usr/probe/",
        "usr/*",
        "usr/probe?",
        "usr/[probe]",
        "DEBIAN/control",
    ] {
        assert!(
            parse(&format!(
                "{BASE}coinstallable = true\ncoinstallable_files = ['{path}']\n"
            ))
            .is_err(),
            "{path}"
        );
    }
    assert!(parse(&format!("{BASE}coinstallable_files = ['usr/probe']")).is_err());
    assert!(parse("pkgname='example'\nsource='example'\nfrom='trixie'\ncoinstallable=true\ncoinstallable_files=['usr/probe']\n").is_err());
    assert!(parse(&format!("{BASE}coinstallable = true\n[package.example]\ncoinstallable=false\ncoinstallable_files=['usr/probe']")).is_err());
}

#[test]
fn nproc_limits_are_optional_numeric_or_static_expressions_with_a_one_task_floor() {
    assert!(parse(BASE).unwrap().nproc_limit.is_none());
    assert_eq!(parse(BASE).unwrap().build_jobs(19).unwrap(), 19);
    for (field, expected) in [
        ("11", 11),
        ("'11'", 11),
        ("'-7'", 12),
        ("':3'", 6),
        ("0", 1),
        ("-8", 1),
        ("'-90'", 1),
        ("':90'", 1),
        ("':0'", 1),
    ] {
        let recipe = parse(&format!("{BASE}nproc_limit = {field}\n")).unwrap();
        assert_eq!(recipe.build_jobs(19).unwrap(), expected, "{field}");
        let reloaded: Recipe =
            serde_json::from_str(&serde_json::to_string(&recipe).unwrap()).unwrap();
        assert_eq!(reloaded, recipe);
        assert!(makedebpkg::metadata::shell(&recipe).contains("nproc_limit="));
    }
    for field in [
        "true",
        "[4]",
        "1.5",
        "''",
        "'nproc-2'",
        "'2; touch forbidden'",
        "'4/2'",
        "'-'",
        "':'",
    ] {
        let error = parse(&format!("{BASE}nproc_limit = {field}\n")).unwrap_err();
        assert!(error.contains("nproc_limit"), "{error}");
    }
}

#[test]
fn systemd_policy_accepts_independent_booleans_and_defaults_to_false() {
    assert!(parse(BASE).unwrap().systemd.is_none());
    for (fields, enable, start) in [
        ("", false, false),
        ("enable = true", true, false),
        ("start = true", false, true),
        ("enable = true\nstart = true", true, true),
        ("enable = false\nstart = false", false, false),
    ] {
        let recipe = parse(&format!("{BASE}[systemd]\n{fields}")).unwrap();
        let policy = recipe.systemd.unwrap();
        assert_eq!((policy.enable, policy.start), (enable, start));
    }
    for fields in ["enable = 'false'", "start = 1", "enabled = true"] {
        assert!(parse(&format!("{BASE}[systemd]\n{fields}")).is_err());
    }
    let error =
        parse("pkgname = 'example'\nsource = 'example'\nfrom = 'sid'\n[systemd]\nenable = false")
            .unwrap_err();
    assert!(error.contains("systemd"), "{error}");
}

#[test]
fn maintainer_scripts_are_optional_local_paths_with_per_package_overrides() {
    let recipe = parse(&format!("{BASE}[scripts]\npreinst = 'hooks/preinst'\npostinst = 'hooks/postinst'\nprerm = 'hooks/prerm'\npostrm = 'hooks/postrm'\n[package.example.scripts]\npostinst = 'hooks/custom-postinst'")).unwrap();
    assert_eq!(recipe.scripts.preinst.as_deref(), Some("hooks/preinst"));
    assert_eq!(recipe.scripts.postinst.as_deref(), Some("hooks/postinst"));
    assert_eq!(recipe.scripts.prerm.as_deref(), Some("hooks/prerm"));
    assert_eq!(recipe.scripts.postrm.as_deref(), Some("hooks/postrm"));
    assert_eq!(
        recipe.package["example"].scripts.postinst.as_deref(),
        Some("hooks/custom-postinst")
    );
    for fields in [
        "[scripts]\npostinst = ['commands']",
        "[scripts]\npostinst = '../outside'",
        "[scripts]\npostinst = '/absolute'",
        "[scripts]\npostinst = ''",
        "[scripts]\nunknown = 'script'",
        "[package.example.scripts]\npostrm = '../outside'",
        "[overrides]\npostinst = ['command']",
    ] {
        assert!(parse(&format!("{BASE}{fields}")).is_err(), "{fields}");
    }
}

#[test]
fn git_phases_are_optional_declarative_lists_and_descriptions_support_paragraphs() {
    let recipe = parse(&format!("{BASE}buildsystem = 'auto'\npkgdesc = '''Short description\nLong description\n\nAnother paragraph'''\n[overrides]\nprepare = ['state=ready', 'printf ready']\nconfigure = ['--enable-feature']\nbuild = ['FEATURE=a b']\ninstall = ['EXTRA=value']\n[package.example]\npkgdesc = 'Package description'\n")).unwrap();
    assert_eq!(recipe.overrides.prepare, ["state=ready", "printf ready"]);
    assert_eq!(recipe.overrides.configure, ["--enable-feature"]);
    assert_eq!(recipe.overrides.build, ["FEATURE=a b"]);
    assert_eq!(recipe.overrides.install, ["EXTRA=value"]);
    assert_eq!(
        recipe.package["example"].pkgdesc.as_deref(),
        Some("Package description")
    );
    assert!(parse(BASE).unwrap().overrides.prepare.is_empty());
    assert!(parse(BASE).unwrap().overrides.test.is_empty());
    let recipe = parse(&format!(
        "{BASE}buildsystem = 'auto'\n[overrides]\ntest = ['--features', 'tools']"
    ))
    .unwrap();
    assert_eq!(recipe.overrides.test, ["--features", "tools"]);
    for (field, invalid) in [
        ("prepare", "'./autogen.sh'"),
        ("configure", "true"),
        ("build", "[1]"),
        ("test", "['']"),
        ("install", "['']"),
    ] {
        let error = parse(&format!("{BASE}[overrides]\n{field} = {invalid}")).unwrap_err();
        assert!(error.contains(field), "{error}");
    }
    for field in ["prepare", "configure", "build", "test", "install"] {
        let error = parse(&format!(
            "pkgname = 'example'\nsource = 'example'\nfrom = 'sid'\n[overrides]\n{field} = ['command']"
        ))
        .unwrap_err();
        assert!(error.contains(field), "{error}");
        assert!(
            parse(&format!("{BASE}{field} = []"))
                .unwrap_err()
                .contains(field)
        );
    }
    assert!(
        parse(&format!(
            "{BASE}type = 'dkms'\n[overrides]\ntest = ['option']"
        ))
        .is_err()
    );
    assert!(
        parse(&format!("{BASE}[overrides]\nunknown = []"))
            .unwrap_err()
            .contains("unknown")
    );
    for suffix in [
        "pkgdesc = ''",
        "pkgdesc = \"\\nLong\"",
        "[package.example]\npkgdesc = ''",
    ] {
        assert!(
            parse(&format!("{BASE}{suffix}"))
                .unwrap_err()
                .contains("pkgdesc")
        );
    }
}

#[test]
fn existing_recipe_families_are_readable() {
    for (name, text) in [
        ("mesa", include_str!("fixtures/mesa.debscript")),
        ("xboxctl", include_str!("fixtures/xboxctl.debscript")),
        ("it87", include_str!("fixtures/it87-dkms.debscript")),
        ("xonedo", include_str!("fixtures/xonedo-dkms.debscript")),
        (
            "debstall-sh",
            include_str!("fixtures/debstall-sh.debscript"),
        ),
    ] {
        Recipe::parse(Path::new(name), text).unwrap();
    }
    let mesa = parse(include_str!("fixtures/mesa.debscript")).unwrap();
    assert_eq!(mesa.binary_names().len(), 15);
    assert_eq!(mesa.primary_packages().len(), 6);
    assert_eq!(mesa.optional_names().len(), 9);
    assert_eq!(mesa.optional_groups["dev"].len(), 5);
    assert_eq!(mesa.from.as_deref(), Some("sid"));
    assert_eq!(mesa.target.as_deref(), Some("trixie"));
    let split = parse(include_str!("fixtures/debstall-sh.debscript")).unwrap();
    assert_eq!(
        split.package["debstall-sh"].sourcedir.as_deref(),
        Some("apps/debstall-sh")
    );
}

#[test]
fn syntax_types_and_unknown_fields_report_the_file() {
    for (suffix, field) in [
        ("arch = 'amd64'", "arch"),
        ("debian_backports = 'yes'", "debian_backports"),
        ("makedepndes = []", "makedepndes"),
        ("[package.example]\nsourcedri = '.'", "sourcedri"),
    ] {
        let error = parse(&format!("{BASE}{suffix}")).unwrap_err();
        assert!(error.contains("example.debscript"), "{error}");
        assert!(error.contains(field), "{error}");
    }
    assert!(parse("pkgname = [").is_err());
    assert!(parse("pkgname = 'example'").unwrap_err().contains("source"));
}

#[test]
fn conflicting_git_references_and_invalid_backends_fail() {
    for suffix in [
        "branch = 'main'\ntag = 'v1'",
        "buildsystem = 'unknown'",
        "type = 'other'",
        "dkms_name = 'module'",
    ] {
        assert!(parse(&format!("{BASE}{suffix}")).is_err());
    }
}

#[test]
fn split_outputs_must_be_named_and_unique() {
    assert!(parse(&BASE.replace("'example'", "['example', 'example']")).is_err());
    assert!(parse(&BASE.replace("'example'", "[]")).is_err());
    assert!(parse(&format!("{BASE}[package.unlisted]\ndepends = []")).is_err());
}

#[test]
fn recipe_paths_cannot_escape_their_directory() {
    for suffix in [
        "sourcedir = '../outside'",
        "patches = ['/outside.patch']",
        "local_files = ['../key:/usr/share/key']",
        "files = ['file:/usr/../etc/file']",
        "folders = ['../docs:/usr/share/docs']",
        "folders = ['docs:usr/share/docs']",
        "folders = ['docs:/usr/../etc/docs']",
        "folders = ['docs:/./DEBIAN/control']",
        "folders = ['.:/usr/share/docs']",
        "folders = ['.git:/usr/share/docs']",
        "local_files = ['file:/DEBIAN/postinst']",
        "[package.example]\nsourcedir = '../../outside'",
    ] {
        assert!(parse(&format!("{BASE}{suffix}")).is_err(), "{suffix}");
    }
    assert!(
        parse(&format!(
            "{BASE}sourcedir = '.'\nlocal_files = ['rule:/usr/lib/udev/rules.d/rule']"
        ))
        .is_ok()
    );
}

#[test]
fn folder_mappings_are_supported_for_single_and_split_git_recipes() {
    let recipe = parse(&format!("{BASE}folders = ['docs:/usr/share/example/docs']")).unwrap();
    assert_eq!(recipe.folders, ["docs:/usr/share/example/docs"]);
    let split = BASE.replace("'example'", "['example', 'example-data']");
    let recipe = parse(&format!(
        "{split}[package.example-data]\nfolders = ['docs:/usr/share/example/docs']"
    ))
    .unwrap();
    assert_eq!(
        recipe.package["example-data"].folders,
        ["docs:/usr/share/example/docs"]
    );
    assert!(
        parse(&format!(
            "{split}folders = ['docs:/usr/share/example/docs']"
        ))
        .is_err()
    );
    assert!(parse("pkgname='example'\nsource='example'\nfrom='trixie'\nfolders=['docs:/usr/share/example/docs']").is_err());
}

#[test]
fn explicit_dsc_and_debian_sources_have_distinct_rules() {
    assert!(parse("pkgname = 'example'\nsource = 'example'\nfrom = 'sid'").is_ok());
    assert!(parse("pkgname = 'example'\nsource = 'example'").is_err());
    assert!(parse("pkgname = 'example'\nsource = 'example.dsc'").is_ok());
    assert!(parse("pkgname = 'example'\nsource = 'example.dsc'\nfrom = 'sid'").is_err());
}

#[test]
fn metadata_and_target_settings_reject_invalid_values() {
    for suffix in [
        "pkgrel = '0'",
        "pkgver = 'invalid'",
        "target = '../trixie'",
        "arch = ['all', 'amd64']",
        "arch = ['amd64', 'amd64']",
        "arch = ['all']\ncoinstallable = true",
        "arch = ['all']\n[package.example]\ncoinstallable = true",
        "type = 'dkms'\ncoinstallable = true",
        "buildsystem = 'cargo'\narch = ['all']",
        "depends = [\"libc6\\nInjected: yes\"]",
        "[package.example]\ndepends = ['']",
    ] {
        assert!(parse(&format!("{BASE}{suffix}")).is_err(), "{suffix}");
    }
}

#[test]
fn all_dependency_fields_and_split_overrides_use_the_relation_parser() {
    for suffix in [
        "depends = ['foo |']",
        "makedepends = ['foo>=']",
        "provides = ['virtual-foo>=1']",
        "conflicts = ['foo | bar']",
        "[package.example]\ndepends = ['foo, bar']",
    ] {
        assert!(parse(&format!("{BASE}{suffix}")).is_err(), "{suffix}");
    }
}

#[test]
fn native_backends_and_package_install_rules_are_declarative() {
    for backend in ["cmake", "meson", "autoconf"] {
        let recipe = parse(&format!("{BASE}buildsystem = '{backend}'\n[overrides]\nconfigure = ['--enable-example']\n[package.example]\ninstall_files = ['usr/bin/example', 'usr/share/example']\nfiles = ['README:/usr/share/doc/example/README']\nlocal_files = ['note:/usr/share/example/note']")).unwrap();
        assert_eq!(recipe.package["example"].install_files.len(), 2);
    }
    for path in [
        "../escape",
        "/usr/bin/example",
        ".",
        "usr/*",
        "usr/foo bar",
        "usr/${name}",
    ] {
        assert!(
            parse(&format!(
                "{BASE}[package.example]\ninstall_files = ['{path}']"
            ))
            .is_err(),
            "{path}"
        );
    }
    assert!(parse("pkgname = 'example'\nsource = 'example'\nfrom = 'sid'\n[package.example]\ninstall_files = ['usr/bin/example']").is_err());
}

#[test]
fn epoch_is_optional_unsigned_integer_and_separate_from_pkgver() {
    assert_eq!(parse(BASE).unwrap().epoch, None);
    for value in [0, 1, 42] {
        let recipe = parse(&format!(
            "{}epoch = {value}\n",
            BASE.replace("'latest'", "'1.2'")
        ))
        .unwrap();
        assert_eq!(recipe.epoch, Some(value));
        assert_eq!(
            recipe.generated_version("1.2"),
            if value == 0 {
                "1.2-makedebpkg1".into()
            } else {
                format!("{value}:1.2-makedebpkg1")
            }
        );
    }
    for value in ["-1", "1.5", "true", "'1'", "[1]"] {
        assert!(
            parse(&format!("{BASE}epoch = {value}\n")).is_err(),
            "{value}"
        );
    }
    assert!(
        parse(&format!(
            "{}epoch = 2\n",
            BASE.replace("'latest'", "'2:1.2'")
        ))
        .unwrap_err()
        .contains("epoch")
    );
    let mut recipe = parse(BASE).unwrap();
    assert_eq!(
        recipe.version_with_epoch("2:1.0-1+makedebpkg1"),
        "2:1.0-1+makedebpkg1"
    );
    recipe.epoch = Some(3);
    assert_eq!(
        recipe.version_with_epoch("2:1.0-1+makedebpkg1"),
        "3:1.0-1+makedebpkg1"
    );
    recipe.epoch = Some(0);
    assert_eq!(
        recipe.version_with_epoch("2:1.0-1+makedebpkg1"),
        "1.0-1+makedebpkg1"
    );
}

#[test]
fn known_native_candidate_uses_the_same_version_as_a_rebuild() {
    let recipe = parse(
        "pkgname='example'\nsource='example'\nfrom='sid'\npkgver='1.2-3'\npkgrel='2'\nepoch=4\n",
    )
    .unwrap();
    let version = recipe.generated_version("1.2-3");
    assert_eq!(version, "4:1.2-3+makedebpkg2");
    assert_eq!(
        makedebpkg::metadata::candidate(Path::new("example.debscript"), &recipe)
            .split('|')
            .nth(6),
        Some(version.as_str())
    );
}
