"""Native edits for selected character ranges in the local DOCX editor.

The formatting adapter proves that plain run fragments can be reconstructed
losslessly. All mutations use rocx; the caller binds ranges to the revision.
Font family and point size affect the Latin slots; case conversion uses the
locale-independent Unicode mapping. Clear keeps the character style.
"""

import asyncio
import re

from rocx.editor import ImportedDocument, InlineEdit, RunTextEdit, TextRangeEdit

if __package__:
    from . import webapp_formatting as formatting
else:
    import webapp_formatting as formatting


_INVALID_FONT = re.compile(r"[\x00-\x1f\x7f-\x9f\u2028\u2029\ud800-\udfff\ufffe\uffff]")
_DIRECT_FIELDS = {
    "font", "size", "color", "bold", "italic", "underline", "strike",
    "all_caps", "small_caps", "bold_complex_script", "italic_complex_script",
    "size_complex_script", "superscript", "subscript",
}


def _command(kind, payload):
    """Return a checked command and its optional argument."""
    if kind != "textTools" or type(payload) is not dict:
        raise ValueError("Expected a text tool command.")
    command = payload.get("command")
    if command == "clear" and payload.keys() == {"command"}:
        return command, None
    if payload.keys() != {"command", "value"}:
        raise ValueError("Expected a text tool command and value.")
    value = payload["value"]
    if command == "fontFamily" and isinstance(value, str):
        if not _INVALID_FONT.search(value) and 1 <= len(value.strip()) <= 80:
            return command, value.strip()
    if command == "fontSize" and type(value) in (int, float):
        if 1 <= value <= 1638 and (value * 2) % 1 == 0:
            return command, value
    if command in ("underline", "strike") and type(value) is bool:
        return command, value
    if command == "color" and isinstance(value, str) and re.fullmatch(r"#[0-9a-fA-F]{6}", value):
        return command, tuple(bytes.fromhex(value[1:]))
    if command == "script" and value in ("superscript", "subscript", "baseline"):
        return command, value
    if command == "changeCase" and value in ("upper", "lower"):
        return command, value
    raise ValueError("Unsupported text tool or invalid value.")


def _properties(command, value):
    if command == "fontFamily":
        return {"font": value}, {"font"}
    if command == "fontSize":
        return {"size": value}, {"size"}
    if command == "underline":
        return {"underline": "single" if value else "none"}, {"underline"}
    if command == "script":
        setting = {"superscript": False, "subscript": False} if value == "baseline" else {value: True}
        return setting, {"superscript", "subscript"}
    if command == "clear":
        return {}, _DIRECT_FIELDS
    return {command: value}, {command}


def _selected(originals, start, end):
    offset = 0
    for index, run in enumerate(originals):
        left, right = max(0, start - offset), min(len(run.text), end - offset)
        if left < right:
            yield index, offset, left, right
        offset += len(run.text)
        if offset >= end:
            break


def _change_case(data, doc, paragraph, originals, start, end, value):
    convert = str.upper if value == "upper" else str.lower
    original = paragraph.text[start:end]
    converted = convert(original)
    if converted == original:
        return data
    edits, position = [], 0
    for index, offset, left, right in _selected(originals, start, end):
        fragment = originals[index].text[left:right]
        # Convert the entire passage for contextual case mappings (e.g. Greek
        # final sigma), then distribute expansions back to their original runs.
        size = sum(len(convert(char)) for char in fragment)
        replacement = converted[position:position + size]
        position += size
        if fragment != replacement:
            edits.append(TextRangeEdit(paragraph.anchor, offset + left, offset + right, replacement))
    formatting._require(position == len(converted))
    return doc.preview([], text_ranges=edits).to_docx()


def _patch(anchor, before, after):
    settings = {key: value for key, value in after.items() if before.get(key) != value}
    cleared = before.keys() - after.keys()
    vertical = {"superscript", "subscript"}
    if cleared & vertical:
        cleared -= vertical
        if not after.keys() & vertical:
            cleared.add("vertical_alignment")
    return InlineEdit.patch_format(anchor, clear=sorted(cleared), **settings)


