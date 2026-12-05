"""Run with an installed checkout build of rocx-layout (see the crate README)."""
import json
import argparse
import os
import re
import subprocess
import tempfile
from pathlib import Path
from io import BytesIO
from zipfile import ZipFile

from rocx_layout import LayoutSession, PageSpec, plain_section

TESTS = Path(__file__).resolve().parent
FONT = TESTS / "fonts/DejaVuSans-subset.ttf"


def native_output(target, example, *args, font=FONT):
    return subprocess.check_output(
        ["cargo", "run", "--quiet", "--locked", "-p", "rocx-layout", "--example", example, "--", font, *args],
        cwd=TESTS.parents[2],
        env={**os.environ, "CARGO_TARGET_DIR": target},
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--native", action="store_true", help="Compare full native geometry and edited DOCX bytes")
    parser.add_argument("grid_json", nargs="?", type=Path, help="Compare a pre-generated fixed-grid result")
    args = parser.parse_args()
    if args.native:
        # Independent installed-consumer qualification: don't reuse checkout
        # artifacts for the native oracle. One scratch for all examples.
        preferred = Path("/tmp/opencode")
        with tempfile.TemporaryDirectory(prefix="rocx-layout-oracles.", dir=preferred if preferred.is_dir() else None) as target:
            check(args, target)
    else:
        check(args, None)


def check(args, target):
    session = LayoutSession(FONT.read_bytes(), 12 * 64)
    paragraphs = ["hello", "hello"]
    first = session.layout(paragraphs, 20_000, 1)
    assert first.page_count == 2
    assert first.reuse == (1, 1, 0)
    if args.native or args.grid_json:
        native = json.loads(native_output(target, "pages") if args.native else args.grid_json.read_bytes())
        assert [json.loads(first.page_json(i)) for i in range(first.page_count)] == native
    [(placement, line)] = json.loads(first.page_json(1))
    assert placement == {"paragraph": 1, "line": 0}
    assert line["glyphs"] and first.hit_row(1, 0, line["width"]) == (1, 5)
    assert {glyph["font_slot"] for glyph in line["glyphs"]} == {0}
    second = session.layout(paragraphs, 20_000, 1)
    assert second.reuse == (2, 2, 2)
    edited = session.layout(["hello", "hello hello"], line["width"], 1)
    assert edited.page_count > 2 and first.page_count == 2
    assert first.hit_row(1, 0, -1) is None

    def spec(height, bottom):
        return PageSpec(width=20_000, height=height, left=100, top=200, bottom=bottom)

    initial = session.layout_pages(paragraphs, spec(20_000, 100))
    rows = json.loads(initial.page_json(0))
    height = rows[-1][0]["bottom"] + 100
    exact = session.layout_pages(paragraphs, spec(height, 100))
    assert exact.page_count == 1
    spill = session.layout_pages(paragraphs, spec(height, 101))
    assert spill.page_count == 2 and spill.reuse[:2] == (2, 2)
    [(row, line)] = json.loads(spill.page_json(1))
    assert row["top"] == 200 and row["x"] == 100
    assert spill.hit_test(1, 100 + line["width"], row["baseline"]) == (1, 5)
    end = spill.caret_box(1, 5, downstream=True)
    assert (end.page, end.row, end.x) == (1, 0, 100 + line["width"])
    assert [r.page for r in spill.selection_rects((1, 5), (0, 1))] == [0, 1]
    old_position = exact.visual_position(0, 1)
    assert spill.move_caret(old_position, "down") is None
    hit = spill.hit_position(0, 100, 200)
    assert (hit.paragraph, hit.offset) == (0, 0)
    moved = spill.move_caret(spill.move_caret(hit, "line_end"), "down")
    assert (moved.paragraph, moved.offset, moved.preferred_x) == (1, 5, 100 + line["width"])
    assert 0 < session.cache_stats.estimated_bytes <= session.cache_stats.budget_bytes
    session.clear_caches()
    assert session.cache_stats.estimated_bytes == 0 and session.cache_stats.wrap_variants == 0
    assert spill.hit_test(1, 100, row["baseline"]) == (1, 0)
    disabled = LayoutSession(FONT.read_bytes(), 768, cache_budget=0)
    disabled.layout(["hello"], 20_000, 2)
    assert disabled.cache_stats.paragraphs == 0
    if args.native:
        docx = TESTS / "fixtures/physical-plain.docx"
        source = docx.read_bytes()
        texts, metrics = plain_section(source)
        imported = session.layout_pages(texts, metrics)
        native = json.loads(native_output(target, "pages", docx))
        assert [json.loads(imported.page_json(i)) for i in range(imported.page_count)] == native
        bound = session.open_pages(source)
        frozen = bound.geometry
        a = frozen.caret_box(3, 2)
        inserted = bound.preview_insert(a.page, a.x, a.top, "!")
        assert plain_section(inserted)[0][-1] == "a😀!a"
        replaced = bound.preview_replace((3, 2), (3, 1), "X")
        assert plain_section(replaced)[0][-1] == "aXa"
        assert plain_section(bound.preview_replace((3, 1), (3, 2), ""))[0][-1] == "aa"
        edited = session.open_pages(replaced)
        assert edited.geometry.reuse[1] >= 3 and frozen.hit_test(a.page, a.x, a.top) == (3, 2)
        from docx import Document

        assert replaced == native_output(target, "edit_page", docx, "3", "2", "1", "X")
        assert [p.text for p in Document(BytesIO(replaced)).paragraphs] == ["hello", "", "one\ntwo", "aXa"]
        with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(replaced)) as after:
            assert set(before.namelist()) == set(after.namelist())
            assert [n for n in before.namelist() if before.read(n) != after.read(n)] == ["word/document.xml"]
        for fixture in ["physical-formatted.docx", "physical-indents.docx"]:
            path = TESTS / "fixtures" / fixture
            formatted = session.open_pages(path.read_bytes()).geometry
            pages = [json.loads(formatted.page_json(i)) for i in range(formatted.page_count)]
            assert pages == json.loads(native_output(target, "pages", path))
            assert len({row["x"] for page in pages for row, _ in page}) > 1
        check_working_text(target)
        check_equal_columns(target)
        check_page_numbering(target)
        check_line_numbering(target)
        check_sized_text(session, target)
        path = TESTS / "fixtures" / "physical-page-breaks.docx"
        forced = session.open_pages(path.read_bytes()).geometry
        pages = [json.loads(forced.page_json(i)) for i in range(forced.page_count)]
        assert pages == json.loads(native_output(target, "pages", path))
        assert [[row["paragraph"] for row, _ in page] for page in pages] == [[0, 1], [2, 3]]
        draft = session.open_working_pages(path.read_bytes(), 2)
        position = draft.geometry.visual_position(2, 0)
        draft.apply(session, position, position, "X")
        exported = draft.export_docx(draft.geometry)
        assert exported == native_output(target, "edit_page", path, "2", "0", "0", "X")
        paragraphs = Document(BytesIO(exported)).paragraphs
        assert paragraphs[2].text == "XNext"
        assert [p.paragraph_format.page_break_before for p in paragraphs] == [True, False, True, None]
        path = TESTS / "fixtures" / "physical-keep-lines.docx"
        kept = session.open_pages(path.read_bytes()).geometry
        pages = [json.loads(kept.page_json(i)) for i in range(kept.page_count)]
        assert pages == json.loads(native_output(target, "pages", path))
        assert [[row["paragraph"] for row, _ in page] for page in pages] == [[0, 0], [1, 1, 1]]
        check_next_page_sections(session, target)
        check_page_stories(session, target, "default")
        check_page_stories(session, target, "aligned")
        check_page_stories(session, target, "metadata")
        check_page_stories(session, target, "locked")
        check_sectioned_rejection(session, target, TESTS / "fixtures/physical-page-cache-stories-unlocked.docx")
        check_sectioned_rejection(session, target, TESTS / "fixtures/physical-metadata-page-stories-dirty.docx")
        check_rejected_story_alignment(session, target)
        for variant in ("variant", "colored"):
            check_variant_page_stories(session, target, variant)
        check_sectioned_rejection(
            session, target, TESTS / "fixtures" / "physical-story-color-cluster-cut.docx"
        )
        check_odd_page_section(session, target)
        check_decimal_lists(session, target)
        check_decimal_lists(session, target, override=True)
        check_fixed_grid_tables(session, target)
        check_numbered_table_cells(session, target)
        check_numbered_margin_story(session, target)
        check_horizontal_table_span(session, target)
        check_repeated_table_headers(session, target)
        check_inert_table_look(session, target)
        check_default_table_margins(session, target)
        check_default_row_split(session, target)
        check_vertical_table_merge(session, target)
        check_minimum_table_row_height(session, target)
        check_exact_table_row_height(session, target)
        check_fixed_grid_table_alignment(target)
        check_direct_run_colors(session, target)
        check_direct_hyperlinks(session, target)
        check_margin_links(session, target)
        check_variant_story_links(session, target)
        check_direct_bookmarks(session, target)
        check_bookmark_links(session, target)
        check_bookmark_links(session, target, point=True)
        check_overlapping_bookmarks(target)
        check_cross_bookmarks(target)
        check_comment_ranges(target)
        check_cross_comments(session, target)
        check_nested_cache(session, target)
        check_inline_images(session, target)
        check_picture_links(session, target)
        check_inline_ellipses(target)
        check_math_fraction(session, target)
        check_column_charts(session, target)
        check_labeled_shapes(session, target)
        check_floating_text_boxes(session, target)
        check_minimum_line_spacing(session, target)
        check_auto_line_spacing(target)
        check_inherited_spacing(target)
        check_direct_underlines(session, target)
        check_direct_left_tabs(session, target)
        check_default_tabs(target)
        check_aligned_tabs(target)
        check_decimal_tabs(target)
        check_stored_simple_fields(session, target)
        check_stored_complex_fields(session, target)
        check_locked_ref(session, target)
        check_stored_metadata_fields(target)
        check_final_text_revisions(session, target)
        check_inline_controls(session, target)
        check_locked_weight_control(target)
        check_format_revision(target)
        check_weighted_table(target)
        check_direct_footnotes(session, target)
        check_multiple_footnotes(session, target)
        check_footnote_numbering(session, target)
        check_page_borders(session, target)
        check_table_row_fragments(session, target)
        check_single_level_lists(target)
        check_two_level_lists(session, target)
        check_deep_decimal_lists(target)
        check_numbering_replacement(session, target)
        check_mixed_list_labels(session, target)
        check_numbering_restart(session, target)
        check_catalog_bullets(session, target)
        check_catalog_replacement(session, target)
        check_catalog_indent_only(session, target)
        check_catalog_oblique(session, target)
        check_multilevel_overrides(session, target)
        check_list_suffixes(session, target)
        check_numbering_heading(session, target)
        check_numbering_alignment(session, target)
        check_numbering_punctuation(session, target)
        check_nested_list_gutters(session, target)
        check_application_corpus(session, target)
        check_writer_inherited_fonts(target)
        check_direct_fonts(target)
        check_inherited_fonts(target)
        check_inherited_fonts(target, sectioned=True)
        check_named_page_stories(target)
        check_named_inherited_spacing(target)
        check_named_script_size(target)
        check_named_language(target)
        check_named_theme(target)
        check_justification(target)
        check_trailing_inline_break(session, target)
        check_keep_next(session, target)
        check_widow_control(session, target)


def expect_value_error(call, *args):
    try:
        call(*args)
    except ValueError as error:
        return str(error)
    raise AssertionError(f"{call.__name__} should reject the input")


def check_direct_bookmarks(session, target):
    from docx import Document
    from xml.etree import ElementTree as ET
    from fixtures.generate_direct_bookmarks import MAIN, W, verify

    path = TESTS / "fixtures/physical-direct-bookmark.docx"
    plain = TESTS / "fixtures/physical-direct-bookmark-plain.docx"
    unmatched = TESTS / "fixtures/physical-direct-bookmark-unmatched.docx"
    data = path.read_bytes()
    verify(data, "")
    plain_geometry = session.open_sized_section_pages(plain.read_bytes()).geometry
    opened = session.open_sized_section_pages(data)
    geometry = opened.geometry
    records = json.loads(geometry.bookmarks_json())
    assert records == json.loads(native_output(target, "next_page_sections", path, "--bookmarks"))
    assert records == [{"name": "Destination", "paragraph": 0, "start": 3, "end": 14}]
    assert plain_geometry.bookmarks_json() == "[]"
    assert geometry.reuse[2] == geometry.page_count
    assert [geometry.page_json(i) for i in range(geometry.page_count)] == [
        plain_geometry.page_json(i) for i in range(plain_geometry.page_count)
    ]
    start, end = (0, 3), (0, 14)
    caret = geometry.caret_box(*start, downstream=True)
    assert geometry.hit_test(caret.page, caret.x, caret.top) == start
    regions = geometry.selection_rects(start, end)
    assert regions[0].page < regions[-1].page
    expect_value_error(opened.preview_replace, start, end, "X")
    try:
        session.open_sized_section_pages(unmatched.read_bytes())
    except ValueError as error:
        assert str(error) == json.loads(native_output(target, "next_page_sections", unmatched, "--diagnostic"))
    else:
        raise AssertionError("an unmatched bookmark must not publish layout")
    caret = geometry.caret_box(1, 2, downstream=True)
    export = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert export == native_output(target, "next_page_sections", path, "--bookmark-edit")
    assert [p.text for p in Document(BytesIO(export)).paragraphs] == ["A😀 Alpha Delta now", "Af!ter"]

    def first_paragraph(package):
        return ET.tostring(ET.fromstring(package.read(MAIN)).find(f"{W}body/{W}p"))

    with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(export)) as after:
        assert set(before.namelist()) == set(after.namelist())
        assert [p for p in before.namelist() if before.read(p) != after.read(p)] == [MAIN]
        assert first_paragraph(before) == first_paragraph(after)
    assert session.open_sized_section_pages(export).geometry.bookmarks_json() == geometry.bookmarks_json()


def check_bookmark_links(session, target, *, point=False):
    from fixtures.generate_bookmark_links import verify_preview

    def path(suffix=""):
        return TESTS / f"fixtures/physical-bookmark-link{suffix}.docx"

    source = path("-point" if point else "")
    data = source.read_bytes()
    plain = session.open_sized_section_pages(path("-plain").read_bytes()).geometry
    opened = session.open_sized_section_pages(data)
    geometry = opened.geometry
    links = json.loads(geometry.bookmark_links_json())
    assert links == json.loads(native_output(target, "next_page_sections", source, "--bookmark-links"))
    assert [(link["paragraph"], link["start"], link["end"]) for link in links] == [(0, 3, 14), (0, 15, 18)]
    end = 2 if point else 8
    assert json.loads(geometry.bookmarks_json()) == [{"name": "Destination", "paragraph": 1, "start": 2, "end": end}]
    assert [link["target"] for link in links] == json.loads(geometry.bookmarks_json()) * 2
    assert plain.bookmark_links_json() == "[]"
    assert geometry.reuse[2] == geometry.page_count == plain.page_count
    for page in range(geometry.page_count):
        assert geometry.page_json(page) == plain.page_json(page)
        assert geometry.page_links_json(page) == "[]"
    for start, stop in [((0, 3), (0, 14)), ((1, 2), (1, end))]:
        caret = geometry.caret_box(*start, downstream=True)
        assert geometry.hit_test(caret.page, caret.x, caret.top) == start
        if start == stop:
            assert "read-only" in expect_value_error(opened.preview_insert, caret.page, caret.x, caret.top, "X")
        else:
            assert "read-only" in expect_value_error(opened.preview_replace, start, stop, "X")
    if point:
        assert geometry.selection_rects((1, 2), (1, 2)) == []
    for suffix in ("-unresolved", "-point-cluster" if point else "-cluster"):
        error = expect_value_error(session.open_sized_section_pages, path(suffix).read_bytes())
        assert error == json.loads(native_output(target, "next_page_sections", path(suffix), "--diagnostic"))
    caret = geometry.caret_box(2, 2, downstream=True)
    exported = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert exported == native_output(target, "next_page_sections", source, "--bookmark-link-edit")
    verify_preview(data, exported)
    assert session.open_sized_section_pages(exported).geometry.bookmark_links_json() == geometry.bookmark_links_json()


def check_overlapping_bookmarks(target):
    from docx import Document

    session = LayoutSession(FONT.read_bytes(), 768)
    for case, endpoints in (("overlap", [(1, 3), (2, 4)]), ("nested", [(1, 4), (2, 3)])):
        path = TESTS / "fixtures" / f"physical-bookmarks-{case}.docx"
        source = path.read_bytes()
        opened = session.open_sized_section_pages(source)
        g = opened.geometry
        bookmarks = json.loads(g.bookmarks_json())
        links = json.loads(g.bookmark_links_json())
        assert bookmarks == json.loads(native_output(target, "next_page_sections", path, "--bookmarks"))
        assert links == json.loads(native_output(target, "next_page_sections", path, "--bookmark-links"))
        assert [link["target"] for link in links] == bookmarks
        assert [(r["start"], r["end"]) for r in bookmarks] == endpoints
        for r in bookmarks:
            start, end = (r["paragraph"], r["start"]), (r["paragraph"], r["end"])
            assert g.selection_rects(start, end)
            assert "read-only" in expect_value_error(opened.preview_replace, start, end, "!")
        caret = g.caret_box(2, 2, downstream=True)
        preview = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert preview == native_output(target, "next_page_sections", path, "--bookmark-link-edit")
        assert Document(BytesIO(preview)).paragraphs[2].text == "Af!ter"
        with ZipFile(BytesIO(source)) as a, ZipFile(BytesIO(preview)) as b:
            assert a.namelist() == b.namelist()
            main = "word/document.xml"
            assert [part for part in a.namelist() if a.read(part) != b.read(part)] == [main]
            markup = rb"<w:(?:hyperlink\b.*?</w:hyperlink>|bookmark(?:Start|End)\b[^>]*/>)"
            assert re.findall(markup, a.read(main)) == re.findall(markup, b.read(main))


def check_cross_bookmarks(target):
    from docx import Document

    session = LayoutSession(FONT.read_bytes(), 768)
    path = TESTS / "fixtures/physical-cross-bookmarks.docx"
    original = path.read_bytes()
    opened = session.open_sized_section_pages(original)
    g = opened.geometry
    assert json.loads(g.bookmark_links_json()) == json.loads(native_output(target, "next_page_sections", path, "--bookmark-links"))
    for bookmark in json.loads(g.bookmarks_json()):
        a = (bookmark["paragraph"], bookmark["start"])
        b = (bookmark["end_paragraph"], bookmark["end"])
        assert [r.page for r in g.selection_rects(a, b)] == [1, 2]
        assert g.caret_box(*a, downstream=True).page == 1
        assert "selection in one paragraph" in expect_value_error(opened.preview_replace, a, b, "!")
        for point in (a, b):
            caret = g.caret_box(*point, downstream=True)
            assert "read-only" in expect_value_error(opened.preview_insert, caret.page, caret.x, caret.top, "!")
    caret = g.caret_box(3, 2, downstream=True)
    preview = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert preview == native_output(target, "next_page_sections", path, "--cross-bookmark-edit")
    assert Document(BytesIO(preview)).paragraphs[3].text == "Af!ter"
    with ZipFile(BytesIO(original)) as a, ZipFile(BytesIO(preview)) as b:
        assert a.namelist() == b.namelist()
        main = "word/document.xml"
        assert [part for part in a.namelist() if a.read(part) != b.read(part)] == [main]
        markup = rb"<w:(?:hyperlink\b.*?</w:hyperlink>|bookmark(?:Start|End)\b[^>]*/>)"
        assert re.findall(markup, a.read(main)) == re.findall(markup, b.read(main))
    check_sectioned_rejection(session, target, path.with_name("physical-cross-bookmarks-unmatched.docx"))


def check_nested_cache(session, target):
    for prefix, negatives in (
        ("nested-cache", ("dirty", "unlocked", "toc", "raw", "deep")),
        ("nested-complex-cache", ("dirty", "unlocked", "missing-inner-end")),
    ):
        check_nested_cache_kind(session, target, prefix, negatives)


def check_nested_cache_kind(session, target, prefix, negatives):
    from lxml import etree

    folder = TESTS / "fixtures"
    path = folder / f"physical-{prefix}-nested.docx"
    source = path.read_bytes()
    opened = session.open_sized_section_pages(source)
    g = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    assert [json.loads(g.page_glyph_colors_json(i)) for i in range(g.page_count)] == [
        page["colors"] for page in native
    ]
    a, b = (0, 2), (0, 6)
    assert g.selection_rects(a, b)
    caret = g.caret_box(1, 2, downstream=True)
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--field-edit")
    with ZipFile(BytesIO(source)) as a, ZipFile(BytesIO(edited)) as b:
        main = "word/document.xml"
        assert a.namelist() == b.namelist()
        assert [name for name in a.namelist() if a.read(name) != b.read(name)] == [main]
        w = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
        cached = [etree.fromstring(book.read(main)).find(f"{w}body/{w}p") for book in (a, b)]
        assert etree.tostring(cached[0], method="c14n", exclusive=True) == etree.tostring(
            cached[1], method="c14n", exclusive=True
        )
    for kind in negatives:
        check_sectioned_rejection(session, target, folder / f"physical-{prefix}-{kind}.docx")


def check_cross_comments(session, target):
    folder = TESTS / "fixtures"
    path = folder / "physical-cross-comments-linked.docx"
    source = path.read_bytes()
    opened = session.open_sized_section_pages(source)
    g = opened.geometry
    ranges = json.loads(g.comment_ranges_json())
    assert ranges == json.loads(native_output(target, "next_page_sections", path, "--comment-ranges"))
    assert [(c["paragraph"], c["start"], c["end_paragraph"], c["end"]) for c in ranges] == [
        (0, 1, 3, 1), (1, 1, 4, 1),
    ]
    for c in ranges:
        assert g.caret_box(c["paragraph"], c["start"], downstream=True).page == c["paragraph"]
        assert g.caret_box(c["end_paragraph"], c["end"], downstream=True).page == c["end_paragraph"]
    caret = g.caret_box(5, 2, downstream=True)
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--cross-comment-edit")
    with ZipFile(BytesIO(source)) as a, ZipFile(BytesIO(edited)) as b:
        assert a.namelist() == b.namelist()
        assert [name for name in a.namelist() if a.read(name) != b.read(name)] == ["word/document.xml"]
    assert json.loads(session.open_sized_section_pages(edited).geometry.comment_ranges_json()) == ranges
    check_sectioned_rejection(session, target, folder / "physical-cross-comments-section.docx")


