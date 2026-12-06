"""Check packed consumer output: exact Rust ZIP bytes, readback, and OPC/schema."""

import argparse
import asyncio
import io
import zipfile
from pathlib import Path

import docx

from check_examples import (
    CATALOG_SUFFIXES,
    exact_bytes,
    verify_catalog_readback,
    verify_javascript_workflow,
    verify_plain_workflow,
)
from validate_ooxml import Validator, default_directory

RUNTIMES = ("node", "browser-dev", "browser")
PORTABLE_ORACLES = (
    "text-layout", "linked-styles", "numbering-replacements", "drawings", "pictures",
    "tables", "tables-auto", "tables-layout",
    "fresh", "override", "edited", "structured",
)
EDITOR_OUTPUTS = ("body", "cell", "mixedBody", "noop", "removal", "range", "points", "shared", "local",
                  "firstShared", "firstLocal", "relocated-out", "mixed", "mixedShared",
                  "blocks", "inline", "runFormatting", "formatOwners", "tableStructure", "tableNodes", "physicalTables",
                  "styleEdits", "styleCreate", "styleRetarget", "controlEdits",
                  "controlWrapped", "controlUnwrapped", "guardedWorkflow", "richControls", "richUnwrapped",
                  "tracked", "reviewed", "moved", "moveAccepted", "boldChange", "boldAccepted", "boldRejected",
                  "paraInsert", "paraInsertAccepted", "paraInsertRejected", "paraDelete", "paraDeleteAccepted",
                  "paraDeleteRejected", "combined", "numberingEdits", "styleOwnedList", "fieldsRanges", "fieldBatch", "layout",
                  "sectionSplit", "sectionMerge", "storyShared", "structuralResources", "physicalResources",
                   "linkedNumbering", "linkedMixed", "textCopy", "guardedFormat", "guardedWhole")


def compare_file(path: Path, reference: bytes, *, language: str) -> tuple[bytes, str]:
    data = path.read_bytes()
    try:
        return data, exact_bytes(reference, data, language=language)
    except Exception as error:
        raise AssertionError(f"{path}: {error}") from error


def verify_file(validator: Validator, path: Path, reference: bytes, *, language: str) -> bytes:
    data, digest = compare_file(path, reference, language=language)
    try:
        parts = validator.validate(path)
    except Exception as error:
        raise AssertionError(f"{path}: {error}") from error
    print(f"{path.name} ({path.parent.name}): {len(data)} bytes; SHA-256 {digest}; "
          f"{len(parts)} schema-covered parts and OPC relationships")
    return data


def verify_catalog(validator: Validator, parity: Path) -> None:
    references = parity / "catalog-references"
    catalogs = [
        ("rust", references, "all_features-rust"),
        ("python", references, "all_features-python"),
        *((runtime, parity / runtime, "catalog") for runtime in RUNTIMES),
    ]
    for _, directory, stem in catalogs:
        expected = {f"{stem}{suffix}" for suffix in CATALOG_SUFFIXES}
        actual = {path.name for path in directory.glob(f"{stem}*.docx")}
        assert actual == expected, (
            f"{directory / stem}: missing={sorted(expected - actual)}, "
            f"unexpected={sorted(actual - expected)}"
        )

    paths = {suffix: references / f"all_features-rust{suffix}" for suffix in CATALOG_SUFFIXES}
    native = {suffix: path.read_bytes() for suffix, path in paths.items()}
    for language, directory, stem in catalogs[1:]:
        for suffix, reference in native.items():
            path = directory / f"{stem}{suffix}"
            data, digest = compare_file(path, reference, language=language)
            print(f"{path}: byte-identical to Rust; {len(data)} bytes; SHA-256 {digest}")

    # Both validators depend on the package bytes, not on the producing runtime.
    # Qualify the same snapshots compared above; no other checker need have run.
    for suffix, path in paths.items():
        try:
            parts = validator.validate(native[suffix])
        except Exception as error:
            raise AssertionError(f"{path}: {error}") from error
        print(f"{path}: {len(parts)} schema-covered parts and OPC relationships")
    verify_catalog_readback(native)
    print("Rust catalog references: independent python-docx and untouched-part checks passed")


