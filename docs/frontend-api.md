# Debstall frontend API

`libdebstall` exposes the engine as an importable Python library and as
an independent local subprocess, `debstall-engine`. A frontend can launch
it from any language that supports pipes and JSON.

## Python API

- `libdebstall.list_installed(metadata)` returns `InstalledGroup` objects
  with their tracked `InstalledPackage` entries. A package includes its
  name, architecture, installed version and metadata identifier.
- `libdebstall.search(catalogs, pattern)` returns matches and catalog
  failures. `libdebstall.updates.plan_upgrade` returns repository
  candidates, ordinary recipe candidates and issues in separate lists.
- `libdebstall.planning.plan_install` returns an `InstallPlan` with
  the recipe fingerprint, target suite, build mode and architecture
  choices. `libdebstall.builds.build_recipe` runs the clean-build worker
  and reports `BuildEvent` objects and exported artifacts.
- `libdebstall.transactions` prepares package removal, distribution
  restoration and APT repository selections. `apply_prepared` verifies
  the plan, runs APT and updates tracking after success. It returns a
  `TransactionResult` and accepts a callback for `TransactionEvent`.
  `TrackingError` indicates that APT succeeded and committing the
  tracking state failed.

The engine resolves and applies APT transactions through `python3-apt`
and `apt_pkg`. It rechecks the approved changes under the APT system
lock. APT delegates unpacking and configuration to dpkg.

The Python API uses paths and dataclasses. Frontends that need a versioned
compatibility boundary can use the subprocess protocol below. The terminal
command is a client of this protocol. The engine drives the host operations
and reports output, decisions, and results to the frontend.

## Start a session

Run `debstall-engine` with piped stdin and stdout. Send one UTF-8 JSON
object per line. Each request includes `version`, `id`, `method` and
an optional `params` object. An ID is a string or integer chosen by
the caller. Process one request at a time and read stdout until its
terminal reply arrives. During a recipe decision, send `recipes.answer`
in the same session while the recipe request is still running.

`debstall --json` forwards to the same executable for compatibility.
The engine starts its host recipe worker for installation and upgrades.
For clean builds it starts a separate worker inside the chroot.

```json
{"version":1,"id":"list","method":"groups.list"}
```

Each reply echoes the protocol version and request ID and includes one
of `result`, `error` or `event`. A terminal reply contains either
`result` or `error`. Progress events arrive before it. Technical
diagnostics may also appear on stderr. Closing stdin ends the session
and discards outstanding plans.

Call `protocol.info` to discover the version and available methods. In
v1, clients should ignore additional response fields. Incompatible
changes require a new protocol version. Use error codes for decisions
and messages for diagnostics.

## Methods

- `groups.list` returns groups and their installed packages. A package
  includes its APT `spec` and live `version`.
- `groups.names` returns the tracked package identifiers for the flat list.
- `packages.info` and `packages.files` take a tracked package `name` and
  return its metadata and dpkg fields or its installed paths.
- `catalog.search` takes `query` and an optional `by_description`
  boolean. It searches configured catalogs and returns `matches` and
  `failures`.
- `apt.search` takes `query` and an optional `by_description` boolean.
  It reads the local APT index.
- `install.providers` takes an unqualified package `name` and returns
  the APT candidate and matching recipes for source selection.
- `upgrades.plan` returns `repositories`, `recipes` and `issues`
  using the configured catalogs and local system information.
- `recipes.plan` takes an absolute local `recipe` path and optional
  `build_only` and `architectures`. It returns the build route,
  fingerprint, selected architectures and available optional ones.
- `recipes.build` takes the same `recipe`, an optional `architectures`
  array, the planned `digest` and an absolute `output` path for a new
  directory. Run it as an ordinary user for trusted clean-build recipes.
  Build events include the architecture, phase and detail. The terminal
  result includes `status` and `artifacts`.
- `recipes.install` takes `recipe` as a recipe name, `name@catalog`
  with a configured catalog URL, or an absolute `.pacscript` path.
  Append `:child` to the name or to the path to select a split package.
- `recipes.upgrade` applies the normal system upgrade. It updates
  repository recipes first, refreshes the APT indexes, then processes
  other recipes and finally native APT updates.
  Debian source recipes declare their output version as `debian_version`
  in `.SRCINFO`. Recipes without that field can appear as version issues
  in `upgrades.plan`.
- `recipes.answer` answers a pending installation or upgrade decision.
- `repository.packages` takes an installed `recipe` ending in `-repo`
  and an optional `packages` array. The default comes from the recipe's
  manifest. Candidates come from the current local APT indexes.
- `transactions.prepare_repository` takes an installed `recipe` and
  the selected `packages` from its APT origin.
- `transactions.prepare_remove` takes a package or group `name` and
  an optional `restore` boolean. Set `restore` to install the trusted
  distribution versions.
