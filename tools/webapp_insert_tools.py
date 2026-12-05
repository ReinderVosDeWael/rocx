"""Native Insert and Page Layout commands for a source-bound web editor.

The caller binds the body slot and scalar range to the current revision and
owns package limits and publication. No command fetches a hyperlink target or
evaluates a field. Unsupported sites raise ValueError without publishing bytes.
"""

import asyncio
from collections import Counter
from io import BytesIO
import re
from urllib.parse import urlsplit
from zipfile import ZipFile

from rocx import declarative as d
from rocx.editor import (
    BlockEdit, BodyParagraph, ImportedDocument, ImportedRun, InlineEdit, LayoutEdit, TextInsertion,
)


_BOOKMARK = re.compile(r"[A-Za-z_][A-Za-z0-9_]{0,39}")
_UNSAFE_TEXT = re.compile(r"[\x00-\x1f\x7f-\x9f\u2028\u2029\ud800-\udfff\ufffe\uffff]")
_HOST = re.compile(r"[A-Za-z0-9.-]+")
_SYMBOLS = {"©", "®", "™", "°", "±", "×", "—", "§", "✓", "•"}
_PAGE_SIZES = {"letter": (12240, 15840), "a4": (11906, 16838), "legal": (12240, 20160)}
_MARGIN_PRESETS = {"normal": 1440, "narrow": 720}
_SIDES = ("margin_left", "margin_right", "margin_top", "margin_bottom")
_NUMBER_FORMATS = ("decimal", "upperRoman", "lowerRoman", "upperLetter", "lowerLetter")
_RULES = {
    "keepWithNext": "keep_with_next",
    "keepTogether": "keep_together",
    "widowControl": "widow_control",
    "pageBreakBefore": "page_break_before",
}
_MARGINS = (*_SIDES, "margin_gutter", "margin_header", "margin_footer")


def _view_paragraph(body, slot):
    if type(slot) is int and 0 <= slot < len(body):
        block = body[slot]
        if isinstance(block, BodyParagraph) and not block.has_opaque_content and block.mark_revision is None:
            return block
    return None


def _sections_by_slot(sections, slots):
    """Look up native half-open ranges; missing or overlapping owners are unsafe."""
    by_slot = {}
    ordered = iter(sorted(set(slots)))
    slot = next(ordered, None)
    previous_end = 0
    for index, section in enumerate(sections):
        if not previous_end <= section.body_start <= section.body_end:
            raise ValueError("Ambiguous source section ownership.")
        previous_end = section.body_end
        while slot is not None and slot < section.body_end:
            if section.body_start <= slot:
                by_slot[slot] = (index, section)
            slot = next(ordered, None)
    return by_slot


def _plain_runs(paragraph):
    """Bind native scalar offsets to complete single-text runs, or reject."""
    runs = []
    offset = 0
    for run in paragraph.inline_structure:
        if not isinstance(run, ImportedRun) or run.property_revision is not None:
            raise ValueError("This command requires a paragraph of direct text runs.")
        items = run.items
        if len(items) != 1 or items[0].kind != "text" or not items[0].value:
            raise ValueError("This command requires nonempty single-text runs.")
        text = items[0].value
        runs.append((offset, offset + len(text), run))
        offset += len(text)
    if "".join(run.items[0].value for _, _, run in runs) != paragraph.text:
        raise ValueError("Could not bind the selection to the source runs.")
    return runs


def _after_run(runs, start, end):
    if start == end:
        for _, stop, run in runs:
            if stop == start:
                return run
    raise ValueError("Place the caret immediately after a complete text run.")


def _bookmarks(doc):
    markers = doc.body_range_markers
    counts = Counter(
        (m.kind, _word_id(m.id)) for m in markers if m.kind in ("bookmarkStart", "bookmarkEnd")
    )
    names = Counter(m.name.lower() for m in markers if m.kind == "bookmarkStart" and m.name)
    return sorted(
        m.name for m in markers
        if m.kind == "bookmarkStart" and m.name and _BOOKMARK.fullmatch(m.name)
        and _word_id(m.id) is not None
        and counts["bookmarkStart", _word_id(m.id)] == counts["bookmarkEnd", _word_id(m.id)] == 1
        and names[m.name.lower()] == 1
    )


def describe_document(data: bytes) -> dict:
    doc = ImportedDocument.open(data)
    return {"insertTools": {"bookmarks": _bookmarks(doc)}}


def _can_split(section, slot):
    return (
        slot + 1 < section.body_end
        and section.section_type_xml in (None, "nextPage")
        and "page_start" not in section.layout
    )