def check_comment_ranges(target):
    from docx import Document

    session = LayoutSession(FONT.read_bytes(), 768)
    def path(name):
        return TESTS / "fixtures" / f"physical-comment-ranges-{name}.docx"

    for name in ("simple", "rich", "metadata"):
        source = path(name).read_bytes()
        opened = session.open_sized_section_pages(source)
        g = opened.geometry
        ranges = json.loads(g.comment_ranges_json())
        assert ranges == json.loads(native_output(target, "next_page_sections", path(name), "--comment-ranges"))
        assert [(r["paragraph"], r["start"], r["end"]) for r in ranges] == [(0, 1, 3), (0, 2, 4)]
        for r in ranges:
            a, b = (r["paragraph"], r["start"]), (r["paragraph"], r["end"])
            assert g.selection_rects(a, b)
            assert "comment paragraphs are read-only" in expect_value_error(opened.preview_replace, a, b, "!")
        caret = g.caret_box(1, 2, downstream=True)
        preview = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert preview == native_output(target, "next_page_sections", path(name), "--comment-range-edit")
        assert Document(BytesIO(preview)).paragraphs[1].text == "Af!ter"
        with ZipFile(BytesIO(source)) as a, ZipFile(BytesIO(preview)) as b:
            assert a.namelist() == b.namelist()
            main = "word/document.xml"
            assert [part for part in a.namelist() if a.read(part) != b.read(part)] == [main]
            markup = rb"<w:comment(?:RangeStart|RangeEnd|Reference)\b[^>]*/>"
            assert re.findall(markup, a.read(main)) == re.findall(markup, b.read(main))
    for name in ("bad-reference", "cluster"):
        check_sectioned_rejection(session, target, path(name))


def check_page_numbering(target):
    fixture = TESTS / "fixtures/physical-page-numbering-restart.docx"
    font = FONT.read_bytes()
    session = LayoutSession(font, 768)
    opened = session.open_sized_section_pages(fixture.read_bytes())
    geometry = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", fixture))

    def labels(snapshot):
        return [json.loads(snapshot.page_number_label_json(i)) for i in range(snapshot.page_count)]

    assert labels(geometry) == [page["pageNumberLabel"] for page in native]
    assert [label["text"] for label in labels(geometry)] == ["1", "2", "vii", "viii", "9"]
    assert geometry.page_number_label_json(geometry.page_count) is None
    caret = geometry.caret_box(3, 3, downstream=True)
    assert caret.page == 2
    assert geometry.hit_test(caret.page, caret.x, caret.top) == (3, 3)
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", fixture, "--edit")
    warm = session.open_sized_section_pages(edited).geometry
    cold = LayoutSession(font, 768, cache_budget=0).open_sized_section_pages(edited).geometry
    assert labels(geometry) == labels(warm) == labels(cold)
    overflow = fixture.with_name("physical-page-numbering-overflow.docx").read_bytes()
    assert expect_value_error(session.open_sized_section_pages, overflow) == (
        "section 1: lowerRoman page number outside 1..=3999"
    )


def check_line_numbering(target):
    from docx import Document
    from xml.etree import ElementTree as ET

    font = FONT.read_bytes()
    session = LayoutSession(font, 768)

    def path_for(name):
        return TESTS / "fixtures" / f"physical-line-numbering-{name}.docx"

    control = session.open_sized_section_pages(path_for("control").read_bytes()).geometry
    main = "word/document.xml"
    w = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"

    def paint(snapshot):
        return [json.loads(snapshot.page_line_numbers_json(i)) for i in range(snapshot.page_count)]

    def markup(package, tag):
        root = ET.fromstring(package.read(main))
        return [ET.tostring(node) for node in root.iter(w + tag)]

    for name in ("control", *(f"{mode}-{start}"
                              for mode in ("newPage", "newSection", "continuous")
                              for start in (0, 17))):
        path = path_for(name)
        source = path.read_bytes()
        opened = session.open_sized_section_pages(source)
        geometry = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert paint(geometry) == [page["lineNumbers"] for page in native]
        assert geometry.page_line_numbers_json(geometry.page_count) is None
        for i, (labels, page) in enumerate(zip(paint(geometry), native, strict=True)):
            assert json.loads(geometry.page_json(i)) == page["rows"] == json.loads(control.page_json(i))
            assert all(geometry.hit_test(i, label["x"], label["baseline"]) is None for label in labels)
        caret = geometry.caret_box(2, 2, downstream=True)
        edit = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edit == native_output(target, "next_page_sections", path, "--spacing-edit")
        assert Document(BytesIO(edit)).paragraphs[2].text == "A3!"
        warm = session.open_sized_section_pages(edit).geometry
        cold = LayoutSession(font, 768, cache_budget=0).open_sized_section_pages(edit).geometry
        assert paint(warm) == paint(cold) == paint(geometry)
        with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edit)) as after:
            assert set(before.namelist()) == set(after.namelist())
            assert [n for n in before.namelist() if before.read(n) != after.read(n)] == [main]
            for tag in ("lnNumType", "suppressLineNumbers"):
                assert markup(before, tag) == markup(after, tag)

    def mutate(old, new, count=-1, *, fixture="continuous-0"):
        source = path_for(fixture).read_bytes()
        result = BytesIO()
        with ZipFile(BytesIO(source)) as original, ZipFile(result, "w") as changed:
            for name in original.namelist():
                data = original.read(name)
                changed.writestr(name, data.replace(old, new, count) if name == main else data)
        return result.getvalue()

    for old, new, count, diagnostic in (
        (b'w:restart="continuous"', b'w:restart="newPage"', 1, "mixed line-number restart"),
        (b'<w:lnNumType w:countBy="2" w:distance="240" w:start="0" w:restart="continuous"/>',
         b"", 1, "mixed numbered and unnumbered"),
        (b'w:distance="240"', b'w:distance="600"', -1, "does not fit in the gutter"),
        (b'w:distance="240"', b'w:distance="640"', -1, "leaves no gutter"),
        (b'<w:cols w:space="720"/>', b'<w:cols w:num="2" w:space="720"/>', 1, "single-column NextPage"),
        (b'<w:cols w:space="720"/>', b'<w:cols w:space="720"/><w:docGrid w:type="lines" w:linePitch="340"/>',
         1, "gridMode"),
        (b'<w:t>A1</w:t>', b'<w:t>A</w:t><w:br/><w:t>1</w:t>', 1, "hard line breaks"),
        (b'<w:suppressLineNumbers/>', b'<w:suppressLineNumbers w:val="yes"/>', 1, "suppressLineNumbers"),
    ):
        assert diagnostic in expect_value_error(session.open_sized_section_pages, mutate(old, new, count))

    # Explicit false overrides the suppression rather than skipping the row.
    enabled = mutate(b'<w:suppressLineNumbers/>', b'<w:suppressLineNumbers w:val="false"/>', 1)
    first = paint(session.open_sized_section_pages(enabled).geometry)[0]
    assert [(label["paragraph"], label["number"]) for label in first] == [(1, 2), (3, 4)]

    # Natural pagination (not just pageBreakBefore) starts a new page counter.
    reflow = mutate(b'w:line="340"', b'w:line="1400"', fixture="newPage-0")
    geometry = session.open_sized_section_pages(reflow).geometry
    assert json.loads(geometry.page_line_numbers_json(0)) == []
    assert [(label["paragraph"], label["number"])
            for label in json.loads(geometry.page_line_numbers_json(1))] == [(3, 2)]


def check_equal_columns(target):
    from docx import Document

    path = TESTS / "fixtures/physical-equal-columns.docx"
    source = path.read_bytes()
    font = FONT.read_bytes()
    session = LayoutSession(font, 12 * 64)
    opened = session.open_sized_section_pages(source)
    geometry = opened.geometry
    def pages(value):
        return [json.loads(value.page_json(page)) for page in range(value.page_count)]

    native = json.loads(native_output(target, "next_page_sections", path))
    assert pages(geometry) == [page["rows"] for page in native]
    assert geometry.hit_test(0, 2752, 480) == (2, 0)
    assert geometry.hit_test(0, 2560, 480) is None
    assert geometry.hit_test(1, 2752, 480) is None
    assert [(r.page, r.row) for r in geometry.selection_rects((1, 0), (2, 1))] == [(0, 1), (0, 2)]
    caret = geometry.caret_box(0, 1, downstream=True)
    exported = opened.preview_insert(caret.page, caret.x, caret.top, " A A")
    assert exported == native_output(target, "next_page_sections", path, "--column-edit")
    assert Document(BytesIO(exported)).paragraphs[0].text == "A A A"
    warm = session.open_sized_section_pages(exported).geometry
    cold = LayoutSession(font, 12 * 64, cache_budget=0).open_sized_section_pages(exported).geometry
    assert pages(warm) == pages(cold)
    assert "unsupported columnCount" in expect_value_error(session.open_sized_pages, source)
    assert geometry.page_column_separator_json(0) is None
    separator = path.with_name("physical-equal-columns-separator.docx")
    ruled = session.open_sized_section_pages(separator.read_bytes())
    native_ruled = json.loads(native_output(target, "next_page_sections", separator))

    def rules(snapshot):
        return [
            json.loads(snapshot.page_column_separator_json(page))
            for page in range(snapshot.page_count)
        ]

    assert rules(ruled.geometry) == [page["columnSeparator"] for page in native_ruled]
    assert ruled.geometry.page_column_separator_json(2) is None
    assert ruled.geometry.hit_test(0, 2560, 480) is None
    ruled_edit = ruled.preview_insert(caret.page, caret.x, caret.top, " A A")
    assert ruled_edit == native_output(target, "next_page_sections", separator, "--column-edit")
    warm_ruled = session.open_sized_section_pages(ruled_edit).geometry
    cold_ruled = LayoutSession(font, 12 * 64, cache_budget=0).open_sized_section_pages(ruled_edit).geometry
    assert rules(warm_ruled) == rules(cold_ruled)
    assert rules(warm_ruled)[1]["bottom"] == 2268


def check_working_text(target):
    from fixtures.generate_working_text import EDITS, FIXTURE, LAYOUT_UNITS, SOURCE, verify_export
    from rocx_layout import WorkingPages

    source = FIXTURE.read_bytes()
    font = FONT.read_bytes()
    session = LayoutSession(font, 12 * 64, cache_budget=0)
    draft = session.open_working_pages(source, 0)
    assert isinstance(draft, WorkingPages) and draft.paragraph == 0
    spec = draft.spec
    assert (spec.width, spec.height, spec.left, spec.right, spec.top, spec.bottom) == LAYOUT_UNITS
    original = draft.geometry
    assert draft.export_docx(original) == source
    assert draft.source_paragraphs(original) == list(SOURCE)
    assert original.visual_position(0, 2) is None  # Inside e + combining accent.

    for index in (3, 4):  # Drawable, but not editable.
        expect_value_error(session.open_working_pages, source, index)
    foreign = session.open_working_pages(source, 0).geometry
    start = original.visual_position(0, 1)
    end = original.visual_position(0, 3)
    other_session = LayoutSession(font, 12 * 64)
    expect_value_error(draft.apply, other_session, start, end, "x")
    expect_value_error(draft.cancel, other_session, original)
    expect_value_error(draft.apply, session, foreign.visual_position(0, 1), end, "x")
    expect_value_error(draft.apply, session, start, original.visual_position(1, 0), "x")
    expect_value_error(draft.apply, session, start, end, "x\n")
    expect_value_error(draft.export_docx, foreign)
    expect_value_error(draft.source_paragraphs, foreign)
    assert draft.apply(session, start, end, "e\u0301") is None
    assert draft.export_docx(original) == source  # Rejection and no-op retain the revision.
    assert draft.source_paragraphs(original) == list(SOURCE)

    def pages(geometry):
        return [geometry.page_json(i) for i in range(geometry.page_count)]

    original_pages = pages(original)
    for left, right, replacement, expected_text in EDITS:
        previous = draft.geometry
        # Reverse nonempty selections to exercise normalization.
        anchor = previous.visual_position(0, right)
        focus = previous.visual_position(0, left)
        caret = draft.apply(session, anchor, focus, replacement)
        current = draft.geometry
        assert current.reuse[:2] == (0, len(SOURCE) - 1)
        assert (caret.paragraph, caret.offset) == (0, left + len(replacement))
        assert current.move_caret(caret, "line_start") is not None
        assert previous.move_caret(caret, "line_start") is None
        expect_value_error(draft.apply, session, anchor, caret, "x")
        expect_value_error(draft.cancel, session, previous)
        expect_value_error(draft.export_docx, previous)
        expect_value_error(draft.source_paragraphs, previous)
        assert draft.source_paragraphs(current) == [expected_text, *SOURCE[1:]]
        cold = LayoutSession(font, 12 * 64, cache_budget=0)
        assert pages(current) == pages(cold.layout_pages([expected_text, *SOURCE[1:]], spec))

    exported = draft.export_docx(current)
    assert exported == native_output(target, "working_text", FIXTURE)
    verify_export(source, exported)
    assert pages(original) == original_pages  # Old snapshots are still drawable.

    end = current.visual_position(0, len(EDITS[-1][3]))
    empty = draft.apply(session, current.visual_position(0, 0), end, "")
    assert (empty.paragraph, empty.offset) == (0, 0)
    assert draft.geometry.visual_position(0, 1) is None
    restored = draft.apply(session, empty, empty, SOURCE[0])
    assert restored.offset == len(SOURCE[0])
    current = draft.geometry
    assert draft.export_docx(current) == source  # Returning to source text preserves exact bytes.
    draft.apply(session, restored, restored, "!")
    edited = draft.geometry
    assert draft.cancel(session, edited) is None
    assert draft.geometry.reuse[:2] == (0, len(SOURCE) - 1)
    assert pages(draft.geometry) == original_pages
    assert draft.export_docx(draft.geometry) == source
    assert draft.source_paragraphs(draft.geometry) == list(SOURCE)
    expect_value_error(draft.export_docx, edited)
    expect_value_error(draft.export_docx, original)


def check_sized_text(session, target):
    from docx import Document

    path = TESTS / "fixtures" / "physical-font-sizes.docx"
    source = path.read_bytes()
    expect_value_error(session.open_pages, source)
    styled = session.open_sized_pages(source).geometry
    pages = [json.loads(styled.page_json(i)) for i in range(styled.page_count)]
    assert pages == json.loads(native_output(target, "pages", path, "--sized"))
    assert {g["font_size"] for page in pages for _, line in page for g in line["glyphs"]} == {672, 1248}
    expect_value_error(session.open_sized_working_pages, source, 0)
    draft = session.open_sized_working_pages(source, 2)
    position = draft.geometry.visual_position(2, 13)
    assert draft.apply(session, position, position, " well").offset == 18
    exported = draft.export_docx(draft.geometry)
    assert exported == native_output(target, "working_text", path, "--sized")
    before, after = Document(BytesIO(source)), Document(BytesIO(exported))
    assert draft.source_paragraphs(draft.geometry) == [p.text for p in after.paragraphs]
    assert after.paragraphs[2].text == "One plain run well"
    assert before.paragraphs[2].style.style_id == after.paragraphs[2].style.style_id
    with ZipFile(BytesIO(source)) as original, ZipFile(BytesIO(exported)) as edited:
        assert set(original.namelist()) == set(edited.namelist())
        assert {n for n in original.namelist() if original.read(n) != edited.read(n)} == {"word/document.xml"}


def check_next_page_sections(session, target):
    from docx import Document
    from xml.etree import ElementTree

    path = TESTS / "fixtures" / "physical-next-page-sections.docx"
    source = path.read_bytes()
    opened = session.open_sized_section_pages(source)
    geometry = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    assert geometry.page_count == len(native) == 2
    assert geometry.page_metrics(2) is None
    for page, output in enumerate(native):
        metrics = geometry.page_metrics(page)
        assert metrics.section == output["metrics"]["section"] == page
        for name, value in output["metrics"]["spec"].items():
            assert getattr(metrics.spec, name) == value
        assert json.loads(geometry.page_json(page)) == output["rows"]
    assert [geometry.page_metrics(i).spec.width for i in range(2)] == [5120, 7936]
    caret = geometry.caret_box(3, 3, downstream=True)
    assert geometry.hit_test(caret.page, caret.x, caret.top) == (3, 3)
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--edit")
    assert [p.text for p in Document(BytesIO(edited)).paragraphs] == [
        "First", "Alpha Delta", "Alpha Delta", "Sec!ond",
    ]
    main = "word/document.xml"
    with ZipFile(BytesIO(source)) as saved, ZipFile(BytesIO(edited)) as preview:
        assert set(saved.namelist()) == set(preview.namelist())
        assert {n for n in saved.namelist() if saved.read(n) != preview.read(n)} == {main}
        section = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}sectPr"
        first = ElementTree.fromstring(saved.read(main))
        second = ElementTree.fromstring(preview.read(main))
        assert [ElementTree.tostring(n) for n in first.iter(section)] == [
            ElementTree.tostring(n) for n in second.iter(section)
        ]


def check_page_stories(session, target, variant):
    from docx import Document
    from docx.enum.text import WD_ALIGN_PARAGRAPH
    from docx.oxml.ns import qn

    name = "page-cache-stories-locked" if variant == "locked" else f"{variant}-page-stories"
    path = TESTS / "fixtures" / f"physical-{name}.docx"
    source = path.read_bytes()
    opened = session.open_sized_section_pages(source)
    snapshot = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    assert snapshot.page_count == len(native) == 3
    for page, output in enumerate(native):
        assert json.loads(snapshot.page_json(page)) == output["rows"]
        for kind in ("header", "footer"):
            story = json.loads(snapshot.page_story_json(page, kind))
            expected = output[kind]
            # The installed consumer's session has already laid out other
            # fixtures; cache counters are not part of geometry parity.
            del story["layout"]["reuse"], expected["layout"]["reuse"]
            assert story == expected
            assert story["inherited"] == (page == 2)
            row = story["rows"][0]
            assert snapshot.hit_test(page, row["x"], row["top"]) is None
    assert snapshot.page_story_json(3, "header") is None
    expect_value_error(snapshot.page_story_json, 0, "body")
    caret = snapshot.caret_box(7, 0, downstream=True)
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--story-edit")
    document = Document(BytesIO(edited))
    assert document.paragraphs[7].text == "!Row 8"
    margin = document.sections[1]
    if variant in ("metadata", "locked"):
        stories = (
            (("header", "PAGE", "73"), ("footer", "NUMPAGES", "99"))
            if variant == "locked" else
            (("header", "AUTHOR", "Alpha Delta"), ("footer", "SUBJECT", "Footer"))
        )
        for kind, code, cached in stories:
            paragraph = getattr(margin, kind).paragraphs[0]
            field, = paragraph._p.xpath("./w:fldSimple")
            assert field.get(qn("w:instr")).strip() == code
            assert field.find(f"{qn('w:r')}/{qn('w:t')}").text == cached
            if variant == "locked":
                assert field.get(qn("w:fldLock")) == "1"
    else:
        assert margin.header.paragraphs[0].text == "Alpha Delta"
        assert margin.footer.paragraphs[0].text == "Footer"
    expected_alignment = (
        (WD_ALIGN_PARAGRAPH.CENTER, WD_ALIGN_PARAGRAPH.RIGHT)
        if variant == "aligned" else (None, None)
    )
    for section in document.sections:
        assert (
            section.header.paragraphs[0].alignment,
            section.footer.paragraphs[0].alignment,
        ) == expected_alignment
    with ZipFile(BytesIO(source)) as saved, ZipFile(BytesIO(edited)) as preview:
        assert set(saved.namelist()) == set(preview.namelist())
        assert {n for n in saved.namelist() if saved.read(n) != preview.read(n)} == {"word/document.xml"}


def check_rejected_story_alignment(session, target):
    path = TESTS / "fixtures" / "physical-justified-page-stories.docx"
    diagnostic = json.loads(native_output(target, "next_page_sections", path, "--diagnostic"))
    assert "section 0 footer word/footer1.xml" in diagnostic
    assert "expected explicit left, center, or right story alignment" in diagnostic
    try:
        session.open_sized_section_pages(path.read_bytes())
    except ValueError as error:
        assert str(error) == diagnostic
    else:
        raise AssertionError("expected justified footer to be rejected")


def check_decimal_lists(session, target, *, override=False):
    from docx import Document

    name = "physical-decimal-start-override.docx" if override else "physical-decimal-lists.docx"
    path = TESTS / "fixtures" / name
    source = path.read_bytes()
    opened = session.open_sized_section_pages(source)
    snapshot = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    numbered = []
    for page, output in enumerate(native):
        assert json.loads(snapshot.page_json(page)) == output["rows"]
        labels = json.loads(snapshot.page_list_labels_json(page))
        assert labels == output["labels"]
        for label in labels:
            paragraph = label["paragraph"]
            numbered.append((paragraph, label["text"]))
            caret = snapshot.caret_box(paragraph, 0, downstream=True)
            assert snapshot.hit_test(page, label["x"], caret.top) is None
            assert snapshot.hit_test(page, caret.x, caret.top) == (paragraph, 0)
    expected = ["7.", "8.", "1.", "9.", "2."] if override else ["1.", "2.", "1.", "3.", "2."]
    assert numbered == list(zip((1, 3, 4, 5, 6), expected, strict=True))
    if override:
        assert snapshot.reuse[2] == snapshot.page_count
    assert snapshot.page_list_labels_json(snapshot.page_count) is None
    caret = snapshot.caret_box(3, 5, downstream=True)
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--list-edit")
    before, after = Document(BytesIO(source)), Document(BytesIO(edited))
    assert after.paragraphs[3].text == "Alpha! Delta Alpha Delta"
    for a, b in zip(before.paragraphs, after.paragraphs):
        assert (a._p.pPr is None) == (b._p.pPr is None)
        if a._p.pPr is not None:
            assert a._p.pPr.numPr.numId.val == b._p.pPr.numPr.numId.val
            assert a._p.pPr.numPr.ilvl.val == b._p.pPr.numPr.ilvl.val == 0
    with ZipFile(BytesIO(source)) as saved, ZipFile(BytesIO(edited)) as preview:
        assert set(saved.namelist()) == set(preview.namelist())
        assert {n for n in saved.namelist() if saved.read(n) != preview.read(n)} == {"word/document.xml"}


