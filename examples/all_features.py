"""Independent Python visual catalog, byte-matched to Rust and JavaScript.

Run: uv run --no-sync python examples/all_features.py [output.docx]
See ALL_FEATURES.md for coverage, viewer caveats and parity verification.
Bold table cells remain authoring examples; the pinned layout profile has
separate fixed-grid fixtures in crates/rocx-layout/tests.
The direct nine-level decimal layout controls are separate from the authored
mixed-format and style-linked lists.
Point, overlapping and guarded cross-paragraph bookmarks have dedicated controls.
Crossing paragraph-local comment anchors have separate read-only story controls.
Direct external links have separate layout controls for a standalone line break or explicit left tab.
Picture-only links use a separate drawing control, not the mixed catalog link.
Default and variant header/footer link controls exercise owner-local relationship identity.
Overlapping cross-paragraph comment anchors have separate layout controls.
Nested simple and complex field caches have separate locked RGB layout controls.
Standalone stacked-fraction controls are separate from the catalog's mixed inline math.
Standalone column chart layout is qualified separately from the catalog.
Guarded labeled rectangle and ellipse layout is tested separately.
Formatted inline and page-relative DrawingML text boxes have separate controls.
The catalog's linked heading styles go beyond the guarded numbering layout controls.
Single-level concrete numbering replacements also have a standalone layout control.
The catalog bullet owner, shared instance and alias have a derived layout projection.
The style-owned catalog replacement has a projection with equivalent numbering and ASCII body text.
Independent controls isolate physical label alignment from the body tab.
The experimental LayoutSession.with_numbering_oblique projects the catalog's effective italic label.
Independent numbered cell controls expose read-only labels through page_table_rows_json.
Numbered margin-story controls expose read-only labels through page_story_json.
Locked bare REF caches have their own layout controls; they do not evaluate field instructions.
Square right-angle rotations have separate layout controls; the combined catalog image is not qualified for layout.
Standalone uncompressed BMP layout coverage does not include the transformed
pictures authored here.
The baseline TIFF layout fixture preserves media bytes separately from its paint.
Direct crop layout uses isolated source-rectangle controls, not combined transforms.
Axis-only flip controls keep source media and drawing geometry unchanged.
The solid textless ellipse layout fixture likewise excludes outlined shapes.
Direct bold format-revision layout uses separate tracked/current-weight controls.
Saved metadata fields and locked page fields in margin stories have dedicated layout controls.
The default-tab controls do not qualify mixed or inherited tab lists.
The catalog includes the native counterpart of the named JavaScript report,
also used for legacy API parity.
"""
import asyncio
import pathlib
import sys

import rocx
from rocx import declarative as d
from rocx import editor_demo
from rocx.editor import (
    HeaderImageEdit, ImportedDocument, ImportedFraction, ImportedHyperlink, ImportedNumberingCatalog,
    ImportedRun, ParagraphAlignmentEdit,
    ResourceEdit, ControlEdit, TableStructureEdit, InlineEdit, BlockEdit, StyleEdit, LayoutEdit,
    TableInsertion, TextRangeEdit, TextInsertion, RunTextEdit, CellAlignmentEdit, ParagraphInsertion,
)

from javascript_workflow import blocks as javascript_blocks

STAMP = "2026-11-19T00:00:00Z"
IMAGES = pathlib.Path(__file__).resolve().parents[1] / "crates/rocx-core/tests/fixtures/images"
EDIT_LABEL = "Imported editor: this paragraph changes from left to center in the edited catalog."
INLINE_LABEL = "Imported editor inline structure: "
INLINE_LINK_RUNS = ("jump to ", "CatalogBookmark")
HEADER_INLINE_LABEL = "Default-header inline structure: "
HEADER_BATCH_LABEL = "Combined editor batch: this paragraph is centered and followed by a table in both image previews."
HEADER_LINK_RUNS = ("shared ", "link")
REGIONS = ["whole_table", "first_row", "last_row", "first_column", "last_column",
           "banding_1_row", "banding_2_row", "banding_1_column", "banding_2_column",
           "top_left_cell", "top_right_cell", "bottom_left_cell", "bottom_right_cell"]


def p(text: str) -> d.Paragraph:
    """Create a plainly labeled paragraph."""
    return d.Paragraph(text=text)


def heading(text: str) -> d.Paragraph:
    """Start a catalog topic on a new page."""
    return d.Paragraph(text=text, heading=1, page_break_before=True)


def run(text: str, **formatting) -> d.Paragraph:
    """Show one run-formatting request."""
    return d.Paragraph(children=[d.TextRun(text, **formatting)])


def cell(text: str) -> d.TableCell:
    """Create a labeled table cell."""
    return d.TableCell([p(text)])


def image(ext: str, size: dict | None = None) -> d.ImageRun:
    """Embed identical fixture bytes with explicit accessibility metadata."""
    filename = f"sample.{ext}" if ext != "zero" else "sample_zero_dpi.png"
    return d.ImageRun((IMAGES / filename).read_bytes(), transformation=size,
        alt_text={"title": f"Image {ext}", "description": f"Accessible {ext} sample", "name": f"Sample {ext}"})


def formatting_blocks() -> list:
    """Paragraph, run and style galleries, in the same order as Rust."""
    blocks = [heading("01 Paragraphs and headings")]
    blocks.append(d.Paragraph(text=EDIT_LABEL, alignment="left"))
    for level in range(10):
        blocks.append(d.Paragraph(text=f"This is a Heading {level}" + (" (heading=0: no heading style)" if level == 0 else ""), heading=level))
    for alignment, name in zip([0, 1, 2, 3, 4, 5, 7, 8, 9],
            ["left", "center", "right", "justify", "distribute", "justifyMedium", "justifyHigh", "justifyLow", "thaiJustify"], strict=True):
        blocks.append(d.Paragraph(text=f"Paragraph alignment={name}: The quick brown fox jumps over the lazy dog. Ελληνικά العربية 日本語.", alignment=alignment))
    for height, name in [(d.LineHeight.multiple(1.5), "multiple 1.5"), (d.LineHeight.exact(20), "exact 20 pt"), (d.LineHeight.at_least(18), "at_least 18 pt")]:
        blocks.append(d.Paragraph(children=[d.TextRun(f"Line height={name}; before=6 pt; after=8 pt"), d.Break(),
            d.TextRun("Second line makes the line-height request visible.")], line_height=height, spacing_before=6, spacing_after=8))
    blocks.append(d.Paragraph(text="Legacy line_spacing=1.25; left=18 pt, right=12 pt, hanging=6 pt; keep lines/next and widow control enabled.",
        line_spacing=1.25, left_indent=18, right_indent=12, first_line_indent=-6, keep_together=True, keep_with_next=True, widow_control=True))
    blocks.append(d.Paragraph(text="First-line indent=18 pt; keep lines/next, page-break-before and widow control explicitly false.",
        first_line_indent=18, keep_together=False, keep_with_next=False, page_break_before=False, widow_control=False, bidi=False))
    # Authoring gallery; the guarded layout samples are physical-aligned-tabs.
    for name in ["left", "center", "right", "decimal", "bar", "clear", "start", "end"]:
        blocks.append(d.Paragraph(children=[d.TextRun(f"Tab {name}"), d.Tab(), d.TextRun("123.45")], tab_stops=[d.TabStop(216, name)]))
    for leader in ["none", "dot", "hyphen", "underscore", "heavy", "middle_dot"]:
        blocks.append(d.Paragraph(children=[d.TextRun(f"Tab leader={leader}"), d.Tab(), d.TextRun("at 288 pt")],
            tab_stops=[d.TabStop(288, "right", leader), d.TabStop(-12, "clear")]))
    blocks.append(heading("02 Run formatting, colors, scripts and whitespace"))
    blocks.append(p("Formatting declarations in Rust, Python and JavaScript: omitted, enabled and explicitly disabled bold."))
    blocks.append(d.Paragraph(children=[d.TextRun("Builder bold unspecified; "),
        d.TextRun("Builder bold enabled; ", bold=True),
        d.TextRun("Builder bold disabled, italic enabled.", bold=False, italic=True)],
        spacing_after=6, keep_with_next=False))
    for name, fmt in [("Bold=true", {"bold": True}), ("Italic=true", {"italic": True}),
            ("Strike=true", {"strike": True}), ("ALL CAPS=true", {"all_caps": True}),
            ("Small caps=true", {"small_caps": True}), ("Superscript=true", {"superscript": True}),
            ("Subscript=true", {"subscript": True}), ("Arial 16 pt, RGB 803020", {"font": "Arial", "size": 16, "color": (128, 48, 32)}),
            ("Automatic color", {"color": "auto"})]:
        blocks.append(run(name, **fmt))
    for underline in ["none", "single", "double", "dotted", "dash", "wave", "words"]:
        blocks.append(run(f"Underline={underline}: words with spaces", underline=underline))
    for color in ["dark1", "light1", "dark2", "light2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
                  "hyperlink", "followedHyperlink", "background1", "text1", "background2", "text2"]:
        blocks.append(d.Paragraph(children=[d.TextRun(f"Theme {color} (light colors may be invisible on white): "),
            d.TextRun("colored text", color={"theme": color, "tint": 32, "shade": 224})]))
    blocks.append(run("Explicit false overrides: bold, italic, strike, caps, small caps, superscript, subscript and underline disabled.",
        bold=False, italic=False, strike=False, all_caps=False, small_caps=False, superscript=False, subscript=False, underline="none"))
    blocks.append(d.Paragraph(children=[d.TextRun("  Preserved leading and trailing spaces  "), d.TextRun(""),
        d.TextRun("Unicode: café Ελληνικά 日本語 العربية; literal tab\tand newline\nend.")]))
    blocks.append(d.Paragraph(children=[d.TextRun("Run language/script: en-US / ja-JP / ar-SA; العربية 日本語",
        language=d.RunLanguage("en-US", "ja-JP", "ar-SA"), bold_complex_script=True, italic_complex_script=False,
        size_complex_script=14, rtl=True, complex_script=True, font_east_asia="Yu Mincho", font_complex_script="Arial")], bidi=True))
    blocks.append(run("Run RTL=false, complex_script=false, bCs=false, iCs=true; independent from paragraph direction.",
        rtl=False, complex_script=False, bold_complex_script=False, italic_complex_script=True))
    blocks.append(heading("03 Styles, inheritance, links and direct overrides"))
    blocks.append(d.Paragraph(children=[d.TextRun("Paragraph style Catalog Child (forward base/next/link); "),
        d.TextRun("character style Catalog Character with bold=false override", style="Catalog Character", bold=False)], style="Catalog Child"))
    blocks.append(d.Paragraph(children=[d.TextRun("Updated template paragraph/character styles: original bold retained, italic added.",
        style="Catalog Existing Character")], style="Catalog Existing"))
    return blocks