def _can_create_story(stories, sections, index, kind):
    # Avoid both replacing an inherited slot and changing later inheritance.
    return index == len(sections) - 1 and not any(
        s.section_index == index and s.kind == kind and s.variant == "default" for s in stories
    )


def describe_rows(data: bytes, slots) -> dict:
    """Store direct values only; native preview still checks edit eligibility."""
    doc = ImportedDocument.open(data)
    body, sections, stories = doc.body, doc.sections, doc.stories
    paragraphs = {slot: body[slot] for slot in slots if _view_paragraph(body, slot) is not None}
    owners = _sections_by_slot(sections, paragraphs)
    result = {}
    for slot, paragraph in paragraphs.items():
        try:
            plain = _plain_runs(paragraph)
        except ValueError:
            plain = None
        layout = paragraph.layout
        model = {
            "inline": bool(plain),
            "symbol": plain is not None,
            "rules": {name: layout.get(field) for name, field in _RULES.items()},
        }
        if slot in owners:
            index, section = owners[slot]
            layout = section.layout
            model["section"] = {
                "number": index + 1,
                "width": layout.get("page_width"),
                "height": layout.get("page_height"),
                "orientation": layout.get("orientation"),
                "margins": [layout.get(field) for field in _SIDES],
                "columns": layout.get("column_count"),
                "pageStart": layout.get("page_start"),
                "pageFormat": layout.get("page_format"),
                "canPageSetup": _complete_geometry(layout),
                "canUseMultipleColumns": _column_room(layout, 2),
                "canUseThreeColumns": _column_room(layout, 3),
                "canSplit": _can_split(section, slot),
                "canCreateHeader": _can_create_story(stories, sections, index, "header"),
                "canCreateFooter": _can_create_story(stories, sections, index, "footer"),
            }
        result[slot] = {"insertTools": model}
    return result


def _text(value, max_length, label):
    if not isinstance(value, str) or not value.strip() or len(value) > max_length or _UNSAFE_TEXT.search(value):
        raise ValueError(f"Expected bounded, nonblank, single-line {label}.")
    return value


def _external_url(value):
    if not isinstance(value, str) or len(value) > 2048 or not all("!" <= c <= "~" for c in value):
        raise ValueError("Expected an absolute HTTP or HTTPS URL.")
    try:
        url = urlsplit(value)
        valid_port = url.port is None or 1 <= url.port <= 65535
    except ValueError as error:
        raise ValueError("Invalid URL host or port.") from error
    if (
        url.scheme not in ("http", "https") or not url.hostname or not _HOST.fullmatch(url.hostname)
        or not any(c.isalnum() for c in url.hostname) or not valid_port or "@" in url.netloc
        or "[" in url.netloc or "\\" in value
    ):
        raise ValueError("Expected an absolute HTTP or HTTPS URL without credentials.")
    return value


def _word_id(raw):
    # Match native arbitrary-precision decimal identity without int coercion.
    if raw is not None:
        raw = raw.strip(" \t\r\n")
    if raw is not None and re.fullmatch(r"[+-]?[0-9]+", raw):
        digits = raw.lstrip("+-").lstrip("0") or "0"
        return "-" + digits if digits != "0" and raw.startswith("-") else digits
    return None


def _free_id(ids):
    used = {_word_id(raw) for raw in ids}
    return next(i for i in range(1, len(used) + 2) if str(i) not in used)


def _link(doc, paragraph, start, end, fields, internal):
    if not {"target"} <= fields.keys() <= {"target", "label"}:
        raise ValueError("Expected a link target and, at a caret, a label.")
    target = fields["target"]
    if internal:
        if not isinstance(target, str) or target not in _bookmarks(doc):
            raise ValueError("Choose an existing direct-body bookmark.")
        target = d.BookmarkTarget(target)
    else:
        target = _external_url(target)
    runs = _plain_runs(paragraph)
    if start == end:
        run = _after_run(runs, start, end)
        label = _text(fields.get("label"), 256, "link text")
        edit = InlineEdit.insert_after
    else:
        run = next((r for left, right, r in runs if (left, right) == (start, end)), None)
        if run is None or run.format or run.has_opaque_formatting or run.hidden is not None:
            raise ValueError("Select one complete unformatted text run to link existing text.")
        if "label" in fields:
            raise ValueError("Leave link text blank to link the selection without changing it.")
        label = _text(paragraph.text[start:end], 2048, "link text")
        edit = InlineEdit.replace
    payload = asyncio.run(d.Hyperlink(target, [d.TextRun(label, underline=True)]).resolve())
    return doc.preview([], inline_edits=[edit(run.anchor, payload)]).to_docx()