def check_keep_next(session, target):
    from docx import Document

    path = TESTS / "fixtures" / "physical-keep-next.docx"
    source = path.read_bytes()
    opened = session.open_sized_pages(source)
    native = json.loads(native_output(target, "next_page_sections", path))
    assert [[row["paragraph"] for row, _ in page["rows"]] for page in native] == [[0, 1], [2, 3]]
    edited = opened.preview_replace((3, 0), (3, 4), "Alpha Delta Alpha Delta")
    assert edited == native_output(target, "next_page_sections", path, "--keep-oversized")
    document = Document(BytesIO(edited))
    assert document.paragraphs[2].paragraph_format.keep_with_next is True
    assert document.paragraphs[3].paragraph_format.keep_with_next is False
    assert document.paragraphs[3].text == "Alpha Delta Alpha Delta"
    oversized = session.open_sized_pages(edited).geometry
    assert [row["paragraph"] for row, _ in json.loads(oversized.page_json(0))] == [0, 1, 2]
    final = session.open_sized_pages(source).geometry
    for page, output in enumerate(native):
        assert json.loads(final.page_json(page)) == output["rows"]
    caret = final.caret_box(3, 2, downstream=True)
    assert caret.page == 1 and final.hit_test(caret.page, caret.x, caret.top) == (3, 2)


def check_widow_control(session, target):
    path = TESTS / "fixtures" / "physical-widow-control.docx"
    native = json.loads(native_output(target, "next_page_sections", path))
    assert [len(page["rows"]) for page in native] == [2, 2]
    for _ in range(2):
        snapshot = session.open_sized_section_pages(path.read_bytes()).geometry
        for index, page in enumerate(native):
            assert json.loads(snapshot.page_json(index)) == page["rows"]
        row, line = native[1]["rows"][0]
        assert snapshot.hit_test(1, row["x"], row["top"]) == (0, line["start"])


def check_numbered_margin_story(session, target):
    path = TESTS / "fixtures" / "physical-numbered-margin-story.docx"
    data = path.read_bytes()
    opened = session.open_sized_section_pages(data)
    g = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    assert g.page_count == len(native) > 1
    for page, expected in enumerate(native):
        for kind, numbers in (("header", ["4.", "5."]), ("footer", ["4."])):
            story = json.loads(g.page_story_json(page, kind))
            del story["layout"]["reuse"], expected[kind]["layout"]["reuse"]
            assert story == expected[kind]
            assert [label["text"] for label in story["list_labels"]] == numbers
            for label in story["list_labels"]:
                row = next(row for row in story["rows"] if row["paragraph"] == label["paragraph"] and row["line"] == 0)
                assert g.hit_test(page, label["x"], row["top"]) is None
    edit = g.caret_box(7, 0, downstream=True)
    result = opened.preview_insert(edit.page, edit.x, edit.top, "!")
    assert result == native_output(target, "next_page_sections", path, "--story-edit")
    with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(result)) as after:
        assert before.namelist() == after.namelist()
        assert [n for n in before.namelist() if before.read(n) != after.read(n)] == ["word/document.xml"]


def check_numbered_table_cells(session, target):
    folder = TESTS / "fixtures"
    path = folder / "physical-numbered-table-cells-separate.docx"
    data = path.read_bytes()
    opened = session.open_sized_section_pages(data)
    g = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    labels = []
    for page, expected in enumerate(native):
        tables = json.loads(g.page_table_rows_json(page))
        assert tables == expected["tables"]
        for row in tables:
            for cell in row["cells"]:
                label, first = cell["label"], cell["rows"][0]
                labels.append(label["text"])
                assert (first["x"] - label["x"], first["baseline"]) == (14 * 64, label["baseline"])
                assert g.hit_test(page, label["x"], first["top"]) is None
    assert labels == ["4.", "4.", "5.", "5."]
    edit = g.caret_box(2, 2, downstream=True)
    result = opened.preview_insert(edit.page, edit.x, edit.top, "!")
    assert result == native_output(target, "next_page_sections", path, "--table-edit")
    with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(result)) as after:
        assert before.namelist() == after.namelist()
        assert [n for n in before.namelist() if before.read(n) != after.read(n)] == ["word/document.xml"]
        tag = lambda package: package.read("word/document.xml").split(b"<w:tbl>", 1)[1].split(b"</w:tbl>", 1)[0]
        assert tag(before) == tag(after)
    check_sectioned_rejection(session, target, folder / "physical-numbered-table-cells-shared.docx")


def check_fixed_grid_tables(session, target):
    from docx import Document
    from xml.etree import ElementTree

    path = TESTS / "fixtures" / "physical-fixed-grid-table.docx"
    source = path.read_bytes()
    opened = session.open_sized_section_pages(source)
    snapshot = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    assert snapshot.page_count == len(native) == 3
    for page, output in enumerate(native):
        assert json.loads(snapshot.page_json(page)) == output["rows"]
        tables = json.loads(snapshot.page_table_rows_json(page))
        assert tables == output["tables"]
        for table in tables:
            row = table["cells"][0]["rows"][0]
            assert snapshot.hit_test(page, row["x"], row["top"]) is None
    assert snapshot.page_table_rows_json(3) is None
    caret = snapshot.caret_box(2, 2, downstream=True)
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--table-edit")
    document = Document(BytesIO(edited))
    assert [p.text for p in document.paragraphs] == ["Before", "Af!ter"]
    assert [[c.text for c in r.cells] for r in document.tables[0].rows] == [
        ["Alpha Delta", "Right"], ["Left", "End"],
    ]
    main = "word/document.xml"
    with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
        assert set(before.namelist()) == set(after.namelist())
        assert {n for n in before.namelist() if before.read(n) != after.read(n)} == {main}
        tag = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}tbl"
        assert ElementTree.tostring(ElementTree.fromstring(before.read(main)).find(f".//{tag}")) == (
            ElementTree.tostring(ElementTree.fromstring(after.read(main)).find(f".//{tag}"))
        )


def check_horizontal_table_span(session, target):
    from docx import Document

    path = TESTS / "fixtures" / "physical-horizontal-table-span.docx"
    opened = session.open_sized_section_pages(path.read_bytes())
    snapshot = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    assert snapshot.page_count == len(native) == 2
    for page, output in enumerate(native):
        assert json.loads(snapshot.page_table_rows_json(page)) == output["tables"]
        assert json.loads(snapshot.page_json(page)) == output["rows"]
    merged, = native[0]["tables"][0]["cells"]
    assert merged["width"] == 5120 and len(merged["rows"]) == 1
    caret = snapshot.caret_box(2, 2, downstream=True)
    assert caret.page == 1 and snapshot.hit_test(caret.page, caret.x, caret.top) == (2, 2)
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--table-edit")
    document = Document(BytesIO(edited))
    assert document.paragraphs[1].text == "Af!ter"
    assert document.tables[0].cell(0, 0).grid_span == 2


def check_repeated_table_headers(session, target):
    from xml.etree import ElementTree

    path = TESTS / "fixtures" / "physical-repeated-table-headers.docx"
    source = path.read_bytes()
    opened = session.open_sized_section_pages(source)
    snapshot = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    pages = [json.loads(snapshot.page_table_rows_json(page)) for page in range(snapshot.page_count)]
    assert pages == [page["tables"] for page in native]
    assert [[(row["row"], row["repeated_header"]) for row in page] for page in pages] == [
        [], [(0, False), (1, False)], [(0, True), (2, False)], [],
    ]
    repeated = pages[2][0]["cells"][0]["rows"][0]
    assert snapshot.hit_test(2, repeated["x"], repeated["top"]) is None
    caret = snapshot.caret_box(2, 2, downstream=True)
    assert caret.page == 3
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--table-edit")
    main = "word/document.xml"
    tag = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}tbl"
    with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
        assert set(before.namelist()) == set(after.namelist())
        assert {n for n in before.namelist() if before.read(n) != after.read(n)} == {main}
        assert ElementTree.tostring(ElementTree.fromstring(before.read(main)).find(f".//{tag}")) == (
            ElementTree.tostring(ElementTree.fromstring(after.read(main)).find(f".//{tag}"))
        )


def check_inert_table_look(session, target):
    fixtures = TESTS / "fixtures"
    control_path = fixtures / "physical-table-look-control.docx"
    path = fixtures / "physical-table-look-inert.docx"
    conditional_path = fixtures / "physical-table-look-conditional.docx"
    control = session.open_sized_section_pages(control_path.read_bytes()).geometry
    opened = session.open_sized_section_pages(path.read_bytes())
    snapshot = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    assert snapshot.page_count == control.page_count == len(native) == 4
    for page, output in enumerate(native):
        assert json.loads(snapshot.page_json(page)) == output["rows"]
        assert json.loads(control.page_json(page)) == output["rows"]
        tables = json.loads(snapshot.page_table_rows_json(page))
        assert tables == json.loads(control.page_table_rows_json(page)) == output["tables"]
        for row in tables:
            for cell in row["cells"]:
                for line in cell["rows"]:
                    assert snapshot.hit_test(page, line["x"], line["top"]) is None
    caret = snapshot.caret_box(2, 2, downstream=True)
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--table-edit")
    try:
        session.open_sized_section_pages(conditional_path.read_bytes())
    except ValueError as error:
        native_error = json.loads(native_output(target, "next_page_sections", conditional_path, "--diagnostic"))
        assert str(error) == native_error == "styles: unsupported default table style property w:tblStylePr"
    else:
        raise AssertionError("an active conditional table style must reject")


def check_default_table_margins(session, target):
    tables_by_variant = []
    for variant in ("direct", "inherited", "override"):
        path = TESTS / "fixtures" / f"physical-table-margins-{variant}.docx"
        opened = session.open_sized_section_pages(path.read_bytes())
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert snapshot.page_count == len(native)
        table_pages = []
        for page, output in enumerate(native):
            assert json.loads(snapshot.page_json(page)) == output["rows"]
            tables = json.loads(snapshot.page_table_rows_json(page))
            assert tables == output["tables"]
            table_pages.append(tables)
            for row in tables:
                for cell in row["cells"]:
                    for line in cell["rows"]:
                        assert snapshot.hit_test(page, line["x"], line["top"]) is None
        caret = snapshot.caret_box(2, 2, downstream=True)
        assert snapshot.hit_test(caret.page, caret.x, caret.top) == (2, 2)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--table-edit")
        tables_by_variant.append(table_pages)
    direct, inherited, override = tables_by_variant
    assert direct == inherited != override


def check_default_row_split(session, target):
    def path(variant):
        return TESTS / "fixtures" / f"physical-default-row-split-{variant}.docx"

    reference = None
    for variant in ("split-direct", "implicit-direct", "implicit", "inert-look"):
        fixture = path(variant)
        opened = session.open_sized_section_pages(fixture.read_bytes())
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", fixture))
        assert len(native) == snapshot.page_count == 2
        if reference is None:
            reference = native
        else:
            assert native == reference and snapshot.reuse[2] == 2
        for page, output in enumerate(native):
            assert json.loads(snapshot.page_json(page)) == output["rows"]
            row, = json.loads(snapshot.page_table_rows_json(page))
            assert [row] == output["tables"]
            for cell in row["cells"]:
                for line in cell["rows"]:
                    assert snapshot.hit_test(page, line["x"], line["baseline"]) is None
        caret = snapshot.caret_box(2, 2, downstream=True)
        assert snapshot.hit_test(caret.page, caret.x, caret.top) == (2, 2)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", fixture, "--table-edit")
    for variant in ("mixed-implicit", "conditional"):
        check_sectioned_rejection(session, target, path(variant))


def check_vertical_table_merge(session, target):
    from docx import Document

    path = TESTS / "fixtures" / "physical-vertical-table-merge.docx"
    opened = session.open_sized_section_pages(path.read_bytes())
    snapshot = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    assert snapshot.page_count == len(native) == 3
    for page, output in enumerate(native):
        assert json.loads(snapshot.page_table_rows_json(page)) == output["tables"]
        assert json.loads(snapshot.page_json(page)) == output["rows"]
    restart, continuation = native[1]["tables"]
    assert restart["cells"][0]["row_span"] == 2
    assert continuation["cells"][0]["row_span"] == 0 and not continuation["cells"][0]["lines"]
    row = restart["cells"][0]["rows"][-1]
    assert snapshot.hit_test(1, row["x"], row["top"]) is None
    caret = snapshot.caret_box(2, 2, downstream=True)
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--table-edit")
    document = Document(BytesIO(edited))
    assert document.paragraphs[1].text == "Af!ter"
    assert document.tables[0].cell(1, 0).text == document.tables[0].cell(0, 0).text


def check_minimum_table_row_height(session, target):
    from docx import Document
    from docx.enum.table import WD_ROW_HEIGHT_RULE

    path = TESTS / "fixtures" / "physical-minimum-table-row-height.docx"
    opened = session.open_sized_section_pages(path.read_bytes())
    snapshot = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    assert snapshot.page_count == len(native) == 4
    for page, output in enumerate(native):
        assert json.loads(snapshot.page_table_rows_json(page)) == output["tables"]
        assert json.loads(snapshot.page_json(page)) == output["rows"]
    row, = native[2]["tables"]
    assert row["bottom"] - row["top"] == 2240
    caret = snapshot.caret_box(2, 2, downstream=True)
    assert caret.page == 3 and snapshot.hit_test(caret.page, caret.x, caret.top) == (2, 2)
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--table-edit")
    document = Document(BytesIO(edited))
    assert document.tables[0].rows[1].height_rule == WD_ROW_HEIGHT_RULE.AT_LEAST
    assert document.tables[0].rows[1].height.twips == 700


def check_exact_table_row_height(session, target):
    from docx import Document
    from docx.enum.table import WD_ROW_HEIGHT_RULE
    from xml.etree import ElementTree as ET

    path = TESTS / "fixtures" / "physical-exact-table-row-height.docx"
    original = path.read_bytes()
    opened = session.open_sized_section_pages(original)
    snapshot = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    assert snapshot.page_count == len(native) == 4
    for page, output in enumerate(native):
        assert json.loads(snapshot.page_table_rows_json(page)) == output["tables"]
        assert json.loads(snapshot.page_json(page)) == output["rows"]
    row, = native[2]["tables"]
    assert (row["row"], row["fragment_start"], row["fragment_end"]) == (1, 0, 1)
    assert (row["top"], row["bottom"]) == (640, 2880)
    ink = row["cells"][0]["rows"][0]
    assert snapshot.hit_test(2, ink["x"], ink["top"]) is None
    clipping = path.with_stem(path.stem + "-clip")
    diagnostic = json.loads(native_output(target, "next_page_sections", clipping, "--diagnostic"))
    try:
        session.open_sized_section_pages(clipping.read_bytes())
    except ValueError as error:
        assert str(error) == diagnostic
    else:
        raise AssertionError("one layout unit of clipping must reject the opening")
    caret = snapshot.caret_box(2, 2, downstream=True)
    assert caret.page == 3 and snapshot.hit_test(caret.page, caret.x, caret.top) == (2, 2)
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--table-edit")
    document = Document(BytesIO(edited))
    assert document.paragraphs[1].text == "Af!ter"
    assert document.tables[0].rows[1].height_rule == WD_ROW_HEIGHT_RULE.EXACTLY
    assert document.tables[0].rows[1].height.twips == 700
    w = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"

    def table(package):
        return ET.tostring(ET.fromstring(package.read("word/document.xml")).find(f".//{w}tbl"))

    with ZipFile(BytesIO(original)) as before, ZipFile(BytesIO(edited)) as after:
        assert set(before.namelist()) == set(after.namelist())
        assert [n for n in before.namelist() if before.read(n) != after.read(n)] == ["word/document.xml"]
        assert table(before) == table(after)


def check_fixed_grid_table_alignment(target):
    from docx import Document
    from docx.enum.table import WD_TABLE_ALIGNMENT
    from xml.etree import ElementTree as ET

    session = LayoutSession(FONT.read_bytes(), 768)
    w = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"

    def table(package):
        return ET.tostring(ET.fromstring(package.read("word/document.xml")).find(f".//{w}tbl"))

    for name, x in (("left", 640), ("center", 961), ("right", 1283)):
        path = TESTS / "fixtures" / f"physical-fixed-grid-align-{name}.docx"
        original = path.read_bytes()
        opened = session.open_sized_section_pages(original)
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert snapshot.page_count == len(native) == 3
        assert snapshot.reuse[2] == (0 if name == "left" else 1)
        for page, expected in enumerate(native):
            assert json.loads(snapshot.page_table_rows_json(page)) == expected["tables"]
            assert json.loads(snapshot.page_json(page)) == expected["rows"]
            for row in expected["tables"]:
                assert row["x"] == x and [cell["x"] for cell in row["cells"]] == [x, x + 2560]
                ink = row["cells"][0]["rows"][0]
                assert ink["x"] == x + 128
                assert snapshot.hit_test(page, ink["x"], ink["top"]) is None
        caret = snapshot.caret_box(2, 2, downstream=True)
        assert snapshot.hit_test(caret.page, caret.x, caret.top) == (2, 2)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--table-edit")
        document = Document(BytesIO(edited))
        assert document.paragraphs[1].text == "Af!ter"
        assert document.tables[0].alignment == WD_TABLE_ALIGNMENT[name.upper()]
        with ZipFile(BytesIO(original)) as before, ZipFile(BytesIO(edited)) as after:
            assert set(before.namelist()) == set(after.namelist())
            assert [n for n in before.namelist() if before.read(n) != after.read(n)] == ["word/document.xml"]
            assert table(before) == table(after)
    check_sectioned_rejection(session, target, path.with_name("physical-fixed-grid-align-height.docx"))


def check_direct_run_colors(session, target):
    from docx import Document

    for suffix in ("", "-alternate"):
        path = TESTS / "fixtures" / f"physical-direct-run-colors{suffix}.docx"
        source = path.read_bytes()
        opened = session.open_sized_section_pages(source)
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        for page, output in enumerate(native):
            assert json.loads(snapshot.page_glyph_colors_json(page)) == output["colors"]
            assert json.loads(snapshot.page_json(page)) == output["rows"]
        assert snapshot.page_glyph_colors_json(snapshot.page_count) is None
        caret = snapshot.caret_box(1, 2, downstream=True)
        assert snapshot.hit_test(caret.page, caret.x, caret.top) == (1, 2)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--color-edit")
        rendered = Document(BytesIO(edited))
        expected = ["A03050", "3070C0"] if suffix else ["C02030", "2050B0"]
        assert [str(run.font.color.rgb) for run in rendered.paragraphs[0].runs[:2]] == expected
        assert rendered.paragraphs[1].text == "Af!ter"
        with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
            assert set(before.namelist()) == set(after.namelist())
            assert {n for n in before.namelist() if before.read(n) != after.read(n)} == {
                "word/document.xml",
            }


def check_variant_page_stories(session, target, variant):
    from docx import Document

    path = TESTS / "fixtures" / f"physical-{variant}-page-stories.docx"
    source = path.read_bytes()
    opened = session.open_sized_section_pages(source)
    snapshot = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    assert snapshot.page_count == len(native) == 4
    for page, result in enumerate(native):
        assert json.loads(snapshot.page_json(page)) == result["rows"]
        assert json.loads(snapshot.page_glyph_colors_json(page)) == []
        for kind in ("header", "footer"):
            found = snapshot.page_story_json(page, kind)
            expected = result[kind]
            if expected is None:
                assert found is None
            else:
                actual = json.loads(found)
                del actual["layout"]["reuse"], expected["layout"]["reuse"]
                assert actual == expected
                assert bool(actual["glyph_colors"]) == (variant == "colored")
                assert actual["inherited"] == (page == 3)
                for row in actual["rows"]:
                    assert snapshot.hit_test(page, row["x"], row["top"]) is None
    caret = snapshot.caret_box(7, 0, downstream=True)
    assert caret.page == 3
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--story-edit")
    doc = Document(BytesIO(edited))
    assert doc.paragraphs[7].text == "!Row 8"
    assert doc.sections[1].first_page_header.paragraphs[0].text == "First"
    if variant == "colored":
        inherited = doc.sections[1]
        assert inherited.first_page_header.is_linked_to_previous
        [first] = inherited.first_page_header.paragraphs[0].runs
        assert str(first.font.color.rgb) == "C02030"
        plain, rgb = inherited.footer.paragraphs[0].runs
        assert (plain.text, plain.font.color.rgb) == ("Foo", None)
        assert (rgb.text, str(rgb.font.color.rgb)) == ("ter", "633099")
    with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
        assert set(before.namelist()) == set(after.namelist())
        assert {n for n in before.namelist() if before.read(n) != after.read(n)} == {"word/document.xml"}


def check_odd_page_section(session, target):
    from docx import Document
    from docx.enum.section import WD_SECTION_START

    path = TESTS / "fixtures" / "physical-odd-page-section.docx"
    opened = session.open_sized_section_pages(path.read_bytes())
    snapshot = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    assert snapshot.page_count == len(native) == 5
    assert [snapshot.is_parity_blank(i) for i in range(5)] == [False, False, False, True, False]
    assert snapshot.is_parity_blank(5) is None
    for page, result in enumerate(native):
        assert snapshot.is_parity_blank(page) == result["parityBlank"]
        assert json.loads(snapshot.page_json(page)) == result["rows"]
    assert snapshot.page_story_json(3, "header") is None
    assert snapshot.hit_test(3, 640, 3200) is None
    caret = snapshot.caret_box(7, 0, downstream=True)
    assert caret.page == 4
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--story-edit")
    doc = Document(BytesIO(edited))
    assert doc.sections[1].start_type == WD_SECTION_START.ODD_PAGE
    assert doc.paragraphs[7].text == "!Row 8"


