"""Measure the installed Python layout edit loop on independent long DOCX files."""

import json
from io import BytesIO
from pathlib import Path
from statistics import median
from time import perf_counter_ns

from docx import Document
from docx.shared import Twips
from rocx_layout import LayoutSession

FONT = Path(__file__).resolve().parents[1] / "crates/rocx-layout/tests/fonts/DejaVuSans-subset.ttf"
FONT_SIZE = 768  # 12 pt


def source_document(count):
    doc = Document()
    section = doc.sections[0]
    section.page_width, section.page_height = Twips(5040), Twips(10000)
    section.left_margin = section.right_margin = Twips(720)
    section.top_margin = section.bottom_margin = Twips(320)
    offsets = []
    for i in range(count):
        text = f"Paragraph {i}: a measured line of ordinary text."
        doc.add_paragraph(text)
        offsets.append(len(text))
    out = BytesIO()
    doc.save(out)
    return out.getvalue(), offsets


def measure(font, source, paragraph, offset):
    durations = []
    for _ in range(5):
        session = LayoutSession(font, FONT_SIZE)
        start = perf_counter_ns()
        draft = session.open_working_pages(source, paragraph)
        open_ns = perf_counter_ns() - start
        position = draft.geometry.visual_position(paragraph, offset, downstream=True)
        start = perf_counter_ns()
        draft.apply(session, position, position, "!")
        reflow_ns = perf_counter_ns() - start
        warm = draft.geometry
        start = perf_counter_ns()
        edited = draft.export_docx(warm)
        export_ns = perf_counter_ns() - start
        durations.append((open_ns, reflow_ns, export_ns))

    cold = LayoutSession(font, FONT_SIZE, cache_budget=0).open_pages(edited).geometry
    assert warm.page_count == cold.page_count
    for page in range(warm.page_count):
        assert warm.page_json(page) == cold.page_json(page), f"geometry differs on page {page}"
    cache = session.cache_stats
    shaped, wrapped, placed = warm.reuse
    open_ms, reflow_ms, export_ms = [round(median(xs) / 1e6, 3) for xs in zip(*durations)]
    return {
        "pages": warm.page_count,
        "median_ms": {"cold_open": open_ms, "edit_reflow": reflow_ms, "export": export_ms},
        "paragraph_cache_bytes_estimated": cache.estimated_bytes,
        "paragraph_cache_budget": cache.budget_bytes,
        "reuse": {"shaped": shaped, "wrapped": wrapped, "placed": placed},
    }


if __name__ == "__main__":
    font = FONT.read_bytes()
    for count in (1000, 5000):
        source, offsets = source_document(count)
        for paragraph in (0, count - 1):
            result = measure(font, source, paragraph, offsets[paragraph])
            print(json.dumps({"paragraphs": count, "edited_paragraph": paragraph, **result}))