def _rewrite_runs(doc, slot, runs, originals, whole, splits):
    resolved = asyncio.run(formatting._resolve_splits(splits)) if splits else {}
    # Keep the original run container; native whole-inline replacement does
    # not allow discarding every property that the independent guard models.
    shrink = [RunTextEdit(runs[i].anchor, parts[0][0]) for i, parts in splits.items()]
    output = doc.preview([], inline_edits=whole, run_text=shrink).to_docx()
    if not splits:
        return output
    texts = [splits[i][0][0] if i in splits else run.text for i, run in enumerate(originals)]
    after = {i: i for i in splits}
    # Each transaction takes only one action per original anchor. Reopen once
    # per fragment layer, and update expected text and indexes before the next.
    for layer in range(1, max(map(len, splits.values()))):
        doc = ImportedDocument.open(output)
        _, current = formatting._native_slot(doc, slot, texts)
        pending = [(after[i], parts[layer], splits[i][layer][0])
                   for i, parts in resolved.items() if layer < len(parts)]
        edits = [InlineEdit.insert_after(current[i].anchor, part) for i, part, _ in pending]
        output = doc.preview([], inline_edits=edits).to_docx()
        for i, _, text in reversed(pending):
            texts.insert(i + 1, text)
        inserted = {i for i, _, _ in pending}
        after = {key: i + sum(position <= i for position in inserted) for key, i in after.items()}

    first_changed = [i for i, parts in splits.items() if originals[i].direct != parts[0][1]]
    if first_changed:
        doc = ImportedDocument.open(output)
        _, current = formatting._native_slot(doc, slot, texts)
        edits = [
            _patch(current[after[i] - len(splits[i]) + 1].anchor, originals[i].direct, splits[i][0][1])
            for i in first_changed
        ]
        output = doc.preview([], inline_edits=edits).to_docx()
    return output


def apply(data, slot, start, end, kind, value) -> bytes:
    """Apply a text tool to one nonempty direct-body scalar range."""
    command, value = _command(kind, value)
    if any(type(part) is not int for part in (slot, start, end)) or not 0 <= start < end:
        raise ValueError("Expected a nonempty ordered scalar range.")
    try:
        paragraphs, _ = formatting._inspect(data, {slot})
        formatting._require(slot in paragraphs)
        originals = paragraphs[slot].runs
        doc = ImportedDocument.open(data)
        paragraph, runs = formatting._native_slot(doc, slot, [run.text for run in originals])
        formatting._require(end <= len(paragraph.text))
        if command == "changeCase":
            return _change_case(data, doc, paragraph, originals, start, end, value)
        settings, owned = _properties(command, value)
        whole, splits = [], {}
        for i, _, left, right in _selected(originals, start, end):
            run = originals[i]
            direct = {key: stored for key, stored in run.direct.items() if key not in owned}
            direct.update(settings)
            if run.direct == direct:
                continue
            if left == 0 and right == len(run.text):
                whole.append(_patch(runs[i].anchor, run.direct, direct))
            else:
                formatting._require(not runs[i].has_opaque_formatting)
                splits[i] = [(text, props) for text, props in (
                    (run.text[:left], run.direct), (run.text[left:right], direct),
                    (run.text[right:], run.direct),
                ) if text]
        return _rewrite_runs(doc, slot, runs, originals, whole, splits) if whole or splits else data
    except (KeyError, OSError, OverflowError, TypeError) as error:
        raise ValueError("rocx cannot edit this selection safely.") from error


def describe_rows(data, slots):
    """Report direct display values only; omitted fields may be inherited."""
    try:
        rows, _ = formatting._inspect(data, set(slots))
    except ValueError:
        return {}
    result = {}
    for slot, row in rows.items():
        offset = 0
        spans = []
        for run in row.runs:
            direct = run.direct
            end = offset + len(run.text)
            span = {"start": offset, "end": end}
            for key, prop in (
                ("fontFamily", "font"), ("fontSize", "size"), ("underline", "underline"),
                ("strike", "strike"),
            ):
                if prop in direct:
                    span[key] = direct[prop]
            if "color" in direct:
                span["color"] = "#" + bytes(direct["color"]).hex()
            if "superscript" in direct or "subscript" in direct:
                span["script"] = next(
                    (prop for prop in ("superscript", "subscript") if direct.get(prop)), "baseline",
                )
            spans.append(span)
            offset = end
        result[slot] = {"textTools": {"spans": spans}}
    return result
