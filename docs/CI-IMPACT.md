# Forgejo PR verification scope

[Issue #84](http://forgejo.home/reinder/rocx/issues/84) scopes ordinary
`pull_request` verification. Main pushes and ordinary manual runs still run
all suites; the separate manual release workflow is unchanged.

| Changed surface | Required qualification |
| --- | --- |
| SVG renderer (`crates/rocx-render`) | Stable renderer tests and lint, renderer MSRV, experimental native/Wasm geometry and SVG parity, demo protocol/types and Firefox UI smoke; no independent core/layout tests or installed editor hosts |
| Layout geometry (`crates/rocx-layout`) | Stable layout and renderer tests and lint, layout and renderer MSRV, installed layout Python/native comparison, experimental native/Wasm geometry and SVG parity, demo protocol/types |
| Layout Python adapter/package | Layout Rust and installed layout Python/native comparison |
| Experimental Wasm manifest, source, types, demo, or demo launcher | Experimental native/Wasm parity, protocol/types and Firefox UI smoke |
| Core (`src`, `assets`, or relocated `crates/rocx-core`) | Core and downstream layout/renderer, Python, packed JS and installed MCP, plus docs. No Firefox on ordinary core-only PRs. |
| Core Python host (`python`) | Core Python+wheel, packed JS (uses installed Python for reference output), docs |
| Packed editor host and its own Cargo manifest/lockfile and npm manifest | Packed Node and Chromium editor; published declarations and shared oracles also qualify affected docs/Python |
| MCP crate and owned MCP tests/checkers | MCP MSRV, compiled inventory and coverage, native tests/lint and installed stdio |
| Documentation | Site build; shared inputs also qualify their consumers |
| Shared workspace and tooling, generated test/catalog inventories, unknown paths | All suites |

After the core move, `crates/rocx-core/examples/` still feeds documentation
snippets and the cross-language catalogs. Relocated test fixtures and catalog
inventories retain full coverage. The catalog checker also reads
`authoring_builders.rs` and `run_format_builders.rs`, so those Rust tests
qualify Rust, core Python, packed JS, and docs. Other native-only tests still
qualify core Rust. Both old and new paths count during a move.

Each workflow logs the diff range(s), escaped changed paths, ownership labels,
and resulting suite set. The selector takes the event's exact base/head commit
IDs, verifies both exist, and diffs from their unique merge base to the PR
head. Where checkout is a merge of those exact commits, it also includes the
base-to-merge delta. Renames are treated as delete/add, so both ownership paths
count. Incomplete history, missing or unrecognized revisions or selector,
ambiguous/empty diff, and unclassified paths cannot narrow coverage.

The small workflow bootstrap reads the selector from the PR base commit
instead of executing an altered PR copy in the classifier. The selector itself
and every workflow are shared inputs. The first PR introducing the selector
runs full verification because the base does not yet have it. Keep the bootstrap
in sync across the four workflows; it stages output before making it visible.
Read-only job permissions and non-persistent checkout credentials apply to
classification as well as suite execution.

Before [#69](http://forgejo.home/reinder/rocx/pulls/69), the workspace has no
SVG renderer package. Selected checks can
omit it only when Cargo workspace metadata loads successfully and the crate
directory is absent. A missing or malformed declared member, or an existing
crate not registered as the expected workspace member, fails qualification.
Once #69 is present, keep its workspace/experimental Wasm membership and
lockfile changes, paint example, and `renderer-test.mjs`. The Wasm workflow
generates native SVG witnesses for the mixed-size page and **both** section
pages, then runs every `demo/*.test.mjs` so later demo suites are picked up
without workflow edits. Preserve this scoped workflow (not an unconditional
package list or parity step) when resolving #69's CI/JavaScript conflicts.

## Watcher and branch rules

Expect these four aggregate job IDs for every ordinary PR, main push, or
ordinary manual run. Require successful completion of all four; do not use
optional heavy jobs or merely the presence of a workflow as the success signal.
Each aggregate verifies that classification completed and that its selected
jobs succeeded and its unselected jobs were skipped. Cancellation, unexpected
skip, or failure does not qualify.

| Workflow | Required aggregate job | Optional heavy jobs |
| --- | --- | --- |
| Verification | `verification-qualified` | `rust`, `rust-msrv`, `python` |
| Packed JavaScript consumer | `javascript-qualified` | `consumers` |
| Installed MCP stdio | `mcp-qualified` | `installed-mcp` |
| Documentation | `documentation-qualified` | `build` |

Match workflows and aggregate job IDs on the exact revision under review.
Confirm the Forgejo instance's rendered status-context names on the first
hosted run before changing protection rules. To verify selective behavior
after rollout, use a PR based on a commit containing the selector and #69:
a renderer source-only diff should run `rust`, `rust-msrv`, and `consumers`
with only renderer Rust and experimental Wasm/UI checks enabled;
`python`, `installed-mcp`, and `build` should skip. A layout source-only
diff also runs the layout Rust and installed layout Python checks.
An ordinary docs-only diff should run only `build` among the heavy jobs.
Inspect the selector log as well as the job verdicts. In the renderer
probe, the Rust logs should name only `rocx-render` in the test and MSRV
package lists. The JavaScript consumer should run both SVG parity and
Firefox smoke, but not the packed editor replay. Compiling core or
layout as a renderer dependency is not the same as running their tests.

Run deterministic selector tests with:

```sh
python3 -B -m unittest discover -s tools/ci -p 'test_*.py'
```