def check_direct_hyperlinks(session, target):
    from docx import Document

    for name in ("physical-direct-hyperlink", "physical-direct-hyperlink-alternate", "physical-hyperlink-break-line"):
        path = TESTS / "fixtures" / f"{name}.docx"
        source = path.read_bytes()
        opened = session.open_sized_section_pages(source)
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        for page, output in enumerate(native):
            assert json.loads(snapshot.page_links_json(page)) == output["links"]
            assert json.loads(snapshot.page_json(page)) == output["rows"]
        assert snapshot.page_links_json(snapshot.page_count) is None
        first, second = native[0]["links"]
        assert [(r["start"], r["end"]) for r in (first, second)] == [(4, 15), (4, 15)]
        rect = first["rect"]
        assert snapshot.hit_test(rect["page"], rect["left"], rect["top"]) == (0, 4)
        expect_value_error(opened.preview_insert, rect["page"], rect["left"], rect["top"], "!")
        caret = snapshot.caret_box(1, 2, downstream=True)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--link-edit")
        doc = Document(BytesIO(edited))
        assert doc.paragraphs[0].hyperlinks[0].url == first["target"]
        if name == "physical-hyperlink-break-line":
            assert doc.paragraphs[0].hyperlinks[0].text == "Alpha\nDelta"
            assert first["rect"]["top"] < second["rect"]["top"]
        assert doc.paragraphs[1].text == "Af!ter"
        with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
            assert set(before.namelist()) == set(after.namelist())
            changed = {n for n in before.namelist() if before.read(n) != after.read(n)}
            assert changed == {"word/document.xml"}
            tag = rb"<w:hyperlink\b[^>]*>.*?</w:hyperlink>"
            assert re.findall(tag, before.read("word/document.xml")) == re.findall(tag, after.read("word/document.xml"))
    check_sectioned_rejection(session, target, TESTS / "fixtures/physical-hyperlink-break-page.docx")

    path = TESTS / "fixtures" / "physical-hyperlink-tab-left.docx"
    source = path.read_bytes()
    opened = session.open_sized_section_pages(source)
    g = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    for page, output in enumerate(native):
        assert json.loads(g.page_links_json(page)) == output["links"]
        assert json.loads(g.page_json(page)) == output["rows"]
    region, = native[0]["links"]
    assert (region["start"], region["end"]) == (3, 6)
    a, b = (g.caret_box(0, offset, downstream=True) for offset in (4, 5))
    assert region["rect"]["left"] < a.x < b.x < region["rect"]["right"]
    assert "read-only" in expect_value_error(opened.preview_insert, a.page, a.x, a.top, "!")
    caret = g.caret_box(1, 2, downstream=True)
    preview = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert preview == native_output(target, "next_page_sections", path, "--link-edit")
    assert Document(BytesIO(preview)).paragraphs[0].hyperlinks[0].text == "A\tB"
    with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(preview)) as after:
        assert set(before.namelist()) == set(after.namelist())
        main = "word/document.xml"
        assert {part for part in before.namelist() if before.read(part) != after.read(part)} == {main}
        tag = rb"<w:hyperlink\b[^>]*>.*?</w:hyperlink>"
        assert re.findall(tag, before.read(main)) == re.findall(tag, after.read(main))
    for kind in ("unset", "right"):
        check_sectioned_rejection(session, target, path.with_name(f"physical-hyperlink-tab-{kind}.docx"))


def check_inline_images(session, target):
    from docx import Document

    def picture_markup(element):
        return (element.tag, dict(element.attrib), (element.text or "").strip(),
                [picture_markup(child) for child in element])

    controls = {
        "jpeg": ("wrong-mime", "truncated"),
        "gif": ("animated", "truncated", "wrong-mime"),
        "bmp": ("truncated", "wrong-mime"),
        "tiff": ("truncated", "wrong-mime"),
        "crop": ("empty",),
    }
    for name in ("png", "png-alternate", "jpeg", "gif", "bmp", "tiff", "crop",
                 "flip-horizontal", "flip-vertical", "flip-off",
                 "rotation-zero", "rotation-quarter", "rotation-half", "rotation-three-quarter"):
        for suffix in controls.get(name, ()):
            invalid = TESTS / "fixtures" / f"physical-inline-{name}-{suffix}.docx"
            expected = json.loads(native_output(target, "next_page_sections", invalid, "--diagnostic"))
            assert str(expect_value_error(session.open_sized_section_pages, invalid.read_bytes())) == expected
        path = TESTS / "fixtures" / f"physical-inline-{name}.docx"
        source = path.read_bytes()
        opened = session.open_sized_section_pages(source)
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert snapshot.page_count == len(native) == 3
        for page, output in enumerate(native):
            assert json.loads(snapshot.page_images_json(page)) == output["images"]
            assert json.loads(snapshot.page_json(page)) == output["rows"]
        image, = native[1]["images"]
        assert image["mime_type"] == (
            "image/bmp" if name == "crop" or name.startswith(("flip-", "rotation-")) else f"image/{name.split('-')[0]}"
        )
        assert image.get("crop") == ([50000, 50000, 0, 0] if name == "crop" else None)
        assert image.get("flip_horizontal") == {"flip-horizontal": True, "flip-off": False}.get(name)
        assert image.get("flip_vertical") == {"flip-vertical": True, "flip-off": False}.get(name)
        assert image.get("rotation_degrees") == {
            "rotation-zero": 0, "rotation-quarter": 90,
            "rotation-half": 180, "rotation-three-quarter": 270,
        }.get(name)
        assert snapshot.page_images_json(3) is None
        assert snapshot.image_png("word/media/absent.png") is None
        assert snapshot.image_bytes("word/media/absent.png") is None
        assert snapshot.image_paint("word/media/absent.png") is None
        assert snapshot.hit_test(1, image["x"], image["top"]) is None
        expect_value_error(opened.preview_insert, 1, image["x"], image["top"], "!")
        if name not in ("png", "rotation-zero"):
            assert snapshot.reuse[2] == 3
        caret = snapshot.caret_box(2, 2, downstream=True)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--image-edit")
        doc = Document(BytesIO(edited))
        assert doc.paragraphs[2].text == "Af!ter"
        picture, = doc.inline_shapes
        assert (picture.width.pt, picture.height.pt) == (40, 40 if name.startswith("rotation-") else 34)
        with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
            assert set(before.namelist()) == set(after.namelist())
            media = before.read(image["part_name"])
            assert snapshot.image_bytes(image["part_name"]) == media == after.read(image["part_name"])
            assert snapshot.image_png(image["part_name"]) == (media if name.startswith("png") else None)
            mime, paint = snapshot.image_paint(image["part_name"])
            if name == "tiff":
                assert mime == "image/bmp" and paint.startswith(b"BM")
                bmp_control = TESTS / "fixtures/physical-inline-bmp.docx"
                with ZipFile(bmp_control) as bmp:
                    assert paint[54:] == bmp.read("word/media/image1.bmp")[54:]
            else:
                assert (mime, paint) == (image["mime_type"], media)
            assert {n for n in before.namelist() if before.read(n) != after.read(n)} == {"word/document.xml"}
        original_picture, = Document(BytesIO(source)).inline_shapes
        assert picture_markup(picture._inline) == picture_markup(original_picture._inline)


    check_sectioned_rejection(session, target, TESTS / "fixtures/physical-inline-flip-with-crop.docx")
    for name in ("diagonal", "non-square", "with-crop", "with-flip"):
        check_sectioned_rejection(session, target, TESTS / "fixtures" / f"physical-inline-rotation-{name}.docx")


def check_margin_links(session, target):
    for role in ("header", "footer"):
        check_story_link_owner(session, target, role)


def check_variant_story_links(session, target):
    from docx import Document

    folder = TESTS / "fixtures"
    path = folder / "physical-variant-story-links-linked.docx"
    source = path.read_bytes()
    opening = session.open_sized_section_pages(source)
    caret = opening.geometry.caret_box(5, 5, downstream=True)
    edited = opening.preview_insert(caret.page, caret.x, caret.top, " Alpha" * 24)
    assert edited == native_output(target, "next_page_sections", path, "--variant-link-reflow")
    assert Document(BytesIO(edited)).paragraphs[5].text == "Row 6" + " Alpha" * 24
    with ZipFile(BytesIO(source)) as a, ZipFile(BytesIO(edited)) as b:
        assert a.namelist() == b.namelist()
        assert [name for name in a.namelist() if a.read(name) != b.read(name)] == ["word/document.xml"]
    with tempfile.TemporaryDirectory(prefix="rocx-variant-links-", dir=Path(target).parent) as scratch:
        after = Path(scratch) / "edited.docx"
        after.write_bytes(edited)
        for probe, g in ((path, opening.geometry), (after, session.open_sized_section_pages(edited).geometry)):
            native = json.loads(native_output(target, "next_page_sections", probe))
            assert len(native) == g.page_count
            for i, page in enumerate(native):
                for role in ("header", "footer"):
                    story = json.loads(g.page_story_json(i, role))
                    # The native oracle opens cold while Python can reuse its
                    # layouts from the previous opening.
                    del story["layout"]["reuse"]
                    del page[role]["layout"]["reuse"]
                    assert story == page[role], (probe.name, i, role)
                    assert all(g.hit_test(i, r["left"], r["top"]) is None for r in story["links"])
    check_sectioned_rejection(session, target, folder / "physical-variant-story-links-non-http.docx")


def check_story_link_owner(session, target, role):
    from docx import Document

    def path(name):
        return TESTS / "fixtures" / f"physical-{role}-links-{name}.docx"

    for kind in ("local", "inherited"):
        case_session = LayoutSession(FONT.read_bytes(), 768)
        source = path(kind).read_bytes()
        opened = case_session.open_sized_section_pages(source)
        g = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path(kind)))
        for page, output in enumerate(native):
            story = json.loads(g.page_story_json(page, role))
            assert story == output[role]
            assert story["links"]
            owner = "local" if page == 2 and kind == "local" else "first"
            assert all(r["target"] == f"https://example.invalid/{owner}-{role}" for r in story["links"])
            assert all(g.hit_test(page, r["left"], r["top"]) is None for r in story["links"])
            assert json.loads(g.page_links_json(page)) == []
        caret = g.caret_box(7, 0, downstream=True)
        preview = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert preview == native_output(target, "next_page_sections", path(kind), "--story-edit")
        first, last = Document(BytesIO(preview)).sections
        assert getattr(first, role).paragraphs[0].hyperlinks[0].url == f"https://example.invalid/first-{role}"
        assert getattr(last, role).paragraphs[0].hyperlinks[0].url == f"https://example.invalid/{owner}-{role}"
        with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(preview)) as after:
            assert before.namelist() == after.namelist()
            assert {part for part in before.namelist() if before.read(part) != after.read(part)} == {"word/document.xml"}
    check_sectioned_rejection(session, target, path("non-http"))


def check_picture_links(session, target):
    from docx import Document
    from xml.etree import ElementTree as ET

    path = TESTS / "fixtures" / "physical-hyperlink-picture-linked.docx"
    source = path.read_bytes()
    opened = session.open_sized_section_pages(source)
    g = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    for page, output in enumerate(native):
        assert json.loads(g.page_images_json(page)) == output["images"]
        assert json.loads(g.page_json(page)) == output["rows"]
    image, = native[1]["images"]
    assert image["link_target"] == "https://example.invalid/picture"
    assert json.loads(g.page_links_json(1)) == []
    assert g.hit_test(1, image["x"] + 1, image["top"] + 1) is None
    caret = g.caret_box(2, 2, downstream=True)
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--image-edit")
    doc = Document(BytesIO(edited))
    assert doc.paragraphs[2].text == "Af!ter"
    assert doc.paragraphs[1].hyperlinks[0].url == image["link_target"]
    with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
        assert before.namelist() == after.namelist()
        main = "word/document.xml"
        assert {name for name in before.namelist() if before.read(name) != after.read(name)} == {main}
        tag = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}hyperlink"
        def picture_markup(package):
            node, = ET.fromstring(package.read(main)).iter(tag)
            return ET.canonicalize(ET.tostring(node))
        assert picture_markup(before) == picture_markup(after)
        assert before.read(image["part_name"]) == g.image_bytes(image["part_name"])
    for name in ("mixed", "non-http"):
        check_sectioned_rejection(session, target, path.with_name(f"physical-hyperlink-picture-{name}.docx"))


def check_floating_text_boxes(session, target):
    from lxml import etree

    folder = TESTS / "fixtures"
    for page, kind in enumerate(("normal", "short")):
        path = folder / f"physical-floating-textbox-{kind}.docx"
        source = path.read_bytes()
        opened = session.open_sized_section_pages(source)
        g = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert [json.loads(g.page_text_boxes_json(i)) for i in range(g.page_count)] == [
            p["textBoxes"] for p in native
        ]
        box, = native[page]["textBoxes"]
        assert box["floating"] and (box["x"], box["top"]) == (112 * 64, 28 * 64)
        anchor = g.caret_box(6, 0, downstream=True)
        assert anchor.page == page
        try:
            opened.preview_insert(anchor.page, anchor.x, anchor.top, "!")
        except ValueError as error:
            assert "floating text box anchor paragraphs are read-only" in str(error)
        else:
            raise AssertionError("floating text box anchor accepted an edit")
        first = g.caret_box(0, 1, downstream=True)
        edited = opened.preview_insert(first.page, first.x, first.top, " Alpha" * 24)
        assert edited == native_output(target, "next_page_sections", path, "--floating-repage")
        if kind == "normal":
            moved = session.open_sized_section_pages(edited).geometry
            moved_anchor = moved.caret_box(6, 0, downstream=True)
            assert moved_anchor.page > page
            assert json.loads(moved.page_text_boxes_json(moved_anchor.page)) == [box]
            assert json.loads(moved.page_text_boxes_json(page)) == []
        with ZipFile(BytesIO(source)) as a, ZipFile(BytesIO(edited)) as b:
            main = "word/document.xml"
            assert a.namelist() == b.namelist()
            assert [name for name in a.namelist() if a.read(name) != b.read(name)] == [main]
            anchor_tag = "{http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing}anchor"
            nodes = [next(etree.fromstring(book.read(main)).iter(anchor_tag)) for book in (a, b)]
            assert etree.tostring(nodes[0], method="c14n", exclusive=True) == etree.tostring(
                nodes[1], method="c14n", exclusive=True
            )
    for kind in ("behind", "square", "beyond-page"):
        check_sectioned_rejection(session, target, folder / f"physical-floating-textbox-{kind}.docx")


def check_labeled_shapes(session, target):
    from lxml import etree

    folder = TESTS / "fixtures"
    for kind in ("rectangle", "ellipse", "textbox-wide", "textbox-mixed"):
        path = folder / f"physical-labeled-shape-{kind}.docx"
        source = path.read_bytes()
        opened = session.open_sized_section_pages(source)
        g = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert [json.loads(g.page_labeled_shapes_json(i)) for i in range(g.page_count)] == [
            page["labeledShapes"] for page in native
        ]
        assert g.page_labeled_shapes_json(g.page_count) is None
        assert [json.loads(g.page_text_boxes_json(i)) for i in range(g.page_count)] == [
            page["textBoxes"] for page in native
        ]
        assert g.page_text_boxes_json(g.page_count) is None
        shape, = native[0]["labeledShapes"] + native[0]["textBoxes"]
        assert g.hit_test(0, shape["x"] + shape["width"] // 2, shape["top"] + shape["height"] // 2) is None
        caret = g.caret_box(2, 2, downstream=True)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--image-edit")
        with ZipFile(BytesIO(source)) as a, ZipFile(BytesIO(edited)) as b:
            main = "word/document.xml"
            assert a.namelist() == b.namelist()
            assert [name for name in a.namelist() if a.read(name) != b.read(name)] == [main]
            drawing = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}drawing"
            nodes = [next(etree.fromstring(book.read(main)).iter(drawing)) for book in (a, b)]
            assert etree.tostring(nodes[0], method="c14n", exclusive=True) == etree.tostring(
                nodes[1], method="c14n", exclusive=True
            )
    for kind in ("textbox-tiny", "textbox", "floating", "oversize"):
        check_sectioned_rejection(session, target, folder / f"physical-labeled-shape-{kind}.docx")


def check_column_charts(session, target):
    from docx import Document

    folder = TESTS / "fixtures"
    for kind in ("positive", "negative", "fractional", "wider", "zero"):
        path = folder / f"physical-column-chart-{kind}.docx"
        source = path.read_bytes()
        opened = session.open_sized_section_pages(source)
        g = opened.geometry
        oracle = json.loads(native_output(target, "next_page_sections", path))
        assert [json.loads(g.page_charts_json(i)) for i in range(g.page_count)] == [
            page["charts"] for page in oracle
        ]
        assert g.page_charts_json(g.page_count) is None
        chart, = oracle[0]["charts"]
        if kind == "zero":
            assert "bar" not in chart["columns"][1]
        bar = chart["columns"][0]["bar"]
        assert g.hit_test(0, chart["x"] + bar["left"], chart["top"] + bar["top"]) is None
        caret = g.caret_box(2, 2, downstream=True)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--chart-edit")
        assert Document(BytesIO(edited)).paragraphs[2].text == "Af!ter"
        with ZipFile(BytesIO(source)) as a, ZipFile(BytesIO(edited)) as b:
            assert a.namelist() == b.namelist()
            assert [name for name in a.namelist() if a.read(name) != b.read(name)] == ["word/document.xml"]
            assert a.read(chart["part_name"]) == b.read(chart["part_name"])
    for kind in ("precision", "axis-mismatch", "tiny"):
        check_sectioned_rejection(session, target, folder / f"physical-column-chart-{kind}.docx")


def check_math_fraction(session, target):
    from docx import Document
    from lxml import etree

    folder = TESTS / "fixtures"
    path = folder / "physical-math-fraction-stacked.docx"
    source = path.read_bytes()
    opened = session.open_sized_section_pages(source)
    g = opened.geometry
    expected = json.loads(native_output(target, "next_page_sections", path))
    assert [json.loads(g.page_fractions_json(i)) for i in range(g.page_count)] == [
        page["fractions"] for page in expected
    ]
    assert g.page_fractions_json(g.page_count) is None
    fraction, = expected[0]["fractions"]
    assert g.hit_test(0, fraction["x"] + fraction["width"] // 2, fraction["top"] + fraction["rule_top"]) is None
    caret = g.caret_box(2, 2, downstream=True)
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--fraction-edit")
    assert Document(BytesIO(edited)).paragraphs[2].text == "Af!ter"
    main = "word/document.xml"
    math = "{http://schemas.openxmlformats.org/officeDocument/2006/math}oMath"
    with ZipFile(BytesIO(source)) as a, ZipFile(BytesIO(edited)) as b:
        assert a.namelist() == b.namelist()
        assert [name for name in a.namelist() if a.read(name) != b.read(name)] == [main]
        nodes = [list(etree.fromstring(book.read(main)).iter(math)) for book in (a, b)]
        assert all(len(n) == 1 for n in nodes)
        assert etree.tostring(nodes[0][0], method="c14n", exclusive=True) == etree.tostring(
            nodes[1][0], method="c14n", exclusive=True
        )
    spill = folder / "physical-math-fraction-spill.docx"
    spill_geometry = session.open_sized_section_pages(spill.read_bytes()).geometry
    spill_expected = json.loads(native_output(target, "next_page_sections", spill))
    assert [json.loads(spill_geometry.page_fractions_json(i)) for i in range(spill_geometry.page_count)] == [
        page["fractions"] for page in spill_expected
    ]
    for kind in ("linear", "mixed", "small"):
        check_sectioned_rejection(session, target, folder / f"physical-math-fraction-{kind}.docx")


def check_inline_ellipses(target):
    from docx import Document
    from lxml import etree

    session = LayoutSession(FONT.read_bytes(), 768)
    for variant in ("fit", "recolor", "spill"):
        path = TESTS / "fixtures" / f"physical-inline-ellipse-{variant}.docx"
        source = path.read_bytes()
        opened = session.open_sized_section_pages(source)
        g = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert len(native) == g.page_count
        for page, expected in enumerate(native):
            assert json.loads(g.page_ellipses_json(page)) == expected["ellipses"]
        assert g.page_ellipses_json(g.page_count) is None
        page = 1 if variant == "spill" else 0
        shape, = json.loads(g.page_ellipses_json(page))
        assert not json.loads(g.page_images_json(page))
        assert g.hit_test(page, shape["x"] + 10, shape["top"] + 10) is None
        if variant == "recolor":
            assert g.reuse[2] == g.page_count
        caret = g.caret_box(2, 2, downstream=True)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--image-edit")
        readback = Document(BytesIO(edited))
        assert readback.paragraphs[2].text == "Af!ter"
        original_shape, = Document(BytesIO(source)).inline_shapes
        edited_shape, = readback.inline_shapes
        # The editor can hoist a namespace declaration onto the main root.
        assert etree.tostring(original_shape._inline, method="c14n", exclusive=True) == etree.tostring(
            edited_shape._inline, method="c14n", exclusive=True
        )
        with ZipFile(BytesIO(source)) as a, ZipFile(BytesIO(edited)) as b:
            main = "word/document.xml"
            assert a.namelist() == b.namelist()
            assert [name for name in a.namelist() if a.read(name) != b.read(name)] == [main]
    check_sectioned_rejection(session, target, TESTS / "fixtures/application-corpus/writer-inline-ellipse.docx")


def check_minimum_line_spacing(session, target):
    from docx import Document
    from docx.enum.text import WD_LINE_SPACING

    path = TESTS / "fixtures" / "physical-minimum-line-spacing.docx"
    opened = session.open_sized_pages(path.read_bytes())
    snapshot = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    assert snapshot.page_count == len(native) == 2
    for page, output in enumerate(native):
        assert json.loads(snapshot.page_json(page)) == output["rows"]
    beta = snapshot.caret_box(1, 6, downstream=True)
    after = snapshot.caret_box(2, 2, downstream=True)
    assert (beta.page, beta.bottom - beta.top, after.top - beta.top) == (1, 894, 1280)
    assert snapshot.hit_test(1, beta.x, beta.bottom + 1) is None
    edited = opened.preview_insert(after.page, after.x, after.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--spacing-edit")
    formatting = Document(BytesIO(edited)).paragraphs[1].paragraph_format
    assert formatting.line_spacing_rule == WD_LINE_SPACING.AT_LEAST
    assert formatting.line_spacing.pt == 20


def check_auto_line_spacing(target):
    from docx import Document
    from docx.enum.text import WD_LINE_SPACING

    session = LayoutSession(FONT.read_bytes(), 768)
    for suffix, expected in [("single", [3, 1]), ("multiple", [2, 2])]:
        path = TESTS / "fixtures" / f"physical-auto-line-spacing-{suffix}.docx"
        data = path.read_bytes()
        opened = session.open_sized_pages(data)
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path, "--auto-spacing"))
        assert snapshot.page_count == len(native) == 2
        assert [len(page["rows"]) for page in native] == expected
        for page, output in enumerate(native):
            assert json.loads(snapshot.page_json(page)) == output["rows"]
    assert snapshot.reuse[1:] == (3, 0)
    assert session.open_sized_pages(data).geometry.reuse[2] == 2
    beta = snapshot.caret_box(1, 6, downstream=True)
    after = snapshot.caret_box(2, 2, downstream=True)
    assert (beta.page, beta.bottom - beta.top, after.top - beta.top) == (1, 894, 1118)
    assert snapshot.hit_test(1, beta.x, beta.top) == (1, 6)
    assert snapshot.hit_test(1, beta.x, beta.bottom + 1) is None
    edited = opened.preview_insert(after.page, after.x, after.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--auto-spacing-edit")
    readback = Document(BytesIO(edited))
    assert [p.text for p in readback.paragraphs] == ["Before", "Alpha\nBeta", "Af!ter"]
    assert readback.paragraphs[1].paragraph_format.line_spacing_rule == WD_LINE_SPACING.MULTIPLE
    assert readback.paragraphs[1].paragraph_format.line_spacing == 1.25
    with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(edited)) as after:
        assert set(before.namelist()) == set(after.namelist())
        assert {n for n in before.namelist() if before.read(n) != after.read(n)} == {"word/document.xml"}
    check_sectioned_rejection(session, target, path)


