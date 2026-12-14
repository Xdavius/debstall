# SPDX-License-Identifier: GPL-3.0-or-later
"""Versioned JSON Lines endpoint for Debstall frontends."""

from collections.abc import Callable
from dataclasses import asdict, dataclass
import json
import os
from pathlib import Path
from platform import freedesktop_os_release
import re
from secrets import token_urlsafe
import subprocess
from typing import Any, TextIO

from . import list_installed, list_masks, list_metadata_names, search
from .apt_packages import install_providers, plan_apt, search_apt
from .builds import build_recipe
from .execution import execute_transaction
from .inspection import installed_files, installed_info
from .planning import InstallPlan, TransactionPlan, plan_install
from .recipe_workflow import run_recipe_workflow
from .transactions import (
    PreparedTransaction, TrackingError, apply_prepared, list_repository_packages,
    prepare_removal, prepare_repository_selection,
)
from .updates import HostTarget, plan_upgrade

VERSION = 1
_METHODS = {
    "protocol.info": (),
    "groups.list": (),
    "groups.names": (),
    "packages.info": ("name",),
    "packages.files": ("name",),
    "catalog.search": ("query", "by_description"),
    "apt.search": ("query", "by_description"),
    "install.providers": ("name",),
    "upgrades.plan": (),
    "recipes.plan": ("recipe", "build_only", "architectures"),
    "recipes.build": ("recipe", "architectures", "digest", "output"),
    "recipes.install": ("recipe",),
    "recipes.upgrade": ("options",),
    "recipes.answer": ("decision", "answer"),
    "repository.packages": ("recipe", "packages"),
    "transactions.prepare_remove": ("name", "restore"),
    "transactions.prepare_repository": ("recipe", "packages"),
    "transactions.prepare_apt": ("operation", "package"),
    "transactions.confirm": ("token", "confirmed"),
}

# The host worker also serves older Bash operations while the protocol keeps
# their authorization and supported arguments in one place.
_HOST_ACTIONS = {
    "packages.install": ("install-requests", True, 1, None),
    "packages.remove": ("remove", True, 1, None),
    "packages.search": ("search", False, 1, 1),
    "packages.details": ("details", False, 1, 1),
    "packages.mark": ("mark", True, 2, 2),
    "packages.download": ("download", False, 1, None),
    "catalog.add": ("catalog-add", True, 1, 2),
    "catalog.remove": ("catalog-remove", True, 1, 2),
    "repository.install": ("repository-install", True, 1, None),
    "upgrades.list": ("list-upgrades", False, 0, 0),
    "recipes.qa": ("qa", True, 1, 1),
}
_WORKER_FLAGS = frozenset(("automatic", "build_only", "keep", "no_check", "quiet", "no_sandbox", "debug",
                          "by_description", "restore", "dry_run"))
_METHODS.update({method: ("arguments", "options") for method in _HOST_ACTIONS})
_PLAN_LIMIT = 32


@dataclass(frozen=True)
class ProtocolConfig:
    metadata: Path
    data: Path
    preferences: Path = Path("/etc/apt/preferences.d")
    runner: Path | None = None

    @property
    def manifests(self) -> Path:
        return self.data / "apt-repositories"

    def catalogs(self) -> tuple[str, ...]:
        try:
            lines = (self.data / "repo" / "debstallrepo").read_text(encoding="utf-8").splitlines()
        except FileNotFoundError:
            return ()
        return tuple(line.split()[0] for line in lines if line.strip() and not line.lstrip().startswith("#"))


class ProtocolError(ValueError):
    def __init__(self, code: str, message: str):
        super().__init__(message)
        self.code = code


def _text(params: dict[str, Any], key: str) -> str:
    value = params.get(key)
    if not isinstance(value, str) or not value or "\x00" in value:
        raise ProtocolError("invalid_params", f"{key} must be a nonempty string.")
    return value


def _flag(params: dict[str, Any], key: str, default: bool | None = None) -> bool:
    value = params.get(key, default)
    if not isinstance(value, bool):
        raise ProtocolError("invalid_params", f"{key} must be a boolean.")
    return value


def _strings(params: dict[str, Any], key: str) -> tuple[str, ...]:
    value = params.get(key, [])
    if not isinstance(value, list) or any(
        not isinstance(item, str) or not item or "\x00" in item for item in value
    ):
        raise ProtocolError("invalid_params", f"{key} must be an array of nonempty strings.")
    return tuple(value)


