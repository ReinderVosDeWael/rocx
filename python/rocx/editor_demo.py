"""Bounded text-copy operations, separate from the exact-preserving editor.

The flattened model omits formatting, drawings and other stories. It cannot
name a source range. Use :mod:`rocx.editor` to inspect and edit original bytes.
"""

from typing import TypedDict

from . import _native


class TextModel(TypedDict):
    """Editable title and ordered, unstyled body paragraphs."""

    title: str
    paragraphs: list[str]


def sample() -> TextModel:
    """Return the built-in seed-library proposal."""
    return _native.editor_demo_sample()


def open_docx(data: bytes) -> TextModel:
    """Project the main story's body and table-cell paragraphs in XML order."""
    return _native.editor_demo_open_docx(data)


def export_docx(model: TextModel) -> bytes:
    """Create a new formatted DOCX, not a revision of the original."""
    return _native.editor_demo_export_docx(model)


def preserving_leading_title(data: bytes) -> bool:
    """Check the preserving envelope and direct leading Title metadata."""
    return _native.editor_demo_preserving_leading_title(data)


def same_package_payloads(left: bytes, right: bytes) -> bool:
    """Compare member names and uncompressed bytes under preserving limits."""
    return _native.editor_demo_same_package_payloads(left, right)
