"""Dispatch web toolbar commands to their native DOCX adapters."""

from importlib import import_module


_MODULES = {
    "textTools": "webapp_text_tools",
    "listTools": "webapp_list_tools",
    "insertTools": "webapp_insert_tools",
    "reviewTools": "webapp_review_tools",
    "objectTools": "webapp_object_tools",
}
KINDS = frozenset(_MODULES)


def _module(kind):
    if kind not in KINDS:
        raise ValueError("Unknown toolbar command family.")
    name = _MODULES[kind]
    return import_module(f"{__package__}.{name}" if __package__ else name)


def apply(data, slot, start, end, kind, value):
    if not isinstance(value, dict):
        raise ValueError("Expected toolbar command parameters.")
    return _module(kind).apply(data, slot, start, end, kind, value)


def describe_document(data):
    result = {}
    for family in _MODULES:
        describe = getattr(_module(family), "describe_document", None)
        if describe:
            result.update(describe(data))
    return result


def describe_rows(data, slots):
    slots = tuple(slots)
    result = {slot: {} for slot in slots}
    for family in _MODULES:
        describe = getattr(_module(family), "describe_rows", None)
        if describe:
            for slot, properties in describe(data, slots).items():
                if slot in result:
                    result[slot].update(properties)
    return result
