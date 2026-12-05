"""Direct paragraph and list controls backed by rocx edit previews.

Metadata describes stored formatting, not inherited formatting or computed
list labels. All commands edit one direct-body paragraph.
"""

from decimal import Decimal

from rocx.declarative.defaults import ParagraphDefaults
from rocx.declarative.numbering import NumberingLevel
from rocx.editor import BodyParagraph, ImportedDocument, LayoutEdit, ResourceEdit


_ALIGNMENTS = ("left", "center", "right", "both")
_INDENTS = {"leftPt": "left_indent", "rightPt": "right_indent", "firstLinePt": "first_line_indent"}
_TAB_ALIGNMENTS = ("left", "center", "right", "decimal")
_TAB_LEADERS = ("none", "dot", "hyphen", "underscore", "heavy", "middleDot")
_LISTS = ("bullet", "decimal")
_MAX_TWIPS = 2**31 - 1
_KEYS = {
    "alignment": {"alignment"},
    "indents": {"indents"},
    "setTab": {"positionPt", "alignment", "leader"},
    "removeTab": {"positionPt"},
    "startList": {"style"},
    "continueList": set(),
    "removeList": set(),
    "listLevel": {"level"},
    "restartList": set(),
}


def _twips(points):
    if type(points) not in (int, float) or not -_MAX_TWIPS / 20 <= points <= _MAX_TWIPS / 20:
        raise ValueError("Expected a point measurement within range.")
    value = Decimal(str(points)) * 20
    if value != value.to_integral_value():
        raise ValueError("Use measurements in increments of 0.05 pt.")
    return int(value)


def _paragraph(body, slot):
    return (
        body[slot]
        if type(slot) is int and 0 <= slot < len(body) and isinstance(body[slot], BodyParagraph)
        else None
    )


def _catalog(doc):
    try:
        catalog = doc.numbering_catalog
    except ValueError:
        # A malformed numbering part must not disable ordinary layout edits.
        return None
    return (
        {entry["abstract_id"]: entry for entry in catalog["abstracts"]},
        {entry["num_id"]: entry for entry in catalog["instances"]},
    )


def _reference(doc, paragraph):
    try:
        return doc.paragraph_numbering(paragraph.anchor), True
    except ValueError:
        return None, False


def _levels(catalog, reference):
    if catalog is None or reference is None:
        return None, {}
    abstracts, instances = catalog
    instance = instances.get(reference[0])
    abstract = abstracts.get(instance["abstract_id"]) if instance is not None else None
    if abstract is None or "style_link" in abstract or "num_style_link" in abstract:
        return None, {}
    overrides = {level["level"]: level for level in instance["level_overrides"]}
    levels = {
        base["level"]: overrides.get(base["level"], base)
        for base in abstract["levels"]
    }
    return instance, {index: level for index, level in levels.items() if not level["has_opaque_content"]}


def _list_info(catalog, reference):
    instance, levels = _levels(catalog, reference)
    index = reference[1] if reference else None
    style = levels.get(index, {}).get("format")
    return instance, levels, style


def _previous_list(doc, body, slot, catalog):
    previous = _paragraph(body, slot - 1)
    if previous is not None:
        reference, _ = _reference(doc, previous)
        _, _, style = _list_info(catalog, reference)
        if style in _LISTS:
            return reference, style
    return None, None


def _can_restart(instance, style):
    # A new instance may share the abstract, but must not silently drop
    # concrete replacement level definitions.
    return instance is not None and style == "decimal" and not instance["level_overrides"]


def describe_document(data: bytes) -> dict:
    return {"listTools": {"canStartList": _catalog(ImportedDocument.open(data)) is not None}}


def describe_rows(data: bytes, slots) -> dict:
    """Return direct layout and available list operations by body slot."""
    doc = ImportedDocument.open(data)
    body, catalog = doc.body, _catalog(doc)
    rows = {}
    for slot in slots:
        paragraph = _paragraph(body, slot)
        if paragraph is None:
            continue
        layout = paragraph.layout
        reference, readable = _reference(doc, paragraph)
        instance, levels, style = _list_info(catalog, reference)
        previous, previous_style = _previous_list(doc, body, slot, catalog)
        rows[slot] = {"listTools": {
            "alignment": layout.get("alignment"),
            "indents": {
                label: layout[field] / 20 if field in layout else None
                for label, field in _INDENTS.items()
            },
            "tabs": [
                {"positionPt": tab["position"] / 20, **{k: tab[k] for k in ("alignment", "leader") if k in tab}}
                for tab in layout.get("tab_stops", [])
            ],
            "list": {
                "readable": readable,
                "hasDirectList": reference is not None and reference[0] != 0,
                "style": style,
                "level": reference[1] + 1 if reference is not None and reference[0] else None,
                "levels": [index + 1 for index in sorted(levels)] if style is not None else [],
                "canRestart": _can_restart(instance, style),
                "continueStyle": previous_style if readable and previous != reference else None,
            },
        }}
    return rows