def check_inherited_spacing(target):
    from docx import Document

    def pages(snapshot):
        return [json.loads(snapshot.page_json(i)) for i in range(snapshot.page_count)]

    session = LayoutSession(FONT.read_bytes(), 768)
    for suffix in ("control", "inherited"):
        path = TESTS / "fixtures" / f"physical-inherited-spacing-{suffix}.docx"
        data = path.read_bytes()
        opened = session.open_sized_section_pages(data)
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert pages(snapshot) == [page["rows"] for page in native]
    assert snapshot.reuse[1:] == (7, 0)
    for para, offset in ((0, 2), (3, 9), (4, 6)):
        caret = snapshot.caret_box(para, offset, downstream=True)
        assert snapshot.hit_test(caret.page, caret.x, caret.top) == (para, offset)
    caret = snapshot.caret_box(4, 6, downstream=True)
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--inherited-spacing-edit")
    warm = session.open_sized_section_pages(edited).geometry
    cold = LayoutSession(FONT.read_bytes(), 768).open_sized_section_pages(edited).geometry
    assert pages(warm) == pages(cold)
    assert warm.reuse[2] >= 2
    assert Document(BytesIO(edited)).paragraphs[4].text == "Nearby! edit"
    with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(edited)) as after:
        assert set(before.namelist()) == set(after.namelist())
        assert [n for n in before.namelist() if before.read(n) != after.read(n)] == ["word/document.xml"]


def check_direct_underlines(session, target):
    from docx import Document

    for suffix in ("-plain", ""):
        path = TESTS / "fixtures" / f"physical-direct-underlines{suffix}.docx"
        data = path.read_bytes()
        source = session.open_sized_section_pages(data)
        snapshot = source.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert snapshot.page_count == len(native) == 2
        for page, output in enumerate(native):
            assert json.loads(snapshot.page_underlines_json(page)) == output["underlines"]
            assert json.loads(snapshot.page_json(page)) == output["rows"]
        assert snapshot.page_underlines_json(2) is None
        if not suffix:
            caret = snapshot.caret_box(1, 2, downstream=True)
            edited = source.preview_insert(caret.page, caret.x, caret.top, "!")
            assert edited == native_output(target, "next_page_sections", path, "--underline-edit")
            doc = Document(BytesIO(edited))
            assert [run.underline for run in doc.paragraphs[0].runs] == [True, True, None]
            assert doc.paragraphs[1].text == "Af!ter"
            with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(edited)) as after:
                assert before.namelist() == after.namelist()
                assert {n for n in before.namelist() if before.read(n) != after.read(n)} == {"word/document.xml"}


def check_direct_left_tabs(session, target):
    from docx import Document

    for suffix, expected in (("", 1920), ("-alt", 2240)):
        path = TESTS / "fixtures" / f"physical-direct-left-tabs{suffix}.docx"
        data = path.read_bytes()
        opened = session.open_sized_section_pages(data)
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert snapshot.page_count == len(native) == 1
        assert json.loads(snapshot.page_json(0)) == native[0]["rows"]
        for start, end in ((1, 2), (5, 6)):
            rect, = snapshot.selection_rects((0, start), (0, end))
            assert rect.right == expected
            assert snapshot.hit_test(0, rect.right - 1, rect.top) == (0, end)
        caret = snapshot.caret_box(1, 2, downstream=True)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--tab-edit")
        doc = Document(BytesIO(edited))
        assert [p.text for p in doc.paragraphs] == ["A\tB\nC\tD", "Af!ter"]
        assert doc.paragraphs[0].paragraph_format.tab_stops[0].position.twips == (400 if not suffix else 500)


def check_default_tabs(target):
    from docx import Document
    from docx.oxml.ns import qn

    session = LayoutSession(FONT.read_bytes(), 768)
    for pitch, positions in ((300, (960, 1920)), (480, (1536, 3072))):
        path = TESTS / "fixtures" / f"physical-default-tabs-{pitch}.docx"
        source = path.read_bytes()
        opened = session.open_sized_section_pages(source)
        g = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert g.page_count == len(native) == 1
        assert json.loads(g.page_json(0)) == native[0]["rows"]
        if pitch == 480:
            assert g.reuse == (3, 1, 0)
        for offset, position in zip((1, 3), positions, strict=True):
            rect, = g.selection_rects((0, offset), (0, offset + 1))
            assert rect.right == 640 + position
            assert g.hit_test(0, rect.right - 1, rect.top) == (0, offset + 1)
        neighbor = g.caret_box(2, 2, downstream=True)
        preview = opened.preview_insert(neighbor.page, neighbor.x, neighbor.top, "!")
        assert preview == native_output(target, "next_page_sections", path, "--default-tab-edit")
        doc = Document(BytesIO(preview))
        assert [p.text for p in doc.paragraphs] == ["A\tB\tC", "MMMM\tD", "Af!ter"]
        assert doc.settings.element.find(qn("w:defaultTabStop")).get(qn("w:val")) == str(pitch)
        with ZipFile(BytesIO(source)) as a, ZipFile(BytesIO(preview)) as b:
            assert a.namelist() == b.namelist()
            assert [part for part in a.namelist() if a.read(part) != b.read(part)] == ["word/document.xml"]


def check_aligned_tabs(target):
    from docx import Document
    from docx.enum.text import WD_TAB_ALIGNMENT
    from lxml import etree

    session = LayoutSession(FONT.read_bytes(), 768)
    for suffix, alignment in (("", WD_TAB_ALIGNMENT.CENTER), ("-alt", WD_TAB_ALIGNMENT.RIGHT)):
        path = TESTS / "fixtures" / f"physical-aligned-tabs{suffix}.docx"
        data = path.read_bytes()
        opened = session.open_sized_section_pages(data)
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert snapshot.page_count == len(native) == 1
        assert json.loads(snapshot.page_json(0)) == native[0]["rows"]
        if suffix:
            assert snapshot.reuse == (2, 1, 0)
        for start in (1, 3, 8, 10):
            rect, = snapshot.selection_rects((0, start), (0, start + 1))
            assert snapshot.hit_test(0, rect.left + 1, rect.top) == (0, start)
            assert snapshot.hit_test(0, rect.right - 1, rect.top) == (0, start + 1)
        tab = snapshot.caret_box(0, 2, downstream=True)
        error = expect_value_error(opened.preview_insert, tab.page, tab.x, tab.top, "!")
        assert "range requires a plain direct body paragraph" in str(error)
        caret = snapshot.caret_box(1, 2, downstream=True)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--tab-edit")
        before, after = Document(BytesIO(data)), Document(BytesIO(edited))
        assert [p.text for p in after.paragraphs] == ["A\tB\tCD\nC\tD\tAB", "Af!ter"]
        assert [t.alignment for t in after.paragraphs[0].paragraph_format.tab_stops] == [
            alignment, WD_TAB_ALIGNMENT.RIGHT,
        ]
        assert (
            etree.tostring(before.paragraphs[0]._p, method="c14n", exclusive=True)
            == etree.tostring(after.paragraphs[0]._p, method="c14n", exclusive=True)
        )
        with ZipFile(BytesIO(data)) as old, ZipFile(BytesIO(edited)) as new:
            assert old.namelist() == new.namelist()
            assert {part for part in old.namelist() if old.read(part) != new.read(part)} == {"word/document.xml"}

    overlap = TESTS / "fixtures" / "physical-aligned-tabs-overlap.docx"
    error = expect_value_error(session.open_sized_section_pages, overlap.read_bytes())
    assert str(error) == json.loads(native_output(target, "next_page_sections", overlap, "--diagnostic"))
    assert "no positive selectable advance at scalar 1" in str(error)
    assert session.open_sized_section_pages(data).geometry.reuse == (2, 2, 1)


def check_decimal_tabs(target):
    from docx import Document
    from docx.enum.text import WD_TAB_ALIGNMENT
    from docx.oxml.ns import qn
    from lxml import etree

    font = FONT.read_bytes()
    session = LayoutSession(font, 768)

    def fixture(suffix):
        return TESTS / "fixtures" / f"physical-tab-decimal-witness{suffix}.docx"

    for suffix, alignment in (("", WD_TAB_ALIGNMENT.RIGHT), ("-decimal", WD_TAB_ALIGNMENT.DECIMAL)):
        path = fixture(suffix)
        data = path.read_bytes()
        opened = session.open_sized_section_pages(data)
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert snapshot.page_count == len(native) == 1
        assert json.loads(snapshot.page_json(0)) == native[0]["rows"]
        for start in (1, 8):
            rect, = snapshot.selection_rects((0, start), (0, start + 1))
            assert snapshot.hit_test(0, rect.left + 1, rect.top) == (0, start)
            assert snapshot.hit_test(0, rect.right - 1, rect.top) == (0, start + 1)
        if suffix:
            assert snapshot.reuse == (2, 1, 0)
            cold = LayoutSession(font, 768).open_sized_section_pages(data).geometry
            assert cold.page_json(0) == snapshot.page_json(0)
            for offset in (4, 10):
                caret = snapshot.caret_box(0, offset, downstream=True)
                assert caret.x == 3200
                assert snapshot.hit_test(caret.page, caret.x, caret.top) == (0, offset)
            tab = snapshot.caret_box(0, 2, downstream=True)
            error = expect_value_error(opened.preview_insert, tab.page, tab.x, tab.top, "!")
            assert "range requires a plain direct body paragraph" in str(error)

        after = snapshot.caret_box(1, 2, downstream=True)
        edited = opened.preview_insert(after.page, after.x, after.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--tab-edit")
        before, after = Document(BytesIO(data)), Document(BytesIO(edited))
        assert [p.text for p in after.paragraphs] == ["A\t12.3\nB\t4.56", "Af!ter"]
        assert after.paragraphs[0].paragraph_format.tab_stops[0].alignment == alignment
        assert after.settings.element.find(qn("w:decimalSymbol")).get(qn("w:val")) == "."
        assert (
            etree.tostring(before.paragraphs[0]._p, method="c14n", exclusive=True)
            == etree.tostring(after.paragraphs[0]._p, method="c14n", exclusive=True)
        )
        with ZipFile(BytesIO(data)) as old, ZipFile(BytesIO(edited)) as new:
            assert old.namelist() == new.namelist()
            assert {part for part in old.namelist() if old.read(part) != new.read(part)} == {"word/document.xml"}
    for suffix, message in (
        ("-comma", 'decimal tabs require explicit w:decimalSymbol w:val="."'),
        ("-invalid-field", "decimal tab at scalar 1 requires a field of ASCII digits"),
    ):
        path = fixture(suffix)
        error = expect_value_error(session.open_sized_section_pages, path.read_bytes())
        assert message in error
        assert error == json.loads(native_output(target, "next_page_sections", path, "--diagnostic"))
    assert session.open_sized_section_pages(data).geometry.reuse == (2, 2, 1)


def check_stored_simple_fields(session, target):
    from docx import Document
    from docx.oxml.ns import qn
    from lxml import etree

    unlocked = TESTS / "fixtures/physical-stored-simple-field-unlocked-page.docx"
    assert expect_value_error(session.open_sized_section_pages, unlocked.read_bytes()) == json.loads(
        native_output(target, "next_page_sections", unlocked, "--diagnostic")
    )
    for suffix, instruction in (("", "DATE"), ("-alt", "TIME"), ("-title", "TITLE"),
                                ("-locked-page", "PAGE"), ("-locked-numpages", "NUMPAGES")):
        path = TESTS / "fixtures" / f"physical-stored-simple-field{suffix}.docx"
        data = path.read_bytes()
        opened = session.open_sized_section_pages(data)
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert len(native) == snapshot.page_count == 2
        for page, output in enumerate(native):
            assert json.loads(snapshot.page_json(page)) == output["rows"]
        assert len(snapshot.selection_rects((0, 4), (0, 15))) == 2
        caret = snapshot.caret_box(0, 4, downstream=True)
        expect_value_error(opened.preview_insert, caret.page, caret.x, caret.top, "!")
        after = snapshot.caret_box(1, 2, downstream=True)
        edited = opened.preview_insert(after.page, after.x, after.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--field-edit")
        doc = Document(BytesIO(edited))
        field, = doc.paragraphs[0]._p.xpath("./w:fldSimple")
        assert field.get(qn("w:instr")) == instruction
        assert field.get(qn("w:fldLock")) == ("1" if suffix.startswith("-locked-") else None)
        assert field.find(f"{qn('w:r')}/{qn('w:t')}").text == "Alpha Delta"
        original, = Document(BytesIO(data)).paragraphs[0]._p.xpath("./w:fldSimple")
        assert etree.tostring(original, method="c14n", exclusive=True) == etree.tostring(
            field, method="c14n", exclusive=True
        )
        assert doc.core_properties.title != "Alpha Delta"
        assert doc.paragraphs[1].text == "Af!ter"
        with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(edited)) as after:
            assert before.namelist() == after.namelist()
            assert {n for n in before.namelist() if before.read(n) != after.read(n)} == {"word/document.xml"}


def check_stored_complex_fields(session, target):
    from docx import Document
    from lxml import etree

    fixtures = TESTS / "fixtures"
    dirty = fixtures / "physical-stored-complex-field-dirty.docx"
    with_dirty = dirty.read_bytes()
    try:
        session.open_sized_section_pages(with_dirty)
    except ValueError as error:
        assert "complex field requires a clean stored result" in str(error)
        assert str(error) == json.loads(native_output(target, "next_page_sections", dirty, "--diagnostic"))
    else:
        raise AssertionError("dirty complex field published layout")
    for suffix in ("", "-alt"):
        path = fixtures / f"physical-stored-complex-field{suffix}.docx"
        data = path.read_bytes()
        opened = session.open_sized_section_pages(data)
        geometry = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert len(native) == geometry.page_count == 2
        assert [json.loads(geometry.page_json(i)) for i in range(geometry.page_count)] == [
            page["rows"] for page in native
        ]
        assert len(geometry.selection_rects((0, 4), (0, 15))) == 2
        caret = geometry.caret_box(0, 4, downstream=True)
        assert geometry.hit_test(caret.page, caret.x, caret.top) == (0, 4)
        expect_value_error(opened.preview_insert, caret.page, caret.x, caret.top, "!")
        expect_value_error(opened.preview_replace, (0, 0), (0, 3), "New")
        after = geometry.caret_box(1, 2, downstream=True)
        edited = opened.preview_insert(after.page, after.x, after.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--field-edit")
        original = Document(BytesIO(data)).paragraphs[0]
        field, edited_after = Document(BytesIO(edited)).paragraphs
        assert field.text == "See Alpha Delta now"
        assert edited_after.text == "Af!ter"
        assert etree.tostring(original._p, method="c14n", exclusive=True) == etree.tostring(
            field._p, method="c14n", exclusive=True
        )
        with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(edited)) as after:
            assert before.namelist() == after.namelist()
            assert {n for n in before.namelist() if before.read(n) != after.read(n)} == {"word/document.xml"}


def check_locked_ref(session, target):
    from docx import Document
    from xml.etree import ElementTree as ET

    def path(name):
        return TESTS / "fixtures" / f"physical-locked-ref-{name}.docx"

    ns = {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main"}
    for kind in ("simple", "complex", "unresolved"):
        source = path(kind).read_bytes()
        opened = session.open_sized_section_pages(source)
        g = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path(kind)))
        for page, output in enumerate(native):
            assert json.loads(g.page_json(page)) == output["rows"]
        assert g.selection_rects((1, 4), (1, 16))
        assert json.loads(g.bookmark_links_json()) == []
        assert "field paragraphs are read-only" in expect_value_error(opened.preview_replace, (1, 4), (1, 16), "!")
        caret = g.caret_box(2, 2, downstream=True)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path(kind), "--locked-ref-edit")
        assert Document(BytesIO(edited)).paragraphs[2].text == "Af!ter"
        with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
            assert before.namelist() == after.namelist()
            main = "word/document.xml"
            assert {n for n in before.namelist() if before.read(n) != after.read(n)} == {main}
            field_before = ET.fromstring(before.read(main)).findall("./w:body/w:p", ns)[1]
            field_after = ET.fromstring(after.read(main)).findall("./w:body/w:p", ns)[1]
            assert ET.canonicalize(ET.tostring(field_before)) == ET.canonicalize(ET.tostring(field_after))
            assert "".join(node.text or "" for node in field_after.findall(".//w:t", ns)) == "See Cached words now"
    for kind in ("unlocked", "dirty", "switch"):
        check_sectioned_rejection(session, target, path(kind))


def check_stored_metadata_fields(target):
    from docx import Document
    from lxml import etree

    session = LayoutSession(FONT.read_bytes(), 12 * 64)
    fixtures = TESTS / "fixtures"
    page = fixtures / "physical-stored-metadata-field-page.docx"
    try:
        session.open_sized_section_pages(page.read_bytes())
    except ValueError as error:
        assert "complex PAGE and NUMPAGES require an explicitly locked cache" in str(error)
        assert str(error) == json.loads(native_output(target, "next_page_sections", page, "--diagnostic"))
    else:
        raise AssertionError("unlocked PAGE published layout")
    for index, (stem, suffix) in enumerate(
        (stem, suffix) for stem in ("stored-metadata-field", "locked-page-field") for suffix in ("", "-alt")
    ):
        path = fixtures / f"physical-{stem}{suffix}.docx"
        data = path.read_bytes()
        source = session.open_sized_section_pages(data)
        geometry = source.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert len(native) == geometry.page_count == 2
        assert [json.loads(geometry.page_json(i)) for i in range(geometry.page_count)] == [
            page["rows"] for page in native
        ]
        if index:
            assert geometry.reuse[2] == 2
        assert len(geometry.selection_rects((0, 4), (0, 15))) == 2
        caret = geometry.caret_box(0, 4, downstream=True)
        assert geometry.hit_test(caret.page, caret.x, caret.top) == (0, 4)
        read_only = "complex field paragraphs are read-only"
        assert read_only in expect_value_error(source.preview_insert, caret.page, caret.x, caret.top, "!")
        assert read_only in expect_value_error(source.preview_replace, (0, 0), (0, 3), "New")
        neighbor = geometry.caret_box(1, 2, downstream=True)
        edited = source.preview_insert(neighbor.page, neighbor.x, neighbor.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--field-edit")
        original = Document(BytesIO(data)).paragraphs[0]
        field, after = Document(BytesIO(edited)).paragraphs
        assert (field.text, after.text) == ("See Alpha Delta now", "Af!ter")
        assert etree.tostring(original._p, method="c14n", exclusive=True) == etree.tostring(
            field._p, method="c14n", exclusive=True
        )
        with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(edited)) as after_zip:
            assert before.namelist() == after_zip.namelist()
            assert {part for part in before.namelist() if before.read(part) != after_zip.read(part)} == {
                "word/document.xml"
            }


def check_final_text_revisions(session, target):
    from docx import Document
    from docx.oxml.ns import qn

    for suffix, author, deleted in (("", "Casey", "Dropped"), ("-alt", "Taylor", "Another deleted value")):
        path = TESTS / "fixtures" / f"physical-final-text-revisions{suffix}.docx"
        data = path.read_bytes()
        opened = session.open_sized_section_pages(data)
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert len(native) == snapshot.page_count == 2
        for page, output in enumerate(native):
            assert json.loads(snapshot.page_json(page)) == output["rows"]
        assert len(snapshot.selection_rects((0, 4), (0, 15))) == 2
        caret = snapshot.caret_box(0, 4, downstream=True)
        expect_value_error(opened.preview_insert, caret.page, caret.x, caret.top, "!")
        after = snapshot.caret_box(1, 2, downstream=True)
        edited = opened.preview_insert(after.page, after.x, after.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--revision-edit")
        first, second = Document(BytesIO(edited)).paragraphs
        delete, insert = first._p.xpath("./w:del | ./w:ins")
        assert [node.get(qn("w:author")) for node in (delete, insert)] == [author, author]
        assert delete.find(f"{qn('w:r')}/{qn('w:delText')}").text == deleted
        assert insert.find(f"{qn('w:r')}/{qn('w:t')}").text == "Alpha Delta"
        assert second.text == "Af!ter"
        with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(edited)) as after:
            assert before.namelist() == after.namelist()
            assert {n for n in before.namelist() if before.read(n) != after.read(n)} == {"word/document.xml"}


def check_terminal_locked_weight(_session, target):
    check_locked_weight_control(target)


