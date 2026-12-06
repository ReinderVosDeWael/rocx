"""Replay independent legacy toolbar witnesses through the native HTTP host.

Run from the checkout with PYTHONPATH=. and the optional interop test tools.
This script never runs in the shipped service.
"""

import argparse
from importlib import import_module
from io import BytesIO
import json
from pathlib import Path
import subprocess
import unittest
from urllib.parse import urlencode

from docx import Document
from docx.oxml import OxmlElement
from docx.oxml.ns import qn

from tools.serve_editor_demo import DOCX_TYPE
from tools.tests.test_webapp_core_http import request
from tools.webapp_formatting import describe_rows as legacy_format_rows


CASES = {
    "formatting": ("formatting", ("formatCandidate", "style", "spans"), (), """
        middle_split_preserves_properties_and_unrelated_parts
        cross_run_range_changes_only_selected_scalars
        split_keeps_font_and_explicit_baseline_override
        style_chain_and_explicit_override_then_paragraph_style_change
        cross_paragraph_range_protects_unmarked_interior
        invalid_requests_and_malformed_packages
    """),
    "text_tools": ("text_tools", ("textTools",), (), """
        partial_range_properties_compose_and_preserve_character_style
        font_and_script_survive_reopen_and_replacement
        mixed_runs_clear_only_selected_direct_properties
        change_case_uses_scalar_offsets_and_keeps_mixed_run_boundaries
        rejects_invalid_values_and_read_only_targets
        unmodeled_theme_font_is_not_reconstructed
    """),
    "list_tools": (None, ("listTools",), ("listTools",), """
        alignment_and_indents_preserve_other_properties
        set_replace_and_remove_one_tab_stop
        bullets_levels_and_removal_are_numbering_properties
        continue_and_restart_leave_shared_list_instance_untouched
        create_list_when_document_has_no_numbering_part
        restart_preserves_other_levels_start_overrides
    """),
    "insert_tools": ("menu", ("insertTools",), ("insertTools",), """
        link_wraps_only_selected_run_and_stores_external_relationship
        bookmark_and_internal_link_use_distinct_direct_body_slots
        new_bookmark_does_not_alias_existing_noncanonical_id
        unicode_symbol_and_hard_breaks_preserve_run_boundaries
        section_page_setup_uses_physical_owner_not_paragraph_index
        equal_columns_numbering_and_keep_rules_roundtrip
        next_page_section_break_does_not_copy_or_discard_header_part
        note_references_and_entries_are_independently_related
    """),
    "object_tools": (None, ("objectTools",), (), """
        inline_metadata_and_exact_attribute_edits
        table_append_remove_and_layout_preserve_existing_content
        unsupported_objects_and_unbound_commands_fail_closed
    """),
    "review_tools": (None, ("reviewTools",), ("reviewTools",), """
        inspects_existing_comment_text_range_and_direct_revision_metadata
        bulk_only_changes_direct_body_and_keeps_package_payloads
        bulk_reviews_bold_and_paragraph_mark_as_one_change_each
    """),
}


