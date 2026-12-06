# Native editor parity gate (#262)

Do not switch the existing launcher until the preserving and text-copy
workspaces both pass the interchangeable host checks. Use the existing
Python host as the HTTP and unsupported-target oracle, not as a runtime
dependency of `rocx-web`. The Writer tab presentation in
[#274](http://forgejo.home/reinder/rocx/pulls/274) does not add routes or change
payloads; qualify its production assets and keyboard witness against the
same native candidate without making that PR depend on the migration.

## Routes

| Path | Contract / qualification |
| --- | --- |
| `GET/HEAD /`, compiled assets | Loopback, no directory traversal/listing, matching MIME and asset bytes. |
| `GET/HEAD /api/sample`, `POST /api/open`, `POST /api/export` | The text-copy model and a fresh DOCX from `rocx::editor_demo`. Table-cell text is ordered, non-body stories omitted. Browser copy tools, including text-copy paragraph operations and undo/redo, are client-side; no preserving action is routed to this exporter. |
| `POST /api/core/open`, `/selection`, `/preview`, `/accept`, `/write` | Bounded packages, immutable opening, Unicode-scalar coordinates, digest-bound previews and direct writes. `/preview` can stage an attributed tracked replacement for one supported complete run. Native stale/rejected requests do not change the head. |
| `POST /api/core/undo`, `/history`, `/restore`; `GET/HEAD /api/core/download` | Transient snapshots, pinned original and exact retained downloads. Restore rebinds a fresh revision; Undo publishes an exact retained byte stream. |
| `POST /api/library/{list,history,save,restore,open}` | Separate durable PostgreSQL state and exact-byte recovery. Restart, conflict, idempotent receipts and restore passed over HTTP on PostgreSQL 19.0. |
| `GET/HEAD /api/rewrite/status`, `POST /api/rewrite`, `/api/language/check` | Local bridge receives only explicitly submitted text and options. No-model example rewrite and real LanguageTool 6.6 UTF-16 corrections passed; bridge failure leaves editing available. |
| `POST /api/core/format` | Multiplexes the toolbar families below, with the same opening, head, digest, body row and scalar checks. |

## Preserving toolbar action inventory

| `kind` | Accepted actions | Native checkpoint |
| --- | --- | --- |
| `bold`, `italic`, `style` | Bold/italic ranges, Normal or Heading 1–3 | HTTP and existing Firefox checks pass, including partial-run formatting, unchanged package parts, stale head, keyboard toggles and exact undo. A source-profile differential covers unknown and duplicate default/layout groups, source run attributes, text-space overrides and valid paragraph metadata. |
| `paragraphStyle`, `createStyle`, `spacing` | Stored style, definition only (name/base/size/color), direct before/after and line multiples | HTTP and existing Firefox checks pass, including custom style and spacing readback. |
| `textTools` | `fontFamily`, `fontSize`, `underline`, `strike`, `color`, `script`, `changeCase`, `clear` | Native range/run actions, including mixed-run splits, clear, explicit baseline, scalar case changes and character-style preservation. |
| `listTools` | `alignment`, `indents`, `setTab`, `removeTab`, `startList`, `continueList`, `listLevel`, `restartList`, `removeList` | Native HTTP witness covers direct values, separate numbering instances on restart and preserved unrelated parts. |
| `insertTools` | `link`, `bookmarkLink`, `bookmark`, `symbol`, `lineBreak`, `pageBreak`, `columnBreak`, `footnote`, `endnote`, `keepRules`, `pageSetup`, `columns`, `sectionBreak`, `header`, `footer`, `pageNumbering` | Core link, range, note, section/story and inline editors. HTTP witnesses check physical section ownership, notes and story relationships, and preserved neighboring parts. |
| `reviewTools` | `accept`, `reject`, `acceptAll`, `rejectAll`; direct-body revision and comment inspection | Bulk review stages privately, caps the batch and reopens between consumed native anchors. No comment-definition creation or nested/unrelated-story disposition. |
| `objectTools` | `appendTableRow`, `appendTableColumn`, `removeEmptyTableRow`, `removeEmptyTableColumn`, `setTableLayout`, `setImageAltText`, `setLinkTooltip` | Objects target body slots, including table placeholders, not text ranges. Bounded native eligibility probes and empty-cell removal guards. HTTP tests verify unchanged media and header payloads. |

## Core boundaries and next checks

Core APIs already expose typed table structure, drawing descriptions,
hyperlink tooltips, paragraph and run revision dispositions, comment records,
and snapshot-scoped anchors. These toolbar ports need adapters, not new
OOXML mutations in HTTP. Where legacy text formatting relies on document
defaults, inherited toggle parity, and exact run fragments, prefer a
guarded core inspection/staging API if the existing Rust view cannot prove
equivalence. Do not infer edit eligibility from visible text or a partially
decoded property group. In the meantime unsupported shapes must fail closed
without a new revision. A core follow-up would specifically own the strict
paragraph/run property-group profile, document/paragraph/character style
toggle resolution, and scalar-range run splitting that retains exact
supported direct properties. The web boundary should only translate the
result into `formatCandidate`/spans and bind the command to its revision.

For the optional independent toolbar witnesses, run:

```sh
cargo build -p rocx-web
PYTHONPATH=. python crates/rocx-web/tests/qualify_toolbar_http.py
```

The driver uses the existing python-docx and package-level assertions with
requests against the native binary. It is test tooling, not a dependency of
the native process or deployable archive. All 34 witnesses passed on the
launcher candidate after narrowing the formatting guard to match the legacy
source profile for the differential fixtures. Rejected targets leave the
head and download unchanged. Moving this proof and run reconstruction into
`rocx-core` remains a separate follow-up; this is not a claim of broad Word
formatting compatibility.

Separate live HTTP tests:

```sh
ROCX_TEST_DATABASE_URL='postgresql://…/disposable_db' \
ROCX_TEST_LANGUAGETOOL_URL='http://127.0.0.1:8081' \
cargo test -p rocx-web -- --include-ignored
```

The existing Firefox scenarios passed against the native host for plain
open/export and writing, example rewrite, preserving review and history,
basic formatting, paragraph styles/spacing and attributed tracking, direct
writing, real proofreading, workspace controls and text-copy tools. The
existing PostgreSQL 19.0 Firefox journeys also passed through the native
host: restore/restart recovered the exact saved and original DOCX, and
competing tabs rejected stale save and restore without losing local edits.
The separate production build from #274 at `1426ed2e` passed its 390-pixel
Firefox witness against the native host: keyboard tabs, exact Undo of
selection-limited DOCX Bold, and retained draft state. The #265/#266 shipped
runtime candidate with live services passed separately at `5fef706f`.
Repeat deployed qualification when the full toolbar and Writer presentation
are integrated.
