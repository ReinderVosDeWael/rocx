# Hosted PR feedback baseline

Public Forgejo Actions export, December 1–5, 2026: 54 run records and 121
attempt-one job logs. Counts below exclude push and release events. Times
are minutes:seconds, rounded to the nearest second. **Dispatch lag** is
earliest run creation to first runner receipt; job-level enqueue times were
not exported. **Runner time** sums receipt-to-terminal-marker intervals,
not overlapping wall time. **Last result** is creation to last exported
workflow stop, not necessarily successful qualification.

| PR and event base → head (SHA prefixes) | Runs | Jobs started / skipped | Dispatch lag | Runner time | Last result |
| --- | --- | ---: | ---: | ---: | --- |
| #97 docs only, `461e2856` → `fdae56d9` | 793–796 | 9 / 5 | 0:01 | 3:15 | 3:13, pass |
| #242 layout, `90cb2bec` → `bf677fb0` | [2118](http://forgejo.home/reinder/rocx/actions/runs/2118), Verification only | 5 / 0 (partial) | 0:06 | 17:39 | 26:55, Verification passed |
| #249 stacked layout, `9ee870e4` → `5c8fc6d5` | 2137–2140 | 14 / 0 | 17:58 | 41:03 | 42:09, pass |
| #250 web editor, `ff5780ca` → `942f387e` | 2154–2158 | 15 / 0 | 0:01 | 59:46 | 16:55, web failed |
| #250 web editor, `ff5780ca` → `4921ef78` | 2164–2168 | 15 / 0 | 0:02 | 45:20 | 12:40, web failed |
| #250 web editor, `ff5780ca` → `d3d2e948` | 2194–2198 | 11 started at export | 2:18 | Incomplete | Web passed at 12:40; other checks pending |
| #253 hook/tool only, `ff5780ca` → `74ce2edd` | 2209–2212 | 0 started; 14 pending statuses | Not started at export | — | Pending; no logs |

In the baseline, the four scoped workflows scheduled four selectors and four
aggregates. Up to six heavy jobs plus the path-triggered Web editor job made 15
non-skipped jobs. #97's five skips appeared as successful statuses; the
logs, not status counts, distinguish them. #249 compared against its actual
stack parent, not `main`. Its selector and #242's selected all ten suites:
the audit identifies `tools/check_renderer_consumer.py` as unknown. The #250
audits also selected all ten, with both unknown paths and shared inputs
including `.forgejo/workflows/webapp.yml`. These are not source-only layout
or web benchmarks. See [selector rules and required checks](CI-IMPACT.md).