def _bookmark(doc, paragraph, start, end, name):
    if not isinstance(name, str) or not _BOOKMARK.fullmatch(name):
        raise ValueError("Use 1–40 ASCII letters, digits or underscores; start with a letter or underscore.")
    runs = _plain_runs(paragraph)
    first = next((run for left, _, run in runs if left == start), None)
    last = next((run for _, right, run in runs if right == end), None)
    if start == end or first is None or last is None:
        raise ValueError("Select one or more complete text runs for a bookmark.")
    markers = doc.body_range_markers
    if any(m.name and m.name.lower() == name.lower() for m in markers if m.kind == "bookmarkStart"):
        raise ValueError("This bookmark name already exists.")
    # A pair can only be moved by the native API if both markers were direct
    # body sites. Exclude every such ID; core rejects hidden collisions.
    identifier = _free_id(m.id for m in markers)
    return doc.set_paired_range(identifier, name, (first.anchor, last.anchor))


def _complete_geometry(layout):
    return all(field in layout for field in ("page_width", "page_height", *_MARGINS))


def _column_room(layout, count):
    if not _complete_geometry(layout) or "column_space" not in layout:
        return False
    width = layout["page_width"] - sum(layout[f] for f in ("margin_left", "margin_right", "margin_gutter"))
    return width > (count - 1) * layout["column_space"]


def _layout_preview(data, doc, anchor, current, edits, make_edit):
    output = doc.preview_layout([make_edit(anchor, key, value) for key, value in edits.items()]).to_docx()
    if all(current.get(key) == value for key, value in edits.items()):
        # No layout change flag is exposed to Python. Native may repack an
        # unchanged package. Compare payloads, not inferred values alone:
        # clearing an unsupported explicit token can differ from clearing none.
        with ZipFile(BytesIO(data)) as before, ZipFile(BytesIO(output)) as after:
            names = before.namelist()
            if len(set(names)) == len(names) and set(names) == set(after.namelist()) and all(
                before.read(name) == after.read(name) for name in names
            ):
                return data
    return output


def _page_setup(section, fields):
    if not fields or not fields.keys() <= {"size", "orientation", "margins"}:
        raise ValueError("Expected paper size, orientation or margins.")
    layout = section.layout
    if not _complete_geometry(layout):
        raise ValueError("Page setup requires stored dimensions and a complete margin record.")
    width, height = layout["page_width"], layout["page_height"]
    edits = {}
    if "size" in fields or "orientation" in fields:
        orientation = fields.get("orientation", layout.get("orientation", "portrait"))
        if orientation not in ("portrait", "landscape"):
            raise ValueError("Expected portrait or landscape.")
        if "size" in fields:
            size = fields["size"]
            if not isinstance(size, str) or size not in _PAGE_SIZES:
                raise ValueError("Expected Letter, A4 or Legal paper.")
            width, height = _PAGE_SIZES[size]
        else:
            width, height = sorted((width, height))
        if orientation == "landscape":
            width, height = height, width
        edits.update(page_width=width, page_height=height)
        if "orientation" in fields:
            edits["orientation"] = orientation
    if "margins" in fields:
        preset = fields["margins"]
        if not isinstance(preset, str) or preset not in _MARGIN_PRESETS:
            raise ValueError("Expected normal or narrow margins.")
        edits.update(dict.fromkeys(_SIDES, _MARGIN_PRESETS[preset]))
    left, right, top, bottom = (edits.get(field, layout[field]) for field in _SIDES)
    if width <= left + right + layout["margin_gutter"] or height <= max(top, 0) + max(bottom, 0):
        raise ValueError("Page setup must leave space inside the margins.")
    count = layout.get("column_count", 1)
    if count > 1 and not _column_room(layout | edits, count):
        raise ValueError("Page setup must leave space for the stored columns.")
    return edits