def _worker_flags(params: dict[str, Any]) -> frozenset[str]:
    flags = frozenset(_strings(params, "options"))
    if flags - _WORKER_FLAGS:
        raise ProtocolError("invalid_params", "Unknown host workflow option.")
    return flags


def _host_target() -> HostTarget:
    release = freedesktop_os_release()
    native = subprocess.check_output(["dpkg", "--print-architecture"], text=True).strip()
    alias = {"amd64": "x86_64", "arm64": "aarch64", "i386": "i686", "armhf": "armv7l"}.get(native, native)
    suite = f'{release["ID"]}:{release.get("VERSION_CODENAME", "")}'
    return HostTarget(native, alias, suite, release.get("VERSION_ID", ""))


def _plan_recipe(params: dict[str, Any], *, build_only: bool) -> InstallPlan:
    recipe = Path(_text(params, "recipe"))
    if not recipe.is_absolute() or recipe.suffix != ".pacscript" or not recipe.is_file():
        raise ValueError("Expected an absolute path to a local pacscript.")
    host = _host_target()
    foreign = subprocess.check_output(["dpkg", "--print-foreign-architectures"], text=True).split()
    return plan_install(
        recipe, recipe.stem, native=host.architecture, suite=host.release,
        build_only=build_only, foreign=foreign, requested=_strings(params, "architectures"),
    )


def _install_request(params: dict[str, Any], config: ProtocolConfig) -> str:
    recipe = _text(params, "recipe")
    package = r"[a-z0-9][a-z0-9.+-]*"
    if recipe.startswith("/"):
        name, _, child = Path(recipe).name.partition(".pacscript:")
        path = str(Path(recipe).with_name(name + ".pacscript")) if child else recipe
        file = Path(path)
        if (file.suffix == ".pacscript" and re.fullmatch(package, file.stem)
                and file.is_file() and (not child or re.fullmatch(package, child))
                and not any(char in recipe for char in "\r\n")):
            return recipe
        raise ProtocolError("invalid_params", "Expected an absolute local pacscript path.")
    name, separator, catalog = recipe.partition("@")
    if not re.fullmatch(rf"{package}(?::{package})?", name):
        raise ProtocolError("invalid_params", "Expected a recipe name or an absolute local pacscript path.")
    if separator and catalog not in config.catalogs():
        raise ProtocolError("invalid_params", "Expected a configured recipe catalog.")
    return recipe


