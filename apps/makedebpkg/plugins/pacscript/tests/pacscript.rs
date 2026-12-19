// SPDX-License-Identifier: GPL-3.0-or-later
use makedebpkg::{config::Config, debscript::Recipe, planner::Plan};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn core_binary() -> PathBuf {
    std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("makedebpkg")
}

#[test]
fn split_metadata_uses_static_overrides_and_own_version_relations() {
    let source = r#"pkgbase=toolchain
pkgname=(compiler sources)
pkgver=1.2
pkgrel=3
arch=(amd64 i386)
depends=(libc6)
package_compiler() {
  pkgdesc='Compiler tools'
  depends=("sources=${pkgver}-pacstall${pkgrel}" "sources>=${pkgver}-pacscript${pkgrel}" "sources<=${pkgver}-makedebpkg${pkgrel}" "external=1-pacstall1")
  printf compiler
}
package_sources() {
  arch=(all)
  autodepends=false
  printf sources
}
"#;
    let recipe = Recipe::parse(Path::new("toolchain.pacscript"), source).unwrap();
    assert_eq!(recipe.pkgname, "toolchain");
    assert_eq!(recipe.primary_packages(), ["compiler", "sources"]);
    assert!(recipe.optional_packages.is_empty());
    assert!(recipe.optional_groups.is_empty());
    assert_eq!(
        recipe.package["compiler"].depends,
        [
            "sources (= 1.2-makedebpkg3)",
            "sources (>= 1.2-makedebpkg3)",
            "sources (<= 1.2-makedebpkg3)",
            "external (= 1-pacstall1)"
        ]
    );
    assert_eq!(recipe.package["sources"].depends, ["libc6"]);
    assert!(recipe.depends.is_empty());
}

#[test]
fn unsupported_sources_and_metadata_fail_before_cache_creation() {
    for suffix in [
        "source=(https://example.org/a.tar.gz)",
        "source=(git+http://example.org/a.git)\nsha256sums=(SKIP)",
        "source=(git+https://example.org/a.git#commit=short)\nsha256sums=(SKIP)",
        "pacdeps_debian=(libc6)",
        "BASH_ENV=/tmp/injected",
        "source=(../outside)\nsha256sums=(SKIP)",
        "source=(https://example.org/a)\nsha256sums=(invalid)",
    ] {
        let source = format!("pkgname=probe\npkgver=1\npackage() {{ :; }}\n{suffix}\n");
        assert!(
            Recipe::parse(Path::new("probe.pacscript"), &source).is_err(),
            "{suffix}"
        );
    }
}

#[test]
fn ubuntu_variants_are_ignored_and_debian_selectors_remain_effective() {
    let source = r#"pkgname=probe
pkgver=1
compatible=(ubuntu:noble debian:trixie)
incompatible=(ubuntu:jammy)
depends=(libc6)
depends_ubuntu=($(must_not_execute))
depends_noble=(ubuntu-only)
source_ubuntu_amd64=(git+https://example.invalid/ubuntu.git)
sha512sums_noble=(unsupported-on-ubuntu)
package() { :; }
"#;
    let recipe = Recipe::parse(Path::new("probe.pacscript"), source).unwrap();
    assert_eq!(recipe.target.as_deref(), Some("trixie"));
    assert_eq!(recipe.package["probe"].depends, ["libc6"]);
    let program = makedebpkg_pacscript::pacscript::parse(source).unwrap();
    assert!(
        program
            .sources(Some("amd64"), Some("trixie"))
            .unwrap()
            .is_empty()
    );
    assert!(!program.declarations().contains("must_not_execute"));
    let generic = source.replace("ubuntu:noble debian:trixie", "ubuntu:noble debian");
    assert!(
        Recipe::parse(Path::new("probe.pacscript"), &generic)
            .unwrap()
            .target
            .is_none()
    );
    for selector in ["ubuntu:noble", "*:*", "debian:"] {
        assert!(
            Recipe::parse(
                Path::new("probe.pacscript"),
                &format!("pkgname=probe\npkgver=1\ncompatible=({selector})\npackage() {{ :; }}\n")
            )
            .is_err()
        );
    }
}

#[test]
fn external_connection_is_accepted_without_affecting_translation() {
    let base = "pkgname=probe\npkgver=1\npackage() { :; }\n";
    for value in ["true", "false", "ignored"] {
        let recipe = Recipe::parse(
            Path::new("probe.pacscript"),
            &format!("{base}external_connection={value}\n"),
        )
        .unwrap();
        assert_eq!(recipe.binary_names(), ["probe"]);
    }
}

#[test]
fn detailed_translation_errors_use_the_french_catalog() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("invalid.pacscript");
    fs::write(&path, "touch must-not-exist\n").unwrap();
    let output = Command::new(core_binary())
        .arg("--validate")
        .arg(path)
        .env("LC_ALL", "fr_FR.UTF-8")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(text.contains("affectations statiques"), "{text}");
    assert!(!text.contains("pacscript.static_scope"), "{text}");
    assert!(!root.path().join("must-not-exist").exists());
}