- `transactions.prepare_apt` takes an `operation` of `install`,
  `remove` or `upgrade`. Install and removal take an APT `package`
  name, with an optional architecture suffix.

## Host workflows used by the terminal

These operations take `arguments`, an array of positional strings, and
`options`, an optional array of flags. They stream `output` and `decision`
events and finish with an integer `status`. An output event may carry a
`stream` field with `stdout` or `stderr`. Use `recipes.answer` to reply to
a decision.

- `packages.install` accepts one or more requests. It resolves APT names,
  recipe names, and local pacscripts. Use `apt:` or `recipe:` to select an
  explicit provider.
- `packages.remove` accepts one or more names. Use `dry_run` to preview,
  or `restore` with a single name to restore distribution versions.
- `packages.search`, `packages.details` and `packages.download` cover
  combined terminal search, recipe details and pacscript retrieval. Use
  `by_description` for description search. For structured search results,
  use `apt.search` or `catalog.search`.
- `packages.mark` takes a package and `hold` or `unhold`.
- `catalog.add` and `catalog.remove` take a repository and optional alias.
- `repository.install` takes the repository recipe and optional package
  names. `upgrades.list` previews upgrades with no arguments.
- `recipes.qa` takes a recipe and pull request. The worker uses a temporary
  catalog for the selected revision.

Mutating operations require an authorized root session. Removal previews,
search, details, downloads, inspection and upgrade previews can run as an
ordinary user. The build flags are `build_only`, `keep`, `no_check`, `quiet`,
`no_sandbox` and `debug`. Use `automatic` for the terminal's `-P` behavior.
`recipes.upgrade` accepts options through the same field.

`debstall-engine --clean-build` also accepts the existing clean-build
arguments, including `--check` for Debian source recipes.

### Prepared transactions

Transaction preparation returns a preview, selected packages and
exact installation targets where applicable. A rejected APT simulation
returns a nonzero `status` and a null `token`. Display the preview before
confirming.

```json
{"version":1,"id":2,"method":"transactions.prepare_remove","params":{"name":"example"}}
{"version":1,"id":3,"method":"transactions.confirm","params":{"token":"opaque-plan-token","confirmed":true}}
```

Tokens belong to the session that issued them. Use a token once with
`confirmed` set to true or false. A session retains up to 32 pending
plans. Preparing another plan evicts the oldest one at that limit.

An application that can modify the system needs an authorized root
session for both preparation and application of the same transaction.
The frontend collects consent before sending confirmation. Privilege
authorization happens outside the protocol. Ordinary sessions can
inspect state, prepare plans and decline them.

Transaction events report `revalidate`, `apply`, `output`,
`complete` or `failed`. `complete` reports APT's completion. The
terminal response reports the overall status after Debstall's tracking
write. The possible terminal dispositions are `applied`, `declined`,
`changed`, `blocked` and `failed`. Prepare a new plan if it changed.

## Installing and upgrading recipes

Run the installed engine in an authorized root session. To build in a
rootless chroot during installation, start the engine through `sudo`
from a regular user account. Run trusted recipes and catalogs only.
The Bash worker can execute recipe hooks on the host. Review a local
pacscript before submitting it.

Recipe requests emit `output` and `decision` events. For a `decision`,
display the `prompt`, along with the APT `preview` when present. A
`confirm` decision takes a boolean. A `select` decision supplies ordered
`choices` and takes an array of one-based choice numbers. An empty array
selects nothing. `default` is a suggested answer of the same type.
Send the opaque decision identifier as `params.decision` and use a new
request ID for the answer.

```json
{"version":1,"id":"install","method":"recipes.install","params":{"recipe":"nvidia-repo"}}
{"version":1,"id":"choose","method":"recipes.answer","params":{"decision":"opaque-decision-id","answer":[1]}}
```

An accepted answer gets its own `{"accepted":true}` result. Continue to
read the original recipe request until it returns `{"status":0}` or a
nonzero status. Invalid answers leave the decision pending. For a `-repo`
installation, an empty package selection keeps the configured repository.
Closing stdin while a decision is pending ends the workflow. Earlier
transactions may already have succeeded. Refresh the installed groups
after a failed or interrupted workflow to display the actual state.

## Errors

- `invalid_json` or `invalid_request` for malformed messages.
- `unsupported_version` or `unknown_method` for unsupported requests.
- `invalid_params`, `not_found` or `unknown_plan` for invalid input
  or a package or plan that is unavailable.
- `permission_denied` for operations requiring a different session.
- `unsupported_operation` or `recipe_changed` for build requests that
  cannot use the approved clean-build plan.
- `decision_pending` when a request arrives while a recipe decision is
  pending, or `no_pending_decision` when an answer arrives without one.
- `backend_error` for an engine or operating-system failure.
- `tracking_failed` when APT applied the change and Debstall's tracking
  write failed. The frontend should report that APT succeeded and
  refresh the inventory.