class Session:
    def __init__(self, config: ProtocolConfig):
        self.config = config
        self.plans: dict[str, PreparedTransaction | TransactionPlan] = {}

    def prepare(self, transaction: PreparedTransaction | TransactionPlan) -> dict[str, Any]:
        tracked = transaction if isinstance(transaction, PreparedTransaction) else None
        plan = tracked.plan if tracked is not None else transaction
        assert isinstance(plan, TransactionPlan)
        token = None
        if plan.arguments and not plan.status and not plan.unexpected_removal:
            if len(self.plans) == _PLAN_LIMIT:
                del self.plans[next(iter(self.plans))]
            token = token_urlsafe(24)
            self.plans[token] = transaction
        return {
            "token": token,
            "packages": tracked.packages if tracked else (),
            "targets": (tracked.targets or tracked.restored) if tracked else (),
            "preview": plan.preview,
            "unexpected_removal": plan.unexpected_removal,
            "status": plan.status,
        }

    def host_action(
        self, operation: str, arguments: tuple[str, ...], flags: frozenset[str], root: bool,
        emit: Callable[[dict[str, Any]], None], decide: Callable[[dict[str, Any]], str],
    ) -> dict[str, int]:
        if root and os.geteuid() != 0:
            raise PermissionError("This Debstall operation requires an authorized root process.")
        if not (self.config.data / "scripts/recipe-session.sh").is_file():
            raise ProtocolError("unsupported_operation", "Install the Debstall engine before running this operation.")
        return {"status": run_recipe_workflow(
            operation, arguments, data=self.config.data, metadata=self.config.metadata,
            progress=emit, decide=decide, flags=flags,
        )}

    def dispatch(
        self, method: str, params: dict[str, Any],
        emit: Callable[[dict[str, Any]], None], decide: Callable[[dict[str, Any]], str],
    ) -> Any:
        if method not in _METHODS:
            raise ProtocolError("unknown_method", f"Unknown method: {method}")
        if params.keys() - set(_METHODS[method]):
            raise ProtocolError("invalid_params", f"Unexpected parameters for {method}.")
        metadata = self.config.metadata
        if method == "protocol.info":
            return {"version": VERSION, "methods": sorted(_METHODS)}
        if method == "groups.list":
            return [
                {"name": group.name, "packages": [
                    {**asdict(package), "spec": package.spec} for package in group.packages
                ]}
                for group in list_installed(metadata)
            ]
        if method == "groups.names":
            return list_metadata_names(metadata)
        if method == "packages.files":
            return installed_files(metadata, _text(params, "name"))
        if method == "packages.info":
            return installed_info(metadata, _text(params, "name"))
        if method == "catalog.search":
            return asdict(search(
                self.config.catalogs(), _text(params, "query"),
                masked={name for name, _ in list_masks(metadata)},
                by_description=_flag(params, "by_description", False),
            ))
        if method == "apt.search":
            return search_apt(_text(params, "query"), by_description=_flag(params, "by_description", False))
        if method == "install.providers":
            return asdict(install_providers(_text(params, "name"), self.config.catalogs(), metadata))
        if method == "upgrades.plan":
            return asdict(plan_upgrade(metadata, self.config.catalogs(), _host_target()))
        if method == "recipes.plan":
            recipe_plan = _plan_recipe(params, build_only=_flag(params, "build_only", False))
            return {**asdict(recipe_plan), "recipe": str(recipe_plan.recipe)}
        if method == "recipes.build":
            if os.geteuid() == 0:
                raise PermissionError("Run clean builds in an unprivileged protocol session.")
            if self.config.runner is None:
                raise ProtocolError("unsupported_operation", "No clean-build worker is configured.")
            build_plan = _plan_recipe(params, build_only=True)
            if not build_plan.clean_build:
                raise ProtocolError("unsupported_operation", "The recipe requires the Debstall host build worker.")
            if not set(build_plan.architectures) <= {"amd64", "i386"}:
                raise ProtocolError("unsupported_operation", "Unsupported clean-build architecture.")
            if build_plan.digest != _text(params, "digest"):
                raise ProtocolError("recipe_changed", "Prepare the recipe again before building it.")
            output = Path(_text(params, "output"))
            if not output.is_absolute():
                raise ValueError("Expected an absolute output directory.")
            output.mkdir()
            build = build_recipe(
                build_plan, runner=self.config.runner, workspace=output, progress=lambda event: emit(asdict(event)),
            )
            return {"status": build.status, "artifacts": [str(path) for path in build.artifacts]}
        if method == "recipes.install":
            return self.host_action("install", (_install_request(params, self.config),), frozenset(), True, emit, decide)
        if method == "recipes.upgrade":
            return self.host_action("upgrade", (), _worker_flags(params), True, emit, decide)
        if method in _HOST_ACTIONS:
            operation, root, minimum, maximum = _HOST_ACTIONS[method]
            arguments = _strings(params, "arguments")
            flags = _worker_flags(params)
            if len(arguments) < minimum or (maximum is not None and len(arguments) > maximum):
                raise ProtocolError("invalid_params", f"Unexpected number of arguments for {method}.")
            if operation == "remove":
                if "restore" in flags and len(arguments) != 1:
                    raise ProtocolError("invalid_params", "Restore one recipe at a time.")
                root = "dry_run" not in flags
            return self.host_action(operation, arguments, flags, root, emit, decide)
        if method == "recipes.answer":
            raise ProtocolError("no_pending_decision", "No recipe decision is pending.")
        if method == "repository.packages":
            origin, packages = list_repository_packages(
                self.config.manifests, _text(params, "recipe"), _strings(params, "packages"),
            )
            return {"origin": origin, "packages": [{**asdict(package), "target": package.target} for package in packages]}
        if method == "transactions.prepare_remove":
            return self.prepare(prepare_removal(metadata, _text(params, "name"), restore=_flag(params, "restore", False)))
        if method == "transactions.prepare_repository":
            return self.prepare(prepare_repository_selection(
                metadata, self.config.manifests, _text(params, "recipe"), _strings(params, "packages"),
            ))
        if method == "transactions.prepare_apt":
            operation = _text(params, "operation")
            package = _text(params, "package") if ("package" in params or operation != "upgrade") else ""
            return self.prepare(plan_apt(operation, package, metadata=metadata))

        token = _text(params, "token")
        confirmed = _flag(params, "confirmed")
        prepared = self.plans.pop(token, None)
        if prepared is None:
            raise ProtocolError("unknown_plan", "Prepare a transaction in this session before confirming it.")
        if isinstance(prepared, TransactionPlan):
            if confirmed and os.geteuid() != 0:
                raise PermissionError("Applying an APT transaction requires an authorized root process.")
            outcome = execute_transaction(prepared, confirmed=confirmed, progress=lambda event: emit(asdict(event)))
        else:
            outcome = apply_prepared(
                prepared, metadata=metadata, manifests=self.config.manifests, preferences=self.config.preferences,
                confirmed=confirmed, progress=lambda event: emit(asdict(event)),
            )
        return {"disposition": outcome.disposition, "status": outcome.status}