#[test]
fn target_variants_resolve_dependencies_names_and_package_overrides_before_grouping() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("probe.pacscript");
    fs::write(
        &path,
        r#"pkgname=probe
pkgver=1
compatible=(debian:bookworm debian:trixie ubuntu:noble)
incompatible=(debian:12)
depends=(libc6)
depends_amd64=(libgcc-s1)
depends_debian=(zlib1g)
depends_trixie=(libzstd1)
depends_debian_amd64=(libstdc++6)
depends_trixie_amd64=(liblzma5)
gives_debian=probe-generic
gives_trixie_amd64=probe-target
makedepends_trixie=(make)
package() {
  pkgdesc='Generic description'
  pkgdesc_trixie='Target description'
  depends+=(bash)
  test "${depends[1]}" = bash
}
"#,
    )
    .unwrap();
    let config = Config {
        suite: Some("trixie".into()),
        architectures: vec!["amd64".into(), "arm64".into()],
        ..Config::default()
    };
    let plan = Plan::prepare(std::slice::from_ref(&path), &config).unwrap();
    assert_eq!(plan.groups.len(), 2);
    for (environment, jobs) in &plan.groups {
        let recipe = &jobs[0].recipe;
        let name = if environment.architecture == "amd64" {
            "probe-target"
        } else {
            "probe-generic"
        };
        assert_eq!(recipe.binary_names(), [name]);
        assert_eq!(
            recipe.package[name].pkgdesc.as_deref(),
            Some("Target description")
        );
        let dependencies = &recipe.package[name].depends;
        assert_eq!(dependencies[..2], ["libc6", "bash"]);
        assert!(dependencies.contains(&"zlib1g".into()));
        assert_eq!(
            dependencies.contains(&"liblzma5".into()),
            environment.architecture == "amd64"
        );
        assert!(recipe.makedepends.contains(&"make".into()));
    }
    let denied = Config {
        suite: Some("bookworm".into()),
        ..config
    };
    assert!(Plan::prepare(&[path], &denied).is_err());
}

#[test]
fn source_variants_follow_architecture_and_distribution_precedence() {
    let program = makedebpkg_pacscript::pacscript::parse("source=(base.tar)\nsha256sums=(SKIP)\nsource_amd64=(arch.tar)\nsha256sums_amd64=(SKIP)\nsource_debian=(debian.tar)\nsha256sums_debian=(SKIP)\nsource_trixie=(suite.tar)\nsha256sums_trixie=(SKIP)\nsource_debian_amd64=(debian-arch.tar)\nsha256sums_debian_amd64=(SKIP)\nsource_trixie_amd64=(suite-arch.tar)\nsha256sums_trixie_amd64=(SKIP)\n").unwrap();
    assert_eq!(
        program
            .sources(Some("amd64"), Some("trixie"))
            .unwrap()
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        [
            "base.tar",
            "arch.tar",
            "debian.tar",
            "suite.tar",
            "debian-arch.tar",
            "suite-arch.tar"
        ]
    );
    assert_eq!(
        program.sources(Some("i386"), Some("trixie")).unwrap().len(),
        3
    );
}

#[test]
fn shell_helpers_and_late_global_literals_are_preserved_but_dynamic_metadata_is_refused() {
    let source = "package() { work=$(helper); printf '%s' \"$work\"; }\nhelper() { printf '%s' data; }\npkgname=probe\npkgver=1\n";
    assert!(Recipe::parse(Path::new("probe.pacscript"), source).is_ok());
    for package in [
        "package() { helper; depends=(libc6); }",
        "package() { pkgver=2; :; }",
        "package() { depends=($(helper)); :; }",
    ] {
        assert!(
            Recipe::parse(
                Path::new("probe.pacscript"),
                &format!("pkgname=probe\npkgver=1\n{package}\n")
            )
            .is_err()
        );
    }
}

