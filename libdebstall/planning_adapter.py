# SPDX-License-Identifier: GPL-3.0-or-later
"""Adapt the preparation API to the current Bash CLI."""

import os
import gettext
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from libdebstall.apt_backend import apt_lists_path, mark_auto, update_indexes
from libdebstall.apt_packages import install_providers, plan_apt, search_apt
from libdebstall.builds import BuildEvent, build_recipe
from libdebstall.dependencies import DependencyCache
from libdebstall.execution import (
    TransactionEvent, execute_transaction, plan_artifact_install, plan_local_install, unverified_installations,
)
from libdebstall.local_archive import publish_local_archive
from libdebstall.planning import (
    InstallPlan, TransactionPlan, distribution_versions, plan_install, repository_candidates, select_removal, simulate_transaction,
)
from libdebstall.recipe_decisions import decision
from libdebstall.state import reassign_repo_members, record_group, remove_records, set_recipe_hold, write_records
from libdebstall.updates import HostTarget, candidate_is_current, plan_upgrade


def prepare_install(arguments: list[str]) -> InstallPlan:
    recipe, name, native, suite, install_mode, origin, *remaining = arguments
    separator = remaining.index("--")
    return plan_install(
        Path(recipe), name, native=native, suite=suite, build_only=install_mode == "build",
        foreign=remaining[:separator], requested=remaining[separator + 1:], origin=origin or None,
        inside_clean_build=os.environ.get("DEBSTALL_IN_CLEAN_BUILD") == "1",
    )


def _host_confirmation() -> bool:
    return "DEBSTALL_DECISION_FD" in os.environ and os.environ.get("DISABLE_PROMPTS") != "yes"


def show_transaction(plan: TransactionPlan, *, apply: bool, interactive: bool = False,
                     show_preview: bool = True) -> int:
    engine_prompt = interactive and "DEBSTALL_DECISION_FD" in os.environ
    if plan.preview and (plan.status or (show_preview and not (apply and engine_prompt))):
        output = sys.stderr if plan.status and not plan.unexpected_removal else sys.stdout
        print(plan.preview, end="", file=output, flush=True)
    if plan.unexpected_removal:
        print(f"Refusing transaction: APT would remove {plan.unexpected_removal}.", file=sys.stderr)
    if not apply or plan.status:
        return plan.status
    if interactive and plan.preview:
        try:
            if engine_prompt:
                prompt = gettext.dgettext("debstall", "Apply this APT transaction?")
                approved = decision("confirm", prompt, False, preview=plan.preview) == "yes"
            else:
                prompt = gettext.dgettext("debstall", "Apply this APT transaction? [y/N] ")
                approved = input(prompt).strip().lower() in ("y", "yes", "o", "oui")
            if not approved:
                return 1
        except EOFError:
            return 1

    def show(event: TransactionEvent) -> None:
        if event.phase == "output":
            print(event.detail, end="", flush=True)

    if not interactive and os.geteuid() != 0 and sys.stdin.isatty():
        authorization = subprocess.run(["sudo", "-v"])
        if authorization.returncode:
            return authorization.returncode
    result = execute_transaction(plan, confirmed=True, interactive=interactive, progress=show)
    if result.disposition == "changed":
        print("APT transaction changed during preparation. Retry the operation.", file=sys.stderr)
    elif result.current_plan and result.current_plan.unexpected_removal:
        print(f"Refusing transaction: APT would remove {result.current_plan.unexpected_removal}.", file=sys.stderr)
    return result.status


