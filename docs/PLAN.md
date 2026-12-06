# Active plan — editing existing DOCX files

## Webapp first, backed by rocx-core

Bring the landed Writer toolbar into conformance with
[`WRITER-RIBBON.md`](WRITER-RIBBON.md). Qualify the actual Svelte workspace
against the native host in both editing modes at desktop and 390 CSS pixels.
Text-copy Replace All must use one browser undo transaction across paragraphs.
Local Firefox and Chromium replay verified one Undo/Redo, literal replacement,
and preserved blank lines; Firefox also verified the preceding edit remained
in history.
The Firefox core review smoke now checks that working revision restore closes
File history, returns focus and selection to the document, and exports the
exact earlier bytes. A rejected restore stays in the dialog; cancel returns
focus to File without changing the working revision. Restoring a changed row
or a shorter projection moves focus to the same or nearest surviving row with
a fresh caret, as witnessed by a real text replacement and tracked paragraph
rejection.
On #279 at `e62a5966`, hosted run 2475 and a local Firefox ESR 153.8.0esr /
geckodriver 0.36.0 replay returned HTTP 200 for proofreading validation and
preview but hid Accept after focus returned to the document. The corrected
handoff passed the LanguageTool 6.6, 390px toolbar, and working restore smokes
on those same browser versions. Local baseline and fixed logs are
`esr-proofread-reproduced-e62a5966.log` and `esr-proofread-explicit-assets.log`
under `/tmp/opencode/rocx-ribbon-evidence/`; the hosted gate still needs the fix.
Hosted #279 run 2485 at `d0d7589b` then reached direct writing and timed out
after exact Undo and reupload. The Bookworm ESR witness reproduced it with
the window inactive: row 2 became `activeElement` and retained its range,
but no focus event enabled the visible command. The test now makes the
window active and verifies row focus enables the command while
`selectionchange` is still blocked. Bookworm ESR passed this replay, the
390px toolbar, and both PostgreSQL 19.0 library smokes. See
`esr-direct-2485.md` in the same evidence directory.
Hosted #279 run 2490 at `fc3608cc` stopped when Enter left the 390px Font
flyout closed. Bookworm ESR reproduced the exact failure with Font still
`activeElement` in an inactive frame: trusted Enter produced no click.
Reactivating the existing window and frame before the same single Enter
restored native activation. The smoke checks frame focus and records
trusted input, focus, and flyout state on failure. All 12 journeys passed
serially on Bookworm ESR against the native host, PostgreSQL 19.0, and
LanguageTool 6.6. See `esr-2490.md` in the evidence directory. Keep the
hosted gate pending on the corrected head.