#[test]
fn planning_mixed_recipes_orders_prerequisites_without_running_functions() {
    let root = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join("helper.pacscript"),
        "pkgname=helper\npkgver=1\narch=(all)\npackage() { touch must-not-exist; }\n",
    )
    .unwrap();
    let recipe = root.path().join("consumer.debscript");
    fs::write(&recipe, "pkgname='consumer'\nsource='consumer'\nfrom='sid'\nextramakedepends=['helper.pacscript']\n").unwrap();
    let config = Config {
        suite: Some("trixie".into()),
        architectures: vec!["amd64".into()],
        cache_dir: Some(root.path().join("cache")),
        ..Config::default()
    };
    let plan = Plan::prepare(&[recipe], &config).unwrap();
    let jobs = plan.groups.values().next().unwrap();
    assert_eq!(
        jobs.iter()
            .map(|j| j.recipe.pkgname.as_str())
            .collect::<Vec<_>>(),
        ["helper", "consumer"]
    );
    assert!(!root.path().join("cache").exists());
    assert!(!root.path().join("must-not-exist").exists());
}

#[test]
#[ignore = "requires native Debian, network and Linux namespace permissions"]
fn native_pacscript_translation_uses_common_sessions_and_packaging() {
    let root = tempfile::tempdir().unwrap();
    // Tiny source archive, checked before prepare. No external project build.
    let upstream = root.path().join("upstream");
    fs::create_dir(&upstream).unwrap();
    fs::write(upstream.join("message"), "verified payload\n").unwrap();
    checked(
        Command::new("tar")
            .args(["-czf"])
            .arg(root.path().join("payload.tar.gz"))
            .arg("-C")
            .arg(&upstream)
            .arg("."),
    );
    let sum = makedebpkg::output::digest(&root.path().join("payload.tar.gz")).unwrap();
    let helper = root.path().join("helper.pacscript");
    fs::write(
        &helper,
        format!(
            r#"pkgname=translator-helper
pkgver=1
arch=(all)
external_connection=false
makedepends=(hello)
limit_kver='>=0'
source=(payload.tar.gz)
sha256sums=({sum})
prepare() {{
  test "$(id -u)" != 0 || {{ echo 'unexpected root build user' >&2; return 1; }}
  test "$(cat message)" = 'verified payload' || {{ echo 'source digest/extraction mismatch' >&2; return 1; }}
  test ! -e /tmp/translator-session-marker || {{ echo 'session marker unexpectedly survived' >&2; return 1; }}
  touch /tmp/translator-session-marker
  has_command sh
  ! has_command makedebpkg-missing-test-command
  is_function package
  is_apt_package_installed 'bash>=1'
  is_apt_package_installed hello
  ! is_package_installed bash
  helper_values=(one 'two words')
  is_array helper_values
  array.contains helper_values 'two words'
  ! array.contains helper_values absent
  download https://deb.debian.org/debian/README downloaded-readme
  test -s downloaded-readme
  fancy_message info 'Verified helper %s' payload
  state=ready
}}
build() {{ test "$state" = ready; printf built > BUILT; }}
check() {{ test -f BUILT; printf checked > CHECKED; }}
package() {{
  test -f CHECKED
  install -Dm644 message "$pkgdir/usr/share/translator-helper/message"
  printf '%s' "$srcdir" > "$pkgdir/usr/share/translator-helper/build-root"
}}
post_install() {{ touch /tmp/translator-installed; }}
"#
        ),
    )
    .unwrap();
    let split = root.path().join("split.pacscript");
    fs::write(&split, r#"pkgbase=translator-split
pkgname=(translator-app translator-data)
pkgver=2
arch=(amd64)
extradepends=(helper.pacscript)
prepare() {
  test -f /usr/share/translator-helper/message
  test -f /tmp/translator-session-marker
  test -f /tmp/translator-installed
  is_package_installed translator-helper
}
check() { test "$(cat /usr/share/translator-helper/message)" = 'verified payload'; }
package_translator-app() {
  depends=('translator-data=2-pacscript1')
  install -Dm644 /usr/share/translator-helper/build-root "$pkgdir/usr/share/translator-app/previous-root"
  printf '%s' "$srcdir" > "$pkgdir/usr/share/translator-app/build-root"
}
package_translator-data() {
  arch=(all)
  autodepends=false
  install -Dm644 /usr/share/translator-helper/message "$pkgdir/usr/share/translator-data/message"
}
"#).unwrap();
    // A declarative repository package proves that the same invocation accepts
    // both formats. Its metadata and publication use the existing Rust backend.
    fs::write(root.path().join("key.asc"), b"test key material").unwrap();
    let declarative = root.path().join("tiny-repo.debscript");
    let key_sum = makedebpkg::output::digest(&root.path().join("key.asc")).unwrap();
    fs::write(&declarative, format!("pkgname='tiny-repo'\npkgver='1'\nsource='repository'\ntype='repository'\narch=['all']\n[repository]\nuri='https://example.invalid/debian'\nsuites=['trixie']\ncomponents=['main']\nkey='key.asc'\nkey_sha256='{key_sum}'\n")).unwrap();
    let config = Config {
        suite: Some("trixie".into()),
        architectures: vec!["amd64".into()],
        cache_dir: Some(
            std::env::var_os("MAKEDEBPKG_TEST_CACHE")
                .map(PathBuf::from)
                .unwrap_or_else(|| root.path().join("cache")),
        ),
        ..Config::default()
    };
    let git_probe = root.path().join("git-probe.pacscript");
    fs::write(
        &git_probe,
        r#"pkgname=translator-probe-git
pkgver=1
arch=(all)
source=('demo::git+https://github.com/octocat/Hello-World.git#branch=master')
sha256sums=('SKIP')
makeconflicts=(hello)
checkconflicts=(hello)
custom_fields=('Build-Note: tiny source')
prepare() {
  ! is_apt_package_installed hello
  test -s demo/README
  test "$git_pkgver" = "$(git -C demo rev-parse --short=8 HEAD)"
  test "$(git -C demo remote get-url origin)" = 'https://github.com/octocat/Hello-World.git'
}
check() { test "$(id -u)" != 0; }
package() {
  install -Dm644 demo/README "$pkgdir/usr/share/translator-probe-git/README"
  git -C demo rev-parse HEAD > "$pkgdir/usr/share/translator-probe-git/commit"
}
"#,
    )
    .unwrap();
    let plan = Plan::prepare(&[split, git_probe, declarative], &config).unwrap();
    assert_eq!(plan.groups.len(), 1);
    let engine = std::env::var_os("MAKEDEBPKG_TEST_ENGINE")
        .map(PathBuf::from)
        .unwrap_or_else(core_binary);
    let packages = makedebpkg::engine::run_with_sources(
        &plan,
        &config,
        &root.path().join("output"),
        &engine,
        |_| panic!("PAC sources use their common Git acquisition directly"),
    )
    .unwrap();
    assert_eq!(packages.len(), 5);
    let extracted = root.path().join("extracted");
    for package in &packages {
        checked(
            Command::new("dpkg-deb")
                .arg("-x")
                .arg(package)
                .arg(&extracted),
        );
    }
    let commit =
        fs::read_to_string(extracted.join("usr/share/translator-probe-git/commit")).unwrap();
    let changelog = Command::new("gzip")
        .arg("-dc")
        .arg(extracted.join("usr/share/doc/translator-probe-git/changelog.Debian.gz"))
        .output()
        .unwrap();
    assert!(changelog.status.success());
    assert!(String::from_utf8_lossy(&changelog.stdout).contains(commit.trim()));
    let previous =
        fs::read_to_string(extracted.join("usr/share/translator-app/previous-root")).unwrap();
    let current =
        fs::read_to_string(extracted.join("usr/share/translator-app/build-root")).unwrap();
    assert_eq!(
        Path::new(&previous).ancestors().nth(3),
        Path::new(&current).ancestors().nth(3)
    );
    assert_ne!(previous, current);
    let app = packages
        .iter()
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("translator-app_")
        })
        .unwrap();
    let depends = Command::new("dpkg-deb")
        .arg("-f")
        .arg(app)
        .arg("Depends")
        .output()
        .unwrap();
    let depends = String::from_utf8(depends.stdout).unwrap();
    assert!(
        depends.contains("translator-data (= 2-makedebpkg1)"),
        "{depends}"
    );
    assert!(depends.contains("translator-helper"), "{depends}");
    let probe = packages
        .iter()
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("translator-probe-git_")
        })
        .unwrap();
    let field = Command::new("dpkg-deb")
        .arg("-f")
        .arg(probe)
        .arg("Build-Note")
        .output()
        .unwrap();
    assert!(field.status.success());
    assert_eq!(
        String::from_utf8(field.stdout).unwrap().trim(),
        "tiny source"
    );
    let helper = packages
        .iter()
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("translator-helper_")
        })
        .unwrap();
    let control = root.path().join("control");
    checked(Command::new("dpkg-deb").arg("-e").arg(helper).arg(&control));
    assert!(
        fs::read_to_string(control.join("postinst"))
            .unwrap()
            .contains("post_install")
    );
    let failure = root.path().join("failure.pacscript");
    fs::write(&failure, "pkgname=translator-failure\npkgver=1\narch=(all)\nextramakedepends=(helper.pacscript)\ncheck() { return 73; }\npackage() { printf 'check must prevent packaging'; }\n").unwrap();
    let failed_plan = Plan::prepare(&[failure], &config).unwrap();
    let failed_output = root.path().join("failed-output");
    let failure = makedebpkg::engine::run_with_sources(
        &failed_plan,
        &config,
        &failed_output,
        &engine,
        |_| panic!("no Git sources"),
    );
    assert!(failure.is_err());
    assert!(
        !failed_output.exists(),
        "a failed check must publish nothing"
    );
}
fn checked(command: &mut Command) {
    assert!(command.status().unwrap().success(), "{command:?}");
}

