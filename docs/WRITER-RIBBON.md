# Writer ribbon contract

The document is the focus. Put its title, save state and frequent actions
above the ribbon. Keep Open, Save, Undo and Redo in stable positions where
the active mode supports them. Report unsaved changes, saving, saved or a
retryable failure truthfully. Downloading a file is not saving to the library.

File opens a menu; it does not change the selected tab. Offer New, Open DOCX,
Open from library, Save, Download DOCX and Version history as supported.
Label lossy text-copy downloads distinctly. Home opens first.

| Tab | Command placement when supported |
| --- | --- |
| Home | Clipboard; paragraph styles; font family, size, Bold, Italic, Underline, color and highlight; lists, indent, alignment and spacing; Find and Replace |
| Insert | Table, picture, link, comment, page break, header, footer and page number |
| Layout | Document margins, orientation, paper size, columns, paragraph indent and before/after spacing |
| Review | Proofreading on explicit submission, comments, track changes and accept/reject |
| View | Workspace-only zoom, navigation, formatting marks and ribbon collapse |

Omit unimplemented commands and empty tabs. Keep implemented commands that
are temporarily unavailable recognizable and explain the reason. Never
infer permission to edit an unsupported DOCX shape from its visible text.
Contextual tools must not automatically replace the user's selected tab.

Keep the editing surface stationary when switching tabs or opening menus.
At narrow widths collapse labeled groups before dropping controls. At 390
CSS pixels every available command must be reachable without scrolling the
document horizontally.

Preserve document selection, scroll position, drafts and undo history across
toolbar interactions. Mixed Bold or Italic becomes uniformly on when toggled.
A caret-only character command changes subsequent typing if supported;
otherwise explain why it is unavailable. A successful document command is
one undo step; a rejected command, download, tab switch or view change is none.

Use Left/Right and Home/End on the tab row, Tab to enter the ribbon and Escape
to dismiss a menu back to its trigger. Show visible focus and accessible
names and states. Keyboard and pointer editing commands have the same effect.
Return focus to the editor after a completed editing command.

Qualification includes a keyboard-only narrow-window journey, mixed and
selected-word formatting, exact-byte undo in preserving mode, no mutation
on rejection, and a clear distinction between saving, retrying and exporting.
