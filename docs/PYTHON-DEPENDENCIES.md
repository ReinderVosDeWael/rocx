# Python dependency inventory

Baseline: Forgejo `main` at `7e24bd563815a834eb562dc18bde38f795cdcaab`
(1,696 tracked paths, 406 `.py` files, no `.pyi` files). This is a dependency
audit, not evidence that a Python-free runtime passes. The target is
[#260][260]: final hosted services and their runtime entrypoints must operate
without Python or uv. The Python SDK stays supported. Repository docs, build,
CI, test, and release tools may use Python. The detailed inventory below
records the original broader audit: repository-only entries are informational,
not migration requirements; #267–269 were closed as out of scope.

## Product, development and distribution paths

| Phase | Tracked entry points and dependency chain | Disposition |
| --- | --- | --- |
| Editor text-model runtime | `tools/serve_editor_demo.py`: Python HTTP server plus `docx` (the import name of `python-docx`), `lxml.etree`, and stdlib `zipfile`. Builds the formatted sample, serializes text-model export, opens only the bounded DOCX main part, walks body and table-cell paragraphs in order, handles explicit breaks/malformed packages, and uses separate exact-preserving routes. `javascript/editor-demo/src/` consumes the HTTP API; the Svelte build itself does not import Python. | [#261][261] owns document semantics; [#262][262] owns transport and response compatibility. Preserve the distinction between text-copy output, original downloads and reviewed byte-exact native output. |
| Preserving editor runtime | `serve_editor_demo.py` lazily loads `tools/webapp_core_edits.py`; it and `webapp_formatting.py`, `webapp_history.py`, `webapp_insert_tools.py`, `webapp_list_tools.py`, `webapp_object_tools.py`, `webapp_paragraph_format.py`, `webapp_review_tools.py`, `webapp_text_tools.py`, `webapp_toolbar.py`, `webapp_tracked_edits.py` implement sessions, selection/preview/accept/write, formatting, insertion, review, undo/history/restore and exact downloads. The adapters run in Python and call `rocx.editor` / `rocx.declarative` → `rocx._native` → PyO3 → Rust, even though core behavior is native. | [#262][262]: call Rust directly, preserve HTTP contracts, limits, identities, stale edits and byte semantics. Move actual missing document semantics into core under [#261][261]. |
| Saved library and one-shot migration | `serve_editor_demo.py` loads `tools/webapp_library.py` when `ROCX_DATABASE_URL` is configured, using `psycopg[binary]`. The `library` packaging extra is for the web product, not for the supported authoring SDK. `tools/migrations/import_legacy_library.py` also uses stdlib `sqlite3` to read the legacy library and psycopg to write PostgreSQL. | [#263][263]: remove the product extra after cutover; retain persisted compatibility, PG19 behavior, concurrency, retries/idempotency, restoration and exact bytes. SQLite is an offline input only. |
| Rewrite and proofreader runtime | `tools/editor_rewrite.py` serves offline examples or calls an optional model endpoint; `tools/language_client.py` calls LanguageTool over HTTP; both enter through `serve_editor_demo.py`. `tools/languagetool_runtime.py` downloads/checks/prepares the pinned archive and runs an external Java process on the development path. `tools/run_editor_stack.py` probes `docx`, starts servers with `sys.executable`, supervises and cleans up processes. | [#264][264], with [#262][262] for HTTP integration. Optional provider and offline modes, request bounds/cancellation, Java independence, archive pins, timeouts and cleanup still apply. |
| Svelte editor launch | `justfile`: `_build-editor` is npm/Vite; `demo` selects `uv run --locked --extra interop --extra library`, `uv sync --no-install-project`, a Python probe of `.venv/bin/python` / `python3` / `target/editor-demo-venv/bin/python`, or `python3 -m venv` + pip install. `demo-core` always invokes the SDK under uv. `dev-stack` and `language-tools`/`language-service` invoke the scripts above. `check-editor` combines npm build, Python LanguageTool preparation, the SDK, and the Firefox harness. | [#265][265] for launch/build, [#264][264] for service orchestration, [#266][266] for qualification isolation. The fallback removes neither Python nor python-docx, and may lack preserving mode. |
| Bundled editor | `tools/bundle_editor.py` packages `dist`, Python server/rewrite/language-client and `webapp_*.py`, plus docs/license; it does not include Java, `languagetool_runtime.py`, a Python interpreter, or a rocx wheel. `tools/check_editor_bundle.py` runs the unpacked server with an **absolute `sys.executable`** despite the empty `PATH`. It proves offline startup and no required Java on the editor host, not Python-free startup, preserving mode, or PostgreSQL recovery. | [#265][265] for packaging and clean-host launch, [#262][262]/[#263][263]/[#264][264] for full features. |
| Layout demo | `just layout-demo` → `tools/serve_layout_demo.py`: serve/stage via Python, copy assets/checked-in fixtures, verify fonts and preverified package, otherwise run Cargo fixtures and Cargo/Wasm + `wasm-bindgen`. Its smoke launches geckodriver/Node and forwards `PYTHON=sys.executable`; its viewport witness generates DOCX with python-docx. | [#265][265] for normal build/stage/serve; [#266][266] for native/Wasm/browser qualification, with independent readback and dynamic fixture preparation isolated. |
| Service containers | `compose.yaml` selects `postgres:19-alpine`, `services/postgres/init-library.sh` and `psql`; LanguageTool is `services/languagetool/Dockerfile` (Java/JAR, Docker checksum and shell healthcheck). No tracked editor Dockerfile or Python command in either service image recipe; `just` orchestration is a separate dependency. | [#263][263]/[#264][264]/[#265][265]: retain separation and validate the real services after editor cutover. |

## Build graph, package metadata and tool aliases

- **Native Rust** — root `Cargo.toml` defaults to `crates/rocx-core`; core is
  `rlib` with optional `python-bindings = ["dep:pyo3"]`. Normal native core,
  `rocx-mcp`, `rocx-layout` and `rocx-render` build paths do not activate it.
  `cargo --workspace` includes the `crates/rocx-layout/python` cdylib with
  unconditional PyO3; `--all-features` on core activates `python-bindings`
  and `python-tests`. The latter is not a dependency feature: it activates
  the Rust integration test `crates/rocx-core/tests/python_docx.rs`, which
  executes `uv ... python ... tests/python_docx/verify.py`. `[all-features]`
  checks and workspace lint/test/doc are therefore distinct from native
  default builds. PyO3 uses `abi3-py315`; the root lock includes `pyo3`,
  build-config, FFI and macros/backend. Neither nested Wasm lock does.
  `PYO3_PYTHON`, `tools/ci/configure_libpython.sh` and `LD_LIBRARY_PATH` show
  interpreter discovery/linking during checks; an ABI3 wheel is not a
  substitute for a native Python-free build. The `python_name()` calls from
  the Rust JSON protocol and analogous symbol names are wire spelling,
  not FFI or process calls. [#266][266]
- **Intentional Python SDK** — `python/rocx/**` (28 files), root
  `pyproject.toml`, `crates/rocx-core/src/adapters/python/*.rs` and its
  gated `adapters/mod.rs` entry, plus `crates/rocx-layout/{pyproject.toml,python/}`
  (experimental, unpublished layout binding). Core packaging uses Maturin
  (PEP 517), explicit `bindings = "pyo3"`, `module-name = "rocx._native"` and
  `pyo3/extension-module`; the layout manifest packages `rocx_layout`.
  Core SDK has no mandatory Python distribution dependencies beyond its
  interpreter/native extension; `interop` deliberately opts into
  python-docx. `tools/check_wheel.py` builds and checks an installed wheel;
  `tools/smoke_release_artifacts.py --wheel`, binding tests, samples and
  built SDK docs belong to the explicitly selected SDK lane.
- **Python provisioning and transitives** — `.python-version` pins 3.15.2;
  both SDK manifests declare `>=3.15,<3.16`. `uv.lock` records CPython-floor
  environments for extras/test/docs. `tools/ci/install_uv.sh` downloads
  pinned `uv`/`uvx`, with a checksum-verified wheel archive fallback; uv is
  a native executable but provisions/launches Python, installs requirements,
  and runs Maturin, pytest, MkDocs and Ruff. `uv run --no-project`,
  `--no-install-project` and `--no-sync` are not no-Python modes.
  `python-docx==1.2.0` brings lxml and typing-extensions; lxml is also a
  direct test/schema dependency (locked 6.1.3). `psycopg==3.3.9` pulls its
  CPython `psycopg-binary` distribution (bundled libpq) and conditional
  Windows tzdata. `pytest` and `pytest-asyncio` add their runner/plugin
  dependencies (e.g. pluggy, iniconfig, packaging and Pygments). MkDocs,
  Material and mkdocstrings-python pull the site stack, including PyYAML
  (`import yaml`), Jinja2, Markdown, pymdown extensions and Griffelib.
  `tests/mcp/requirements.txt` is a separate uv requirements input
  (anyio, jsonschema, lxml, MCP Python client, pytest, python-docx); e.g.
  the client's transport/validation and jsonschema dependencies belong to
  the test harness, not the Rust MCP executable. See the committed lock
  for the full root package and marker inventory. [#263][263],
  [#266][266], [#267][267], [#268][268], [#269][269]
- **JavaScript packages** — `javascript/package.json` uses native
  `prepack` → Bash `javascript/build.sh` → Cargo/Wasm, wasm-bindgen and
  shell/tar; `javascript/experimental-layout/Cargo.toml` also uses the
  native Rust layout/renderer. The Node/browser runtime bundles Wasm, not
  a Python extension. The editor and packed-consumer package manifests
  use Node/Vite/Svelte/TypeScript/Playwright, not Python install hooks.
  The locked esbuild uses a Node postinstall and optional platform binaries;
  the optional macOS `fsevents` tarball ships a prebuilt binary, so its
  upstream `node-gyp` build/prepublish commands are not part of normal
  checkout installation.
  The mandatory *qualification wrapper*, not `npm pack` itself, sets
  `PYTHON=$(uv run --no-sync python ...)` and executes Python. See below.
  [#265][265], [#266][266]
- **Developer hook** — `.pre-commit-config.yaml` uses `uv run --no-project
  cargo clippy --locked --workspace --all-features --all-targets`. Merely
  changing the launcher would still activate PyO3. Ruff is a native binary,
  but its Python-path hook currently launches it via `uvx --from ruff...`;
  plain rustfmt is already independent. [#269][269] splits native lint
  from Python SDK lint without unhooking either.

## Qualification, CI and docs

| Surface | Direct and hidden Python calls | Scope/retained evidence |
| --- | --- | --- |
| Native verification and impact selection | `.forgejo/workflows/ci.yml`, `docs.yml`, `javascript.yml` and `mcp.yml` extract base `tools/ci/impact.py` to scratch and run `python3`; `webapp.yml` similarly runs base `tools/ci/webapp_impact.py`. `renderer_member.py` resolves a Cargo member; the JS renderer branch has inline Python against its metadata. `tools/ci/test_{impact,renderer_member,webapp_impact}.py` test selectors. Rust CI provisions test extras or CPython for lint, uses all-feature checks (including `python-tests`) for core, and has dedicated Python wheel/layout jobs; the MSRV/MCP parity path also invokes Python. | [#266][266]; preserve exact-diff, trusted-base selector behavior, conservative failure fallbacks and required job results. Keep installed Python and interop independent. |
| Installed MCP | `.forgejo/workflows/mcp.yml` installs native MCP, but invokes `tools/validate_ooxml.py` and `pytest tests/mcp` through uv + the external Python requirements. `tools/mcp_parity_surface.py`, `tools/check_mcp_parity.py`, `tests/mcp_parity/{test_coverage,test_surface}.py` compare schemas to native interfaces and enforce coverage; `coverage.json` references Python test identifiers. `tests/mcp` (37 files) uses the Python MCP client/fixtures, and some tests call native Cargo/CLI oracle examples as subprocesses. Neither MCP application nor its Rust oracle examples call Python. | [#266][266]: port/split installed protocol, schemas, permissions/limits, error, surface/coverage and parity checks; keep independent DOCX/OOXML readback and fixtures outside the native lane. |
| Packed npm | `.forgejo/workflows/javascript.yml` sets up uv/test environment, runs schema acquisition/retry, catalog and scratch tests, then `javascript/tests/check-packed.sh`. `javascript/tests/parity/integration/provenance.py` wraps pack, installed provenance and offline source/Wasm rebuilds. `tests/javascript_parity/generate_fixtures.py` and `javascript/tests/parity/editor.py` generate fixtures, Python-binding expected outputs and independent readback. `parity/editor.mjs` launches the Python oracle by interpreter alias; `parity/inspection.mjs` embeds Python on stdin; `check-packed.sh` also invokes `examples/{plain,javascript_workflow}.py`, `tools/check_examples.py`, `tools/check_javascript.py`. `javascript/tests/test_packed_scratch.py` checks shell scratch lifecycle. `javascript/tests/parity/check-b0.sh` is a shell/Node/package path, not a separate Python runtime. | [#266][266]: retain packed installed Node/browser, offline replay and provenance, strict declarations, exact cross-binding bytes, anchor/inspection/error and untouched payload evidence. Split fixture/readback from native JS exercise. |
| Editor journeys | `tools/check_editor_browser.py` launches Python editor, LanguageTool helper and scenario children using `sys.executable`; scenario `tools/smoke_{core_review,direct_write,editor_demo,format_editor,language_editor,library_conflict,library_editor,paragraph_editor,rewrite_demo,text_editing_tools,workspace_tools}.py` use the WebDriver HTTP protocol, not a Python browser SDK. Several synthesize/read DOCX via python-docx/lxml and compare unchanged payloads. `tools/pg_test_library.py` provisions disposable PostgreSQL library fixtures via psycopg. Web Actions also contain inline venv Python for import/preflight and PostgreSQL driver/readiness, unittest selection, Firefox harness and bundle qualification. | Functional ownership [#261][261]–[#265][265]; [#266][266] for interpreter-free journeys and independent fixtures/readback. Preserve real geckodriver/Firefox, real PostgreSQL 19, concurrent save/restore, restart, stale edits, undo, preserved downloads and LanguageTool HTTP/JVM separation. |
| Layout and renderer verification | `tools/check_renderer_consumer.py` stages native/Wasm outputs, serves and drives Firefox/geckodriver. `tools/serve_layout_demo.py --smoke` stages verified packages and runs `javascript/experimental-layout/demo/smoke.mjs`; that Node harness invokes `check-downloads.py` with `PYTHON`/`python3` for package/readback and inline Python `zipfile`/base64 for source image byte comparison. `tools/tests/test_serve_layout_demo.py` checks staging/harness. | [#265][265] normal viewer staging; [#266][266] for portable browser/renderer checks and explicitly isolated independent download validation. Keep the existing layout claim gates. |
| OOXML/catalog and fixture evidence | `tools/validate_ooxml.py` uses lxml/libxml2 for pinned schema acquisition and OPC/schema checks; `tools/tests/test_{schema_download,catalog_validation}.py` exercise checks/retries. `tools/check_examples.py` runs Rust and Python examples, compares catalogs and independently validates DOCX; `tools/check_javascript.py` compares packed JS against Rust/Python plus readback. `tools/{check_catalog_layout,test_catalog_layout,probe_catalog_fonts,benchmark_layout}.py` diagnose catalogs/fonts/layout or measure performance, using installed Python layout and/or independent fixtures where applicable. | [#266][266]: preserve schema/OPC validity, digests, mutation/rejection tests, cross-binding exact-byte and diagnostic checks. SDK layout profiles and independent evidence may remain Python-only commands, not prerequisites to launch or qualify native outputs. |
| Unified docs and examples | `.forgejo/workflows/docs.yml` provisions the SDK/test/docs env for `tools/build_docs.py`; it extracts labeled snippets, executes Rust/Python examples and `check_examples.py`, stages downloads, builds `cargo doc --all-features`, uses `mkdocs.yml`/MkDocs/MkDocs Material/mkdocstrings with Python source paths, and verifies local HTML links/anchors. `docs/website/**`, `examples/ALL_FEATURES.md`, root `README.md`, `PYTHON_BINDINGS.md` and language-paired contracts contain intentional SDK commands/snippets. | [#267][267] splits native/JS docs generation/checks from explicit SDK docs and parity assembly. [#265][265] updates current editor/layout launch instructions, including `docs/EDITOR-BUNDLE.md`; [#263][263] updates `docs/{POSTGRES-LIBRARY,LIBRARY-MIGRATION,POSTGRES19-QUALIFICATION}.md` where describing current commands. [#266][266] updates live `tests/README.md`, JS parity, MCP and fixtures guidance; preserve historical Python-based evidence as history. |
| Release qualification and staging | `.forgejo/workflows/release.yml` mixes libpython, `tools/check_release.py`, all-feature native gates, Python schema/tests and wheel check, `cargo package`, `uvx maturin build`/`sdist`, `tools/smoke_release_artifacts.py --crate/--wheel`, and packed npm. Even its draft job requires uv + `tools/stage_forgejo_release.py`; staging is administrative tooling, not a deployed runtime. `tests/test_smoke_release_artifacts.py`, release/verification binding tests and `docs/RELEASING.md` provide fixtures/instructions. The editor tar remains a different path under `webapp.yml`/`just`. | [#268][268] splits native/npm artifact and draft staging paths from intentional wheel/sdist work; [#265][265] covers editor tar. Preserve tag/version/head, installed checks, artifact provenance and manual draft-only authorization. |

## Tracked Python source coverage

These are disjoint path groups. Counts cover source files, not call sites.
A Python harness that mixes product qualification and independent checks
must be split; calling the entire harness an oracle does not isolate it.

| Files at the audited revision | Count | Classification |
| --- | ---: | --- |
| `python/rocx/**/*.py` (including files directly in `python/rocx/`) | 28 | Intentional Python SDK, including `interop.py` and the native extension import. |
| `tests/python_bindings/**` | 99 | Intentional SDK/API contracts, installed parity, examples/readback/release/standards; isolate checks with a non-Python artifact input under [#266][266]/[#267][267]/[#268][268]. |
| `examples/*.py` | 13 | Intentional SDK examples/catalog and branded report test. `plain.py`, `fields.py`, `javascript_workflow.py`, `all_features.py` also feed mixed docs and/or parity; keep them as SDK examples, not native/JS prerequisites. |
| `crates/rocx-core/tests/fixtures/*.py`, `crates/rocx-core/tests/python_docx/verify.py` | 4 | Independent generators (imported-editor, table cells, numbering) and feature-gated readback. Keep generated inputs available to native tests and move the executing oracle out of mandatory native checks [#266][266]. |
| `crates/rocx-layout/tests/fixtures/**/*.py`, `crates/rocx-layout/tests/fonts/*.py` | 132 | Independent fixture generation/provenance/probes (128 DOCX/corpus scripts incl. direct files, 4 font helpers). Scripts use python-docx/XML/ZIP, Pillow (`PIL.Image` in `generate_inline_{gif,jpeg}.py`), Writer/LibreOffice and Poppler (`pdftotext`/`pdftoppm`), or FontTools (`fontTools`) outside the root lock. Native tests consume checked-in artifacts, not generators. |
| `crates/rocx-layout/tests/python_consumer.py` | 1 | Intentional experimental installed SDK geometry/edit/byte parity and independent DOCX readback. |
| `tests/mcp/*.py`, `tests/mcp_parity/*.py` | 39 | Installed native MCP Python client harness (37) and parity coverage tests (2); [#266][266] for harness, independent fixture/readback retained. |
| `javascript/tests/**/*.py`, `tests/javascript_parity/generate_fixtures.py`, `javascript/experimental-layout/demo/check-downloads.py` | 5 | Packed provenance/scratch tooling and mixture of SDK and independent DOCX witnesses; [#266][266] separates execution and evidence as above. |
| `tools/ci/*.py` | 6 | Shared and web-specific selectors and their tests [#266][266]. |
| `tools/tests/*.py` | 27 | `test_editor_demo` ([#261][261]/[#262][262]); `test_reviewed_replacement` (independent Rust edit readback); `test_webapp_*` ([#262][262] except library/library_http [#263][263]); `test_import_legacy_library` ([#263][263]); `test_{editor_rewrite,editor_stack,language_client,language_http,languagetool_runtime}` ([#264][264]); `test_serve_layout_demo` ([#265][265]); `test_{browser_runner,catalog_validation,schema_download}` ([#266][266], PG fixture portion [#263][263]). Many use docx/XML independently; port or split tests, never silently drop assertions. |
| `tools/migrations/import_legacy_library.py`, `tools/pg_test_library.py` | 2 | Offline product and PostgreSQL test provisioning [#263][263]. |
| `tools/serve_editor_demo.py`, `tools/webapp_*.py` | 13 | Text copy/HTTP and preserving adapters, library and history [#261][261]–[#263][263]. |
| `tools/{editor_rewrite,language_client,languagetool_runtime,run_editor_stack}.py` | 4 | Optional rewrite, separate proofreading and local service runner [#264][264]. |
| `tools/{bundle_editor,check_editor_bundle,serve_layout_demo}.py` | 3 | Editor archive/qualified launch and layout build/stage/serve [#265][265]. |
| `tools/check_editor_browser.py`, 11 editor `smoke_*.py` scenarios named above, `tools/check_renderer_consumer.py` | 13 | Native journey wrappers and independent observations [#266][266]. |
| `tools/{benchmark_layout,check_catalog_layout,check_examples,check_javascript,check_mcp_parity,generate_viewer_compatibility_fixture,mcp_parity_surface,probe_catalog_fonts,python_sync_evaluation,test_catalog_layout,validate_ooxml}.py` | 11 | [#266][266] for mandatory checks; viewer fixture remains independent, `python_sync_evaluation.py` is intentional SDK evaluation; optional layout/interop diagnostics may remain explicitly Python. Docs reuse of `check_examples` is [#267][267]. |
| `tools/build_docs.py` | 1 | Shared docs build [#267][267]. |
| `tools/{check_release,check_wheel,smoke_release_artifacts,stage_forgejo_release}.py`, `tests/test_smoke_release_artifacts.py` | 5 | [#268][268], with intentional wheel and installed SDK portion preserved. |
| **Total** | **406** | |

## Reproduce and close

Scope: versioned files at the baseline; ignored local venvs, build outputs
and third-party tool internals are not counted as repository paths.
The scan included extensionless scripts, aliases, inline heredocs, test
selectors, lock metadata and subprocess calls (including scripts with no
shebang). A match to `python` in a comment, typed API example, schema
spelling or historical note is not itself an execution dependency.

```sh
rev=7e24bd56
git ls-tree -r --name-only "$rev" | wc -l
git ls-tree -r --name-only "$rev" | grep -Ec '\.py$'
git ls-tree -r --name-only "$rev" |
  grep -Ei '(\.pyi?$|\.toml$|\.ya?ml$|Dockerfile|justfile|\.sh$|\.lock$|requirements|package.*\.json|^\.)'
git grep -IlEi 'python|pyo3|maturin|(^|[^a-z])uvx?([^a-z]|$)|pytest|\.py\b|docx|psycopg|mkdocs|fonttools|node-gyp' "$rev"
git grep -nE 'sys\.executable|Command::new|spawnSync|execFile|PYO3_PYTHON|PYTHONPATH|UV_NO_SYNC|libpython' "$rev"
```

Forgejo scopes [#261][261]–[#266][266] cover product replacement and test
isolation. A tracker search also found the landed hooks PR #253 and
existing CI/packaging work, but no open issue for unified docs, native
release staging, or native hooks; those deliverables are tracked in
[#267][267]–[#269][269] and cross-linked on [#260][260]. Keep the plain
build/pack/install/launch gate on a clean host/container without any
Python interpreter, uv, project venv or libpython, not merely a cleaned
`PATH`. Run compatible installed/native and browser workflows there
against real PostgreSQL 19 and standalone LanguageTool. Feed exact
fixtures and outputs across explicitly versioned/digest-bound boundaries
to the SDK and independent oracle jobs. Both sets of checks must remain
required where relevant; a passing clean-host run cannot establish
cross-binding parity or independent OOXML validity by itself.

[260]: http://forgejo.home/reinder/rocx/issues/260
[261]: http://forgejo.home/reinder/rocx/issues/261
[262]: http://forgejo.home/reinder/rocx/issues/262
[263]: http://forgejo.home/reinder/rocx/issues/263
[264]: http://forgejo.home/reinder/rocx/issues/264
[265]: http://forgejo.home/reinder/rocx/issues/265
[266]: http://forgejo.home/reinder/rocx/issues/266
[267]: http://forgejo.home/reinder/rocx/issues/267
[268]: http://forgejo.home/reinder/rocx/issues/268
[269]: http://forgejo.home/reinder/rocx/issues/269
