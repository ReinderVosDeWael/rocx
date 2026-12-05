# Webapp text-copy corpus baseline

Measured 2026-12-05 in `rocx-webapp-ai-review`. This is a direct invocation
of the demo service's `open_docx` and `export_docx`, without a browser edit.
It is not a measurement of the rocx layout engine, paged-view admission,
desktop Word fidelity, real user tasks, or the Stage 0 named pilot corpus.
All five are committed, synthetic feature fixtures, not a representative
sample of user documents. There are no real users or timing measurements.

The importer produces a title and paragraph strings; the exporter creates a
new demo document. The resulting readable DOCX is not a preservation export.
Here “opened” means the function returned a model, not that unsupported
features were detected or a faithful page was displayed. The following
losses were silent in these direct calls. The Writer shape is unsupported by
the text-copy representation, not rejected as a package. Other unsupported
package cases were not exercised.

## Inputs and observed round trips

Hashes are SHA-256 of input and the particular output bytes from this run.
Output ZIP metadata can vary across runs; output hashes identify this run,
not a reproducible-byte guarantee. Counts below use python-docx; its body
paragraph list excludes table-cell paragraphs. Default empty header/footer
paragraphs are not evidence of preserved stories.

| Fixture | Input SHA-256 | Output SHA-256 | Observation |
| --- | --- | --- | --- |
| `crates/rocx-layout/tests/fixtures/physical-plain.docx` | `0df4dbee3444f43d2dec2f9306e4aa8f277945dc675b3b6e8b4883b485b8bfae` | `e60724f4b588e0c2f7e399125f9f164cc21753129e99f008419c6a34ae776881` | Four body paragraphs (`hello`, empty, `one\ntwo`, `a😀a`) become five: an extra empty title followed by all four. No tables. |
| `crates/rocx-core/tests/fixtures/imported-editor.docx` | `cc094c7e547a85c569bb7417463292da743d413a06d3a387370258489b994844` | `8980fe921a95e09c1cba4a99b133ceb08be671ff7188002e0b9258fce43f45c7` | Four body paragraphs become five with an empty title; two sections become one. Both input section headers read `Shared header link`; output header is empty. Direct bold body runs: 1 → 0. |
| `crates/rocx-core/tests/fixtures/imported-table-cells.docx` | `d92a1505e8201bfef1f4e1559d07ed4ea4763b694c752bec4d38ecfa70736a4a` | `79cd9bffe9b68eade1e61f5a3a70e0f4aacd2227e9aeb5350f4e661fa0dc468b` | Two top-level tables → zero. One top-level body paragraph → ten output paragraphs, including empty title and nine imported strings; table/nested content becomes flat text, including `Opaque nested text` and `Cell label\t\ncell link`. Table structure and link semantics are not preserved. |
| `docs/website/branded_report_template.docx` | `f02ebc819a2c34aaf440472554e1ac324293d83a4e6b4c9bf266129e8c34a301` | `2f06d8d8eacb40e7a0576380ca1f5146013839e29872b1826338bb0658d3e04a` | Two body paragraphs remain `{{title}}` and `Synthetic quarterly results`; first is recognized as title. Header `NORTHSTAR  \|  SERVICE INSIGHTS` becomes empty. |
| `crates/rocx-layout/tests/fixtures/application-corpus/writer-inline-ellipse.docx` | `ede18b1f73cd77e6322244c90407abf8e4d0fe62ec2aacf6ffed11e3808bf3d5` | `9aa83e1a2dde1da9de164f2eff728fcbecd19fc163653639c259f0d90f9cf788` | Three input body paragraphs (`Shape before.`, empty, `Shape after.`) become four with an empty title. Main XML `w:drawing` count 1 → 0; both archives have zero media parts. The shape is lost despite successful import. |

Writer provenance: [writer-inline-ellipse.md](../crates/rocx-layout/tests/fixtures/application-corpus/writer-inline-ellipse.md)
records an unmodified LibreOffice Writer 25.8.7.3 export and independently
identifies its WPS/VML ellipse. python-docx reports zero `inline_shapes` even
for the input; the XML count and provenance, not that API, establish the
drawing observation. No Writer or Word application was run in this experiment.

## Reproduction

From the worktree root, with `/repositories/rocx/.venv/bin/python` and its
installed `python-docx` and `lxml`:

```sh
/repositories/rocx/.venv/bin/python -B - <<'PY'
import hashlib, io, json, zipfile
from docx import Document
from tools.serve_editor_demo import open_docx, export_docx
paths = ['crates/rocx-layout/tests/fixtures/physical-plain.docx','crates/rocx-core/tests/fixtures/imported-editor.docx','crates/rocx-core/tests/fixtures/imported-table-cells.docx','docs/website/branded_report_template.docx','crates/rocx-layout/tests/fixtures/application-corpus/writer-inline-ellipse.docx']
def inspect(data):
 d=Document(io.BytesIO(data)); z=zipfile.ZipFile(io.BytesIO(data)); xml=z.read('word/document.xml')
 return {'body': [p.text for p in d.paragraphs], 'tables': len(d.tables), 'cell_text': [[c.text for r in t.rows for c in r.cells] for t in d.tables], 'headers': [[p.text for p in s.header.paragraphs] for s in d.sections], 'footers': [[p.text for p in s.footer.paragraphs] for s in d.sections], 'bold_runs': sum(r.bold is True for p in d.paragraphs for r in p.runs), 'inline_shapes': len(d.inline_shapes), 'drawing_tags': xml.count(b'<w:drawing'), 'media_parts': len([n for n in z.namelist() if n.startswith('word/media/')])}
for path in paths:
 data=open(path,'rb').read(); model=open_docx(data); out=export_docx(model)
 print(json.dumps({'path':path,'input_sha256':hashlib.sha256(data).hexdigest(),'output_sha256':hashlib.sha256(out).hexdigest(),'model':model,'input':inspect(data),'output':inspect(out)},ensure_ascii=False))
PY
```

The command completed successfully for all five inputs. It checks the demo
functions and independently reads output via python-docx, but does not test
the HTTP limits, browser, security admission, all formatting, relationship
preservation, exact opaque markup, layout, or visual fidelity. Run those
separate gates before making any such claim. Stage 0 still needs a named
representative corpus and pilot users, application fidelity and paged-view
measurements.