No PR/base/head/workflow tuple had more than one run ID across the 14
exported PR pairs. Only attempt-one logs were
exported, so within-run retry count and overall retry rate are unknown.
#250's successive heads represent fresh qualification, not retries; the two
Web editor failures were distinct Firefox assertions. At the earlier two
heads all four other workflows finished despite those failures. See the
[merge queue record](PLAN.md#forgejo-layout-merge-queue) for separate,
historical unchanged-pair retries.

## Where the time went

- **Waiting before execution:** #249 Packed JS
  ([2139/1](http://forgejo.home/reinder/rocx/actions/runs/2139/jobs/1/attempt/1/logs))
  began 27:29 after run creation, about 9:16 after its selector ended. The
  heavy job ran 14:17. #242's Python job began 9:37 after creation; the
  Verification aggregate started about 8:30 after Python ended. These
  dependency-to-receipt gaps are scheduling proxies, not pure queue times.
  In #250's two finished waves Packed JS began after only 5–7 seconds but
  still ran 12:25–16:44.
- **Packed JS execution:** In [2156/1](http://forgejo.home/reinder/rocx/actions/runs/2156/jobs/1/attempt/1/logs),
  [2166/1](http://forgejo.home/reinder/rocx/actions/runs/2166/jobs/1/attempt/1/logs)
  and 2139/1, Playwright browser acquisition took 195/91/59 s (first
  Chromium download → headless shell ready), rustup bootstrap 84/118/60 s
  (installer download → stable installed), and the local Python wheel build
  44/27/40 s. Cargo reports 38/22/24 s for the first layout Wasm release
  build. Later packed-consumer work mixes separate builds, installed tests
  and artifact validation; don't classify its whole span as test execution.
- **Web editor execution:** The successful
  [2198/0](http://forgejo.home/reinder/rocx/actions/runs/2198/jobs/0/attempt/1/logs)
  spent 590 s on-runner. Rust bootstrap took 95 s, the Python wheel build
  35 s, Java download through extraction 163 s, and the subsequent
  LanguageTool preparation interval 109 s. Firefox package index fetch to
  ESR setup was 36 s. Reported Python test batches total 42 s; LanguageTool
  server start through the last Firefox PASS was 60 s. The separate bundle
  witness followed; do not conflate setup with browser tests.
- **Native/Python/MCP:** [2118/1](http://forgejo.home/reinder/rocx/actions/runs/2118/jobs/1/attempt/1/logs)
  took 405 s: 124 s reported by Cargo for compiling test targets and 162 s
  from first all-target tests to last result, before doctests and lint.
  Python `pytest` alone took 346/225/260 s for 1,022 tests in 2154/3, 2164/3,
  and 2137/3, separate from the initial 42/51/31 s wheel builds. [2167/1](http://forgejo.home/reinder/rocx/actions/runs/2167/jobs/1/attempt/1/logs)
  reported 215 s installed MCP pytest, plus 39 s compiling native tests,
  7 s running them, and 42 s building the release install.
- **Docs-only:** [794/1](http://forgejo.home/reinder/rocx/actions/runs/794/jobs/1/attempt/1/logs)
  ran 178 s. Rust bootstrap took 88 s, the Python wheel build 24 s, and
  MkDocs reported 0.83 s. The job also generates and checks reference
  material and uploads the site; MkDocs rendering is not the bottleneck.

## Local results and scope projections

| Change | Evidence | Limit |
| --- | --- | --- |
| Omit native debug symbols | Same 841 tests; cold compilation 46.57 → 36.41 s, full command 205.34 → 195.67 s, target footprint 23 → 3.1 GiB. Debug assertions and overflow checks stay enabled. | Local comparison, not a hosted timing. |
| Deduplicate packed catalog validation | Schema/OPC validations 75 → 15, retaining all 60 full-package byte comparisons. Combined catalog semantic opens 72 → 36. Qualify equal bytes once; reject any byte mismatch, including ZIP metadata. | Catalog phase only; independent installed consumers and their other checks still run. |
| Provision only the locked Chromium headless shell on packed PRs | Of the 59–195 s total acquisition in the baseline, the unused full Chrome download alone took 22.98 s (2139/1), 161.29 s (2156/1), and 61.61 s (2166/1). | These are measured historical intervals, not guaranteed savings. Headless shell, FFmpeg, system dependencies and consumer checks remain. |
| Isolate local Firefox scenarios | Same ten scenarios: 87.65 s serial; paired runs 55.09 s and 42.36 s. | No safe hosted parallel evidence. Full/affected hosted Firefox runs stay serial, including restricted scenario sets. |
| Narrow selection for owned paths | Local replay of 2115 and 2116: 10 → **8 suites**, not 7; 2137 and 2204 remain at 10. | Suite counts, not job counts or time estimates. Each job can cover multiple suites; shared and unknown inputs still require full coverage. |

With the new Web editor classifier, the projected PR graph has nine fixed
jobs (four selectors, four aggregates, and `webapp-impact`), up to six
scoped heavy jobs, and at most one `writing-journey` job. A confirmed
web-only diff that selects no scoped heavy suites projects to 10 jobs;
full selection projects to 16. These are graph projections, not guaranteed
reductions. In the isolated [#255 probe](http://forgejo.home/reinder/rocx/actions/runs/2243),
the base-loaded selector chose only Node (no Firefox scripts), and the
proofreading regression passed. The [main-target run](http://forgejo.home/reinder/rocx/actions/runs/2280)
then passed that same test and the existing full editor workflow before
[#255](http://forgejo.home/reinder/rocx/pulls/255) landed on `main`. These
runs verify routing and coverage on different bases, not a timing
comparison. Measure actual dispatch and execution on comparable
follow-up PRs before claiming a speedup.

Short local reproductions (with each suite's dependencies already set up):

```sh
# Compare debug levels 2 and 0 on equivalent clean, run-owned targets.
time env CARGO_PROFILE_DEV_DEBUG="$debug" CARGO_TARGET_DIR="$scratch" UV_NO_SYNC=1 \
  cargo test --locked -p rocx -p rocx-layout -p rocx-render --all-features --all-targets
du -sh "$scratch"
# Catalog regression witnesses; install Transitional schemas to run all cases.
uv run --no-sync python -B -m unittest tools.tests.test_catalog_validation
# Full packed qualification with locked Chromium available.
env -u CARGO_INCREMENTAL bash javascript/tests/check-packed.sh
# After building the editor and provisioning Firefox, geckodriver, LanguageTool
# and a disposable PostgreSQL 19 test DB, repeat with jobs=1 and jobs=2.
time uv run --no-sync python tools/check_editor_browser.py --core --jobs "$jobs"
# Selector regression tests.
python3 -B -m unittest discover -s tools/ci -p 'test_*.py'
```

Use the same explicit repeatable `--only SCRIPT` list in both Firefox modes
when reproducing a ten-scenario sample; the full current inventory may differ.
Use one scratch target at a time for the native cold comparison; record
its size and remove it before the next run. For exact-pair selector replay,
run `PR_BASE="$base" PR_HEAD="$head" GITHUB_OUTPUT="$output" python3 -B tools/ci/impact.py`
with the selector under test and the corresponding head or verified merge
checked out. Run the corresponding base selector for the control.

## Priorities and acceptance

1. Measure dispatch separately from work. Limit redundant dispatches in
   stacks and qualify explicit ownership for renderer/webapp tools before
   changing suite scope. The eight fixed runner jobs are a count target,
   not evidence of eight expensive tests. Preserve full qualification when
   shared inputs change or classification is ambiguous.
2. Target the measured Packed JS critical path first when dispatch is
   prompt: pinned toolchain/browser provisioning and repeated builds.
   Measure restore/setup/build separately. Apply the same provisioning
   experiment to the long Java/LanguageTool setup in Web editor before
   cutting Firefox coverage. Keep independent scratch builds and installed
   consumer replay genuinely independent.
3. Profile Python and installed MCP by test duration where execution is
   several minutes. Verify exact DOCX bytes, schemas, independent installed
   consumer paths, PostgreSQL 19 and Firefox coverage after changes.
4. Recheck equivalent PR classes and an actual stack; retain exact-pair
   checks, aggregate names, fail-closed skips and main/manual coverage.
   Report raw values and medians from at least three comparable hosted
   observations per side, with cold/warm cache and dispatch lag separated.
   Compare end-to-end feedback, runner time, started/skipped jobs and retries.
   No speedup claim until measured; finish the pending hook/tool-only sample.

## Reproduce

Use [public Actions](http://forgejo.home/reinder/rocx/actions) metadata for
`created`, `stopped` and the event base/head. Save each
`/reinder/rocx/actions/runs/N/jobs/J/attempt/1/logs` response as
`run-N-job-J.log` alongside `run-N.json`; substitute higher attempt numbers
to audit retries separately. The December export is at
`/tmp/opencode/rocx-ci-public-evidence` on the measurement host, not checked in.

```sh
evidence=/tmp/opencode/rocx-ci-public-evidence
python3 -B - "$evidence" 2154 2155 2156 2157 2158 <<'PY'
import json
from datetime import datetime as dt
from pathlib import Path
import sys

root, *ids = sys.argv[1:]
root = Path(root)
runs = [json.loads((root / f"run-{n}.json").read_text()) for n in ids]
created = min(dt.fromisoformat(r["created"]) for r in runs)
starts, completed = [], []
skipped = 0
for n in ids:
    for log in sorted(root.glob(f"run-{n}-job-*.log")):
        lines = log.read_text().split("\n")
        if any("Skipping job" in line for line in lines):
            print(log.name, "skipped")
            skipped += 1
        elif "received task" in lines[0]:
            start = dt.fromisoformat(lines[0].split()[0])
            end = next((dt.fromisoformat(line.split()[0]) for line in lines
                        if "🏁  Job " in line), None)
            starts.append((start - created).total_seconds())
            seconds = (end - start).total_seconds() if end else None
            if seconds is not None:
                completed.append(seconds)
            print(log.name, "start after", round((start - created).total_seconds()),
                  "runner seconds", round(seconds) if seconds is not None else "pending")
print("started", len(starts), "skipped", skipped)
if starts:
    print("first receipt after", round(min(starts)), "seconds")
    print("runner seconds (complete logs only)", round(sum(completed)))
if all(r["status"] in {"success", "failure", "cancelled", "skipped"} for r in runs):
    print("last result after", (max(dt.fromisoformat(r["stopped"]) for r in runs)
                                - created).total_seconds(), "seconds")
PY
grep -nE 'Selected suites:|unknown path|Full verification:' "$evidence/run-2137-job-0.log"
grep -nE 'downloading installer|installed - rustc|Building rocx @|Built rocx|Chrome.*(Downloading|downloaded)|Downloading Chrome|Finished .*profile|🏁' \
  "$evidence/run-2166-job-1.log"
```

Subtract the timestamp on the first marker from the last for each explicitly
named phase; use emitted Cargo/pytest durations when available. Keep
overlapping or opaque work mixed/unknown. For a busy batch, record each job's
dependency-complete → receipt gap separately; use actual eligible enqueue
→ receipt only if the runner/Forgejo exposes it. Match rerun records by full
event base/head and workflow, not PR number or latest status alone.