def check_locked_weight_control(target, keep_preview=None):
    from docx import Document

    expected = json.loads(native_output(target, "locked_weight_control"))
    book = FONT.read_bytes()
    bold = (TESTS / "fonts/DejaVuSans-Bold-subset.ttf").read_bytes()
    assert expect_value_error(LayoutSession.with_weight_pair, bold, book) == expected["badPair"]
    session = LayoutSession.with_weight_pair(book, bold)
    modes = ("regular", "off", "bold", "narrow", "terminal", "final-text", "tracked-text",
             "moved-text", "spaced-text", "metadata-text", "english-text", "theme-text")
    for name, ref in zip(modes, expected["cases"], strict=True):
        source = (TESTS / "fixtures" / f"physical-locked-weight-{name}.docx").read_bytes()
        opened = session.open_weight_pair_section_pages(source)
        g = opened.geometry
        assert g.paragraph_font_slot(0) == ref["slot"]
        assert [json.loads(g.page_json(page)) for page in range(g.page_count)] == ref["rows"]
        reuse = ref["reuse"]
        assert g.reuse == (reuse["shaped_hits"], reuse["line_hits"], reuse["page_hits"])
        for offset, affinity, rect, hit in ref["probes"]:
            caret = g.caret_box(0, offset, downstream=affinity == "downstream")
            assert {k: getattr(caret, k) for k in rect} == rect
            assert g.hit_test(caret.page, caret.x, caret.top) == tuple(hit)
        end = ref["controlEnd"]
        regions = g.selection_rects((0, end), (0, 2))
        assert [{k: getattr(r, k) for k in ("page", "row", "left", "right", "top", "bottom")}
                for r in regions] == ref["regions"]
        assert expect_value_error(opened.preview_replace, (0, 2), (0, end), "!") == ref["readOnly"]
        if ref["revision"] is not None:
            rev = ref["revision"]
            caret = g.caret_box(1, 6, downstream=True)
            assert {k: getattr(caret, k) for k in rev["caret"]} == rev["caret"]
            assert g.hit_test(caret.page, caret.x, caret.top) == tuple(rev["hit"])
            assert expect_value_error(opened.preview_insert, caret.page, caret.x, caret.top, "!") == rev["error"]
        point = g.caret_box(ref["editParagraph"], 2, downstream=True)
        preview = opened.preview_insert(point.page, point.x, point.top, "!")
        assert preview == bytes(ref["preview"])
        assert Document(BytesIO(preview)).paragraphs[-1].text == "Af!ter"
        if ref["revision"] is not None:
            with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(preview)) as after:
                main = "word/document.xml"
                assert before.namelist() == after.namelist()
                assert [n for n in before.namelist() if before.read(n) != after.read(n)] == [main]
                body = re.compile(rb"<w:body>.*?</w:body>", re.S)
                assert body.search(before.read(main))[0] == body.search(after.read(main))[0].replace(b"Af!ter", b"After")
        if keep_preview is not None and name == "bold":
            keep_preview.write_bytes(preview)
    missing = (TESTS / "fixtures/physical-inline-locked-text-control-bold.docx").read_bytes()
    assert expect_value_error(session.open_weight_pair_section_pages, missing) == expected["missingFamily"]
    wrong = (TESTS / "fixtures/physical-locked-weight-theme-wrong-face.docx").read_bytes()
    assert expect_value_error(session.open_weight_pair_section_pages, wrong) == expected["wrongTheme"]


def check_format_revision(target):
    from docx import Document
    from lxml import etree

    expected = json.loads(native_output(target, "format_revision"))
    book = FONT.read_bytes()
    bold = (TESTS / "fonts/DejaVuSans-Bold-subset.ttf").read_bytes()
    session = LayoutSession.with_weight_pair(book, bold)
    plain = LayoutSession(book, 768)
    for weight, ref in zip(("regular", "bold"), expected["cases"], strict=True):
        data = (TESTS / "fixtures" / f"physical-format-revision-{weight}-tracked.docx").read_bytes()
        assert expect_value_error(plain.open_weight_pair_format_revision_pages, data) == expected["plainError"]
        opened = session.open_weight_pair_format_revision_pages(data)
        g = opened.geometry
        assert [json.loads(g.page_json(page)) for page in range(g.page_count)] == ref["rows"]
        caret = g.caret_box(1, 6, downstream=True)
        assert {k: getattr(caret, k) for k in ref["caret"]} == ref["caret"]
        assert g.hit_test(caret.page, caret.x, caret.top) == tuple(ref["hit"])
        regions = g.selection_rects((1, 4), (1, 15))
        assert [{k: getattr(rect, k) for k in ("page", "row", "left", "right", "top", "bottom")}
                for rect in regions] == ref["selection"]
        assert expect_value_error(opened.preview_replace, (1, 4), (1, 15), "!") == ref["readOnly"]
        caret = g.caret_box(2, 2, downstream=True)
        preview = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert preview == bytes(ref["preview"])
        after = Document(BytesIO(preview))
        assert after.paragraphs[2].text == "Af!ter"
        before = Document(BytesIO(data))
        original, = before.paragraphs[1]._p.xpath("./w:r/w:rPr/w:rPrChange")
        edited, = after.paragraphs[1]._p.xpath("./w:r/w:rPr/w:rPrChange")
        assert etree.tostring(original, method="c14n", exclusive=True) == etree.tostring(
            edited, method="c14n", exclusive=True
        )
        with ZipFile(BytesIO(data)) as a, ZipFile(BytesIO(preview)) as b:
            assert a.namelist() == b.namelist()
            assert [p for p in a.namelist() if a.read(p) != b.read(p)] == ["word/document.xml"]


def check_centered_weighted_body(_session, target):
    check_weighted_table(target)


def check_weighted_table(target):
    from docx import Document

    expected = json.loads(native_output(target, "weighted_table"))
    book = FONT.read_bytes()
    bold = (TESTS / "fonts/DejaVuSans-Bold-subset.ttf").read_bytes()
    session = LayoutSession.with_weight_pair(book, bold)
    plain = LayoutSession(book, 768)
    modes = ("regular", "off", "bold", "centered", "look", "direct-margins", "inherited-margins",
             "kept-rows", "omitted-rows", "next-page", "stories", "spaced-kept", "english", "theme",
             "header-spacing-plain", "header-spacing-spaced")
    for name, ref in zip(modes, expected["cases"], strict=True):
        source = (TESTS / "fixtures" / f"physical-weight-cell-{name}.docx").read_bytes()
        opened = session.open_weight_pair_table_pages(source)
        g = opened.geometry
        assert [json.loads(g.page_table_rows_json(i)) for i in range(g.page_count)] == ref["tables"]
        assert [g.page_metrics(i).spec.width for i in range(g.page_count)] == ref["pages"]
        for page, pair in enumerate(ref["stories"]):
            for kind, story in zip(("header", "footer"), pair, strict=True):
                raw = g.page_story_json(page, kind)
                if story is None:
                    assert raw is None
                else:
                    selected = json.loads(raw)
                    assert selected["part_name"] == story["partName"]
                    assert selected["inherited"] == story["inherited"]
                    assert selected["rows"] == story["rows"]
                    assert g.hit_test(page, *story["probe"]) is None
        reuse = ref["reuse"]
        assert g.reuse == (reuse["shaped_hits"], reuse["line_hits"], reuse["page_hits"])
        assert g.hit_test(*ref["cellProbe"]) is None
        caret = g.caret_box(ref["neighborParagraph"], 2, downstream=True)
        assert {k: getattr(caret, k) for k in ref["neighbor"]} == ref["neighbor"]
        first = g.caret_box(0, 2, downstream=True)
        assert {k: getattr(first, k) for k in ref["first"]} == ref["first"]
        assert g.hit_test(first.page, first.x, first.top) == (0, 2)
        preview = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert preview == bytes(ref["preview"])
        doc = Document(BytesIO(preview))
        assert doc.paragraphs[-1].text == "Af!ter"
        assert doc.tables[0].cell(0, 0).paragraphs[0].runs[1].bold == {
            "regular": None, "off": False,
        }.get(name, True)
        with ZipFile(BytesIO(source)) as a, ZipFile(BytesIO(preview)) as b:
            main = "word/document.xml"
            assert a.namelist() == b.namelist()
            assert [n for n in a.namelist() if a.read(n) != b.read(n)] == [main]
            pattern = re.compile(rb"<w:body>.*?</w:body>", re.S)
            assert pattern.search(a.read(main))[0] == pattern.search(b.read(main))[0].replace(b"Af!ter", b"After")
    bold_source = (TESTS / "fixtures" / "physical-weight-cell-bold.docx").read_bytes()
    assert expect_value_error(plain.open_weight_pair_table_pages, bold_source) == expected["plainError"]
    assert expect_value_error(session.open_sized_section_pages, bold_source) == expected["legacyError"]
    wrong_face = (TESTS / "fixtures" / "physical-weight-cell-stories-wrong-face.docx").read_bytes()
    assert expect_value_error(session.open_weight_pair_table_pages, wrong_face) == expected["storyFaceError"]
    split_spacing = (TESTS / "fixtures" / "physical-weight-cell-spaced-omitted.docx").read_bytes()
    assert expect_value_error(session.open_weight_pair_table_pages, split_spacing) == expected["splitSpacingError"]
    wrong_theme = (TESTS / "fixtures" / "physical-weight-cell-theme-wrong-face.docx").read_bytes()
    assert expect_value_error(session.open_weight_pair_table_pages, wrong_theme) == expected["themeError"]
    for mode, error in zip(("narrow", "footer"), expected["headerSpacingErrors"], strict=True):
        invalid = (TESTS / "fixtures" / f"physical-weight-cell-header-spacing-{mode}.docx").read_bytes()
        assert expect_value_error(session.open_weight_pair_table_pages, invalid) == error


def check_inline_controls(session, target):
    from docx import Document
    from docx.oxml.ns import qn
    from lxml import etree

    stale = TESTS / "fixtures" / "physical-inline-dropdown-control-stale.docx"
    assert "drop-down cached text must match the stored selection display text" in expect_value_error(
        session.open_sized_section_pages, stale.read_bytes()
    )
    page_break = TESTS / "fixtures" / "physical-inline-multiline-control-page-break.docx"
    assert "multiline control only supports unformatted text and ordinary line breaks" in expect_value_error(
        session.open_sized_section_pages, page_break.read_bytes()
    )
    for kind, suffix, tag in (
        ("plain-text", "", "Original"),
        ("plain-text", "-alt", "Alternate"),
        ("dropdown", "", "Status"),
        ("dropdown", "-alt", "Status"),
        ("multiline", "", "plain-review"),
        ("multiline", "-alt", "plain-review"),
    ):
        path = TESTS / "fixtures" / f"physical-inline-{kind}-control{suffix}.docx"
        data = path.read_bytes()
        opened = session.open_sized_section_pages(data)
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert len(native) == snapshot.page_count == 2
        if suffix == "-alt":
            assert snapshot.reuse[1:] == (2, 2)
        for page, output in enumerate(native):
            assert json.loads(snapshot.page_json(page)) == output["rows"]
        assert len(snapshot.selection_rects((0, 4), (0, 15))) == 2
        caret = snapshot.caret_box(0, 4, downstream=True)
        assert "content control paragraphs are read-only" in expect_value_error(
            opened.preview_insert, caret.page, caret.x, caret.top, "!"
        )
        if kind == "multiline":
            eol = snapshot.caret_box(0, 6, downstream=True)
            next_row = snapshot.caret_box(0, 7, downstream=True)
            assert eol.row != next_row.row
            assert snapshot.hit_test(next_row.page, next_row.x, next_row.top) == (0, 7)
            assert "content control paragraphs are read-only" in expect_value_error(
                opened.preview_replace, (0, 5), (0, 8), "New"
            )
        after = snapshot.caret_box(1, 2, downstream=True)
        edited = opened.preview_insert(after.page, after.x, after.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--control-edit")
        first, second = Document(BytesIO(edited)).paragraphs
        control, = first._p.xpath("./w:sdt")
        original = Document(BytesIO(data)).paragraphs[0]._p
        # Compare the whole unchanged paragraph, including the hidden
        # deletion and stored control properties (not just visible text).
        assert etree.tostring(first._p, method="c14n", exclusive=True) == etree.tostring(
            original, method="c14n", exclusive=True
        )
        assert control.find(f"{qn('w:sdtPr')}/{qn('w:tag')}").get(qn("w:val")) == tag
        text = control.findall(f"{qn('w:sdtContent')}/{qn('w:r')}/{qn('w:t')}")
        if kind == "multiline":
            assert [item.text for item in text] == ["A😀", "Delta"]
            assert len(control.findall(f"{qn('w:sdtContent')}/{qn('w:r')}/{qn('w:br')}")) == 1
            lock, = control.findall(f"{qn('w:sdtPr')}/{qn('w:lock')}")
            assert lock.get(qn("w:val")) == ("sdtLocked" if suffix else "contentLocked")
            deleted, = first._p.xpath("./w:del/w:r/w:delText")
            assert deleted.text == "Hidden"
        else:
            assert [item.text for item in text] == ["Alpha Delta"]
        assert second.text == "Af!ter"
        with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(edited)) as after:
            assert before.namelist() == after.namelist()
            assert {n for n in before.namelist() if before.read(n) != after.read(n)} == {"word/document.xml"}
            if kind == "multiline":
                # This independent witness begins with a direct body
                # paragraph; compare its full serialized markup as well.
                def first_paragraph(package):
                    main = package.read("word/document.xml")
                    return main.split(b"<w:body><w:p>", 1)[1].split(b"</w:p>", 1)[0]

                assert first_paragraph(before) == first_paragraph(after)


def check_direct_footnotes(session, target):
    for name, page, paragraphs in (
        ("direct-footnote", 0, [0]),
        ("direct-footnote-long", 1, [0, 0]),
        ("footnote-paragraphs", 1, [0, 1]),
        ("footnote-hard-break", 1, [0, 0]),
    ):
        path = TESTS / "fixtures" / f"physical-{name}.docx"
        source = path.read_bytes()
        opened = session.open_sized_section_pages(source)
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert snapshot.page_count == len(native) == page + 2
        note = json.loads(snapshot.page_footnote_json(page))
        expected = native[page]["footnote"]
        del note["story"]["layout"]["reuse"], expected["story"]["layout"]["reuse"]
        assert note == expected
        assert snapshot.page_footnote_json(snapshot.page_count) is None
        assert [row["paragraph"] for row in note["story"]["rows"]] == paragraphs
        for row in note["story"]["rows"]:
            assert snapshot.hit_test(page, row["x"], row["top"]) is None
        assert snapshot.caret_box(1, 4, downstream=False) is None
        caret = snapshot.caret_box(2, 2, downstream=True)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--footnote-edit")
        with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
            assert before.namelist() == after.namelist()
            assert {n for n in before.namelist() if before.read(n) != after.read(n)} == {"word/document.xml"}


def check_single_level_lists(target):
    from docx import Document

    for kind, revisions in (
        ("roman", (["IV.", "V.", "IV.", "VI.", "V."], ["iv.", "v.", "iv.", "vi.", "v."])),
        ("letter", (["Z.", "AA.", "Z.", "BB.", "AA."], ["z.", "aa.", "z.", "bb.", "aa."])),
    ):
        session = LayoutSession(FONT.read_bytes(), 768)
        for suffix, expected in zip(("", "-lower"), revisions):
            path = TESTS / "fixtures" / f"physical-{kind}-lists{suffix}.docx"
            data = path.read_bytes()
            opened = session.open_sized_section_pages(data)
            snapshot = opened.geometry
            native = json.loads(native_output(target, "next_page_sections", path))
            assert snapshot.page_count == len(native)
            if suffix:
                assert snapshot.reuse[2] == snapshot.page_count
            names = []
            for page, reference in enumerate(native):
                assert json.loads(snapshot.page_json(page)) == reference["rows"]
                labels = json.loads(snapshot.page_list_labels_json(page))
                assert labels == reference["labels"]
                for label in labels:
                    assert snapshot.hit_test(page, label["x"], label["baseline"]) is None
                    names.append(label["text"])
            assert names == expected
            caret = snapshot.caret_box(3, 5, downstream=True)
            assert snapshot.hit_test(caret.page, caret.x, caret.top) == (3, 5)
            edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
            assert edited == native_output(target, "next_page_sections", path, "--list-edit")
            assert Document(BytesIO(edited)).paragraphs[3].text == "Alpha! Delta Alpha Delta"
            with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(edited)) as after:
                assert before.namelist() == after.namelist()
                assert {
                    name for name in before.namelist() if before.read(name) != after.read(name)
                } == {"word/document.xml"}


def check_justification(target):
    from docx import Document
    from docx.enum.text import WD_ALIGN_PARAGRAPH
    from xml.etree import ElementTree as ET
    from fixtures.generate_keep_next import W

    session = LayoutSession(FONT.read_bytes(), 768)
    prior_rows = None
    for suffix, width, alignment in (
        ("-left", 4629, WD_ALIGN_PARAGRAPH.LEFT),
        ("", 5440, WD_ALIGN_PARAGRAPH.JUSTIFY),
        ("-left", 4629, WD_ALIGN_PARAGRAPH.LEFT),
    ):
        path = TESTS / "fixtures" / f"physical-justification{suffix}.docx"
        source = path.read_bytes()
        if not suffix:
            assert 'w:jc="both" requires sectioned body text' in expect_value_error(session.open_sized_pages, source)
        opened = session.open_sized_section_pages(source)
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        rows = [json.loads(snapshot.page_json(page)) for page in range(snapshot.page_count)]
        assert rows == [page["rows"] for page in native]
        assert rows[0][0][1]["width"] == width
        if prior_rows is not None:
            assert snapshot.reuse[:2] == ((2, 2) if suffix else (2, 1))
            assert rows[3:] == prior_rows[3:]
        prior_rows = rows
        start = snapshot.caret_box(0, 3, downstream=True)
        end = snapshot.caret_box(0, 4, downstream=True)
        assert snapshot.hit_test(0, start.x + 1, start.top) == (0, 3)
        assert snapshot.hit_test(0, end.x - 1, start.top) == (0, 4)
        rect, = snapshot.selection_rects((0, 3), (0, 4))
        assert (rect.left, rect.right) == (start.x, end.x)
        caret = snapshot.caret_box(1, 2, downstream=True)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--justify-edit")
        authored = Document(BytesIO(edited))
        assert authored.paragraphs[0].alignment == alignment
        assert authored.paragraphs[1].text == "Af!ter"
        with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
            main = "word/document.xml"
            assert before.namelist() == after.namelist()
            assert {part for part in before.namelist() if before.read(part) != after.read(part)} == {main}
            left, right = (ET.fromstring(package.read(main)).find(f"{W}body")[0] for package in (before, after))
            assert ET.tostring(left) == ET.tostring(right)


def check_trailing_inline_break(session, target):
    from docx import Document
    from docx.oxml.ns import qn
    from lxml import etree

    for suffix in ("-flat", "", "-start"):
        path = TESTS / "fixtures" / f"physical-trailing-page-break{suffix}.docx"
        source = path.read_bytes()
        opened = session.open_sized_section_pages(source)
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        has_break = suffix != "-flat"
        assert len(native) == snapshot.page_count == (2 if has_break else 1)
        for page, expected in enumerate(native):
            assert json.loads(snapshot.page_json(page)) == expected["rows"]
        caret = snapshot.caret_box(1, 2, downstream=True)
        assert caret.page == (1 if has_break else 0)
        if has_break:
            before = snapshot.caret_box(0, 6, downstream=True)
            try:
                opened.preview_insert(before.page, before.x, before.top, "!")
            except ValueError as error:
                assert "read-only" in str(error)
            else:
                raise AssertionError("page-break source unexpectedly accepted a text preview")
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--inline-break-edit")
        original = Document(BytesIO(source))
        updated = Document(BytesIO(edited))
        assert updated.paragraphs[1].text == "Af!ter"
        # Compare the paragraph itself, not unused namespace declarations
        # inherited from the reserialized document root.
        before_xml = etree.tostring(original.paragraphs[0]._p, method="c14n", exclusive=True)
        after_xml = etree.tostring(updated.paragraphs[0]._p, method="c14n", exclusive=True)
        assert before_xml == after_xml
        if suffix == "-start":
            for paragraph in updated.paragraphs:
                assert paragraph._p.pPr.find(qn("w:bidi")).get(qn("w:val")) == "0"
                assert paragraph._p.pPr.find(qn("w:jc")).get(qn("w:val")) == "start"
        with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
            assert before.namelist() == after.namelist()
            assert {part for part in before.namelist() if before.read(part) != after.read(part)} == {"word/document.xml"}


def check_direct_fonts(target):
    from docx import Document

    alternate = TESTS / "fonts" / "NotoSans-subset.ttf"
    session = LayoutSession.with_direct_fonts(
        "Layout Primary", FONT.read_bytes(), "Layout Alternate", alternate.read_bytes(), 768,
    )
    legacy = LayoutSession(FONT.read_bytes(), 768)
    first = TESTS / "fixtures" / "physical-direct-faces.docx"
    try:
        legacy.open_direct_font_pages(first.read_bytes())
    except ValueError as error:
        assert "two-face catalog" in str(error)
    else:
        raise AssertionError("direct face opening accepted a legacy session")
    for revision, suffix in enumerate(("", "-alt")):
        path = TESTS / "fixtures" / f"physical-direct-faces{suffix}.docx"
        source = path.read_bytes()
        opened = session.open_direct_font_pages(source)
        snapshot = opened.geometry
        slots = [0, revision, 1, None]
        assert [snapshot.paragraph_font_slot(p) for p in range(4)] == slots
        native = json.loads(native_output(target, "direct_font_pages", alternate, path))
        assert len(native) == snapshot.page_count
        for page, rows in enumerate(native):
            actual = json.loads(snapshot.page_json(page))
            for row, line in actual:
                slot = slots[row["paragraph"]]
                assert all(glyph["font_slot"] == slot for glyph in line["glyphs"])
            assert [row + [snapshot.paragraph_font_slot(row[0]["paragraph"])]
                    for row in actual] == rows
        caret = snapshot.caret_box(2, 2, downstream=True)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "direct_font_pages", alternate, path, "--edit")
        authored = Document(BytesIO(edited)).paragraphs[2]
        assert authored.text == "Sh!ared word"
        assert all(run.font.name == "Layout Alternate" for run in authored.runs)
        with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
            assert before.namelist() == after.namelist()
            assert {part for part in before.namelist() if before.read(part) != after.read(part)} == {"word/document.xml"}


