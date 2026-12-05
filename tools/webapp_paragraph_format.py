"""Preserving paragraph options for the local web editor.

Read stored properties, not effective formatting. Creating a style adds an
unapplied definition; it neither copies nor changes the target paragraph.
Selecting a style leaves direct overrides in place.
The caller owns package limits, revision binding and publication.
"""

from collections import Counter
from decimal import Decimal
import math
import re

from rocx.declarative.styles import ParagraphStyleDefinition
from rocx.editor import BodyParagraph, ImportedDocument, LayoutEdit, StyleEdit


_LINE_HEIGHTS = {1: 240, 1.15: 276, 1.5: 360, 2: 480}
_SPACING_FIELDS = {"beforePt": "space_before", "afterPt": "space_after"}
_MAX_TWIPS = 2**31 - 1
_MAX_FONT_PT = 1638
_INVALID_NAME = re.compile(r"[,;\x00-\x1f\x7f-\x9f\u2028\u2029\ud800-\udfff\ufffe\uffff]")
_STYLE_COLOR = re.compile(r"#[0-9a-fA-F]{6}")


def _paragraph_styles(doc):
    catalog = doc.styles
    styles = catalog.styles if catalog is not None else []
    counts = Counter(style.id for style in styles)
    return {
        style.id: style.name or style.id
        for style in styles
        if style.kind == "paragraph" and style.id and counts[style.id] == 1
    }


def describe_document(data: bytes) -> dict:
    """List unique paragraph style IDs, including custom and built-in styles."""
    styles = _paragraph_styles(ImportedDocument.open(data))
    return {
        "paragraphStyles": [{"id": style_id, "name": name} for style_id, name in styles.items()],
        "canCreateStyle": bool(styles),
    }


def _describe(block):
    layout = block.layout
    line = layout.get("line_height")
    return {
        "paragraphStyleId": layout.get("style_id"),
        "spacing": {
            "beforePt": layout["space_before"] / 20 if "space_before" in layout else None,
            "afterPt": layout["space_after"] / 20 if "space_after" in layout else None,
            "lineMultiple": line / 240 if line is not None and layout.get("line_rule") == "auto" else None,
        },
    }


def describe_paragraphs(data: bytes, slots) -> dict:
    """Return stored options keyed by requested direct-body paragraph slots.

    Null means unset or not represented by the control (e.g. exact line height).
    Do not infer the effective default or inherited value from null.
    """
    body = ImportedDocument.open(data).body
    return {
        slot: _describe(body[slot])
        for slot in slots
        if type(slot) is int and 0 <= slot < len(body) and isinstance(body[slot], BodyParagraph)
    }


def _twips(points):
    if (
        type(points) not in (int, float)
        or not 0 <= points <= _MAX_TWIPS / 20
        or not math.isfinite(points)
    ):
        raise ValueError("Paragraph spacing must be a nonnegative point value within range.")
    value = Decimal(str(points)) * 20
    if value != value.to_integral_value():
        raise ValueError("Paragraph spacing must be in increments of 0.05 pt.")
    return int(value)


def _spacing(value):
    if type(value) is not dict or not value or not value.keys() <= {*_SPACING_FIELDS, "lineMultiple"}:
        raise ValueError("Expected beforePt, afterPt or lineMultiple.")
    fields = {}
    for key, amount in value.items():
        if key == "lineMultiple":
            if type(amount) not in (int, float) or amount not in _LINE_HEIGHTS:
                raise ValueError("Expected single, 1.15, 1.5, or double line spacing.")
            fields.update(line_height=_LINE_HEIGHTS[amount], line_rule="auto")
        else:
            fields[_SPACING_FIELDS[key]] = _twips(amount)
    return fields


def _style_name(value):
    if not isinstance(value, str) or _INVALID_NAME.search(value):
        raise ValueError("Expected a style name without control characters, commas or semicolons.")
    name = value.strip()
    if not 1 <= len(name) <= 80:
        raise ValueError("Expected a style name of 1–80 characters.")
    return name


def _style_definition(value):
    if isinstance(value, str):
        return ParagraphStyleDefinition(_style_name(value), base_style="Normal")
    required = {"name", "basedOn"}
    if type(value) is not dict or not required <= value.keys() <= (required | {"fontSizePt", "color"}):
        raise ValueError("Expected a style name or a definition with name and basedOn.")
    name = _style_name(value["name"])
    base = value["basedOn"]
    if not isinstance(base, str) or not base:
        raise ValueError("Expected an existing paragraph style ID in basedOn.")
    size = None
    if "fontSizePt" in value:
        size = value["fontSizePt"]
        if type(size) not in (int, float) or not 1 <= size <= _MAX_FONT_PT or (size * 2) % 1:
            raise ValueError("Font size must be 1–1638 pt in increments of 0.5 pt.")
    color = None
    if "color" in value:
        rgb = value["color"]
        if not isinstance(rgb, str) or not _STYLE_COLOR.fullmatch(rgb):
            raise ValueError("Style color must be #RRGGBB.")
        color = tuple(bytes.fromhex(rgb[1:]))
    return ParagraphStyleDefinition(name, base_style=base, font_size=size, color=color)


def apply(data: bytes, slot, start, end, kind, value) -> bytes:
    """Validate one paragraph edit, then encode a native preserving preview.

    A collapsed scalar range is allowed; formatting acts on the whole
    paragraph. Spacing accepts a nonempty subset of beforePt, afterPt and
    lineMultiple; omitted fields are untouched. Creation is catalog-only.
    A string name inherits from Normal. A definition object requires name
    and basedOn (an exact paragraph style ID); optional fontSizePt and color
    set direct style properties, while omitted properties inherit.
    """
    if kind == "spacing":
        fields = _spacing(value)
    elif kind == "paragraphStyle":
        if not isinstance(value, str) or not value:
            raise ValueError("Expected a paragraph style ID.")
        fields = {"style_id": value}
    elif kind == "createStyle":
        definition = _style_definition(value)
    else:
        raise ValueError("Unsupported paragraph format kind.")
    if type(slot) is not int or type(start) is not int or type(end) is not int or not 0 <= start <= end:
        raise ValueError("Expected a body slot and ordered scalar range.")
    try:
        doc = ImportedDocument.open(data)
        body = doc.body
        if not 0 <= slot < len(body) or not isinstance(body[slot], BodyParagraph):
            raise ValueError("Expected a direct-body paragraph.")
        paragraph = body[slot]
        if paragraph.has_opaque_content or paragraph.mark_revision is not None or end > len(paragraph.text):
            raise ValueError("Paragraph is read-only or the scalar range is outside it.")
        if kind == "createStyle":
            if definition.base_style not in _paragraph_styles(doc):
                if isinstance(value, str):
                    raise ValueError("Creating a paragraph style by name requires an existing Normal paragraph style.")
                raise ValueError("Creating a style requires an existing paragraph style ID in basedOn.")
            return doc.preview([], style_edits=[StyleEdit.add(definition)]).to_docx()
        edits = [LayoutEdit.paragraph(paragraph.anchor, field, setting) for field, setting in fields.items()]
        preview = doc.preview_layout(edits)
        # Still run native guards before treating an edit as a no-op. A native
        # re-encode can change ZIP bytes even if every package part is unchanged.
        layout = paragraph.layout
        if all(layout.get(field) == setting for field, setting in fields.items()):
            return data
        return preview.to_docx()
    except (KeyError, OSError, OverflowError, TypeError) as error:
        raise ValueError("rocx could not edit this DOCX paragraph.") from error
