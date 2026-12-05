"""History over CoreEdits' retained snapshots, not a durable version store.

Call both helpers with the store lock held, after sweeping expired state.
"""

from importlib import import_module


def _core():
    return import_module(".webapp_core_edits", __package__) if __package__ else import_module("webapp_core_edits")


def list_history(store, payload) -> dict:
    """List downloadable revisions newest first, including the pinned original."""
    core = _core()
    core._fields(payload, "opening", "revision")
    opening_id, revision = payload["opening"], payload["revision"]
    core._handle(opening_id)
    core._handle(revision)
    opening = store._head(opening_id, revision)
    return {
        "entries": [
            {
                "revision": key,
                "sourceSha256": opening.revisions[key].digest,
                "current": key == opening.head,
                "original": key == opening.original,
            }
            for key in reversed(opening.revisions)
        ],
    }


def restore(store, payload) -> dict:
    """Publish exact retained bytes as a fresh head if the expected head matches."""
    core = _core()
    core._fields(payload, "opening", "revision", "target")
    opening_id, revision, target = (payload[key] for key in ("opening", "revision", "target"))
    for handle in (opening_id, revision, target):
        core._handle(handle)
    opening = store._head(opening_id, revision)
    snapshot = opening.revisions.get(target)
    if snapshot is None:
        raise core.CoreEditError(404, "Committed revision is unavailable.")
    # Refresh row handles; never re-encode the retained package.
    store._publish(opening_id, opening, snapshot, core._project(snapshot.data), force=True)
    return store._model(opening_id, opening)
