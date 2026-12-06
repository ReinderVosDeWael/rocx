# Document tools: implementation and acceptance

Prioritize the non-AI toolbar in the local webapp. A control counts as
implemented only when the operation works on a supported selection; a native
library operation or a visible menu alone does not qualify it. Keep the
following inventory until each command either has evidence or a documented
limitation. These rows describe scope, not blanket support.

| Workstream | Commands to qualify | Key acceptance case |
| --- | --- | --- |
| Editing | Undo, redo, find next/previous, replace, replace all, paste as plain text, clear formatting, format painter, change case | Replace the second duplicate, undo without altering the first; pasted HTML introduces no markup. |
| Character | Bold, italic, underline, strikethrough, font family and size, text color, highlight, superscript/subscript | Select a substring across runs; download and inspect the selected and neighboring characters separately. |
| Paragraphs | Built-in and custom styles, style creation, spacing before/after, line spacing, alignment, first-line/hanging/left/right indents, tab stops, borders and shading | Style a paragraph with a custom named style; verify inherited vs direct settings and preserve unrelated paragraph properties. |
| Lists | Bullets, numbering, multilevel lists, promote/demote, restart/continue numbering | Check the real numbering part, level and paragraph references, including neighboring items. |
| Insert | Links, bookmarks, tables, images, special characters, footnotes, endnotes, page numbers, page and section breaks | Reopen and inspect both the inserted content and any relationships/target parts. |
| Page layout | Margins, paper size, orientation, columns, headers/footers, keep-with-next, keep-lines-together, widow/orphan control | Modify the intended section only; do not infer exact page layout from CSS. |
| Review | Tracked replacements, display original/final/markup, previous/next change, accept/reject one or all; comments, replies, resolve/reopen; spelling and grammar | Verify authored `w:ins`/`w:del` and comment anchors in exported files. Spellcheck should be distinguished from grammar checking. |
| Contextual | Table row/column insert/delete, merges/splits, widths, repeat header, borders/shading; image size, crop, wrap, align and alt text; open/edit/remove link | Target a structural object ID and revision, not matching visible text; unrelated objects must survive. |
| View | Heading outline, zoom/reset, fit page/width, page/continuous modes, ruler, formatting marks | Find/navigate without changing selection data or download bytes. Distinguish browser print/view from qualified DOCX pagination. |
| File and history | New, open, save status, download source or edited DOCX, recent files, history/restore, print | Restore a revision by ID with stale-head protection. Session history must not be represented as durable save after restart. |

Use disabled controls with a reason where a command has a supported mode
but the current selection is ineligible. Do not add placeholder buttons for
features without an implementation. Keep text-copy operations and preserving
DOCX operations visibly distinct. Validate keyboard behavior, selection
state, undo and file readback for document-changing tools. New AI features
are outside this toolbar milestone.

## Evidence so far

- **Custom paragraph styles and spacing (native):** independent readback
  verified applying an existing style by ID, creating a named paragraph
  style based on Normal, before/after spacing in points, and single, 1.15,
  1.5 and double line spacing. Creating a definition does not apply it.
  Omitted spacing fields retain their previous values.
- **Tracked replacement (native):** an eligible whole plain-text run can be
  replaced by attributed insertion and deletion markup. Accept/reject tests
  verify the result without reviewing a separate pending change. Partial-run
  tracking and tracked formatting are not covered by that result.
- **Proofreading:** explicit checks use the editor's same-origin API and a
  separately deployed LanguageTool service with US English, British English
  and German dictionaries. No grammar engine ships in the client or editor
  bundle. A correction in text-copy mode is undoable; a correction in
  preserving mode stages a native DOCX preview before acceptance.

Firefox has separately verified a real Heading 2 style, phrase-scoped bold
and italic, formatting undo and exported custom style, paragraph and line
spacing, and attributed insertion/deletion markup. Native tests also cover
guarded character properties, list counters and levels, table growth and
layout, picture alt text, stored link tips, notes, and section edits. Those
adapter tests do not certify every corresponding browser command.

## Writer workspace ([#270](http://forgejo.home/reinder/rocx/issues/270))

The file header identifies the active document and mode, and keeps open,
recent files, download, and the applicable save and undo actions above the
tool tabs. Text-copy **Home** has clipboard, browser spelling and
find/replace; DOCX **Home** has direct paragraph editing and formatting.
DOCX **Insert** contains supported insert and page-layout actions plus object
tools for eligible rows. **Review** contains proofreading and reviewed
replacement in both modes, with Word tracking and session history only in
preserving mode. **View** keeps find, zoom, marks, outline and browser print.
Saved library history and restore stay under Recent saved documents.

Use Left/Right to select neighboring tabs (wrapping), Home/End to jump to
the first/last, and Tab to enter the selected panel. Inactive panels are
hidden without discarding their local state. The ribbon and document are in
normal scroll flow; zoom and print do not certify DOCX page geometry.

Run `python tools/check_editor_browser.py --core --only smoke_writer_toolbar.py`
against the built app with the native bindings and Firefox available. The
390 CSS-pixel witness checks tab semantics, narrow non-overlapping layout,
keyboard formatting of a selection carried across tabs, exact original DOCX
bytes after undo, and an uncommitted paragraph draft carried across tabs.