def main(operation: str, arguments: list[str]) -> int:
    if operation == "apt-update":
        update_indexes(Path(arguments[0]) if arguments else None)
    elif operation == "apt-lists-path":
        print(apt_lists_path())
    elif operation == "apt-mark-auto":
        mark_auto(arguments[0])
    elif operation == "apt-maintenance-remove":
        mode, maintenance_name = arguments
        if mode == "purge":
            plan = simulate_transaction(("purge", maintenance_name), allowed_removals=(maintenance_name,))
        elif mode == "essential":
            plan = simulate_transaction(
                ("--allow-remove-essential", "remove", maintenance_name), allowed_removals=(maintenance_name,),
            )
        else:
            raise ValueError("Invalid APT maintenance operation.")
        return show_transaction(plan, apply=True, show_preview=False,
                                interactive=mode == "essential" and _host_confirmation())
    elif operation == "apt-provider":
        metadata, name, *catalogs = arguments
        providers = install_providers(name, catalogs, Path(metadata))
        if providers.apt:
            print("apt", providers.apt.version, providers.apt.origin, sep="\t")
        for recipe_match in providers.recipes:
            print("recipe", recipe_match.catalog, recipe_match.identifier, sep="\t")
    elif operation == "apt-search":
        mode, pattern = arguments
        for row in search_apt(pattern, by_description=mode == "description"):
            print(row)
    elif operation == "apt-transaction":
        intent, interaction, metadata, verb, *packages = arguments
        try:
            apt_plan = plan_apt(verb, *packages, metadata=Path(metadata))
        except LookupError as error:
            print(f"No matching APT package: {error.args[0]}", file=sys.stderr)
            return 2
        if verb == "upgrade" and apt_plan.status == 0 and not any(
            line.startswith("Inst ") for line in apt_plan.preview.splitlines()
        ):
            return 0
        return show_transaction(apt_plan, apply=intent == "apply", interactive=interaction == "interactive")
    elif operation == "dependency-status":
        print(DependencyCache().status(arguments[0]))
    elif operation == "choose-dependency":
        choice = DependencyCache().choose(arguments)
        if choice is not None:
            print(choice)
    elif operation == "installed-size":
        size = DependencyCache().installed_size(arguments[0])
        if size is not None:
            print(f"{size} B")
    elif operation == "repo-candidates":
        origin, *names = arguments
        for match in repository_candidates(origin, names):
            print(match.name, match.version, match.architecture, sep="\t")
    elif operation == "remove-selection":
        metadata, requested = arguments
        try:
            selection = select_removal(Path(metadata), requested)
        except LookupError:
            return 2
        print(int(selection.group))
        for package in selection.packages:
            print(package.metadata_name, package.spec, sep="\t")
    elif operation == "distribution-versions":
        print("\n".join(distribution_versions(arguments)))
    elif operation in ("simulate", "apply"):
        interactive = False
        if operation == "apply":
            interactive = arguments[0] == "interactive"
            arguments = arguments[1:]
        mode, *remaining = arguments
        separator = remaining.index("--")
        allowed = tuple(remaining[:separator]) if mode == "strict" else None
        plan = simulate_transaction(tuple(remaining[separator + 1:]), allowed_removals=allowed)
        return show_transaction(plan, apply=operation == "apply", interactive=interactive)
    elif operation == "apply-artifacts":
        interaction, migration, *artifacts = arguments
        plan = plan_local_install(map(Path, artifacts), legacy_repo_migration=migration == "migrate")
        return show_transaction(plan, apply=True, interactive=interaction == "interactive", show_preview=False)
    elif operation == "apt-host-artifact":
        mode, artifact, *replacement = arguments
        allowed = tuple(replacement) if replacement else None
        options = {
            "install": (),
            "reinstall": ("--reinstall",),
            "rebuild": ("--reinstall", "--allow-downgrades"),
            "vendor": ("--allow-downgrades",),
            "preview": ("--reinstall", "--allow-downgrades"),
        }[mode]
        plan = plan_artifact_install((Path(artifact),), options, allowed_removals=allowed)
        return show_transaction(plan, apply=mode != "preview", show_preview=mode == "preview",
                                interactive=_host_confirmation())
    elif operation == "publish-artifacts":
        publish_local_archive(map(Path, arguments))
    elif operation == "record-group":
        metadata, kind, group, origin, *targets = arguments
        record_group(Path(metadata), kind, group, origin, tuple(targets))
    elif operation == "record-host":
        metadata, name, target = arguments
        write_records(Path(metadata), {name: sys.stdin.read()}, (target,))
    elif operation == "remove-records":
        metadata, preferences, *remaining = arguments
        separator = remaining.index("--")
        remove_records(Path(metadata), tuple(remaining[:separator]), Path(preferences), tuple(remaining[separator + 1:]))
    elif operation == "mark":
        metadata, name, hold_state = arguments
        set_recipe_hold(Path(metadata), name, hold_state == "hold")
    elif operation == "reassign-repo-members":
        metadata, recipe, *replaced = arguments
        reassign_repo_members(Path(metadata), recipe, tuple(replaced))
    elif operation == "verify-installed":
        missing = unverified_installations(arguments)
        for target in missing:
            print(target)
        return 1 if missing else 0
    elif operation == "install":
        install_plan = prepare_install(arguments)
        print("clean" if install_plan.clean_build else "host", install_plan.digest,
              ",".join(install_plan.architectures), ",".join(install_plan.optional_architectures), sep="\t")
    elif operation == "build":
        runner, workspace, worker, digest, manifest, *build_options = arguments
        build_plan = prepare_install(build_options)
        if build_plan.digest != digest:
            raise ValueError("Recipe changed during preparation. Retry the operation.")

        def show_build(event: BuildEvent) -> None:
            if event.phase == "output":
                print(event.detail, end="", flush=True)
            elif event.phase == "failed":
                print(f"{event.architecture}: {event.detail}", file=sys.stderr)

        result = build_recipe(build_plan, runner=Path(runner),
                              workspace=Path(workspace), worker=worker or None,
                              progress=show_build)
        if result.status == 0:
            Path(manifest).write_text("".join(f"{artifact}\n" for artifact in result.artifacts))
        return result.status
    elif operation == "upgrade":
        phase, metadata, native, alias, release, number, base, base_number, *catalogs = arguments
        upgrade_plan = plan_upgrade(
            Path(metadata), catalogs, HostTarget(native, alias, release, number, base, base_number), phase=phase,
        )
        for candidate in (*upgrade_plan.repositories, *upgrade_plan.recipes):
            kind = "repo" if candidate.repository else "recipe"
            print(kind, candidate.recipe, candidate.package, candidate.installed_version,
                  candidate.version, candidate.catalog, ",".join(candidate.architectures), sep="\t")
        for issue in upgrade_plan.issues:
            print("issue", issue.recipe, issue.reason, issue.catalog, sep="\t")
    elif operation == "verify-update":
        native, alias, release, number, base, base_number, catalog, recipe, version, arches = arguments
        host = HostTarget(native, alias, release, number, base, base_number)
        return 0 if candidate_is_current(catalog, recipe, version, host, filter(None, arches.split(","))) else 1
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1], sys.argv[2:]))
    except (ImportError, OSError, SystemError, ValueError, subprocess.CalledProcessError) as error:
        print(error, file=sys.stderr)
        sys.exit(1)
