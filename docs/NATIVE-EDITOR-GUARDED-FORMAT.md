# Guarded formatting cutover gate

Parent [Forgejo #260](http://forgejo.home/reinder/rocx/issues/260);
host integration [#262](http://forgejo.home/reinder/rocx/issues/262).
No matching core tracker item was found; the child issue create request
returned `401 token is required`. The parent session has the issue title and
reproduction for filing. Worktree `/tmp/opencode/rocx-guarded-formatting`
is retained for host integration; remove after the core and adapter work
land and their exact hosted checks pass.

## Differential against `bacedc14`

| Authored DOCX shape | Legacy Python | `bacedc14` native HTTP | New core |
| --- | --- | --- | --- |
| `w:u w:val="thick"` on one direct run; set Bold for that whole run | Candidate; accepted, original underline retained | Not a candidate; rejected | Candidate; exact legacy archive |
| Split that same thick-underlined run around the astral scalar | Candidate; edit rejected (not an authorable fragment) | Rejected | Candidate; edit rejected |
| Direct `w:pPr/w:mirrorIndents`, otherwise ordinary text | Not a candidate; rejected | Candidate; accepted, even on partial selection | Not a candidate; rejected |
| Defaults and paragraph/character style XOR with an explicit false, Arial and an explicit baseline | Candidate; apply across two runs | Guard remains partly decoded in host | Candidate; exact legacy archive and explicit baseline preserved |

`ImportedDocument::guarded_formatting()` creates a source-bound proof.
Call `paragraph(&anchor)` for candidate status, stored direct properties and
effective toggles. `preview(&anchor, start, end, GuardedFormatEdit::{Bold,
Italic, ParagraphStyle})` uses Unicode-scalar positions and returns either
an exact preserving preview, `None` for an effective no-op, or an error
without publishing bytes. Style validation still uses stored style IDs.
The rich legacy underline tokens are inspection metadata only; declarative
authoring enums are unchanged.

The native HTTP owner must not conflate direct-write eligibility or decoded
`has_opaque_formatting` with this proof. Translate its results into
`formatCandidate`, `style` and merged spans, bind the existing revision,
and call its preview. The text-tools adapter can also use the same proof
for strict direct-run inspection; the guarded Bold/Italic/style commands
do not replace its separate command semantics. The default cutover remains
blocked until the exact HTTP pair is qualified.

For local cross-binding replay, the existing installed editor fixture runner
builds `guarded-format-source.docx` with python-docx and checks DOCX/XML/ZIP
readback, foreign anchors, malformed shapes and complete archive bytes.
To compare against the old Python path as well, use a fresh scratch directory
and run:

```sh
python javascript/tests/parity/editor.py generate "$scratch"
cargo run --locked -p rocx --example javascript_editor_oracle -- "$scratch"
PYTHONPATH=. python tools/check_guarded_format_legacy.py "$scratch"
```

The split archive matched all 36,071 legacy bytes and the whole-run underline
archive all 36,058. The legacy check uses the old Python adapter, not the new
binding; the installed binding fixture separately checks readback and
cross-host byte equality.

Local qualification: Rust 1.88 passed the three focused profile tests;
stable passed those and 18 library tests. The installed Python 3.15 wheel,
packed Node 26.3.1/Wasm and Chromium 159 matched both archives, including
python-docx and XML/ZIP readback. The complete installed editor replay
matched 59 native archives, including the two new witnesses. Strict
NodeNext/bundler declarations and Python-enabled Rust/Wasm Clippy passed.
This is not hosted qualification on pinned Node 26.13.1 or the native HTTP
adapter after integration.
