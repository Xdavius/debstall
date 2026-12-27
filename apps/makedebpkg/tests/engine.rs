// SPDX-License-Identifier: GPL-3.0-or-later

use makedebpkg::{
    config::Config,
    output::{Record, digest, publish},
    planner::Plan,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn config(root: &Path) -> Config {
    Config {
        suite: Some("trixie".into()),
        architectures: vec!["amd64".into()],
        cache_dir: Some(root.join("cache")),
        ..Config::default()
    }
}

fn recipe(root: &Path, name: &str, extra: &str) -> PathBuf {
    let path = root.join(format!("{name}.debscript"));
    fs::write(&path, format!("pkgname = '{name}'\npkgver = '1.0'\nsource = 'https://example.invalid/origin.git'\nfrom = 'git'\nsha256 = 'skip'\nbuildsystem = 'makefile'\narch = ['all']\n{extra}\n")).unwrap();
    path
}

#[test]
fn local_graph_orders_deduplicates_and_rejects_cycles() {
    let root = tempfile::tempdir().unwrap();
    let leaf = recipe(root.path(), "leaf", "");
    let middle = recipe(
        root.path(),
        "middle",
        "extramakedepends = ['leaf.debscript']",
    );
    let top = recipe(
        root.path(),
        "top",
        "extradepends = ['middle.debscript', 'leaf.debscript']",
    );
    let plan = Plan::prepare(&[top.clone(), leaf.clone()], &config(root.path())).unwrap();
    let jobs = plan.groups.values().next().unwrap();
    assert_eq!(
        jobs.iter().map(|job| &job.path).collect::<Vec<_>>(),
        vec![&leaf, &middle, &top]
    );
    recipe(root.path(), "leaf", "extradepends = ['top.debscript']");
    assert!(
        Plan::prepare(&[top], &config(root.path()))
            .unwrap_err()
            .contains("cycle")
    );
}

#[test]
fn incompatible_local_dependencies_fail_before_execution() {
    let root = tempfile::tempdir().unwrap();
    recipe(root.path(), "leaf", "debian_backports = true");
    let top = recipe(root.path(), "top", "extramakedepends = ['leaf.debscript']");
    assert!(
        Plan::prepare(&[top], &config(root.path()))
            .unwrap_err()
            .contains("same suite")
    );
    assert!(!root.path().join("cache").exists());
}

#[test]
fn extra_dependencies_select_the_format_by_extension_without_executing_pacscripts() {
    if makedebpkg::translator::executable("pacscript").is_none() {
        return;
    }
    use makedebpkg::planner::{RecipeFormat, local_dependencies};
    let root = tempfile::tempdir().unwrap();
    let leaf = recipe(root.path(), "leaf", "");
    let imperative = root.path().join("helper.pacscript");
    fs::write(
        &imperative,
        "pkgname=helper\npkgver=1\narch=(all)\npackage() { touch must-not-exist; }\n",
    )
    .unwrap();
    let top = recipe(
        root.path(),
        "top",
        "extramakedepends = ['helper.pacscript', 'leaf.debscript']\nextradepends = ['leaf.debscript', 'helper.pacscript']",
    );
    let options = config(root.path());
    let plan = Plan::prepare(std::slice::from_ref(&top), &options).unwrap();
    let jobs = plan.groups.values().next().unwrap();
    assert_eq!(
        jobs.iter().map(|job| &job.path).collect::<Vec<_>>(),
        vec![&imperative, &leaf, &top]
    );
    let parsed = &jobs.last().unwrap().recipe;
    assert_eq!(
        RecipeFormat::from_path(Path::new(&parsed.extramakedepends[0])).unwrap(),
        RecipeFormat::Translated("pacscript".into())
    );
    assert_eq!(
        RecipeFormat::from_path(Path::new(&parsed.extramakedepends[1])).unwrap(),
        RecipeFormat::Debscript
    );
    assert_eq!(
        local_dependencies(&top, parsed).unwrap(),
        vec![imperative.clone(), leaf.clone(), leaf, imperative.clone()]
    );
    let inputs = makedebpkg::sources::inspect_local_inputs(&top, parsed).unwrap();
    assert!(
        inputs
            .iter()
            .any(|input| input.field == "extramakedepends" && input.declared == "helper.pacscript")
    );
    assert!(
        inputs
            .iter()
            .any(|input| input.field == "extradepends" && input.declared == "helper.pacscript")
    );
    fs::write(&imperative, "touch must-not-exist\n").unwrap();
    assert!(
        Plan::prepare(&[top], &options)
            .unwrap_err()
            .to_lowercase()
            .contains("only static assignments")
    );
    assert!(!root.path().join("cache").exists());
    assert!(!root.path().join("output").exists());
    assert!(!root.path().join("must-not-exist").exists());
}

#[test]
fn extra_dependencies_reject_other_extensions_and_removed_fields() {
    use makedebpkg::debscript::Recipe;
    let base = "pkgname = 'probe'\nsource = 'https://example.invalid/probe.git'\nfrom = 'git'\npkgver = 'latest'\n";
    for field in ["extramakedepends", "extradepends"] {
        for extension in ["debscript", "pacscript"] {
            let text = format!("{base}{field} = ['helper.{extension}']\n");
            assert_eq!(
                Recipe::parse(Path::new("probe.debscript"), &text).is_ok(),
                extension == "debscript"
                    || makedebpkg::translator::executable("pacscript").is_some()
            );
        }
        for name in ["helper.sh", "helper.deb", "helper", "helper.debscript.bak"] {
            let text = format!("{base}{field} = ['{name}']\n");
            let error = Recipe::parse(Path::new("probe.debscript"), &text)
                .unwrap_err()
                .to_string();
            assert!(error.contains(field), "{error}");
            assert!(error.contains(name), "{error}");
        }
    }
    for removed in [
        "pacbuilddeps",
        "pacdeps",
        "build_recipes",
        "runtime_recipes",
        "build_repositories",
        "runtime_repositories",
        "extrabuilddepends",
    ] {
        let text = format!("{base}{removed} = []\n");
        let error = Recipe::parse(Path::new("probe.debscript"), &text)
            .unwrap_err()
            .to_string();
        assert!(error.contains(removed), "{error}");
    }
}

fn artifacts(root: &Path, name: &str, content: &[u8]) -> PathBuf {
    fs::create_dir(root).unwrap();
    let path = root.join(name);
    fs::write(&path, content).unwrap();
    let record = Record {
        file: name.into(),
        sha256: digest(&path).unwrap(),
        debug: false,
    };
    fs::write(
        root.join("artifacts.json"),
        serde_json::to_vec(&vec![record]).unwrap(),
    )
    .unwrap();
    root.into()
}

#[test]
fn publication_is_atomic_deduplicates_identical_outputs_and_keeps_previous_runs() {
    let root = tempfile::tempdir().unwrap();
    let a = artifacts(&root.path().join("a"), "data_1_all.deb", b"same");
    let b = artifacts(&root.path().join("b"), "data_1_all.deb", b"same");
    let output = root.path().join("published");
    let first = publish(&[a.clone(), b.clone()], &output).unwrap();
    assert_eq!(first.len(), 1);
    let second = publish(std::slice::from_ref(&a), &output).unwrap();
    assert_ne!(first, second);
    assert_eq!(fs::read(&first[0]).unwrap(), b"same");
    let c = artifacts(&root.path().join("c"), "data_1_all.deb", b"conflict");
    assert!(publish(&[a.clone(), c], &output).is_err());
    fs::write(b.join("data_1_all.deb"), b"corrupt").unwrap();
    assert!(publish(&[a, b], &output).is_err());
    assert_eq!(fs::read_dir(output).unwrap().count(), 2);
}

#[test]
fn publication_rejects_path_traversal_and_symbolic_links() {
    let root = tempfile::tempdir().unwrap();
    let group = artifacts(&root.path().join("group"), "data.deb", b"valid");
    let output = root.path().join("published");
    let record = Record {
        file: "../data.deb".into(),
        sha256: String::new(),
        debug: false,
    };
    fs::write(
        group.join("artifacts.json"),
        serde_json::to_vec(&vec![record]).unwrap(),
    )
    .unwrap();
    assert!(publish(std::slice::from_ref(&group), &output).is_err());
    let target = root.path().join("target.deb");
    fs::write(&target, b"valid").unwrap();
    fs::remove_file(group.join("data.deb")).unwrap();
    std::os::unix::fs::symlink(&target, group.join("data.deb")).unwrap();
    let record = Record {
        file: "data.deb".into(),
        sha256: digest(&target).unwrap(),
        debug: false,
    };
    fs::write(
        group.join("artifacts.json"),
        serde_json::to_vec(&vec![record]).unwrap(),
    )
    .unwrap();
    assert!(publish(&[group], &output).is_err());
    assert_eq!(fs::read_dir(output).unwrap().count(), 0);
}

fn git(root: &Path, args: &[&str]) {
    let result = Command::new("git")
        .current_dir(root)
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
#[ignore = "subprocess fixture for the cancellation test"]
fn signal_session_helper() {
    let root = std::env::var_os("MAKEDEBPKG_SIGNAL_FIXTURE").expect("fixture directory");
    let mut command = Command::new("sh");
    command.args(["-c", "trap 'rm -f \"$1/live\"; exit 0' INT TERM; echo $$ > \"$1/pid\"; touch \"$1/live\"; sleep 30 & wait", "session"]).arg(root);
    assert!(
        makedebpkg::process::session(&mut command)
            .unwrap_err()
            .contains("interrupted")
    );
}

#[test]
#[ignore = "subprocess fixture for the native cancellation test"]
fn native_session_signal_helper() {
    let root =
        PathBuf::from(std::env::var_os("MAKEDEBPKG_SIGNAL_FIXTURE").expect("fixture directory"));
    let environment = makedebpkg::planner::Environment {
        suite: "trixie".into(),
        architecture: "amd64".into(),
        backports: false,
        repositories: Vec::new(),
    };
    let mut session =
        makedebpkg::chroot::Session::check(&environment, 1, &root.join("cache")).unwrap();
    let position = session
        .arguments
        .iter()
        .position(|argument| {
            argument
                .to_string_lossy()
                .starts_with("--customize-hook=sync-out")
        })
        .unwrap();
    let ready = root.join("native-ready");
    use std::os::unix::fs::PermissionsExt;
    fs::write(&ready, "").unwrap();
    fs::set_permissions(&ready, fs::Permissions::from_mode(0o666)).unwrap();
    let quoted = format!("'{}'", ready.to_str().unwrap().replace('\'', "'\\''"));
    session.arguments.insert(
        position,
        format!("--customize-hook=printf '%s' \"$1\" > {quoted}; sleep 30").into(),
    );
    assert!(session.run().unwrap_err().contains("interrupted"));
}

#[test]
fn cancellation_reaches_the_process_group_and_allows_cleanup() {
    let root = tempfile::tempdir().unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "signal_session_helper",
            "--ignored",
            "--nocapture",
        ])
        .env("MAKEDEBPKG_SIGNAL_FIXTURE", root.path())
        .env("LC_ALL", "C")
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !root.path().join("live").exists() {
        assert!(child.try_wait().unwrap().is_none());
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    rustix::process::kill_process(
        rustix::process::Pid::from_raw(child.id() as i32).unwrap(),
        rustix::process::Signal::TERM,
    )
    .unwrap();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        if std::time::Instant::now() >= deadline {
            child.kill().unwrap();
            panic!("cancellation did not finish");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(!root.path().join("live").exists());
}

#[test]
#[ignore = "requires native Debian, network and Linux namespace permissions"]
fn native_shared_session_dependencies_fresh_roots_and_transaction_failure() {
    use makedebpkg::sources::{GitRemote, GitSource};
    let root = tempfile::tempdir().unwrap();
    if let Some(cache) = std::env::var_os("MAKEDEBPKG_TEST_CACHE") {
        std::os::unix::fs::symlink(cache, root.path().join("cache")).unwrap();
    }
    let origin = root.path().join("origin");
    fs::create_dir(&origin).unwrap();
    git(&origin, &["init", "-q", "-b", "main"]);
    git(&origin, &["config", "user.name", "Engine Test"]);
    git(&origin, &["config", "user.email", "test@example.invalid"]);
    for (name, check) in [
        (
            "first",
            "test ! -e /tmp/session-proof && touch /tmp/session-proof",
        ),
        (
            "second",
            "test -e /tmp/session-proof && test -f /usr/share/rs-first/message && test -f /usr/share/rs-first-dev/message && test ! -e /usr/share/rs-first-tests/message",
        ),
        ("broken", "false"),
    ] {
        let directory = origin.join(name);
        fs::create_dir(&directory).unwrap();
        fs::write(directory.join("message"), name).unwrap();
        fs::write(directory.join("Makefile"), format!("all:\n\ttest $$(id -u) -ne 0\n\t{check}\ninstall:\n\tinstall -Dm644 message $(DESTDIR)$(PREFIX)/share/rs-{name}/message\ntest:\n\ttrue\nclean:\n\ttrue\n")).unwrap();
        if name == "first" {
            use std::io::Write;
            let mut makefile = fs::OpenOptions::new()
                .append(true)
                .open(directory.join("Makefile"))
                .unwrap();
            writeln!(makefile, "install: install-optional\ninstall-optional:\n\tinstall -Dm644 message $(DESTDIR)$(PREFIX)/share/rs-first-dev/message\n\tinstall -Dm644 message $(DESTDIR)$(PREFIX)/share/rs-first-tests/message").unwrap();
        }
    }
    git(&origin, &["add", "."]);
    git(&origin, &["commit", "-qm", "tiny build fixtures"]);
    let first = recipe(
        root.path(),
        "rs-first",
        "sourcedir = 'first'\npackage.optional.dev = ['rs-first-dev']\npackage.optional.tests = ['rs-first-tests']\n[package.rs-first]\ninstall_files = ['usr/share/rs-first']\n[package.rs-first-dev]\ninstall_files = ['usr/share/rs-first-dev']\n[package.rs-first-tests]\ninstall_files = ['usr/share/rs-first-tests']",
    );
    let second = recipe(
        root.path(),
        "rs-second",
        "sourcedir = 'second'\nextramakedepends = ['rs-first.debscript']\nextradepends = ['rs-first.debscript']",
    );
    let config = config(root.path());
    let output = root.path().join("published");
    let executable = std::env::var_os("MAKEDEBPKG_TEST_ENGINE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_makedebpkg")));
    let run = |paths: &[PathBuf]| {
        let plan = Plan::prepare(paths, &config).unwrap();
        assert_eq!(plan.groups.len(), 1);
        makedebpkg::engine::run_with_sources(&plan, &config, &output, &executable, |job| {
            let mut source = GitSource::from_recipe(&job.recipe)?;
            source.remote = GitRemote::Local(origin.clone());
            Ok(source)
        })
    };
    let built = run(&[second.clone(), first.clone()]).unwrap();
    assert_eq!(built.len(), 2);
    for path in &built {
        assert!(
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .contains("1.0-makedebpkg1_all.deb")
        );
    }
    let result = Command::new("dpkg-deb")
        .args(["--field"])
        .arg(
            built
                .iter()
                .find(|p| {
                    p.file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("rs-second_")
                })
                .unwrap(),
        )
        .arg("Depends")
        .output()
        .unwrap();
    assert!(result.status.success());
    assert!(String::from_utf8_lossy(&result.stdout).contains("rs-first"));
    assert!(!String::from_utf8_lossy(&result.stdout).contains("rs-first-dev"));
    // Keep every native Git operation, substituting only this test URL's
    // transport so the complete CLI can be exercised without a public fixture.
    use std::os::unix::fs::PermissionsExt;
    let tools = root.path().join("tools");
    fs::create_dir(&tools).unwrap();
    fs::write(tools.join("git"), "#!/bin/bash\nargs=()\nfor arg; do\n if [[ $arg == https://example.invalid/origin.git ]]; then args+=(\"$(dirname \"$0\")/../origin\"); else args+=(\"$arg\"); fi\ndone\nexec /usr/bin/git \"${args[@]}\"\n").unwrap();
    fs::set_permissions(tools.join("git"), fs::Permissions::from_mode(0o755)).unwrap();
    let cli = Command::new(&executable)
        .args([
            "--suite",
            "trixie",
            "--arch",
            "amd64",
            "--print0",
            "--optional",
            "rs-first:dev",
            "--output-dir",
        ])
        .arg(&output)
        .arg("--cache-dir")
        .arg(config.cache_dir.as_ref().unwrap())
        .arg(second)
        .arg(first)
        .env(
            "PATH",
            format!("{}:/usr/sbin:/usr/bin:/sbin:/bin", tools.display()),
        )
        .env("XDG_CONFIG_HOME", root.path().join("no-config"))
        .output()
        .unwrap();
    assert!(
        cli.status.success(),
        "{}",
        String::from_utf8_lossy(&cli.stderr)
    );
    assert!(cli.stdout.ends_with(&[0]));
    let again: Vec<_> = cli
        .stdout
        .split(|byte| *byte == 0)
        .filter(|bytes| !bytes.is_empty())
        .map(|bytes| PathBuf::from(std::str::from_utf8(bytes).unwrap()))
        .collect();
    assert_eq!(again.len(), 3);
    assert!(again.iter().any(|path| {
        path.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("rs-first-dev_")
    }));
    assert!(!again.iter().any(|path| {
        path.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("rs-first-tests_")
    }));
    assert!(
        again
            .iter()
            .all(|path| path.is_absolute() && path.is_file())
    );
    assert_ne!(again, built);
    let broken = recipe(
        root.path(),
        "rs-broken",
        "sourcedir = 'broken'\nextramakedepends = ['rs-first.debscript']",
    );
    assert!(run(&[broken]).is_err());
    assert_eq!(fs::read_dir(output).unwrap().count(), 2);
    assert!(built.iter().all(|path| path.is_file()));
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "native_session_signal_helper",
            "--ignored",
            "--nocapture",
        ])
        .env("MAKEDEBPKG_SIGNAL_FIXTURE", root.path())
        .env("LC_ALL", "C")
        .spawn()
        .unwrap();
    let ready = root.path().join("native-ready");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while !ready.metadata().is_ok_and(|metadata| metadata.len() > 0) {
        assert!(child.try_wait().unwrap().is_none());
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let temporary_root = PathBuf::from(fs::read_to_string(ready).unwrap());
    assert!(temporary_root.is_dir());
    rustix::process::kill_process(
        rustix::process::Pid::from_raw(child.id() as i32).unwrap(),
        rustix::process::Signal::TERM,
    )
    .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        if std::time::Instant::now() >= deadline {
            child.kill().unwrap();
            panic!("native cancellation did not finish");
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert!(
        !temporary_root.exists(),
        "mmdebstrap must remove its temporary root after cancellation"
    );
    let status = Command::new("flock")
        .args(["--nonblock"])
        .arg(
            root.path()
                .join("cache/apt/debian-v1-trixie-amd64-base/session.lock"),
        )
        .arg("true")
        .status()
        .unwrap();
    assert!(status.success(), "cache lock was not released");
}