def styles() -> list:
    """Author forward style references without copying inherited formatting."""
    result = [d.ParagraphStyleDefinition(name="Catalog Child", base_style="Catalog Base", next_paragraph_style="Normal",
        linked_style="Catalog Character", line_height=d.LineHeight.at_least(16), tab_stops=[d.TabStop(72)], bidi=False),
        d.CharacterStyleDefinition(name="Catalog Character", base_style="Catalog Character Base", linked_style="Catalog Child",
            bold=True, italic=True, color=(48, 64, 144)),
        d.ParagraphStyleDefinition(name="Catalog Base", base_style="Normal", font="Arial", font_size=12, bold=True,
            italic=False, underline=False, color=(24, 64, 96), alignment="left", spacing_before=6, spacing_after=6,
            left_indent=0.25, right_indent=0.125, first_line_indent=-0.125, keep_together=True, keep_with_next=False,
            page_break_before=False, widow_control=True, language=d.RunLanguage(latin="en-US"),
            bold_complex_script=False, italic_complex_script=False, size_complex_script=12, rtl=False,
            complex_script=False, font_east_asia="Yu Mincho", font_complex_script="Arial"),
        d.CharacterStyleDefinition(name="Catalog Character Base", font="Calibri", size=12),
        d.ParagraphStyleDefinition(name="Catalog Existing", italic=True),
        d.CharacterStyleDefinition(name="Catalog Existing Character", italic=True)]
    for name in REGIONS:
        fmt = d.TableSectionFormat(bold=True, italic=False, underline=False, font="Calibri", font_size=10, color=(32, 48, 96),
            background=(224, 238, 255), alignment="center", spacing_before=2, spacing_after=2,
            line_height=d.LineHeight.at_least(12), tab_stops=[d.TabStop(36)], bidi=False,
            language=d.RunLanguage("en-US", "ja-JP", "ar-SA"), bold_complex_script=False, italic_complex_script=False,
            size_complex_script=10, rtl=False, complex_script=False, font_east_asia="Yu Mincho", font_complex_script="Arial")
        result.append(d.TableStyleDefinition(name=f"Region {name}", base_style="Table Grid", **{name: fmt}))
    return result


def table_blocks() -> list:
    """Show layouts, merges, row requests, every cell direction and region."""
    blocks = [heading("04 Tables: layout, rows, cells, merges and nested content"),
        p("Fixed table: 3 columns of 1440 twips; all six table-border sides; top/bottom/start/end cell borders; padding top=3, start=0, bottom=3, end=6 pt. Header row repeats; cannot split; minimum height=28 pt.")]
    top = d.TableCell([p("Horizontal span=2; vertical merge restart; shaded; vertically centered")], grid_span=2, vmerge="restart",
        background_color=(255, 238, 204), vertical_alignment="center", margins=d.CellMargins(3, 0, 3, 6),
        borders=[d.CellBorder(side, sz=8, color=(128, 64, 32), val="dashed") for side in ["top", "bottom", "start", "end"]])
    blocks.append(d.Table([
        d.TableRow([top, cell("Top aligned cell")], height=d.RowHeight.at_least(28), repeat_header=True, cant_split=True),
        d.TableRow([d.TableCell([p("")], grid_span=2, vmerge="continue"), d.TableCell([p("Bottom aligned cell")], vertical_alignment="bottom")],
            height=d.RowHeight.exact(48), repeat_header=False, cant_split=False),
        d.TableRow([cell("Short row: padded grid"), cell("Second cell")])], column_widths=[1440, 1440, 1440], layout="fixed",
        borders=[d.TableBorder(side, sz=8, color=(32, 64, 96), val="single") for side in ["top", "left", "bottom", "right", "insideH", "insideV"]]))
    blocks.append(p("Autofit table with nested table and trailing paragraph (nested tables need trailing paragraphs)."))
    blocks.append(d.Table([d.TableRow([d.TableCell([d.Table([d.TableRow([cell("Nested fixed-width table")])], column_widths=[1440], layout="fixed"),
        p("Paragraph after nested table")]), cell("Autofit neighbor")])], layout="autofit", column_widths=[2000, 2000]))
    for direction in ["lrTb", "tbRl", "btLr", "lrTbV", "tbRlV", "tbLrV"]:
        blocks.append(p(f"Cell text_direction={direction}; independent from paragraph bidi."))
        blocks.append(d.Table([d.TableRow([d.TableCell([p(f"Text flow {direction}")], text_direction=direction, vertical_alignment="top")],
            height=d.RowHeight.at_least(72))]))
    for alignment in ["left", "center", "right", "start", "end"]:
        blocks.append(p(f"Inline table alignment={alignment}; fixed width=2160 twips. No floating positioning or paragraph alignment is requested."))
        blocks.append(d.Table([d.TableRow([cell(f"Table alignment: {alignment}")])], alignment=alignment, column_widths=[2160]))
    blocks.append(p("Repeated-header pagination sample: 36 rows follow. The consumer decides actual page breaks."))
    blocks.append(d.Table([d.TableRow([cell("Repeated header: index" if i == 0 else f"Row {i}"), cell("Minimum 20 pt; cannot split")],
        height=d.RowHeight.at_least(20), repeat_header=i == 0, cant_split=True) for i in range(36)]))
    blocks.append(p("Table look: all six activation flags=false (mask 0600). Whole-table formatting remains unconditional; no region formatting is copied to direct cells."))
    blocks.append(d.Table([d.TableRow([cell("All conditional regions disabled; base whole_table still applies")])], style="Region whole_table",
        look=d.TableLook(first_row=False, last_row=False, first_column=False, last_column=False, horizontal_banding=False, vertical_banding=False)))
    blocks.append(heading("05 Conditional table styles: all 13 regions"))
    blocks.append(p("Each table references a separate region style. All six table-look activation flags are explicitly enabled (mask 01E0). Region fill/font/paragraph/script requests stay in styles.xml, not direct cell formatting; the viewer applies conditional precedence. Base whole_table is unconditional."))
    for name in REGIONS:
        blocks.append(p(f"Conditional region={name}: blue shading, bold 10 pt, centered, minimum line=12 pt, tab=36 pt, bidi/RTL=false; language/script/font slots authored."))
        blocks.append(d.Table([d.TableRow([cell(f"{name} r{r}c{c}") for c in range(1, 4)]) for r in range(1, 4)], style=f"Region {name}",
            look=d.TableLook(first_row=True, last_row=True, first_column=True, last_column=True, horizontal_banding=True, vertical_banding=True)))
    return blocks


def link(label: str) -> d.Hyperlink:
    """Use explicit display formatting; hyperlink targets are never fetched."""
    return d.Hyperlink("https://example.com/inspection?q=docx#sample", [d.TextRun(label, color={"theme": "hyperlink"}, underline="single")],
        tooltip="External link; never fetched by the library", history=True)