def verify_focused(validator: Validator, parity: Path) -> None:
    for name in PORTABLE_ORACLES:
        path = parity / "rust" / f"{name}.docx"
        reference = path.read_bytes()
        verify_file(validator, path, reference, language="Rust")
        for runtime in RUNTIMES:
            verify_file(validator, parity / runtime / path.name, reference, language=runtime)
    # Focused owner suites already compare the installed bytes to these files.
    # The unparsed cases deliberately exercise non-date core metadata; the
    # validator checks covered document parts and OPC, not W3CDTF date text.
    timestamps = (f"{kind}-{mode}" for kind in ("fractional", "offset", "unparsed")
                  for mode in ("snapshot", "override", "template"))
    for name in ("image-path", *timestamps):
        path = parity / "rust" / f"{name}.docx"
        verify_file(validator, path, path.read_bytes(), language="Rust")


def verify_declarative(validator: Validator, parity: Path, workflow: bytes) -> None:
    record = (parity / "node" / "declarative-record.docx").read_bytes()
    for runtime in RUNTIMES:
        directory = parity / runtime
        verify_file(validator, directory / "legacy-workflow.docx", workflow, language=runtime)
        for name in ("declarative-record", "declarative"):
            verify_file(validator, directory / f"{name}.docx", record, language=runtime)


def verify_plain(validator: Validator, parity: Path) -> None:
    reference = (parity / "rust" / "plain.docx").read_bytes()
    for language in ("rust", "python", "node"):
        data = verify_file(validator, parity / language / "plain.docx", reference, language=language)
        verify_plain_workflow(data)


async def python_mixed_body(source: Path, output: Path) -> None:
    from rocx import declarative as d
    from rocx.editor import CellAlignmentEdit, ImportedDocument, ParagraphInsertion

    doc = ImportedDocument.open(source.read_bytes())
    paragraph = await d.Paragraph(text="inserted paragraph").resolve()
    preview = doc.preview(
        [],
        paragraph_insertions=[ParagraphInsertion(doc.body[0].anchor, paragraph)],
        cell_alignments=[CellAlignmentEdit(doc.body[5].anchor, 0, 0, "center")],
        run_removals=[doc.body[2].inline_structure[0].anchor],
    )
    assert preview.paragraph_insertions == [0]
    assert [(c.body_index, c.row_index, c.cell_index) for c in preview.cell_alignment_changes] == [(5, 0, 0)]
    assert [(r.body_index, r.inline_index, r.before) for r in preview.run_removals] == [(2, 0, "unset alignment")]
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_bytes(preview.to_docx())


async def python_blocks(source: Path) -> bytes:
    from rocx import declarative as d
    from rocx.editor import BlockEdit, ImportedDocument

    doc = ImportedDocument.open(source.read_bytes())
    p = await d.Paragraph(text="inserted paragraph").resolve()
    table = await d.Table([d.TableRow([d.TableCell([d.Paragraph(text=t)]) for t in ("next A", "next B")])]).resolve()
    batch = doc.preview([], block_edits=[
        BlockEdit.keep_with_next(doc.body[0].anchor, False),
        BlockEdit.replace(doc.body[1].anchor, p),
        BlockEdit.replace_section(doc.body[4].anchor, [p, p, table]),
    ])
    assert batch.block_changes == [0, 1, 4]
    intermediate = ImportedDocument.open(batch.to_docx())
    return intermediate.preview([], block_edits=[BlockEdit.remove(intermediate.body[5].anchor)]).to_docx()


async def python_table_structure(source: Path, output: Path) -> None:
    from rocx import declarative as d
    from rocx.editor import ImportedDocument, TableStructureEdit as E

    data = source.read_bytes()
    paragraph = await d.Paragraph(text="inserted paragraph").resolve()
    nested = await d.Table([d.TableRow([
        d.TableCell([d.Paragraph(text=t)]) for t in ("next A", "next B")
    ])]).resolve()
    for build in (lambda a: E.layout(a, None), lambda a: E.layout(a, "autofit"),
                  lambda a: E.insert_row(a, 1), lambda a: E.remove_row(a, 1),
                  lambda a: E.insert_column(a, 1), lambda a: E.remove_column(a, 1),
                  lambda a: E.insert_cell(a, 0, 1), lambda a: E.remove_cell(a, 0, 1),
                  lambda a: E.replace_cell(a, 0, 1, [paragraph, nested])):
        doc = ImportedDocument.open(data)
        data = doc.preview([], table_structure=[build(doc.body[5].anchor)]).to_docx()
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_bytes(data)


