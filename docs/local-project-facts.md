# Cognitive Gateway facts in the default local Pi profile

The default `cognitive_gateway` profile can read two Git-backed situations
from the local Gateway. Each fact describes the repository at commit
`5af4732ab15483b7655c0011b6fc0c1b025ea64c`.

| Resource ID | Published fact | Source at the pinned commit |
| --- | --- | --- |
| `cg-project-cargo-workspace` | `workspace.cargo_member_count = 9` | [Workspace member declarations](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/5af4732ab15483b7655c0011b6fc0c1b025ea64c/Cargo.toml#L1-L14) |
| `cg-project-cgsl-dev-edge` | `architecture.application_cgsl_dev_only = true` | [Application dependency declarations](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/5af4732ab15483b7655c0011b6fc0c1b025ea64c/crates/gateway-application/Cargo.toml), [dependency guard](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/5af4732ab15483b7655c0011b6fc0c1b025ea64c/tests/scripts/check-dependencies.py), [guard tests](https://github.com/MatthiasBurger-Coder/Cognitive-Gateway/blob/5af4732ab15483b7655c0011b6fc0c1b025ea64c/tests/architecture/test_dependencies.py) |

The existing `operator-smoke` resource contains synthetic fixture data,
including example architecture and coverage entries. The published project
facts include no coverage measurement. Publication of a coverage claim
requires the report and its reproduction command, measured scope, metric,
and commit.

## Tiny Swarm World test inventory

The task publisher (`--refresh` and `--current`) and snapshot checker
support an admitted Tiny Swarm World checkout without a root Cargo manifest.
The committed `pyproject.toml` must identify `tiny-swarm-world` and map
`tsw_core` and `tiny_swarm_world` to `modules/tsw_core` and its `src`
directory. The committed `pytest.ini` must list `modules/tsw_core/tests`
and `modules/tsw_native_linux/tests` in that order.

Only `cg-project-tests` is published. It records counts of eligible
tracked `test_*.py` files per root and the digest of the filtered Git
inventory. The private snapshot keeps paths and blob IDs. The publisher
never imports Python code. Sensitive and generated paths are excluded.
Both roots need eligible tests. A new revision rebuilds the inventory.
These counts do not measure pytest collection, execution or coverage.
Automatic workspace discovery and mandatory CG consultation remain Cargo-only.

## Refresh at task start

Use the [publisher](../scripts/publish-local-project-facts.py) on Linux with
Python 3.11+, a clean trusted Gateway checkout and an existing private
admission. The following example uses the default Pi binding. Keep the
store on native Linux storage outside the checkout. Use a fresh task
directory each time.

```sh
set -e
session=pi-local-cognitive-gateway
admission="$HOME/.config/cognitive-gateway/pi-local/admission.json"
binary="$HOME/.local/lib/cognitive-gateway/0.174-profile/bin/cg-mcp"
store="$(dirname "$admission")/project-snapshots"
mkdir -p -m 700 "$store"
task=$(mktemp -d "$(dirname "$admission")/task.XXXXXX")
python3 -B scripts/publish-local-project-facts.py --refresh --store "$store" \
  --repository "$PWD" --session "$session" --admission "$admission" \
  --output "$task/admission.json"
python3 -B tests/scripts/check-local-project-facts.py --snapshot \
  --repository "$PWD" --session "$session" --revision "$(git rev-parse HEAD)" \
  --admission "$task/admission.json" --binary "$binary" --client-version 1.10.0
```

Launch a fresh host with the task admission after successful verification.
Existing hosts retain their original resources. After changing branches or
worktrees, run the task-start command again. Use `--current` in place of
`--refresh` with a new output path to read a matching generation without
updating the store. A nonzero exit precludes using that output. A dirty
checkout yields `dirty`, a different HEAD on read yields `historical`, and
missing or unverifiable inputs yield `unknown`. Tracked files with filter attributes,
submodules and hidden index changes also prevent a current claim.

The [snapshot service](../scripts/project_snapshot.py) binds the canonical
worktree, Git common directory, admitted scope, principal and session.
The receipt identifies the full commit, generation and SHA-256 of the
sorted path-to-blob map. Situation evidence carries that source digest.
The reference digest covers the individual situation document.

- `cg-project-cargo-workspace` lists explicit `crates/gateway-*` members.
- `cg-project-dependencies` lists declared package names and dependency
  kinds per member, including aliases, inherited and target declarations.
- `cg-project-cgsl-dev-edge` checks the application declaration below.
  A conflicting edge prevents publication. Removing the application
  removes the rule from the task admission.
- `cg-project-tests` lists direct Rust integration test files and the
  dependency guard test when present. For a changed crate, use
  `affected_members` to select its own and downstream test directories.
  These are candidate tests. No test execution or coverage is inferred.

The first refresh indexes pinned Git objects. Later refreshes use Git
tree differences, treating renames as deletion and addition, and reparse
changed manifests and consumers of changed inherited declarations.
Only structural data is retained. The importer skips generated and
credential-shaped paths, never runs project code and writes no experience.

Writers serialize in the private store. Replacing the scoped `.current`
pointer commits the validated generation. Interrupted staging leaves
the previous pointer intact. Unreferenced files cannot serve reads.
A failed task export after publication reports `export: failed` with the
stored generation. Retry with `--current` and a new file. Use only the
publisher to read the store. A copied admission records freshness at export.

The [regression cases](../tests/architecture/test_project_snapshot.py)
extend the [#477 dependency-kind observation](engineering/qualification.md#codex-pilot-on-the-snapshot-task).
Run them and the pinned publisher regression on native Linux storage.

```sh
python3 -B -m unittest discover -s tests/architecture -p 'test_project*.py'
```

## Prepare and verify a pinned admission

Run from the checkout root in WSL with Python 3.11 or later. Run
`pi mcp list` to find the launch arguments for `cognitive_gateway`.
The following uses the default binding from the
[Pi setup guide](pi-local-setup.md). Set the admission path, session, binary,
and wire version from your launcher if they differ.

```sh
revision=5af4732ab15483b7655c0011b6fc0c1b025ea64c
session=pi-local-cognitive-gateway
admission="$HOME/.config/cognitive-gateway/pi-local/admission.json"
binary="$HOME/.local/lib/cognitive-gateway/0.174-profile/bin/cg-mcp"
staging=$(mktemp -d "$(dirname "$admission")/project-facts.XXXXXX")

python3 scripts/publish-local-project-facts.py \
  --repository "$PWD" --revision "$revision" --session "$session" \
  --admission "$admission" --output "$staging/admission.json"

python3 tests/scripts/check-local-project-facts.py \
  --repository "$PWD" --revision "$revision" --session "$session" \
  --admission "$staging/admission.json" --binary "$binary" --client-version 1.10.0
```

The publisher reads the manifests directly from Git and emits a private
candidate with both situations added to the selected mapping. Its existing
resources, including `operator-smoke`, remain available. The checker opens a
fresh stdio connection, calls `resources/read` and
`cg_situation_inspect_v1` for each fact, and compares the returned content,
scope, session, and provenance with the admission.

After both reads pass, back up and replace the active file. Run the same
checker again with `--admission "$admission"` to verify the active path.

```sh
cp -p -- "$admission" "$staging/previous-admission.json" &&
  mv -- "$staging/admission.json" "$admission"
```

Restart Pi or use `/reload`. Follow the
[scoped Pi read procedure](pi-local-setup.md#reproduce-a-scoped-read) with
`tools.mcp__cognitive_gateway__cg_situation_inspect_v1(request)` and one of
the complete reference objects printed by the publisher. Use the binding's
scope in the request envelope.

## Reproduce the architecture checks at the source commit

```sh
git worktree add --detach ../cg-facts-source "$revision"
(
  cd ../cg-facts-source &&
  bash tests/scripts/check-architecture.sh &&
  python3 -m unittest discover -s tests/architecture -p test_dependencies.py
)
```

The checker uses locked Cargo metadata. The tests include rejecting normal
and build edges from `gateway-application` to `gateway-cgsl` and accepting
the development edge.

## Expected provenance

Each response returns the Git commit as `provenance[].source_revision` and
the admitted document SHA-256 as `provenance[].reference.digest`. The latter
hashes the compact, sorted-key UTF-8 situation document. Its
`records.provenances[].source_reference` points to the manifest at that commit.

| Resource ID | Document SHA-256 |
| --- | --- |
| `cg-project-cargo-workspace` | `01abe3865592f401373e219657f6acbaee0bc97feaa9887c2438f8938a9b03a5` |
| `cg-project-cgsl-dev-edge` | `721c18a4a30f31ca6fbdc55349a8db01dc37fce2f7def7661210e7af0b1ff5db` |

Both resources returned these pins through `resources/read` and
`cg_situation_inspect_v1` on the active default binding, using the WSL
stdio launch and the Windows `wsl.exe` stdio launch. Both Pi launchers
reported the profile connected. A Windows Pi session also returned
`status: "ok"` for the development dependency fact through `codemode`.
The architecture guard and all seven dependency tests passed in a detached
checkout of the source commit.