def story_blocks() -> list:
    """Lists, rich stories, range pairs, field caches and image formats."""
    blocks = [heading("06 Lists, hyperlinks, bookmarks, comments, notes and cached fields")]
    blocks.append(p("Concrete numbering-level replacements (numId=60): level 0 uses lowerLetter, text %1), replacement start=3 plus separate startOverride=7; level 1 uses upperRoman, text (%2), start=4. Abstract formats/starts are unchanged. The viewer computes the resulting labels."))
    blocks.append(p("Legal numbering requests: abstract level 2 and replacement level 1 enable decimal display of referenced levels; replacement level 0 explicitly disables it. Other levels omit the request. numFmt tokens remain unchanged; the viewer renders labels."))
    blocks.append(p("Numbering suffix requests: abstract level 2 explicitly uses tab; replacement level 0 uses space; replacement level 1 uses nothing. Other levels omit suff (consumer default: tab). Separators are not inserted into paragraph text by the library."))
    blocks.append(p("Level restart requests: abstract level 2 and replacement level 0 use 0 (never restart); replacement level 1 uses trigger 1 (one-based first level). Other levels omit lvlRestart (restart after the preceding level). This is independent of concrete startOverride; the viewer calculates counters."))
    blocks.append(p("Numbering-label alignment: abstract levels 0..4 request left, center, right, start, end; replacement levels 0/1 request end/start. Remaining levels omit lvlJc (direction-dependent consumer default). Paragraph text alignment is independent; the viewer positions generated labels."))
    blocks.append(p("Numbering label formatting: abstract level 0 requests bold; replacement level 0 requests bold off and italic on."))
    blocks.append(p("Numbering level paragraph properties: abstract level 0 requests 24 pt left and 12 pt hanging; replacement level 0 requests 36 pt left."))
    blocks.append(p("Numbering level style links: abstract level 0 links to Heading 1; replacement level 0 links to Heading 2."))
    for level in range(9):
        blocks.append(d.Paragraph(text=f"Numbered list: concrete numId=60 level={level}; abstract start=1; concrete level 0 restart=7, level 8 restart=0. Labels are computed by your viewer.", numbering=d.NumberingReference(60, level)))
    blocks.append(d.Paragraph(text="Bullet list: numId=61, literal bullet label.", numbering=d.NumberingReference(61, 0)))
    blocks.append(d.Paragraph(text="Shared abstract numbering: numId=62 reuses the bullet levels of numId=61 with its own start override.", numbering=d.NumberingReference(62)))
    blocks.append(p("Numbering style: Catalog Bullets links concrete numId=61 to abstract definition 100."))
    blocks.append(d.Paragraph(text="Inherited numbering style: numId=63 gets its levels from Catalog Bullets.", numbering=d.NumberingReference(63)))
    blocks.append(d.Paragraph(children=[link("External hyperlink: example.com (tooltip and history=true)")]))
    blocks.append(d.Paragraph(children=[d.Hyperlink(d.BookmarkTarget("CatalogBookmark"), [d.TextRun("Internal hyperlink: jump to CatalogBookmark")], history=False)]))
    blocks.append(d.Paragraph(children=[
        d.TextRun(INLINE_LABEL),
        d.Hyperlink(d.BookmarkTarget("CatalogBookmark"), [d.TextRun(text) for text in INLINE_LINK_RUNS]),
    ]))
    blocks.append(d.Paragraph(children=[d.RangeStart.bookmark("CatalogBookmark"), d.TextRun("Bookmark CatalogBookmark starts here. "),
        d.RangeStart.bookmark("OverlappingBookmark"), d.RangeStart.comment("cross-paragraph-review", "Cross-paragraph plain comment", "Range reviewer"),
        d.TextRun("Overlapping bookmark and comment begin.")]))
    blocks.append(d.Paragraph(children=[d.TextRun("Cross-paragraph bookmark ends; overlapping bookmark continues. "),
        d.RangeEnd.bookmark("CatalogBookmark"), d.RangeEnd.bookmark("OverlappingBookmark"), d.RangeEnd("cross-paragraph-review")]))
    comment = d.Comment([p("Structured comment: paragraph, table, image and hyperlink."), d.Table([d.TableRow([cell("Comment table")])]),
        d.Paragraph(children=[image("png", {"width": 18}), link("Comment external link")])], author="Structured reviewer", date=STAMP, initials="SR")
    blocks.append(d.Paragraph(children=[d.RangeStart.structured_comment("structured-review", comment),
        d.TextRun("Structured comment anchor: inspect the comment pane."), d.RangeEnd("structured-review")]))
    blocks.append(d.Paragraph(children=[d.TextRun("Run comment convenience anchor", comment_text="Run convenience comment", comment_author="Run reviewer")],
        comment_text="Paragraph convenience comment", comment_author="Paragraph reviewer"))
    blocks.append(d.Paragraph(children=[d.TextRun("Footnote reference"), d.NoteReference.footnote(0), d.TextRun("; endnote reference"), d.NoteReference.endnote(0)]))
    blocks.append(p("Note numbering: lower-Roman footnotes start at 3 each page; uppercase-letter endnotes start at 7 each section. Footnotes are requested beneath text and endnotes at section end."))
    blocks.append(p("Tracked text revisions: inserted text and deleted text retain review metadata. Tracking future edits is explicitly off."))
    blocks.append(d.Paragraph(children=[
        d.TextRun("Current: "),
        d.TextRun("inserted wording", revision=d.TextRevision("insertion", "Catalog editor", "2026-11-20T00:00:00Z")),
        d.TextRun("old wording", revision=d.TextRevision("deletion", "Catalog editor")),
    ]))
    blocks.append(p("Inline content control: rich text, alias Review caption, tag review-caption, ID 5001, content locked."))
    blocks.append(d.Paragraph(children=[
        d.TextRun("Review: "),
        d.InlineContentControl([d.TextRun("controlled caption", bold=True)],
                               alias="Review caption", tag="review-caption", lock="contentLocked", id=5001),
    ]))
    blocks.append(p("Block content control: a controlled paragraph and table share an alias, tag and ID 5002."))
    blocks.append(d.BlockContentControl([
        p("Controlled block paragraph"), d.Table([d.TableRow([cell("Controlled table cell")])]),
    ], alias="Review block", tag="review-block", lock="sdtLocked", id=5002))
    blocks.append(p("Plain-text control: one run, multiline enabled."))
    blocks.append(d.Paragraph(children=[
        d.InlineContentControl([d.TextRun("first line\nsecond line")],
                               tag="plain-review", text_type="plain", multi_line=True),
    ]))
    blocks.append(p("Drop-down control: Review status offers Pending and Accepted, with Accepted selected."))
    blocks.append(d.Paragraph(children=[
        d.InlineContentControl([d.TextRun("Accepted")], alias="Review status", tag="review-status",
            text_type="dropdown", items=[
                d.ContentControlListItem("Pending", "pending"),
                d.ContentControlListItem("Accepted", "accepted"),
            ], selected="accepted"),
    ]))
    blocks.append(p("Tracked text move: CatalogMove pairs a source and a destination."))
    for caption, kind in [("Move source: ", "move_source"), ("Move destination: ", "move_destination")]:
        blocks.append(d.Paragraph(children=[
            d.TextRun(caption),
            d.TextRun("relocated wording", revision=d.TextRevision(
                kind, "Catalog editor", "2026-11-20T00:00:00Z", "CatalogMove")),
        ]))
    blocks.append(p("Table content controls: one row and its cell have separate tags."))
    blocks.append(d.Table([
        d.TableRow([cell("Uncontrolled table cell")]),
        d.TableRow([d.TableCell([p("Controlled row and cell")],
            content_control=d.ContentControlMetadata(tag="review-cell", id=5004))],
            content_control=d.ContentControlMetadata(tag="review-row", id=5003)),
    ]))
    for instruction, label in [(d.FieldInstruction.page(), "PAGE"), (d.FieldInstruction.num_pages(), "NUMPAGES"),
            (d.FieldInstruction.reference("CatalogBookmark"), "REF CatalogBookmark"), (d.FieldInstruction.table_of_contents(), "TOC"),
            (d.FieldInstruction.raw(" DATE "), "raw DATE")]:
        for form in ["simple", "complex"]:
            blocks.append(d.Paragraph(children=[d.TextRun(f"Field {form} {label}: "), d.Field(instruction,
                [d.TextRun(f"[{label} cached placeholder]")], form=form, dirty=True, locked=False)]))
    for instruction, label, cache in [
        (d.FieldInstruction.raw(" TITLE "), "TITLE", "[saved title cache]"),
        (d.FieldInstruction.page(), "PAGE", "[saved page cache]"),
        (d.FieldInstruction.num_pages(), "NUMPAGES", "[saved page count cache]"),
    ]:
        blocks.append(d.Paragraph(children=[d.TextRun(f"Clean complex {label} field (stored text only): "),
            d.Field(instruction, [d.TextRun(cache)], form="complex", dirty=False, locked=True)]))
    blocks.append(d.Paragraph(children=[d.TextRun("Clean simple TITLE field (stored text only): "),
        d.Field(d.FieldInstruction.raw(" TITLE "), [d.TextRun("[saved simple title cache]")],
            form="simple", dirty=False, locked=True)]))
    blocks.append(d.Paragraph(children=[d.TextRun("Nested cached field (outer complex locked=true): "),
        d.Field(d.FieldInstruction.raw(" IF 1 = 1 "), [d.Field(d.FieldInstruction.page(), [d.TextRun("[nested PAGE cache]")])],
            form="complex", dirty=False, locked=True)]))
    blocks.append(heading("07 Inline images and explicit breaks"))
    for ext, label, size in [("png", "PNG width-only 48 pt (aspect retained)", {"width": 48}),
            ("jpg", "JPEG height-only 36 pt (aspect retained)", {"height": 36}), ("gif", "GIF both dimensions 48 x 24 pt", {"width": 48, "height": 24}),
            ("bmp", "BMP native density-derived size", None), ("tiff", "TIFF native density-derived size", None), ("zero", "PNG zero-DPI fallback size", None)]:
        blocks.append(p(f"Image: {label}; accessibility title/description/name authored."))
        blocks.append(d.Paragraph(children=[image(ext, size)]))
    blocks.append(d.Paragraph(children=[d.Hyperlink("https://example.com/image", [image("png", {"width": 24}), d.Tab(),
        d.TextRun("Linked image, tab and line break"), d.Break(), d.TextRun("Same PNG bytes are deduplicated in the package.")])]))
    blocks.append(p("Image crop and rotation: 10% left, 5% top, 20% right and 15% bottom; 30 degrees clockwise, horizontal flip on and vertical flip off."))
    blocks.append(d.Paragraph(children=[image("png", {"width": 60, "height": 40,
        "rotation": 30, "flip_horizontal": True, "flip_vertical": False, "crop": d.ImageCrop(10, 5, 20, 15)})]))
    blocks.append(p("Floating picture: column-relative horizontal offset 250 pt, page-relative bottom alignment, square wrapping on the largest side; gaps top 0, bottom 2, left 3, right 4 pt. Anchor locked; in-cell layout and overlap off."))
    blocks.append(d.Paragraph(children=[image("png", {"width": 42, "anchor": d.ImageAnchor(
        horizontal_reference="column", x=250, vertical_alignment="bottom", wrap="square", relative_height=4, wrap_side="largest",
        distance_top=0, distance_bottom=2, distance_left=3, distance_right=4,
        locked=True, layout_in_cell=False, allow_overlap=False,
    )})]))
    blocks.append(p("Floating picture: tight text wrapping around an authored triangular contour."))
    blocks.append(d.Paragraph(children=[image("png", {"width": 42, "anchor": d.ImageAnchor(
        x=360, y=160, wrap="tight", wrap_polygon=[(0, 0), (21600, 21600), (0, 21600)],
    )})]))
    blocks.append(p("Inline DrawingML shapes: a blue rectangle with text and a green ellipse with a dark outline."))
    blocks.append(p("Shape text style: blue rectangle, 14.25 pt white Arial text, bold explicitly false, italic true, centered horizontally and bottom anchored. Blank middle line preserved; ellipse has no text body."))
    blocks.append(d.Paragraph(children=[
        d.ShapeRun(96, 64, fill=(32, 80, 176), text="Blue\n\nText", text_format=d.ShapeTextFormat(
            font_size=14.25, bold=False, color=(255, 255, 255), alignment="center", vertical_alignment="bottom", italic=True, font="Arial")),
        d.ShapeRun(44, 32, geometry="ellipse", fill=(32, 144, 80), outline=d.ShapeOutline(1.5, (16, 48, 32))),
    ]))
    blocks.append(p("Standalone inline text box: 144 by 48 points, plain multiline DrawingML text, Arial 12 pt, bold explicitly false; no geometric fill or outline, no rich WordprocessingML story."))
    blocks.append(d.Paragraph(children=[d.ShapeRun(144, 48, geometry="text_box", text="Standalone\nText box",
        text_format=d.ShapeTextFormat(font="Arial", font_size=12, bold=False))]))
    blocks.append(d.Paragraph(children=[
        d.TextRun("Floating text box: 220 pt from the margin, 12 pt below its paragraph, square wrapping with a 6 pt gap on the left."),
        d.ShapeRun(108, 24, geometry="text_box", text="Floating note", anchor=d.ImageAnchor(
            horizontal_reference="margin", vertical_reference="paragraph",
            x=220, y=12, wrap="square", distance_left=6,
        )),
    ]))
    blocks.append(p("Inline column chart: North 8, South 13.5, West 5; one series without an embedded workbook."))
    blocks.append(d.Paragraph(children=[
        d.ColumnChartRun(288, 180, ["North", "South", "West"], [8, 13.5, 5]),
    ]))
    blocks.append(d.Paragraph(children=[
        d.TextRun("Inline equation: stacked fraction "), d.InlineFraction("1", "2"), d.TextRun("."),
    ]))
    blocks.append(p("Image from a named fixture (filename preserved), followed by async byte data with deferred size/alt text."))
    async def image_bytes() -> bytes:
        return (IMAGES / "sample.png").read_bytes()
    blocks.append(d.Paragraph(children=[d.ImageRun(IMAGES / "sample.png", type="png", transformation={"width": 24}),
        d.ImageRun(image_bytes, transformation=lambda: {"height": 24}, alt_text=lambda: {"description": "Deferred image accessibility"})]))
    for kind, name in [("line", "line"), ("textWrapping", "textWrapping"), ("page", "page"), ("column", "column")]:
        blocks.append(d.Paragraph(children=[d.TextRun(f"Before explicit {name} break"), d.Break(kind), d.TextRun(f"After explicit {name} break")]))
    return blocks


