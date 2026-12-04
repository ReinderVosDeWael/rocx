"""Generate saved metadata results in shared read-only margin stories."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn

from generate_default_page_stories import STORIES, generate as plain_stories
from generate_keep_next import deterministic_docx

CASES = {"metadata-page-stories": False, "metadata-page-stories-dirty": True}
PAGE_STORIES = (("header", "PAGE", "73"), ("footer", "NUMPAGES", "99"))


def generate(dirty):
    doc = Document(BytesIO(plain_stories()))
    doc.core_properties.author = "Current author (not the cache)"
    doc.core_properties.subject = "Current subject (not the cache)"
    for kind, code in (("header", "AUTHOR"), ("footer", "SUBJECT")):
        paragraph = getattr(doc.sections[0], kind).paragraphs[0]
        run, = paragraph.runs
        field = OxmlElement("w:fldSimple")
        field.set(qn("w:instr"), f" {code} ")
        if dirty and kind == "header":
            field.set(qn("w:dirty"), "1")
        field.append(run._r)
        paragraph._p.append(field)
    return deterministic_docx(doc)


def verify(cases):
    clean, dirty = cases.values()
    with ZipFile(BytesIO(clean)) as a, ZipFile(BytesIO(dirty)) as b:
        assert a.namelist() == b.namelist()
        header = "word/header1.xml"
        assert [name for name in a.namelist() if a.read(name) != b.read(name)] == [header]
        assert b.read(header).replace(b' w:dirty="1"', b"") == a.read(header)
    doc = Document(BytesIO(clean))
    for kind, code, property_name in (
        ("header", "AUTHOR", "author"),
        ("footer", "SUBJECT", "subject"),
    ):
        story = getattr(doc.sections[1], kind)
        assert story.is_linked_to_previous
        field, = story.paragraphs[0]._p.xpath("./w:fldSimple")
        assert field.get(qn("w:instr")).strip() == code
        assert field.find(f"{qn('w:r')}/{qn('w:t')}").text == STORIES[kind]
        assert getattr(doc.core_properties, property_name) != STORIES[kind]


def page_cache_cases():
    cases = {}
    for mode in ("plain", "locked", "unlocked"):
        doc = Document(BytesIO(plain_stories()))
        for kind, code, result in PAGE_STORIES:
            paragraph = getattr(doc.sections[0], kind).paragraphs[0]
            run, = paragraph.runs
            run.text = result
            if mode != "plain":
                field = OxmlElement("w:fldSimple")
                field.set(qn("w:instr"), f" {code} ")
                field.set(qn("w:fldLock"), "0" if mode == "unlocked" and kind == "header" else "1")
                field.append(run._r)
                paragraph._p.append(field)
        payload = deterministic_docx(doc)
        reopened = Document(BytesIO(payload))
        for kind, code, result in PAGE_STORIES:
            story = getattr(reopened.sections[1], kind)
            assert story.is_linked_to_previous
            paragraph = story.paragraphs[0]
            if mode == "plain":
                assert paragraph.text == result
            else:
                field, = paragraph._p.xpath("./w:fldSimple")
                assert field.get(qn("w:instr")).strip() == code
                assert field.find(f"{qn('w:r')}/{qn('w:t')}").text == result
        cases[f"page-cache-stories-{mode}"] = payload
    header = "word/header1.xml"
    with ZipFile(BytesIO(cases["page-cache-stories-locked"])) as a, ZipFile(
        BytesIO(cases["page-cache-stories-unlocked"])
    ) as b:
        assert a.namelist() == b.namelist()
        assert [name for name in a.namelist() if a.read(name) != b.read(name)] == [header]
        assert a.read(header).replace(b' w:fldLock="1"', b' w:fldLock="0"') == b.read(header)
    return cases


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    cases = {name: generate(dirty) for name, dirty in CASES.items()}
    verify(cases)
    cases.update(page_cache_cases())
    for name, data in cases.items():
        path = Path(__file__).with_name(f"physical-{name}.docx")
        if args.generate:
            path.write_bytes(data)
        elif path.read_bytes() != data:
            parser.exit(1, f"{path.name} differs from independent regeneration\n")
    print("Margin field controls reproduce; rejection pairs change only a header flag.")
