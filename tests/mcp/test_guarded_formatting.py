"""Exercise the source-bound formatting profile through installed MCP."""

import runpy
from xml.etree import ElementTree

from docx.oxml.ns import qn
import pytest

from test_stdio import ROOT, anyio_backend, call, digest, failure, launch, oracle, parts

pytestmark = pytest.mark.anyio


def fixture(tmp_path):
    source = tmp_path / "guarded.docx"
    generate = runpy.run_path(str(ROOT / "javascript/tests/parity/editor.py"))
    generate["generate_guarded_format"](source)
    return source


async def open_body(client, source):
    document = (await call(client, "open_document", path=source.name))["document"]
    data = await call(client, "inspect_document", document=document, view={"kind": "body"})
    return document, data["body"]


def view(row):
    return dict(kind="guarded-formatting", anchor=row["anchor"])


def edit(row, start, end, kind, value):
    return dict(kind="edit-guarded-formatting", anchor=row["anchor"], start=start, end=end,
                edit=dict(kind=kind, value=value))


async def test_guarded_formatting_readback_and_exact_preview(launch, tmp_path):
    source = fixture(tmp_path)
    original = source.read_bytes()
    async with launch() as client:
        document, rows = await open_body(client, source)
        rich = (await call(client, "inspect_document", document=document, view=view(rows[0])))["value"]
        assert rich["style_id"] == "GuardedHeading"
        assert [(r["text"], r["bold"], r["italic"]) for r in rich["runs"]] == [
            (" 🌱A ", False, False), ("xyz", False, True),
        ]
        run = rich["runs"][0]["direct"]
        assert (run["bold"], run["font"], run["superscript"], run["subscript"]) == (
            False, "Arial", False, False,
        )
        value = (await call(client, "inspect_document", document=document, view=view(rows[1])))["value"]
        assert value["style_id"] == "Normal"
        assert value["runs"][0]["underline_token"] == "thick"
        assert value["runs"][0]["direct"]["underline"] is None
        for case, operation in [
            ("whole-bold", edit(rows[1], 0, 13, "bold", True)),
            ("partial-italic", edit(rows[0], 1, 5, "italic", True)),
            ("heading", edit(rows[0], 0, 0, "paragraph-style", "Heading2")),
        ]:
            expected = oracle(tmp_path / f"native-{case}.docx", "guarded-formatting", source, case)
            staged = await call(client, "preview_edits", document=document, operation=operation)
            assert staged["output_snapshot"] == digest(expected)
            output = tmp_path / f"mcp-{case}.docx"
            await call(client, "save_copy", document=document, preview=staged["preview"], output=output.name)
            assert output.read_bytes() == expected
            if case == "whole-bold":
                package = parts(output)
                before = parts(source)
                body = ElementTree.fromstring(package.pop("word/document.xml"))
                before.pop("word/document.xml")
                assert package == before
                assert [node.get(qn("w:val")) for node in body.iter(qn("w:u"))] == ["thick"]
        noop = await call(client, "preview_edits", document=document,
                          operation=edit(rows[0], 0, 1, "bold", False))
        assert noop == dict(document=document, preview=None, output_snapshot=None, changes=None)
        assert source.read_bytes() == original


async def test_guarded_formatting_rejects_unproved_ranges_and_anchors(launch, tmp_path):
    source = fixture(tmp_path)
    original = source.read_bytes()
    async with launch() as client:
        document, rows = await open_body(client, source)
        other, _ = await open_body(client, source)
        await failure(client, "inspect_document", "wrong_owner", document=other, view=view(rows[0]))
        await failure(client, "preview_edits", "wrong_owner", document=other,
                      operation=edit(rows[0], 0, 1, "bold", True))
        for row in rows[2:4]:
            assert (await call(client, "inspect_document", document=document, view=view(row)))["value"] is None
        for operation in [
            edit(rows[1], 6, 7, "bold", True),
            edit(rows[2], 0, 1, "bold", True),
            edit(rows[3], 0, 1, "bold", True),
            edit(rows[0], 1, 0, "bold", True),
            edit(rows[0], 0, 8, "italic", True),
            edit(rows[0], 1, 1, "bold", True),
            edit(rows[0], 0, 0, "paragraph-style", "Title"),
        ]:
            await failure(client, "preview_edits", "rejected_batch", document=document, operation=operation)
        assert source.read_bytes() == original