#[test]
fn pacscript_epoch_uses_common_model_and_matches_split_dependencies() {
    let source = "pkgbase=toolchain\npkgname=(compiler sources)\npkgver=1.2\nepoch=2\npackage_compiler() { depends=(\"sources=${pkgver}-pacstall1\"); :; }\npackage_sources() { :; }\n";
    let recipe = Recipe::parse(Path::new("toolchain.pacscript"), source).unwrap();
    assert_eq!(recipe.epoch, Some(2));
    assert_eq!(recipe.pkgver.as_deref(), Some("1.2"));
    assert_eq!(recipe.generated_version("1.2"), "2:1.2-makedebpkg1");
    assert_eq!(
        recipe.package["compiler"].depends,
        ["sources (= 2:1.2-makedebpkg1)"]
    );
    assert_eq!(
        makedebpkg::metadata::candidate(Path::new("toolchain.pacscript"), &recipe)
            .split('|')
            .nth(6),
        Some("2:1.2-makedebpkg1")
    );
}

#[test]
fn checksum_scope_is_sha256_sha512_or_skip_only() {
    for algorithm in ["sha384sums", "sha224sums", "sha1sums", "md5sums", "b2sums"] {
        let source = format!("pkgname=probe\npkgver=1\n{algorithm}=()\npackage() {{ :; }}\n");
        let error = Recipe::parse(Path::new("probe.pacscript"), &source)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains(algorithm) && error.contains("sha256sums"),
            "{error}"
        );
        let package = format!("pkgname=probe\npkgver=1\npackage() {{ {algorithm}=(); :; }}\n");
        assert!(Recipe::parse(Path::new("probe.pacscript"), &package).is_err());
    }
    let source = "pkgname=probe-git\npkgver=1\nsource=('repo::git+https://example.org/repo#branch=main')\nsha256sums=('SKIP')\npackage() { :; }\n";
    assert!(Recipe::parse(Path::new("probe.pacscript"), source).is_ok());
}