def _layout_edits(paragraph, command, options):
    if command == "alignment":
        alignment = options["alignment"]
        if alignment is not None and alignment not in _ALIGNMENTS:
            raise ValueError("Expected Left, Center, Right, Justify, or inherited alignment.")
        return [LayoutEdit.paragraph(paragraph.anchor, "alignment", alignment)]
    if command == "indents":
        indents = options["indents"]
        if type(indents) is not dict or not indents or not indents.keys() <= _INDENTS.keys():
            raise ValueError("Expected one or more paragraph indents.")
        return [
            LayoutEdit.paragraph(paragraph.anchor, _INDENTS[key], None if points is None else _twips(points))
            for key, points in indents.items()
        ]
    if command in ("setTab", "removeTab"):
        position = _twips(options["positionPt"])
        tabs = paragraph.layout.get("tab_stops", [])
        index = next((i for i, tab in enumerate(tabs) if tab["position"] == position), None)
        if command == "removeTab":
            if index is None:
                raise ValueError("No direct tab stop at this position.")
            tabs.pop(index)
        else:
            alignment, leader = options["alignment"], options["leader"]
            if alignment not in _TAB_ALIGNMENTS or leader not in _TAB_LEADERS:
                raise ValueError("Unsupported tab alignment or leader.")
            tab = {"position": position, "alignment": alignment}
            if leader != "none":
                tab["leader"] = leader
            if index is None:
                index = next((i for i, existing in enumerate(tabs) if existing["position"] > position), len(tabs))
                tabs.insert(index, tab)
            else:
                tabs[index] = tab
        return [LayoutEdit.paragraph(paragraph.anchor, "tab_stops", tabs or None)]
    return None


def _available_id(entries):
    # Leave low IDs used by standard Word template styles alone; rocx also
    # rejects a chosen ID if it has a dangling reference in the package.
    result = 1000
    while result in entries:
        result += 1
    return result


def _new_levels(style):
    return [
        NumberingLevel(
            level=i,
            format=style,
            text=("•", "◦", "▪")[i % 3] if style == "bullet" else f"%{i + 1}.",
            alignment="left",
            paragraph_format=ParagraphDefaults(left_indent=36 + 18 * i, first_line_indent=-18),
        )
        for i in range(9)
    ]


def _numbering_edits(doc, body, slot, paragraph, command, options):
    reference, readable = _reference(doc, paragraph)
    if not readable:
        raise ValueError("Cannot edit this paragraph's stored numbering reference.")
    if command == "removeList":
        if reference is None or reference[0] == 0:
            raise ValueError("There is no direct list to remove.")
        return [ResourceEdit.paragraph_numbering(paragraph.anchor, None)]

    catalog = _catalog(doc)
    if catalog is None:
        raise ValueError("Cannot edit this document's numbering catalog.")
    abstracts, instances = catalog
    instance, levels, style = _list_info(catalog, reference)
    edits = []
    if command == "startList":
        new_style = options["style"]
        if new_style not in _LISTS:
            raise ValueError("Expected a bulleted or numbered list.")
        num_id, abstract_id = _available_id(instances), _available_id(abstracts)
        edits.extend((
            ResourceEdit.add_abstract(abstract_id, _new_levels(new_style)),
            ResourceEdit.add_instance(num_id, abstract_id),
        ))
        target = (num_id, 0)
    elif command == "continueList":
        target, _ = _previous_list(doc, body, slot, catalog)
        if target is None or target == reference:
            raise ValueError("No preceding bulleted or numbered list to continue.")
    elif command == "listLevel":
        level = options["level"]
        if style is None or type(level) is not int or level - 1 not in levels:
            raise ValueError("Expected an available list level.")
        target = (reference[0], level - 1)
    else:  # restartList
        if not _can_restart(instance, style):
            raise ValueError("Restart requires a supported directly numbered paragraph.")
        num_id, level = _available_id(instances), reference[1]
        edits.append(ResourceEdit.add_instance(num_id, instance["abstract_id"]))
        edits.extend(
            ResourceEdit.instance_start(num_id, item["level"], item["start"])
            for item in instance["start_overrides"]
            if item["level"] != level
        )
        edits.append(ResourceEdit.instance_start(num_id, level, 1))
        target = (num_id, level)
    edits.append(ResourceEdit.paragraph_numbering(paragraph.anchor, target))
    return edits


def apply(data: bytes, slot, start, end, kind, value) -> bytes:
    """Validate a selected paragraph and return its native preserving preview."""
    if kind != "listTools" or type(value) is not dict or type(value.get("command")) is not str:
        raise ValueError("Expected a paragraph or list command.")
    command = value["command"]
    if command not in _KEYS or value.keys() != _KEYS[command] | {"command"}:
        raise ValueError("Unsupported paragraph or list command parameters.")
    if type(start) is not int or type(end) is not int or not 0 <= start <= end:
        raise ValueError("Expected an ordered scalar range.")
    try:
        doc = ImportedDocument.open(data)
        body = doc.body
        paragraph = _paragraph(body, slot)
        if paragraph is None:
            raise ValueError("Expected a direct-body paragraph.")
        if paragraph.has_opaque_content or paragraph.mark_revision is not None or end > len(paragraph.text):
            raise ValueError("Paragraph is read-only or the scalar range is outside it.")
        layout = _layout_edits(paragraph, command, value)
        if layout is not None:
            return doc.preview_layout(layout).to_docx()
        edits = _numbering_edits(doc, body, slot, paragraph, command, value)
        return doc.preview([], resources=edits).to_docx()
    except (KeyError, OSError, OverflowError, TypeError) as error:
        raise ValueError("rocx could not edit this DOCX paragraph.") from error
