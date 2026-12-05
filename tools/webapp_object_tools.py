"""Preserving edits on direct-body object slots, not scalar text targets.

The caller bounds the package and binds each row handle to the physical body
slot of the current revision. Do not use objectTools metadata to grant any
text-selection or paragraph-formatting eligibility.
"""

import re

from rocx.editor import (
    BodyParagraph,
    BodyTable,
    ImportedCellParagraph,
    ImportedDocument,
    ImportedHyperlink,
    ImportedRun,
    ImportedTableCell,
    ImportedTableRow,
    InlineEdit,
    TableStructureEdit,
)


_NATIVE_ERRORS = (ValueError, KeyError, OSError, OverflowError, TypeError)
# Each eligibility probe stages an in-memory transaction over the opening.
_PROBE_LIMIT = 48
_TEXT_LIMIT = 250
_INVALID_TEXT = re.compile(r"[\x00-\x1f\x7f-\x9f\u2028\u2029\ud800-\udfff\ufffe\uffff]")

_APPEND_ROW = "appendTableRow"
_APPEND_COLUMN = "appendTableColumn"
_REMOVE_ROW = "removeEmptyTableRow"
_REMOVE_COLUMN = "removeEmptyTableColumn"
_LAYOUT = "setTableLayout"
_ALT_TEXT = "setImageAltText"
_TOOLTIP = "setLinkTooltip"


def _empty_cell(cell):
    """Never offer removal for a cell containing even whitespace text."""
    blocks = cell.blocks
    return (
        cell.grid_span in (None, 1)
        and cell.vertical_merge is None
        and len(blocks) == 1
        and isinstance(blocks[0], ImportedCellParagraph)
        and all(
            isinstance(run, ImportedRun)
            and run.drawing is None
            and run.property_revision is None
            and not run.has_opaque_formatting
            and not run.format
            and all(item.kind == "text" and item.value == "" for item in run.items)
            for run in blocks[0].inline_structure
        )
    )


def _objects(block):
    """Yield (row metadata, anchor, {command: native-validation argument})."""
    if isinstance(block, BodyTable):
        rows = block.children
        cols = len(block.grid_widths)
        if not rows or not cols or any(not isinstance(row, ImportedTableRow) for row in rows):
            return
        cells = [row.children for row in rows]
        if any(len(row) != cols or any(not isinstance(cell, ImportedTableCell) for cell in row)
               for row in cells):
            return
        layout = block.layout
        commands = {
            _APPEND_ROW: len(rows), _APPEND_COLUMN: cols,
            _LAYOUT: "autofit" if layout == "fixed" else "fixed",
        }
        if len(rows) > 1 and all(_empty_cell(cell) for cell in cells[-1]):
            commands[_REMOVE_ROW] = len(rows) - 1
        if cols > 1 and all(_empty_cell(row[-1]) for row in cells):
            commands[_REMOVE_COLUMN] = cols - 1
        yield {"kind": "table", "rows": len(rows), "columns": cols, "layout": layout}, block.anchor, commands
    elif isinstance(block, BodyParagraph) and block.mark_revision is None:
        for target, node in enumerate(block.inline_structure):
            if isinstance(node, ImportedRun) and node.property_revision is None:
                drawing = node.drawing
                if (drawing is not None and drawing.kind == "image" and drawing.placement == "inline"
                        and drawing.relationship_id):
                    yield {
                        "kind": "image", "target": target, "altText": drawing.description,
                    }, node.anchor, {_ALT_TEXT: drawing.description}
            elif isinstance(node, ImportedHyperlink):
                yield {
                    "kind": "link", "target": target, "tooltip": node.tooltip,
                }, node.anchor, {_TOOLTIP: node.tooltip}


_TABLE_EDITS = {
    _APPEND_ROW: TableStructureEdit.insert_row,
    _APPEND_COLUMN: TableStructureEdit.insert_column,
    _REMOVE_ROW: TableStructureEdit.remove_row,
    _REMOVE_COLUMN: TableStructureEdit.remove_column,
    _LAYOUT: TableStructureEdit.layout,
}
_INLINE_EDITS = {
    _ALT_TEXT: InlineEdit.set_drawing_description,
    _TOOLTIP: InlineEdit.hyperlink_tooltip,
}


def _preview(doc, anchor, command, argument):
    if command in _TABLE_EDITS:
        return doc.preview([], table_structure=[_TABLE_EDITS[command](anchor, argument)])
    return doc.preview([], inline_edits=[_INLINE_EDITS[command](anchor, argument)])


def _open(data):
    try:
        doc = ImportedDocument.open(data)
        return doc, doc.body
    except _NATIVE_ERRORS as error:
        raise ValueError("rocx could not inspect this DOCX.") from error


def describe_rows(data: bytes, slots) -> dict:
    """Describe probed operations by native body slot, including placeholders.

    Read-only or unsupported blocks have no objectTools metadata. Stop probing
    after a bounded number of attempts; an unprobed command is not advertised.
    """
    doc, body = _open(data)
    remaining = _PROBE_LIMIT
    result = {}
    for slot in slots:
        if type(slot) is not int or not 0 <= slot < len(body):
            continue
        tools = []
        for metadata, anchor, commands in _objects(body[slot]):
            supported = []
            for command, argument in commands.items():
                if not remaining:
                    break
                remaining -= 1
                try:
                    _preview(doc, anchor, command, argument)
                except _NATIVE_ERRORS:
                    continue
                supported.append(command)
            if supported:
                tools.append({**metadata, "commands": supported})
            if not remaining:
                break
        if tools:
            result[slot] = {"objectTools": tools}
        if not remaining:
            break
    return result


def apply(data: bytes, slot, start, end, kind, value) -> bytes:
    """Apply one structural operation; (0, 0) is a sentinel, not a text range."""
    if (kind != "objectTools" or type(slot) is not int or type(start) is not int
            or type(end) is not int or (start, end) != (0, 0) or type(value) is not dict):
        raise ValueError("Expected an object command on a body slot without a text range.")
    command = value.get("command")
    if not isinstance(command, str) or command not in _TABLE_EDITS.keys() | _INLINE_EDITS.keys():
        raise ValueError("Unsupported object command.")
    keys = {"command"}
    if command in _INLINE_EDITS:
        keys.update({"target", "text"})
        argument = value.get("text")
        if (type(value.get("target")) is not int or not isinstance(argument, str)
                or len(argument) > _TEXT_LIMIT or _INVALID_TEXT.search(argument)):
            raise ValueError("Expected an inline object and bounded single-line text.")
        argument = argument or None
    elif command == _LAYOUT:
        keys.add("layout")
        argument = value.get("layout")
        if argument not in ("fixed", "autofit"):
            raise ValueError("Expected fixed or autofit table layout.")
    if value.keys() != keys:
        raise ValueError("Unexpected object command fields.")

    doc, body = _open(data)
    if 0 <= slot < len(body):
        for metadata, anchor, commands in _objects(body[slot]):
            if metadata.get("target") != value.get("target") or command not in commands:
                continue
            if command in _TABLE_EDITS and command != _LAYOUT:
                argument = commands[command]
            try:
                preview = _preview(doc, anchor, command, argument)
                if ((command == _LAYOUT and argument == metadata["layout"])
                        or (command in _INLINE_EDITS and argument == commands[command])):
                    return data
                return preview.to_docx()
            except _NATIVE_ERRORS as error:
                raise ValueError("rocx could not edit this object.") from error
    raise ValueError("Object command is not supported on this body slot.")
