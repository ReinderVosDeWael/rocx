# Native editor document audit (Forgejo #261)

| Python behavior | Native path |
| --- | --- |
| `serve_editor_demo.SAMPLE` | `rocx::editor_demo::sample()` returns the same title and four paragraphs. |
| `open_docx` uses ZIP metadata and root relationships, then projects the main story with lxml XPath | `editor_demo::open_docx(&[u8])` resolves the internal main part and walks it in XML order. The first explicitly Title-styled paragraph becomes the title, including under a wrapper; later Title paragraphs stay in the body list. Table cells and nested tables occur in source order. Text, tabs and breaks are retained; deletions, drawing text and other stories are omitted. |
| `validate_model` and `export_docx` build a new python-docx package | Serde `TextModel` rejects unexpected fields. `editor_demo::export_docx(&TextModel)` uses core authoring, generates a new package with the proposal's Letter geometry and Title/Normal formatting, and normalizes CRLF/lone CR without trimming. The new exporter is deterministic; it does not promise identical bytes to python-docx. |
| `webapp_core_edits._leading_title` checks the preserving envelope and conventional main part | `editor_demo::preserving_leading_title(&[u8])` validates that same envelope and reads only direct leading Title metadata. Use `ImportedDocument` for text, anchors, edit eligibility, previews, and bytes. A text model is never a preserving revision. |
| `webapp_insert_tools._layout_preview` compares exact uncompressed payloads for apparent no-op edits | `editor_demo::same_package_payloads` compares the complete member sets and payloads under the preserving upload limits. Return the original upload only if the edit's no-op check and payload comparison both pass. |
| `webapp_formatting` inspects OPC/style XML and rejects ambiguous property groups, unresolved inherited toggle states, unsafe run shapes and ranges; partial selection edits verify stored direct properties again after native output | This is not just a ZIP envelope or a direct run-format view. Do not substitute an unconditional native toggle or expose `formatCandidate` without these guards. The formatting port and its parity fixtures are separate from the text-copy path. |

The copy path keeps the 2 MiB upload and per-member limits, 4 MiB expanded
total, 2,000 non-title paragraphs, and 256 KiB compact UTF-8 model limit. The
preserving envelope uses 2,048 members and rejects case-equivalent duplicates.
Both reject encrypted or unsupported compression, malformed required XML,
duplicate ZIP members, DTDs, and missing or ambiguous internal main parts.
Core XML parsing supports UTF-8 and UTF-16 and retains its own node/depth
limits; there is no libxml legacy-encoding fallback. For new exports, the
resulting archive must also satisfy the text-copy ZIP envelope; a model that
inflates past that envelope is rejected rather than producing a file the
editor refuses to read back. The HTTP owner handles transport JSON typing,
status mapping, and compressed request-body size before allocating a request.

No HTTP routes, database operations or distribution artifacts are changed by
these core APIs. The task worktree `/tmp/opencode/rocx-no-python-261` remains
available for integration until the parent has picked up the tested commits.