async def generate(output: pathlib.Path) -> bytes:
    """Save the catalog and its template; return deterministic final bytes."""
    seed = d.Paragraph(children=[d.TextRun("Template {{re"), d.TextRun("place}}: cross-run replacement.")])
    tagged_seed = d.Paragraph(children=[
        d.TextRun("Template plain-text control replacement: "),
        d.InlineContentControl([d.TextRun("old controlled value", bold=True)],
                               tag="template-control", lock="sdtLocked", text_type="plain"),
    ])
    revision_seed = d.Paragraph(children=[
        d.TextRun("Template revision action: "),
        d.TextRun("accepted template wording", revision=d.TextRevision("insertion", "Template editor")),
        d.TextRun("removed template wording", revision=d.TextRevision("deletion", "Template editor")),
    ])
    move_seed = d.Paragraph(children=[
        d.TextRun("Template accepted move: "),
        d.TextRun("moved template wording", revision=d.TextRevision("move_source", "Template editor", STAMP, "TemplateMove")),
        d.TextRun("destination: "),
        d.TextRun("moved template wording", revision=d.TextRevision("move_destination", "Template editor", STAMP, "TemplateMove")),
    ])
    template_path = output.with_suffix(".template.docx")
    await d.Document([d.Section([seed, p("Template retained paragraph: insertion appears before this."), tagged_seed, revision_seed, move_seed])], timestamp=STAMP,
        custom_properties={"Project": "Atlas", "Review status": "Pending", "Review complete": False},
        styles=[d.ParagraphStyleDefinition(name="Catalog Existing", bold=True),
            d.CharacterStyleDefinition(name="Catalog Existing Character", bold=True)]).save(template_path)
    blocks = [p("ALL FEATURES — visual inspection catalog"),
        p("Each sample names its requested feature. Field caches are placeholders; update fields in your viewer. Font fallback, pagination and conditional table-style activation depend on the viewer. Inspect comments, footnotes, endnotes and document properties too."),
        p("Document defaults: Calibri 11 pt, after spacing 4 pt, 1.1 line height. See template replacement at the start and the retained template paragraph after topic 08."),
        p("Template safety: this sample uses an unsigned template. Templates with an OPC signature origin are rejected before any output is written."),
        p("Custom document properties: Project (Atlas) is retained; Review status changes to Draft & review."),
        p("Boolean custom properties: Review complete changes from false to true; Published is explicitly false."),
        p("Template compatibility: unsupported mandatory namespaces in edited WordprocessingML are rejected."),
        p("Extended document properties: Company is Atlas & Co.; Manager is Taylor.")]
    blocks.extend(formatting_blocks())
    blocks.extend(table_blocks())
    blocks.extend(story_blocks())
    blocks.extend(javascript_blocks())
    blocks.append(heading("08 Authoring: ready, lazy, async, references, conditions and snapshot reuse"))
    blocks.append(p("Ready value: this paragraph was supplied immediately."))
    blocks.append(d.Paragraph(text=lambda: "Lazy value: this paragraph was produced by a factory."))
    async def async_text() -> str:
        return "Async value: this paragraph was produced by an awaitable."
    blocks.append(d.Paragraph(text=async_text))
    async def shared_text() -> str:
        return "Shared reference: computed once and used twice."
    shared = d.Paragraph(text=shared_text)
    blocks.extend([d.Paragraph(text=shared.deferred("text")), d.Paragraph(text=shared.deferred("text"))])
    blocks.append(d.Paragraph(text=d.Deferred(lambda: "Explicit Deferred: shared computation.")))
    blocks.append(d.Paragraph(text="Condition true: this paragraph is visible.", condition=True))
    def excluded() -> str:
        raise AssertionError("excluded producer must not execute")
    blocks.append(d.Paragraph(text=excluded, condition=False))
    blocks.append(p("Condition false: the excluded paragraph is absent and its producer did not execute."))
    reusable = await p("Resolved-child reuse: immutable paragraph used twice.").resolve()
    blocks.extend([reusable, reusable])
    inline = await d.TextRun("Resolved-inline reuse: immutable run used twice.").resolve()
    blocks.append(d.Paragraph(children=[inline, inline]))
    blocks.append(p("Header/footer distances: 720 and 360 twips from the page edges."))
    headers = {name: d.Header([d.Paragraph(children=[d.TextRun(f"Header {name}: "), link("owner-local external hyperlink"), image("png", {"width": 12})])])
               for name in ["default", "first", "even"]}
    footers = {name: d.Footer([d.Paragraph(children=[d.TextRun(f"Footer {name}: PAGE "), d.Field(d.FieldInstruction.page(), [d.TextRun("1")]),
        d.TextRun(" / NUMPAGES "), d.Field(d.FieldInstruction.num_pages(), [d.TextRun("1")])])]) for name in ["default", "first", "even"]}
    # The experimental layout fixture isolates these borders from other section features.
    blocks.append(p("Page borders: navy single top/bottom and gray dashed left/right; first page, offset from page, behind text."))
    horizontal = d.PageBorder("single", 12, 6, (32, 48, 96))
    vertical = d.PageBorder("dashed", 8, 4, (96, 96, 96))
    blocks.append(p("Document page settings: mirrored margins enabled, top gutter explicitly off."))
    first = d.Section(blocks, properties=d.SectionProperties(page_size={"width": 7772400, "height": 10058400},
        page_orientation="portrait", page_margins={"top": 914400, "bottom": 914400, "left": 914400, "right": 914400, "header": 457200, "footer": 228600},
        page_borders=d.PageBorders(horizontal, vertical, horizontal, vertical, offset_from="page", display="firstPage", z_order="back"),
        title_page=True, bidi=False, rtl_gutter=False), headers=headers, footers=footers)
    sections = [first]
    for i, kind in enumerate(["nextPage", "nextColumn", "continuous", "evenPage", "oddPage"]):
        valign = ["top", "center", "bottom", "both", "top"][i]
        flag = str(i % 2 == 1).lower()
        restart = ["newPage", "newSection", "continuous", None, None][i]
        line_numbering_label = (f"Line numbering: every 5 lines, start=0, distance=240 twips, restart={restart}."
                                if restart else
                                "Line numbering: clear previous section settings." if i == 4 else
                                "Line numbering: preserve previous section settings.")
        grid_mode = ["default", "lines", "linesAndChars", "snapToChars", None][i]
        grid_label = (f"Document grid: mode={grid_mode}, line pitch=360 twips, character pitch delta=-4096."
                      if grid_mode else "Document grid: preserve previous section settings.")
        sections.append(d.Section([
            p(f"09 Section: break={kind}; landscape; 2 columns with separator; page numbering lowerRoman starts at {i+1}; vertical alignment={valign}; section bidi={flag}; rtl_gutter={flag}."),
            p(line_numbering_label),
            d.Paragraph(text="Paragraph layout: contextual spacing enabled, mirrored indents explicitly off.",
                        contextual_spacing=True, mirror_indents=False),
            p(grid_label),
            d.Paragraph(children=[d.TextRun("Grid snapping: paragraph enabled, run explicitly off.", snap_to_grid=False)],
                        snap_to_grid=True),
            d.Paragraph(text="Paragraph line numbers: suppressed.", suppress_line_numbers=True),
            d.Paragraph(text="Paragraph line numbers: suppression explicitly off.", suppress_line_numbers=False),
            p("Section layout request: physical margins remain unchanged. Gutter placement does not create a gutter amount. This is the first column."),
            d.Paragraph(children=[d.Break("column"), d.TextRun("This follows a column break in the section sample.")])],
            properties=d.SectionProperties(type=kind, page_orientation="landscape", columns={"count": 2, "space": 360, "separator": True},
                page_numbering={"start": i+1, "format": "lowerRoman"},
                document_grid=d.DocumentGrid(grid_mode, 360, -4096) if grid_mode else None,
                line_numbering=(d.LineNumbering(5, 0, 240, restart) if restart else
                                d.LineNumbering(clear=True) if i == 4 else None), vertical_align=valign, title_page=False, bidi=i % 2 == 1, rtl_gutter=i % 2 == 1)))
    notes = [d.Note.footnote(0, [p("Footnote body: rich paragraph, table, image and external hyperlink."),
        d.Table([d.TableRow([cell("Footnote table")])]),
        d.Paragraph(children=[image("png", {"width": 18}), link("Footnote external link")]),
        d.Paragraph(children=[d.TextRun("Footnote hard break: first row."), d.Break(),
            d.TextRun("Second row in the same note paragraph.")])]),
        d.Note.endnote(0, [p("Endnote body: this is an endnote, distinct from footnote id=0.")])]
    bullet_levels = [d.NumberingLevel(0, 1, "bullet", "•")]
    numbering = [d.NumberingDefinition(60, [d.NumberingLevel(level, 1, "lowerRoman" if level == 1 else "decimal", f"%{level+1}.", is_legal=True if level == 2 else None, suffix="tab" if level == 2 else None, restart=0 if level == 2 else None, alignment=["left", "center", "right", "start", "end"][level] if level < 5 else None, label_format=d.RunDefaults(bold=True) if level == 0 else None, paragraph_format=d.ParagraphDefaults(left_indent=24, first_line_indent=-12) if level == 0 else None, paragraph_style="Heading 1" if level == 0 else None) for level in range(9)],
        start_overrides=[d.NumberingStartOverride(0, 7), d.NumberingStartOverride(8, 0)],
        level_overrides=[d.NumberingLevel(1, 4, "upperRoman", "(%2)", is_legal=True, suffix="nothing", restart=1, alignment="start"), d.NumberingLevel(0, 3, "lowerLetter", "%1)", is_legal=False, suffix="space", restart=0, alignment="end", label_format=d.RunDefaults(bold=False, italic=True), paragraph_format=d.ParagraphDefaults(left_indent=36), paragraph_style="Heading 2")]),
        d.NumberingDefinition(61, bullet_levels, abstract_id=100),
        d.NumberingDefinition(62, bullet_levels, start_overrides=[d.NumberingStartOverride(0, 4)], abstract_id=100),
        d.NumberingDefinition(63, abstract_id=101, inherit_style="Catalog Bullets"),
        d.NumberingDefinition(64, [d.NumberingLevel()], abstract_id=102),
        d.NumberingDefinition(65, [d.NumberingLevel()], abstract_id=103)]
    document = d.Document(sections, timestamp=STAMP, creator="DOCX inspection catalog", title="All features visual inspection",
        subject="Rust/Python/JavaScript byte parity", description="Labeled functionality samples; not a rendering guarantee", keywords="docx,visual,parity",
        category="Examples", comments="Core metadata comments", version="1.0", comment_author="Catalog reviewer",
        custom_properties={"Review status": "Draft & review", "Review complete": True, "Published": False},
        company="Atlas & Co.", manager="Taylor",
        defaults=d.DocumentDefaults(run=d.RunDefaults(font="Calibri", size=11),
            paragraph=d.ParagraphDefaults(spacing_after=4, line_height=d.LineHeight.multiple(1.1)),
            mirror_margins=True, gutter_at_top=False, track_revisions=False,
            footnote_position="beneathText", endnote_position="sectEnd",
            footnote_numbering=d.NoteNumbering(3, "eachPage", "lowerRoman"),
            endnote_numbering=d.NoteNumbering(7, "eachSect", "upperLetter")),
        styles=[*styles(), d.NumberingStyleDefinition("Catalog Bullets", 61)], numbering=numbering, notes=notes)
    snapshot = await document.resolve()
    options = rocx.RenderOptions(timestamp=STAMP, profile="transitional",
        read_limits=rocx.ReadLimits(max_parts=10000, max_part_bytes=67108864, max_expanded_bytes=268435456))
    template = d.DocumentTemplate(template_path, replacements={"{{replace}}": "REPLACED"}, paragraph_index=1,
        scope="supported_stories", content_control_replacements={"template-control": "updated controlled value"},
        text_revision_action="accept")
    data = await snapshot.to_bytes(template, options=options)
    assert data == await snapshot.to_bytes(template, options=options)
    await snapshot.save(output, template, options=options)
    imported = ImportedDocument.open(data)
    styled = imported.preview([], style_edits=[
        StyleEdit.add(d.ParagraphStyleDefinition(name="Catalog Imported Child", base_style="Catalog Base")),
        StyleEdit.patch(imported.style_anchor("CatalogBase"), italic=True),
        StyleEdit.field(imported.style_anchor("Regionfirst_row"), "b", None, region="firstRow"),
        StyleEdit.field(imported.style_anchor("Regionfirst_row"), "lang.eastAsia", "ko-KR", region="firstRow"),
        StyleEdit.region(imported.style_anchor("Regionlast_row"), "lastRow", d.TableSectionFormat(italic=True)),
        StyleEdit.add(d.NumberingStyleDefinition(name="Catalog Imported List", numbering_id=60)),
    ])
    assert any(s.id == "CatalogImportedChild" and s.based_on == "CatalogBase"
               for s in ImportedDocument.open(styled.to_docx()).styles.styles)
    assert any(s.name == "Catalog Bullets" and s.kind == "numbering" and s.id
               for s in imported.styles.styles)
    revisions = [node for block in imported.body for node in getattr(block, "inline_structure", [])
                 if getattr(node, "author", None) == "Catalog editor"]
    for kind, text in [("insertion", "inserted wording"), ("deletion", "old wording")]:
        revision, = (r for r in revisions if r.kind == kind and r.children[0].items[0].value == text)
        assert imported.inline_at(revision.children[0].anchor).items[0].value == text
    controls = [block for block in imported.body if getattr(block, "tag", None) == "review-block"]
    assert len(controls) == 1
    assert (controls[0].alias, controls[0].lock) == ("Review block", "sdtLocked")
    entries = imported.entry_stories
    assert {e.kind for e in entries if e.id == "0"} >= {"footnote", "endnote"}
    review, = (e for e in entries if e.author == "Structured reviewer")
    assert review.kind == "comment" and review.initials == "SR"
    review_run = review.blocks[0].inline_structure[0]
    assert imported.inline_at(review_run.anchor).items[0].value.startswith("Structured comment:")
    entries_output = data
    for kind in ("footnote", "endnote", "comment"):
        source = ImportedDocument.open(entries_output)
        entry = next(e for e in source.entry_stories if e.kind == kind and
                     (e.author == "Structured reviewer" if kind == "comment" else e.id == "0"))
        entry_run = next(n for n in entry.blocks[0].inline_structure if isinstance(n, ImportedRun) and
                   len(n.items) == 1 and n.items[0].kind == "text")
        label = f"Edited {kind} entry"
        source = ImportedDocument.open(source.edit_story_text(entry.part_name, [RunTextEdit(entry_run.anchor, label)]))
        entry = next(e for e in source.entry_stories if e.kind == kind and e.id == entry.id)
        entry_run = next(n for n in entry.blocks[0].inline_structure if isinstance(n, ImportedRun) and
                         n.items and n.items[0].kind == "text" and n.items[0].value == label)
        review_link = await d.Hyperlink("https://example.com/entry-review", [d.TextRun("Review link")]).resolve()
        entries_output = source.edit_entry_inlines(entry.part_name, [InlineEdit.insert_after(entry_run.anchor, review_link)])
        source = ImportedDocument.open(entries_output)
        entry = next(e for e in source.entry_stories if e.kind == kind and e.id == entry.id)
        link_run = next(n.children[0] for n in entry.blocks[0].inline_structure if isinstance(n, ImportedHyperlink)
                        and n.children[0].items[0].value == "Review link")
        entries_output = source.edit_run_format([InlineEdit.patch_format(link_run.anchor, size=13.5)], owner_part=entry.part_name)
    output.with_suffix(".entry-text.docx").write_bytes(entries_output)
    owner = next(e.part_name for e in entries if e.kind == "footnote")
    note_body = next(p for p in imported.body if getattr(p, "text", None) == "Footnote reference; endnote reference")
    created = imported.edit_note_reference(owner, note_body.inline_structure[0].anchor, "create", id=47, text="Lifecycle note")
    appended = ImportedDocument.open(created).edit_entry(owner, "47", "insertParagraph", index=1, value="Second note paragraph")
    lifecycle = ImportedDocument.open(appended).edit_entry(review.part_name, review.id, "initials", value="ED")
    output.with_suffix(".entry-edits.docx").write_bytes(lifecycle)
    inline_block, = (block for block in imported.body
                     if getattr(block, "text", None) == INLINE_LABEL + "".join(INLINE_LINK_RUNS))
    label, inline_link = inline_block.inline_structure
    nodes = [n for b in imported.body for n in getattr(b, "inline_structure", ())]
    def drawings(kind):
        return [n.anchor for n in nodes if isinstance(n, ImportedRun) and n.drawing and n.drawing.kind == kind]
    fraction = next(n for n in nodes if isinstance(n, ImportedFraction) and (n.numerator, n.denominator) == ("1", "2"))
    edits = [InlineEdit.set_drawing_description(drawings("image")[0], "Edited picture"),
             InlineEdit.set_image_asset(drawings("image")[1], await image("gif").resolve()),
             InlineEdit.patch_drawing(drawings("shape")[2], "size", await d.ShapeRun(75, 25).resolve()),
             InlineEdit.replace(drawings("shape")[0], await image("png").resolve()),
             InlineEdit.remove_object(drawings("shape")[1]),
             InlineEdit.replace(drawings("chart")[0], await d.ShapeRun(40, 20, text="Edited shape").resolve()),
             InlineEdit.insert_after(label.anchor, await d.ColumnChartRun(120, 80, ["Edited"], [9]).resolve()),
             InlineEdit.replace(fraction.anchor, await d.InlineFraction("3", "7").resolve())]
    object_edit = imported.preview([], inline_edits=edits)
    assert len(object_edit.inline_changes) == 8
    next_doc = ImportedDocument.open(object_edit.to_docx())
    chart = next(n for b in next_doc.body for n in getattr(b, "inline_structure", ())
                 if isinstance(n, ImportedRun) and n.drawing and n.drawing.kind == "chart")
    assert next_doc.chart_series(chart.anchor) == (["Edited"], [9.])
    shape = next(n for b in next_doc.body for n in getattr(b, "inline_structure", ())
                 if isinstance(n, ImportedRun) and n.drawing and n.drawing.shape_text == "Edited shape")
    fork = next_doc.preview([], inline_edits=[
        InlineEdit.patch_drawing(chart.anchor, "chartSeries", await d.ColumnChartRun(120, 80, ["Final", "Revised"], [12, 8]).resolve()),
        InlineEdit.patch_drawing(shape.anchor, "shapeGeometry", await d.ShapeRun(10, 10, geometry="ellipse").resolve())])
    after = ImportedDocument.open(fork.to_docx())
    site = next(s for s in after.control_sites if s.context == "block" and s.text == EDIT_LABEL)
    wrapped = ImportedDocument.open(after.preview_wrap_control(site, "object-sibling").to_docx())
    note = next(e for e in wrapped.entry_stories if e.kind == "footnote" and e.id == "0")
    note_run = next(n for n in note.blocks[0].inline_structure if isinstance(n, ImportedRun) and
               len(n.items) == 1 and n.items[0].kind == "text")
    output.with_suffix(".objects.docx").write_bytes(wrapped.edit_entry_inlines(note.part_name, [
        InlineEdit.insert_after(note_run.anchor, await image("png").resolve())]))
    replacement = "Imported editor: replaced this run by its anchor. "
    inserted_paragraph = await d.Paragraph(text="Imported editor: inserted paragraph.").resolve()
    targets = [block for block in imported.body if getattr(block, "text", None) == EDIT_LABEL]
    assert len(targets) == 1
    assert [(item.kind, item.value) for item in targets[0].inline_items] == [
        ("text", EDIT_LABEL),
    ]
    assert imported.core_title == "All features visual inspection" and imported.default_alignment is None
    assert imported.document_defaults["sizeHalfPoints"] == 22
    assert any((s.abstract_id, s.level, s.start) == (100, 0, 1) for s in imported.abstract_starts)
    assert {(c.context, c.id) for c in imported.controls} >= {
        ("inline", "5001"), ("block", "5002"), ("row", "5003"), ("cell", "5004")}
    caption, = (c for c in imported.controls if c.id == "5001")
    from rocx.editor import ControlProperties
    status, = (c for c in imported.controls if c.tag == "review-status")
    pending = ImportedDocument.open(imported.preview_control_choice(status.anchor, "pending").to_docx())
    site, = (s for s in pending.control_sites if s.context == "block" and s.text == EDIT_LABEL)
    wrapped = ImportedDocument.open(pending.preview_wrap_control(site, "workflow").to_docx())
    workflow, = (c for c in wrapped.controls if c.tag == "workflow")
    qualified = wrapped.preview_replace_control(workflow.anchor, ControlProperties(
        alias="Imported plain-text sample", text_type="plain", multi_line=False)).to_docx()
    plain = ImportedDocument.open(qualified)
    sample, = (c for c in plain.controls if c.alias == "Imported plain-text sample")
    assert sample.tag is None and sample.kind == "text"
    plain.preview_unwrap_control(sample.anchor)
    output.with_suffix(".controls.docx").write_bytes(qualified)
    preview = imported.preview([], text_ranges=[TextRangeEdit(targets[0].anchor, 0, 8, "Ranged 📝")],
                               style_edits=[StyleEdit.add(d.NumberingStyleDefinition("Reviewed List", 9049))],
                               text_insertions=[TextInsertion(targets[0].anchor, 8, " + point")],
                               resources=[ResourceEdit.core_title("Edited resource sample"),
                                          ResourceEdit.core_subject("Imported resource edits"),
                                          ResourceEdit.metadata("comments", "Reviewed numbering"),
                                          ResourceEdit.metadata("creator", "Review team"),
                                          ResourceEdit.metadata("manager", "Review lead"),
                                          ResourceEdit.custom_property("Reviewed", False),
                                          ResourceEdit.replace_abstract(102, [d.NumberingLevel(start=3, format="upperLetter", text="%1)")]),
                                          ResourceEdit.abstract_level(103, 0, d.NumberingLevel(start=4, format="upperRoman")),
                                          ResourceEdit.relink_instance(64, 100),
                                          ResourceEdit.replace_instance(d.NumberingDefinition(65, abstract_id=103, start_overrides=[d.NumberingStartOverride(0, 12)])),
                                          ResourceEdit.abstract_level(100, 1, d.NumberingLevel(level=1, text="%2.", paragraph_style="Heading 2")),
                                          ResourceEdit.story_paragraph_numbering(imported.story_paragraph_anchor(review.part_name, 0, review.id), (9049, 0)),
                                          ResourceEdit.default_alignment("center"),
                                          ResourceEdit.document_default("bold", False),
                                          ResourceEdit.document_default("footnoteStart", 5),
                                          ResourceEdit.document_default("afterTwips", None),
                                          ResourceEdit.abstract_start(100, 0, 7),
                                          ResourceEdit.add_abstract(9048, [d.NumberingLevel(start=2)]),
                                          ResourceEdit.instance_level(9049, 0, d.NumberingLevel(format="lowerRoman", text="(%1)")),
                                          ResourceEdit.add_instance(9049, 9048),
                                          ResourceEdit.instance_start(9049, 0, 6),
                                          ResourceEdit.paragraph_numbering(targets[0].anchor, (9049, 0))],
                               controls=[ControlEdit(caption.anchor, alias="Imported editor caption")],
                               run_text=[RunTextEdit(label.anchor, replacement)],
                               paragraph_insertions=[ParagraphInsertion(inline_block.anchor, inserted_paragraph)])
    assert preview.paragraph_insertions == [
        next(i for i, block in enumerate(imported.body)
             if getattr(block, "text", None) == INLINE_LABEL + "".join(INLINE_LINK_RUNS))
    ]
    assert any(c.before == INLINE_LABEL for c in preview.run_text_changes)
    assert label.italic is None
    whole = imported.preview([], inline_edits=[InlineEdit.set_toggle(label.anchor, "italic", True),
        InlineEdit.patch_format(label.anchor, size=12.5, clear=["font_east_asia"]),
        InlineEdit.insert_after(inline_link.anchor, await d.TextRun("Imported editor: inserted paragraph.").resolve())])
    assert whole.inline_changes[-1][1] == 1
    field = await d.Field(d.FieldInstruction.page(), [d.TextRun("sample cache")]).resolve()
    sample = ImportedDocument.open(imported.preview([], inline_edits=[
        InlineEdit.insert_after(label.anchor, field),
        InlineEdit.hyperlink_tooltip(inline_link.anchor, "Catalog link")]).to_docx())
    sample_para = next(p for p in sample.body if getattr(p, "text", "").startswith(INLINE_LABEL))
    assert sample.field_at(sample_para.anchor, 1).instruction == " PAGE "
    from rocx.editor import FieldEdit, PairedRangeEdit
    left, _, right = sample_para.inline_structure
    marked = sample.preview([], fields=[FieldEdit.patch(sample_para.anchor, 1, "dirty", True)],
        paired_ranges=[PairedRangeEdit(842901, "CatalogEditorRange", (left.anchor, right.anchor))],
        inline_edits=[InlineEdit.hyperlink_history(right.anchor, True)]).to_docx()
    assert any(m.name == "CatalogEditorRange" for m in ImportedDocument.open(marked).body_range_markers)
    removal = imported.preview([], run_removals=[label.anchor])
    assert removal.run_removals[0].before == INLINE_LABEL
    edited_bytes = preview.to_docx()
    resource_result = ImportedDocument.open(edited_bytes)
    numbering: ImportedNumberingCatalog = resource_result.numbering_catalog
    owner, = (a for a in numbering["abstracts"] if a["abstract_id"] == 100)
    assert owner["style_link"] == "CatalogBullets" and owner["levels"][1]["paragraph_style"] == "Heading2"
    assert any(a["abstract_id"] == 101 and a.get("num_style_link") == "CatalogBullets" and not a["levels"]
               for a in numbering["abstracts"])
    assert next(i for i in numbering["instances"] if i["num_id"] == 61)["style_ids"] == ["CatalogBullets"]
    assert resource_result.metadata_field("manager") == "Review lead" and resource_result.custom_property("Reviewed") is False
    output.with_suffix(".run-text.docx").write_bytes(edited_bytes)
    assert isinstance(label, ImportedRun) and isinstance(inline_link, ImportedHyperlink)
    assert [(item.kind, item.value) for item in label.items] == [("text", INLINE_LABEL)]
    assert inline_link.bookmark == "CatalogBookmark" and inline_link.relationship_id is None
    assert imported.inline_at(inline_link.anchor).anchor == inline_link.anchor
    for child, text in zip(inline_link.children, INLINE_LINK_RUNS, strict=True):
        assert isinstance(child, ImportedRun)
        assert [(item.kind, item.value) for item in child.items] == [("text", text)]
        assert imported.inline_at(child.anchor).anchor == child.anchor
    table = d.Table([d.TableRow([
        d.TableCell([run("Imported editor table: bold label", bold=True)]),
        d.TableCell([d.Paragraph(children=[d.TextRun("Fixed-width "), d.TextRun("second column")])]),
    ])], column_widths=[2160, 2160], layout="fixed")
    resolved_table = await table.resolve()
    insertion = TableInsertion(targets[0].anchor, resolved_table)
    preview = imported.preview([ParagraphAlignmentEdit(targets[0].anchor, "center")],
                               table_insertions=[insertion])
    edited = preview.to_docx()
    # Typed physical-table readback from the edited original package.
    reopened = ImportedDocument.open(edited)
    table_index = preview.insertions[0].after_body_index + 1
    inserted = reopened.body[table_index]
    first, second = inserted.children[0].children
    first_block = first.blocks[0]
    assert [(item.kind, item.value) for item in first_block.inline_items] == [
        ("text", "Imported editor table: bold label"),
    ]
    first_run, = first_block.inline_structure
    prefix, suffix = second.blocks[0].inline_structure
    assert all(isinstance(node, ImportedRun) for node in (first_run, prefix, suffix))
    assert [[item.value for item in node.items] for node in (prefix, suffix)] == [
        ["Fixed-width "], ["second column"],
    ]
    assert first_run.anchor != prefix.anchor
    assert reopened.inline_at(suffix.anchor).anchor == suffix.anchor
    reopened_again = ImportedDocument.open(edited)
    other_cell = reopened_again.body[table_index].children[0].children[1]
    assert other_cell.blocks[0].inline_structure[1].anchor != suffix.anchor
    # Layout sample: change the direct layout while preserving grid widths.
    assert inserted.layout == "fixed" and inserted.grid_widths == [2160, 2160]
    layout = reopened.preview([], table_structure=[TableStructureEdit.layout(inserted.anchor, "autofit")])
    adjusted = ImportedDocument.open(layout.to_docx()).body[table_index]
    assert adjusted.layout == "autofit" and adjusted.grid_widths == inserted.grid_widths
    # Direct property sample: clear a single grid width.
    cleared = reopened.preview([], table_structure=[TableStructureEdit.patch_property(inserted.anchor, "width", None, column=1)])
    partial = ImportedDocument.open(cleared.to_docx()).body[table_index]
    assert partial.grid_widths == [2160, None] and partial.properties["layout"] == {"type": "fixed"}
    # Physical-owner sample: clear the nested 1440-twip table's direct layout.
    nested = next(t for t in reopened.part_tables() if t.depth == 1 and t.grid_widths == [1440])
    nested_copy = reopened.edit_part_tables(nested.part_name, [TableStructureEdit.layout(nested.anchor, None)])
    assert "layout" not in next(t for t in ImportedDocument.open(nested_copy).part_tables() if t.path == nested.path).properties
    # Structural sample: append an empty row to this original table.
    appended = reopened.preview([], table_structure=[TableStructureEdit.insert_row(inserted.anchor, 1)])
    assert len(ImportedDocument.open(appended.to_docx()).body[table_index].children) == 2
    cell_preview = reopened.preview([], cell_alignments=[CellAlignmentEdit(inserted.anchor, 0, 0, "center")])
    assert len(cell_preview.cell_alignment_changes) == 1
    output.with_suffix(".edited.docx").write_bytes(cell_preview.to_docx())

    # Inspect inherited header/footer slots before editing the default header.
    header_paragraph = d.Paragraph(children=[
        d.TextRun(HEADER_INLINE_LABEL),
        d.Hyperlink("https://example.invalid/catalog-header",
                    [d.TextRun(text) for text in HEADER_LINK_RUNS]),
    ])
    variants = ("default", "first", "even")
    headers = {"default": d.Header([header_paragraph])}
    headers.update({variant: d.Header([p(f"Story inspection: {variant} header")])
                    for variant in variants[1:]})
    footers = {variant: d.Footer([p(f"Story inspection: {variant} footer")])
               for variant in variants}
    source = d.Document([
        d.Section([p(HEADER_BATCH_LABEL)],
                  headers=headers, footers=footers),
        d.Section([p("Header image scope: second section shares the same header.")]),
    ], timestamp=STAMP)
    source_bytes = await (await source.resolve()).to_bytes()
    output.with_suffix(".header-source.docx").write_bytes(source_bytes)
    header_doc = ImportedDocument.open(source_bytes)
    target = header_doc.body[2].anchor
    layout = header_doc.preview_layout([LayoutEdit.paragraph(target, "space_after", 180),
                                        LayoutEdit.section(header_doc.sections[1].anchor, "grid_pitch", 360)])
    assert ImportedDocument.open(layout.to_docx()).sections[1].layout["grid_pitch"] == 360
    split = header_doc.preview([], block_edits=[BlockEdit.split_section(header_doc.sections[1].anchor, 1)])
    divided = ImportedDocument.open(split.to_docx())
    assert len(divided.sections) == 3
    merged = divided.preview([], block_edits=[BlockEdit.merge_section(divided.sections[1].anchor)])
    assert len(ImportedDocument.open(merged.to_docx()).sections) == 2
    addition = header_doc.preview_tracked_paragraph(target, "insertBefore", "Reviewer", text="Review this paragraph.", date=STAMP)
    pending = ImportedDocument.open(addition.to_docx())
    assert pending.body[2].mark_revision.kind == "insertion"
    reviewed = pending.preview_paragraph_revision(pending.body[2].anchor, "reject")
    assert len(ImportedDocument.open(reviewed.to_docx()).body) == len(header_doc.body)
    payload = await p("Block editor: replacement paragraph.").resolve()
    for edit in (BlockEdit.replace(target, payload), BlockEdit.remove(target),
                 BlockEdit.replace_section(target, [payload]), BlockEdit.keep_with_next(target, True),
                 BlockEdit.paragraph_flag(target, "keep_together", True),
                 BlockEdit.section_flag(target, "rtl_gutter", True), BlockEdit.section_type(target, "evenPage")):
        assert header_doc.preview([], block_edits=[edit]).block_changes == [2]
    assert [(s.body_start, s.body_end) for s in header_doc.sections] == [(0, 2), (2, 3)]
    # Tracked replacement and paired move are independent opt-in previews.
    start, after = (header_doc.body[i].inline_structure[0].anchor for i in (0, 2))
    proposal = header_doc.preview_tracked_bold(start, True, "Reviewer", STAMP)
    assert ImportedDocument.open(proposal.to_docx()).body[0].inline_structure[0].property_revision.author == "Reviewer"
    tracked = header_doc.preview_tracked_text(start, "replace", "Reviewer", text="Reviewed label", date=STAMP)
    assert ImportedDocument.open(tracked.to_docx()).body[0].text == ""
    moved = header_doc.preview_tracked_move(start, after, "CatalogMove", "Reviewer", STAMP)
    pair = ImportedDocument.open(moved.to_docx())
    restored = pair.preview_revision(pair.body[0].inline_structure[1].anchor, "reject",
                                     paired=pair.body[2].inline_structure[2].anchor)
    assert ImportedDocument.open(restored.to_docx()).body[0].text == HEADER_BATCH_LABEL
    first, target = header_doc.default_headers
    assert target.section_index == 1 and target.inherited and first.part_name == target.part_name
    empty, paragraph = target.blocks
    assert not empty.inline_structure
    assert [(item.kind, item.value) for item in paragraph.inline_items] == [
        ("text", text) for text in (HEADER_INLINE_LABEL, *HEADER_LINK_RUNS)
    ]
    label, header_link = paragraph.inline_structure
    assert isinstance(label, ImportedRun) and isinstance(header_link, ImportedHyperlink)
    assert header_link.relationship_id is not None
    assert header_link.anchor == first.blocks[1].inline_structure[1].anchor
    assert header_doc.inline_at(label.anchor).anchor == label.anchor
    assert header_doc.inline_at(header_link.anchor).anchor == header_link.anchor
    assert all(isinstance(run, ImportedRun) for run in header_link.children)
    assert [[item.value for item in header_doc.inline_at(run.anchor).items]
            for run in header_link.children] == [[text] for text in HEADER_LINK_RUNS]
    stories = header_doc.stories
    rich = await d.Paragraph(children=[d.Hyperlink("https://example.com/story-block", [d.TextRun("Story block link")])]).resolve()
    footer_slot = (1, "footer", "first")
    created = ImportedDocument.open(header_doc.edit_story_reference(*footer_slot, "create", blocks=[rich]))
    new_part = next(s.part_name for s in created.stories if (s.section_index,s.kind,s.variant) == footer_slot)
    removed = ImportedDocument.open(created.edit_story_reference(*footer_slot, "remove"))
    linked = ImportedDocument.open(removed.edit_story_reference(*footer_slot, "link", part_name=new_part))
    output.with_suffix(".story-blocks.docx").write_bytes(linked.edit_story_blocks(
        linked.default_headers[0].anchor, "section_local", 2, 0, [resolved_table, rich]))
    assert [(s.section_index, s.kind, s.variant, s.inherited) for s in stories] == [
        (index, kind, variant, bool(index))
        for index in range(2) for kind in ("header", "footer") for variant in variants
    ]
    for explicit, inherited in zip(stories[:6], stories[6:], strict=True):
        assert explicit.part_name == inherited.part_name
        first_run = explicit.blocks[1].inline_structure[0]
        second_run = inherited.blocks[1].inline_structure[0]
        assert first_run.anchor == second_run.anchor == header_doc.inline_at(second_run.anchor).anchor
    assert stories[0].blocks[1].inline_structure[0].anchor == label.anchor
    resolved_image = await image("png").resolve()
    footer = stories[-1]
    changed = ImportedDocument.open(header_doc.edit_story_text(footer.part_name, [
        RunTextEdit(footer.blocks[1].inline_structure[0].anchor, "Edited shared even footer")]))
    edit = HeaderImageEdit(changed.stories[-1].anchor, resolved_image, mode="section_local")
    output.with_suffix(".footer-even.docx").write_bytes(changed.preview_header_image(edit).to_docx())
    first_page = next(s for s in stories if (s.section_index, s.kind, s.variant) == (1, "header", "first"))
    for mode, suffix in (("shared", ".header-first-shared.docx"),
                         ("section_local", ".header-first-local.docx")):
        first_preview = header_doc.preview_header_image(HeaderImageEdit(first_page.anchor, resolved_image, mode=mode))
        assert first_preview.change.affected_sections == ([0, 1] if mode == "shared" else [1])
        output.with_suffix(suffix).write_bytes(first_preview.to_docx())
    body_target = header_doc.body[0]
    assert body_target.text == HEADER_BATCH_LABEL
    for mode, suffix in [("shared", ".header-shared.docx"),
                         ("section_local", ".header-local.docx")]:
        edit = HeaderImageEdit(target.anchor, resolved_image, mode=mode)
        preview = header_doc.preview(
            [ParagraphAlignmentEdit(body_target.anchor, "center")],
            table_insertions=[TableInsertion(body_target.anchor, resolved_table)],
            header_images=[edit],
        )
        assert preview.header_changes[0].affected_sections == ([0, 1] if mode == "shared" else [1])
        output.with_suffix(suffix).write_bytes(preview.to_docx())
    return data


if __name__ == "__main__":
    if len(sys.argv) == 4 and sys.argv[1] == "--guarded-bold":
        document = ImportedDocument.open(pathlib.Path(sys.argv[2]).read_bytes())
        target = document.body[0].anchor
        data = document.preview_guarded_formatting(target, 1, 5, "bold", True)
        if data is not None:
            pathlib.Path(sys.argv[3]).write_bytes(data)
    elif len(sys.argv) == 4 and sys.argv[1] == "--text-copy":
        # Companion sample: deliberately rebuild a new DOCX without anchors.
        model = editor_demo.open_docx(pathlib.Path(sys.argv[2]).read_bytes())
        pathlib.Path(sys.argv[3]).write_bytes(editor_demo.export_docx(model))
    else:
        asyncio.run(generate(pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else "examples/all_features-python.docx")))