#[test]
fn external_plugin_prepares_debian_packaging_from_private_snapshots() {
    use makedebpkg::translator::{Operation, PROTOCOL_VERSION, Reply, Request, Response};
    use std::process::Stdio;

    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("probe.pacscript");
    let source = "pkgname=probe\npkgver=1\narch=(all)\nsource=(payload.txt)\nsha256sums=(SKIP)\npackage() { touch must-not-exist; }\n";
    fs::write(&path, source).unwrap();
    fs::write(root.path().join("payload.txt"), "payload").unwrap();

    let invoke = |operation| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_makedebpkg-translate-pacscript"))
            .current_dir(root.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        serde_json::to_writer(
            child.stdin.take().unwrap(),
            &Request {
                version: PROTOCOL_VERSION,
                operation,
            },
        )
        .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        let reply: Response = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(reply.version, PROTOCOL_VERSION);
        reply.result
    };

    let Reply::Recipe(recipe) = invoke(Operation::Translate {
        path: path.clone(),
        text: source.into(),
    }) else {
        panic!("translation failed");
    };
    let Reply::Recipe(recipe) = invoke(Operation::Resolve {
        recipe,
        suite: "trixie".into(),
        architecture: "amd64".into(),
    }) else {
        panic!("resolution failed");
    };
    let destination = root.path().join("prepared");
    let inputs = makedebpkg::sources::snapshot_recipe(&path, &recipe, &destination).unwrap();
    assert_eq!(inputs[0].field, "translator.source");
    fs::remove_file(root.path().join("payload.txt")).unwrap();
    let Reply::Packaging(packaging) = invoke(Operation::Prepare {
        recipe,
        destination: destination.clone(),
        inputs,
        suite: "trixie".into(),
        architecture: "amd64".into(),
        cache: root.path().join("cache"),
        ttl_seconds: 3600,
        refresh: false,
    }) else {
        panic!("preparation failed");
    };
    assert_eq!(packaging.binaries, ["probe"]);
    assert_eq!(packaging.version, "1-makedebpkg1");
    assert!(packaging.directory.join("rules").is_file());
    assert!(packaging.directory.join("pacscript-build.bash").is_file());
    assert!(!root.path().join("must-not-exist").exists());
}