async def python_table_nodes(source: Path) -> bytes:
    from rocx import declarative as d
    from rocx.editor import ImportedDocument, ParagraphAlignmentEdit, TableStructureEdit as E

    doc = ImportedDocument.open(source.read_bytes())
    pair = await d.Table([d.TableRow([d.TableCell([d.Paragraph(text=t)]) for t in ("next A","next B")])]).resolve()
    single = await d.Table([d.TableRow([d.TableCell([d.Paragraph(text="cell")], margins=d.CellMargins(top=4.5))],
                                       repeat_header=False)], alignment="center").resolve()
    data = doc.preview([ParagraphAlignmentEdit(doc.body[2].anchor, "right")], table_structure=[
        E.replace_node(doc.body[0].anchor, pair), E.remove_table(doc.body[1].anchor)]).to_docx()
    for build in (lambda a: [E.replace_node(a, pair, row=0)],
                  lambda a: [E.replace_node(a, single, row=0, cell=1)],
                  lambda a: [E.patch_property(a,"alignment",single), E.patch_property(a,"repeatHeader",single,row=0),
                             E.patch_property(a,"margin.top",single,row=0,cell=0)]):
        doc = ImportedDocument.open(data)
        data = doc.preview([], table_structure=build(doc.body[0].anchor)).to_docx()
    return data


def python_combined(source: Path) -> bytes:
    from rocx import declarative as d
    from rocx.editor import BlockEdit, ImportedDocument, ResourceEdit, StyleEdit, TextRangeEdit

    original = source.read_bytes()
    doc = ImportedDocument.open(original)
    preview = doc.preview(
        [], text_ranges=[TextRangeEdit(doc.body[1].anchor, 0, 1, "X")],
        block_edits=[BlockEdit.keep_with_next(doc.body[4].anchor, True),
                     BlockEdit.paragraph_flag(doc.body[4].anchor, "page_break_before", False),
                     BlockEdit.section_flag(doc.body[4].anchor, "title_page", True),
                     BlockEdit.section_type(doc.body[0].anchor, "continuous")],
        style_edits=[StyleEdit.add(d.NumberingStyleDefinition("Batch List", 702))],
        resources=[ResourceEdit.document_default("tabStops", [(720, "right", "dot")]),
                   ResourceEdit.core_title("Combined editor"), ResourceEdit.metadata("subject", "Batch resources"),
                   ResourceEdit.document_default("bold", False), ResourceEdit.add_instance(702,701),
                   ResourceEdit.add_abstract(701,[d.NumberingLevel()])],
    )
    assert preview.block_changes == [0, 4, 4, 4]
    assert [(c.body_index, c.before, c.after) for c in preview.run_text_changes] == [
        (1, "unset alignment", "Xnset alignment")]
    data = preview.to_docx()
    readback = docx.Document(io.BytesIO(data))
    assert readback.paragraphs[1].text == "Xnset alignment"
    assert readback.paragraphs[4].text == "next section"
    assert readback.paragraphs[4].paragraph_format.keep_with_next is True
    assert readback.paragraphs[4].paragraph_format.page_break_before is False
    assert readback.sections[1].different_first_page_header_footer is True
    assert readback.core_properties.title == "Combined editor"
    with zipfile.ZipFile(io.BytesIO(original)) as before, zipfile.ZipFile(io.BytesIO(data)) as after:
        assert set(before.namelist()) == set(after.namelist())
        assert {p for p in before.namelist() if before.read(p) != after.read(p)} == {
            "word/document.xml", "docProps/core.xml", "word/styles.xml", "word/numbering.xml"}
    return data