def check_inherited_fonts(target, sectioned=False):
    from docx import Document

    alternate = TESTS / "fonts" / "NotoSans-subset.ttf"
    session = LayoutSession.with_direct_fonts(
        "Layout Primary", FONT.read_bytes(), "Layout Alternate", alternate.read_bytes(), 768,
    )
    if sectioned:
        fixture = "sectioned-faces"
        op = session.open_direct_font_section_pages
        edit_paragraph = 2
        native_view, native_edit = ["--sectioned"], "--sectioned-edit"
        legacy = LayoutSession(FONT.read_bytes(), 768)
        source = (TESTS / "fixtures" / f"physical-{fixture}.docx").read_bytes()
        try:
            legacy.open_direct_font_section_pages(source)
        except ValueError as error:
            assert str(error) == "direct font opening requires a two-face catalog"
        else:
            raise AssertionError("sectioned face opening accepted a legacy session")
        wrong_names = LayoutSession.with_direct_fonts(
            "Layout Primary", FONT.read_bytes(), "Wrong Alternate", alternate.read_bytes(), 768,
        )
        try:
            wrong_names.open_direct_font_section_pages(source)
        except ValueError as error:
            assert str(error) == 'body block 2: unknown direct font "Layout Alternate"'
        else:
            raise AssertionError("sectioned face opening substituted a font")
    else:
        fixture = "inherited-faces"
        op = session.open_direct_font_pages
        edit_paragraph = 1
        native_view, native_edit = [], "--inherited-edit"
    for suffix, slots in (("", [0, 1, 1, 1]), ("-alt", [0, 0, 1, 0])):
        if sectioned:
            slots.insert(1, 0)
        path = TESTS / "fixtures" / f"physical-{fixture}{suffix}.docx"
        source = path.read_bytes()
        opened = op(source)
        snapshot = opened.geometry
        assert [snapshot.paragraph_font_slot(p) for p in range(len(slots))] == slots
        native = json.loads(native_output(target, "direct_font_pages", alternate, path, *native_view))
        assert len(native) == snapshot.page_count
        for page, rows in enumerate(native):
            assert [row + [snapshot.paragraph_font_slot(row[0]["paragraph"])]
                    for row in json.loads(snapshot.page_json(page))] == rows
        caret = snapshot.caret_box(edit_paragraph, 2, downstream=True)
        assert snapshot.hit_test(caret.page, caret.x, caret.top) == (edit_paragraph, 2)
        if sectioned:
            assert snapshot.page_metrics(caret.page).section == 1
            assert snapshot.page_metrics(caret.page).spec.width == 6912
            assert snapshot.page_metrics(0).section == 0
            if not suffix:
                missing_glyph = opened.preview_insert(caret.page, caret.x, caret.top, "😀")
                try:
                    op(missing_glyph)
                except ValueError as error:
                    assert str(error) == "paragraph 2: missing font glyph at scalar offset 2"
                else:
                    raise AssertionError("sectioned face opening substituted a missing glyph")
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "direct_font_pages", alternate, path, native_edit)
        result = Document(BytesIO(edited))
        if sectioned:
            assert [section.page_width.twips for section in result.sections] == [1600, 2160]
            assert result.paragraphs[1].text == ""
        authored = result.paragraphs[edit_paragraph]
        assert authored.text == "Sh!ared word"
        assert authored.style.style_id == "FixtureFaceLeaf"
        assert all(run.font.name is None for run in authored.runs)
        with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
            assert before.namelist() == after.namelist()
            assert {part for part in before.namelist() if before.read(part) != after.read(part)} == {"word/document.xml"}
        reopened = op(edited).geometry
        assert [reopened.paragraph_font_slot(p) for p in range(len(slots))] == slots


def check_named_page_stories(target):
    from docx import Document

    alternate = TESTS / "fonts" / "NotoSans-subset.ttf"
    session = LayoutSession.with_direct_fonts(
        "Layout Primary", FONT.read_bytes(), "Layout Alternate", alternate.read_bytes(), 768,
    )
    path = TESTS / "fixtures" / "physical-named-page-stories.docx"
    source = path.read_bytes()
    opened = session.open_direct_font_section_pages(source)
    snapshot = opened.geometry
    assert snapshot.paragraph_font_slot(0) == 1
    native = json.loads(native_output(target, "direct_font_pages", alternate, path, "--sectioned-stories"))
    assert snapshot.page_count == len(native) == 4
    for page, result in enumerate(native):
        for kind in ("header", "footer"):
            actual = json.loads(snapshot.page_story_json(page, kind))
            assert actual == result[kind]
            for row in actual["rows"]:
                assert snapshot.hit_test(page, row["x"], row["top"]) is None
    caret = snapshot.caret_box(8, 2, downstream=True)
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "direct_font_pages", alternate, path, "--sectioned-story-edit")
    doc = Document(BytesIO(edited))
    assert doc.paragraphs[8].text == "Ro!w 9"
    assert doc.sections[1].first_page_footer.paragraphs[0].text == "Even foot"
    with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
        assert before.namelist() == after.namelist()
        assert {n for n in before.namelist() if before.read(n) != after.read(n)} == {"word/document.xml"}
    dormant = path.with_name("physical-named-page-stories-dormant-alternate.docx")
    assert expect_value_error(session.open_direct_font_section_pages, dormant.read_bytes()) == (
        'section 0 footer word/footer2.xml: word/footer2.xml block 0: '
        'story requires primary font "Layout Primary", found "Layout Alternate"'
    )


def check_named_inherited_spacing(target):
    from fixtures.generate_named_inherited_spacing import verify

    alternate = TESTS / "fonts" / "NotoSans-subset.ttf"
    session = LayoutSession.with_direct_fonts(
        "Layout Primary", FONT.read_bytes(), "Layout Alternate", alternate.read_bytes(), 768,
    )

    def fixture(suffix):
        return TESTS / "fixtures" / f"physical-named-inherited-spacing-{suffix}.docx"

    for suffix, count in (("control", 3), ("inherited", 4)):
        path = fixture(suffix)
        source = path.read_bytes()
        session.clear_caches()  # The native example is cold for each input.
        opened = session.open_direct_font_section_pages(source)
        geometry = opened.geometry
        assert geometry.page_count == count
        assert [geometry.paragraph_font_slot(p) for p in range(5)] == [0, 1, 0, 1, 0]
        rows = json.loads(native_output(target, "direct_font_pages", alternate, path, "--sectioned"))
        stories = json.loads(native_output(
            target, "direct_font_pages", alternate, path, "--sectioned-stories",
        ))
        for page in range(count):
            assert [row + [geometry.paragraph_font_slot(row[0]["paragraph"])]
                    for row in json.loads(geometry.page_json(page))] == rows[page]
            for kind in ("header", "footer"):
                story = json.loads(geometry.page_story_json(page, kind))
                assert story == stories[page][kind]
                row = story["rows"][0]
                assert geometry.hit_test(page, row["x"], row["top"]) is None
                assert expect_value_error(opened.preview_insert, page, row["x"], row["top"], "!") == (
                    "no text at page point"
                )
        caret = geometry.caret_box(4, 2, downstream=True)
        assert geometry.hit_test(caret.page, caret.x, caret.top) == (4, 2)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(
            target, "direct_font_pages", alternate, path, "--sectioned-spacing-edit",
        )
        if suffix == "inherited":
            verify(source, fixture("control").read_bytes(), edited)

    for suffix in ("story-default", "story-style"):
        path = fixture(suffix)
        expected = json.loads(native_output(
            target, "direct_font_pages", alternate, path, "--sectioned-diagnostic",
        ))
        assert expect_value_error(session.open_direct_font_section_pages, path.read_bytes()) == expected


def check_named_script_size(target):
    from fixtures.generate_named_script_size import verify

    alternate = TESTS / "fonts" / "NotoSans-subset.ttf"
    session = LayoutSession.with_direct_fonts(
        "Layout Primary", FONT.read_bytes(), "Layout Alternate", alternate.read_bytes(), 768,
    )

    def fixture(suffix):
        return TESTS / "fixtures" / f"physical-named-script-size-{suffix}.docx"

    control = fixture("control")
    rows = json.loads(native_output(target, "direct_font_pages", alternate, control, "--sectioned"))
    stories = json.loads(native_output(
        target, "direct_font_pages", alternate, control, "--sectioned-stories",
    ))
    for suffix in ("control", "defaults", "style"):
        path = fixture(suffix)
        source = path.read_bytes()
        session.clear_caches()  # Compare to the cold native control.
        opened = session.open_direct_font_section_pages(source)
        geometry = opened.geometry
        assert geometry.page_count == len(rows) == 4
        for page in range(geometry.page_count):
            assert [row + [geometry.paragraph_font_slot(row[0]["paragraph"])]
                    for row in json.loads(geometry.page_json(page))] == rows[page]
            for kind in ("header", "footer"):
                story = json.loads(geometry.page_story_json(page, kind))
                assert story == stories[page][kind]
                for row in story["rows"]:
                    assert geometry.hit_test(page, row["x"], row["top"]) is None
        caret = geometry.caret_box(8, 2, downstream=True)
        assert geometry.hit_test(caret.page, caret.x, caret.top) == (8, 2)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(
            target, "direct_font_pages", alternate, path, "--sectioned-story-edit",
        )
        verify(source, control.read_bytes(), suffix, edited)

    for suffix in ("non-ascii-body", "non-ascii-dormant", "forced"):
        path = fixture(suffix)
        expected = json.loads(native_output(
            target, "direct_font_pages", alternate, path, "--sectioned-diagnostic",
        ))
        assert expect_value_error(session.open_direct_font_section_pages, path.read_bytes()) == expected


def check_named_language(target):
    check_named_face_witness(
        target, "language", "Layout Primary",
        ("control", "defaults", "style", "control"),
        ("dormant-language", "dormant-script", "hyphenation"),
    )


def check_named_theme(target):
    check_named_face_witness(
        target, "theme", "Layout English Witness",
        ("literal", "defaults", "style", "defaults"),
        ("missing", "unsupported", "dormant-script"),
    )


def check_named_face_witness(target, kind, family, accepted, rejected):
    from docx import Document

    font = TESTS / "fonts" / "EnglishWitness.ttf"
    alternate = TESTS / "fonts" / "NotoSans-subset.ttf"
    session = LayoutSession.with_direct_fonts(
        family, font.read_bytes(), "Layout Alternate", alternate.read_bytes(), 768,
    )

    def fixture(suffix):
        return TESTS / "fixtures" / f"physical-named-{kind}-{suffix}.docx"

    def native(path, mode, primary=font):
        return native_output(
            target, "direct_font_pages", alternate, path, mode, "--primary-family", family, font=primary,
        )

    for suffix in accepted:
        path = fixture(suffix)
        source = path.read_bytes()
        opened = session.open_direct_font_section_pages(source)
        geometry = opened.geometry
        rows = json.loads(native(path, "--sectioned"))
        stories = json.loads(native(path, "--sectioned-stories"))
        assert geometry.page_count == len(rows)
        for page, expected in enumerate(rows):
            assert [row + [geometry.paragraph_font_slot(row[0]["paragraph"])]
                    for row in json.loads(geometry.page_json(page))] == expected
            story = json.loads(geometry.page_story_json(page, "header"))
            assert story["rows"] == stories[page]["header"]["rows"]
            assert story["layout"]["paragraphs"] == stories[page]["header"]["layout"]["paragraphs"]
            row = story["rows"][0]
            assert geometry.hit_test(page, row["x"], row["top"]) is None
        caret = geometry.caret_box(0, 2, downstream=True)
        assert geometry.hit_test(caret.page, caret.x, caret.top) == (0, 2)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native(path, "--sectioned-language-edit")
        assert Document(BytesIO(edited)).paragraphs[0].text == "AA!A AAA AAA"
        with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
            assert set(before.namelist()) == set(after.namelist())
            assert {p for p in before.namelist() if before.read(p) != after.read(p)} == {
                "word/document.xml"
            }
    for suffix in rejected:
        path = fixture(suffix)
        expected = json.loads(native(path, "--sectioned-diagnostic"))
        assert expect_value_error(session.open_direct_font_section_pages, path.read_bytes()) == expected
    if kind == "theme":
        relabeled = LayoutSession.with_direct_fonts(
            family, alternate.read_bytes(), "Layout Alternate", alternate.read_bytes(), 768,
        )
        path = fixture("dormant-only")
        expected = json.loads(native(path, "--sectioned-diagnostic", primary=alternate))
        assert expected.startswith("section 0 footer word/footer1.xml: story block 0: ")
        assert "supplied font bytes do not verify theme family" in expected
        assert expect_value_error(relabeled.open_direct_font_section_pages, path.read_bytes()) == expected


def check_application_corpus(session, target):
    alternate = TESTS / "fonts" / "NotoSans-subset.ttf"
    named = LayoutSession.with_direct_fonts(
        "DejaVu Sans", FONT.read_bytes(), "Layout Alternate", alternate.read_bytes(), 768,
    )
    for name in ("writer-single-column.docx", "writer-two-columns.docx"):
        path = TESTS / "fixtures" / "application-corpus" / name
        check_sectioned_rejection(session, target, path)
        expected = json.loads(native_output(
            target, "direct_font_pages", alternate, path, "--writer-sectioned-diagnostic",
        ))
        try:
            named.open_direct_font_section_pages(path.read_bytes())
        except ValueError as error:
            assert str(error) == expected
        else:
            raise AssertionError(f"{name} unexpectedly returned a named-face layout snapshot")


def check_writer_inherited_fonts(target):
    from docx import Document
    from xml.etree import ElementTree as ET

    alternate = TESTS / "fonts" / "NotoSans-subset.ttf"
    session = LayoutSession.with_direct_fonts(
        "DejaVu Sans", FONT.read_bytes(), "Layout Alternate", alternate.read_bytes(), 768,
    )
    root = TESTS / "fixtures" / "application-corpus"
    path = root / "writer-inherited-fonts.docx"
    source = path.read_bytes()
    control = session.open_direct_font_section_pages(
        (root / "writer-inherited-fonts-latin-only.docx").read_bytes()
    ).geometry
    opened = session.open_direct_font_section_pages(source)
    snapshot = opened.geometry
    native = json.loads(native_output(target, "direct_font_pages", alternate, path, "--writer-sectioned"))
    assert snapshot.page_count == len(native) == 2 and snapshot.reuse[2] == 2
    for page, rows in enumerate(native):
        assert control.page_json(page) == snapshot.page_json(page)
        assert [row + [snapshot.paragraph_font_slot(row[0]["paragraph"])]
                for row in json.loads(snapshot.page_json(page))] == rows
    caret = snapshot.caret_box(2, 2, downstream=True)
    assert snapshot.hit_test(caret.page, caret.x, caret.top) == (2, 2)
    for text in ("中", "क", "א", "é"):
        preview = opened.preview_insert(caret.page, caret.x, caret.top, text)
        try:
            session.open_direct_font_section_pages(preview)
        except ValueError as error:
            assert str(error) == (
                f"body block 2: unsupported text character U+{ord(text):04X}: "
                "inherited non-Latin font slots require printable ASCII"
            )
        else:
            raise AssertionError(f"font-slot guard admitted {text!r}")
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "direct_font_pages", alternate, path, "--writer-sectioned-edit")
    assert Document(BytesIO(edited)).paragraphs[2].text == "Ed!itable orchard sentinel."
    with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
        # The exporter can reorder ZIP entries; compare the OPC payloads.
        assert sorted(before.namelist()) == sorted(after.namelist())
        assert {part for part in before.namelist() if before.read(part) != after.read(part)} == {"word/document.xml"}

    path = root / "writer-inherited-fonts-logical-start.docx"
    source = path.read_bytes()
    logical = session.open_direct_font_section_pages(source)
    assert logical.geometry.page_count == 2 and logical.geometry.reuse[2] == 2
    native = json.loads(native_output(target, "direct_font_pages", alternate, path, "--writer-sectioned"))
    for page, rows in enumerate(native):
        assert logical.geometry.page_json(page) == snapshot.page_json(page)
        assert [row + [logical.geometry.paragraph_font_slot(row[0]["paragraph"])]
                for row in json.loads(logical.geometry.page_json(page))] == rows
    caret = logical.geometry.caret_box(2, 2, downstream=True)
    assert logical.geometry.hit_test(caret.page, caret.x, caret.top) == (2, 2)
    edited = logical.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "direct_font_pages", alternate, path, "--writer-sectioned-edit")
    assert Document(BytesIO(edited)).paragraphs[2].text == "Ed!itable orchard sentinel."
    ns = {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main"}
    val = f"{{{ns['w']}}}val"
    with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
        assert sorted(before.namelist()) == sorted(after.namelist())
        assert {part for part in before.namelist() if before.read(part) != after.read(part)} == {"word/document.xml"}
        main = ET.fromstring(after.read("word/document.xml"))
        assert [jc.get(val) for jc in main.findall("./w:body/w:p/w:pPr/w:jc", ns)] == ["start"] * 3
        assert [bidi.get(val) for bidi in main.findall("./w:body/w:p/w:pPr/w:bidi", ns)] == ["0"] * 3

    path = root / "writer-inherited-fonts-inline-break.docx"
    source = path.read_bytes()
    inline = session.open_direct_font_section_pages(source)
    geometry = inline.geometry
    assert geometry.page_count == 2 and geometry.reuse[2] == 2
    native = json.loads(native_output(target, "direct_font_pages", alternate, path, "--writer-sectioned"))
    for page, rows in enumerate(native):
        assert geometry.page_json(page) == logical.geometry.page_json(page)
        assert [row + [geometry.paragraph_font_slot(row[0]["paragraph"])]
                for row in json.loads(geometry.page_json(page))] == rows
    end = geometry.caret_box(0, 31, downstream=True)
    assert end.page == 0 and geometry.hit_test(end.page, end.x, end.top) == (0, 31)
    try:
        inline.preview_insert(end.page, end.x, end.top, "!")
    except ValueError as error:
        assert str(error) == "inline page-break paragraphs are read-only in this layout profile"
    else:
        raise AssertionError("inline page-break paragraph accepted an edit")
    caret = geometry.caret_box(1, 2, downstream=True)
    assert caret.page == 1 and geometry.hit_test(caret.page, caret.x, caret.top) == (1, 2)
    edited = inline.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "direct_font_pages", alternate, path, "--writer-sectioned-break-edit")
    assert Document(BytesIO(edited)).paragraphs[1].text == "Th!e next sheet starts here."
    with ZipFile(root / "writer-single-column.docx") as original, \
         ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
        assert sorted(original.namelist()) == sorted(before.namelist()) == sorted(after.namelist())
        assert {part for part in original.namelist() if original.read(part) != before.read(part)} == {"word/styles.xml"}
        assert {part for part in before.namelist() if before.read(part) != after.read(part)} == {"word/document.xml"}
        main = ET.fromstring(after.read("word/document.xml"))
        _, successor, _ = main.findall("./w:body/w:p", ns)
        text, = successor.findall("./w:r/w:t", ns)
        assert text.text == "Th!e next sheet starts here."
        text.text = "The next sheet starts here."
        before_main = ET.fromstring(before.read("word/document.xml"))
        assert ET.canonicalize(ET.tostring(main)) == ET.canonicalize(ET.tostring(before_main))


def check_sectioned_rejection(session, target, path):
    expected = json.loads(native_output(target, "next_page_sections", path, "--diagnostic"))
    try:
        session.open_sized_section_pages(path.read_bytes())
    except ValueError as error:
        assert str(error) == expected
    else:
        raise AssertionError(f"{path.name} unexpectedly returned a layout snapshot")


def check_two_level_lists(session, target):
    for child, suffix in ((3, ""), (4, "-alt")):
        path = TESTS / "fixtures" / f"physical-two-level-lists{suffix}.docx"
        data = path.read_bytes()
        opened = session.open_sized_section_pages(data)
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert snapshot.page_count == len(native)
        texts = []
        for page, reference in enumerate(native):
            labels = json.loads(snapshot.page_list_labels_json(page))
            assert labels == reference["labels"]
            texts.extend(label["text"] for label in labels)
        assert texts == ["2.", f"2.{child}.", "2.", f"2.{child}.", f"2.{child + 1}.", "3.", f"3.{child}."]
        caret = snapshot.caret_box(3, 5, downstream=True)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--list-edit")
        with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(edited)) as after:
            assert before.namelist() == after.namelist()
            assert {part for part in before.namelist() if before.read(part) != after.read(part)} == {"word/document.xml"}


def check_deep_decimal_lists(target):
    from docx import Document

    session = LayoutSession(FONT.read_bytes(), 768)
    cases = (
        (3, "deep-decimal"), (7, "deep-decimal-alt"), (3, "numbering-alias-direct"),
        (3, "numbering-alias-alias"), (7, "numbering-alias-override"),
    )
    for index, (start, case) in enumerate(cases):
        path = TESTS / "fixtures" / f"physical-{case}.docx"
        data = path.read_bytes()
        opened = session.open_sized_section_pages(data)
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert snapshot.page_count == len(native)
        if index:
            assert snapshot.reuse[2] == snapshot.page_count
        texts = {}
        for page, reference in enumerate(native):
            labels = json.loads(snapshot.page_list_labels_json(page))
            assert labels == reference["labels"]
            for label in labels:
                p = label["paragraph"]
                texts[p] = label["text"]
                caret = snapshot.caret_box(p, 0, downstream=True)
                assert snapshot.hit_test(page, label["x"], caret.top) is None
        assert texts[8] == f"2.1.1.1.1.1.1.1.{start}."
        assert texts[14] == f"2.1.1.1.1.1.1.2.{start}."
        assert texts[15] == "2.2." and 11 not in texts
        caret = snapshot.caret_box(3, 5, downstream=True)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--list-edit")
        assert Document(BytesIO(edited)).paragraphs[3].text == "Branc!h 4"
        with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(edited)) as after:
            assert before.namelist() == after.namelist()
            assert {part for part in before.namelist() if before.read(part) != after.read(part)} == {"word/document.xml"}
    for mode in ("missing", "loop"):
        check_sectioned_rejection(session, target, TESTS / "fixtures" / f"physical-numbering-alias-{mode}.docx")


