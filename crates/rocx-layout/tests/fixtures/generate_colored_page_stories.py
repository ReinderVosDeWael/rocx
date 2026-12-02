"""Author direct RGB page-story fixtures and verify them without rocx."""

import argparse
from io import BytesIO
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.shared import RGBColor

from generate_keep_next import deterministic_docx
from generate_variant_page_stories import generate as generate_variants

RUNS = {
    "first_page_header": [("First", "C02030")],
    "even_page_header": [("Even", "2050B0")],
    "header": [("Alpha ", "C02030"), ("Delta", "2050B0")],
    "footer": [("Foo", None), ("ter", "633099")],
}
CLUSTER_CUT = {"first_page_header": [("of", "C02030"), ("fice", None)]}


def generate(base, runs):
    doc = Document(BytesIO(base))
    for slot, fragments in runs.items():
        paragraph = getattr(doc.sections[0], slot).paragraphs[0].clear()
        for text, rgb in fragments:
            run = paragraph.add_run(text)
            if rgb is not None:
                run.font.color.rgb = RGBColor.from_string(rgb)
    return deterministic_docx(doc)


def verify_stories(data, runs):
    doc = Document(BytesIO(data))
    assert doc.settings.odd_and_even_pages_header_footer
    assert len(doc.sections) == 2
    parts = set()
    for slot, expected in runs.items():
        first, inherited = (getattr(section, slot) for section in doc.sections)
        assert not first.is_linked_to_previous and inherited.is_linked_to_previous
        assert first.part is inherited.part
        assert [p.text for p in inherited.paragraphs] == ["".join(t for t, _ in expected)]
        [paragraph] = inherited.paragraphs
        assert [
            (run.text, None if run.font.color.rgb is None else str(run.font.color.rgb))
            for run in paragraph.runs
        ] == expected
        parts.add(str(first.part.partname).lstrip("/"))
    return parts


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--generate", action="store_true")
    args = parser.parse_args()
    base = generate_variants()
    for name, runs in (("colored-page-stories", RUNS), ("story-color-cluster-cut", CLUSTER_CUT)):
        path = Path(__file__).with_name(f"physical-{name}.docx")
        generated = generate(base, runs)
        if args.generate:
            path.write_bytes(generated)
        actual = path.read_bytes()
        assert actual == generated, f"{path.name} differs from regeneration"
        with ZipFile(BytesIO(base)) as before, ZipFile(BytesIO(actual)) as after:
            assert after.testzip() is None
            assert set(before.namelist()) == set(after.namelist())
            assert {
                n for n in before.namelist() if before.read(n) != after.read(n)
            } == verify_stories(actual, runs)
        print(f"{path.name}: reproducible ZIP, direct runs and inherited physical parts verified")


if __name__ == "__main__":
    main()