def _read_request(line: str, response: dict[str, Any]) -> tuple[str, dict[str, Any]]:
    try:
        request = json.loads(line)
    except (json.JSONDecodeError, RecursionError) as error:
        raise ProtocolError("invalid_json", "Expected a JSON object on one line.") from error
    if not isinstance(request, dict) or type(request.get("id")) not in (str, int):
        raise ProtocolError("invalid_request", "Expected an object with a string or integer id.")
    response["id"] = request["id"]
    if type(request.get("version")) is not int or request["version"] != VERSION:
        raise ProtocolError("unsupported_version", f"Supported protocol version: {VERSION}")
    method, params = request.get("method"), request.get("params", {})
    if not isinstance(method, str) or not isinstance(params, dict):
        raise ProtocolError("invalid_request", "Expected a method string and a params object.")
    return method, params


def _decision_reply(params: dict[str, Any], token: str, decision: dict[str, Any]) -> str:
    if set(params) != {"decision", "answer"} or params["decision"] != token:
        raise ProtocolError("invalid_params", "Expected the current decision identifier and an answer.")
    answer = params["answer"]
    if decision["kind"] == "confirm" and isinstance(answer, bool):
        return "yes" if answer else "no"
    if decision["kind"] == "select" and isinstance(answer, list):
        choices = decision["choices"]
        if all(type(index) is int and 1 <= index <= len(choices) for index in answer):
            return " ".join(map(str, dict.fromkeys(answer)))
    raise ProtocolError("invalid_params", "Expected a boolean confirmation or a list of valid choice numbers.")


def serve(source: TextIO, output: TextIO, config: ProtocolConfig) -> None:
    """Consume one request per line and flush each event or reply immediately."""
    session = Session(config)
    for line in source:
        response: dict[str, Any] = {"version": VERSION, "id": None}

        def send(message: dict[str, Any], envelope: dict[str, Any] = response) -> None:
            print(json.dumps({**envelope, **message}), file=output, flush=True)

        def emit(event: dict[str, Any]) -> None:
            try:
                send({"event": event})
            except BrokenPipeError:
                # Drain worker output so an approved dpkg operation can finish.
                if event["phase"] != "output":
                    raise

        def decide(decision: dict[str, Any]) -> str:
            token = token_urlsafe(24)
            emit({"phase": "decision", "decision": token, **decision})
            for answer_line in source:
                envelope: dict[str, Any] = {"version": VERSION, "id": None}
                try:
                    method, params = _read_request(answer_line, envelope)
                    if method != "recipes.answer":
                        raise ProtocolError("decision_pending", "Answer the pending recipe decision first.")
                    answer = _decision_reply(params, token, decision)
                except ProtocolError as error:
                    send({"error": {"code": error.code, "message": str(error)}}, envelope)
                    continue
                send({"result": {"accepted": True}}, envelope)
                return answer
            raise EOFError("The recipe frontend disconnected.")

        try:
            method, params = _read_request(line, response)
            send({"result": session.dispatch(method, params, emit, decide)})
            continue
        except (EOFError, BrokenPipeError):
            return
        except ProtocolError as error:
            code, message = error.code, str(error)
        except TrackingError as error:
            code, message = "tracking_failed", str(error)
        except PermissionError as error:
            code, message = "permission_denied", str(error)
        except LookupError as error:
            code, message = "not_found", str(error)
        except ValueError as error:
            code, message = "invalid_params", str(error)
        except (OSError, ImportError, SystemError, subprocess.CalledProcessError) as error:
            code, message = "backend_error", str(error)
        send({"error": {"code": code, "message": message}})