def check_numbering_alias(_session, target):
    check_deep_decimal_lists(target)


def check_catalog_oblique(plain, target):
    folder = TESTS / "fixtures"
    path = folder / "physical-catalog-numbering-deep-wide.docx"
    check_sectioned_rejection(plain, target, path)
    book = FONT.read_bytes()
    oblique = FONT.with_name("DejaVuSans-Oblique-subset.ttf").read_bytes()
    session = LayoutSession.with_numbering_oblique(book, oblique)
    data = path.read_bytes()
    opened = session.open_sized_section_pages(data)
    g = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path, "--oblique-list"))
    pages = [json.loads(g.page_list_labels_json(i)) for i in range(g.page_count)]
    assert pages == [page["labels"] for page in native]
    for page, labels in enumerate(pages):
        for label in labels:
            assert {glyph["font_slot"] for glyph in label["glyphs"]} == {int(label["paragraph"] == 0)}
            caret = g.caret_box(label["paragraph"], 0, downstream=True)
            assert g.hit_test(page, label["x"], caret.top) is None
    edit = g.caret_box(3, 5, downstream=True)
    result = opened.preview_insert(edit.page, edit.x, edit.top, "!")
    assert result == native_output(target, "next_page_sections", path, "--oblique-list-edit")
    with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(result)) as after:
        assert before.namelist() == after.namelist()
        assert [n for n in before.namelist() if before.read(n) != after.read(n)] == ["word/document.xml"]


def check_catalog_indent_only(session, target):
    folder = TESTS / "fixtures"
    path = folder / "physical-catalog-numbering-deep-wide-unstyled.docx"
    data = path.read_bytes()
    opened = session.open_sized_section_pages(data)
    g = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    pages = [json.loads(g.page_list_labels_json(i)) for i in range(g.page_count)]
    assert pages == [page["labels"] for page in native]
    labels = [label for page in pages for label in page]
    assert [label["text"] for label in labels] == ["g)", "(4)", *["1."] * 6, "0."]
    for label in labels:
        caret = g.caret_box(label["paragraph"], 0, downstream=True)
        assert g.hit_test(caret.page, label["x"], caret.top) is None
        assert g.hit_test(caret.page, caret.x, caret.top) == (label["paragraph"], 0)
    assert g.caret_box(0, 0, downstream=True).x == 56 * 64 + 244
    edit = g.caret_box(3, 5, downstream=True)
    result = opened.preview_insert(edit.page, edit.x, edit.top, "!")
    assert result == native_output(target, "next_page_sections", path, "--list-edit")
    with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(result)) as after:
        assert before.namelist() == after.namelist()
        assert [n for n in before.namelist() if before.read(n) != after.read(n)] == ["word/document.xml"]
    check_sectioned_rejection(session, target, folder / "physical-catalog-numbering-deep-wide.docx")


def check_catalog_replacement(session, target):
    path = TESTS / "fixtures" / "physical-catalog-numbering-replacement-ascii.docx"
    data = path.read_bytes()
    opened = session.open_sized_section_pages(data)
    geometry = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    pages = [json.loads(geometry.page_list_labels_json(i)) for i in range(geometry.page_count)]
    assert pages == [page["labels"] for page in native]
    label, = pages[0]
    assert label["text"] == "(vi)" and label["paragraph"] == 0
    first = geometry.caret_box(0, 0, downstream=True)
    assert (label["x"], first.x) == (10 * 64, 46 * 64)
    assert geometry.hit_test(0, label["x"], first.top) is None
    caret = geometry.caret_box(0, 5, downstream=True)
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--catalog-replacement-edit")
    with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(edited)) as after:
        assert before.namelist() == after.namelist()
        assert [part for part in before.namelist() if before.read(part) != after.read(part)] == ["word/document.xml"]


def check_catalog_bullets(session, target):
    folder = TESTS / "fixtures"
    for suffix, tab in (("bullets", 36), ("bullets-tab-480", 24)):
        path = folder / f"physical-catalog-numbering-{suffix}.docx"
        data = path.read_bytes()
        opened = session.open_sized_section_pages(data)
        geometry = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        pages = [json.loads(geometry.page_list_labels_json(i)) for i in range(geometry.page_count)]
        assert pages == [page["labels"] for page in native]
        assert [label["text"] for page in pages for label in page] == ["•"] * 3
        for page, labels in enumerate(pages):
            for label in labels:
                caret = geometry.caret_box(label["paragraph"], 0, downstream=True)
                assert (label["x"], caret.x) == (10 * 64, (10 + tab) * 64)
                assert geometry.hit_test(page, label["x"], caret.top) is None
        caret = geometry.caret_box(1, 5, downstream=True)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--catalog-bullet-edit")
        with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(edited)) as after:
            assert before.namelist() == after.namelist()
            assert [part for part in before.namelist() if before.read(part) != after.read(part)] == ["word/document.xml"]
    for suffix in ("deep", "replacement"):
        check_sectioned_rejection(session, target, folder / f"physical-catalog-numbering-{suffix}.docx")


def check_list_suffixes(session, target):
    starts = []
    for mode in ("tab", "space", "nothing"):
        path = TESTS / "fixtures" / f"physical-list-suffix-{mode}.docx"
        data = path.read_bytes()
        opened = session.open_sized_section_pages(data)
        g = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        pages = [json.loads(g.page_list_labels_json(i)) for i in range(g.page_count)]
        assert pages == [page["labels"] for page in native]
        first = g.caret_box(1, 0, downstream=True)
        starts.append(first.x)
        label = next(line for line in pages[first.page] if line["paragraph"] == 1)
        assert (label["x"], label["text"]) == (640, "11.")
        assert g.hit_test(first.page, label["x"], first.top) is None
        assert g.hit_test(first.page, first.x, first.top) == (1, 0)
        edit = g.caret_box(3, 5, downstream=True)
        result = opened.preview_insert(edit.page, edit.x, edit.top, "!")
        assert result == native_output(target, "next_page_sections", path, "--list-edit")
        with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(result)) as after:
            assert before.namelist() == after.namelist()
            assert [part for part in before.namelist() if before.read(part) != after.read(part)] == ["word/document.xml"]
    assert starts[0] == 46 * 64 and starts[1] - starts[2] == 244


def check_nested_list_gutters(session, target):
    layouts = []
    for mode in ("base", "replacement"):
        path = TESTS / "fixtures" / f"physical-nested-list-gutters-{mode}.docx"
        opened = session.open_sized_section_pages(path.read_bytes())
        g = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        pages = [json.loads(g.page_list_labels_json(i)) for i in range(g.page_count)]
        assert pages == [page["labels"] for page in native]
        positions = {}
        for page, labels in enumerate(pages):
            for label in labels:
                index = label["paragraph"]
                caret = g.caret_box(index, 0, downstream=True)
                assert page == caret.page and g.hit_test(page, label["x"], caret.top) is None
                assert g.hit_test(page, caret.x, caret.top) == (index, 0)
                positions[index] = (label["text"], label["x"], caret.x)
        edit = g.caret_box(3, 5, downstream=True)
        assert opened.preview_insert(edit.page, edit.x, edit.top, "!") == native_output(
            target, "next_page_sections", path, "--list-edit")
        layouts.append(positions)
    base, replacement = layouts
    assert base[1][0] == "1." and base[1][2] == 72 * 64
    assert replacement[1][:2] == ("(4)", 36 * 64)
    assert replacement[3][2] == 36 * 64 + 244
    assert base[10] == replacement[10] and replacement[17][0] == "(4)"


def check_numbering_punctuation(session, target):
    folder = TESTS / "fixtures"
    path = folder / "physical-numbering-punctuation-current.docx"
    opened = session.open_sized_section_pages(path.read_bytes())
    g = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    pages = [json.loads(g.page_list_labels_json(i)) for i in range(g.page_count)]
    assert pages == [page["labels"] for page in native]
    labels = {label["paragraph"]: label["text"] for page in pages for label in page}
    assert [labels[i] for i in (0, 1, 2, 15)] == ["b)", "(4)", "b.IV.1.", "(5)"]
    edit = g.caret_box(3, 5, downstream=True)
    assert opened.preview_insert(edit.page, edit.x, edit.top, "!") == native_output(
        target, "next_page_sections", path, "--list-edit")
    check_sectioned_rejection(session, target, folder / "physical-numbering-punctuation-ancestor.docx")


def check_numbering_alignment(session, target):
    folder = TESTS / "fixtures"
    origins = []
    for mode in ("left", "center", "right"):
        path = folder / f"physical-numbering-alignment-{mode}.docx"
        data = path.read_bytes()
        opened = session.open_sized_section_pages(data)
        g = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        pages = [json.loads(g.page_list_labels_json(i)) for i in range(g.page_count)]
        assert pages == [page["labels"] for page in native]
        first = g.caret_box(1, 0, downstream=True)
        label = next(value for value in pages[first.page] if value["paragraph"] == 1)
        origins.append(label["x"])
        assert first.x == 72 * 64 and g.hit_test(first.page, label["x"], first.top) is None
        assert g.hit_test(first.page, first.x, first.top) == (1, 0)
        edit = g.caret_box(3, 5, downstream=True)
        assert opened.preview_insert(edit.page, edit.x, edit.top, "!") == native_output(
            target, "next_page_sections", path, "--list-edit")
    assert origins[0] == 36 * 64 and origins[0] > origins[1] > origins[2]
    assert origins[0] - origins[1] == (origins[0] - origins[2]) // 2
    check_sectioned_rejection(session, target, folder / "physical-numbering-alignment-outside.docx")


def check_numbering_heading(session, target):
    folder = TESTS / "fixtures"
    control = json.loads(native_output(target, "next_page_sections", folder / "physical-deep-decimal.docx"))
    for mode in ("implicit", "associated"):
        path = folder / f"physical-numbering-heading-{mode}.docx"
        data = path.read_bytes()
        opened = session.open_sized_section_pages(data)
        g = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        pages = [json.loads(g.page_list_labels_json(i)) for i in range(g.page_count)]
        assert pages == [page["labels"] for page in native] == [page["labels"] for page in control]
        assert [page["rows"] for page in native] == [page["rows"] for page in control]
        caret = g.caret_box(3, 5, downstream=True)
        result = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert result == native_output(target, "next_page_sections", path, "--list-edit")
        with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(result)) as after:
            assert before.namelist() == after.namelist()
            assert [part for part in before.namelist() if before.read(part) != after.read(part)] == ["word/document.xml"]
    check_sectioned_rejection(session, target, folder / "physical-numbering-heading-missing.docx")


def check_multilevel_overrides(session, target):
    folder = TESTS / "fixtures"
    for mode in ("ordered", "reordered"):
        path = folder / f"physical-multilevel-overrides-{mode}.docx"
        data = path.read_bytes()
        opened = session.open_sized_section_pages(data)
        geometry = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        pages = [json.loads(geometry.page_list_labels_json(i)) for i in range(geometry.page_count)]
        assert pages == [page["labels"] for page in native]
        labels = {label["paragraph"]: label["text"] for page in pages for label in page}
        assert (labels[0], labels[1], labels[8], labels[9], labels[15]) == (
            "7.", "iv.", "7.iv.1.1.1.1.1.1.0.", "2.", "2.2."
        )
        for page, entries in enumerate(pages):
            for label in entries:
                caret = geometry.caret_box(label["paragraph"], 0, downstream=True)
                assert geometry.hit_test(page, label["x"], caret.top) is None
        caret = geometry.caret_box(3, 5, downstream=True)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--list-edit")
        with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(edited)) as after:
            assert before.namelist() == after.namelist()
            assert [part for part in before.namelist() if before.read(part) != after.read(part)] == ["word/document.xml"]
    check_sectioned_rejection(session, target, folder / "physical-multilevel-overrides-duplicate.docx")


def check_numbering_restart(session, target):
    folder = TESTS / "fixtures"
    path = folder / "physical-numbering-restart-never.docx"
    data = path.read_bytes()
    opened = session.open_sized_section_pages(data)
    geometry = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    pages = [json.loads(geometry.page_list_labels_json(i)) for i in range(geometry.page_count)]
    assert pages == [page["labels"] for page in native]
    texts = {label["paragraph"]: label["text"] for page in pages for label in page}
    assert texts[14] == "2.1.1.1.1.1.1.2.5."
    assert texts[24] == "3.1.1.1.1.1.1.1.6."
    for page, labels in enumerate(pages):
        for label in labels:
            caret = geometry.caret_box(label["paragraph"], 0, downstream=True)
            assert geometry.hit_test(page, label["x"], caret.top) is None
    caret = geometry.caret_box(3, 5, downstream=True)
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--list-edit")
    with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(edited)) as after:
        assert before.namelist() == after.namelist()
        assert [part for part in before.namelist() if before.read(part) != after.read(part)] == ["word/document.xml"]
    path = folder / "physical-numbering-restart-custom.docx"
    custom = session.open_sized_section_pages(path.read_bytes())
    g = custom.geometry
    expected = json.loads(native_output(target, "next_page_sections", path))
    pages = [json.loads(g.page_list_labels_json(i)) for i in range(g.page_count)]
    assert pages == [page["labels"] for page in expected]
    custom_texts = {label["paragraph"]: label["text"] for page in pages for label in page}
    assert {n for n in texts if texts[n] != custom_texts[n]} == {24}
    assert custom_texts[24] == "3.1.1.1.1.1.1.1.3."
    caret = g.caret_box(3, 5, downstream=True)
    assert custom.preview_insert(caret.page, caret.x, caret.top, "!") == native_output(
        target, "next_page_sections", path, "--list-edit")
    for mode in ("invalid", "missing-parent"):
        check_sectioned_rejection(session, target, folder / f"physical-numbering-restart-{mode}.docx")


def check_mixed_list_labels(session, target):
    folder = TESTS / "fixtures"
    for mode in ("mixed", "legal", "explicit-false"):
        path = folder / f"physical-mixed-list-labels-{mode}.docx"
        data = path.read_bytes()
        opened = session.open_sized_section_pages(data)
        geometry = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        pages = [json.loads(geometry.page_list_labels_json(i)) for i in range(geometry.page_count)]
        assert pages == [page["labels"] for page in native]
        texts = {label["paragraph"]: label["text"] for page in pages for label in page}
        assert texts[1] == "iv." and texts[15] == "v."
        assert texts[2] == ("2.4.1." if mode == "legal" else "2.iv.1.")
        assert texts[8] == "2.iv.1.1.1.1.1.1.3."
        for page, labels in enumerate(pages):
            for label in labels:
                caret = geometry.caret_box(label["paragraph"], 0, downstream=True)
                assert geometry.hit_test(page, label["x"], caret.top) is None
        caret = geometry.caret_box(3, 5, downstream=True)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--list-edit")
        with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(edited)) as after:
            assert before.namelist() == after.namelist()
            assert [part for part in before.namelist() if before.read(part) != after.read(part)] == ["word/document.xml"]
    check_sectioned_rejection(session, target, folder / "physical-mixed-list-labels-forward-reference.docx")


def check_numbering_replacement(session, target):
    cases = (
        ("plain", ["1.", "2.", "1.", "3.", "2."]),
        ("replacement", ["iv.", "v.", "1.", "vi.", "2."]),
        ("start", ["vi.", "vii.", "1.", "viii.", "2."]),
    )
    folder = TESTS / "fixtures"
    for mode, labels in cases:
        path = folder / f"physical-numbering-level-replacement-{mode}.docx"
        data = path.read_bytes()
        opened = session.open_sized_section_pages(data)
        geometry = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        actual = [json.loads(geometry.page_list_labels_json(i)) for i in range(geometry.page_count)]
        assert actual == [page["labels"] for page in native]
        assert [label["text"] for page in actual for label in page] == labels
        for page, entries in enumerate(actual):
            for label in entries:
                caret = geometry.caret_box(label["paragraph"], 0, downstream=True)
                assert geometry.hit_test(page, label["x"], caret.top) is None
        caret = geometry.caret_box(3, 5, downstream=True)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--list-edit")
        with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(edited)) as after:
            assert before.namelist() == after.namelist()
            assert [part for part in before.namelist() if before.read(part) != after.read(part)] == ["word/document.xml"]
    check_sectioned_rejection(session, target, folder / "physical-numbering-level-replacement-mismatched-level.docx")


def check_multiple_footnotes(session, target):
    for suffix in ("", "-repaint", "-spill"):
        path = TESTS / "fixtures" / f"physical-multiple-footnotes{suffix}.docx"
        source = path.read_bytes()
        opened = session.open_sized_section_pages(source)
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert len(native) == snapshot.page_count == 2
        for page, expected in enumerate(native):
            notes = json.loads(snapshot.page_footnotes_json(page))
            if notes:
                assert json.loads(snapshot.page_footnote_json(page)) == notes[0]
            else:
                assert snapshot.page_footnote_json(page) is None
            for note in notes + expected["footnotes"]:
                del note["story"]["layout"]["reuse"]
            assert notes == expected["footnotes"]
        assert snapshot.page_footnotes_json(2) is None
        caret = snapshot.caret_box(2, 2, downstream=True)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--footnote-edit")
        with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
            assert before.namelist() == after.namelist()
            assert {part for part in before.namelist() if before.read(part) != after.read(part)} == {"word/document.xml"}


def check_footnote_numbering(session, target):
    from docx import Document

    def fixture(name):
        return TESTS / "fixtures" / f"physical-footnote-numbering-{name}.docx"

    for name in ("decimal", "lower-roman", "upper-roman"):
        path = fixture(name)
        source = path.read_bytes()
        opened = session.open_sized_section_pages(source)
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert len(native) == snapshot.page_count == 2
        notes = [json.loads(snapshot.page_footnotes_json(page)) for page in range(2)]
        assert [[note["number"] for note in page] for page in notes] == (
            [[7, 8], []] if name == "decimal" else [[7], [8]]
        )
        for page, expected in enumerate(native):
            assert json.loads(snapshot.page_json(page)) == expected["rows"]
            for note in notes[page] + expected["footnotes"]:
                del note["story"]["layout"]["reuse"]
            assert notes[page] == expected["footnotes"]
        if name == "upper-roman":
            assert snapshot.reuse[2] == snapshot.page_count
        body = snapshot.caret_box(0, 3)
        assert snapshot.hit_test(0, notes[0][0]["marker_x"], body.top) is None
        expect_value_error(opened.preview_insert, 0, body.x, body.top, "!")
        caret = snapshot.caret_box(2, 2, downstream=True)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--footnote-edit")
        assert [p.text for p in Document(BytesIO(edited)).paragraphs] == ["One", "Two", "Af!ter"]
        with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
            assert before.namelist() == after.namelist()
            assert {part for part in before.namelist() if before.read(part) != after.read(part)} == {"word/document.xml"}
    for name in ("overflow", "roman-range", "wide-marker", "restart"):
        path = fixture(name)
        diagnostic = json.loads(native_output(target, "next_page_sections", path, "--diagnostic"))
        try:
            session.open_sized_section_pages(path.read_bytes())
        except ValueError as error:
            assert str(error) == diagnostic
        else:
            raise AssertionError(f"expected {name} to reject")


def check_page_borders(session, target):
    from docx import Document
    from xml.etree import ElementTree as ET

    path = TESTS / "fixtures" / "physical-page-borders.docx"
    source = path.read_bytes()
    opened = session.open_sized_section_pages(source)
    snapshot = opened.geometry
    native = json.loads(native_output(target, "next_page_sections", path))
    assert len(native) == snapshot.page_count == 6
    assert [json.loads(snapshot.page_borders_json(page)) for page in range(6)] == [
        page["borders"] for page in native
    ]
    assert snapshot.page_borders_json(6) is None
    assert snapshot.hit_test(0, 270, 400) is None
    caret = snapshot.caret_box(4, 2, downstream=True)
    edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
    assert edited == native_output(target, "next_page_sections", path, "--border-edit")
    assert Document(BytesIO(edited)).paragraphs[4].text == "Ne!w section"

    def groups(data):
        return [ET.tostring(group) for group in ET.fromstring(data).findall(".//{*}pgBorders")]

    with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
        main = "word/document.xml"
        assert before.namelist() == after.namelist()
        assert {part for part in before.namelist() if before.read(part) != after.read(part)} == {main}
        assert groups(before.read(main)) == groups(after.read(main))
    for suffix in ("-art", "-header"):
        bad_path = path.with_name(f"{path.stem}{suffix}.docx")
        error = json.loads(native_output(target, "next_page_sections", bad_path, "--diagnostic"))
        try:
            session.open_sized_section_pages(bad_path.read_bytes())
        except ValueError as actual:
            assert str(actual) == error
        else:
            raise AssertionError(f"expected the {suffix} fixture to be rejected")


def check_table_row_fragments(session, target):
    from docx import Document

    for suffix, final in (("", "D"), ("-alt", "E")):
        path = TESTS / "fixtures" / f"physical-table-row-fragments{suffix}.docx"
        source = path.read_bytes()
        opened = session.open_sized_section_pages(source)
        snapshot = opened.geometry
        native = json.loads(native_output(target, "next_page_sections", path))
        assert snapshot.page_count == len(native) == 2
        for page, expected in enumerate(native):
            rows = json.loads(snapshot.page_table_rows_json(page))
            assert rows == expected["tables"]
            row, = rows
            assert (row["body_index"], row["row"], row["fragment_start"], row["fragment_end"]) == (
                1, 0, 2 * page, 2 * page + 2
            )
            assert snapshot.hit_test(page, row["x"], row["top"]) is None
        assert not row["cells"][1]["rows"]
        caret = snapshot.caret_box(2, 2, downstream=True)
        edited = opened.preview_insert(caret.page, caret.x, caret.top, "!")
        assert edited == native_output(target, "next_page_sections", path, "--table-edit")
        document = Document(BytesIO(edited))
        assert document.tables[0].cell(0, 0).text == f"A\nB\nC\n{final}"
        assert document.paragraphs[-1].text == "Af!ter"
        with ZipFile(BytesIO(source)) as before, ZipFile(BytesIO(edited)) as after:
            assert before.namelist() == after.namelist()
            assert {part for part in before.namelist() if before.read(part) != after.read(part)} == {"word/document.xml"}


if __name__ == "__main__":
    main()