async def python_physical_tables(source: Path) -> bytes:
    from rocx import declarative as d
    from rocx.editor import ImportedDocument, TableStructureEdit as E
    data = source.read_bytes()
    linked=await d.Paragraph(children=[d.Hyperlink("https://example.invalid/physical-cell",[d.TextRun("Footer link")])]).resolve()
    for owner, depth, edit in [(None,1,lambda a:E.insert_row(a,1)),
                               ("word/footer1.xml",1,lambda a:E.layout(a,"fixed")),
                               ("word/footer1.xml",1,lambda a:E.replace_cell(a,0,0,[linked])),
                               ("word/comments.xml",0,lambda a:E.patch_property(a,"width",None,column=0))]:
        doc=ImportedDocument.open(data)
        t=next(t for t in doc.part_tables(owner) if t.depth==depth)
        data=doc.edit_part_tables(t.part_name,[edit(t.anchor)])
    return data


def verify_editor(validator: Validator, parity: Path) -> None:
    reference = parity / "rust" / "editor"
    for name in ("base", "relocated", "range-source", "styles-source", "control-source",
                 "table-layout", "layout-source", "physical-table-source", "format-owners-source",
                 "control-choice-source", "paired-source", "rich-control-source", "field-batch-source",
                 "numbering-linked", "linked-mixed-source"):
        path = reference / f"{name}.docx"
        print(f"editor/{path.name}: {len(validator.validate(path))} schema-covered parts and OPC relationships")
    assert {p.name for p in reference.glob("native-*.docx")} == {f"native-{n}.docx" for n in EDITOR_OUTPUTS}
    for name in EDITOR_OUTPUTS:
        path = reference / f"native-{name}.docx"
        data = path.read_bytes()
        verify_file(validator, path, data, language="Rust")
        if name == "tableStructure":
            python = parity / "python" / "editor" / "tableStructure.docx"
            asyncio.run(python_table_structure(reference / "native-body.docx", python))
            verify_file(validator, python, data, language="Python")
        if name == "tableNodes":
            python = parity / "python" / "editor" / "tableNodes.docx"
            python.parent.mkdir(parents=True, exist_ok=True)
            python.write_bytes(asyncio.run(python_table_nodes(reference / "table-layout.docx")))
            verify_file(validator, python, data, language="Python")
        if name == "physicalTables":
            python=parity/"python"/"editor"/"physicalTables.docx"
            python.parent.mkdir(parents=True,exist_ok=True)
            python.write_bytes(asyncio.run(python_physical_tables(reference / "physical-table-source.docx")))
            verify_file(validator,python,data,language="Python")
        if name == "blocks":
            python = parity / "python" / "editor" / "blocks.docx"
            python.parent.mkdir(parents=True, exist_ok=True)
            python.write_bytes(asyncio.run(python_blocks(reference / "base.docx")))
            verify_file(validator, python, data, language="Python")
        if name == "combined":
            python = parity / "python" / "editor" / "combined.docx"
            python.parent.mkdir(parents=True, exist_ok=True)
            python.write_bytes(python_combined(reference / "base.docx"))
            verify_file(validator, python, data, language="Python")
        if name == "mixedBody":
            python = parity / "python" / "editor" / "mixedBody.docx"
            asyncio.run(python_mixed_body(reference / "native-body.docx", python))
            verify_file(validator, python, data, language="Python")
        for runtime in RUNTIMES:
            verify_file(validator, parity / runtime / "editor" / f"{name}.docx", data, language=runtime)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output_dir", type=Path)
    args = parser.parse_args()
    reference = (args.output_dir / "rust.docx").read_bytes()
    validator = Validator(default_directory())
    for name in ("rust", "python", *RUNTIMES):
        path = args.output_dir / f"{name}.docx"
        verify_javascript_workflow(verify_file(validator, path, reference, language=name), standalone=True)
    parity = args.output_dir / "parity"
    for name in ("imported-editor.docx", "no-margins.docx"):
        path = args.output_dir / "web" / "public" / "fixtures" / name
        print(f"{name}: {len(validator.validate(path))} schema-covered parts and OPC relationships")
    verify_focused(validator, parity)
    verify_declarative(validator, parity, reference)
    verify_plain(validator, parity)
    verify_catalog(validator, parity)
    verify_editor(validator, parity)


if __name__ == "__main__":
    main()