**Guarded formatting cutover gate ([#277](http://forgejo.home/reinder/rocx/issues/277)).**
The native host now uses the
[core guarded formatting proof](NATIVE-EDITOR-GUARDED-FORMAT.md) rather than
inferring edit eligibility from the direct-write probe and decoded run
properties. The real HTTP witness admits whole-run Bold over `thick`,
preserves that underline, rejects a split and direct `mirrorIndents` without
creating a revision, and confirms exact-byte Undo. Keep the cutover gated
on the shipped runtime witness and exact-head hosted checks below.

**Native editor migration ([#261](http://forgejo.home/reinder/rocx/issues/261)).**
The `rocx::editor_demo` text-copy path owns the built-in proposal, bounded
main-story extraction in XML order (including table cells), and fresh
formatted DOCX export. It does not produce anchors or replace
`ImportedDocument`. The preserving adapter can use its conventional-main
upload envelope and direct-leading-Title check plus an exact ZIP-payload
comparison for no-op layout edits. See the
[Python DOCX audit](NATIVE-EDITOR-DOCX-AUDIT.md) for the handoff and the
remaining formatting and integration checks.
Local qualification matched the entire fresh DOCX across native Rust,
installed Python and packed Node/Wasm, including independent python-docx
readback. Installed Chromium matched the Node bytes. The native HTTP cutover
and exact hosted gates are still separate in #262 and #260.

**Current priority — remove Python from final hosted service runtimes
([Forgejo #260](http://forgejo.home/reinder/rocx/issues/260)).** The Python
binding is a separately shipped SDK. Implement missing DOCX behavior in
`rocx-core` (#261); call it directly from the editor host (#262). Migrate the
PostgreSQL library (#263), service adapters and launchers (#264), product
runtime packaging and demos (#265), and verify deployed binaries, images,
and entrypoints (#266). Before cutover, run the shipped services and editor
demo on a clean host without Python or uv and verify editing, save/reopen,
restore, undo, export and proofreading. Repository docs, CI, tests, build
helpers, release tooling and hooks may use Python; #267–269 are out of scope.

**Deployment witness (#266):** use the
[runtime audit and smoke](DEPLOYED-RUNTIME-QUALIFICATION.md), not an empty
`PATH` or a launcher supplied by the test runner. The `113bbaee` default
native archive, editor image and actual `just demo 0` passed in audited
Python-free runtimes. Direct write, scoped Bold, exact undo/export,
PostgreSQL 19.0 save and restore across editor restarts, and real
LanguageTool 6.6 proofreading passed. Cargo's optional PyO3 index metadata
is audited separately from runtime files and linkage. Record exact digests
in the witness and requalify later integrated heads. The core formatting
profile, inherited toggles and run reconstruction were not covered by this
deployment witness.

**Coordinate [#275](http://forgejo.home/reinder/rocx/pulls/275) after exact
qualification.** The default archive, image and committed `just demo 0` at
`4990141c` passed [#277](http://forgejo.home/reinder/rocx/issues/277), keeping
thick underline during whole-run Bold, restoring exact upload bytes on Undo,
and refusing unsupported partial splits and `mirrorIndents` without a
revision. The hosted Rust 1.88 job compiled successfully but run 2426 then
failed on the compiled Rust-to-MCP inventory. Close the new inventory
obligations with the same core proof through MCP and exact-byte installed
stdio tests; do not relax the coverage gate. At `0a1e6dee` those gates,
Rust, Python, docs and Firefox passed; the packed consumer found a missing
`w:zoom/@w:percent` in the independent guarded-format fixture. Correct the
fixture, keep the schema and package checks, requalify the resulting head
and coordinate landing with #271–274 and #276.

**Writer toolbar ([#270](http://forgejo.home/reinder/rocx/issues/270),
[PR #274](http://forgejo.home/reinder/rocx/pulls/274)).**
`feat/writer-tabbed-toolbar` organizes the existing text-copy and preserving
commands above the writing area without changing HTTP, storage, or page layout.
Desktop and narrow Firefox comparisons accompany the PR. The toolbar smoke
checks keyboard navigation, selection and draft retention, and exact DOCX
bytes after undo; run it on the native `rocx-web` host after #275. Keep the
existing browser journeys for editing, review, proofreading, library restore
and export. Run 2450 reached the new witness but Firefox ESR did not deliver
keyboard Undo after the edited-file download. ESR 153.8 reproduced the
timeout locally; reactivating the existing WebDriver window and frame
before Undo passed with both export assertions intact.
Retain `/tmp/opencode/rocx-writer-toolbar` until hosted
qualification and integration, then clean it up after the active session ends.

**Product milestone: saved version history and restore.** The Recent saved
documents panel lists durable PostgreSQL revisions newest first, with the
current saved version marked. Restoring an older version appends a new head
using the selected revision's exact DOCX bytes and saved name; the original,
document identity and earlier receipts stay unchanged. Save and restore both
compare the expected head before advancing it, and an exact restore retry
replays the receipt without appending again. Restoring does not change an
open editor: reopen separately to use the new head.

[#263](http://forgejo.home/reinder/rocx/issues/263): `rocx-library` ports
the product storage and offline importer to Rust without changing the
deployed PostgreSQL schema or receipt fingerprints. Eight Rust tests passed
on Rust 1.88 against PostgreSQL 19.0, including independent save/restore
connections, receipt replay, exact DOCX bytes and migration rollback.
The Rust CLI also migrated an independent python-docx fixture, preserving
exact original and saved payloads, header and receipts. The integration
branch still needs to wire this crate into the native web server and run
the full product gates before retiring the Python product entry points.

The single-user web library is independent of the expiring edit session.
PostgreSQL replaces the earlier local-file backend; only the separate offline
importer reads old SQLite libraries.

Use PostgreSQL 19 in Compose and hosted verification. Qualify the official
image's major-version-specific data directory under `/var/lib/postgresql`,
new installations, and a logical upgrade from a 16 database without
modifying its old volume. Keep advancing the merge queue and the next
product slice concurrently. Direct native paragraph writing is in progress
in `/tmp/opencode/rocx-direct-paragraph-writing`; qualify typing, cancel,
apply, stale-base rejection, undo, and downloaded DOCX readback before
landing it. Retire the worktree after integration and verification.

Direct-write checkpoint: `/api/core/write` validates the opening, exact
revision, source digest, row and expected original text. Native rocx applies
the smallest single Unicode-scalar splice; no-op and rejected writes leave
the head unchanged. Independent tests cover stale requests, insert/delete,
safe empty rows, reinsertion and exact-byte undo. Firefox exercised native
draft undo, cancel, apply and preserved DOCX readback. The hosted journey
in run 2253 exposed a stale proofreading-test selector after native drafting
wrapped that panel to make it inert during a draft. Scope the selector to
the preserving workspace and require a fresh Firefox gate. Paragraph
boundaries and an OS-level IME are separate qualification gates.

**Native editor host ([#262](http://forgejo.home/reinder/rocx/issues/262)).**
`rocx-web` now serves the preserving opening, direct-write, review,
undo, transient history/restore and exact download routes on loopback.
Its HTTP tests use a python-docx-authored fixture and compare untouched
package payloads and restored downloads byte for byte. The host also serves
the core text-copy helpers, guarded range formatting and paragraph
styles/spacing, PostgreSQL library, and optional rewrite/proofreading bridge.
Native HTTP checks passed with PostgreSQL 19.0 (save, conflict, replay,
restart, history, restore, and exact edited/original recovery) and real
LanguageTool 6.6 (UTF-16 correction, deterministic rewrite without model
credentials, and editing while the bridge is unavailable). The deployed
runtime smoke and unchanged Svelte journeys remain separate gates. The
[HTTP and toolbar parity inventory](NATIVE-EDITOR-HTTP-PARITY.md) records
the route coverage, the native toolbar adapters and the compatibility
checks. The #274 Writer tab witness passed independently against the native
host, and both PostgreSQL 19 Firefox save/restore/recovery and two-tab
conflict journeys passed. That toolbar checkpoint was `57c03f25`;
the packaged candidate must also include the #277 fix above. Keep
`/tmp/opencode/rocx-no-python-262` until the parent has integrated the branch
and the packaged verification is finished; its build outputs are disposable.

PostgreSQL 16 qualification: 157 Python tests passed, including independent
concurrent connections, save receipt replay, conflict rejection and the
offline migration. Firefox recovered the exact original and edited DOCX
after restarting the editor and exercised a two-tab conflict. A separate
Compose run removed and recreated the database container while keeping its
volume; the non-superuser application role reopened both byte streams.
PostgreSQL 19.0 also passed all 24 storage, HTTP and migration tests on a
dedicated database, and both Firefox restart and conflicting-save journeys.
The [16.15 → 19.0 upgrade replay](POSTGRES19-QUALIFICATION.md) retained
documents and save receipts; the next save remained readable after recreating
the 19.0 container with its volume.
Store the uploaded original and exact accepted DOCX, not reconstructed
text. Save explicitly; never imply an unstaged edit or preview was saved.
Reject a competing tab's stale head, and make an identical save retry
idempotent if the first response was lost. Qualify reopening from the
recent-documents UI after an actual server restart, including original
download, header preservation and exact digest of the recovered revision.
Develop this slice on `feat/webapp-saved-documents`, stacked on
[the toolbar and preserving-editor PR](http://forgejo.home/reinder/rocx/pulls/250).
Keep saved revisions separate from transient undo history: accepting a
proposal or toggling bold changes the working revision; only an acknowledged
library save promises recovery after restart.

Version-history qualification: Firefox listed two saves after an editor
restart, restored the older one, then reopened and independently read back
the exact edited DOCX and its unchanged original after another restart.
The two-tab witness rejected a stale restore and preserved the losing tab's
downloadable local edit. HTTP tests verified receipt replay after restart;
independent PostgreSQL connections verified that simultaneous save and
restore against the same head cannot both succeed. Run `just check-editor`
for the browser journeys. Transient undo and accepted-but-unsaved edits do
not appear in the durable history.

The first product is the webapp; `crates/rocx-core` is the programmatic
document-editing product. Prioritize core and renderer slices by the user
workflows they unblock. Keep the existing layout qualification gates for
claims about pagination. The [web editor plan](WEB-EDITOR-PLAN.md) defines
the broader pilot; start with a local workflow people can exercise today.

1. **Review a passage rewrite locally** ([#178](https://github.com/ReinderVosDeWael/rocx/issues/178)).
   Select, ask, inspect before/after, accept or reject, undo, download and
   reopen. Prove that generating a proposal never edits the page and an old
   proposal cannot replace new text. Record deterministic browser evidence
   separately from live-provider evaluation.
2. **Keep the DOCX when accepting.** First prove a digest-bound replacement
   in `rocx-core` against an independent fixture with unrelated formatting
   and a header. Next, drive the same operation from the webapp on an
   immutable opening; accepted preview bytes must be the bytes downloaded.
   The current plain-text-copy export cannot qualify this preservation gate.
3. **Qualify a writing task with users.** Use a recurring report and an
   account brief to measure open → review → export completion. Record the
   first blocker per file, unsupported content, task time and stale-edit
   outcomes. Verify save/reload and two-tab conflict handling before calling
   the webapp a durable workspace. Pilot users and corpus still need selection.

The [five-file text-copy baseline](WEBAPP-CORPUS-BASELINE.md) found that
readable exports lost headers, sections, tables, bold runs and a Writer
drawing. Keep an exact original download alongside the edited text copy;
qualify them separately from a future core-preserving edited export.

Local review checkpoint: the compiled Svelte app and loopback server passed
`python tools/check_editor_browser.py` in Firefox. This verified example-mode
generation, rejection, exact selection replacement, undo/redo, stale proposal
invalidation, edited DOCX readback, and byte-identical original download.
Provider transport passed tests against a local mock endpoint; no live model
quality, latency or cost result is claimed.

Core checkpoint: the [reviewed replacement example](../crates/rocx-core/examples/reviewed_replacement.rs)
passed four independent fixture tests for preservation, stale source, bad
target and no-clobber behavior, plus the 67-test imported-editor suite. Run
`python -m unittest tools.tests.test_reviewed_replacement` with python-docx
installed to reproduce the fixture checks. Web integration still needs
an authoritative mapping from a displayed selection to its original block;
the current flat paragraph list is not such a mapping. The
[web-to-core contract](WEBAPP-CORE-EDIT-CONTRACT.md) specifies an immutable
opening, row-scoped selections and an accepted preview download. The local
implementation uses a separate direct-body review view; flattened text-copy
paragraphs cannot be submitted to it as native targets.

Preserving browser checkpoint: `just check-editor` passed three Firefox
journeys against the integrated server and checkout-built native binding.
A manual edit after an astral character and an offline-generated edit in a
second paragraph both downloaded with the reviewed SHA-256. Independent
readback verified the two intended changes, original bytes, untouched table,
bold run, header and non-main package payloads. The core API is local and
in-memory: this does not qualify durable save, cross-user access, or general
formatting support.

**Current priority: the DOCX formatting toolbar.** Before durable save,
advance all non-AI groups in the [toolbar inventory](WEBAPP-TOOLBAR.md) in
parallel, integrating independently verified commands rather than waiting
for every group to finish. Keep outstanding features visible in the inventory.
For the core formatting controls,
support Bold and Italic on a selected passage, and Normal / Heading 1–3 on
the active paragraph. Both the starter proposal and a supported uploaded
DOCX should expose the formatting workspace. Show what is applied to the
selection, support keyboard shortcuts and undo, and verify the downloaded
Word style and exact formatted range with python-docx. Retain unrelated
content and reject edits that cannot be made safely through the core.
Include a document's custom paragraph styles and the ability to create and
apply a named paragraph style. Expose before/after paragraph spacing (points)
and line spacing (multiples), and distinguish explicit values from inherited
style settings. For reviewed text replacements, offer attributed Word Track
Changes: test the actual inserted/deleted markup and author in the exported
package. This is separate from tracking formatting revisions or providing a
global editing mode. Follow-on toolbar coverage includes alignment, indents
and lists, with exported OOXML and preservation checks per feature.
Resume reload recovery and two-tab conflict handling after this milestone.

Run the pinned LanguageTool distribution as its own independently deployable
HTTP microservice. Neither the browser nor the editor process/package includes
the runtime or dictionaries. `just demo` starts the editor alone;
`just dev-stack` is the local two-service convenience launcher. Support
an external service URL with no JVM on the editor host. Verify
the distribution before it runs,
and check spelling/grammar without forwarding document text to a hosted
service. Qualify suggestions and UTF-16 offsets against the bundled engine
and verify stale-result rejection and native undo in the text-copy editor.

Verified the independent LanguageTool 6.6 Docker image, `/v2/languages`
readiness, and a real check from the unpacked editor with no Java on its
PATH. The editor artifact contains no grammar distribution or service
launcher; editing still works when the service is down. All 133 local Python
tests passed, as did the integrated Firefox journeys, including grammar
correction in the text copy and native correction preview/accept/undo.

Active implementation worktree: `/tmp/opencode/rocx-webapp-ai-review`.
Remove after integration and verification, once its development sessions
are finished.

## Browser writing demo (#173)

**Python-free demo delivery ([#265](http://forgejo.home/reinder/rocx/issues/265)).**
The Node layout stager passes the protocol and staging tests and produces the
same 56 files as the Python stager, including the native font atlases and
the locked Wasm build. `just layout-demo` now uses Node. A clean Debian-based
container with Node 26.13.1 and no Python or uv built the layout demo with
networking disabled after dependency fetch, then served and instantiated the
Wasm, verified fixture bytes, rejected a busy port and shut down/restarted
without leaking staging. Firefox against the new launcher passed the existing
worker, pointer, typing and independent DOCX readback checks.
The opt-in native bundle path combines the built host, compiled UI and only
the Node adapter/supervisor files. With the additive #262 host
(`259c5ed0`) and #264 adapters (`ddbdbb0d`), the unpacked entrypoint passed
its process-lifecycle smoke without Python, uv, Java or Cargo, and the
opt-in Linux Compose service reached health before and after restart.
This is packaging evidence, not qualification of the combined editor
features. Run the same lifecycle smoke and #266's product journeys on
the final combined archive before switching `just demo` or the default
package.
The #266 helper (`6a1dd0a0`) runs the actual committed `just demo 0` recipe
from a disposable checkout. Build its Linux x86-64 tool-only image with
`docker build --target demo-dev -f tools/ci/Dockerfile.no-python -t rocx-demo-dev .`.
The audited image built Svelte and the Rust PostgreSQL client from clean
checkouts without Python. `rocx-demo-dev:265` is retained locally for the
cutover smoke; remove that tag once the combined launch is recorded.
Require this check and the published-archive entrypoint check where
applicable after the real library and proofreading routes are integrated.
An intermediate #262 build at `5fef706f` passed #266's archive and Docker
entrypoint checks: no Python files or linkage, original and edited DOCX
bytes preserved through write, stale-write rejection, reopen, undo and
export; real LanguageTool correction; and exact PostgreSQL 19 save,
restart, restore and history. The archive SHA-256 was
`fe494ffbe6dc097ea4b9b2a1b8c59bfa4f9fcab1167aa9b289b3a86482e32e6b`
and the editor image ID was
`sha256:0c8d35482fa80c06db8bb27a05397fdec290160d6ee5772d6f0d465ab51e802b`.
The disposable images and storage were cleaned up. This build still
lacks working legacy toolbar actions, so do not switch the default on
this evidence. Replay the artifact checks and actual `just demo` on the
feature-complete candidate.
The standalone `just language-service` and `just language-tools` recipes
use the #264 Node launcher. With a PATH lacking Python and uv, the existing
verified cache started the real Java service, returned the expected spelling
replacement and responded to SIGTERM. PostgreSQL 19 and the independent
LanguageTool container also report no Python or uv runtime on PATH.

The cutover candidate integrates `57c03f25` with the #262 evidence from
`bacedc14`. `just demo` and the default archive use the same native host and
local adapter, while `dev-stack` can additionally provision the separate
LanguageTool service. The formatting differential caught source shapes
that the native typed view inadvertently admitted. The tightened HTTP
guard passes all 34 toolbar witnesses and leaves rejected sources
byte-identical; the core-level refactor remains separate. Firefox passed
all 11 editor scenarios, including real proofreading and PostgreSQL 19
restore/restart and conflicting tabs. Replay the actual committed launcher
and default tar/image in Python-free containers before PR integration.

## Forgejo layout merge queue

[#242](http://forgejo.home/reinder/rocx/pulls/242) now qualifies the guarded
paired-move, inherited locked-flow, weighted-row, and pinned-header slices
together against the live default branch. The earlier independent gates
covered smaller pairs; they do not stand in for this aggregate qualification.
Forgejo already records #243 (`832134a9`), #245 (`1b55dde1`), #247
(`589dadf6`), and #249 (`5c8fc6d5`) as merged into their original layout
topics. Verify #244, #246, and #248 in their original targets after the
aggregate gates pass, then verify all eight proposed tips on `main`. Keep
the existing profile limits: no general script handling, inherited-footer
spacing, or admission of the full layout catalog.

Hosted Webapp run 2370 reached the first PostgreSQL save but its HTTP test
client gave up after three seconds, before the server wrote its successful
response. The library HTTP tests now allow 15 seconds to observe the bounded
database-backed operation; runtime connection, statement, and lock limits
and the save/conflict assertions are unchanged.

**Closed:** [#51](http://forgejo.home/reinder/rocx/issues/51#issuecomment-1431).
[#210](http://forgejo.home/reinder/rocx/pulls/210), #211 and #212
reached `main` at `5ab521f5`, `874c0927` and `5e64f544` after all four
exact-pair gates passed. The closure audit also verified every earlier
acceptance commit on `main`. For #56, [#215](http://forgejo.home/reinder/rocx/pulls/215)
(column chart) and #216 (independent shape controls) reached `main`
at `0c1a7103` and `ab553f42`. #217 (labeled geometry) and #218
(formatted inline box) also landed at `94d11d9c` and `1fb9caba`.
[#219](http://forgejo.home/reinder/rocx/pulls/219) (foreground floating
box) landed at `7f2ce24f` after the four exact-pair gates.
Those five topics were cleaned up, and
[#56 is closed](http://forgejo.home/reinder/rocx/issues/56#issuecomment-1525).

The cross-paragraph comment slice passed native, installed Python,
106 native/Wasm cases, TypeScript and 61 demo tests. Firefox matched
207 SVGs and decoded rasters and 162 diagnostics across 81 fixtures.
All covered paragraphs are read-only, and an edit outside the range
preserves the comments part and the anchor geometry.

### #51 acceptance evidence

| Tracker acceptance | Evidence |
| --- | --- |
| Internal bookmark navigation | #165 verifies a keyboard jump to the destination sheet without moving the source caret or changing the URL. |
| Cross-paragraph and overlapping ranges | #189/#191 cover nested and crossing bookmarks and cross-sheet endpoints. [#211](http://forgejo.home/reinder/rocx/pulls/211) qualifies overlapping comments across four sheets, including edit protection for the unmarked interior paragraph. |
| Rich link children | #197 compares a linked hard line break to plain geometry; #199 does the same for an explicit left tab. #201 preserves the target and source media of a picture-only link without making it a text range. |
| Owner-local links and explicit actions | #204/#205/#210 test local and inherited margins with repeated relationship IDs, including first/even selection after repagination. The demo's on-demand action panel uses only the requested sheet's resolved body, picture and margin destinations. A trusted Firefox key activates the inherited first-footer URL; the probe intercepts the browser call and makes no network request. |
| Comment story policy and layout invariance | #193 covers bold/multiline read-only story paragraphs, crossing scalar anchors and unchanged body ink for metadata-only changes. #211 also compares unchanged paint to the unmarked cross-sheet neighbor and exact edited DOCX bytes across hosts. |

The action protocol passed 62 Node demo checks and the full Firefox
smoke. Open and paint remain inert; a stale reply cannot revive a
previous link button. Broader rich margin
content (#48), notes (#53), mixed text and picture placement (#55),
and catalog combinations (#57) still have independent acceptance.

**Closed: [#52](http://forgejo.home/reinder/rocx/issues/52#issuecomment-1501).**
[#213](http://forgejo.home/reinder/rocx/pulls/213) reached `main` at
`4e96b4c1` after all four gates; its topic worktree and branches were
removed. [#214](http://forgejo.home/reinder/rocx/pulls/214) qualifies
the corresponding complex result and reached `main` at `2375986d`;
its topic was removed. Verification run 1805 failed during hosted
setup. The unchanged pair passed the retried gates (1825–1828).
Keep TOC/raw, dirty/unlocked, unbalanced and deeper-cache rejections
explicit.

### #52 acceptance evidence

| Tracker acceptance | Evidence |
| --- | --- |
| Simple and complex caches | The sectioned opener has clean bare `DATE`, `TIME`, `AUTHOR`, `TITLE` and `SUBJECT` controls for both encodings. Instructions and marker runs are not selectable. |
| PAGE, NUMPAGES and REF policy | `73d74127`, `31b31f88`, #183 and #202 require a clean explicit lock for page counts and body REF. Opening, pagination and neighboring previews preserve the authored result; missing REF destinations are not resolved. |
| Nested and rich results | The [nested cache controls](../crates/rocx-layout/tests/fixtures/nested-cache.md) compare one locked same-encoding child in both forms and a saved direct RGB run with an ordinary literal. They compare source selection, byte-identical previews and unchanged field XML. |
| Dirty/malformed and unsupported instructions | Dirty or unlocked nested caches, missing complex end markers, deeper or mixed nesting, `TOC`, unknown instructions and switches stay guarded. There is no evaluation, linked fetch, bookmark navigation or automatic cache refresh. |

Both nested-cache PRs passed the hosted gates and are on `main`.
Page-dependent evaluation, broader authoring/editing of fields
and mixed catalog combinations are not implied by this stored-result policy.
The complex cache passed native, installed Python, 108 native/Wasm cases,
strict Clippy and TypeScript, and 62 demo checks locally. Firefox matched
211 SVGs and decoded rasters and 170 diagnostics across 85 fixtures.

[#165](http://forgejo.home/reinder/rocx/pulls/165) (bookmark navigation),
[#166](http://forgejo.home/reinder/rocx/pulls/166) (stored metadata caches),
and [#167](http://forgejo.home/reinder/rocx/pulls/167) (note-local hard breaks)
landed in order, ending at `b932333`. The first packed
gates failed when headless Firefox
ESR sent key events to an inactive document without activating the bookmark
button. The full local smoke passes on ESR 153.8 after WebDriver reactivates
the existing window. [#168](http://forgejo.home/reinder/rocx/pulls/168)
(a Writer cell witness) then landed at `5acdc9b`.
[#169](http://forgejo.home/reinder/rocx/pulls/169) through
[#172](http://forgejo.home/reinder/rocx/pulls/172) subsequently landed in order,
ending at `d14830f`. This adds guarded weighted cells, natural-wrap grid
controls, nine-level decimal lists, and point bookmarks.
[#173](http://forgejo.home/reinder/rocx/pulls/173) and
[#174](http://forgejo.home/reinder/rocx/pulls/174) then landed at `e0b80c26`
and `ff6adeac`, followed by [#175](http://forgejo.home/reinder/rocx/pulls/175)
at `2c449274` and [#176](http://forgejo.home/reinder/rocx/pulls/176) at
`b1940146`, after all four exact-pair gates passed. The ellipse implementation
[#177](http://forgejo.home/reinder/rocx/pulls/177) and format controls
[#178](http://forgejo.home/reinder/rocx/pulls/178) then landed at `ac7cd08e`
and `b4431dbf`. [#179](http://forgejo.home/reinder/rocx/pulls/179)
through [#182](http://forgejo.home/reinder/rocx/pulls/182) subsequently
landed at `87531896`, `064a690a`, `64cc9905`, and `64b1539d`. These add
final-view format revisions, saved margin metadata and default-tab intervals.
[#183](http://forgejo.home/reinder/rocx/pulls/183) and
[#184](http://forgejo.home/reinder/rocx/pulls/184) then landed at
`34372d73` and `134f3fc9`, with locked page-number story caches
and TIFF decode controls. The TIFF controls did not change admission.
[#185](http://forgejo.home/reinder/rocx/pulls/185) and
[#186](http://forgejo.home/reinder/rocx/pulls/186) landed at `22d72749`
and `320328c2`, adding guarded TIFF paint and direct crop controls.
[#187](http://forgejo.home/reinder/rocx/pulls/187) through
[#190](http://forgejo.home/reinder/rocx/pulls/190) landed in order at
`6decdf0d`, `8b543da0`, `45e22a56`, and `fe2a0714` after all four
exact-pair gates passed. They add crop painting, axis-only mirrors,
overlapping paragraph-local bookmarks, and cross-paragraph controls.
The unchanged #187 pair passed after installed MCP run 1568 failed to
resolve `index.crates.io`. [#191](http://forgejo.home/reinder/rocx/pulls/191)
projects cross-paragraph bookmarks and landed at `e25f691f`. The comment
controls [#192](http://forgejo.home/reinder/rocx/pulls/192) landed at `6d045955`.
[#193](http://forgejo.home/reinder/rocx/pulls/193) and
[#194](http://forgejo.home/reinder/rocx/pulls/194) landed at `ea00a966`
and `609ee202`, adding guarded comment range/story metadata and rotation
controls. Square right-angle paint [#195](http://forgejo.home/reinder/rocx/pulls/195)
and hard-break controls [#196](http://forgejo.home/reinder/rocx/pulls/196)
landed at `087d7ef5` and `b8d947b9`. Linked hard breaks
[#197](http://forgejo.home/reinder/rocx/pulls/197) and opt-in Firefox collection
[#198](http://forgejo.home/reinder/rocx/pulls/198) landed at `6dcd6e66` and
`a966a51b`. [#199](http://forgejo.home/reinder/rocx/pulls/199) projects an explicit
left linked tab and [#200](http://forgejo.home/reinder/rocx/pulls/200) adds
picture hyperlink controls. [#201](http://forgejo.home/reinder/rocx/pulls/201)
projects the picture-only destination as drawing metadata.
[#202](http://forgejo.home/reinder/rocx/pulls/202) projects clean locked
body REF caches without resolving bookmark names. [#203](http://forgejo.home/reinder/rocx/pulls/203)
adds header-local relationship controls.
[#204](http://forgejo.home/reinder/rocx/pulls/204) qualifies guarded
default-header links and [#205](http://forgejo.home/reinder/rocx/pulls/205)
extends that profile to default footers. #199–#203 merged through
`c0fb7402` after the unchanged #199 pair passed all four gates on retry.
#204 merged at `8805486e` after all four exact-pair gates passed.
A complete #57 replay at `9b659851` compared all
15 archives and the exact cold rejections across the three bindings.
The [catalog record](CATALOG-LAYOUT-AUDIT.md) keeps package identity
separate from layout qualification: none of the archives opened.
Verification 1665 on #199 failed without its qualification aggregate;
the available Core Python log ends during passing tests. The unchanged
`a966a51b..0968c6a0` pair replayed successfully.
[#206](http://forgejo.home/reinder/rocx/pulls/206) adds Office Math controls;
[#207](http://forgejo.home/reinder/rocx/pulls/207) checks native media and
outline ownership. #205–#207 merged at `08d570ec`, `57eb0435`, and
`8544fcf3` after all four exact-pair gates passed. The fraction
implementation [#208](http://forgejo.home/reinder/rocx/pulls/208) reached
`main` at `91ded145`; broad math coverage and desktop Word qualification
remain open. #209 Documentation run 1754 and #210 Verification run 1757
stopped without their qualification aggregates. Both unchanged pairs
were reopened for fresh hosted gates.
The #209 retry landed at `8ffd8035`. The #210 MCP retry (1772)
failed at `sh.rustup.rs` toolchain bootstrap; the exact pair was retried
on `main`. No gate was waived.
Hosted Verification 1545 and 1549 failed on the new stable Clippy
constant-chunk lint in the TIFF loop. The fixed-size slice conversion
passed the Rust 1.88 TIFF test and local strict Clippy. The corrected exact
pairs for #185 and #186 passed before integration.
Hosted runs 1485, 1486, and 1488 for #179 ran out of disk space during
runner checkout. Reopened the unchanged `b4431dbf..87531896` PR for fresh
qualification. Runs 1505–1508 passed on the exact unchanged pair before integration.
Require fresh hosted checks for each exact base/head
pair before merging. Desktop Word and physical-display IME qualification
are separate from these gates.

The first #169 packed consumer (run 1399) failed after build output stopped.
Fresh run 1427 passed on the unchanged `5acdc9b8..45072742` pair before
integration. Local build storage also reached zero free space during the
work; remove only run-owned artifacts and do not bypass hosted gates.

The 19-PR wave from [#124](http://forgejo.home/reinder/rocx/pulls/124)
through [#142](http://forgejo.home/reinder/rocx/pulls/142) landed in order
on `main`, ending at `ecb2cf8`. PR #124 unblocked when the
[Python rerun and verification aggregate](http://forgejo.home/reinder/rocx/actions/runs/941)
passed. Before each fast-forward, the exact base/head pair passed Forgejo's
Verification, Documentation, Installed MCP, and Packed JavaScript PR gates.
The [final push verification](http://forgejo.home/reinder/rocx/actions/runs/1133)
is separate from those PR checks.

This closes the merge wave, not the layout coverage gates. In particular,
the Writer kerning witness in #142 did not change admission; keep the
inherited `w:kern` guard until effective threshold behavior is qualified.
Historical GitHub PRs are unchanged.

Forgejo #157–#163 landed in order, ending at `62b584b`. Fresh PR runs
requalified the unchanged #158 and #159 heads after interrupted attempts.
The wave adds guarded implicit row splitting, inherited language and
theme faces, a mixed-weight kernel and locked control caches, and a
decimal-tab locale witness. It does not close the associated coverage issues.

Resolve all open Forgejo layout and renderer issues against their acceptance
criteria and the [layout completion gates](LAYOUT-PLAN.md#completion-gates).
The webapp-first product milestones above now authorize local implementation
of the [reviewed AI-first DOCX web editor plan](WEB-EDITOR-PLAN.md).

For [rich table cells (#50)](http://forgejo.home/reinder/rocx/issues/50),
[#168](http://forgejo.home/reinder/rocx/pulls/168) records a Writer
[mixed-weight cell witness](../crates/rocx-layout/tests/fixtures/weight-pair-cells.md).
[#169](http://forgejo.home/reinder/rocx/pulls/169) admits the same guarded direct weight independently of locked
controls. It checks native geometry, installed Python and Wasm preview bytes,
and Firefox SVG and decoded ink, without changing the sized sectioned
catalog's bold-cell rejections or claiming Word fidelity. Autofit, rich
cells, and the broader table interactions in #50 remain open.

For [active document grids (#47)](http://forgejo.home/reinder/rocx/issues/47),
the [Writer grid probe](LINES-GRID-RECORD.md) now includes natural wrapping
at 12 pt and 18 pt. Explicit 360/180-twip pitches change row advances and
rollover without changing Writer's horizontal wrap groups. The next
qualification step is desktop Word export of those same files; keep the
seven catalog first rejections and the section interaction guards unchanged.

For [#49](http://forgejo.home/reinder/rocx/issues/49), [#171](http://forgejo.home/reinder/rocx/pulls/171) extends the direct
decimal profile to nine contiguous levels with cumulative label templates.
Keep mixed formats, style links, overrides and explicit restarts guarded.
Compare body placement, generated labels and neighbor edit bytes across
native Rust, installed Python and Wasm with the
[nine-level controls](../crates/rocx-layout/tests/fixtures/deep-decimal-lists.md).

For [bookmark ranges (#51)](http://forgejo.home/reinder/rocx/issues/51),
the [point controls](../crates/rocx-layout/tests/fixtures/bookmark-links.md) in
[#172](http://forgejo.home/reinder/rocx/pulls/172)
qualify same-paragraph collapsed destinations without changing body geometry
or navigation state. The overlap slice pairs starts and ends by ID inside
one paragraph and reports ranges in start-marker order. Native, installed
Python, and 95 native/Wasm cases passed, including exact neighboring
preview bytes. Firefox 161 matched 116 SVGs and decoded rasters and 96
diagnostics across 48 fixtures. The marked and plain controls paint
identically. The next [cross-paragraph controls](../crates/rocx-layout/tests/fixtures/cross-bookmarks.md)
place the two endpoint paragraphs on consecutive sheets. Native, installed
Python and all 96 native/Wasm cases passed, including both shaped endpoints,
two-sheet selection, read-only guards and exact neighboring preview bytes.
Strict TypeScript passed; Firefox 161 matched 124 SVGs and decoded rasters
and 100 diagnostics across 50 fixtures. Comment stories remain separate.
The [comment controls](../crates/rocx-layout/tests/fixtures/comment-ranges.md)
isolate crossing anchors, rich story content, and metadata-only changes.
The next slice reports paragraph-local ranges and separately exposes
bounded story paragraphs with plain text, direct bold, and line breaks.
Native, installed Python, strict TypeScript, and all 97 native/Wasm cases
passed. They cover crossing anchors, cluster boundaries, unchanged layout
and byte-identical neighboring previews. Firefox 161 matched 128 SVGs,
128 decoded rasters and 108 diagnostics across 54 fixtures. Keep
cross-paragraph comment ranges, rich link interactions and automatic
margin balloons outside this slice.
The [hyperlink break controls](../crates/rocx-layout/tests/fixtures/hyperlink-breaks.md)
isolate an ordinary hard line break in an otherwise supported external
link. Native and installed Python matched single-range, two-region
placement, rejection, and exact neighboring preview bytes. All 98
native/Wasm cases and 61 demo checks passed; Firefox 161 matched 144
SVGs and decoded rasters and 120 diagnostics across 60 fixtures. Linked
page breaks and breaks embedded in a text run remain guarded.
The [linked-tab controls](../crates/rocx-layout/tests/fixtures/hyperlink-tabs.md)
isolate one explicit left stop. Layout matches plain body placement and
caret stops, keeps one region across the tab advance, and rejects
missing and non-left stops. Native, installed Python, 99 native/Wasm
cases, strict TypeScript and 61 demo checks passed. Firefox matched
146 SVGs and decoded rasters and 124 diagnostics across 62 fixtures.
The [picture-link controls](../crates/rocx-layout/tests/fixtures/hyperlink-pictures.md)
isolate a hyperlink containing only a picture, with an independent media
relationship and an unchanged extent. The picture placement reports the
guarded destination without a body hit or live SVG reference. Native,
installed Python, 100 native/Wasm cases, strict TypeScript and 61 demo
checks passed. Firefox matched 152 SVGs and rasters and 128 diagnostics
across 64 fixtures. Keep mixed text/image and story-owned link placement
guarded; explicit UI actions are separate.
The [header link controls](../crates/rocx-layout/tests/fixtures/header-links.md)
then isolate two story owners that reuse `rId1` for different targets.
Native placement resolves the selected owner's relationships, reports
read-only regions, and keeps story positions outside body hits. Native,
installed Python, 102 native/Wasm cases, strict TypeScript and 61 demo
checks passed. Firefox matched 173 SVGs and rasters and 142 diagnostics
across 71 fixtures. Keep footer, rich and activated story links separate.
The default-footer extension follows the same owner-local rule using
bottom-anchored story rows. Native, installed Python, 103 native/Wasm
cases, strict TypeScript and 61 demo checks passed. Firefox matched 182
SVGs and rasters and 148 diagnostics across 74 fixtures. First/even,
rich, and activated story links remain separate.
The first/even extension checks local and inherited owners through a
body edit that repaginates the first section. Native, installed Python,
105 native/Wasm cases, TypeScript and 61 demo checks passed. Firefox
matched 195 SVGs and decoded rasters and 158 diagnostics across 79
fixtures. The regions stay read-only; internal targets and rich story
children remain separate.
For the first cross-paragraph slice, preserve the existing start paragraph
and scalar fields and expose a distinct end paragraph only when needed.
Keep ranges within consecutive ordinary paragraphs in one section.
Protect all covered paragraphs from preview edits and keep existing jumps
at the start. Use the unmatched-ID control to check that a cross-paragraph
scan does not pair unrelated markers.

For [stored field results (#52)](http://forgejo.home/reinder/rocx/issues/52),
[#173](http://forgejo.home/reinder/rocx/pulls/173) makes simple `PAGE` and
`NUMPAGES` use the same explicit-lock rule as the guarded
complex form. The [simple-field controls](../crates/rocx-layout/tests/fixtures/stored-simple-fields.md)
prove that neither page placement nor an unrelated preview evaluates or
updates the cache. Rich, nested and arbitrary raw instructions remain open.
The [locked REF controls](../crates/rocx-layout/tests/fixtures/locked-ref.md)
give a real bookmark and a missing destination the same cached words.
The body slice accepts clean simple and complex `REF Name` only with
an explicit lock and an unquoted bookmark name. Native, installed Python,
101 native/Wasm cases, strict TypeScript and 61 demo checks passed.
Firefox matched 164 SVGs and rasters and 136 diagnostics across 68
fixtures. Preview bytes matched across bindings; locked REF remains
read-only and does not produce a bookmark link.

## Core crate directory move

Track the [crate move (#58)](http://forgejo.home/reinder/rocx/issues/58)
separately from layout coverage. Move the Rust package, its Rust tests and
examples, and bundled assets to `crates/rocx-core/`. Keep the published names
and root Cargo default unchanged. Before merge, verify the Rust package,
Python wheel and source distribution, and packed npm/Wasm replay.
Local checks passed: core Rust tests, Python DOCX readback, layout and MCP
all-target checks, packaged Rust and wheel quickstarts, wheel rebuild from
the Python source distribution, and byte-identical offline Wasm replay.
For [PR #68](http://forgejo.home/reinder/rocx/pulls/68), the first full hosted
run passed Rust, Python, docs, and MCP. The packed JavaScript check replayed
Wasm successfully but its Rustdoc inventory command needed an explicit
`-p rocx` with the virtual workspace manifest. Require all six hosted checks
to pass on the final head before merging. Remove the local topic worktree
after the PR lands and any local checks or follow-ups are complete.

## Forgejo migration

Move Git history and active remote branches to
`ssh://git@forgejo.home/reinder/rocx.git`, without deleting or rewriting the
GitHub source. Pause the layout merge queue for cutover. Preserve local
layout work and historical GitHub issue and PR links.

Run verification, packed JavaScript, installed MCP, documentation builds,
and release qualification in Forgejo Actions. Import historical tags
without publication triggers. Verify the new main branch and runner on the
target before switching the local default remote. Report any remaining
release credential, platform runner, or static-hosting prerequisites.

Forgejo picked up the first `main` workflow on its Debian Docker runner.
The initial Rust 1.88 run reached the layout tests but picked system Python
3.11 for PyO3. Use the managed Python 3.12 executable and library search path.
All 22 non-main Git refs were verified and Forgejo is the SSH `origin`.
Imported legacy jobs were canceled before dispatch.

All 20 open issues and 19 open PRs were [copied to Forgejo](FORGEJO-CUTOVER.md).
Minimum line spacing ([#22](http://forgejo.home/reinder/rocx/pulls/22))
landed on Forgejo `main` at `12222e2`. Resume the layout queue with #23
once the CI changes below are on `main`.

## Forgejo verification runtime and cost

Use the [hosted PR feedback baseline](CI-FEEDBACK.md) before claiming a CI
speedup. The December sample observed 9 started jobs for docs-only, 14 for
the layout stack and 15 per completed web wave. Stacked #249 took 42:09,
including 17:58 before the first runner; with prompt dispatch, Packed JS
still took 12:25–16:44 on #250. Prioritize exact-diff ownership and runner
dispatch separately from toolchain/browser provisioning, then profile Python
and installed MCP execution. Keep installed, byte-parity and browser gates.
The tool-only sample was still queued; collect its completed run and
higher-attempt metadata before comparing that class or claiming a retry rate.

Local CI changes retained 841 native tests: omitting debug symbols changed
cold compile time from 46.57 to 36.41 s, full command time from 205.34 to
195.67 s, and target size from 23 to 3.1 GiB. Packed catalog qualification
now validates 15 distinct byte streams instead of 75 copies while keeping
all 60 byte comparisons; combined semantic opens fell from 72 to 36.
Ten local Firefox scenarios took 87.65 s serial versus 55.09 and 42.36 s
paired. Keep hosted Firefox serial; local results do not establish safe
hosted parallelism. Selector replay narrowed 2115/2116 from 10 to 8 suites,
with 2137/2204 unchanged. The headless-only PR browser install removes an
unused download, not the whole 59–195 s historical acquisition interval.
The first [#255](http://forgejo.home/reinder/rocx/pulls/255) run exercised
the isolated probe base. The single proofreading regression then passed
the exact `main` pair (2276–2280) and landed at `352ed733`.
[#256](http://forgejo.home/reinder/rocx/pulls/256) passed
all four exact-pair gates (2259–2262) and reached `main` at `47e2223e`.
On [#257](http://forgejo.home/reinder/rocx/pulls/257), packed run 2265
stopped at schema acquisition with `Network is unreachable`; it never
started the package build. The schema fetch now has bounded transport
retries and still requires the pinned digests. The local retry and full
catalog-validation tests passed; require the hosted packed and editor gates
on the integration pair before claiming savings.
Web run 2295 exposed a second-opening focus failure: focusing a writable
row with an existing native selection could leave Edit paragraph disabled.
The Firefox smoke now verifies that focus enables it before any
`selectionchange` notification, preserves the selection after an astral
character, and round-trips the paragraph back to DOCX.
All five gates (2326–2330) passed the repaired head `91e28b95` against
the then-current direct-writing base `7d8358bb`. After #254 landed at
`348c6ea3`, #257 retargeted `main`; the final diff leaves the landed
editor, direct-write smoke and library unchanged. Qualify that exact
pair separately and keep timing claims tied to matched samples.

The final hook-only [#253](http://forgejo.home/reinder/rocx/pulls/253)
qualification exposed a LanguageTool download read timeout in web run 2385.
The PR also repairs that provisioning failure: one timeout-only retry within
the original total deadline, with partial staging discarded and the pinned
HTTPS, archive size and SHA-256 requirements unchanged. The existing web
unit gate exercises the retry and the full Firefox gate still uses real
LanguageTool.

Support CPython 3.15 only (CI pins 3.15.2) and Node 26.13.1 only. Keep the
support declarations, ABI floor and runner pins in sync. Run one Python
suite with required schemas instead of a matrix and a duplicate standards
job, and one packed JavaScript run instead of two. Keep a checked Rust
1.88 build but run the overlapping native and installed MCP behavioral
suites only once on stable. Use the checksum-pinned upstream Wasm CLI
instead of compiling it in each run. Keep Firefox and full Rustdoc for
`main` and manual runs; scope PR documentation builds to their inputs.
This reduces the maximum automatically triggered job count per PR from
11 to 6 (5 without a documentation build), excluding manual release
qualification. Python catalog readback and schema tests share their
read-only Python-generated package instead of generating it twice; the
schema test call measured 0.79 s instead of 11.64 s in local runs.
Land `ci/single-runtime-fast-verification` on Forgejo before updating the
pending PRs. Verify required-check names against the branch rules and
measure execution and queue times separately on hosted runs. After the
CI change lands, bring `main` into the pending independent heads and
propagate updates from base to dependent head, preserving each PR's scope
and not reviving `.github/workflows`. Retain the topic worktree until
hosted verification and any follow-up are done.

PR #22's reviewed tip `cffd198` and its squash `12222e2` have identical
trees. Record that ancestry on a queue-updated topic, not on `main`;
a dry-run with that parent removed all content conflicts across the
remaining imported PR heads except older `AGENTS.md` wording in #32–#39.
Keep Forgejo canonical when resolving those conflicts.

Documentation pass: publish user guides and API references only. Keep build, architecture, release and verification procedures such as the [viewer observation record](VIEWER-COMPATIBILITY-RECORD.md) in the repository.

Local build hygiene ([#82](https://github.com/ReinderVosDeWael/rocx/issues/82)):
reuse the checkout's Cargo target for routine checks and clean up isolated
packed JavaScript runs by default. Hosted artifact jobs explicitly retain
output without changing the clean Wasm build and replay requirements.

[Shared Cargo target (#1)](http://forgejo.home/reinder/rocx/issues/1):
use an `rlib`-only core target for ordinary builds so Cargo hashes its
dependency filename. Keep the same PyO3 module and let maturin request a
`cdylib` only when building the extension. Set `bindings = "pyo3"` explicitly
so maturin does not auto-select the Rust CLI. The
[two-toolchain witness](../tests/README.md#shared-cargo-target-regression)
uses the root and nested workspaces in one clean target. On `f470652`,
stable 1.97.1 `plain` → 1.88.0 nested `fixture` → stable `notes` fails with
E0514 against `debug/deps/librocx.rlib` from rustc 1.88.0. The corrected
sequence and the reverse toolchain switch pass with hashed artifacts and
byte-identical layout fixture JSON and plain DOCX. Independent
installed-consumer and package replay checks still require isolated targets.
Rust 1.88 crate verification and the packaged quickstart passed. Maturin
1.16 built a `cp315-abi3` Linux wheel that passed the installed quickstart
on CPython 3.15.2.

Repository closeout: remove finished worktrees and verified stale topic
branches as part of completing each task. Follow the cleanup and preservation
rules in [AGENTS.md](../AGENTS.md).

## Experimental editor foundation: rocx-layout (#95, landed)

The [layout engine plan](LAYOUT-PLAN.md) starts with cached shaping, line
layout and incremental pagination, qualified with a click-to-edit round
trip and cold-layout equivalence in native Rust and browser Wasm. Track qualification in
[#95](https://github.com/ReinderVosDeWael/rocx/issues/95).

First slice: an unpublished fixed-line-grid kernel for caller-supplied text
and a pinned font. Kernel tests and two native integration tests
passed on Rust 1.88, including an independent DOCX hit/edit/reflow fixture.
The installed Python extension matched native geometry, and the kernel
compiled for Wasm on 1.88. JavaScript/Wasm page buffers, scalar hits and reuse
matched native fixtures on cold, warm and edited revisions; Firefox exercised
the module worker and transferable buffers. Physical pagination passes the
exact-fit gate: increasing the bottom margin one layout unit moves a row
to the next page without rewrapping. Hits, wrap affinity and cross-page
selections matched native in Wasm. Source-bound DOCX edit previews retain
the displayed document and produce new bytes. The installed Python binding
and native Rust produced an identical replacement DOCX; `python-docx`
read back the change and all non-main package payloads were identical.
The [browser demo](../javascript/experimental-layout/demo/README.md) opens
and edits the sample in a worker and downloads the result. Real Firefox
pointer and download tests verified insertion, replacement, deletion, and
rollback after rejected text. Direct alignment, before/after spacing, and
left/right/first-line/hanging indents are exercised through bound import.
Keep visual navigation and multi-width cache reuse in the cross-host gates.
Local qualification: 53 layout tests, ten native/Wasm consumer tests,
TypeScript declarations and installed Python geometry/package parity. The
Firefox smoke test also compared downloaded DOCX payloads independently.
The layout Python extension is a separate crate; its installed-consumer
oracle uses one cleaned scratch target so installed and checkout artifacts
remain independent. The historical root rlib collision is tracked in
[Forgejo #1](http://forgejo.home/reinder/rocx/issues/1), originally
[GitHub #96](https://github.com/ReinderVosDeWael/rocx/issues/96).
[PR #97](https://github.com/ReinderVosDeWael/rocx/pull/97) landed on `main`
after hosted qualification, and #95 is closed. The layout interfaces remain
experimental and unpublished.
Browser protocol regressions cover failed resets during fast switching and
revision-exact downloads during edits. The numbering inspection cache is
private to the imported document; the compiled editor inventory is unchanged.
The installed MCP acceptance suite passed locally (298 tests on Rust 1.88).

## Shared native and browser renderer

[#62](http://forgejo.home/reinder/rocx/issues/62) uses the #61 Wasm painter
for the fixed, working-text, styled, and multi-section fixtures. Requests
and decoded replies must match the opening, revision, page, and request.
The image view keeps layout hits and overlays separate from ink, and the
demo explicitly selects the reference painter for other fixtures rather
than installing SVG that omits a layer. Keep painter coverage for those
layers, viewport scheduling, and cross-host acceptance in #65–#67.
Local qualification on `1f10b1b`: 31 demo Node tests, native/Wasm SVG
parity, and full Firefox 161 smoke from a clean Cargo target. Real pointer
actions at 100% and 200% page zoom matched both soft-wrap stops and
cross-page selection without replacing the decoded image. The smoke also
preserved the rich reference fixtures and working-text download checks.

[Keyboard-to-visible qualification (#64)](http://forgejo.home/reinder/rocx/issues/64):
keep browser proxies separate from presentation evidence. On the #112
head, the separate Firefox 161 headless witness matched decoded page ink
and caret geometry at revision 4 after a trusted isolated `X` keydown
(one animation callback, 12 ms on the browser clock, zero presentation
samples). Full Firefox smoke also passed from a clean scratch target.
The [display evidence procedure](../javascript/experimental-layout/demo/README.md#keyboard-to-visible-evidence-64)
and offline adapter reuse revision accounting but do not certify actual
presentation. This host has no accessible desktop session or calibrated
display capture. Record real same-frame ink and caret samples and latency
on the target display before claiming #64 acceptance; timing for bursts
and larger editing workloads is still unmeasured.

The [#65](http://forgejo.home/reinder/rocx/issues/65) table increment paints
fixed-grid cells from page-local fragments in the shared Rust and Wasm SVG
painter. Match reference layering after list labels and before images, with
no grid/fill paint or body offsets. Native and Wasm witnesses cover table-only
pages, horizontal spans, repeated headers, vertical merges, split rows, and
a zero-height merge continuation on a sheet with an embedded image.
Rust 1.88 passed all 190 layout and 21 renderer tests, and the new fixture
passed independent readback and Transitional schema/OPC validation. A clean
Node/Wasm run matched 15 table-scene SVG sheets byte for byte with native
Rust; all 60 layout parity cases, 41 demo tests and strict TypeScript passed.
On the `f9071204` integration base, standalone Firefox 161 matched 49 SVGs
and 39 renderer diagnostics across 19 fixtures, with 48 decoded raster
checks. The six table scenes also matched native cell and fragment geometry,
with no table text in body hits, carets or selections. The combined Node
run passed 61 layout parity cases and 49 demo tests. On the `bc098b1`
integration base, the demo opts the five fully supported table sources into
the shared SVG path and retains the reference painter for mismatched layers.
The Firefox smoke reads the installed images and checks decoded cell pixels,
viewport eviction and repaint, body-only selection and inert table hits.
The full Firefox 161 smoke passed from a clean Cargo target, and all 54 demo
Node tests passed.

The #65 hyperlink increment on the `dca9f42` (#135) base paints linked
glyphs as shared body ink without targets or interaction markup. The
wrapped direct-link demo uses snapshot rectangles for its existing inert
markings, below the ink and separate from caret and selection. Other
unqualified sources stay on the reference path. The standalone consumer
checks target-only SVG invariance and both fragments' decoded ink; the
Firefox demo witness checks composited markings and ordinary pointer hits
without navigation. From one clean Cargo target, all 22 renderer tests,
both direct-hyperlink layout tests, 73 native/Wasm layout parity tests,
55 demo protocol tests, and the full Firefox 161 demo smoke passed. The
standalone Firefox consumer matched 52 SVGs and 40 diagnostics across 20
fixtures and decoded all 52 sheets. Independent fixture readback verified
the original and alternate packages differ only in the relationship target.

On the #138 integration base (`1c3573e9`), the standalone native and Firefox
consumer also checks default and colored margin stories: inherited part
selection, row placement, and authored RGB in the decoded margins. The
decimal-list witness now requires inert label pixels next to a valid body
stop and no repeated label on a wrapped row. The existing table, note,
image, and parity-blank witnesses are unchanged. From one clean target,
Firefox 161 matched 59 native SVGs and 44 diagnostics across 22 fixtures,
decoded all 59 sheets, and all 22 native renderer tests passed. This is
layer evidence, not a viewer-fidelity or integrated-demo gate.

## Browser draft text input (Forgejo #63)

On the #112 baseline `3068715`, focus a native text control at the
rendered caret without moving source text, selection, or export authority
out of the worker. Submit browser typing, plain-text paste, and nonempty
composition commits through the same revision-checked queue. Unsupported
input leaves the draft intact and does not discard later queued commands.
Preedit stays out of the draft and is not painted. Keep OS-driven IME
candidate placement, commit/cancel, and platform coverage open; browser
tests that dispatch composition events are not OS IME evidence.

Local qualification on `ced0d25`: 46 Node demo tests and the full Firefox
161 smoke from a clean Cargo target passed. Firefox checked native input
focus at the caret after zoom and reflow, and compared trusted typing,
trusted clipboard paste, and a synthetic composition commit with the
matching Apply edits byte for byte.

Combined with the exact #116 candidate `d4349b5`, all 51 Node demo tests
and the isolated Firefox 161 smoke passed. The updated headless proxy
recorded one trusted keydown and one trusted `beforeinput` at the native
control, and matched revision 4's DOM ink and caret in 20 ms. It recorded
zero presentation samples; physical-display and OS IME qualification
remain open.
The current Linux checkout has no graphical session in its environment
and reports no connected DRM display connectors. Do not infer present-to-
screen latency from framebuffer or browser timestamps in that environment.

## Browser viewport scheduling (Forgejo #66)

The [#66](http://forgejo.home/reinder/rocx/issues/66) viewport slice schedules
Wasm SVG ink for the visible page range plus neighbors, with at most eight
mounted images and four worker/decode requests. Eviction preserves page
dimensions and selection overlays. The scheduler drops stale replies and
decodes across scroll, edit, and reopen; it does not virtualize the
underlying layout or the reference painter. On the combined #120 base
(`db8ccf6`), keep the native control tied to the caret even when the page's
ink is evicted. Keep browser memory measurement and accessible text as
separate gates.

The guarded editable demo samples expose revision-exact source paragraphs
as a semantic reading view independent of rendered ink. The worker resolves
plain-text copy from native scalar stops, preserving real paragraph and
authored line breaks without inserting layout wraps. Fixed and rich
read-only samples do not get an inferred transcript or clipboard text.
Local checks passed: 58 demo Node tests, four native working-draft tests,
73 native/Wasm parity cases, strict TypeScript declarations, and the
installed CPython 3.15.2 consumer against the native oracle. Clean Firefox
161 smoke read the actual clipboard after a trusted copy of a reversed
soft-wrapped selection with a combining accent and astral scalar; it
also checked the source view after edits, cancel, and ink eviction.
Rich reading order, screen-reader interaction, and browser memory
measurement remain separate qualification work.

The [long-document Firefox witness](BROWSER-VIEWPORT-RECORD.md) on exact
#138 `1c3573e9` exercises scroll jumps and CSS zoom, caret and source
retention, cross-page copy, and drafts changing with real old paints in
flight. Record decoded DOM timing, payload bytes and sampled Firefox
process RSS as proxies; keep physical-display M1, richer reading order,
and isolated memory/reclamation qualification open. Keep page-level paint
invalidation for this guarded workload pending representative measurements.

[#174](http://forgejo.home/reinder/rocx/pulls/174) extends the #66 witness
with a settled short-document checkpoint before and
after the long opening, scroll/zoom and in-flight transitions. Verify that the
former opening's overlays, mounted ink and source nodes are detached on
replacement. Record complete Linux process-tree PSS totals when available,
but keep image/cache reclamation and physical-display latency as separate
qualification gates.
The opt-in [forced-collection replay](BROWSER-VIEWPORT-RECORD.md#forced-collection-of-detached-objects)
cleared all 343 prior-opening weak references in each of two runs; a new
mounted image remained live. Whole-process PSS fell, but the process
count also changed. Keep decoded image, Wasm and graphics allocations
unqualified until measured separately.
The native ownership controls verify that warm BMP replacement does not
pin the former opening's TIFF or derivative after dropping that snapshot,
and that rebinding or clearing the painter releases its old face and
outline entries. They test specific Rust resources, not browser decode,
Wasm allocator or physical-display behavior.

For [inline pictures (#55)](http://forgejo.home/reinder/rocx/issues/55),
the [BMP controls](../crates/rocx-layout/tests/fixtures/inline-bmp.md) in
[#175](http://forgejo.home/reinder/rocx/pulls/175)
exercise one uncompressed bottom-up 24-bit bitmap without widening the
standalone picture's geometry or hit policy. Keep mixed inlines,
transforms and floating placement open.
The [TIFF controls](../crates/rocx-layout/tests/fixtures/inline-tiff.md)
isolate an uncompressed, single-strip RGB image. Writer's PDF export
matches all original pixels. The next admission slice qualifies bounded
validation and browser-compatible paint without rewriting package media.
Keep transforms, multiple strips and extended TIFF variants guarded.
The TIFF follow-up checks directory and metadata bounds, one RGB strip
and exact payload length. Native, installed Python, 94 native/Wasm cases,
strict TypeScript, and 60 demo tests passed. Firefox 161 matched 95 SVGs
and decoded rasters and 82 diagnostics across 41 fixtures. Require all
four exact-pair hosted gates before merging.
Use the existing qualified 24-bit BMP data URI: re-encode the admitted
strip once with padded bottom-up rows and use the same derivative in both
painters. Original TIFF bytes, part identity, and package MIME stay
available for inspection and preview export. Bound distinct derived bytes
per opening and check decoded Firefox pixels against the TIFF witness.
The [direct crop controls](../crates/rocx-layout/tests/fixtures/inline-crop.md)
isolate a lower-right quadrant and an empty source rectangle. Writer's
PDF raster confirms the expected visible color. Both painters clip
nonempty rectangles without changing the drawing extent. Native,
installed Python, 94 native/Wasm cases, strict TypeScript and 61 demo
tests passed. Firefox 161 matched 98 SVGs and decoded rasters and 84
diagnostics across 42 fixtures. Require exact-pair hosted qualification
before merging.
The [axis-only controls](../crates/rocx-layout/tests/fixtures/inline-flip.md)
isolate standalone horizontal and vertical switches without changing
embedded media or drawing extent. Keep combined crop/flip guarded until
its paint order is qualified. Native, installed Python,
94 native/Wasm cases, strict TypeScript, and 61 demo tests passed. Firefox
161 matched 107 SVGs and decoded rasters and 90 diagnostics across 45
fixtures, including both flip axes and explicit false switches.
The [rotation controls](../crates/rocx-layout/tests/fixtures/inline-rotation.md)
isolate square right-angle rotation. Native tests preserve original media,
extent, hit behavior and page reuse. Writer confirmed the quadrant order.
Installed Python passed with an isolated native oracle; 97 native/Wasm
cases, strict TypeScript and 61 demo checks passed. Firefox 161 matched
140 SVGs, 140 decoded rasters and 116 diagnostics across 58 fixtures.
Arbitrary angles, non-square rotation, and active rotation combined with
crop or flip remain guarded.

## Interactive working text (#98, landed)

The [follow-up](https://github.com/ReinderVosDeWael/rocx/issues/98) separates
interactive working text from package encoding and reopening. Start with
one eligible plain paragraph and keep the original DOCX immutable. The
native draft now reflows without package work and exports byte-identically
to a direct native transaction in the independent fixture. The installed
Python and Wasm consumers match native geometry and export bytes. Firefox
verified draft edits, rollback, cancel and click-time export; the worker
trace distinguishes in-memory apply calls from explicit export calls.
[PR #100](https://github.com/ReinderVosDeWael/rocx/pull/100) landed on `main`
after hosted qualification. See the
[working-text contract](LAYOUT-PLAN.md#working-text-first-slice-98).

Expand the experimental profile using the
[layout feature coverage order](LAYOUT-PLAN.md#feature-coverage-after-the-working-text-slice).
Direct and inherited Latin font sizes with one pinned face landed in
[PR #101](https://github.com/ReinderVosDeWael/rocx/pull/101). The opt-in
profile passed native, installed Python, Wasm and Firefox checks.
Direct paragraph page breaks landed in [PR #103](https://github.com/ReinderVosDeWael/rocx/pull/103).
Direct keep-lines pagination landed in
[PR #106](https://github.com/ReinderVosDeWael/rocx/pull/106). The
[NextPage section profile](https://github.com/ReinderVosDeWael/rocx/issues/105)
adds per-page dimensions and source-bound previews in later sections
([PR #108](https://github.com/ReinderVosDeWael/rocx/pull/108)).
[Default header and footer stories](https://github.com/ReinderVosDeWael/rocx/issues/107)
are separate read-only margin layers with inherited default references
([PR #110](https://github.com/ReinderVosDeWael/rocx/pull/110)); Firefox
exercises their repeated placement. Next, [direct decimal list labels
(#109)](https://github.com/ReinderVosDeWael/rocx/issues/109) add a separate
paint layer without changing body scalar offsets. PDF is not in scope.
Decimal labels passed cross-host and Firefox qualification in
[PR #112](https://github.com/ReinderVosDeWael/rocx/pull/112).

[Direct keep-with-next chains (#111)](https://github.com/ReinderVosDeWael/rocx/issues/111)
passed local Rust, Python and Wasm qualification. Editing a linked paragraph
on a later sheet can invalidate an earlier cached sheet; draft cancel restores
the original placement ([PR #114](https://github.com/ReinderVosDeWael/rocx/pull/114)).
[Direct widow/orphan control (#113)](https://github.com/ReinderVosDeWael/rocx/issues/113)
adds balanced splits without rewrapping ([PR #116](https://github.com/ReinderVosDeWael/rocx/pull/116)).
The pagination stack (#106, #108, #110, #112, #114, #116) landed on `main`
and its linked issues are closed.
[Fixed-grid body tables
(#115)](https://github.com/ReinderVosDeWael/rocx/issues/115) are the next
layout block. The shared kernel now places whole rows and keeps cell
paint separate from body caret coordinates, including table-only sheets.
Firefox verifies the painted cells and body-only selection.
[PR #118](https://github.com/ReinderVosDeWael/rocx/pull/118) landed on `main`.
[Horizontal cell spans (#117)](https://github.com/ReinderVosDeWael/rocx/issues/117)
reuse the same renderer with cell widths taken from the covered grid
columns; [PR #120](https://github.com/ReinderVosDeWael/rocx/pull/120) landed on `main`.
[Repeated table headers (#119)](https://github.com/ReinderVosDeWael/rocx/issues/119)
reserve space for leading header rows on continuation sheets
([PR #122](https://github.com/ReinderVosDeWael/rocx/pull/122), landed).
[Vertical table merges (#121)](https://github.com/ReinderVosDeWael/rocx/issues/121)
keep connected row groups on one sheet
([PR #124](https://github.com/ReinderVosDeWael/rocx/pull/124), landed).
[Direct minimum table row heights
(#123)](https://github.com/ReinderVosDeWael/rocx/issues/123) landed in
[PR #126](https://github.com/ReinderVosDeWael/rocx/pull/126).
[Exact fixed-grid row heights (#50)](http://forgejo.home/reinder/rocx/issues/50)
reserve the direct positive height only when the wrapped cell line boxes,
ink, and margins fit. Splitting, repeated headers, and vertical merges
remain excluded from this combination. The independent fitting/clipping
pair checks physical placement, body-only hits, and a one-unit clipping
boundary; a separate one-unit pagination test checks warm/cold equality.
The native layout suite and independent Transitional schema and OPC
validation of both fixtures passed locally.
The next #50 slice admits direct left, center, and right alignment of
rectangular fixed-grid tables with whole, content-sized rows. Alignment
translates the row, cell, and text origins within the owning section's body
width without changing cell wrapping, pagination, or body hits. Alignment
with spans, repeated headers, split rows, and explicit row heights remains
guarded. This is a geometry slice; it does not change renderer support.
The independent fixture set verifies odd-unit centering, asymmetric page
margins, alignment-only cache invalidation, and rejection of an otherwise
eligible row with an explicit height. The four packages pass Transitional
schema and OPC validation. Native tests cover cold/warm equality and the
61-case Node/Wasm suite and the installed CPython 3.15 consumer match
native placement, diagnostics, and preview bytes. Independent Python
readback confirms the preview retains table markup and all non-main parts.
The next #50 slice accepts direct table-look switches only in the guarded
fixed-grid profile, with no selected table style beyond the existing inert
default. Named styles, settings overrides, and any conditional or base
style on the default remain guarded. An independent pair matches warm/cold
geometry, exact SVG and inert cell hits with a horizontal span and repeating
header; the active first-column style counterpart rejects. Native suites,
Clippy, Wasm compilation and focused installed CPython 3.15.2 parity passed.
Independent readback and schema/OPC validation confirm that a neighboring
edit preserves the whole table XML and all non-main payloads. The untouched
`header-shared` and `header-local` catalogs now reject missing direct
`w:tblCellMar`. Do not infer inherited margin, row-property, rich cell text,
or other catalog support.
On exact #146 base `f7c7b52`, the 74-case Node 26.13.1/Wasm suite compares
both fixtures' table rows and four sheets of exact SVG against native, matches
inert cell hits and the neighboring edit bytes, and rejects the conditional
counterpart with the same diagnostic. The standalone Node/Wasm renderer
checks, 59 demo tests, strict TypeScript, and Wasm Clippy also passed.
The combined tree passed 133 core bridge tests and 247 layout/renderer tests,
the focused installed Python replay, and repeat schema/OPC and raw XML checks.
The next #50 increment on exact #150 `eeb5568` resolves four explicit
twip margins from the selected default `TableNormal` only when the direct
table-wide element is absent. Keep the explicit grid and cell widths,
unsplittable rows, ordinary cell runs, and existing table-style guards.
Both unmodified header transaction variants now reject
`body block 1: table row 0: expected explicit row properties`; neither
opens. Native, installed Python and Node/Wasm checks cover the independent
fixture trio's geometry, hits, and neighboring edit; Writer PDF extraction
checks direct/inherited equivalence, not rocx pagination fidelity. See the
[default cell margins checkpoint](CATALOG-LAYOUT-AUDIT.md#default-cell-margins-checkpoint-forgejo-50).

The [default row-split witness](CATALOG-LAYOUT-AUDIT.md#default-row-split-checkpoint-forgejo-50)
on exact #152 `d7e0572` confirms that omission with an inert table style
permits splitting. Writer agrees with explicit false for direct and
inherited margins, but the mixed-size control shows that rocx's shared
line bands can displace the shorter cell's text, even to a later sheet.
Keep the guards and both unchanged catalog rejections. The first-cell
bold rejection appears in a scratch explicit-false probe, not in an
admitted catalog. Qualify independent cell continuation or an equivalent
bounded subset before opening this combination.

On exact #153 `f267b4e`, the [uniform row-split follow-up](CATALOG-LAYOUT-AUDIT.md#uniform-default-row-split-checkpoint-forgejo-50)
admits a row with no `w:trPr` only after independent cell layout proves
matching and contiguous line positions at every occupied shared band. The row
actually splits on spill. Require one effective cell text size and zero
top/bottom insets; direct or guarded inherited horizontal margins work.
Explicit rows are unchanged; mixed-size and styled conditional cases stay
outside the omitted-row subset.
Both unchanged header transaction catalogs still reject, now at their
first cell's direct bold run. No catalog was admitted.
Local qualification passed 137 bridge-enabled core tests, 257 layout and
renderer tests, strict layout/renderer Clippy, 79 Node/Wasm comparisons,
and the focused installed CPython 3.15.2 replay. All three layout hosts
agree on the 15 Rust-authored catalog diagnostics. Writer confirms the
controls' placement; independent Python readback and Transitional
schema/OPC checks cover the inputs and three neighboring edits.

[Direct run colors (#125)](https://github.com/ReinderVosDeWael/rocx/issues/125)
reuse the same geometry for recolor-only revisions
([PR #128](https://github.com/ReinderVosDeWael/rocx/pull/128), landed).
[First/even story variants (#127)](https://github.com/ReinderVosDeWael/rocx/issues/127)
select margin paint from the actual sheet after repagination
([PR #130](https://github.com/ReinderVosDeWael/rocx/pull/130), landed).
The [rich margin story slice (#48)](http://forgejo.home/reinder/rocx/issues/48)
adds direct left, center and right header/footer paragraph alignment. The
physical part supplies formatting, while each effective section supplies
the width. Story selection, body pagination and body hit testing are
unchanged. Inherited alignment, justification and richer story content
remain outside this slice.
The #48 metadata slice paints clean saved field results in existing
read-only margin stories, without evaluating their instructions or
changing body geometry. Both fixture packages pass schema/OPC. After
recovering from a full build disk, native, installed Python, and 91
native/Wasm cases passed including exact preview bytes. Firefox 161
matched 84 SVGs and decoded rasters and 72 diagnostics across 36 fixtures,
including the inherited metadata and plain-text control. Locked simple
`PAGE`/`NUMPAGES` story caches match literal-text controls on all three
sheets, and unlocking `PAGE` rejects. Three packages passed schema/OPC;
native, installed Python and 94 native/Wasm cases passed, including exact
preview bytes. Firefox 161 matched 92 SVGs and decoded rasters and 80
diagnostics across 40 fixtures. Keep complex and named-face margin fields
guarded.
The next #48 increment adds explicit RGB on ordinary story runs, with
story-local glyph paint in Rust, Python and Wasm. Reuse body placement on a
color-only change; repaint the selected first/even/default or inherited
part at the effective width after repagination. Both the shared SVG renderer
and the demo reference painter use the same spans. Automatic, theme and
inherited colors, boundaries inside shaped clusters, and other rich story
formatting remain rejected. The two independently authored fixtures pass
python-docx readback and Transitional schema/OPC validation; the exported
body preview also validates. Local qualification passed 209 layout/renderer
tests, 62 native/Wasm parity cases (including exact story SVG), 44 demo Node
tests, strict TypeScript, native/Wasm Clippy and the installed Python 3.15
consumer. The Python and Wasm body preview bytes match Rust; independent
readback confirms all non-main parts are unchanged.
Integrate the increment on the exact #126 candidate `aabb7c5`, retaining
the #119 browser input protocol and #122 standalone Firefox verification.
Keep justification guards separate: justified body runs still reject
direct RGB, and painted margin stories still reject justification.
[Odd/even section starts (#129)](https://github.com/ReinderVosDeWael/rocx/issues/129)
add a blank sheet only when a later section requests it
([PR #132](https://github.com/ReinderVosDeWael/rocx/pull/132), landed).
[Inline hyperlinks (#131)](https://github.com/ReinderVosDeWael/rocx/issues/131)
add source-mapped regions without changing shape keys
([PR #134](https://github.com/ReinderVosDeWael/rocx/pull/134), landed).
[Inline PNG images (#133)](https://github.com/ReinderVosDeWael/rocx/issues/133)
are the first atomic drawing layout slice
([PR #136](https://github.com/ReinderVosDeWael/rocx/pull/136), landed).
[Guarded inline JPEG (#55)](http://forgejo.home/reinder/rocx/issues/55)
reuses the PNG geometry for a single embedded image in a body paragraph.
Validate matching MIME and bounded sequential grayscale/RGB JPEGs, publish
original bytes as separate paint, and preserve media through neighboring
text edits. Floating positions, progressive/CMYK JPEGs and additional
formats are outside the JPEG slice. The next #55 increment admits static,
opaque, full-canvas GIFs with a global palette and no extensions, using the
same atomic geometry and original bytes. Animated and malformed GIFs remain
diagnosed before geometry or paint; crop, transforms, BMP/TIFF and floating
objects remain open. Independent package/schema readback, Rust, installed
Python and Node/Wasm agree on the fixture and diagnostics. Chromium decoded
the shared SVG at its declared extent and found no picture text hit.
[Minimum paragraph line spacing (#135)](https://github.com/ReinderVosDeWael/rocx/issues/135)
reserves additional row space without rewrapping or enlarging text hit boxes
([PR #138](https://github.com/ReinderVosDeWael/rocx/pull/138)).
[Authored paragraph formatting (#44)](http://forgejo.home/reinder/rocx/issues/44)
adds a guarded direct automatic line-height multiplier in the single-section
sized profile. The independently authored 1× / 1.25× pair checks pagination,
cached wraps, scalar hits, and source-preserving edits. The full native layout
suite, Clippy, the installed Python parity case, all 61 Node/Wasm parity
cases, and independent schema/OPC validation of both inputs passed locally.
That first increment excluded exact and inherited spacing, multipliers below
1×, sectioned multipliers, and heading/default layout.
The #131 integration keeps this profile separate from sectioned justification,
line numbering, and named-face openings. Their existing witnesses remain in
the combined suite; this slice does not add combinations with them.
The next #44 increment on `3d412d9` adds a guarded inherited spacing cascade
in the sized sectioned body opener only. Nonnegative before/after twips
cascade independently from document defaults through the selected paragraph
style's `basedOn` chain to direct overrides; only an explicit `auto` line pair
of at least 240 inherits. A complete direct line pair can replace it.
Keep rich paragraphs, margin stories, cells, contextual/automatic gaps,
partial line pairs and unsupported pagination combinations guarded.
The independent fixture pair changes only styles, and checks physical
spacing, scalar hits, page reuse, and an exact neighboring edit. The Rust
bridge, layout and renderer suites and strict Clippy passed. Installed
CPython 3.15.2 and all 74 Node 26.3.1/Wasm parity cases passed from a clean
scratch target. Independent python-docx readback and Transitional/OPC
validation cover both inputs and the preview, which changes only
`word/document.xml`. The five catalog variants now reach inherited theme
`w:rFonts` in the native opener; none is admitted. See the
[catalog checkpoint](CATALOG-LAYOUT-AUDIT.md#inherited-body-spacing-checkpoint-44).
[Single run underlines (#137)](https://github.com/ReinderVosDeWael/rocx/issues/137)
add decoration-only paint ([PR #139](https://github.com/ReinderVosDeWael/rocx/pull/139)).
[Explicit left tabs (#140)](https://github.com/ReinderVosDeWael/rocx/issues/140)
add selectable advances without glyphs
([PR #142](https://github.com/ReinderVosDeWael/rocx/pull/142)).
[Authored tabs (#46)](http://forgejo.home/reinder/rocx/issues/46) extend the
same guarded profile to direct center and right stops. The alignment-only
fixture pair exercises scalar hits, shape reuse, and wrap/page invalidation
across Rust, Python and Wasm. All 161 native layout tests, 45 native/Wasm
parity cases, TypeScript declarations, and the installed Python 3.15
consumer passed locally. Python verified byte-identical previews, retained
tab markup and unchanged non-main payloads. The independent decimal-tab
increment uses a single direct stop and an explicit period in the selected
settings part. A Writer control confirms that the periods, not field ends,
share the stop coordinate. The guarded profile rejects other separators,
other numeric syntax, mixed stops, repeated tabs on one hard row and rich
inline combinations. Local checks cover the full 192-test native layout
suite, 17 sectioned bridge tests, 61 Wasm parity cases, installed Python
geometry and preview byte parity, and schema/OPC validation of all four
independent packages. Keep broader tabs and inline-break coverage open.
The [two-locale Writer witness](../crates/rocx-layout/tests/fixtures/decimal-tabs.md#separator-versus-process-locale)
shows Writer following the process locale rather than the stored decimal
symbol. Keep non-period settings guarded pending a desktop Word
comparison and an explicit separator policy.
The [default-tab controls](../crates/rocx-layout/tests/fixtures/default-tabs.md)
isolate 300 and 480 twip pitches in the settings part. Writer locates
successive stops and skips an earlier stop exactly as in the explicit-stop
companions. The settings-only slice reads the positive pitch from the
related settings part and rounds each absolute stop, not the interval.
Native, installed Python and 92 native/Wasm cases passed, including
caret offsets, cache invalidation and exact neighboring preview bytes.
Firefox 161 matched 86 SVGs and decoded rasters and 76 diagnostics across
38 fixtures. Require exact-pair hosted qualification before merging.
This is not a Word measurement or evidence for leaders, clear, inherited
or mixed stops.
[Stored simple field results (#141)](https://github.com/ReinderVosDeWael/rocx/issues/141)
display stored text without evaluation or preview edits in the field paragraph
([PR #144](https://github.com/ReinderVosDeWael/rocx/pull/144)).
[Direct tracked revisions (#143)](https://github.com/ReinderVosDeWael/rocx/issues/143)
display inserted text and omit deleted text without changing the package
([PR #146](https://github.com/ReinderVosDeWael/rocx/pull/146)).
[Inline plain-text controls (#145)](https://github.com/ReinderVosDeWael/rocx/issues/145)
display stored text without resolving bindings or placeholders
([PR #148](https://github.com/ReinderVosDeWael/rocx/pull/148)).
[Authored revisions and controls (#54)](http://forgejo.home/reinder/rocx/issues/54)
adds a guarded inline drop-down slice: display a single unformatted stored
run only when it matches the explicit choice. The entire paragraph remains
read-only in layout, and stale caches reject. An edit to the following
paragraph retains the control and unrelated package payloads. Rich and
block controls and additional revision forms are not part of this slice.
Native Rust tests (including compiler-authored markup), Clippy, and all
45 Node/Wasm parity cases passed. The three independent packages pass
Transitional schema/OPC validation.
The next #54 slice admits the catalog's direct multiline plain-text
control: one unformatted run with ordinary line breaks, counted in source
scalar order. Lock-only variants reuse geometry; keep every control
paragraph read-only. A neighboring edit preserves the control and an
omitted deletion. The 112 bridge-enabled core unit tests, 191 native
layout tests, focused Rust 1.88 tests, strict Clippy, installed Python
3.15 consumer, and all 61 Node/Wasm parity tests passed. The three
independent witnesses and both neighboring-edit previews pass
Transitional schema/OPC validation.
On the exact #131 base `d66c6c0`, the focused bridge and layout tests
passed and the native parity example retained both the metadata-field
and multiline-control witnesses.
Rich/block and row/cell controls and further revision types remain open.
The [direct-bold revision controls](../crates/rocx-layout/tests/fixtures/format-revision.md)
pair each tracked run with its untracked current-weight counterpart.
The pinned regular/bold opener handles one explicitly weighted run,
optionally carrying one prior weight. Rust, installed Python, and Wasm
verify current-weight shaping, source selection and exact neighboring
preview bytes. Firefox 161 matched 81 SVGs and decoded rasters and 70
diagnostics across 35 fixtures, including the two tracked-weight controls.
Require exact-pair hosted checks before merging. Keep other properties
and revision forms guarded.
The [formatted-cache witness](FORMATTED-CONTROL-CACHE-RECORD.md) on
`3d412d9` keeps the actual template's direct bold stored run rejected.
The locked regular/bold pair isolates the guard, and a neighboring core
edit preserves the original control bytes in both fixtures and the
template. Do not admit formatted caches until there is explicit bold face
authority and qualified mixed-face shaping, metrics, paint, scalar stops,
and read-only preview behavior.

The [shared mixed-face design](MIXED-FACE-DESIGN.md) on exact #158
`044eee8` pins independent DejaVu Sans Book/Bold resources with matching
scale and vertical metrics, but different advances, ligatures and ink.
Qualify per-glyph face identity through wrapping, hits, SVG and
cross-host previews before admitting the scoped read-only cell and
single-line control cases. Keep split rows and the Cambria template
guarded. This checkpoint changes no runtime admission.

The [mixed-face kernel precursor](MIXED-FACE-DESIGN.md#kernel-precursor)
uses glyph-local slots through the existing shape, wrap, cache and SVG
paths. The real Book/Bold subset pair tests equal-metric mixed layout,
single-pen rounding and cluster-safe stops. Keep the source and font
authority work for the locked control separate; no DOCX guard is relaxed.

The [pinned locked-control increment](MIXED-FACE-DESIGN.md#locked-control-increment)
on revised #161 `f5c46eb7` gives the Book/Bold subset pair explicit authority
only in a separate experimental opener for one locked single-line stored
text control. Keep the entire paragraph read-only and verify preview
bytes on a neighbor. The old catalog and Cambria template stay guarded;
no bold cell or ordinary body run is admitted.
[Direct footnotes (#147)](https://github.com/ReinderVosDeWael/rocx/issues/147)
are the next page-space reservation milestone. The independent fixture pair
is schema- and relationship-validated; only the stored note text differs.
The guarded engine reserves the note band on the reference sheet and paints
its marker without adding body scalar offsets. Exact-fit, cached reflow,
36 native/Wasm parity cases, installed Python, and Firefox passed locally
([PR #149](https://github.com/ReinderVosDeWael/rocx/pull/149)).
[Multiple footnotes (#152)](https://github.com/ReinderVosDeWael/rocx/issues/152)
stack distinct notes in body reference order and spill only with their
own reference rows. Exact fit, warm/cold placement, 38 native/Wasm
parity cases, installed Python, and Firefox passed locally
([PR #153](https://github.com/ReinderVosDeWael/rocx/pull/153)).
[Guarded note layout (#53)](http://forgejo.home/reinder/rocx/issues/53)
starts with authored continuous footnote starts and decimal/Roman labels
in existing page-bottom bands. Settings-only fixtures cover a changed
reservation that moves the second note and its reference, and a case
change that reuses both pages. A follow-up admits up to eight plain direct
paragraphs per ordinary footnote, in one unsplittable band. The independent
source pair moves the reference with the taller band, and an oversized
counterpart remains rejected. Focused native layout, bridge and shared SVG
tests passed, including exact fit and a one-unit spill. The new packages and a
neighboring edit passed Transitional schema and OPC validation; the edit
changed only `word/document.xml`. Installed Python and Wasm qualification
of the new fixture is pending. Rich formatting, continuation, endnote
flow, placement and other restart modes remain open.

The next #53 slice admits ordinary hard breaks between nonempty text in
plain footnote paragraphs. A fixture with one paragraph and a hard break
reserves the same band as its two-paragraph control without changing body
source offsets. Active clear and page/column breaks remain rejected.
[Direct Roman list labels (#150)](https://github.com/ReinderVosDeWael/rocx/issues/150)
extend the fixed-gutter list profile without changing body scalar positions.
Rust, 37 native/Wasm parity cases, installed Python, and Firefox passed
locally ([PR #151](https://github.com/ReinderVosDeWael/rocx/pull/151)).
[Table row fragmentation (#154)](https://github.com/ReinderVosDeWael/rocx/issues/154)
splits explicitly enabled fixed-grid rows at whole cell-line bands, without
mixed vertical merges, repeated headers, or explicit minimum row heights.
Warm/cold layout, 39 native/Wasm parity cases, installed Python, and Firefox
passed locally ([PR #155](https://github.com/ReinderVosDeWael/rocx/pull/155)).
[Two-level decimal lists (#156)](https://github.com/ReinderVosDeWael/rocx/issues/156)
use the current parent number for direct child items and restart counting
under each new parent; existing single-level decimal and Roman lists remain
unchanged. Rust, 40 native/Wasm parity cases, installed Python, and Firefox
passed locally ([PR #157](https://github.com/ReinderVosDeWael/rocx/pull/157)).
Overrides and explicit restart settings are deferred.
[Direct alphabetic labels (Forgejo #49)](http://forgejo.home/reinder/rocx/issues/49)
extend only the single-level fixed-gutter profile. Uppercase and lowercase
roll over from Z to AA to BB while concrete instances count independently.
The fixture pair changes only the number format and tests paint-only reuse,
body scalar hits, and source-preserving previews across the experimental hosts.
Both fixtures passed schema and relationship validation; 160 layout tests,
seven numbering bridge tests, and 45 native/Wasm parity tests passed locally.
The next #49 slice admits only the direct single-level literal `•`, using
the same fixed gutter with either a legacy numbering tab or the public
authoring model's `left` tab at the text indent. Writer PDF extraction
confirmed identical body placement in the independent decimal/bullet pair.
Both packages pass schema and OPC validation. All 194 native layout
tests and 61 Node/Wasm parity cases passed, including bullet paint, page
reuse, scalar hits and preview bytes. The CPython 3.15 consumer matched
native paint and preview bytes; independent readback confirmed that only
`word/document.xml` changed. Keep start overrides and restart rules
separate from effective style, deeper levels, picture bullets, and other
symbols; #49 is not complete.

The next #49 slice accepts one positive level-0 concrete start override on
an otherwise admitted single-level decimal instance. It changes only that
instance's labels and reuses body geometry. Replacement levels, overrides
on other formats or multilevel lists, and explicit restart rules stay
guarded.
[Application-authored corpus (#158)](https://github.com/ReinderVosDeWael/rocx/issues/158)
has a verified Writer admission baseline
([PR #160](https://github.com/ReinderVosDeWael/rocx/pull/160)).
Actual Word-authored samples still need verified provenance. The first Writer round-trip probe
rejected `w:pgNumType/@w:fmt` (page-number format, not paper size); don't
treat that as a pagination result. Capture the exact first rejection per
fixture before changing a guard, then advance accepted cases one property
at a time.

The [Forgejo #13 corpus record](../crates/rocx-layout/tests/fixtures/application-corpus/writer-provenance.md)
replays both unchanged Writer exports, verifies ordinary-editor copies with
independent `python-docx` readback and schema/OPC validation, and identifies both
repository templates as python-docx artifacts. On `f470652` the first
sectioned-layout rejection for both Writer exports is inherited `w:rFonts`;
focused installed Python and Wasm checks agree with Rust. The synthetic
two-level list control passes cross-host preview byte parity. This is not
an application-authored layout acceptance result. An admitted Writer sample
and a verified Microsoft Word runner and sample remain missing.

Earlier admission work isolated `gridCharSpace` for the
single-column document and `columnCount` for the two-column counterpart.
Neither publishes geometry at this baseline. The exact diagnostics agree
in native Rust, installed Python, and Wasm (41 parity tests passed locally).
[Inactive Writer grid metadata (#161)](https://github.com/ReinderVosDeWael/rocx/issues/161)
no longer blocks the single-column fixture when the grid is explicitly
disabled. Active grid modes and columns remain guarded. The next rejection
is `pageFormat`; the sectioned profile must handle explicit decimal
numbering without implying support for active numbering fields or restarts.
Native Rust, installed Python, and all 41 native/Wasm parity tests
passed locally ([PR #162](https://github.com/ReinderVosDeWael/rocx/pull/162)).
[Explicit decimal page numbering (#163)](https://github.com/ReinderVosDeWael/rocx/issues/163)
allows only the explicit default format in the sectioned profile. The
single-column Writer fixture now reaches `w:formProt`; two columns are
still rejected. Rust, installed Python, and 41 native/Wasm parity tests
passed locally ([PR #164](https://github.com/ReinderVosDeWael/rocx/pull/164)).
[Writer section defaults (#165)](https://github.com/ReinderVosDeWael/rocx/issues/165)
admit explicitly disabled form protection and horizontal left-to-right
section direction. On the combined tree, the single-column Writer fixture
rejects an unsupported inline page break before style validation; two
columns still reject.
Rust, installed Python and 41 native/Wasm parity tests passed locally
([PR #167](https://github.com/ReinderVosDeWael/rocx/pull/167)).
[Writer hyphenation suppression (#168)](https://github.com/ReinderVosDeWael/rocx/issues/168)
accepts explicit suppression in sectioned document defaults. Active
dictionary hyphenation without suppression remains rejected. The focused
guard tests cover suppression independently of the corpus fixture's
earlier inline page-break rejection. Native Rust,
installed Python and all 41 native/Wasm parity tests passed locally
([PR #170](https://github.com/ReinderVosDeWael/rocx/pull/170)).
[Direct font selection (#159)](https://github.com/ReinderVosDeWael/rocx/issues/159)
implements an opt-in caller-supplied catalog with one effective face per
paragraph and face-aware caching and outline lookup. Pinned DejaVu and Noto
fixtures differ in units per em and have colliding numeric glyph IDs.
Rust, all 42 native/Wasm parity cases, TypeScript, installed Python preview
byte parity, and Firefox passed locally
([PR #166](https://github.com/ReinderVosDeWael/rocx/pull/166)). Mixed faces,
fallback and bidi are later gates. Remove completed worktrees after checking
for session use and uncommitted files.
[Trailing inline page breaks (#169)](https://github.com/ReinderVosDeWael/rocx/issues/169)
are implemented in [PR #171](https://github.com/ReinderVosDeWael/rocx/pull/171).
An eligible final standalone break run moves its ordinary
successor to the next sheet without adding a scalar or glyph. The break
paragraph is read-only; successor preview edits must preserve the break.
Native tests, Clippy, 43 native/Wasm parity cases, and installed Python
passed, including preservation of the page-break paragraph markup.
[Inherited Latin faces (#20)](http://forgejo.home/reinder/rocx/issues/20)
now resolve validated document defaults and paragraph-style ancestors,
including empty-row metrics. Native integration passed. This slice does
not add script routing or independently admit the original Writer file.
Sectioned ordinary body faces ([#45](http://forgejo.home/reinder/rocx/issues/45))
compose that cascade with `NextPage` page geometry in an explicit two-face
opening. Keep stories, tables, lists, other rich inlines, mixed faces within
a paragraph, theme/script routing, and fallback outside this slice.
The follow-up admits a Writer-derived probe which retains literal
`w:eastAsia` and `w:cs` declarations in the inherited font cascade. These
slots are unused only in the guarded printable ASCII profile. The
Latin-only control checks geometry and reuse, and distinct CJK,
Devanagari, RTL, and accented Latin probes check rejection on reopening.
Both derivatives pass independent Python readback and Transitional/OPC
validation. The layout and bridge suites, Clippy, and the Rust 1.88 layout
test build passed locally, along with 61 native/Wasm parity cases and strict
TypeScript declarations. Installed Python 3.15 matched native geometry,
diagnostics, and complete preview bytes; only the main OPC payload changed.
The untouched Writer exports, script routing, and broader #45 acceptance
remain open.

On exact #147 `4417bc36`, the [read-only catalog font checkpoint](CATALOG-LAYOUT-AUDIT.md#catalog-font-checkpoint-45)
found that all five spacing-advanced catalogs select the minor Latin theme
face Cambria, not a literal face. The named-face opener stops earlier at the
three distinct footer slots on the first section. Keep both guards: exact
Cambria bytes and metrics are unqualified, and theme resolution, authored
automatic spacing and physical stories are not composed with named faces.
No catalog was altered or admitted.

On exact #149 `a5b6edd`, the [#48/#45 named story checkpoint](CATALOG-LAYOUT-AUDIT.md#named-primary-face-story-checkpoint)
composes distinct first/even/default header and footer slots with named
body faces. Different slots can alias one relationship; a repeated slot
still rejects. The existing selector and story bands keep both stories
out of body flow and hits. Validate the story face cascade and require
slot zero for all story paragraphs, even in dormant variants, so
shaping, line metrics and paint agree. Alternate story faces are still
rejected. The five unmodified catalogs now first reject
`styles: unsupported w:spacing in w:pPr` in the named-face opener;
the sized opener still rejects inherited theme `w:rFonts`. None is
admitted; keep the catalog's inherited spacing, theme and richer stories
separate from this slice.
Local verification passed 134 bridge and 251 layout/renderer tests,
Clippy, focused Rust 1.88 tests, 76 native/Node Wasm parity cases, and
installed CPython 3.15.2 story geometry, diagnostics and preview bytes.
Both independent fixtures and the preview passed Transitional schema and
OPC validation; the preview changed only `word/document.xml`.

On exact #150 `eeb5568`, the [#44/#48 spacing follow-up](CATALOG-LAYOUT-AUDIT.md#named-inherited-body-spacing-checkpoint-4448)
reuses #147 effective spacing in the named sectioned body. It keeps the
two face slots' natural advance separate and preserves scalar hits. Margin
ink stays out of body hits; active inherited spacing from defaults or
selected styles rejects even in dormant stories. A neighboring body edit
preserves the original style, story and relationship payloads. The five
unchanged catalogs now reach `styles: unsupported inherited run property
w:szCs` in the named opener; the sized opener still stops at inherited
`w:rFonts`. Keep theme fonts, richer stories and automatic gaps open.
Local checks passed: 135 core bridge-enabled tests, 254 layout and renderer
tests, 12 focused Rust 1.88 tests, Clippy, installed CPython 3.15.2
geometry and preview parity, and 77 Node 26.13.1/Wasm parity cases.
Independent fixture readback and
Transitional schema and OPC validation passed for all four inputs and the
exact cross-host preview.

On exact #152 `d7e0572c`, the [#45 inherited script-size checkpoint](CATALOG-LAYOUT-AUDIT.md#named-inherited-script-size-checkpoint-45)
admits well-formed inherited `w:szCs` only in the sectioned named-face
opening and only for affected printable-ASCII paragraphs. Document defaults
and selected paragraph-style ancestry are checked in the body and every
referenced margin story, including dormant variants. Only `w:sz` contributes
to geometry. Keep actual script sizes, direct `w:szCs`, script forcing,
`w:lang` and theme fonts guarded. The five untouched catalogs advance to
`styles: unsupported inherited run property w:lang` in the named opener;
the sized opener still rejects inherited `w:rFonts`. No catalog opens.
Local verification passed 138 bridge-enabled tests, 258 layout and renderer
tests, 11 focused Rust 1.88 tests, Clippy, installed CPython 3.15.2 parity
and 79 Node 26.13.1/Wasm cases. All six fixtures and both ASCII previews
passed independent Transitional schema and OPC validation.

On base #154 `5401c3a`, the [#45 inherited language checkpoint](CATALOG-LAYOUT-AUDIT.md#named-inherited-language-checkpoint-45)
passes the exact catalog `w:lang` tuple's active `en-US` to Latin Rustybuzz
shaping and keys the paragraph shape and wraps by language. It applies only
to affected printable-ASCII paragraphs in the named sectioned body and
primary-face stories. The synthetic English `locl` witness changes glyph
IDs, widths, wraps, hits and header ink; test dormant stories, direct and
unknown languages, non-ASCII and unsuppressed auto-hyphenation as rejections.
The five unchanged catalogs now first reject `styles: unsupported w:rFonts
attribute w:asciiTheme` in the named opener; the sized guard is unchanged.
Keep theme resolution, exact Cambria resources and metrics, and richer
story contents separate. No catalog opens and no face substitution is used.
Local verification passed 139 bridge-enabled core tests, 260 layout and
renderer tests, 80 Node 26.13.1/Wasm cases, and focused installed CPython
3.15.2 geometry, diagnostic and exact preview parity. All six fixture
inputs and the English-default preview passed Transitional schema and OPC
validation.
The integration base is revised #157 `e682f717`: keep its uniform implicit
row splitting and grouped parity report alongside the language witness.

On exact #158 `044eee8`, the [#45 inherited minor-Latin theme checkpoint](CATALOG-LAYOUT-AUDIT.md#named-inherited-minor-latin-theme-checkpoint-45)
adds the single catalog theme tuple to the named sectioned ASCII profile.
Use only the main part's relationship-selected literal minor Latin
family and require matching font bytes at the named slot. The synthetic
exact-face control qualifies body and primary-face stories; it is not
Cambria or original-catalog admission. Missing or ambiguous authority,
unsupported theme declarations, script forcing and literal/theme
precedence conflicts reject. Keep verified licensed Cambria bytes and
metrics, script routing, and richer original stories outside this slice.

Forgejo [#13](http://forgejo.home/reinder/rocx/issues/13), on the exact
`dca9f42` integration base: the untouched single-column export first rejects
inherited `w:rFonts` in the sized section opener and logical `start` alignment
in the named-face section opener. The latter now maps direct `start` to the
physical left edge only with a well-formed, explicitly disabled `w:bidi`.
An isolated Writer derivative matches the physical-left control's page,
row and hit geometry without discarding the original alignment on preview.
The untouched single-column file now reaches the named-face profile's inline
page-break guard; the untouched two-column file still rejects `columnCount`
there. Neither original is admitted. Keep inline page-break composition and
untested inherited formatting separate from this alignment change.
Local verification passed the Rust layout and bridge suites, Clippy, all
73 Node/Wasm parity cases, and the focused installed CPython 3.15.2
comparisons. The derivative passed Transitional schema and OPC validation;
both originals matched all ten part payloads of fresh pinned Writer exports.

Building on `9542063`, the named-face section opener composes the existing guarded
trailing inline page-break contract. The break contributes no scalar or
glyph; its source paragraph is read-only, and the ordinary successor keeps
its source index and remains editable on the next sheet. A style-only Writer
derivative retains the original main part byte for byte and is the admission
probe, not an untouched export. The untouched single-column file now first
rejects `styles: unsupported inherited run property w:kern` (`w:val="2"`
in document run defaults) in this opener;
the sized opener still rejects `w:rFonts`, and the named-face two-column
probe still rejects `columnCount`. Do not infer inherited kerning support or
application layout fidelity from this slice.
The full Rust layout suite, 112 bridge tests, Clippy, all 73 Node/Wasm parity
tests, and focused installed CPython 3.15.2 comparisons passed. The derivative
passed Transitional schema and OPC validation. The successor preview matched
across hosts byte for byte, changed only the main part, and preserved the
original XML tree after restoring just the edited text in memory.

On `c509564`, the [inherited kerning probe](../crates/rocx-layout/tests/fixtures/application-corpus/writer-provenance.md#inherited-kerning-investigation-forgejo-13)
found that Rustybuzz's current default equals `kern=1`, not `kern=0`, on both
pinned test faces at sizes on either side of a 12 pt threshold. Independent
Writer PDF extraction distinguished a zero control from positive
thresholds but did not distinguish 12 pt equality from 12.5 or 100 pt on
the same 12 pt run. Keep the `w:kern` rejection: neither observation proves
threshold-aware shaping for every accepted run and catalog face. A future
slice must qualify effective inherited thresholds and authored effective
sizes, not treat `w:kern` as metadata. No untouched Writer admission or
Word fidelity is claimed.

[Guarded Latin justification (#41)](http://forgejo.home/reinder/rocx/issues/41)
expands interior U+0020 gaps on soft-wrapped ordinary body rows in the
sized sectioned opener. It keeps the natural breaks, page placements,
scalar offsets and shape-cache entries, with a separate wrap-cache mode.
The alignment-only fixture pair checks remainder distribution, geometry and
paint, and byte-identical previews without changing the justified source
paragraph. Inherited alignment, stories, columns and rich inline
combinations are outside this slice. Rust 1.88 layout, renderer, and
raw bridge tests and layout/renderer Clippy passed. The independent
fixtures match regenerated bytes and pass Transitional schema and OPC checks.
The installed CPython 3.15.2 comparison and all 61 Node 26.13.1 native/Wasm
cases passed from clean targets, including byte-identical previews and
native/Wasm SVG. Strict TypeScript passed before integration. The combined
#120 candidate keeps justification separate from gutter line numbering,
even on a suppressed row, and from two-column flow. Rust 1.88 bridge and
focused justification, line-numbering, equal-column, and fixed-grid table
tests passed on the combined tree. Combined consumer qualification passed
on [Forgejo PR #124](http://forgejo.home/reinder/rocx/pulls/124), which
landed at `42181ce`.

[Direct bookmark ranges (#51)](http://forgejo.home/reinder/rocx/issues/51)
start with nonempty, disjoint pairs in one sectioned body paragraph.
Ranges use the same Unicode-scalar offsets and selection as unmarked text
without adding paint or invalidating cached placement. Bookmark paragraphs
are read-only in layout previews. Qualify source ordering, invalid-pair
rejection, and unrelated edit preservation across native, installed Python,
and Wasm. The native integration test passes, including byte equality with
the direct editor, and the independent fixtures pass OOXML/OPC validation.
The next guarded slice adds direct body bookmark hyperlinks with a bare
`w:anchor` resolving to an exact bookmark name in the same body. The source
and destination scalar ranges remain metadata only; reject unresolved
targets, cluster cuts, mixed relationship/anchor links, additional internal
link attributes, and story links. Source and destination paragraphs stay
read-only. The demo's explicit bookmark controls use the guarded destination
metadata to scroll and focus its sheet without moving the document selection.
The native layout suite, core link guards, SVG renderer tests,
Clippy, the installed Python 3.15 consumer, all 61 Node/Wasm parity cases,
and strict TypeScript passed.
Four independent fixtures and the native preview passed schema and OPC
validation. The preview matches the direct editor byte for byte and
preserves both link subtrees, the bookmark markers, and all non-main
payloads. Comment ranges and navigation remain separate slices.
On the combined #131 base `d66c6c0`, all eight focused native bookmark and
link tests and the binding syntax checks passed. The example keeps both
slices' modes and all page JSON fields. CLI smoke checks exercised bookmark
inspection and exact preview preservation, rejection diagnostics,
justification edits, and line-number output.

[Guarded page borders (#47)](http://forgejo.home/reinder/rocx/issues/47)
address the #57 catalog probe's initial `section 0: unsupported borderOffset`.
Project explicit RGB single and dashed edges into a separate physical
paint layer with page- or text-relative inset, section-local display, and
front/back ordering. Five focused Rust tests passed on a clean target;
four independent DOCX fixtures passed schema/OPC checks. Do not admit
columns or claim that the full sections catalog is supported; those are
separate admission gates.

[Authored catalog qualification (#57)](http://forgejo.home/reinder/rocx/issues/57)
starts with the [three-binding audit](CATALOG-LAYOUT-AUDIT.md): require
complete package identity and pin each original artifact's first cold
sectioned-layout outcome. At `f470652`, all 15 authored ZIPs match across
the bindings; none opens in the sectioned profile. Keep admission separate
from geometry, paint, source hits, warm/cold parity, exports, browser
checks, and performance.

On the [cumulative `ecb2cf8` tree](CATALOG-LAYOUT-AUDIT.md#cumulative-checkpoint-ecb2cf8),
all 15 regenerated packages match byte for byte across Rust, installed
CPython 3.15.2 and packed npm on Node 26.13.1. All three layout hosts agree:
0 admitted, 15 rejected. The first blockers are the active `lines` document
grid (7), inherited document paragraph spacing (5), direct table look (2),
and the template control's bold stored run (1). The updated inventory audit
passes; the strict all-supported gate still fails. All 73 separate
native/Node Wasm fixture cases pass, but do not qualify catalog layout.

[Active lines-grid diagnostic (#47)](LINES-GRID-RECORD.md) on #144
keeps all seven grid-bearing catalogs rejected. Independent Writer
controls show that pitch and paragraph snapping can move rows and change
page breaks; disabling run snapping alone does not restore ordinary
geometry. Writer's authored `nextColumn` section differs from its
inline column-break control. Replay the single-section pairs in desktop
Word for first-row offset, advance and rollover before implementing a
bounded geometry slice; defer the catalog's composed section transition.

## Experimental physical-page renderer (Forgejo #61)

The [first renderer slice](../crates/rocx-render/README.md) consumes an
existing physical layout snapshot and its session's immutable font
resources. It paints self-contained SVG for body ink only, with typed
rejection for unsupported page layers and resources. Keep the renderer
unpublished; the checkout-only Wasm adapter exposes the same painter.
The browser demo presentation remains separate ([#62](http://forgejo.home/reinder/rocx/issues/62)).

Local qualification: seven renderer tests and the full native layout suite
passed, including real path ink, mixed sizes, face-slot collisions, page
units, and fail-closed layer/resource checks. Node's Wasm renderer matched
the native mixed-size SVG byte for byte; all 44 existing layout parity
cases, strict TypeScript, native/Wasm Clippy, and the Rust 1.88 renderer
check passed. Independent librsvg rasters confirmed black ink on white
paper in the mixed-size and later-section SVGs. Hosted runs are pending.

[#67](http://forgejo.home/reinder/rocx/issues/67) adds a standalone
[Firefox consumer check](RENDERER-LAYERS.md#cross-target-consumer-check-67)
for the existing painter. Compare native/Wasm SVG, page metrics, body rows
and renderer diagnostics, and verify decoded ink against the independent
DOCX fixtures. Local Firefox 161 qualification covered 13 fixtures, 34
matching SVGs, 33 raster checks and 27 matching diagnostics. The separate
60-case native/Node Wasm layout and edit/export suite and strict TypeScript
check passed. Rerun on the integrated #65/#66 candidate and qualify its
table and presentation coverage before closing #67.

[Guarded complex-field caches (Forgejo #52)](http://forgejo.home/reinder/rocx/issues/52)
extend the sectioned profile to display stored plain text for direct clean
`DATE` or `TIME` fields. Instructions are never evaluated; field paragraphs
remain read-only and dirty, nested or malformed fields stay rejected.
The full native layout suite, the installed Python consumer, and 46
native/Wasm parity tests passed locally. Independent OOXML/OPC and readback
checks confirm that an edit to the next paragraph preserves field markup
and all non-main package payloads.

[Complex metadata field caches (Forgejo #52)](http://forgejo.home/reinder/rocx/issues/52)
admit bare `AUTHOR`, `TITLE`, and `SUBJECT` in the existing guarded
complex form. Keep simple metadata fields, dynamic page fields, and
nested, dirty, or rich caches out of scope. Independent `AUTHOR`, `TITLE`,
and rejected `PAGE` fixtures pass schema and OPC validation. The native
suites (112 core and 191 layout tests), 62 native/Wasm comparisons
on Node 26.13.1, and the installed CPython 3.15.2 layout consumer passed.
Neighbor edits match across hosts byte for byte, retain field markup
and non-main payloads, and do not evaluate the instruction.

[Locked page field caches (Forgejo #52)](http://forgejo.home/reinder/rocx/issues/52)
use the same guarded complex body form for bare `PAGE` and `NUMPAGES`
only when the begin marker explicitly locks a clean cache. Display the
stored text even when it disagrees with the physical page or page count;
layout and neighboring edits do not recalculate it. Unlocked, simple,
nested, dirty, rich, and switched page fields remain unsupported.
Local qualification on the named-story baseline passed the native guard and
layout tests, the installed CPython geometry/diagnostic and exact-export
checks, all 77 native/Wasm cases, and independent fixture schema/OPC checks.

For #52, clean direct simple `AUTHOR`, `TITLE`, and `SUBJECT` now use
the same saved-result policy as their complex forms. Displayed text
comes from the cache, not current core metadata. Keep simple page fields
without an explicitly locked cache guarded; this is not field evaluation
or rich-cache support.

[Standalone inline ellipse (#56)](http://forgejo.home/reinder/rocx/issues/56):
the sectioned opener checks the textless locked-canvas form, reserves an
atomic body slot and exposes separate solid RGB paint with no text hit.
The companion fixtures test exact fit, one-unit spill and fill-only repaint.
Keep outlines, rich shape text and floating placement outside this slice.
An [unmodified Writer export and ink witness](../crates/rocx-layout/tests/fixtures/application-corpus/writer-inline-ellipse.md)
now isolate a standalone inline ellipse in an actual application package.
Writer paints it between the neighboring text lines; rocx still rejects the
`mc:AlternateContent` run. Its WPS choice is not a locked canvas and its
declared and transform heights differ by one layout unit. Keep admission
closed for the Writer form until choice and extent handling are qualified.
The [Office Math fraction controls](../crates/rocx-layout/tests/fixtures/math-fraction.md)
isolate a direct stacked fraction, an explicit linear form and a mixed
inline case. Writer's PDF positions distinguish stacked operands from
literal or linear text. The local layout slice uses an atomic box,
the explicitly supplied MATH face, operand ink bounds and a separate
rule. Cold and warm spill checks, exact neighboring preview bytes,
installed Python, 104 native/Wasm cases, strict TypeScript and 61 demo
checks passed locally. Firefox matched 187 SVGs and decoded rasters and
154 diagnostics across 77 fixtures. Linear, mixed and small-fraction
settings stay guarded; this does not establish Word fidelity.
The [standalone column chart controls](../crates/rocx-layout/tests/fixtures/column-chart.md)
exercise literal positive and signed values and a wider plot. Writer's
PDF and raster show the zero-axis shift and stable neighboring text,
while native readback resolves the literal chart. The guarded
implementation uses explicit deterministic plot/axis rules, pinned
labels and separate paint, with signed, fractional and zero controls.
Native, installed Python, 109 native/Wasm cases, TypeScript, Clippy and
62 demo checks passed. Firefox matched 216 SVGs and decoded rasters and
180 diagnostics across 90 fixtures. Chart parts and adjacent preview
bytes were preserved. Formatted and floating text boxes and Word
fidelity remain open.
The [labeled shape and box controls](../crates/rocx-layout/tests/fixtures/labeled-shapes.md)
isolate a labeled rectangle, labeled ellipse, and inline/floating
formatted text boxes. Writer drew the labeled shapes but omitted
the separate locked-canvas `a:txSp` boxes. Do not treat that omission
as a match or admit WPS, floating placement or wrapping by inference.
The guarded rectangle and ellipse now admit a centered pinned-face
label, with an optional outline, separate body hits and clipped paint.
The too-wide label and both text boxes still reject. Native, installed Python, 110
native/Wasm cases, strict TypeScript and Clippy, and 62 demo checks
passed. Firefox matched 218 SVGs and decoded rasters and 184 diagnostics
across 92 fixtures.
Writer's own WPS export renders both formatted inline and floating text
boxes, unlike its import of top-level locked-canvas `a:txSp`. The two
encodings are separate witnesses. The authored inline box worktree
`/tmp/opencode/rocx-writer-textboxes.1pNIuXV1` adds a bounded paragraph
count, explicit run size and RGB, clipping, and no source mappings
into the box. Qualify floating separately under #55/#56: bind a
foreground page-relative `wrapNone` box to the sheet containing its
anchor paragraph, keep the anchor paragraph's normal flow, and reject
out-of-page bounds. Compare an otherwise identical empty anchor
paragraph before and after repagination. Do not infer square wrapping,
multi-object stacking, or general WPS.
Inline qualification passed native and installed Python byte parity,
110 native/Wasm cases, strict TypeScript and Clippy, and 62 demo tests.
Firefox matched 219 SVGs and decoded rasters and 186 diagnostics
across 93 fixtures. Narrow and short boxes reject without changing
the source or falling back to other text-box layout.

### #56 acceptance evidence

| Tracker acceptance | Evidence |
| --- | --- |
| Labeled rectangle and ellipse | #217 measures exact extents and paints RGB fill, outline, and one shaped label in the declared box. The labels do not join body offsets. |
| Formatted multiline box | #218 qualifies explicit size and RGB per paragraph, pinned-font baselines, and clipped ink. Too-wide and too-short boxes reject rather than wrap, shrink or drop text. |
| Floating box sample | The [floating controls](../crates/rocx-layout/tests/fixtures/labeled-shapes.md) compare a page-relative foreground `wrapNone` box to an empty anchor paragraph. Repagination moves the box with the anchor, keeping the same coordinates and source markup. |
| Column chart and stacked fraction | #215 covers extent, signed literal bars and clipped labels. #209 covers a standalone stacked numeric fraction using a pinned TrueType MATH face. |
| Source policy | Drawing labels, chart text and fraction operands have no body hits. The floating anchor paragraph retains normal body flow and a read-only source caret. Neighboring previews preserve the existing drawing or equation. |

All #56 samples passed the exact hosted gates and reached `main`.
The sample acceptance does not establish
desktop Word fidelity, WPS layout, mixed math, or broader wrapping,
behind-text and stacking support (#55).
Floating-box qualification passed native assertions for exact
baselines, installed Python byte parity, 111 native/Wasm cases,
strict TypeScript and Clippy, and 62 demo tests. Firefox matched
222 SVGs and decoded rasters and 190 diagnostics across 95 fixtures.

**Next #49 acceptance work.** A [one-hop alias control](../crates/rocx-layout/tests/fixtures/numbering-alias.md)
uses reciprocal numbering-style ownership and nine guarded decimal
levels. It isolates a concrete deepest-level start override and
missing/cyclic aliases. Writer groups the two IDs differently and
does not use the override again on every restart; desktop Word
evidence is still distinct. Mixed-format catalog levels, heading
style links and multilevel replacements remain unqualified.
Native and installed Python byte parity, 111 native/Wasm cases,
strict TypeScript and Clippy, and 62 demo tests passed for the alias.
Firefox matched 231 SVGs and decoded rasters and 192 diagnostics over
96 fixtures. [#220](http://forgejo.home/reinder/rocx/pulls/220) carries
that slice. [#221](http://forgejo.home/reinder/rocx/pulls/221)'s
[concrete-replacement controls](../crates/rocx-layout/tests/fixtures/numbering-replacement.md)
qualify the local replacement of a single explicit level-0
definition, with and without `startOverride`. Keep mixed-format
heading links, custom restart behavior and multilevel replacements
separate from this tested profile.
The replacement passed native and installed Python, 112 native/Wasm
checks, 62 demo tests, strict TypeScript and Clippy, and 234 Firefox
SVG/raster pairs and 194 diagnostics across 97 fixtures. The next
mixed-level controls in [#222](http://forgejo.home/reinder/rocx/pulls/222)
keep numeric formats separate from legal decimal display. Native,
installed Python, 113 native/Wasm cases, TypeScript, Clippy and 62 demo
tests passed. Firefox matched 243 SVG/raster pairs and 196 diagnostics
across 98 fixtures. The [never-restart controls](../crates/rocx-layout/tests/fixtures/numbering-restart.md)
keep a nested level's counter when a parent advances without allowing
skipped ancestors. The next task is to isolate the actual catalog's
deep list, reciprocal bullet alias, and resource-edited replacement
without changing the numbering XML. Worktree:
`/tmp/opencode/rocx-catalog-numbering.4GWcvaZe`.
The initial restart wheel build reused a stale shared-target artifact.
Use a run-owned target for both the installed wheel and its native
oracle, and remove both when the qualification run ends.
The fresh installed Python replay passed. The restart slice also
passed native, 114 native/Wasm cases, strict TypeScript and Clippy,
62 demo tests, and 252 Firefox SVG/raster comparisons and 198
diagnostics across 99 fixtures.
The [catalog numbering projections](../crates/rocx-layout/tests/fixtures/catalog-numbering.md)
retain the exact numbering part and selected direct references.
The bullet owner, shared instance and style alias can use the
first-row-only default tab.
The catalog bullet projection passed native and installed Python
byte parity, 115 native/Wasm cases, strict TypeScript and Clippy,
62 demo tests, and 253 Firefox SVG/raster pairs and 200 diagnostics
across 100 fixtures. After a disk-full interruption, the Wasm and
installed-consumer steps were resumed without rerunning native tests
or Clippy. The style-owned replacement now paints
`(vi)` in the ASCII text projection; the original emoji is outside
the qualification face. The exact nine-level combination still
rejects, so #49 remains open.
[PR #224](http://forgejo.home/reinder/rocx/pulls/224) carries the
bullet projection, and [#225](http://forgejo.home/reinder/rocx/pulls/225)
carries the style-owned replacement. #225 passed native, installed
Python byte parity, 115 native/Wasm checks, 62 demo checks, strict
TypeScript and Clippy, and 254 Firefox SVG/raster pairs across 101
fixtures. [#226](http://forgejo.home/reinder/rocx/pulls/226) isolates
the catalog's concrete override slots from its label geometry.
[#227](http://forgejo.home/reinder/rocx/pulls/227) qualifies
[first-row tab, space and no separator](../crates/rocx-layout/tests/fixtures/list-suffixes.md)
without making the separator source text. It passed native and installed
Python byte parity, 117 native/Wasm checks, 62 demo checks, strict
TypeScript and Clippy, and 265 Firefox SVG/raster pairs across 104 fixtures.
The [heading association controls](../crates/rocx-layout/tests/fixtures/numbering-heading.md)
qualify implicit depth and existing paragraph-style associations without
restyling direct paragraphs. They passed native and installed Python,
118 native/Wasm checks, 62 demo checks, strict TypeScript and Clippy,
and 274 Firefox SVG/raster pairs across 105 fixtures.
#222–#235 reached `main` through `16f21d78` after all four hosted gates
on each exact pair. Their worktrees and topic branches are retired.
#226 cleared all gates on an unchanged-pair retry after Debian
repository signature verification failed in run 1899
([tracker evidence](http://forgejo.home/reinder/rocx/issues/49#issuecomment-1589)).
#236 and #237 reached `main` through `b69bb9be` after all four hosted
gates. #236 passed on its unchanged-pair retry after the runner's apt
cache ran out of space. #238 subsequently landed at `2a8f863a` and
its four integrated worktrees are retired. #239 landed at `b59ddc37`
and #240 at `87890046` after all four gates on each. Both worktrees
are retired. #241 is next, followed by #242–#244 on their exact bases.
Keep the authored numId 60 projection as the end-to-end target:
qualify bounded punctuation templates and aligned tab, space and no
separator at nested levels. The effective root replacement uses italic
and replaces the abstract's bold label. Use a caller-supplied
compatible pinned oblique face for that label, not synthetic slant or
silent fallback. Verify count, source hits, line geometry and exact
neighbor previews before closing #49.
The distinct override slots passed native and installed Python,
116 native/Wasm cases, 62 demo tests, strict TypeScript and Clippy,
and 263 Firefox SVG/raster pairs and 204 diagnostics over 102
fixtures. The first browser run was interrupted by disk pressure;
the successful retry kept Firefox Snap's profile under the home
directory and the disposable build outputs in scratch where possible.
The heading association is queued as
[#228](http://forgejo.home/reinder/rocx/pulls/228). The physical
alignment controls in [#229](http://forgejo.home/reinder/rocx/pulls/229)
passed the native alignment, heading and suffix
regressions and independent OOXML validation. Installed Python byte
parity, 119 native/Wasm checks, 62 demo tests, strict TypeScript and
Clippy, and 275 Firefox SVG/raster pairs across 106 fixtures passed.
The [punctuation controls](../crates/rocx-layout/tests/fixtures/numbering-punctuation.md)
in [#230](http://forgejo.home/reinder/rocx/pulls/230)
isolate the exact deep list's `n)` and `(n)` forms and preserve the
stored numeric formats for descendant templates. Native, schema and
installed Python checks, 120 native/Wasm checks, 62 demo tests, strict
TypeScript and Clippy, and 284 Firefox SVG/raster pairs across 107
fixtures passed. Also qualify numbering outside ordinary body
paragraphs before closing #49.
The [restart trigger controls](../crates/rocx-layout/tests/fixtures/numbering-restart.md)
in [#231](http://forgejo.home/reinder/rocx/pulls/231) use the existing
nine-level variants to distinguish explicit ancestor
triggers from never restarting and from default branch resets.
Native, installed Python, 120 native/Wasm checks, 62 demo tests,
strict TypeScript and Clippy, and 293 Firefox SVG/raster pairs
across 108 fixtures passed.
The [nested default-gutter controls](../crates/rocx-layout/tests/fixtures/nested-list-gutters.md)
in [#232](http://forgejo.home/reinder/rocx/pulls/232) passed native
and schema checks. They combine a level replacement,
logical alignment and all three separator modes while leaving other
instances alone. Installed Python, 121 native/Wasm checks, 62 demo
tests, strict TypeScript and Clippy, and 302 Firefox SVG/raster pairs
across 109 fixtures passed.
The indent-only slice in [#233](http://forgejo.home/reinder/rocx/pulls/233)
opens all nine levels in the unstyled
control at a 20 pt left margin. The
original 10 pt synthetic harness puts a right-aligned 12 pt label
outside the page; do not waive the physical bound. The wider
styled projection retains exact `word/numbering.xml`. Native, installed Python, 122
native/Wasm checks, 62 demo tests, strict TypeScript and Clippy,
and 306 Firefox SVG/raster pairs across 110 fixtures passed.
Layout now opens the wider projection with exact `word/numbering.xml` using the
Book/Oblique pair. Only `g)` from the concrete root replacement uses
Oblique; body runs and the other eight labels use Book. The narrower
projection retains the off-page guard. Native, installed Python,
123 native/Wasm checks, 62 demo tests, strict TypeScript and Clippy,
and 310 Firefox SVG/raster pairs across 111 fixtures passed.
Next qualify numbering outside the body in a read-only fixed-grid
cell witness, keeping cell labels separate from body hits. Reuse the
existing level resolver and counter implementation rather than
duplicating them for table layout. Keep shared body/cell scope and
other stories explicit until independently qualified.
[#234](http://forgejo.home/reinder/rocx/pulls/234) carries the qualified
styled catalog control. [#235](http://forgejo.home/reinder/rocx/pulls/235)
carries the
[fixed-grid cell slice](../crates/rocx-layout/tests/fixtures/numbered-table-cells.md)
passed native, installed Python, 124 native/Wasm cases, 62 demo tests,
strict TypeScript and Clippy, and 313 Firefox SVG/raster pairs across
112 fixtures. The covered cell labels stay out of body hits, and a
shared body/table numbering ID still rejects.
The [default margin story slice](../crates/rocx-layout/tests/fixtures/numbered-margin-story.md)
passed native and installed Python, 125 native/Wasm checks, 62 demo
tests, strict TypeScript and Clippy, and 316 Firefox SVG/raster
pairs across 113 fixtures. It tests inherited story repetition
without sharing counters with the body.
The margin-story change is [#236](http://forgejo.home/reinder/rocx/pulls/236).
[#49 closed](http://forgejo.home/reinder/rocx/issues/49#issuecomment-1665)
after checking all nine catalog levels, style aliases and replacements,
across-page restarts and independent counters, and the table and
margin fixtures' inert label paint and exact neighboring edits on
`main`. This is host parity, not Word fidelity or full-catalog
admission for #57.
While #236 qualifies on the hosted queue, check the two
`header-shared`/`header-local` variants and the `template` variant
through their existing pinned Book/Bold openers. This is a
native-only diagnostic probe in
`/tmp/opencode/rocx-weighted-catalog-probe.4vTDs7CI`, not a rerun of
the standard 15-file admission baseline or a new font substitution.
Both unmodified header variants reject a centered first body
paragraph (`w:pPr` contains just `w:jc="center"`) in the weighted
table opener. The unchanged template reaches its
inline control and rejects the missing trailing regular run.
The next #54 control isolates that terminal position and verifies
that its final glyph and caret retain the cached weight and
read-only source policy. Native tests and schema validation passed.
The byte-identical template then rejects `body block 3: unsupported
w:ins in locked control profile`. Installed Python matched complete
neighboring previews. All 125 native/Wasm cases, 62 demo tests,
strict TypeScript and Clippy, and 317 Firefox SVG/raster pairs
across 114 fixtures passed.
Do not count the probe as an admission of the Cambria template
or either header variant.
The #54 terminal-cache slice is [#237](http://forgejo.home/reinder/rocx/pulls/237).
The next #54 slice in `/tmp/opencode/rocx-locked-final-text.pfSsFqeD`
keeps ordinary direct text insertions and deletions read-only in
paragraphs separate from the locked cache. An independent final-text
control has the same geometry; the tracked form keeps both wrappers
when editing its neighbor. Native, schema and installed Python,
125 native/Wasm cases, 62 demo tests, and 333 Firefox SVG/raster
pairs passed. Paired moves and the
template's authored font remain guarded. The template still hashes to
`198d5a66e9c9917da390b6d22f7ddee6eb108b366b765ce69ed97986a4b9c514`
and now rejects `body block 4: unsupported w:moveFromRangeStart in
locked control profile`. Reuse the editor's pair validation for any
move projection rather than ignoring markers or accepting lone wrappers.
The next control in `/tmp/opencode/rocx-locked-move.NoHf1sdM`
reuses the shared move-range validator for one plain-text pair
in a separate paragraph. Native bridge checks cover destination-only
display and reject a wrong marker, reused ID, mismatched name/text,
or missing leg. Native and installed Python, 125 native/Wasm cases,
62 demo tests and 335 Firefox SVG/raster pairs passed. No review view
or cross-paragraph move is admitted. The unchanged template now stops
at `styles: unsupported w:spacing in w:pPr`, the same first guard
as the two header catalogs. This is not font or template admission.
Installed MCP run 2044 found the new layout-only helper unused in a
build without `layout-bridge`. The helper is now gated by that feature;
rerun all four hosted checks on the corrected stack.

The template and header catalogs use the same 200-twip after gap and
276/240 automatic line advance. The locked-body spacing control in
`/tmp/opencode/rocx-locked-inherited-spacing.6HbcsMeq` introduces that
default without changing the face, language or text authority. Qualify
placement separately from the table-cell and story spacing still
guarded in the header catalog path.
Native locked-control and format-revision tests, installed Python,
125 native/Wasm cases, 62 demo tests and 340 Firefox SVG/raster pairs
passed on the rebased tree. The unchanged
template now stops at `styles: unsupported inherited run property
w:szCs`. It authors both 11 pt size slots and minor-theme Cambria;
admitting inactive complex-script metadata would not authorize rendering
its Latin glyphs with the Book/Bold pair.
The first spacing parity run mixed a pre-rebase oracle with newer
expectations and was discarded. The inactive-size
control separately checks the inactive `w:szCs` under the existing
printable-ASCII and literal face guards. Native, schema, installed
Python, 125 native/Wasm cases, 62 demo tests and 343 Firefox SVG/raster
pairs passed. The byte-identical template
then rejects `styles: unsupported inherited run property w:lang`.
Keep theme font and actual script/size support guarded. Any later
English-language slice must use the existing shaping language/cache
path, not discard the declaration.
The local English-only control in
`/tmp/opencode/rocx-locked-inherited-language.fbVfA2id` routes the
exact inherited language triple through normal shaping-cache keys.
Native bridge, layout and schema checks, installed Python, 125
native/Wasm cases, 62 demo tests and 346 Firefox SVG/raster pairs
passed. The unchanged template reaches `styles: unsupported w:rFonts
attribute w:asciiTheme`. The next theme control must match the exact
resolved family to the pinned pair, never render Cambria as DejaVu Sans.
The theme control in `/tmp/opencode/rocx-locked-minor-theme.zOvm1Hco`
uses the existing main-part relationship resolver and changes only the
minor Latin family between its accepted and rejected inputs. The named
family must equal the already verified pair; no OS lookup or fallback.
Native and schema checks, 125 native/Wasm cases and 62 demo tests
passed. After the initial Firefox profile creation ran out of disk
space, the resumed checks passed 349 Firefox SVG/raster pairs and
installed Python parity on the rebased tree. The unchanged catalog reaches
`styles: theme requests Cambria; locked control requires the pinned
DejaVu Sans pair`. A real-template
qualification requires genuine, authorized Cambria Regular and Bold
bytes at the authored 11 pt and a separate caller-supplied pair
authority; font substitution is not an acceptance result.
For weighted cells, `uniform_bands` currently requires contiguous
line boxes. An automatic multiplier adds reservation rather than ink
height. Qualify fragment advances and the last-line/after gap before
reusing this body change in a split row; do not stretch the hit or
ink boxes to make the guard pass.
The kept-row control in `/tmp/opencode/rocx-weighted-kept-spacing.ieVajURu`
applies inherited spacing to the weighted body and cells only when an
affected cell's row has explicit `w:cantSplit`. Native bridge, layout,
default-split, schema, installed Python, 125 native/Wasm cases and
351 Firefox SVG/raster pairs passed. The extra row reservation stays
free of ink and body hits; the following body can move to a
table-free sheet. The omitted-row control rejects.
The [Writer spacing observations](../crates/rocx-layout/tests/fixtures/weight-pair-cells.md#writer-split-row-spacing-observations)
show a continuation line back at the top margin and a discontinuous
change in whether a row splits as page height grows. This is not
desktop Word evidence or a qualified fragmentation rule.
Both original header archives retained their recorded SHA-256 and now
reject `styles: unsupported inherited run property w:szCs` in the
weighted opener. This first diagnostic does not qualify their omitted
rows, inherited English, Cambria theme, or rich margin stories.
The next control in `/tmp/opencode/rocx-weighted-style-authority.ZqiFPW1W`
reuses the pinned theme and inherited English checks for weighted body
text and cell text. It keeps script forcing guarded, distinguishes
English shaping-cache keys, and refuses any theme family other than
the pinned pair. Split-row spacing and inherited story spacing are
still separate layout gates.
Native bridge, both weighted layout suites and schema validation passed.
The same header archives now stop at `styles: theme requests Cambria;
weighted table requires the pinned DejaVu Sans pair`. No request fell
back to another font. [#248](http://forgejo.home/reinder/rocx/pulls/248)
passed Native/Wasm (125 cases), installed Python
and 355 Firefox SVG/raster pairs passed. After correcting the
table-free second-page witness, retries were needed because root
disk exhaustion prevented Firefox profile creation. The successful
retry used the rebased tree.
The previous scratch worktrees, qualification logs, and Word handoff
bundle no longer exist after the host restart. Published commits and
tracker evidence remain available. The unchanged #242 pair was
requeued after packed JavaScript run 2075 was interrupted;
[all four gates are still required](http://forgejo.home/reinder/rocx/issues/54#issuecomment-1727).
The next independent control in
`/tmp/opencode/rocx-story-spacing.2Amrpns4` tests inherited spacing in
an ordinary pinned header, not bottom-anchored footers or rich
header content. It keeps the final paragraph reservation inside the
margin band and never maps header ink to body text. Native
weighted-table and named-face regression suites (22 tests) and all
four schema/OPC fixtures passed, along with installed Python, 125
native/Wasm cases, 62 demo tests, and 358 Firefox SVG/raster pairs.
The maintainer's demo launch change advanced `main` to `90cb2bec`.
All layout topics #242–#248 were restacked without executable layout
or fixture changes. The prior retry (2101–2104) does not qualify the
new exact pairs. Preserve the separate working-checkout changes.
`align_bands` can carry leading inside a fragment, but the current
omitted-row guard deliberately disallows gaps that might cross a
sheet. Before widening it, qualify a two-page weighted control with
different cell line counts and measure first-fragment trailing space,
continuation origin, and last-fragment after space independently.
Do not infer that carrying `align_bands`' preceding gap to a new page
matches the authored row.
The next #50 slice isolates the actual header variants' first
centered body paragraph while retaining the existing weighted
table and face guards. The independent fixture changes only that
paragraph's direct alignment. It passed native, installed Python,
125 native/Wasm cases, and 318 Firefox SVG/raster pairs. Both original header variants keep
their recorded SHA-256 and now stop at `body block 1: unsupported
table look in weighted cell profile`. Next check the existing
inert table-look validation against the weighted opener. Native
checks passed for the authored look with an inert default style,
and still reject contradictory look flags and an active default.
Installed Python and Wasm matched native, and Firefox matched
319 SVG/raster pairs. Both unchanged
header files then reject missing direct `w:tblCellMar`. The next
slice at `/tmp/opencode/rocx-weighted-table-margins.0ZqZ5xcg`
reuses explicit, inert `TableNormal` insets and compares them with
equivalent direct values. Native and installed Python passed,
as did 125 native/Wasm cases and 321 Firefox SVG/raster pairs.
The original packages then reject omitted
row properties. The next control in
`/tmp/opencode/rocx-weighted-default-rows.grrYkQ3r` qualifies omitted
weighted rows only when the existing uniform-band and inset checks
pass. Native bridge, table and default-row tests, installed Python,
125 native/Wasm cases, 62 demo tests, strict TypeScript and Clippy,
and 327 Firefox SVG/raster pairs across 120 fixtures passed on
[#238](http://forgejo.home/reinder/rocx/pulls/238).
Explicit `cantSplit=false` stays guarded.
With omitted rows admitted, the unchanged header variants now reach
`body block 2: expected w:jc, found w:sectPr`. The next guard needs
weighted layout across actual section boundaries and story references,
not just a relaxed paragraph-property allowlist. Neither catalog is
admitted by these local slices.
In `/tmp/opencode/rocx-weighted-sections.w05LHiGC`, the independent
NextPage fixture puts the weighted table in its first section and
a neighboring edit in a second section of a different width.
Native tests, schema validation, installed Python, 125 native/Wasm
cases, 62 demo tests and 329 Firefox SVG/raster pairs passed.
The weighted opener still refuses margin stories and other
section starts. Both unmodified catalog packages now reach
`body block 2: duplicate w:footerReference in w:sectPr`: their
default, first and even slots are distinct, but the weighted
profile does not yet recognize variant relationships. Compose the
existing story selector and Book face authority before relaxing this
guard. Neither catalog is admitted.
The next slice in `/tmp/opencode/rocx-weighted-margin-stories.1LXpfHb4`
uses the existing selector for weighted first/even and inherited
stories. The independent Book-face control and unpinned-face rejection
passed native and schema checks, installed Python, 125 native/Wasm
cases, 62 demo tests, and 331 Firefox SVG/raster pairs.
Both unchanged catalogs now stop at `styles: unsupported w:spacing
in w:pPr`. Their defaults are 200 twips after and 276 automatic
line units, with 11 pt theme text and explicit language. Their default
header adds a named style, link and drawing. Do not treat the spacing
as inert or substitute the pinned Book face for the catalog font.

## Active interface milestone: local MCP server (#52)

Build `crates/rocx-mcp` using the [implementation and acceptance plan](MCP-PLAN.md).
The six-tool interface includes new document creation and the seven #41 edit
kinds. Qualify the installed binary with a real client saving a selected
preview that matches a direct Rust edit byte for byte. This milestone is
independent of the 0.4.0 release.

Local qualification passed with `rmcp` 3.11.0 and Python MCP SDK 1.27.0
negotiating `2025-11-25`: ten Rust tests and eight installed-client tests,
including native byte parity, readback, package preservation, and lifecycle
errors. Rust 1.88 Clippy, the existing CLI tests, the independent Wasm build
check and the strict 699-page documentation build also passed. See the
[installed acceptance instructions](../tests/mcp/README.md) for reproduction.
The hosted checks passed, PR #71 merged to `main`, and #52 is closed.

Local MCP follow-up [#84](https://github.com/ReinderVosDeWael/rocx/issues/84):
add `save_in_place` for an explicitly selected preview of an opened file.
Keep `save_copy` exclusive-create and qualify replacement and stale-source
refusal through the installed stdio client. This is MCP file handling, not
a new editor operation in the language bindings.
Bring [PR #85](https://github.com/ReinderVosDeWael/rocx/pull/85) forward
from its original base without dropping typed import diagnostics or the
strict parity check added in #90. Qualify the integrated checkout before
merging the PR.

**In progress — [#72](https://github.com/ReinderVosDeWael/rocx/issues/72):**
follow the [full MCP/Rust editor parity plan](MCP-EDITOR-PARITY.md). The first
increment freezes the compiled editor surface, maps it to coverage obligations,
and adds original-snapshot scalar range replacement/deletion and point
insertion in plain body paragraphs. Qualify these edits independently of
the seven original edit kinds; broad inspection and scoped edits remain open.

Local checks: the compiled snapshot contains 1,908 symbols. The MCP crate's
13 Rust tests and Clippy passed on Rust 1.88 and stable. Nine installed-client
tests passed, including native byte parity and rejection/retry for scalar
edits. A live OpenCode client replaced `😀` and appended a period using
original offsets in `A😀BC`; independent `python-docx` readback gave `AxBC.`.
[PR #74](https://github.com/ReinderVosDeWael/rocx/pull/74) merged after hosted
qualification.

The next #72 increment introduces `inspect_document.view` with bounded entry
pages, issues snapshot-owned anchors for ordinary footnotes, endnotes and
comments, and exposes the seven `EntryEdit` variants as a standalone
`preview_edits.operation`. All 22 installed-client tests passed, including
108-entry pagination, relocated owners, colliding lexical IDs, cursor lifetime
and native byte comparisons. All 21 Rust tests and Clippy passed on 1.88 and
stable. Live OpenCode discovery showed typed ordinary and scoped request
forms; a saved comment author change affected only `word/comments.xml`.
The clean checkout CI failure in
[PR #75](https://github.com/ReinderVosDeWael/rocx/pull/75) was fixed by
checking in the independent Rust test fixture instead of assuming a locally
generated example exists.

The next increment adds note-reference lifecycle, scoped revision
proposals/review, direct paragraph and section layout, per-open import
budgets and an explicit native empty-batch preview. It reuses snapshot-owned
pagination for the new views. Fifty installed-client and fourteen parity
tests passed, plus ten subtests. Live OpenCode discovery remained typed, and
saved examples verified a first footnote, direct paragraph layout, tracked
replacement markup and unchanged payloads for a no-op. Continue with physical
stories, metadata/defaults and the remaining transaction and declaration
families; this increment does not meet the #72 closure gate.

The physical-story and resource increment adds six-slot header/footer
inspection and shared/local image previews, scoped reference lifecycle and
physical text edits for headers, footers, notes and comments. Metadata and
direct defaults work inside ordinary mixed batches, with independent
queries for each native read scope. Live OpenCode created an even-page
footer, edited its run, then saved a title edit that changed only
`docProps/core.xml`. The installed MCP and parity suites passed 90 tests
and ten subtests, including native byte comparisons for all six image
slots in both modes.

Next: build the reusable resolved paragraph/inline/block transport for
body and story splices. Extend the existing owner model to physical run
formatting and tables. Keep rich story creation, linking eligible but
unreferenced story parts, numbering/style edits and remaining slices open
in the ledger until there is installed-client evidence.

The block increment wires rich declarations into ordinary
paragraph insertion, block edits, story creation and story splicing. Section
inspection exposes original body ranges for split/merge. All nine native block
variants passed installed-client checks, including native byte parity and
block change reports. The combined suite passed 99 tests and ten subtests;
35 Rust tests and Clippy passed on Rust 1.88 and stable. Live OpenCode saved a
formatted hyperlink paragraph and a section split. Continue extending the same
declarations for rich tables, fields, controls and physical run edits.

The next increment implements field readback and ordinary field/body-inline
edits, plus single-owner transactions for physical run formatting and
nested/direct tables. Reuse a rich, recursive table declaration for insertion,
cell contents and eligible donor properties. Direct-body table geometry and
whole-node edits run in the ordinary batch; physical owners retain native
scope restrictions. [PR #80](https://github.com/ReinderVosDeWael/rocx/pull/80)
merged after hosted qualification.

The paired-range increment adds paged bookmark/comment marker discovery and
ordinary create/move/remove edits using two original body-inline anchors.
Comment ranges operate on existing definitions without modifying them.
The saved lifecycle outputs match direct Rust bytes, and a live OpenCode
client saved and paged through a cross-paragraph bookmark.

The content-control increment adds paged main-story controls and wrapping
sites, read-only physical story controls, and ordinary patch, wrap, unwrap,
definition, choice and content replacement edits. The Rust 1.88 installed
binary passed 139 MCP and parity tests plus ten subtests. Saved previews
matched direct Rust output for all four wrapping contexts and a mixed
control batch; independent checks validated the packages and confirmed that
only the main document part changed.

The body-object increment exposes drawing and fraction readback, chart-series
queries, direct-body drawing patches, image asset redirection, and object
removal. Inline declarations now include modeled shapes, column charts, and
picture transformation and accessibility. The Rust 1.88 installed binary
passed 141 MCP and parity tests plus ten subtests. Native byte comparisons
covered all ten property groups, shared chart forking, and occurrence-local
image replacement.

The entry-inline increment pages original note and comment inlines and
previews native edits scoped to one physical part, including pictures,
external hyperlinks, and direct formatting. Saved picture lifecycles and
hyperlinks matched direct Rust bytes for comments and relocated footnotes and
endnotes. Reference runs and unrelated parts were preserved. The Rust 1.88
installed binary passed 145 MCP and parity tests plus ten subtests.

The style increment adds paged catalog readback and the seven native style
variants in ordinary previews, including missing catalog creation, conditional
table regions, and guarded reference migration. Saved previews matched
direct Rust bytes for mixed edits, catalog creation, clears, and retargeting.
The Rust 1.88 installed binary passed 148 MCP and parity tests plus ten
subtests.

The numbering increment pages abstract and concrete catalogs, exposes their
independent read scopes, and supports global definition and override edits
with direct body assignments in the ordinary batch. Relocated-catalog
lifecycle previews and first-part creation with a staged numbering style
matched direct Rust bytes. The Rust 1.88 installed binary passed 152 MCP and
parity tests plus ten subtests.

The physical-numbering increment pages direct paragraphs in shared
header/footer parts, note/comment entries, and direct body cells. Ordinary
previews can target these paragraphs alongside staged lists. Assignment and
cleanup batches matched direct Rust bytes, including a cell in a later table
after removing an earlier one. Continue with typed inline discovery in
header/footer and table-cell paragraphs, then reconcile remaining payload and
owner coverage against the compiled ledger.

Continue #72 in parallel: qualify typed inline discovery for physical
stories and cells. The first audit found mappings for all 18 batch slices and
all public `ImportedDocument` methods; it did not establish parity. Prioritize
resolved declaration fields, independently discoverable body and table
targets, empty relocated note owners, and relinking eligible story parts
after their last slot reference is removed. Then qualify full typed readback,
native diagnostics, and reports. Compare each increment with direct Rust
through the installed stdio client. Reconcile the ledger before declaring
parity; a transport mapping alone is not qualification.
The [parity closure gate](MCP-EDITOR-PARITY.md#delivery-slices) still
requires the integrated evidence on `main`.

The paired-range increment merged in [PR #81](https://github.com/ReinderVosDeWael/rocx/pull/81).
The controls, drawings, entry-inline, style and numbering increments merged in
[PR #87](https://github.com/ReinderVosDeWael/rocx/pull/87) after hosted checks.
The [#88](https://github.com/ReinderVosDeWael/rocx/pull/88) checkpoint merged
after hosted checks. It adds physical inline views, richer declaration
inputs, relinking unused story parts and selecting relocated empty note
owners. It also expands direct-Rust evidence for layout, styles, resources,
entry edits and the nine mixed-preview report arrays. On `11a3d2f`, 39 MCP
Rust tests and Clippy passed on Rust 1.88 and stable; 232 installed-client
and ledger tests plus ten subtests passed with schemas enabled. The strict
docs build checked 700 pages. A live OpenCode client retrieved a bold
header run via `inline-at` and saved a centered body paragraph; independent
`python-docx` readback verified both. Continue with logical slot isolation,
scoped diagnostics, guarded edit evidence, and symbol-by-symbol reconciliation.

The follow-up issues logical story slot anchors from `sections` without
reading story bodies, adds paragraph-only layout discovery, and uses the
independent default-header reader for run, image, splice and link targets.
Native diagnostics are retained for the scoped preview operations. Flat
field declarations carry deep native field trees without increasing JSON
parser depth; installed debug previews at depths 64, 200 and 248 matched
Rust and reopened using a bounded worker stack. Focused acceptance
exercises every modeled default/metadata
write and table property donor key, plus protected entry guards. The
coverage validator can group explicit symbol lists with shared evidence;
partial and unexplained symbols must still block #72 closure.
A live OpenCode client set a paragraph's outline level through the
paragraph-only view, and independent readback confirmed both original
section-type elements were retained.

Continue past [PR #89](https://github.com/ReinderVosDeWael/rocx/pull/89),
which merged after hosted checks. The GitHub issue state is not the
technical parity gate. The follow-up adds rich deep field caches,
format-only entry hyperlink children and direct shape/chart runs, structured
inspection diagnostics, point field readback, and a flat rich-table form for
native depths beyond the JSON parser limit. The installed table comparisons
matched native bytes at 83 body and 84 header table levels. Continue auditing
operation boundaries and qualifying declaration, style/numbering, typed
readback, lifecycle and report leaves. Do not claim full parity until the
strict ledger passes.

Integrated verification: 313 installed-client and ledger tests plus 23
subtests passed with OOXML validation. The 43 MCP and 19 bridge-enabled
core Rust tests and strict Clippy passed on Rust 1.88 and stable.
The compiled inventory still matches
all 1,908 symbols. Live OpenCode read the stored `" PAGE "` instruction at
its original inline position and saved a dirty-flag edit; the package
comparison found only `word/document.xml` changed. The strict closure
check remains red.
Follow-up fixtures matched direct Rust for adjacent floating-point chart
values, a deep field cache with hundreds of sibling fields, and a deep
table with wide spanning cells. Story discovery no longer depends on
unrelated section layout; link sources can include referenced parts even
when an unrelated story is malformed. Flat tables now qualify 48 levels
with 1,024 grid columns per level. Keep zero-column fragments rejected:
Word documents cellless rows as corrupt
([#91](https://github.com/ReinderVosDeWael/rocx/issues/91)).
Validate the column count recursively in the native fragment renderer, not
when resolving a property donor. Verify native and MCP rejection and compare
saved previews for a nested table whose nonempty grid pads an empty row.
Continue qualifying exact payload and helper equivalences,
keeping native restrictions and resolving wire mismatches before
promoting their ledger rows.

[Draft PR #90](https://github.com/ReinderVosDeWael/rocx/pull/90) carries
the transport and evidence changes. Keep it separate from the technical
closure decision; the strict ledger still has unresolved obligations.
Review fixes preserve specific legacy declaration errors and reject rendered
previews that would exceed the native XML read depth. The guard checks only
changed, potentially over-depth Word parts. The 83-level body and 84-level
header outputs still reopen and match native bytes; an 84-level body output
and an insertion into an already-deep cell reject before retaining a preview.
A live OpenCode call rejected the 84-level body edit, then saved and
reopened the 83-level retry using the same original paragraph anchor.
The compiled inventory also reaches standalone authoring and binding
helpers, such as deferred producers, raw note/range constructors, and
Python spelling helpers. Review those against the accepted editor API
individually. Do not extend the existing rejected-fragment scope decision
to unrelated symbols or change the strict gate to make closure pass.
The engineer approved retaining the documented flat transport budgets
and verifying parity within them. The [scope decision](https://github.com/ReinderVosDeWael/rocx/issues/72#issuecomment-7223110973)
records the exact standalone authoring, binding and runtime exclusions.
#72 remains closed. Reconcile each remaining editor-visible key against
fixture evidence and run the unchanged strict gate in hosted MCP CI.
The final diagnostic audit also checks native errors raised while
resolving rich declarations, before applying an edit. Preserve their
structured rule, path and detail without changing existing message text.
The unchanged strict checker passed: 1,824 covered, 84 explicitly
excluded, and no partial, planned or unverified symbols. PR #90
merged as `9089bc3`; the inventory and strict ledger passed against
the merged tree, and the hosted installed MCP jobs passed on `main`.

### Parallel MCP follow-ups

- [#86](https://github.com/ReinderVosDeWael/rocx/issues/86): implement
  literal search in direct body paragraphs, with bounded snippets, paged
  results, and installed-client coverage for sparse hits and split runs.
  The candidate passed 318 fresh installed-client and ledger tests plus
  23 subtests with OOXML validation; the strict parity ledger still passes.
- [#84](https://github.com/ReinderVosDeWael/rocx/issues/84): bring
  [PR #85](https://github.com/ReinderVosDeWael/rocx/pull/85) up to date
  with `main` and requalify its guarded in-place save. Preserve
  exclusive-create `save_copy` and reject stale or unsupported sources.

These are separate MCP features; neither reopens the parity milestone.

## 0.5.0 release

Release only after the bounded body search ([#86](https://github.com/ReinderVosDeWael/rocx/issues/86),
[PR #92](https://github.com/ReinderVosDeWael/rocx/pull/92)) and guarded in-place save
([#84](https://github.com/ReinderVosDeWael/rocx/issues/84),
[PR #85](https://github.com/ReinderVosDeWael/rocx/pull/85)) reach `main`.
Use the existing [release runbook](RELEASING.md): align Rust, Python
and npm versions, qualify the exact candidate locally and in an untagged
hosted preflight, verify registry publisher bindings, then push the tag.
The MCP executable remains installable from the tagged source.

## 0.4.0 release

Release Rust, Python and `rocx-docx` for npm from one validated commit.
[#3](https://github.com/ReinderVosDeWael/rocx/issues/3) and
[#48](https://github.com/ReinderVosDeWael/rocx/issues/48) are closed; MCP
([#52](https://github.com/ReinderVosDeWael/rocx/issues/52)) is not a release gate.
Before pushing `v0.4.0`, complete untagged hosted preflight, verify the registry
publisher setup tracked by #4, and confirm the npm first-release credential.
See [the release runbook](RELEASING.md).

[Untagged preflight](https://github.com/ReinderVosDeWael/rocx/actions/runs/45618855400)
passed crates.io OIDC, qualification and all artifact builds. #4 is closed.
The [v0.4.0 tag run](https://github.com/ReinderVosDeWael/rocx/actions/runs/45623224278)
published Rust and Python. npm misinterpreted its relative tarball path as a
Git repository. The [recovery run](https://github.com/ReinderVosDeWael/rocx/actions/runs/45629145225)
successfully staged the original tarball. The public npm registry now serves
`rocx-docx@0.4.0`; a clean install generated a DOCX, and the registry tarball
matched the original qualified artifact byte for byte (SHA-256
`1c7505c2dd5db0a7fe57e70088c86c95b99fda04dd3abd6b0970b777a2ca1551`).
The [#70](https://github.com/ReinderVosDeWael/rocx/issues/70) cleanup removes
the one-time workflow and runbook exception while retaining the corrected
tarball path and digest check for tag-triggered publication.

## Current milestone: implement the remaining editor capabilities

**#48 follow-up:** merge `26eb84e` into `b89afbc` without changing either
baseline's qualification record. The merged candidate carries the union of
both oracle inventories and `linkedMixed`: a reciprocal
style-owned level edit, inline formatting, removal of an earlier table, and
assignment to a cell addressed in the original snapshot. Keep #48 open
until this follow-up reaches `main` and hosted checks pass; #65 proceeds
independently and #3 stays closed.

**Merged candidate evidence:** 312 default-feature and 349 all-feature
all-target Rust tests, three doctests, Rust 1.88 and stable native/Wasm
Clippy, warning-free Rustdoc and the 698-page strict docs build passed. All
1,019 schema-required tests passed against the installed Python 3.12 wheel.
The full packed gates passed independently on Node 22.23.5 and 24.22.3,
each with Chromium 159 development and production. All 56 editor outputs
and 15 catalog packages matched native Rust byte for byte in each mode;
the installed Python catalog also matched all 15. Strict TypeScript,
offline Wasm/glue replay, schema/OPC, typed readback and installed-package
provenance passed.

`linkedMixed` matched native Rust, CLI, installed Python and all packed
consumers (36,700 bytes, SHA-256
`e77f8cb1512ecc4341c253982504194462b8c085d47c4a7639f1eeb5a41d70bc`).
Independent package checks retain the untouched payloads, including the opaque
header, preserve the numbering alias and concrete overrides, and verify the
new numbering/inline values. Tests separately reject a cell/table overlap,
deletion of the owning concrete instance, and stale anchors; a failed preview
does not affect retry and a failed CLI save does not create a destination.
The original `linkedNumbering` bytes are unchanged. The two historical
inventories are still represented; regenerated comment timestamps and the
extended style fixture account for editor byte differences against the
saved parents. Catalog comparisons use the merged declarations rather than
requiring expanded examples to reproduce an older catalog.

**Historical qualification of `b89afbc`:**
The owner closed #3 manually. [PR #65](https://github.com/ReinderVosDeWael/rocx/pull/65)
merged as `ecc0704`; the modeled resource follow-up merged as `edd24a2`.
The [acceptance map](EDITOR-ACCEPTANCE.md) records the combined operation
inventory and evidence without changing tracker state. Its typed catalog
checks now include the rich `.controls`, `.objects` and `.entry-text` results
in all three bindings. The mixed CLI/Python fixture adds a disjoint structural
replacement and rejects overlapping field/control replacements, a pending
paragraph revision replacement, and incompatible section boundary requests.

Local qualification includes 348 Rust tests and three doctests, Rust 1.88
Clippy, stable native/Wasm Clippy, 1,001 schema-required installed Python
tests, and a strict 683-page docs build. Full packed Node 22/24 and Chromium
159 development/production passed: 50 editor outputs and 15 catalog packages
matched Rust byte for byte, and installed Python also matched the catalog.
The 14 catalogs inherited from `1fda978` retained their exact bytes. Strict
TypeScript, offline source replay, schema/OPC and untouched-payload checks
passed separately from typed readback.

**Historical qualification of `26eb84e`:**
**#48 modeled acceptance on the combined editor:** the direct numbering
catalog reads full modeled levels and replacement levels, including nested
label/paragraph formatting and stored style links. Local levels can be edited
when the `styleLink` / style `numId` relationship is reciprocal; level-free
aliases are kept intact and their paragraph assignments are checked against
the owner. The CLI uses the same readback and accepts rich level declarations.
The authoring audit found no remaining declarative default fields; the
metadata Comments key now explicitly aliases the stored description.

Combined qualification includes `0ba9350` and its structural CLI merge
`c3ea09d`. The 345 Rust all-feature/all-target tests, three doctests, 991
schema-required installed Python 3.12 tests, native and Wasm Clippy, Rust 1.88,
strict installed TypeScript, offline Wasm/glue
replay and 667-page strict docs build passed. All 13 catalogs matched across
Rust, installed Python, packed Node 22/24/26 and Chromium 159 development and
production. All 38 editor oracles matched native Rust in the packed consumers
and passed schema/OPC and independent readback. For the same python-docx
linked-numbering fixture, the native oracle, CLI, installed Python and packed
Node and both browser modes emitted identical DOCX bytes. Tests separately
checked no-op preservation, stale anchors, conflicts, live references and
opaque or broken style links.

Closure criterion: require the combined fix and its cross-binding,
schema/OPC, and preservation qualification on `main`. Do not count
effective numbering, ownership migration, unsafe/dangling references,
protected or arbitrary nested editing targets, legacy numbering tabs,
independent theme fallbacks, or unmodeled default/metadata variants against
the supported direct model. See [modeled acceptance](EDITOR-RESOURCES.md#modeled-acceptance-boundary).
#3 is manually closed; this follow-up tracks #48 without reopening it.

The isolated integration takes the structural merge at `c3ea09d` and the
resource/style recovery at `2d5de8e`. It retains the earlier mixed oracles,
physical-table property no-op guards, and both CLI discovery modes. The new
fixture stages a numbering style and a footer list, applies a staged table
style in the physical footer, and edits a section margin and border while
preserving opaque attributes on the margin group and untouched border edge.
These are three original-snapshot scopes, not a combined cross-owner batch.
The combined verification passed 345 Rust all-feature/all-target tests, three
doctests, native/Wasm Clippy, Rust 1.88, and 77 focused schema-required tests
against the installed Python wheel. The CLI output matched the installed core
at every stage; independent XML/ZIP readback and live-reference rejection
verify that unchanged fields and physical-owner payloads survive.
Packed Node 22/24 and Chromium 159 in development and production matched
all 37 editor outputs and 13 catalogs.

The merge of `f269508` into `c1b6627` combines the resource/style and structural
CLI variants, including both inspection selectors in one request. Physical
table operations remain owner-scoped; body table replacements can use a style
staged alongside numbering at an original paragraph anchor. The mixed CLI
regression checks the installed Python byte oracle, preserves all unrelated
part payloads, and rejects live numbering deletion and cross-scope batching
without creating a destination. Table property no-ops retain the original
body or physical owner; destructive clears still reject annotated markup.

Qualification: 344 Rust all-feature tests, three doctests, native/Wasm Clippy,
Rust 1.88, 974 schema-required installed Python tests (including 46 focused
cases), an isolated wheel probe, and the 652-page strict docs build passed.
Packed Node 24 and
Chromium 159 in development and production matched all 33 editor outputs
and 13 catalogs, including schema/OPC and independent readback. The 32
previous editor outputs and all 13 catalogs remain byte-identical to
`c1b6627`; the physical-table fixture is the 33rd editor output.

The [#3 acceptance map](EDITOR-ACCEPTANCE.md) reconciles the original issue and
the operation contract against the `c1b6627` structural baseline. The Rust
showcase test, installed Python catalog tests and packed JavaScript consumers
now check typed values on every structural catalog artifact, independently of
schema/OPC, package preservation and exact ZIP parity. The divergent inline
cluster (`981d798`) is recorded separately; integrate and extend the typed
checks for the combined artifact set before claiming qualification. Remaining
operation and transport gaps are closure decisions, not implied passes.
On `c1b6627`, the Rust showcase and its Clippy check passed, as did 35
catalog tests against the installed Python 3.12 wheel. Packed Node 22/24
and Chromium 159 development/production passed typed readback; all 13
catalogs in each consumer matched the generated Rust catalog bytes.

The merge of `30ac174` into the qualified `7d5d08b` keeps the #48 resource
guards and the recovered layout, section, story and table APIs. Table removal
is deferred until original body coordinates have been used, while a no-op
legacy table layout patch still leaves the main part untouched. A new combined
oracle replaces and removes tables, consumes a newly staged table style, adds
a hyperlink relationship and custom property part, and numbers the paragraph
after the removed table. It first rejects removal of a still-used numbering
instance, then reuses the original anchors for a successful preview.

**Qualification of `c1b6627`:** 306 default-feature Rust tests, 343
all-features/all-targets tests, three doctests, native/Wasm Clippy, Rust 1.88,
and warning-free Rustdoc passed. The installed Python 3.12 wheel passed all
964 tests with schemas required, the isolated wheel probe, and the 649-page
strict docs build. All 13 catalog outputs matched Rust, installed Python and
packed Node 22/24 and Chromium 159 in both browser modes. All 32 editor
outputs matched Rust in the packed consumers; installed Python also matched
the new combined oracle. Strict installed TypeScript and offline Wasm/glue
replay passed. The 12 catalogs and 26 editor outputs from
`7d5d08b` are byte-identical to their qualified baselines.

The isolated branch now merges the qualified `7d5d08b` resource and structural
integration. The mixed CLI/installed-Python fixture uses a staged character
style and numbering definition, a picture, a field cache referring to a
same-batch bookmark, and a rich wrapper. It checks wrapper/numbering collisions
and retains a pending revision when a disjoint drawing and metadata change
are applied. A wrapper conflicts with same-block paragraph property edits;
an ordinary property patch cannot make a pending paragraph mark unreviewable.
Revision proposals and reviews remain separate requests. Final
style/numbering checks reject new live or opaque references. `ProcessContent`
guards now cover DrawingML properties and relationship-selected chart content.
See [the CLI contract](CLI.md) for the body rich-edit transport.

The combined source at `06ffc46` passed 344 Rust tests, three doctests,
Rust 1.88, native/Wasm Clippy, and 984 schema-required installed Python tests,
including 33 focused Python/CLI cases. Packed Node 22 and Chromium
development/production matched all 43 editor files and 14 catalogs against
Rust, with strict TypeScript, schema/OPC validation and offline archive
replay. Installed Python also matched all 14 catalogs. The same tarball in
Node 24 reproduced all 72 Node DOCX files and the editor reports.

The isolated inline integration starts at `ae0cefd` and merges `ec54da1`,
`f4c9ac6` and snapshots of the outstanding controls, fields and drawings work.
The `richControls` oracle combines rich wrappers, three drawing insertions,
a field flag, a paired bookmark, a run-format patch and paragraph insertion.
It rejects a wrapper crossing a staged bookmark and tracked formatting in that
bookmark after reopen. `fieldBatch` covers a cache spanning body paragraphs;
`formatOwners` covers linked runs in cells and physical header/footer parts.
Standalone gates passed: 342 Rust tests, three doctests, Rust 1.88, native/Wasm
Clippy and 928 schema-required tests from the installed Python 3.12 wheel.
Packed Node 22 and 24 and Chromium 159 development and production matched
all 42 editor packages and 13 catalogs byte for byte against Rust. Installed
Python also matched all 13 catalogs and regenerated the mixed control, field,
revision and rich-inline oracles. Separate checks passed for strict TypeScript,
schema/OPC, relationship ownership and untouched part payloads.

The preceding `ae0cefd` integration combined fields and paired ranges with
inlines, controls and revisions. Its `guardedWorkflow` oracle covers bookmark
boundaries, unique revision IDs, control-site eligibility before and after
review, and retrying a review after rejecting a colliding range. Separate guards
exercise move names and field caches containing controls or revisions.

**Qualification of `ae0cefd`:** 342 Rust all-target/all-feature tests, three
doctests, native and Wasm Clippy, Rust 1.88 and all 915 schema-required
installed Python tests passed. All 38 editor and 12 catalog packages
matched complete Rust ZIPs in packed Node 26 and Chromium. All 50 passed
schema/OPC checks; Node 22 and 24 also matched the 38 editor files. The
installed Python catalog matched all 12 files; the
independent Python editor checks verified the new combined workflow, revision
and field packages, retained part payloads and python-docx readback.

**#48 / style recovery atop `7d5d08b`:** recover the pending numbering work,
compound style changes from `e7c7696`, and the pending numbering-style
ownership regression in a separate worktree. The transaction stages abstract
and instance replacements before styles and payloads, and rechecks removals
against the finished package. Direct footer/header, ordinary note/comment
and physical table-cell paragraphs can take numbering references. The CLI
resolves those addresses against the digest-bound source and exposes abstract
and instance replacement, level edits, relinking and explicit style retargeting.
Equivalent level payloads and compatible default/metadata scalar lexemes
remain untouched.

Qualification: 341 Rust all-feature/all-target tests, three doctests, and
974 schema-required tests against the installed Python 3.12 wheel passed.
Rust 1.88, native/Wasm Clippy, strict installed TypeScript, offline Wasm/glue
replay and the 632-page strict docs build passed. All 12 catalogs matched
exactly across Rust, installed Python, packed Node 22/24/26 and Chromium 159
development/production. All 29 editor outputs matched Rust in those packed
consumers and passed schema/OPC checks. An independent footer/cell fixture
matched Rust CLI, installed Python and packed Node byte for byte, including
no-op, stale-anchor, duplicate, live-reference and opaque-markup probes.

At that recovery checkpoint the direct readers did not reconstruct full
abstract/override level bodies or expose their abstract style links. Edits
were not yet able to change levels of style-linked abstracts or safely relink
across them. Dropping level addresses of surviving instances and editing
nested or protected paragraph targets remained unsupported.
Unmodeled defaults, extended metadata and non-string/non-boolean custom
variants are retained but not editable; the CLI still uses declaration
shorthands. Style retargeting is restricted to provable, same-kind stored IDs;
unknown references and lexical alias collisions remain conservative blockers.

Primary integration ([#65](https://github.com/ReinderVosDeWael/rocx/pull/65)):
the point, section, formatting, story and lifecycle work from `a30c516` is
combined with `ea1c023` and the preservation guards from `ee4f8f5`. The merge
keeps both sets of catalog and editor outputs, and extends the JSON CLI to
defaults, numbering and direct style fields and regions. The resource/style
CLI batch matches the installed Python API byte for byte and rejects stale or
invalid edits without creating a destination. Concrete numbering and
numbering-style edits share the abstract numbering guard for XML integers and
case-insensitive resource media types.

**Local qualification of `7d5d08b`:** 303 default-feature Rust tests, 340
all-features/all-targets tests and three doctests passed, with formatting,
native/Wasm Clippy, Rust 1.88 and warning-free Rustdoc. The installed Python
3.12 wheel passed all 959 tests with schemas required, including the CLI and
preservation cases. The isolated wheel probe and the 628-page strict docs
build passed. All 12 catalog DOCX files
matched exactly in Rust, installed Python 3.12, packed Node 22/24/26 and
Chromium 159 development/production. All 26 editor outputs matched Rust in
those JavaScript consumers; the mixed resource oracle and three other editor
outputs also matched installed Python. Schema/OPC validation, independent
readback and untouched-payload checks passed, as did strict installed
TypeScript and offline Wasm/glue replay from the packed source archive.
The stale table inspection expectation on the hosted PR head is corrected
and passes locally on Node 22 and 24 with Chromium. Hosted checks must rerun
on the updated PR head. The remaining editor and transport limits are recorded
in the acceptance map. This checkpoint preceded the manual closure of #3.

**#3 preservation review of `fe5e5df`:** the editor now rejects matched MCE
`ProcessContent` wrappers before treating a property as absent or a bookmark
as closed. Regression fixtures cover body and entry stories, table layout,
numbering, decimal bookmark identity, XML integer lexical forms, mixed-case
resource media types, and byte preservation for no-op layout edits. Thirteen
cases failed on `fe5e5df`; all 16 pass with the fixes, including controls for
unrelated opaque nodes and string-valued permission IDs.

**#47/#48 integration:** defaults, metadata, numbering and style editing share
one transaction. Allocate absent resource parts without adopting orphan parts,
resolve new numbering-style links against staged instances, reject duplicate
alias edits, and recheck removals against the finished package. Exercise both
a mixed consumer oracle and an independent fixture that creates all six parts.
Combined verification: 63 focused Rust and 96 installed Python tests passed;
strict TypeScript and native/Wasm Clippy passed. All 24 editor outputs matched
between Rust, packed Node 26 and Chromium 159; installed Python also matched
the mixed oracle. All 11 catalog packages matched across Rust, Python and Node
and passed schema/OPC validation and independent readback.

#48 defaults increment: direct run/paragraph defaults and document-wide
settings now support independent inspection and set/clear. All eleven catalogs
matched in Rust, installed Python 3.12 and packed Node 26 and passed schema/OPC
and independent readback. All 23 packed Node editor outputs matched Rust;
the mixed tab-stop edit also matched installed Python. Focused tests covered
relocated settings, explicit false, annotation guards and stale-anchor retry.

**#3 section, story, and table recovery on `a30c516`:** split a snapshot-anchored
section at an original body gap or merge it into its successor. Keep effective
story slots and unrelated package payloads, including on table-first and empty
final sections. The recovered Rust, Python and JavaScript APIs also patch
direct paragraph/section layout, create/link/remove explicit story references,
splice header/footer blocks, and edit modeled table/row/cell properties and
whole nodes. The JSON CLI now transports these operations and the nested and
physical-story table operations from `fc1cad0`. Layout can batch paragraph
and section fields; story and physical table operations keep their core
scopes instead of composing multiple ordinary transactions.

Recovery qualification: Rust all-features/all-targets and doctests, native and
Wasm Clippy, Rust 1.88, and 924 schema-required tests against the installed
Python 3.12 wheel passed. All 13 catalogs matched Rust, Python, packed Node
22/24 and Chromium (development and production). All 30 editor outputs matched
the Rust oracle in the packed consumers. Installed Python independently matched
layout, split/merge, shared story and table output bytes, with separate
anchor, error, schema/OPC and untouched-payload checks.

Follow-up integrated `29be239` and `fc1cad0`: 343 Rust tests, native/Wasm
Clippy, Rust 1.88, and 35 focused installed-wheel tests passed. Mixed ordinary
CLI edits, direct layout, story references/splices and physical-table batches
matched their installed core output byte for byte. Fixtures check stale digests,
overlap and owner rejection, no-op package payloads, and relationships
allocated only to the edited footer. Packed Node 22/24 and Chromium
development/production matched all 31 editor outputs and 13 catalog artifacts.

#48 metadata worktree: core scalars and timestamps, company/manager, and named
string/boolean custom-property edits passed standalone qualification: 55 Rust
editor/showcase tests, nine installed-wheel resource tests, native Clippy and
strict TypeScript declarations. All eleven catalog outputs matched byte for
byte across Rust, Python 3.12 and packed Node 26. The mixed resource output
passed independent readback and schema/OPC checks (20 covered parts).
See [the package metadata contract](EDITOR-RESOURCES.md#package-metadata).

Controls follow-up (#3), based on `b0a28b0`: the two new editor outputs cover
standalone wrap, full definition replacement, unwrap and value-addressed
drop-down changes. Independent python-docx/XML checks verify placement,
retained formatting and unchanged part payloads. All twelve catalog files
matched across Rust, installed Python and packed Node. The two editor outputs
also matched Chromium; both and the new catalog sample passed schema/OPC checks.

#3 revision follow-up: add direct bold-only `w:rPrChange` proposals, typed
run-property metadata and accept/reject on the reopened run anchor. Check
the three preview outputs across bindings against independent Word-package
readback; see [revision contexts](REVISIONS.md#propose-a-formatting-change).
The proposal and both reviewed documents matched exactly in Rust, installed
Python 3.12 and packed Node 26; all three passed schema/OPC validation.
The block-context follow-up marks a plain paragraph's terminator and text
together, exposes mark metadata, and accepts/rejects the pair only next to a
safe following paragraph. Six paragraph outputs (insert, delete, both reviews
for each) matched complete Rust/Python/packed Node bytes and passed schema,
OPC, python-docx and untouched-payload checks.
The 56 Rust imported-editor tests, 15 focused Python tests, native/Wasm
Clippy and strict installed TypeScript passed. All eleven catalog artifacts
matched across Rust, installed Python and packed Node.

Fields/links/ranges slice (#3): direct body field insertion, instruction/flag
patches, whole-field replacement/removal, hyperlink targets/properties, and
cross-paragraph bookmark/comment pairs are implemented on the topic branch.
`fieldsRanges.docx` matched in Rust, installed Python and packed Node; the
package passed schema/OPC validation and independent python-docx readback.
That first result predated mixed field/range batches and balanced
cross-paragraph complex-field cache edits. Non-body range endpoints and
opaque caches remain outside the implementation.
See [fields](FIELDS.md#editing-an-imported-field-or-link) and
[ranges](RANGES.md#imported-body-ranges).
Numbering follow-up (#48): add abstract levels and concrete instances, set or
clear concrete starts/replacement levels and anchored body paragraph references,
and guard removals against live or uninspectable references in the final package.
Standalone verification: 55 Rust editor tests, 74 installed Python tests, strict
TypeScript and packed Node 26 passed. The independent numbering fixture matched
in Rust, Python and Node; all 24 editor outputs matched Rust/Node, and all 11
catalog outputs matched across the three bindings. The mixed catalog passed
schema/OPC checks and independent numbering readback.

The direct layout API addresses each inspected section independently of its
first block, including empty implicit finals. The [layout contract](EDITOR-PARITY.md#direct-paragraph-and-section-layout)
lists fields, units, clear semantics and unsupported imported forms.

The recovered numbering increment allocates missing parts beside the main
document, replaces supported levels and relinks instances without breaking
consumer level addresses, and edits direct story paragraphs through their
original physical owner.

The standalone #3 style increment adds attribute-level formatting and tab edits,
collision-safe creation of an absent styles relationship, and explicit guarded
style-reference migration. The three style oracles matched complete Rust,
installed Python, packed Node 26 and Chromium 159 output and passed schema/OPC
validation. All eleven catalog files matched Rust/Python/Node. The installed
consumer suite compared 25 editor outputs. Exercise style ownership with the
#48 instance/override editor (`c1a8fac`) in a combined checkout.

The ten topic branches start from `fad29a9` and were first combined in
[#63](https://github.com/ReinderVosDeWael/rocx/pull/63). The
[editor inventory](EDITOR-PARITY.md) describes the available calls
and distinguishes them from the broader [operation goals](EDITOR-PARITY.md#operation-contract).

| Ticket | Supported in the candidate | Still outside the implementation |
| --- | --- | --- |
| #42 Text ranges | Replace/delete nonempty scalar ranges or insert text at an original scalar position in a plain direct body paragraph. | Cross-paragraph offsets, mixed/opaque paragraphs and other stories. |
| #43 Blocks | Replace/remove direct body paragraphs and replace supported section contents. Split or merge anchored direct sections. Inspect and patch direct paragraph styles/headings, alignment, tabs, indents, spacing/line height and flags; section geometry, margins, equal columns, grid, page/line numbering, single borders, alignment, flags and break type. | Story/nested paragraph layout; layout in mixed ordinary batches; richer imported spacing/indents, unequal columns, art/theme borders and unmodeled numbering formats. Paragraph numbering references are a separate slice. |
| #44 Inlines | Insert/replace supported direct body inlines. Inspect and patch direct formatting on runs, including hyperlink children, in body paragraphs, physical body cells, effective header/footer parts and ordinary note/comment entries. | Nested tables, control/revision targets, themed or split Latin font selections and destructive edits over unrecognized properties. |
| #45 Tables | Inspect and patch direct properties, insert/remove physical rows/cells and logical columns, and replace cell content in body, nested and physical story tables. Replace guarded table/row/cell nodes or remove eligible whole tables in the direct body. | Splitting protected merges, unsafe destructive changes, whole-node replacement/removal outside direct-body scope and cross-owner batches. |
| #46 Stories | Shared/local images and guarded block splices in all six header/footer slots; create/link/remove explicit story references; direct story text, ordinary entry inlines and simple paragraph edits; note reference create/attach/detach/delete/retarget/renumber; base comment author/date/initials. | Deleting OPC story parts, custom note marks, shared or nested note reference edits, destructive rich block edits, modern comment metadata, reserved entries and local text forks. |
| #47 Styles | Inspect direct properties, regions and base/next/linked IDs; add all four kinds and create an absent catalog; patch direct formatting attributes and tabs, set/clear all 13 conditional wrappers, and migrate provable typed ID references. | Rewriting field instructions or opaque users, arbitrary unmodeled XML edits, and migrating linked numbering styles. |
| #48 Resources | Modeled defaults and metadata; typed direct numbering catalogs and guarded abstract/instance/override edits, reciprocal style-owned levels and direct body/cell/story paragraph numbering. | Effective numbering, ownership migration, unsafe level loss, protected or arbitrary nested targets, and unmodeled defaults or metadata. |
| #49 Revisions and #3 follow-up | Track insertion, replacement, deletion and paired moves of simple direct body runs; track direct bold and simple whole-paragraph insert/delete; review eligible changes. | Mixed ordinary/revision transactions, other property changes, block moves and rich or nested revisions. |
| #50 Controls | Inspect physical story owners; wrap/unwrap compatible main-story siblings in block/inline/row/cell contexts; replace supported rich block or inline content; edit approved metadata, text and choice lists. | Nested and bound edits, other specialized types, and mutation outside the main story. |
| #51 JSON CLI / #3 follow-up | Digest-bound transport for the `b0a28b0` batch families, story images/text, revision operations (including paragraph marks and bold), rich inline/field/range/control/drawing edits, point insertions, block flags, direct layout, section lifecycle, story references/splices, direct and physical table edits, metadata, defaults, concrete numbering and style fields/regions. Preview identifies exact output bytes; save-copy exclusively creates. | Declarations are a subset of authoring; physical-owner rich formatting and entry/note lifecycle are not yet exposed over the CLI. See [CLI contract](CLI.md). |
| #52 MCP | Separate workspace crate under qualification. See the [active milestone](#active-interface-milestone-local-mcp-server-52). | Remote access, cross-session persistence and edit families beyond the initial seven. |

**#3 table follow-up (before section/story/table recovery):** direct-body table layout can be inspected, set or
cleared; grid column widths, physical cell spans and vertical merge markers
are inspectable in all three bindings. The recovery increment covers independent
direct style, alignment, look flags, border sides, grid widths, row flags and
height, cell margins, direction, shading and merge fields. Table/row/cell
replacement and whole-table removal refuse destructive edits over opaque
markup. The physical-owner follow-up discovers nested body/header/footer and
ordinary note/comment tables; edit properties, rows/cells/columns and guarded
cell contents with owner-local relationship allocation. Whole physical table
replacement/deletion outside direct body scope, controlled rows/cells and
local story forks remain open.
Both structural edit artifacts and all eleven catalogs matched across Rust,
installed Python 3.12 and packed Node 26. All 24 Node editor outputs matched
the native reference; the table fixture and both outputs passed schema/OPC
validation. Tests cover physical-coordinate conflicts, merged intervals,
unsupported clears, preserved extension attributes and untouched part payloads.
The complete isolated `check-packed.sh` on `c54e6dd` passed with Node 22.23.5
and Chromium 159 dev/production, including the independent 2880-twip, span-2
inspection fixture and exact offline replay ([#3 evidence](https://github.com/ReinderVosDeWael/rocx/issues/3#issuecomment-7145848269)).

**Combined qualification on `6f11a6a`:** Rust all-features/all-targets and
doctests, native/Wasm Clippy, Rust 1.88, 894 schema-required Python tests and
the 592-page strict docs build passed locally. Packed Node 22/24 and Chromium
development/production passed all eleven catalog and 23 editor comparisons,
schema/OPC validation, independent readback and offline package replay.
The mixed edit was byte-identical in Rust, Python and all three JavaScript
consumers. Regressions cover crossing a bookmark inside math, live style
aliases, protected move and bound-control template edits, proofing ranges
across cells, and sharing a staged style catalog across operations.
Keep #48 open for the remaining resource inventory; #52 is separate.

The standalone #3 block-property slice from `b0a28b0` passed 55 Rust and 57
installed-Python editor tests, native/Wasm Clippy, strict TypeScript, packed
Node inspection and 23 native/Node editor byte comparisons. All eleven catalog
files matched across Rust, Python 3.12 and Node 26. The mixed flag/break-type
batch matched all three bindings, independent python-docx and XML/ZIP readback,
and Transitional schema/OPC validation (11 schema-covered parts).

Standalone #3 CLI follow-up on `b0a28b0`: three Rust process tests, eight
schema-required Python process tests and native binary Clippy passed. A
nine-operation batch matched the installed Python API byte for byte. Separate
fixtures cover all seven structural table operations, revision review, footer
images, physical story/entry text, declaration resolution, digest replay,
exclusive saves and rejected batches. The transport contract is in [CLI.md](CLI.md).

The structural integration extends the CLI to paragraph and section flags,
section break types, table layout, scalar point insertions, core subject and
package metadata in the same digest-bound batch. Named metadata readback and
mixed-batch byte parity are covered by the CLI process tests.
With `fe5e5df` integrated, 59 Rust editor/CLI tests and 92 schema-enabled
Python tests passed. All 11 catalog files matched across Rust, Python and
packed Node; 25 Node editor outputs matched Rust and passed independent readback.

The #48 integration combines core subject and the package metadata work.
Numbering and document defaults remain separate workstreams; #3 closure
requires reconciling the individual slices against the editor inventory and
qualifying their combined behavior.

On merge `fe5e5df`, all 11 catalog DOCX files matched across Rust, installed
Python 3.12 and packed Node 26. The run-text output combines core subject,
creator, extended manager, a boolean custom property and body point insertion;
independent readback and schema/OPC validation passed. All 25 packed Node
editor outputs matched the Rust oracle. The Wasm adapter built and the strict
TypeScript editor consumer compiled. All 338 Rust all-features/all-targets
tests and three doctests passed. The installed Python 3.12 wheel passed
all 907 tests with required schemas. All eleven catalogs also passed
schema/OPC validation.

The #42 follow-up adds `TextInsertion` alongside nonempty `TextRangeEdit`.
The python-docx fixture exercises run-boundary formatting, paragraph end and a
runless paragraph; its complete output matched Rust, installed Python, packed
Node and Chromium and passed schema/OPC checks. All eleven catalog outputs
matched across Rust, Python and Node.

The direct run-toggle follow-up to #3 adds four imported formatting values and
an opaque-formatting indicator. On its standalone branch, 54 Rust and 57
installed Python editor tests passed. The four-toggle DOCX matched across Rust,
Python 3.12, and packed Node 26, with schema/OPC, python-docx, and unchanged-part
checks. All eleven catalogs also matched across these consumers. Browser and
combined-branch qualification remain separate.

The next #3 inline slice reuses the authoring `RunFormat` encoder, with a
shared direct-property decoder and attribute-level patches. It adds character
styles, fonts, sizes, underlines, colors, script positioning, script flags and
language hints, and permits disjoint edits on one run. The rich fixture matched
complete DOCX bytes in Rust, installed Python 3.12, packed Node 26 and Chromium
159, passed schema/OPC validation, and retained unrelated attributes and part
payloads. All 24 editor outputs matched Rust in Node and Chromium; all 11
catalogs matched across Rust, Python and Node. Native/Wasm Clippy, strict
TypeScript, 54 Rust and 58 Python editor tests passed on the standalone branch.

After integrating `8c18d1b`, physical-owner run formatting passed 54 Rust and
84 Python editor/note tests, strict TypeScript and native/Wasm Clippy. Node 26
and Chromium 159 matched all 25 Rust editor outputs. The rich linked drawing
fixture matched Python too, retained the original content and relationships,
and passed schema/OPC checks. All eleven catalogs matched Rust/Python/Node,
including the formatted hyperlink in each ordinary note/comment owner.
**Style follow-up (#3, based on `b0a28b0`):** the seven-edit style fixture
matches full Rust, installed Python 3.12, packed Node 26 and Chromium 159
bytes. Independent readback checks the next-style reference, conditional cell
format, resulting style order, reciprocal numbering link, unchanged levels
and untouched part payloads. Schema/OPC validation passed. All 11 catalog
files matched across Rust, Python and Node. The 60 focused Rust and 74
Python tests passed, including clear/readback for every physical table region,
opaque-leaf protection and a style/numbering/content transaction. Strict
TypeScript and native Clippy passed. See the [style edit contract](EDITOR-PARITY.md#imported-style-edits)
for supported scalar fields and whole-region semantics.

The follow-on layout slice from `7f19e30` passed 56 Rust and 59
installed-Python editor tests, native and Wasm Clippy, and strict TypeScript.
Packed Node 26 and Chromium 159 matched all 24 Rust editor outputs; the
12-field layout batch also matched installed Python. Its independent table-first
and empty-final fixture and output passed schema/OPC validation (10 covered
parts each). All eleven catalogs matched across the three language bindings.

## Selected standalone topic results (before ten-way integration)

**#3 entry inline follow-up (from `b0a28b0`):** the eleven catalog files
matched byte-for-byte across Rust, installed Python 3.12 and packed Node 26.
The edited footnote, endnote and comment each own their added hyperlink;
schema/OPC validation passed for 20 covered parts. Independent python-docx
comment readback and package comparison verify preserved body references.

The follow-up to `8c18d1b` adds a twelfth cross-binding `.entry-edits.docx`
sample. The stories slice owns ordinary note reference/definition lifecycle
and content and metadata inside existing comments. The fields/ranges slice
owns paired bookmark/comment markers, main-story comment references and
associated comment-definition lifecycle ([coordination record](https://github.com/ReinderVosDeWael/rocx/issues/3#issuecomment-7145560023)).

For the individual verification records, read `docs/PLAN.md` at the topic
tips: ranges `6baa54d`, blocks `f4d5a58`, inlines `069f5c6`, tables `ae725f9`,
stories `07bb554`, styles `8e47b52`, resources `dc5c832`, revisions `cba0e66`,
controls `7ac2012`, CLI `9c2a4aa`. For example, the stories branch compared
eleven catalog artifacts across Rust, installed Python and packed Node, and
the CLI branch compared two seven-kind batches with Python. Neither run
exercised the ten-way transaction.

Style editing slice (#3): paragraph/character/table additions, direct bold and
italic patches, and guarded replacement/removal of simple unused custom styles
are implemented on the topic branch. The four-operation independent fixture
matched complete Rust, installed Python 3.12 and packed Node 24 output, passed
schema/OPC validation, and preserved every other part payload. Focused Rust
and Python tests cover rejection and transaction reuse. Numbering-style editing,
broader property patching and umbrella qualification remain open.

Next resources increment (#3): inspect and set/clear direct core title, default
paragraph alignment and shared abstract numbering level starts in mixed batches.
Keep IDs, instance overrides, paragraph references, and unrelated package
payloads intact. Scope and unsupported cases: [resource edit contract](EDITOR-RESOURCES.md).
Standalone verification: 44 Rust and 35 Python focused tests, Clippy, strict
TypeScript consumer check, independent python-docx readback, and exact parity
of nine catalog files across native Rust, Python 3.12 and packed Node 26.
The mixed resource output passed schema/OPC checks (20 schema-covered parts).

**Next revisions slice (#3):** qualify opt-in tracked insert-after, replace,
delete and paired moves of simple direct body text runs, plus anchored review
of existing wrappers. Keep the original editor's ordinary-text projections and
snapshot contract. Four focused package oracles cover tracked replacement,
reviewed insertion, paired move and accepted move. Mixed revision/ordinary
batches, property changes and rich/nested revision editing are outside this slice.
Focused verification passed: Rust editor/revision/showcase tests, native/Wasm
Clippy, 58 Python tests with required schemas, and packed Node 24/Chromium
editor tests. The four new DOCX outputs matched across Rust, installed Python,
Node and Chromium, with independent readback, untouched-part and schema/OPC
checks. All nine catalog artifacts matched across Rust, Python and Node.

## Previous milestone: qualify the #41 editor

Nine slices based on `aefcec8` are integrated in [#41](https://github.com/ReinderVosDeWael/rocx/pull/41).
Use the [editor inventory](EDITOR-PARITY.md) for the supported targets and the
[CLI contract](CLI.md) for its digest-bound mixed-edit workflow.

| Slice | Scope in this candidate |
| --- | --- |
| Addressing | Snapshot lifetime, physical aliases, duplicate targets and range guards. |
| Paragraphs and inlines | Insert a resolved paragraph after a direct body paragraph; replace text in, or conservatively remove, a supported direct body run. |
| Tables | Patch vertical alignment using a direct body table anchor and physical row/cell indices. |
| Stories | Append an inline image to a default or first-page header with explicit shared or section-local intent. |
| Resources | Inspect relationship-selected style identities, kinds, names and base references. |
| Controls and revisions | Inspect direct body control metadata and inline insertion/deletion wrappers; neither is editable. |
| CLI | Digest-bound alignment preview and save-copy. The later #51 topic adds the other six edit kinds. |

**Combined verification passed locally on `6b34ff0`.** All Rust targets, three
doctests, native/Wasm Clippy, the Rust 1.88 check, 822 schema-required Python
tests, the isolated wheel check and the strict 552-page docs build passed.
Packed Node 22 and 24, with Chromium development and production builds, passed
offline package replay, schema/OPC checks and exact byte comparisons for all
nine catalog outputs. A mixed paragraph insertion, cell patch and run removal
produced identical DOCX bytes in Rust, Python, Node and both browser builds.
Readback verified target placement and unchanged part payloads; a conflicting
batch was rejected and the original anchors remained usable. Earlier branch
results below describe their own checkpoints. #3 and release preflight were
open at this checkpoint.

Standalone evidence is available at the topic tips: addressing `b03a230`,
CLI `c8bbaff`, controls `bdd2da5`, inlines `ce92fed`, paragraphs `21954ab`,
resources `44d0f23`, revisions `ea3f9d9`, stories `4e3eb4b`, tables
`d25b1bb`. For example, controls and resources recorded 813 and 814 Python
tests respectively; revisions recorded 756 passes and a separate required-schema
run for the other 57. Their packed-consumer runs exercised different artifacts.

The [engine audit](ENGINE-AUDIT.md) records four correctness and preservation
defects (#10–#13). Each failed its regression before the fix and passed
afterward in Rust and Python. The integrated Rust suite, three doctests, Clippy,
767 schema-required Python tests, and exact Rust/Python DOCX byte parity passed.
The fixes are on the default branch and the four issues are closed.
Use the audit's format-preserving report edit as a migration acceptance case
for tasks 4–6.

The separate Verification formatting fix and opt-in prek hook reached `main`
in PR #14. GitHub Actions checks formatting independently of local hook setup.

The Rust, Python, Wasm probe, and GitHub Actions dependencies were refreshed.
The Rust 1.88 check, Rust suite, three doctests, Clippy, Wasm target check,
767 schema-required Python tests, strict docs build, and exact DOCX byte parity
passed locally. See the [dependency audit](DEPENDENCY-AUDIT.md) for alert status.

## Current GitHub issue sweep

### Standalone addressing branch (#3)

The addressing inventory now states snapshot lifetime, physical story aliases,
duplicate-edit rejection and range limitations. Focused Rust and Python imported
editor tests passed locally. The installed JavaScript test adds corresponding
identity, alias and reopen checks. Full packed qualification passed on Node
22.23.5 and 24.22.3 and Chromium 159 development and production, including
offline provenance replay, exact DOCX parity, schema and OPC checks, and
independent readback and untouched-part checks.

### Editor checkpoint (#3, PR #31)

The hosted Rust showcase test left the seventh catalog output (`run-text.docx`)
in its temporary directory. It now reopens that output and removes it alongside
the header outputs. The packed JavaScript checks now build the native editor
oracle as a Cargo example instead of guessing where rustc can find its
dependencies. Locally the showcase test passed, python-docx reopened all seven
native oracle outputs, and the no-op preserved every ZIP part payload. Require
the hosted Rust and packed Node/Chromium checks before integrating this slice.

### Repository evaluation follow-ups

Three independent probes on `19590c9` reproduced defects despite 261 passing
Rust all-targets tests and 28 passing focused Python tests:

- [#25](https://github.com/ReinderVosDeWael/rocx/issues/25): ordinary template
  replacement can match across a visible nonbreaking hyphen.
- [#26](https://github.com/ReinderVosDeWael/rocx/issues/26): an automatic nested
  table inside a fixed-width inserted table can receive a zero-width grid.
- [#27](https://github.com/ReinderVosDeWael/rocx/issues/27): saving to a Python
  stream that accepts a partial write can report success with an incomplete DOCX.

The architecture follow-up tracked preview memory in
[#28](https://github.com/ReinderVosDeWael/rocx/issues/28): retaining three
alignment previews of a document with a 12 MiB image added about 39 MiB RSS
before encoding. For task 5, consider one internal transaction for body and
header edits; the [mixed-batch acceptance case](https://github.com/ReinderVosDeWael/rocx/issues/3#issuecomment-7109658618)
is recorded under #3.

Six isolated development worktrees established these baselines before changes:

| Slice | Baseline evidence | Implemented behavior |
| --- | --- | --- |
| #25 | Replacing `ABCD` changed `AB` + nonbreaking hyphen + `CD` to `X-`. | A shared run-child classifier prevents matching across opaque content. The all-features fixture identified a zero-width comment reference that must stay transparent to matching; its readback and markup are preserved. |
| #26 | Two nested grid widths were `0, 0` instead of `900, 900` in an inserted table; authored spanning cells also used the wrong width. | The shared codec passes the spanned grid width to child blocks. Fragment rendering no longer constructs a synthetic whole document. |
| #27 | `save()` returned after a stream accepted just 97 bytes. | Short writes continue until complete; stalled or invalid counts raise an I/O error. |
| #28 | Separate previews allocated distinct copies of the same unchanged media. | Shared immutable part bytes reduced median peak RSS for 12 retained previews from 268,016 to 54,200 KiB in the developer's probe. |
| #3 | Separate body and header previews succeeded; the combined call failed. | One transaction supports body edits and shared or local header images, checks aliases and conflicts, and rejects the whole batch on failure. |
| #21 | A temporary declaration-only field passed the old packed tests but the installed Wasm rejected it. | The packed consumer requires every declared field and variant in a typed fixture and exercises runtime validation. |

Integrated verification on `9cc432b`: 304 Rust all-features/all-targets tests,
three doctests, 806 schema-required Python tests, formatting, native/Wasm Clippy,
Rust 1.88, and the strict 524-page docs build passed. All six Rust/Python
catalog pairs matched byte for byte. Node 22 and 24 packed consumers passed
the declaration checks, both Chromium modes, and five-way exact DOCX byte
parity with schema and OPC validation. Issues #3 and #21 retain broader work.

### JavaScript parity review follow-up

The adapter now retries after Wasm initialization failure (#24), rejects
malformed UTF-16 rather than replacing it (#20), and accepts valid
`Uint8Array` views from other JavaScript realms (#23). The adapter reports
JavaScript declaration paths; core failures expose stable rule codes when
available (#22). Regressions failed against the previous adapter and passed
with the fixes. Packed consumer verification passed locally on Node 22/24,
including both Chromium modes, exact Rust/Python/JavaScript DOCX byte parity,
and schema/OPC validation. The Rust all-targets suite, doctests, Wasm Clippy,
791 schema-required Python tests, exact catalog byte parity, and strict
523-page docs build also passed.
Track broader authoring parity in #21; keep editor parity separate.

### Full JavaScript binding workstream

**Authoring experience (#29):** the JavaScript `declarative` namespace exposes
28 named factories matching Rust/Python components. The quickstart, report,
and catalog use them; both prior record forms remain supported. The same
tarball passed strict NodeNext/bundler type checks and Node 22/24 with
Chromium development and production. The installed quickstart, report, and
all six catalog outputs matched their native Rust/Python counterparts byte
for byte. The quickstart also passed independent readback and schema/OPC checks.

Use the [Rust-source parity contract](JAVASCRIPT-PARITY.md) for authoring,
resolution, template and implemented editor capabilities. This workstream
includes the implemented Rust editor surface, not the future editor
checkpoint below. The inventory maps Rust requirements to JavaScript APIs
and evidence; focused cases are not proof of full parity.

**B0/B1 checkpoint:** The shared boundary preserves the legacy
`generateDocx({ blocks }, options)` form and adds `DocumentProgram`,
resolution and reusable snapshots, template rendering and package plans,
Node file helpers, and typed imported inspection (E01–E03). The
[focused evidence map](JAVASCRIPT-PARITY.md#implementation-and-focused-evidence)
links installed declarations and individual fixtures. Node image reads carry
the basename with the bytes; Rust adds `ImageData::NamedBytes`, which
downstream exhaustive `ImageData` matches must handle. Separate concurrent
root resolution passes can still hang on a split property cycle; one-pass
cycle checks do not address this baseline limitation.

**B2 implemented in this worktree, not released:** The installed package
exposes anchored alignment, table-insertion and default-header image
previews (E04–E06). Local packed runs on Node 22.23.5 and 24.22.3 and in
Chromium 159.0.8154.6 (Vite development and production) matched Rust
on all six catalog DOCX files. Typed preview reports, invalid inputs,
independent readback and untouched payloads were checked separately.
The [evidence and review notes](JAVASCRIPT-PARITY.md#qualification-and-independent-review)
record the final same-tarball matrix.

On the standalone tables branch, direct physical-cell vertical-alignment edits were staged
alongside other preview operations. It validates explicit grids and vertical
merge chains, rejects unsupported structures, and preserves unrelated cell
properties. The three catalogs exercise the same patch on their inserted table.
Packed Node 22.23.5 and 24.22.3 and Chromium 159 development and production
consumers passed, including clean offline provenance replay. All seven catalog
artifacts matched Rust and Python byte for byte. The cell-edit oracle matched
the installed consumers exactly and passed 11-part schema and OPC validation;
the edited catalog passed 20-part schema and OPC validation. Independent
readback and untouched-part checks also passed.

Workstream acceptance criteria:

1. Inventory the Rust surface. Map each public authoring, resolution, template, and editor capability to a JavaScript API and a test. Use Rust source as the baseline; the all-features example alone is not proof of completeness.
2. Verify behavior from the installed package. Exercise Node 22/24 and Chromium. Require exact DOCX bytes against Rust and Python for equivalent deterministic fixtures, including every catalog artifact. Check typed inspection results, edit previews, invalid inputs, and preservation of untouched parts separately; matching final bytes does not prove those behaviors.
3. Run independent review. Have the reviewer check every inventory row against Rust and its test evidence. Fix validated findings and repeat review. Report any unverified capability as a gap, not a pass.

The integrated #21 checkpoint retained the expanded legacy declarations,
added table-cell and section story inspection, and audited 536 authoring
field entries and 243 variants. Native byte comparisons and independent
review confirmed the timestamp and bigint byte-budget repairs. The same
tarball passed on Node 22/24 and Chromium development and production builds;
all six catalog artifacts matched Rust/Python exactly, and an offline rebuild
reproduced the packaged Wasm and glue.

Integrated native regression checks passed with Python 3.12: 311 Rust tests
including doctests, native Clippy with warnings denied, and all 810 Python
tests with schema validation required. The strict documentation build checked
529 HTML pages and regenerated byte-identical Rust/Python catalogs.

The Rust/Python release gates below still apply.
GitHub has both release environments and a crates.io bootstrap secret; this
does not verify the registry-side trusted-publisher binding tracked in #4.

### Earlier issue sweep

Audit all nine issues open at the start of this sweep. Use one isolated topic
worktree per issue that needs changes. For reproducible regressions, record
the failing test before the fix and verify it again after integration.
Close issues only after their acceptance criteria are met on the default
branch; keep umbrella or externally blocked work open.

| Issue | Scope |
| --- | --- |
| #2 | Closed as already fixed by `ab59df3`; all three builder regression tests passed on the default branch. |
| #4 | Canonical Pages URLs returned HTTP 200; the old site path returned 404. Both hosted quickstarts ran outside the checkout against registry packages and passed independent readback. Strict build: 516 HTML pages; docs tests: 11 passed. The 0.3.0 PyPI OIDC run succeeded; crates.io used the bootstrap token. Private crates.io trusted-publisher verification remains. |
| #7 | Closed under the revised LibreOffice-only scope. The [hosted matrix](https://reindervosdewael.github.io/rocx/viewer-compatibility/) records Writer GUI observations on four synthetic files, including the before/after catalog edit, and separate headless, readback and payload checks. Desktop Word remains untested. |
| #3 | At this earlier checkpoint, direct body and default-header paragraphs gained run and hyperlink inspection in Rust and Python. The current milestone above extends inspection and adds direct body run edits. |
| #9 | The [JavaScript package](../javascript/README.md) replaces the prototype. [Hosted CI](https://github.com/ReinderVosDeWael/rocx/actions/runs/45219366575) verified Node 22/24 and Chromium consumers and uploaded the installable artifacts. The [package guide](https://reindervosdewael.github.io/rocx/javascript/) and [API reference](https://reindervosdewael.github.io/rocx/api/javascript/) are live; the strict build checked 523 pages. No npm registry upload. |
| #16 | Independent fixture reproduced tab-stop corruption; the fix preserves tab-stop markup and still replaces literal run tabs. Source and output passed schema/OPC validation. |
| #17 | Block, row, and cell fixtures reproduced unguarded replacement and passed schema/OPC validation. Ordinary matches inside these controls are rejected; unrelated paragraphs and supported targeted replacement still work. |
| #18 | A schema-valid template without margins reproduced invalid output. Partial patches now fill required built-in defaults and preserve existing margins. Both cases passed schema/OPC validation and readback. |
| #19 | Eight fresh-document checks reproduced shared/explicit references before the fix. Explicit stories now use separate parts and omissions inherit; the independent template append check remains unchanged. Focused integration (including exact DOCX byte parity) passed 59 tests. |

Issues #2, #7, #9, and #16–#19 are closed on the default branch. The integrated Rust
all-targets suite, three doctests, native and Wasm Clippy, Rust 1.88 check,
787 schema-required Python tests, exact catalog DOCX byte parity, and a
strict 520-page docs build passed. Rust crate packaging, the Python source
archive and isolated wheel, and rebuilding the JavaScript tarball from its
bundled source passed locally. The [hosted Verification run](https://github.com/ReinderVosDeWael/rocx/actions/runs/45219366683)
also passed. The default-header follow-up passed the Rust suite, three
doctests, Clippy, Rust 1.88, 791 schema-required Python tests, the strict
523-page docs build, and exact DOCX byte parity and schema/OPC validation
for all six catalog pairs.

The next release is conditional on resolving #3 and #4, confirming
registry setup, and passing the local and hosted preflight in
[RELEASING.md](RELEASING.md). Do not use a publishing tag to test the pipeline.

## Prior parallel GitHub issue work

| Issue | First slice |
| --- | --- |
| [#2](https://github.com/ReinderVosDeWael/rocx/issues/2) | Existing `RunFormat` builders cover the request; three focused tests and three doctests passed without code changes. |
| [#3](https://github.com/ReinderVosDeWael/rocx/issues/3) | Direct-body tables and default-header stories are inspectable in Rust and Python; focused tests and exact catalog parity passed. Continue checkpoint task 4 with richer inline targets. |
| [#4](https://github.com/ReinderVosDeWael/rocx/issues/4) | Canonical links and package metadata updated. `/rocx/` returns HTTP 200; the legacy path returns 404. Docs tests and strict build passed; private publisher verification remains. |
| [#5](https://github.com/ReinderVosDeWael/rocx/issues/5) | Hosted quickstarts passed on Linux x86_64, Windows x86_64 and macOS arm64 (universal2 wheel). Clean installs of the published 0.3.0 crate and Linux x86_64 wheel also passed. |
| [#6](https://github.com/ReinderVosDeWael/rocx/issues/6) | [Branded report](website/branded-report.md) linked from README and the site. Exact Rust/Python output, unchanged template and header parts, and strict docs build verified. |
| [#7](https://github.com/ReinderVosDeWael/rocx/issues/7) | Added a [viewer checklist](VIEWER-COMPATIBILITY-CHECKLIST.md); verified app results are still needed. |
| [#8](https://github.com/ReinderVosDeWael/rocx/issues/8) | [Evaluation complete](PYTHON-SYNC-EVALUATION.md): keep the async API. The local probe passed script execution, active-loop rejection, async producer, exact DOCX byte comparison, and independent readback. |
| [#9](https://github.com/ReinderVosDeWael/rocx/issues/9) | The [original WebAssembly probe](https://github.com/ReinderVosDeWael/rocx/tree/0201e21/tools/js-wasm-probe) cross-built and returned DOCX bytes in Node with a fixed timestamp. It has since been replaced by the JavaScript package. |

After integrating the checkpoint with `main`, all six paired catalog artifacts
matched byte for byte, and 21 Rust editor tests and 29 focused Python tests passed.
That checkpoint preceded structured cell-paragraph and broader story inspection.
Keep the JavaScript tarball out of the Rust/Python release path; viewer results and
hosted release preflight remain separate.
Repository commits, pushes, and release tags are authorized by `AGENTS.md`.
The current checkpoint and issue work are split into separate commits.
Normal pushes can deploy the documentation site. Do not push a publishing tag
until the hosted preflight succeeds and registry setup is confirmed.

## Editor goal: declarative parity

Task 9 CLI follow-up on `fad29a9`: legacy alignment requests and six additional
edit kinds share the core mixed transaction. The insertion wire forms cover
plain paragraphs and rectangular text tables; header images use inline bytes.
Two seven-kind batches matched installed Python output byte for byte, passed
schema/OPC validation and python-docx readback, and preserved source and
untouched part bytes. Richer declarations and future editor operations remain open.

Complete #3 before releasing 0.4.0. Footnote, endnote and comment entries
already have relationship-based inspection.
Re-run release preflight on the integrated candidate, not the earlier docs commit.
The working branch also stages plain single-text run replacements in the mixed
transaction; property, block, table, resource and revision operations remain.
It also stages conservative whole-run removal for direct body paragraphs.
On the standalone inlines branch, packed Node 22/24 and Chromium development/production checks passed, including
exact removal bytes against Rust and Python, independent readback, untouched
payloads, schema/OPC validation, and reproducible package provenance.
Every new editor slice must ship together in Rust, Python and JavaScript,
including the installed JS package's Node and Chromium parity checks.

An agent should be able to open an existing DOCX, inspect it as typed rocx
content, and apply anything rocx can author declaratively at a valid target.
Text replacement is one operation, not the scope of the editor. Keep the
existing declarative and template APIs intact.

### Import and edit the original package

- `open` should return an imported document with a typed view of sections,
  stories, blocks, inline content, and document resources. Reuse resolved rocx
  types where they fit; do not try to reconstruct the callbacks, conditions, or
  inputs that produced the file. Keep snapshot-scoped anchors into the source,
  opaque nodes for unsupported content, and the identities of shared parts.
- Use existing declarations for new content and typed edit operations to say
  where it goes: insert, replace, remove, patch selected properties, or add
  or update a named resource where valid. A property patch preserves unmodeled
  properties on the same node; whole-node replacement may discard opaque
  content inside that explicitly selected target, but must not break
  references outside it.
- Edit the original package rather than rendering the imported view as a new
  `ResolvedDocument`. Reuse the existing resolver, Word codecs, and OPC
  relationship handling. Preserve untouched part payloads byte for byte;
  edited XML and the ZIP container may be reserialized. Keep the existing
  signature and compatibility guards.
- Expose one Rust core through Rust, Python and JavaScript and a thin JSON CLI.
  The workflow is inspect, submit an anchored batch, preview, then save a new
  copy. Preview the intended changes and any effects on shared resources.
  Make edits to a shared header explicit: change the shared part or make a
  section-local copy. Reject stale targets, conflicting operations, and unsafe
  edits without applying part of the batch.

### Milestones and acceptance

1. Use the [declarative parity inventory](EDITOR-PARITY.md) to track inspection,
   addition, patching, replacement, and removal, including styles, numbering,
   defaults, and metadata. Appending content alone does not count as parity.
2. Prove the architecture on fixtures generated independently with python-docx:
   insert a declarative table at a body anchor, patch a paragraph property
   without losing unrelated markup, and add an image to a header shared by
   two sections, testing both a shared edit and a section-local copy.
3. Close the feature inventory. Read the all-features DOCX back into typed
   values and check them against expected content. Test preservation of
   opaque markup, unchanged part payloads, and rejection of unsafe batches.
   Update all three all-features examples, `examples/ALL_FEATURES.md`, and the
   parity and coverage checks. Require exact Rust/Python/JavaScript DOCX byte parity
   for equivalent edit batches, not just normalized XML equality.

**Historical implementation baseline (before #42–#51):** the editor opens an unsigned Transitional DOCX in all three bindings, exposes
direct body paragraphs, tables, control metadata and opaque blocks, and previews
alignment patches and declarative paragraph and table insertions. Body, cell
and inspected story paragraphs expose run, hyperlink and revision structure with
snapshot-scoped anchors alongside their flat projections. Direct body
single-text runs support replacement and conservative removal; other inline
edits remain unavailable. The section view reports body ranges and explicit section types,
without inferring defaults. Tables can contain formatted paragraphs, nested
tables, fractions, and external links. The editor sizes
automatic tables only in simple single-column sections and rejects insertion
inside active or ambiguous supported ranges. Other inline objects, numbering,
comments, revisions, and content controls in inserted tables remain open.

The editor inspects existing default, first and even headers and footers with section references,
ordered paragraph projections, and opaque unsupported direct children. Header
inspection is lazy and distinguishes physical part identity from section
selection. Default and first-page headers can receive an inline image. Shared mode lists all sections that
reference or inherit that part, including first/even aliases. Section-local
mode forks a supported text-and-link header, keeps the original part and its
relationships, and reports any following section explicitly redirected back
to the original to preserve inheritance. Section-local copies with existing
drawings, fields, controls, or unknown content are refused rather than
duplicating source identities.

The paired catalogs exercise the batch. Exact final, template, and edited
Rust/Python DOCX byte parity passed, and both edited artifacts validated 20
schema-covered parts plus OPC relationships. The separate header source and
both header edit modes passed exact Rust/Python byte parity and schema
validation (10 covered parts for the source and shared output, 11 for local).
Use python-docx for independent fixtures and for reading basic features of
source and edited DOCX files. These fixtures are not desktop Word-authored
documents; Word-specific interoperability is not a gate for this batch.

### Serial checkpoint: editor work

Table-cell structured inline readback landed in `1c17f03` under #3. The
feature branch passed 808 schema-required Python tests and schema/OPC checks
on all 12 catalog artifacts. Exact Rust/Python catalog byte parity also passed
after integration with the JavaScript changes. Header/footer inspection landed
in `5f103c5`: default, first-page, and even-page stories expose paragraphs,
inline structure, inherited references, and shared part identities. Its
feature branch passed 808 schema-required Python tests. The integrated build
passed 30 Rust and 19 Python editor tests and exact Rust/Python catalog parity.

The independent #21 authoring slice landed in `a58282c`: JavaScript supports
paragraph alignment, tabs, breaks, external links, image dimensions, and
rich table cells (including nested tables). Packed Node 22/24 and Chromium
checks passed, with five byte-identical reports and schema/OPC validation.
The full Rust/Python catalog also passed exact byte parity. The full JavaScript
binding checkpoint above supersedes this initial slice.

Tasks 1–3 passed on the original python-docx fixture. For the coverage of
tasks 4–9 after #42–#51, see the [current milestone](#current-milestone-implement-the-remaining-editor-capabilities).
Task 10 requires the combined gate and completion of the feature inventory.

1. Generate the [python-docx editor fixture](../crates/rocx-core/tests/fixtures/README.md#python-docx-editor-fixture)
   with formatted body text, an insertion anchor, and two sections sharing a
   default header.
2. Verify anchored table insertion and paragraph alignment in one batch on
   the fixture, checking unrelated markup and exact untouched part payloads.
3. Verify shared and section-local header image edits on the fixture, checking
   effective headers after reopening and preservation of the original header
   and its relationships for the section-local edit.
4. Expand typed inspection of sections, stories, tables, and inline content,
   retaining snapshot anchors and opaque nodes.
5. Add anchored paragraph and inline insert, replace, and remove operations,
   and extend property patches to preserve unrelated formatting.
6. Complete table editing, including row and cell operations, grid and merge
   validation, and support for remaining declared cell content.
7. Add typed inspection and reference-safe editing of styles, numbering,
   defaults, and metadata.
8. Close outstanding story and inline content gaps using the parity inventory,
   including references and their owning relationships.
9. Expose inspect, batch preview, and save-copy through the thin JSON CLI.
   Verify atomic rejection of stale, conflicting, and unsafe edits.
10. Run the acceptance suite: typed all-features readback, all three examples and
    coverage checks, preservation, and exact Rust/Python/JavaScript DOCX byte parity.

## Released: 0.3.0

### Release checklist

1. [Documentation audit](DOCUMENTATION-AUDIT.md) applied and verified locally.
2. Review the release candidate for packaging completeness, including license
   notices and release notes. Keep internal planning documents and the
   unsupported Wasm probe out of distribution archives.
3. Follow the [release runbook](RELEASING.md) for `0.3.0`. Confirm the hosted
   build matrix and publication destinations before tagging.
4. Once the runbook checks pass, a release tag can be created and pushed under
   `AGENTS.md`. Only GitHub Actions publishes packages,
   on a pushed `v*` tag after validation and artifact builds. Manual dispatch is
   preflight only, even on tagged refs.

The maintainer confirmed the pending PyPI publisher. The `pypi` and `crates-io`
GitHub environments exist, and the repository has the crates.io bootstrap
secret. The [hosted non-publishing preflight](https://github.com/ReinderVosDeWael/rocx/actions/runs/45190233113)
passed for `0a54aaa`, including all three wheel families and the source
distribution. The [tag-triggered publish run](https://github.com/ReinderVosDeWael/rocx/actions/runs/45191346555)
succeeded. Version 0.3.0 is live on [crates.io](https://crates.io/crates/rocx/0.3.0)
and [PyPI](https://pypi.org/project/rocx/0.3.0/). Clean registry quickstarts
passed on Linux x86_64, using Rust 1.88 and CPython 3.12. Follow up by configuring
crates.io trusted publishing and removing the bootstrap token.

### Baseline before the dependency refresh

- The Rust and Python manifests, lockfiles, and Python runtime report `0.3.0`.
- The recorded local baseline passed 269 Rust tests, three doctests, 741
  schema-required Python tests, and Clippy. Both final catalogs validated 20
  covered parts plus OPC relationships; final and template byte parity passed.
- After the audit edits, the strict site build checked 477 HTML pages and
  verified exact catalog parity. All 11 documentation tests passed, and the
  standalone Rust and Python quickstart and template snippets ran locally.
- The earlier version gate, offline lock check, Cargo packaging and isolated
  CPython 3.12 wheel probe also passed. Cargo packaging used `--allow-dirty`
  for local preflight.

## Deferred backlog

- Workbook-free clustered multi-series charts and a literal superscript
  prototype.
- Relationship-based validation for relocated font tables and more OPC
  relationship graph tests.
- An internal `AlternateContent` selector, subject to the
  [proposed editor contract](ALTERNATE-CONTENT-DESIGN.md).
- A glossary preservation prototype.

See the [archived roadmap and handoffs](ROADMAP-HISTORY.md) for earlier
decisions, checkpoint evidence, and prototype notes. Instructions there are
historical, not current assignments or authorization.
