// SPDX-License-Identifier: GPL-3.0-or-later

use makedebpkg::{
    debscript::Recipe,
    sources_debian::{components, fields},
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn checked(command: &mut Command) {
    let result = command.output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn descriptors_reject_traversal_duplicates_missing_hashes_and_invalid_sizes() {
    let hash = "a".repeat(64);
    for line in [
        format!("{hash} 1 ../bad.tar"),
        format!("{hash} invalid good.tar"),
        "bad 1 good.tar".into(),
        format!("{hash} 1 good.tar\n {hash} 1 good.tar"),
    ] {
        assert!(components(&format!("Source: probe\nChecksums-Sha256:\n {line}\n")).is_err());
    }
    assert!(fields("Source: a\nSource: b\n").is_err());
    let text = format!(
        "-----BEGIN PGP SIGNED MESSAGE-----\nHash: SHA512\n\nSource: probe\nChecksums-Sha256:\n {hash} 12 good.tar\n\n-----BEGIN PGP SIGNATURE-----\nignored\n"
    );
    assert_eq!(components(&text).unwrap()[0].size, 12);
}

#[test]
#[ignore = "requires native dpkg-deb; uses only local fixture archives"]
fn native_descriptor_collects_actual_outputs_including_optional_binaries() {
    let root = tempfile::tempdir().unwrap();
    let debian = root.path().join("bundle/source/debian");
    fs::create_dir_all(&debian).unwrap();
    fs::write(debian.join("control"), "Source: native-source\n\nPackage: native-bin\nArchitecture: all\nDescription: Main output\n\nPackage: native-dev\nArchitecture: all\nDescription: Optional output\n\nPackage: native-foreign\nArchitecture: arm64\nDescription: Foreign output\n").unwrap();
    fs::write(
        debian.join("changelog"),
        "native-source (1.0-1) unstable; urgency=medium\n",
    )
    .unwrap();
    let recipe = Recipe::parse(Path::new("native.debscript"), "pkgname='native-source'\nsource='native-source'\nfrom='sid'\npackage.optional=['native-dev']\n").unwrap();
    let mut packaging =
        makedebpkg::sources_debian::adapt(root.path(), "bundle", &recipe, &[], "trixie").unwrap();
    assert!(packaging.discover_binaries);
    let artifacts = root.path().join("artifacts");
    fs::create_dir(&artifacts).unwrap();
    for name in ["native-bin", "native-dev", "native-bin-dbgsym"] {
        let tree = root.path().join(name);
        fs::create_dir_all(tree.join("DEBIAN")).unwrap();
        fs::write(tree.join("DEBIAN/control"), format!("Package: {name}\nSource: native-source\nVersion: {}\nArchitecture: all\nMaintainer: Test <test@example.invalid>\nDescription: Fixture\n", packaging.version)).unwrap();
        checked(
            Command::new("dpkg-deb")
                .args(["--build", "--root-owner-group"])
                .arg(tree)
                .arg(artifacts.join(format!("{name}_{}_all.deb", packaging.version))),
        );
    }
    let found =
        makedebpkg::backends::debian::collect(&artifacts, &packaging, "amd64", None).unwrap();
    assert_eq!(found.packages.len(), 2);
    assert!(found.packages.iter().any(|path| {
        path.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("native-dev_")
    }));
    assert_eq!(found.debug_packages.len(), 1);
    packaging.discover_binaries = false;
    packaging.binaries = vec!["native-bin".into()];
    let explicit =
        makedebpkg::backends::debian::collect(&artifacts, &packaging, "amd64", None).unwrap();
    assert_eq!(explicit.packages.len(), 2);
    packaging.optional_binaries = vec!["native-foreign".into()];
    let selected =
        makedebpkg::backends::debian::collect(&artifacts, &packaging, "amd64", None).unwrap();
    assert_eq!(selected.packages.len(), 1);
    assert_eq!(selected.debug_packages.len(), 1);
}

fn repository(root: &Path) -> PathBuf {
    let key = root.join("archive.gpg");
    fs::write(&key, b"fixture key data").unwrap();
    let hash = makedebpkg::output::digest(&key).unwrap();
    let recipe = root.join("probe-repo.debscript");
    fs::write(&recipe, format!("pkgname = 'probe-repo'\npkgver = '1.0'\nsource = 'repository'\ntype = 'repository'\narch = ['all']\n[repository]\nuri = 'https://example.invalid/debian/'\nsuites = ['trixie-fastforward', 'trixie-fastforward-security', 'trixie-fastforward-updates', 'trixie-fastforward-backports']\ncomponents = ['main']\nkey = 'archive.gpg'\nkey_sha256 = '{hash}'\npin_priority = 100\npackages = ['probe: Test application']\n")).unwrap();
    recipe
}

#[test]
fn repository_payload_has_scoped_key_pin_100_and_discovery_metadata() {
    let root = tempfile::tempdir().unwrap();
    let path = repository(root.path());
    let recipe = Recipe::load(&path).unwrap();
    let output = root.path().join("output");
    let packaging = makedebpkg::repository::prepare(&path, &recipe, "trixie", &output).unwrap();
    assert_eq!(packaging.version, "1.0-makedebpkg1");
    let control = fs::read_to_string(packaging.directory.join("control")).unwrap();
    assert!(control.contains("\n Installs APT repository configuration"));
    let overrides =
        fs::read_to_string(packaging.directory.join("probe-repo.lintian-overrides")).unwrap();
    assert!(
        overrides
            .contains("package-installs-apt-sources [etc/apt/sources.list.d/probe-repo.sources]")
    );
    assert!(
        overrides
            .contains("package-installs-apt-preferences [etc/apt/preferences.d/probe-repo.pref]")
    );
    let payload = output.join("source/debian/payload");
    let sources =
        fs::read_to_string(payload.join("etc/apt/sources.list.d/probe-repo.sources")).unwrap();
    assert!(sources.contains("Signed-By: /usr/share/keyrings/probe-repo.gpg"));
    let preference =
        fs::read_to_string(payload.join("etc/apt/preferences.d/probe-repo.pref")).unwrap();
    assert_eq!(preference.matches("Pin-Priority: 100").count(), 4);
    assert!(
        fs::read_to_string(payload.join("usr/share/debstall/apt-repositories/probe-repo.list"))
            .unwrap()
            .ends_with("probe: Test application\n")
    );
    fs::write(root.path().join("archive.gpg"), "corrupt").unwrap();
    assert!(
        makedebpkg::repository::write_tree(&path, &recipe, "trixie", &root.path().join("rejected"))
            .is_err()
    );
}

#[test]
fn repository_type_in_extra_dependencies_selects_apt_configuration_and_shared_groups() {
    use makedebpkg::{
        config::Config,
        planner::{Plan, local_dependencies},
    };
    let root = tempfile::tempdir().unwrap();
    let repository = repository(root.path());
    let renamed = root.path().join("mirror.debscript");
    fs::rename(repository, &renamed).unwrap();
    let ordinary = root.path().join("ordinary-repo.debscript");
    let main = root.path().join("main.debscript");
    let independent = root.path().join("independent.debscript");
    for (path, name, extra) in [
        (&ordinary, "ordinary-repo", ""),
        (
            &main,
            "main",
            "extramakedepends = ['ordinary-repo.debscript', 'mirror.debscript']\nextradepends = ['mirror.debscript']",
        ),
        (&independent, "independent", ""),
    ] {
        fs::write(path, format!("pkgname = '{name}'\nsource = 'https://example.invalid/source.git'\nfrom = 'git'\nsha256 = 'skip'\nbuildsystem = 'makefile'\narch = ['all']\n{extra}\n")).unwrap();
    }
    let options = Config {
        suite: Some("trixie".into()),
        architectures: vec!["amd64".into()],
        ..Config::default()
    };
    let plan = Plan::prepare(&[main.clone(), independent.clone()], &options).unwrap();
    assert_eq!(plan.groups.len(), 2);
    for (environment, jobs) in &plan.groups {
        if environment.repositories.is_empty() {
            assert_eq!(jobs.len(), 1);
            assert_eq!(jobs[0].path, independent);
        } else {
            assert_eq!(environment.repositories, vec![renamed.clone()]);
            assert_eq!(
                jobs.iter().map(|job| &job.path).collect::<Vec<_>>(),
                vec![&ordinary, &main]
            );
        }
    }
    let recipe = Recipe::load(&main).unwrap();
    assert_eq!(local_dependencies(&main, &recipe).unwrap(), vec![ordinary]);
    // The configuration is selected by type, not by a filename suffix.
    assert_eq!(recipe.extradepends, vec!["mirror.debscript"]);
}

#[test]
fn debian_coinstallability_preserves_upstream_unless_explicitly_overridden() {
    for (field, architecture, expected) in [
        ("", "any", Some("foreign")),
        ("coinstallable = true", "any", Some("same")),
        ("coinstallable = false", "any", Some("no")),
        (
            "coinstallable = true\n[package.native-probe]\ncoinstallable = false",
            "all",
            Some("no"),
        ),
        ("coinstallable = true", "all", None),
    ] {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("native.debscript");
        fs::write(
            &path,
            format!("pkgname = 'native-probe'\nsource = 'native-probe'\nfrom = 'sid'\n{field}\n"),
        )
        .unwrap();
        let recipe = Recipe::load(&path).unwrap();
        let bundle = root.path().join("bundle");
        fs::create_dir_all(bundle.join("source/debian")).unwrap();
        let debian = bundle.join("source/debian");
        fs::write(debian.join("control"), format!("Source: native-probe\n\nPackage: native-probe\nArchitecture: {architecture}\nMulti-Arch: foreign\nDescription: Native test\n")).unwrap();
        fs::write(
            debian.join("changelog"),
            "native-probe (1.0-1) unstable; urgency=medium\n",
        )
        .unwrap();
        let result =
            makedebpkg::sources_debian::adapt(root.path(), "bundle", &recipe, &[], "trixie");
        if let Some(expected) = expected {
            result.unwrap();
            let control = fs::read_to_string(debian.join("control")).unwrap();
            assert!(
                control.contains(&format!("Multi-Arch: {expected}\n")),
                "{control}"
            );
            assert_eq!(control.matches("Multi-Arch:").count(), 1);
        } else {
            assert!(result.is_err());
        }
    }
}

#[test]
fn repository_and_debian_sources_install_only_declared_maintainer_scripts() {
    let root = tempfile::tempdir().unwrap();
    let content = "#!/bin/sh\nset -e\n# custom postinst\n#DEBHELPER#\nexit 0\n";
    fs::write(root.path().join("postinst"), content).unwrap();
    let path = repository(root.path());
    let mut recipe = Recipe::load(&path).unwrap();
    recipe.scripts.postinst = Some("postinst".into());
    let generated =
        makedebpkg::repository::prepare(&path, &recipe, "trixie", &root.path().join("repo-output"))
            .unwrap();
    assert_eq!(
        fs::read_to_string(generated.directory.join("probe-repo.postinst")).unwrap(),
        content
    );

    let path = root.path().join("native.debscript");
    fs::write(&path, "pkgname = 'native-probe'\nsource = 'native-probe'\nfrom = 'sid'\n[scripts]\npostinst = 'postinst'\n").unwrap();
    let recipe = Recipe::load(&path).unwrap();
    let bundle = root.path().join("bundle");
    let inputs = makedebpkg::sources::snapshot_recipe(&path, &recipe, &bundle).unwrap();
    let debian = bundle.join("source/debian");
    fs::create_dir_all(&debian).unwrap();
    fs::write(debian.join("control"), "Source: native-probe\nBuild-Depends: debhelper-compat (= 13)\n\nPackage: native-probe\nArchitecture: all\nDescription: Native test\n").unwrap();
    fs::write(
        debian.join("changelog"),
        "native-probe (1.0-1) unstable; urgency=medium\n",
    )
    .unwrap();
    fs::write(debian.join("native-probe.postinst"), "upstream postinst").unwrap();
    fs::write(debian.join("native-probe.prerm"), "upstream prerm").unwrap();
    fs::write(debian.join("rules"), "upstream rules").unwrap();
    fs::write(root.path().join("postinst"), "changed after snapshot").unwrap();
    makedebpkg::sources_debian::adapt(root.path(), "bundle", &recipe, &inputs, "trixie").unwrap();
    assert_eq!(
        fs::read_to_string(debian.join("native-probe.postinst")).unwrap(),
        content
    );
    assert_eq!(
        fs::read_to_string(debian.join("native-probe.prerm")).unwrap(),
        "upstream prerm"
    );
    assert_eq!(
        fs::read_to_string(debian.join("rules")).unwrap(),
        "upstream rules"
    );
}

#[test]
#[ignore = "requires native Debian, network and Linux namespace permissions"]
fn native_cargo_dkms_debian_and_repository_share_a_session() {
    use makedebpkg::{
        config::Config,
        planner::Plan,
        sources::{GitRemote, GitSource},
    };
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    let origin = root.path().join("origin");
    fs::create_dir(&origin).unwrap();
    for directory in ["cargo/src", "dkms"] {
        fs::create_dir_all(origin.join(directory)).unwrap();
    }
    fs::write(
        origin.join("cargo/Cargo.toml"),
        "[package]\nname = 'cargo-probe'\nversion = '1.0.0'\nedition = '2021'\n",
    )
    .unwrap();
    fs::write(
        origin.join("cargo/Cargo.lock"),
        "version = 3\n\n[[package]]\nname = 'cargo-probe'\nversion = '1.0.0'\n",
    )
    .unwrap();
    fs::write(origin.join("cargo/src/main.rs"), "fn main() { println!(\"{}\", env!(\"CI_VERSION\")); }\n#[test] fn works() { assert_eq!(2 + 2, 4); }\n").unwrap();
    fs::write(origin.join("dkms/dkms.conf"), "PACKAGE_NAME=probe\nPACKAGE_VERSION=old\nBUILT_MODULE_NAME[0]=probe\nDEST_MODULE_LOCATION[0]=/updates\nAUTOINSTALL=yes\n").unwrap();
    fs::write(
        origin.join("dkms/probe.c"),
        "/* Tiny DKMS packaging fixture; no kernel compilation. */\n",
    )
    .unwrap();
    checked(
        Command::new("git")
            .arg("-C")
            .arg(&origin)
            .args(["init", "-q", "-b", "main"]),
    );
    checked(
        Command::new("git")
            .arg("-C")
            .arg(&origin)
            .args(["add", "."]),
    );
    checked(Command::new("git").arg("-C").arg(&origin).args([
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-qm",
        "fixtures",
    ]));
    let cargo = root.path().join("cargo-probe.debscript");
    fs::write(&cargo, "pkgname = 'cargo-probe'\npkgver = '1.0.0'\nsource = 'https://example.invalid/origin.git'\nfrom = 'git'\nsha256 = 'skip'\nbuildsystem = 'cargo'\nsourcedir = 'cargo'\narch = ['any']\n").unwrap();
    let dkms = root.path().join("probe-dkms.debscript");
    fs::write(&dkms, "pkgname = 'probe-dkms'\npkgver = '1.0'\nsource = 'https://example.invalid/origin.git'\nfrom = 'git'\nsha256 = 'skip'\ntype = 'dkms'\ndkms_name = 'probe'\ndkms_config = 'dkms/dkms.conf'\ndkms_sources = ['dkms/probe.c']\narch = ['all']\n").unwrap();
    let native = root.path().join("native-probe-1.0");
    fs::create_dir_all(native.join("debian/source")).unwrap();
    fs::write(native.join("message"), "native source\n").unwrap();
    fs::write(native.join("debian/source/format"), "3.0 (native)\n").unwrap();
    fs::write(native.join("debian/control"), "Source: native-probe\nSection: misc\nPriority: optional\nMaintainer: Test <test@example.invalid>\nBuild-Depends: debhelper-compat (= 13)\nRules-Requires-Root: no\n\nPackage: native-probe\nArchitecture: all\nDepends: ${misc:Depends}\nDescription: Native source probe\n").unwrap();
    fs::write(native.join("debian/changelog"), "native-probe (1.0) unstable; urgency=medium\n\n  * Fixture.\n\n -- Test <test@example.invalid>  Thu, 01 Jan 1970 00:00:00 +0000\n").unwrap();
    fs::write(native.join("debian/rules"), "#!/usr/bin/make -f\n%:\n\tdh $@\noverride_dh_auto_configure:\noverride_dh_auto_build:\noverride_dh_auto_test:\noverride_dh_auto_install:\n\tinstall -Dm644 message debian/native-probe/usr/share/native-probe/message\n").unwrap();
    fs::set_permissions(
        native.join("debian/rules"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    checked(
        Command::new("dpkg-source")
            .arg("-b")
            .arg(&native)
            .current_dir(root.path()),
    );
    let debian = root.path().join("native-probe.debscript");
    fs::write(
        &debian,
        "pkgname = 'native-probe'\nsource = 'native-probe_1.0.dsc'\narch = ['all']\n",
    )
    .unwrap();
    let repository = repository(root.path());
    let cache_dir = std::env::var_os("MAKEDEBPKG_TEST_CACHE")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.path().join("cache"));
    let config = Config {
        suite: Some("trixie".into()),
        architectures: vec!["amd64".into()],
        cache_dir: Some(cache_dir),
        ..Config::default()
    };
    let plan = Plan::prepare(&[cargo, dkms, debian, repository], &config).unwrap();
    assert_eq!(plan.groups.len(), 1);
    let executable = std::env::var_os("MAKEDEBPKG_TEST_ENGINE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_makedebpkg")));
    let result = makedebpkg::engine::run_with_sources(
        &plan,
        &config,
        &root.path().join("output"),
        &executable,
        |job| {
            let mut source = GitSource::from_recipe(&job.recipe)?;
            source.remote = GitRemote::Local(origin.clone());
            Ok(source)
        },
    )
    .unwrap();
    assert_eq!(result.len(), 4);
    let extracted = root.path().join("extracted");
    for package in result {
        checked(
            Command::new("dpkg-deb")
                .arg("-x")
                .arg(&package)
                .arg(&extracted),
        );
    }
    let executed = Command::new(extracted.join("usr/bin/cargo-probe"))
        .output()
        .unwrap();
    assert!(executed.status.success());
    assert_eq!(executed.stdout, b"1.0.0\n");
    assert!(
        extracted
            .join("usr/src/probe-1.0-makedebpkg1/dkms.conf")
            .is_file()
    );
    assert!(extracted.join("usr/share/native-probe/message").is_file());
    assert!(
        extracted
            .join("etc/apt/preferences.d/probe-repo.pref")
            .is_file()
    );
    let cache = config
        .cache_dir
        .as_ref()
        .unwrap()
        .join("apt/debian-v1-trixie-amd64-base");
    let before = fs::read(cache.join("metadata/indexes.success")).unwrap();
    let again = makedebpkg::engine::run_with_sources(
        &plan,
        &config,
        &root.path().join("output"),
        &executable,
        |job| {
            let mut source = GitSource::from_recipe(&job.recipe)?;
            source.remote = GitRemote::Local(origin.clone());
            Ok(source)
        },
    )
    .unwrap();
    assert_eq!(again.len(), 4);
    assert_eq!(
        fs::read(cache.join("metadata/indexes.success")).unwrap(),
        before,
        "reading fresh indexes must not renew their lifetime"
    );
}

#[test]
#[ignore = "requires native Debian tools, namespace permissions and the real recipes repository"]
fn native_real_repository_packages_pass_lintian_and_preserve_configuration() {
    let root = tempfile::tempdir().unwrap();
    let recipes =
        PathBuf::from(std::env::var_os("MAKEDEBPKG_RECIPES").expect("recipes repository"));
    let engine = PathBuf::from(std::env::var_os("MAKEDEBPKG_TEST_ENGINE").expect("engine binary"));
    let cache = PathBuf::from(
        std::env::var_os("MAKEDEBPKG_TEST_CACHE")
            .unwrap_or_else(|| root.path().join("cache").into_os_string()),
    );
    let names = [
        "debian-backports-repo",
        "debian-fastforward-repo",
        "brave-repo",
        "vscodium-repo",
        "nvidia-repo",
    ];
    let mut command = Command::new(&engine);
    command
        .args([
            "--suite",
            "trixie",
            "--arch",
            "amd64",
            "--lintian",
            "--cache-dir",
        ])
        .arg(&cache)
        .arg("--output-dir")
        .arg(root.path().join("output"));
    for name in names {
        command.arg(
            recipes
                .join("packages")
                .join(name)
                .join(format!("{name}.debscript")),
        );
    }
    let result = command.output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let paths = String::from_utf8(result.stdout).unwrap();
    assert_eq!(paths.lines().count(), 5);
    for path in paths.lines() {
        let extracted = root.path().join(Path::new(path).file_stem().unwrap());
        checked(Command::new("dpkg-deb").arg("-x").arg(path).arg(&extracted));
        let control = extracted.join("control");
        checked(Command::new("dpkg-deb").arg("-e").arg(path).arg(&control));
        let metadata = fs::read_to_string(control.join("control")).unwrap();
        let name = fields(&metadata).unwrap()["Package"].clone();
        assert!(metadata.contains("X-Debstall-Kind: repository"));
        assert!(metadata.contains("X-Debstall-Engine: makedebpkg-rs"));
        assert!(metadata.contains("debscript"));
        let sources =
            fs::read_to_string(extracted.join(format!("etc/apt/sources.list.d/{name}.sources")))
                .unwrap();
        assert!(sources.contains("Signed-By:"));
        if name == "debian-backports-repo" || name == "debian-fastforward-repo" {
            let pin =
                fs::read_to_string(extracted.join(format!("etc/apt/preferences.d/{name}.pref")))
                    .unwrap();
            assert_eq!(
                pin.matches("Pin-Priority: 100").count(),
                if name == "debian-fastforward-repo" {
                    4
                } else {
                    1
                }
            );
        }
        if name == "nvidia-repo" {
            assert!(sources.contains("debian13/x86_64/"));
            assert!(sources.contains("Suites: ./"));
        }
    }
    // Both NVIDIA variants are data packages; inspect the bookworm payload with
    // the same native Debian tools without bootstrapping a second distribution.
    let recipe_path = recipes.join("packages/nvidia-repo/nvidia-repo.debscript");
    let recipe = Recipe::load(&recipe_path).unwrap();
    let generated = makedebpkg::repository::prepare(
        &recipe_path,
        &recipe,
        "bookworm",
        &root.path().join("bookworm"),
    )
    .unwrap();
    makedebpkg::metadata::require_repositories(
        &generated.directory.join("control"),
        &["probe-repo".into()],
    )
    .unwrap();
    checked(
        Command::new("dpkg-buildpackage")
            .args(["-b", "-us", "-uc", "-d"])
            .current_dir(generated.directory.parent().unwrap()),
    );
    let archive = root
        .path()
        .join("bookworm/nvidia-repo_1.1-makedebpkg5_all.deb");
    checked(
        Command::new("lintian")
            .args(["--fail-on", "error"])
            .arg(&archive),
    );
    let metadata = Command::new("dpkg-deb")
        .arg("--field")
        .arg(&archive)
        .arg("X-Debstall-Required-Repositories")
        .output()
        .unwrap();
    assert!(metadata.status.success());
    assert_eq!(
        String::from_utf8_lossy(&metadata.stdout).trim(),
        "probe-repo"
    );
    let extracted = root.path().join("bookworm-extracted");
    checked(
        Command::new("dpkg-deb")
            .arg("-x")
            .arg(&archive)
            .arg(&extracted),
    );
    let sources =
        fs::read_to_string(extracted.join("etc/apt/sources.list.d/nvidia-repo.sources")).unwrap();
    assert!(sources.contains("debian12/x86_64/"));
    assert_eq!(
        makedebpkg::output::digest(&extracted.join("usr/share/keyrings/nvidia-repo.gpg")).unwrap(),
        recipe.repository.unwrap().resolved("bookworm").key_sha256
    );
}

#[test]
fn repository_versions_include_epoch() {
    let root = tempfile::tempdir().unwrap();
    let path = repository(root.path());
    let text = fs::read_to_string(&path).unwrap().replace(
        "pkgname = 'probe-repo'",
        "pkgname = 'probe-source'\npackages = ['probe-repo']",
    );
    fs::write(&path, text).unwrap();
    let mut recipe = Recipe::load(&path).unwrap();
    recipe.epoch = Some(2);
    let generated =
        makedebpkg::repository::prepare(&path, &recipe, "trixie", &root.path().join("output"))
            .unwrap();
    assert_eq!(generated.version, "2:1.0-makedebpkg1");
    assert_eq!(generated.source_name, "probe-source");
    assert_eq!(generated.binaries, ["probe-repo"]);
    assert!(
        fs::read_to_string(generated.directory.join("changelog"))
            .unwrap()
            .starts_with("probe-source (2:1.0-makedebpkg1)")
    );
}

#[test]
fn debian_source_epoch_is_inherited_or_explicitly_replaced() {
    for (index, epoch, expected) in [
        (0, None, "2:1.0-1+makedebpkg1"),
        (1, Some(3), "3:1.0-1+makedebpkg1"),
        (2, Some(0), "1.0-1+makedebpkg1"),
    ] {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("probe.debscript");
        fs::write(&path, "pkgname = 'probe'\nsource = 'probe'\nfrom = 'sid'\n").unwrap();
        let mut recipe = Recipe::load(&path).unwrap();
        recipe.epoch = epoch;
        let bundle = format!("bundle-{index}");
        let debian = root.path().join(&bundle).join("source/debian");
        fs::create_dir_all(&debian).unwrap();
        fs::write(debian.join("control"), "Source: probe\nBuild-Depends: debhelper-compat (= 13)\n\nPackage: probe\nArchitecture: all\nDescription: Epoch fixture\n").unwrap();
        fs::write(
            debian.join("changelog"),
            "probe (2:1.0-1) unstable; urgency=medium\n",
        )
        .unwrap();
        let generated =
            makedebpkg::sources_debian::adapt(root.path(), &bundle, &recipe, &[], "trixie")
                .unwrap();
        assert_eq!(generated.version, expected);
        assert!(
            fs::read_to_string(debian.join("changelog"))
                .unwrap()
                .starts_with(&format!("probe ({expected})"))
        );
    }
}
