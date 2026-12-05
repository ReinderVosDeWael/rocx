"""Verify native tracked replacements against an independent DOCX fixture."""

from copy import deepcopy
from io import BytesIO
import unittest
from zipfile import ZipFile

from docx import Document
from docx.oxml import parse_xml
from docx.oxml.ns import nsdecls
from lxml import etree

from rocx.editor import ImportedDocument, ImportedRevision
from tools.webapp_tracked_edits import propose, review

_MAIN = "word/document.xml"
_NS = {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main"}
_SLOT = 2
_OLD = "old"
_NEW = " fresh & 🌿 "
_AUTHOR = 'Editor <A> & "B"'


def _fixture(*, protected=False, multi_leaf=False):
    doc = Document()
    before = doc.add_paragraph("Unrelated paragraph")
    table = doc.add_table(rows=1, cols=1)
    table.cell(0, 0).text = "Keep this table"
    target = doc.add_paragraph("🌱 ")
    run = target.add_run(_OLD)
    run.bold = True
    if multi_leaf:
        run.text = "ol"
        run._r.add_t("d")
    target.add_run(" and trailing text").italic = True
    after = doc.add_paragraph("Unrelated change")
    doc.add_paragraph("tab\tboundary")
    if protected:
        before._p.append(parse_xml(f'<w:bookmarkStart {nsdecls("w")} w:id="3" w:name="Span"/>'))
        after._p.append(parse_xml(f'<w:bookmarkEnd {nsdecls("w")} w:id="3"/>'))
    doc.sections[0].header.paragraphs[0].text = "Keep this header"
    stream = BytesIO()
    doc.save(stream)
    return stream.getvalue()


def _parts(data):
    with ZipFile(BytesIO(data)) as archive:
        return {name: archive.read(name) for name in archive.namelist()}


def _target(root):
    return root.find("w:body/w:p[2]", _NS)


def _xml(node):
    return etree.tostring(node, method="c14n", exclusive=True)


class TrackedEditsTests(unittest.TestCase):
    def setUp(self):
        self.source = _fixture()

    def stage(self, **changes):
        request = {
            "data": self.source, "slot": _SLOT, "start": 2, "end": 5,
            "expected_old": _OLD, "replacement": _NEW, "author": _AUTHOR,
        }
        return propose(**(request | changes))

    def assert_other_parts_unchanged(self, source, output):
        before, after = _parts(source), _parts(output)
        source_main, output_main = before.pop(_MAIN), after.pop(_MAIN)
        self.assertIn("word/header1.xml", before)
        self.assertEqual(before, after)
        return etree.fromstring(source_main), etree.fromstring(output_main)

    def test_proposal_materializes_native_revisions_without_touching_unrelated_xml(self):
        output = self.stage()
        self.assertNotEqual(self.source, output)
        source, staged = self.assert_other_parts_unchanged(self.source, output)
        old_run = _target(source).find("w:r[2]", _NS)
        target = _target(staged)
        deleted, inserted = [
            child for child in target if etree.QName(child).localname in ("del", "ins")
        ]
        self.assertEqual(_OLD, deleted.findtext("w:r/w:delText", namespaces=_NS))
        self.assertEqual(_NEW, inserted.findtext("w:r/w:t", namespaces=_NS))
        self.assertEqual("preserve", inserted.find("w:r/w:t", _NS).get(
            "{http://www.w3.org/XML/1998/namespace}space"
        ))
        ids = []
        for wrapper in (deleted, inserted):
            self.assertEqual(_AUTHOR, wrapper.get(f'{{{_NS["w"]}}}author'))
            ids.append(int(wrapper.get(f'{{{_NS["w"]}}}id')))
            self.assertIsNotNone(wrapper.find("w:r/w:rPr/w:b", _NS))
        self.assertNotEqual(*ids)

        # Replacing the pair with the original run restores the entire main
        # tree, including the unrelated table and neighboring formatted runs.
        target.replace(deleted, deepcopy(old_run))
        target.remove(inserted)
        self.assertEqual(_xml(source), _xml(staged))

        native = ImportedDocument.open(output)
        paragraph = native.body[_SLOT]
        self.assertEqual("🌱  and trailing text", paragraph.text)
        self.assertTrue(paragraph.has_opaque_content)
        changes = [node for node in paragraph.inline_structure if isinstance(node, ImportedRevision)]
        self.assertEqual(["deletion", "insertion"], [node.kind for node in changes])
        self.assertEqual(ids, [int(node.id) for node in changes])
        self.assertEqual([_AUTHOR, _AUTHOR], [node.author for node in changes])
        self.assertEqual([_OLD, _NEW], [native.inline_at(node.anchor).children[0].items[0].value
                                       for node in changes])

    def test_rejects_invalid_source_bindings_and_out_of_scope_changes(self):
        for changes in (
            {"slot": 1},  # Native table slot, not python-docx paragraph index.
            {"slot": True},
            {"slot": 99},
            {"start": True},
            {"start": 2, "end": 2},
            {"start": 3, "end": 6},  # UTF-16 offsets, not scalar offsets.
            {"expected_old": "stale"},
            {"start": 2, "end": 4, "expected_old": "ol"},  # Partial run.
            {"start": 0, "end": 5, "expected_old": "🌱 old"},  # Two runs.
            {"data": _fixture(multi_leaf=True)},  # One run, two text leaves.
            {"data": self.stage()},  # Row already contains tracked markup.
            {"slot": 4, "start": 0, "end": 3, "expected_old": "tab"},
            {"author": "  "},
            {"author": "A\nB"},
            {"author": "x" * 257},
            {"replacement": ""},
            {"replacement": _OLD},
            {"replacement": "a\u2028b"},
            {"replacement": "\ud800"},
            {"replacement": "x" * 16385},
        ):
            with self.subTest(fields=list(changes)):
                with self.assertRaises(ValueError):
                    self.stage(**changes)

    def test_rejects_run_inside_bookmark_that_crosses_paragraphs(self):
        source = _fixture(protected=True)
        paragraph = ImportedDocument.open(source).body[_SLOT]
        self.assertFalse(paragraph.has_opaque_content)
        with self.assertRaisesRegex(ValueError, "protected range"):
            self.stage(data=source)

    def test_rejects_existing_formatting_revision_without_deciding_it(self):
        source = ImportedDocument.open(self.source)
        target = source.body[_SLOT].inline_structure[1]
        changed = source.preview_tracked_bold(target.anchor, False, _AUTHOR).to_docx()
        with self.assertRaisesRegex(ValueError, "formatting revisions"):
            self.stage(data=changed)
        with self.assertRaises(ValueError):
            review(changed, _SLOT, "reject")

    def test_review_resolves_only_the_replacement_in_the_bound_slot(self):
        # Keep a genuine pre-existing revision in a different paragraph.
        source = propose(self.source, 3, 0, 16, "Unrelated change", "Still pending", _AUTHOR)
        staged = self.stage(data=source)
        for decision, text in (("accept", _NEW), ("reject", _OLD)):
            with self.subTest(decision=decision):
                output = review(staged, _SLOT, decision)
                before, after = self.assert_other_parts_unchanged(source, output)
                leaf = _target(before).find("w:r[2]/w:t", _NS)
                leaf.text = text
                if decision == "accept":
                    leaf.set("{http://www.w3.org/XML/1998/namespace}space", "preserve")
                self.assertEqual(_xml(before), _xml(after))

                native = ImportedDocument.open(output)
                expected = f"🌱 {text} and trailing text"
                self.assertEqual(expected, native.body[_SLOT].text)
                independent = Document(BytesIO(output))
                self.assertEqual(expected, independent.paragraphs[1].text)
                self.assertTrue(independent.paragraphs[1].runs[1].bold)
                self.assertTrue(independent.paragraphs[1].runs[2].italic)
                self.assertEqual("Keep this header", independent.sections[0].header.paragraphs[0].text)

    def test_review_requires_a_known_decision_and_complete_pair(self):
        staged = self.stage()
        doc = ImportedDocument.open(staged)
        deleted = doc.body[_SLOT].inline_structure[1]
        partial = doc.preview_revision(deleted.anchor, "accept").to_docx()
        for data, slot, decision in (
            (self.source, _SLOT, "reject"),
            (partial, _SLOT, "reject"),
            (staged, _SLOT + 1, "accept"),
            (staged, _SLOT, "unknown"),
        ):
            with self.assertRaises(ValueError):
                review(data, slot, decision)
