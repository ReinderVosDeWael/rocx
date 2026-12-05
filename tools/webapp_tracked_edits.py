"""Native tracked replacements for the preserving web editor.

Call with the immutable current revision bytes and native body slot resolved
by the service, not a flattened paragraph index. The caller owns package
limits, revision/digest checks, and publishing or discarding the result.
"""

import re

from rocx.editor import BodyParagraph, ImportedDocument, ImportedRevision, ImportedRun

_INVALID_TEXT = re.compile(r"[\x00-\x1f\x85\u2028\u2029\ud800-\udfff\ufffe\uffff]")
_MAX_PASSAGE = 16 * 1024
_MAX_AUTHOR = 256


def _paragraph(doc, slot):
    body = doc.body
    if not 0 <= slot < len(body) or not isinstance(body[slot], BodyParagraph):
        raise ValueError("Expected a direct-body paragraph slot.")
    paragraph = body[slot]
    if paragraph.mark_revision is not None:
        raise ValueError("Tracked replacement does not support paragraph-mark revisions.")
    return paragraph


def _open(data, slot):
    if not isinstance(data, bytes) or type(slot) is not int or slot < 0:
        raise ValueError("Expected DOCX bytes and a direct-body paragraph slot.")
    doc = ImportedDocument.open(data)
    return doc, _paragraph(doc, slot)


def _run_text(run):
    if not isinstance(run, ImportedRun) or run.property_revision is not None:
        raise ValueError("Tracked replacement requires direct runs without formatting revisions.")
    items = run.items
    if any(item.kind != "text" for item in items):
        raise ValueError("Tracked replacement requires a text-only paragraph.")
    return "".join(item.value for item in items), len(items)


def propose(
    data: bytes, slot: int, start: int, end: int, expected_old: str, replacement: str, author: str
) -> bytes:
    """Stage one nonempty, changed replacement of a complete single-text run.

    Offsets count Unicode scalars in the native paragraph's ordinary text.
    Text must be single-line. Partial or multi-run edits, deletion-only edits,
    and formatting edits are outside this profile. Unsupported input raises
    ValueError. Only the native editor emits the revision XML.
    """
    if type(start) is not int or type(end) is not int or not 0 <= start < end:
        raise ValueError("Expected a nonempty original scalar range.")
    for text in (expected_old, replacement):
        if not isinstance(text, str) or not 1 <= len(text) <= _MAX_PASSAGE or _INVALID_TEXT.search(text):
            raise ValueError("Passage must be bounded, nonempty, single-line XML text.")
    if replacement == expected_old:
        raise ValueError("A tracked replacement must change the text.")
    if (not isinstance(author, str) or len(author) > _MAX_AUTHOR or not author.strip()
            or _INVALID_TEXT.search(author)):
        raise ValueError("Expected a bounded, nonblank, single-line revision author.")

    try:
        doc, paragraph = _open(data, slot)
        if paragraph.has_opaque_content:
            raise ValueError("Tracked replacement requires a text-only paragraph without revisions.")
        if end > len(paragraph.text) or paragraph.text[start:end] != expected_old:
            raise ValueError("Selection does not match the original text.")
        runs = paragraph.inline_structure
        parts = [_run_text(run) for run in runs]
        if "".join(text for text, _ in parts) != paragraph.text:
            raise ValueError("Could not bind the selection to direct runs.")
        offset = 0
        for run, (text, leaves) in zip(runs, parts):
            next_offset = offset + len(text)
            if offset == start and next_offset == end and leaves == 1:
                return doc.preview_tracked_text(
                    run.anchor, "replace", author, text=replacement
                ).to_docx()
            offset = next_offset
    except (OSError, KeyError) as exc:
        raise ValueError("rocx could not produce a tracked replacement.") from exc
    raise ValueError("Select one complete run with a single text element.")


def _replacement_pair(paragraph):
    wrappers = []
    for index, node in enumerate(paragraph.inline_structure):
        if isinstance(node, ImportedRevision):
            wrappers.append((index, node))
        else:
            _run_text(node)
    if len(wrappers) == 2:
        (first, deleted), (second, inserted) = wrappers
        if (
            second == first + 1 and deleted.kind == "deletion" and inserted.kind == "insertion"
            and deleted.id and inserted.id and deleted.id != inserted.id
            and deleted.author and deleted.author == inserted.author and deleted.date == inserted.date
        ):
            return deleted, inserted
    raise ValueError("Expected one adjacent tracked replacement pair in the paragraph.")


def review(data: bytes, slot: int, decision: str) -> bytes:
    """Accept or reject both wrappers of one replacement staged by propose().

    Use only on current, service-retained proposal bytes at their bound slot.
    Adjacency and matching metadata are guards, not proof of pair provenance in
    an arbitrary uploaded DOCX. Other paragraphs and parts are not reviewed.
    """
    if decision not in ("accept", "reject"):
        raise ValueError("Expected accept or reject.")
    try:
        doc, paragraph = _open(data, slot)
        deleted, inserted = _replacement_pair(paragraph)
        intermediate = doc.preview_revision(deleted.anchor, decision).to_docx()
        # Snapshot anchors expire on reopen. Resolve the surviving wrapper by ID.
        doc, paragraph = _open(intermediate, slot)
        remaining = [
            node for node in paragraph.inline_structure
            if isinstance(node, ImportedRevision) and node.kind == "insertion" and node.id == inserted.id
        ]
        if len(remaining) != 1:
            raise ValueError("Could not bind the remaining wrapper to the replacement.")
        return doc.preview_revision(remaining[0].anchor, decision).to_docx()
    except (OSError, KeyError) as exc:
        raise ValueError("rocx could not review the tracked replacement.") from exc
