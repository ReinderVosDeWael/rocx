"""Review imported DOCX through native, snapshot-scoped body anchors.

The caller validates package limits and binds the request to the current
revision. Comment definitions are inspection-only: the imported editor can
move a range for an existing definition, but cannot create a new definition.
"""

from rocx.editor import BodyParagraph, ImportedDocument, ImportedRevision, ImportedRun

_TEXT_KINDS = {"insertion", "deletion"}
_INLINE_ACTIONS = {"accept": "accept", "reject": "reject"}
_BULK_ACTIONS = {"acceptAll": "accept", "rejectAll": "reject"}
_MAX_BATCH = 64
_MAX_COMMENTS = 128
_EXCERPT = 256


def _revision_sites(paragraph):
    """Yield (metadata, anchor, text runs, mode) in paragraph order."""
    nodes = paragraph.inline_structure
    if paragraph.mark_revision is not None:
        # Native paragraph review consumes the mark and matching wrapper as a
        # unit. Never offer separate inline disposition in that paragraph.
        runs = (nodes[0].children if len(nodes) == 1 and isinstance(nodes[0], ImportedRevision)
                else nodes)
        yield paragraph.mark_revision, paragraph.anchor, runs, "paragraph"
        return
    for node in nodes:
        if isinstance(node, ImportedRevision):
            mode = "inline" if node.kind in _TEXT_KINDS else None
            yield node, node.anchor, node.children, mode
        elif isinstance(node, ImportedRun) and node.property_revision is not None:
            yield node.property_revision, node.anchor, (node,), "inline"


def _text(items):
    chunks = []
    remaining = _EXCERPT + 1
    for item in items:
        if remaining <= 0:
            break
        if item.kind == "text":
            chunk = item.value[:remaining]
        elif item.kind == "tab":
            chunk = "\t"
        elif item.kind == "break":
            chunk = "\n"
        else:
            continue
        chunks.append(chunk)
        remaining -= len(chunk)
    text = "".join(chunks)
    return text if len(text) <= _EXCERPT else text[:_EXCERPT] + "…"


def _target(slot, index):
    return f"{slot}:{index}"


def _revision_row(slot, index, site):
    revision, _, runs, mode = site
    return {
        "target": _target(slot, index),
        "kind": "paragraph " + revision.kind if mode == "paragraph" else revision.kind,
        "id": revision.id,
        "author": revision.author,
        "date": revision.date,
        "text": _text(item for run in runs if isinstance(run, ImportedRun) for item in run.items),
        "reviewable": mode is not None,
    }


def _comments(doc):
    # Entry discovery may fail independently of body inspection, e.g. on a
    # malformed related story. Do not claim there are no comments in that case.
    try:
        entries = [entry for entry in doc.entry_stories if entry.kind == "comment"]
        groups = {}
        for marker in doc.body_range_markers:
            if marker.kind in {"commentRangeStart", "commentRangeEnd"} and marker.id is not None:
                groups.setdefault(marker.id, []).append(marker)
    except (ValueError, OSError, KeyError):
        return {"comments": [], "commentCount": None}
    comments = []
    for entry in entries[:_MAX_COMMENTS]:
        markers = groups.get(entry.id, ())
        blocks = [block.inline_items for block in entry.blocks if hasattr(block, "inline_items")]
        text = "\n".join(_text(items) for items in blocks)
        comments.append({
            "id": entry.id,
            "author": entry.author,
            "date": entry.date,
            "text": text if len(text) <= _EXCERPT else text[:_EXCERPT] + "…",
            "bodyMarkers": [{"block": marker.body_index + 1, "kind": marker.kind} for marker in markers],
        })
    return {"comments": comments, "commentCount": len(entries)}


def describe_document(data):
    doc = ImportedDocument.open(data)
    available = unsupported = 0
    for paragraph in doc.body:
        if isinstance(paragraph, BodyParagraph):
            for _, _, _, mode in _revision_sites(paragraph):
                if mode is None:
                    unsupported += 1
                else:
                    available += 1
    return {"reviewTools": {
        "reviewableCount": available,
        "unsupportedCount": unsupported,
        "bulkLimit": _MAX_BATCH,
        **_comments(doc),
    }}


def describe_rows(data, slots):
    body = ImportedDocument.open(data).body
    return {
        slot: {"reviewTools": {"revisions": [
            _revision_row(slot, index, site)
            for index, site in enumerate(_revision_sites(body[slot]))
        ]}}
        for slot in slots if 0 <= slot < len(body) and isinstance(body[slot], BodyParagraph)
    }


def _stage(doc, site, action):
    _, anchor, _, mode = site
    if mode == "paragraph":
        return doc.preview_paragraph_revision(anchor, action).to_docx()
    if mode == "inline":
        return doc.preview_revision(anchor, action).to_docx()
    raise ValueError("This revision type is inspection-only.")


def _bulk_sites(doc):
    return [site for paragraph in doc.body if isinstance(paragraph, BodyParagraph)
            for site in _revision_sites(paragraph) if site[-1] is not None]


def _bulk(data, doc, action):
    sites = _bulk_sites(doc)
    if len(sites) > _MAX_BATCH:
        raise ValueError("Review batch exceeds the direct-body limit.")
    # Every native preview is private until all succeed. Reopening invalidates
    # anchors, and paragraph review can remove a block, so rediscover each time.
    while sites:
        data = _stage(doc, sites[-1], action)
        doc = ImportedDocument.open(data)
        remaining = _bulk_sites(doc)
        if len(remaining) != len(sites) - 1:
            raise ValueError("Review did not consume exactly one revision.")
        sites = remaining
    return data


def apply(data, slot, start, end, kind, value) -> bytes:
    """Review one revision on the bound body row, or all supported body sites.

    `start` and `end` are unused. Bulk deliberately excludes moves, nested
    revisions, and other stories, and fails atomically if native guards reject
    any candidate in scope.
    """
    if kind != "reviewTools" or type(value) is not dict:
        raise ValueError("Expected review tool parameters.")
    command = value.get("command")
    if not isinstance(command, str):
        raise ValueError("Expected a review command.")
    try:
        if command in _BULK_ACTIONS and value.keys() == {"command"}:
            return _bulk(data, ImportedDocument.open(data), _BULK_ACTIONS[command])
        if command in _INLINE_ACTIONS and value.keys() == {"command", "target"}:
            body_doc = ImportedDocument.open(data)
            body = body_doc.body
            target = value["target"]
            if (type(slot) is not int or not 0 <= slot < len(body)
                    or not isinstance(body[slot], BodyParagraph) or not isinstance(target, str)):
                raise ValueError("Expected a revision on a direct-body paragraph.")
            for index, site in enumerate(_revision_sites(body[slot])):
                if target == _target(slot, index):
                    return _stage(body_doc, site, _INLINE_ACTIONS[command])
            raise ValueError("Revision is no longer on this paragraph.")
    except (OSError, KeyError) as exc:
        raise ValueError("rocx could not review the requested revisions.") from exc
    raise ValueError("Unsupported review command.")