class Host:
    def __init__(self, port):
        self.port = port

    def send(self, method, route, body=None, media="application/json"):
        status, _, value = request(self.port, method, "/api/core/" + route, body, {"Content-Type": media})
        if status != 200:
            raise ValueError(value["error"])
        return value

    def open(self, data):
        return self.send("POST", "open", data, DOCX_TYPE)

    def apply(self, data, slot, start, end, kind, value):
        model = self.open(data)
        if slot is None and kind == "reviewTools" and value["command"] in ("acceptAll", "rejectAll"):
            # Python's internal adapter bypasses the row for bulk. HTTP
            # legitimately needs an existing body row to bind the command.
            slot = next(i for i, row in enumerate(model["rows"]) if "reviewTools" in row)
        if type(slot) is not int or not 0 <= slot < len(model["rows"]):
            raise ValueError("Slot outside the document.")
        key = {k: model[k] for k in ("opening", "revision", "sourceSha256")}
        payload = {
            **key, "row": model["rows"][slot]["id"], "start": start, "end": end, "kind": kind, "value": value,
        }
        after = self.send("POST", "format", json.dumps(payload))
        return self.send("GET", "download?" + urlencode({k: after[k] for k in ("opening", "revision")}))

    def rows(self, keys, fallback=None):
        def describe(data, indexes):
            try:
                rows = self.open(data)["rows"]
            except ValueError:
                if fallback is None:
                    raise
                return dict.fromkeys(indexes, fallback)
            result = {}
            for i in indexes:
                projection = {key: rows[i][key] for key in keys if key in rows[i]} \
                    if type(i) is int and 0 <= i < len(rows) else {}
                if projection or fallback is not None:
                    result[i] = projection or fallback
            return result
        return describe

    def catalog(self, keys):
        return lambda data: {key: value for key, value in self.open(data)["catalog"].items() if key in keys}

    def guarded_formatting(self):
        """Check the HTTP-visible guard, not the Python ZIP reader call count."""
        document = Document()
        document.add_paragraph("Safe first")
        document.add_paragraph("Has\ttab")
        unknown = document.add_paragraph("Unknown inherited", style="Heading 2")
        unknown.style.element.get_or_add_rPr().append(OxmlElement("w:rPrChange"))
        document.add_paragraph("Direct theme color").runs[0].font.color.theme_color = 5
        document.add_table(rows=1, cols=1).cell(0, 0).text = "Not a body edit target"
        document.add_paragraph("Safe last")
        output = BytesIO()
        document.save(output)
        data = output.getvalue()
        model = self.open(data)
        expected = [True, False, False, False, False, True]
        actual = [row.get("formatCandidate", False) for row in model["rows"]]
        if actual != expected:
            raise AssertionError((actual, expected))
        for slot in (1, 2, 3, 4):
            with unittest.TestCase().assertRaises(ValueError):
                self.apply(data, slot, 0, 1, "bold", True)
        with unittest.TestCase().assertRaises(ValueError):
            self.apply(data, 0, 0, 0, "style", "Heading2")

    def differential_source_profile(self):
        """Exercise valid and unknown source markup invisible in typed row properties."""
        case = unittest.TestCase()

        def add(parent, name, value=None):
            element = OxmlElement("w:" + name)
            if value is not None:
                element.set(qn("w:val"), value)
            parent.append(element)

        for mode in (
            "plain", "paragraph metadata", "unmodeled layout", "foreign style envelope",
            "duplicate defaults", "unmodeled default layout", "run metadata",
            "default xml space", "out-of-order pStyle", "duplicate layout",
        ):
            with case.subTest(mode=mode):
                document = Document()
                paragraph = document.add_paragraph()
                run = paragraph.add_run("Formatting witness")
                styles = document.styles.element
                defaults = styles.find(qn("w:docDefaults"))
                if mode == "paragraph metadata":
                    paragraph._p.set(qn("w:rsidP"), "00DADA22")
                elif mode == "unmodeled layout":
                    add(paragraph._p.get_or_add_pPr(), "suppressAutoHyphens")
                elif mode == "foreign style envelope":
                    styles.set("{urn:rocx:test}unknown", "1")
                elif mode == "duplicate defaults":
                    add(defaults, "pPrDefault")
                elif mode == "unmodeled default layout":
                    add(defaults.find(qn("w:pPrDefault")).find(qn("w:pPr")), "suppressAutoHyphens")
                elif mode == "run metadata":
                    run._r.set(qn("w:rsidRPr"), "00DADA22")
                elif mode == "default xml space":
                    run._r[0].set(qn("xml:space"), "default")
                elif mode in ("out-of-order pStyle", "duplicate layout"):
                    props = paragraph._p.get_or_add_pPr()
                    add(props, "jc", "center")
                    add(props, "pStyle" if mode == "out-of-order pStyle" else "jc",
                        "Normal" if mode == "out-of-order pStyle" else "left")
                output = BytesIO()
                document.save(output)
                source = output.getvalue()
                original = self.open(source)
                legacy = legacy_format_rows(source, [0])[0]
                case.assertEqual({key: original["rows"][0][key] for key in legacy}, legacy)
                if not legacy["formatCandidate"]:
                    binding = {key: original[key] for key in ("opening", "revision", "sourceSha256")}
                    target = dict(binding, row=original["rows"][0]["id"], start=0, end=1)
                    for kind, value in (("bold", True), ("textTools", {"command": "clear"})):
                        status, _, _ = request(
                            self.port, "POST", "/api/core/format",
                            json.dumps(dict(target, kind=kind, value=value)),
                            {"Content-Type": "application/json"},
                        )
                        case.assertEqual(status, 422)
                    history = self.send("POST", "history", json.dumps({
                        key: binding[key] for key in ("opening", "revision")
                    }))
                    case.assertEqual(len(history["entries"]), 1)
                    query = urlencode({key: binding[key] for key in ("opening", "revision")})
                    case.assertEqual(self.send("GET", "download?" + query), source)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", default=Path("target/debug/rocx-web"), type=Path)
    parser.add_argument("--assets", default=Path("javascript/experimental-layout/demo"), type=Path)
    args = parser.parse_args()
    with subprocess.Popen(
        [args.binary.absolute(), "--port", "0", "--assets", args.assets],
        stdout=subprocess.PIPE, text=True,
    ) as proc:
        try:
            startup = proc.stdout.readline()
            host = Host(int(startup.split()[1].rsplit(":", 1)[1].rstrip("/")))
            suite = unittest.TestSuite(map(unittest.FunctionTestCase, (
                host.guarded_formatting, host.differential_source_profile,
            )))
            for family, (alias, row_keys, catalog_keys, cases) in CASES.items():
                module = import_module("tools.tests.test_webapp_" + family)
                target = getattr(module, alias) if alias else module
                target.apply = host.apply
                fallback = {"style": None, "spans": [], "formatCandidate": False} if family == "formatting" else None
                target.describe_rows = host.rows(row_keys, fallback)
                if catalog_keys:
                    target.describe_document = host.catalog(catalog_keys)
                cls = next(value for value in vars(module).values()
                           if isinstance(value, type) and issubclass(value, unittest.TestCase))
                suite.addTests(cls("test_" + case) for case in cases.split())
            result = unittest.TextTestRunner(verbosity=2).run(suite)
            return 0 if result.wasSuccessful() and not result.skipped else 1
        finally:
            proc.terminate()
            proc.wait(timeout=10)


if __name__ == "__main__":
    raise SystemExit(main())