def _section_edit(data, doc, paragraph, slot, start, end, command, fields):
    sections = doc.sections
    owner = _sections_by_slot(sections, [slot]).get(slot)
    if owner is None:
        raise ValueError("The paragraph has no unambiguous section owner.")
    index, section = owner
    if command == "sectionBreak":
        if fields or start != end or end != len(paragraph.text) or not _can_split(section, slot):
            raise ValueError("Place the caret at the end of a paragraph before another block in this section.")
        split = BlockEdit.split_section(section.anchor, slot + 1 - section.body_start)
        return doc.preview([], block_edits=[split]).to_docx()
    if command in ("header", "footer"):
        if not _can_create_story(doc.stories, sections, index, command):
            raise ValueError(f"A new default {command} requires an unused slot in the last section.")
        if fields.keys() != {"text"}:
            raise ValueError(f"Expected {command} text.")
        block = d.Paragraph(text=_text(fields["text"], 512, f"{command} text"))
        return doc.edit_story_reference(index, command, "default", "create", blocks=[asyncio.run(block.resolve())])
    if command == "columns":
        count = fields.get("count")
        if fields.keys() != {"count"} or type(count) is not int or not 1 <= count <= 3:
            raise ValueError("Expected one, two or three equal columns.")
        if count > 1 and not _column_room(section.layout, count):
            raise ValueError("Multiple columns require known page geometry with space for text.")
        edits = {"column_count": count}
    elif command == "pageNumbering":
        if not fields or not fields.keys() <= {"start", "format"}:
            raise ValueError("Expected a page numbering start or format.")
        if "start" in fields:
            first = fields["start"]
            if first is not None and (type(first) is not int or not 1 <= first <= 9999):
                raise ValueError("Expected a page number from 1 to 9999, or null to clear a restart.")
        if "format" in fields and fields["format"] not in _NUMBER_FORMATS:
            raise ValueError("Unsupported page number format.")
        edits = {f"page_{key}": value for key, value in fields.items()}
    else:
        edits = _page_setup(section, fields)
    return _layout_preview(data, doc, section.anchor, section.layout, edits, LayoutEdit.section)


def apply(data: bytes, slot, start, end, kind, value) -> bytes:
    """Apply one strict ``insertTools`` payload using original scalar offsets."""
    if kind != "insertTools" or type(value) is not dict or not isinstance(value.get("command"), str):
        raise ValueError("Expected an insertTools command object.")
    if type(slot) is not int or type(start) is not int or type(end) is not int or not 0 <= start <= end:
        raise ValueError("Expected a direct-body paragraph slot and ordered scalar range.")
    command = value["command"]
    fields = {k: v for k, v in value.items() if k != "command"}
    try:
        doc = ImportedDocument.open(data)
        paragraph = _view_paragraph(doc.body, slot)
        if paragraph is None or end > len(paragraph.text):
            raise ValueError("Paragraph is read-only or the scalar range is outside it.")
        if command in ("link", "bookmarkLink"):
            return _link(doc, paragraph, start, end, fields, command == "bookmarkLink")
        if command == "bookmark" and fields.keys() == {"name"}:
            return _bookmark(doc, paragraph, start, end, fields["name"])
        if command == "symbol":
            symbol = fields.get("text")
            if start != end or fields.keys() != {"text"} or not isinstance(symbol, str) or symbol not in _SYMBOLS:
                raise ValueError("Choose a menu symbol and place the caret without selecting text.")
            return doc.preview([], text_insertions=[TextInsertion(paragraph.anchor, start, symbol)]).to_docx()
        if command in ("lineBreak", "pageBreak", "columnBreak") and not fields:
            run = _after_run(_plain_runs(paragraph), start, end)
            payload = asyncio.run(d.Break(command.removesuffix("Break")).resolve())
            return doc.preview([], inline_edits=[InlineEdit.insert_after(run.anchor, payload)]).to_docx()
        if command in ("footnote", "endnote") and fields.keys() == {"text"}:
            run = _after_run(_plain_runs(paragraph), start, end)
            text = _text(fields["text"], 512, "note text")
            entries = [e for e in doc.entry_stories if e.kind == command]
            owners = {e.part_name for e in entries}
            if len(owners) > 1:
                raise ValueError("The note owner is ambiguous.")
            owner = next(iter(owners), f"word/{command}s.xml")
            identifier = _free_id(e.id for e in entries)
            return doc.edit_note_reference(owner, run.anchor, "create", id=identifier, text=text)
        if command == "keepRules":
            if not fields or not fields.keys() <= _RULES.keys() or any(
                v is not None and type(v) is not bool for v in fields.values()
            ):
                raise ValueError("Keep rules accept true, false or null (inherit).")
            edits = {_RULES[key]: value for key, value in fields.items()}
            return _layout_preview(data, doc, paragraph.anchor, paragraph.layout, edits, LayoutEdit.paragraph)
        if command in ("pageSetup", "columns", "sectionBreak", "header", "footer", "pageNumbering"):
            return _section_edit(data, doc, paragraph, slot, start, end, command, fields)
        raise ValueError("Unsupported Insert or Page Layout command.")
    except (KeyError, OSError, OverflowError, TypeError) as error:
        raise ValueError("rocx could not apply this Insert or Page Layout command.") from error
