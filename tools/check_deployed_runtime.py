"""Audit final runtime images and exercise the shipped editor archive on Linux."""

import argparse
from contextlib import contextmanager, nullcontext
from hashlib import sha256
from io import BytesIO
import json
import os
from pathlib import Path, PurePosixPath
import re
import signal
import stat
import subprocess
import tarfile
import tempfile
import time
from urllib.error import HTTPError
from urllib.parse import urlencode
from urllib.request import ProxyHandler, Request, build_opener
from uuid import uuid4
from xml.etree import ElementTree
from zipfile import ZipFile

DOCX = "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
HTTP = build_opener(ProxyHandler({}))
RUNTIME_NAME = re.compile(
    r"(?:python(?:[0-9.]+)?[dmt]?|pypy(?:[0-9.]+)?|uvx?|libpython.*|pyo3(?:[._-].*)?)",
    re.IGNORECASE,
)
NATIVE_SYMBOL = re.compile(r"\b(?:Py[A-Z_]\w*|_Py\w+)(?:@|\s|$)|4pyo3(?:_|\d)")
WORD = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
CARGO_PYO3_INDEX = re.compile(
    r"registry/index/index\.crates\.io-[a-f0-9]+/\.cache/py/o3/pyo3(?:-[a-z-]+)?"
)
PYTHON_EXTENSION = re.compile(r"\.(?:abi3\.so|cpython-[^.]+\.so|pyd)$", re.IGNORECASE)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def forbidden_runtime(name):
    # A directory containing GCC's optional Python pretty-printing scripts
    # is not an interpreter or libpython. Inspect the actual payload names.
    basename = PurePosixPath(name).name.removesuffix(" (deleted)")
    return RUNTIME_NAME.fullmatch(basename) is not None or PYTHON_EXTENSION.search(basename) is not None


def is_cargo_pyo3_index_record(root, path, mode):
    # Cargo records optional workspace packages in its sparse registry index
    # even when it never links them. This allowance is for a separately
    # mounted *build cache*, never an image, bundle, symlink or executable.
    if not stat.S_ISREG(mode) or mode & 0o111 or not CARGO_PYO3_INDEX.fullmatch(path.relative_to(root).as_posix()):
        return False
    with path.open("rb") as stream:
        return stream.read(5) == b"\x03\x02\x00\x00\x00"


def audit_cargo_cache(root):
    findings = []
    for path in root.rglob("*"):
        mode = path.lstat().st_mode
        if not stat.S_ISDIR(mode) and forbidden_runtime(path.name) and not is_cargo_pyo3_index_record(root, path, mode):
            findings.append(path.relative_to(root).as_posix())
    require(not findings, f"Python runtime files in the demo build cache: {', '.join(findings[:12])}")


def docker(*args):
    stderr = subprocess.STDOUT if args[0] == "logs" else None
    return subprocess.check_output(["docker", *args], text=True, stderr=stderr, timeout=60).strip()


def audit_runtime(container):
    # Read the actual final root filesystem; no interpreter, shell, or scanner
    # is installed or injected into the container being tested.
    with subprocess.Popen(["docker", "export", container], stdout=subprocess.PIPE) as process:
        findings = []
        try:
            with tarfile.open(fileobj=process.stdout, mode="r|") as filesystem:
                for member in filesystem:
                    if not member.isdir() and forbidden_runtime(member.name):
                        findings.append(member.name)
        finally:
            process.stdout.close()
        require(process.wait(timeout=60) == 0, f"could not export runtime {container}")
    require(not findings, f"Python runtime files in {container}: {', '.join(findings[:12])}")


@contextmanager
def created(image, *args, options=()):
    # Docker create/start pins the inspected filesystem and the running
    # process to the same container, even if the image tag moves.
    container = docker("create", *options, image, *args)
    try:
        yield container
    finally:
        docker("rm", "--force", "--volumes", container)


def unpack_editor(archive, destination):
    seen = set()
    with tarfile.open(archive) as bundle:
        for member in bundle:
            path = PurePosixPath(member.name)
            require(
                not path.is_absolute() and ".." not in path.parts and path.parts[:1] == ("rocx-editor",)
                and member.name == path.as_posix() and path not in seen
                and (member.isfile() or member.isdir()),
                f"unexpected editor archive entry: {member.name!r}",
            )
            require(
                not forbidden_runtime(member.name)
                and path.suffix.lower() not in {".py", ".pyc", ".pyd", ".whl", ".jar"},
                f"unexpected Python or LanguageTool payload: {member.name}",
            )
            seen.add(path)
        for entry in ("start-editor", "bin/rocx-web", "javascript/editor-demo/dist/index.html"):
            require(PurePosixPath("rocx-editor", entry) in seen, f"editor bundle lacks {entry}")
        bundle.extractall(destination, filter="data")
    root = destination / "rocx-editor"
    for entry in ("start-editor", "bin/rocx-web"):
        mode = (root / entry).stat().st_mode
        require((root / entry).is_file() and mode & 0o111 == 0o111, f"not executable: {entry}")
    return root


def audit_editor_elf(binary):
    elf = subprocess.check_output(
        ["readelf", "--wide", "--file-header", "--dynamic", "--symbols", binary],
        text=True, timeout=30,
    )
    require("ELF Header:" in elf, f"not a native editor executable: {binary}")
    require("libpython" not in elf.lower() and not NATIVE_SYMBOL.search(elf),
            f"Python or PyO3 linkage in {binary}")
    print("Editor ELF dependencies:", ", ".join(re.findall(r"Shared library: \[(.+?)\]", elf)), flush=True)
    print(f"Editor binary SHA-256: {sha256(binary.read_bytes()).hexdigest()}", flush=True)


def request(url, payload=None, content_type="application/json", status=200):
    headers = {"Content-Type": content_type} if payload is not None else {}
    if isinstance(payload, dict):
        payload = json.dumps(payload).encode()
    try:
        response = HTTP.open(Request(url, payload, headers), timeout=15)
    except HTTPError as error:
        response = error
    with response:
        body = response.read()
        require(response.status == status, f"{url}: expected HTTP {status}, got {response.status}: {body[:400]!r}")
        return body


def wait_editor(container, timeout=30):
    deadline = time.monotonic() + timeout
    started = docker("inspect", "--format", "{{.State.StartedAt}}", container)
    while time.monotonic() < deadline:
        logs = docker("logs", "--since", started, container)
        # The Node adapter also logs a loopback port. Connect only to the
        # native editor, taking the latest announcement after each restart.
        matches = re.findall(r"^Open (http://127\.0\.0\.1:[1-9][0-9]{0,4})/", logs, re.MULTILINE)
        if matches:
            return matches[-1]
        if docker("inspect", "--format", "{{.State.Running}}", container) != "true":
            raise ValueError(f"shipped editor exited during startup:\n{logs[-3000:]}")
        time.sleep(0.5)
    raise ValueError(f"shipped editor did not announce its loopback port:\n{logs[-3000:]}")


@contextmanager
def language_service(image):
    with created(image, options=["--publish", "127.0.0.1::8081"]) as container:
        audit_runtime(container)
        image_id = docker("inspect", "--format", "{{.Image}}", container)
        docker("start", container)
        address = docker("port", container, "8081/tcp")
        require(re.fullmatch(r"127\.0\.0\.1:[1-9][0-9]{0,4}", address), f"unusable LanguageTool address: {address}")
        base = f"http://{address}"
        deadline = time.monotonic() + 90
        while time.monotonic() < deadline:
            try:
                languages = json.loads(request(f"{base}/v2/languages"))
                require(any(lang["longCode"] == "en-US" for lang in languages), "LanguageTool lacks en-US")
                print(f"PASS: actual LanguageTool entrypoint ({image_id}) is ready at {base} without Python", flush=True)
                break
            except OSError:
                if docker("inspect", "--format", "{{.State.Running}}", container) != "true":
                    raise ValueError(f"LanguageTool exited during startup: {docker('logs', container)}") from None
                time.sleep(0.25)
        else:
            raise ValueError("LanguageTool did not become ready")
        yield base


def package(bytes_):
    with ZipFile(BytesIO(bytes_)) as archive:
        return {name: archive.read(name) for name in archive.namelist()}


def preserving_edit(base, source, before, *, durable=False):
    def core(action, payload, status=200):
        return json.loads(request(f"{base}/api/core/{action}", payload, status=status))

    def key(model):
        return {field: model[field] for field in ("opening", "revision")}

    def download(model):
        return download_editor(base, model)

    name = f"Deployment smoke {uuid4()}"

    def save(model, prior=None):
        payload = {**key(model), "sourceSha256": model["sourceSha256"], "name": name,
                   "document": prior["document"] if prior else None, "base": prior["revision"] if prior else None,
                   "requestId": str(uuid4())}
        return json.loads(request(f"{base}/api/library/save", payload))

    original = json.loads(request(f"{base}/api/core/open", source, DOCX))
    require(download(original) == source, "opening did not preserve the original DOCX")
    first = save(original) if durable else None
    rows = [row for row in original["rows"] if row["text"] == before and row["writeCandidate"]]
    require(len(rows) == 1, f"expected one writable paragraph with text {before!r}, found {len(rows)}")
    row = rows[0]
    after = "Edited in a runtime without Python 🌱"
    write = {**key(original), "sourceSha256": sha256(source).hexdigest(),
             "row": row["id"], "expectedOld": before, "text": after}
    edited = core("write", write)
    core("write", write, status=409)
    saved = download(edited)
    require(sha256(saved).hexdigest() == edited["sourceSha256"], "download differs from the edited revision")
    old_parts, new_parts = package(source), package(saved)
    require(old_parts.pop("word/document.xml") != new_parts.pop("word/document.xml") and old_parts == new_parts,
            "edit did not preserve the non-main DOCX parts")
    reopened = json.loads(request(f"{base}/api/core/open", saved, DOCX))
    require(any(row["text"] == after for row in reopened["rows"]), "edit did not survive reopening")
    head = save(edited, first) if durable else None
    require(download(core("undo", key(edited))) == source, "undo did not restore exact original bytes")
    return first, head, saved


def download_editor(base, model, *, original=False):
    revision = model["originalRevision" if original else "revision"]
    query = urlencode({"opening": model["opening"], "revision": revision})
    return request(f"{base}/api/core/download?{query}")


def check_toolbar(base, source, before):
    # Representative deployed toolbar witness, separate from the full native
    # toolbar suite. Read the exact changed range from OOXML, not UI state.
    opened = json.loads(request(f"{base}/api/core/open", source, DOCX))
    rows = [row for row in opened["rows"] if row["text"] == before and row.get("formatCandidate")]
    require(len(rows) == 1 and len(before) > 1, "toolbar fixture needs one format-capable plain paragraph")
    payload = {field: opened[field] for field in ("opening", "revision", "sourceSha256")}
    payload |= {"row": rows[0]["id"], "start": 0, "end": 1, "kind": "bold", "value": True}
    formatted = json.loads(request(f"{base}/api/core/format", payload))
    request(f"{base}/api/core/format", payload, status=409)
    before_parts, after_parts = package(source), package(download_editor(base, formatted))
    before_parts.pop("word/document.xml")
    document = ElementTree.fromstring(after_parts.pop("word/document.xml"))
    require(before_parts == after_parts, "toolbar edit changed an unrelated DOCX part")
    paragraphs = document.findall(f"{WORD}body/{WORD}p")
    selected = [paragraph for paragraph in paragraphs
                if "".join(node.text or "" for node in paragraph.iter(f"{WORD}t")) == before]
    require(len(selected) == 1, "toolbar changed the selected paragraph text")
    runs = []
    for run in selected[0].findall(f"{WORD}r"):
        text = "".join(node.text or "" for node in run.findall(f"{WORD}t"))
        bold = run.find(f"{WORD}rPr/{WORD}b")
        if text:
            runs.append((text, bold is not None and bold.get(f"{WORD}val", "true") in {"true", "1", "on"}))
    require(runs == [(before[0], True), (before[1:], False)], f"incorrect Bold scope in shipped output: {runs!r}")
    undo_key = {field: formatted[field] for field in ("opening", "revision")}
    undone = json.loads(request(f"{base}/api/core/undo", undo_key))
    require(download_editor(base, undone) == source, "toolbar undo did not restore exact original bytes")


def check_guarded_formatting(base, source):
    """Replay the #277 parity cases against the deployed HTTP entrypoint."""
    thick_text, mirror_text = "Plain 🌱 range", "Unsupported property"

    def core(action, data, status=200):
        return json.loads(request(f"{base}/api/core/{action}", data, status=status))

    def key(model):
        return {field: model[field] for field in ("opening", "revision")}

    def only(rows, text):
        matches = [row for row in rows if row["text"] == text]
        require(len(matches) == 1, f"expected one guarded fixture row with {text!r}")
        return matches[0]

    def selected_run(document):
        paragraphs = [
            paragraph for paragraph in document.findall(f"{WORD}body/{WORD}p")
            if "".join(node.text or "" for node in paragraph.iter(f"{WORD}t")) == thick_text
        ]
        require(len(paragraphs) == 1, "whole-run Bold changed the thick-underlined paragraph text")
        runs = paragraphs[0].findall(f"{WORD}r")
        require(len(runs) == 1, "whole-run Bold changed the original run boundaries")
        return runs[0]

    before_parts = package(source)
    before_xml = ElementTree.fromstring(before_parts.pop("word/document.xml"))
    before_run = selected_run(before_xml)
    before_underline = before_run.find(f"{WORD}rPr/{WORD}u")
    require(before_underline is not None and before_underline.get(f"{WORD}val") == "thick"
            and before_run.find(f"{WORD}rPr/{WORD}b") is None, "not the authored thick-underline control")
    mirror_paragraphs = [
        paragraph for paragraph in before_xml.findall(f"{WORD}body/{WORD}p")
        if "".join(node.text or "" for node in paragraph.iter(f"{WORD}t")) == mirror_text
    ]
    require(len(mirror_paragraphs) == 1
            and mirror_paragraphs[0].find(f"{WORD}pPr/{WORD}mirrorIndents") is not None,
            "not the authored mirrorIndents control")

    opened = json.loads(request(f"{base}/api/core/open", source, DOCX))
    thick = only(opened["rows"], thick_text)
    mirror = only(opened["rows"], mirror_text)
    require(thick.get("formatCandidate") is True, "native editor hides legal whole-run Bold over thick underline")
    require(mirror.get("formatCandidate") is False, "native editor offers Bold on mirrorIndents")
    baseline = core("history", key(opened))
    require(len(baseline["entries"]) == 1, "fresh guarded document already has history")
    payload = {**key(opened), "sourceSha256": opened["sourceSha256"], "kind": "bold", "value": True}
    astral = thick_text.index("🌱")
    for row, start, end, description in (
        (thick, astral, astral + 1, "unsupported thick-underline split"),
        (mirror, 0, len(mirror_text), "mirrorIndents"),
    ):
        core("format", {**payload, "row": row["id"], "start": start, "end": end}, status=422)
        require(core("history", key(opened)) == baseline, f"{description} published a revision")
        require(download_editor(base, opened) == source, f"{description} changed the downloaded bytes")

    formatted = core("format", {**payload, "row": thick["id"], "start": 0, "end": len(thick_text)})
    require(formatted["opening"] == opened["opening"] and formatted["revision"] != opened["revision"],
            "whole-run Bold did not commit a new revision of the same opening")
    exact = download_editor(base, formatted)
    require(sha256(exact).hexdigest() == formatted["sourceSha256"], "whole-run Bold download lost its digest")
    after_parts = package(exact)
    after_xml = ElementTree.fromstring(after_parts.pop("word/document.xml"))
    require(after_parts == before_parts, "whole-run Bold changed a non-main package part")
    after_properties = selected_run(after_xml).find(f"{WORD}rPr")
    require(after_properties is not None, "whole-run Bold removed the run properties")
    bold = after_properties.findall(f"{WORD}b")
    require(len(bold) == 1 and bold[0].get(f"{WORD}val", "true") in {"true", "1", "on"},
            "whole-run Bold did not set the direct toggle")
    after_properties.remove(bold[0])
    require(ElementTree.tostring(after_xml) == ElementTree.tostring(before_xml),
            "whole-run Bold changed more than the intended toggle, including possible underline loss")
    undone = core("undo", key(formatted))
    require(undone["sourceSha256"] == sha256(source).hexdigest()
            and download_editor(base, undone) == source, "guarded formatting undo did not restore exact source bytes")
    print("PASS: whole-run Bold retains thick underline and exact undo; partial split and mirrorIndents publish no revision",
          flush=True)


def restart_editor(container):
    docker("stop", "--time", "5", container)
    docker("start", container)
    return wait_editor(container)


def verify_library(container, first, head, source, edited):
    base = restart_editor(container)
    doc = {"document": head["document"]}
    opened = json.loads(request(f"{base}/api/library/open", doc))
    require(opened["saved"] == head, "restarted service did not reopen the latest save")
    require(download_editor(base, opened["model"]) == edited, "restarted service changed the edited bytes")
    require(download_editor(base, opened["model"], original=True) == source, "restarted service changed the original bytes")
    restore = {**doc, "base": head["revision"], "revision": first["revision"], "requestId": str(uuid4())}
    request(f"{base}/api/library/restore", {**restore, "base": first["revision"]}, status=409)
    restored = json.loads(request(f"{base}/api/library/restore", restore))
    require(restored["sha256"] == first["sha256"] and restored["revision"] not in {first["revision"], head["revision"]},
            "restore did not append a new durable head with the selected bytes")
    base = restart_editor(container)
    require(json.loads(request(f"{base}/api/library/restore", restore)) == restored,
            "exact restore retry did not replay its durable receipt")
    opened = json.loads(request(f"{base}/api/library/open", doc))
    history = json.loads(request(f"{base}/api/library/history", doc))
    require(opened["saved"] == restored and history["revisions"] == [restored, head, first],
            "restored head and both earlier saves were not durable")
    require(download_editor(base, opened["model"]) == source, "restored head changed the selected DOCX bytes")
    print("PASS: PostgreSQL saves and exact-byte restore survive editor restarts", flush=True)


def check_editor(archive, image, source, before, language_url, durable, guarded_source=None):
    with tempfile.TemporaryDirectory(prefix="rocx-deployed-runtime-") as temp:
        options = [
            "--init", "--network", "host", "--read-only", "--cap-drop", "ALL",
            "--security-opt", "no-new-privileges", "--tmpfs", "/tmp", "--env", "HOME=/tmp",
            "--env", f"ROCX_LANGUAGETOOL_URL={language_url or 'http://127.0.0.1:1'}",
        ]
        if durable:
            options += ["--env", "ROCX_DATABASE_URL"]
        args = ["--port", "0"]
        if archive:
            root = unpack_editor(archive, Path(temp))
            audit_editor_elf(root / "bin/rocx-web")
            options += [
                "--user", "65534:65534",
                "--mount", f"type=bind,src={root},dst=/opt/rocx-editor,readonly",
                "--workdir", "/opt/rocx-editor",
            ]
            args.insert(0, "./start-editor")
        with created(image, *args, options=options) as container:
            audit_runtime(container)
            image_id = docker("inspect", "--format", "{{.Image}}", container)
            if not archive:
                entry = json.loads(docker("inspect", "--format", "{{json .Config.Entrypoint}}", container))
                require(entry == ["/opt/rocx-editor/start-editor"], f"unexpected shipped entrypoint: {entry!r}")
                binary = Path(temp) / "rocx-web"
                docker("cp", f"{container}:/opt/rocx-editor/bin/rocx-web", str(binary))
                audit_editor_elf(binary)
            print(f"Editor smoke runtime image: {image_id}", flush=True)
            if archive:
                print(f"Editor archive SHA-256: {sha256(archive.read_bytes()).hexdigest()}", flush=True)
            docker("start", container)
            base = wait_editor(container)
            require(b"<html" in request(f"{base}/").lower(), "shipped editor did not serve its compiled UI")
            first, head, edited = preserving_edit(base, source, before, durable=durable)
            check_toolbar(base, source, before)
            if guarded_source is not None:
                check_guarded_formatting(base, guarded_source)
            prefix = "🌱 I "
            reply = request(f"{base}/api/language/check", {"text": f"{prefix}definately agree.", "language": "en-US"},
                            status=200 if language_url else 503)
            if language_url:
                offset = len(prefix.encode("utf-16-le")) // 2
                require(any("definitely" in match["replacements"] and match["offset"] == offset
                            and match["length"] == len("definately") for match in json.loads(reply)["matches"]),
                        "the live proofreading correction did not match the expected UTF-16 range")
            print("PASS: shipped editor starts, edits, applies scoped Bold, reopens, undoes and exports without Python",
                  flush=True)
            if durable:
                verify_library(container, first, head, source, edited)


def check_demo(checkout, image, source, before, guarded_source=None):
    # Exercise the actual Just recipe, including its normal build step. Only
    # committed checkout inputs enter the container, not the caller's venv,
    # build directory, home directory, or path.
    with tempfile.TemporaryDirectory(prefix="rocx-demo-runtime-") as temp:
        root = Path(temp) / "checkout"
        root.mkdir()
        cargo_cache = Path(temp) / "cargo-cache"
        cargo_cache.mkdir()
        with subprocess.Popen(["git", "-C", checkout, "archive", "HEAD"], stdout=subprocess.PIPE) as process:
            with tarfile.open(fileobj=process.stdout, mode="r|") as archive:
                archive.extractall(root, filter="data")
            require(process.wait(timeout=30) == 0, "could not stage the Just recipe for testing")
        options = [
            "--init", "--network", "host", "--cap-drop", "ALL", "--security-opt", "no-new-privileges",
            "--user", f"{os.getuid()}:{os.getgid()}", "--env", "HOME=/tmp", "--env", "CARGO_HOME=/build-cargo",
            "--mount", f"type=bind,src={cargo_cache},dst=/build-cargo",
            "--mount", f"type=bind,src={root},dst=/work",
            "--workdir", "/work", "--env", "ROCX_LANGUAGETOOL_URL=http://127.0.0.1:1",
        ]
        with created(image, "just", "demo", "0", options=options) as container:
            audit_runtime(container)
            print(f"Demo runtime image: {docker('inspect', '--format', '{{.Image}}', container)}", flush=True)
            docker("start", container)
            base = wait_editor(container, timeout=360)
            require(b"<html" in request(f"{base}/").lower(), "just demo did not serve its compiled UI")
            preserving_edit(base, source, before)
            check_toolbar(base, source, before)
            if guarded_source is not None:
                check_guarded_formatting(base, guarded_source)
            # Check again after an npm/cargo/Just build in the dev image.
            audit_runtime(container)
            audit_cargo_cache(cargo_cache)
            paths = docker("exec", container, "sh", "-c",
                           'for exe in /proc/[0-9]*/exe; do readlink "$exe" || :; done').splitlines()
            native = [PurePosixPath(path) for path in paths if path.endswith("/rocx-web")]
            require(len(native) == 1 and native[0].is_relative_to("/work"), f"unexpected demo host process: {native}")
            require(not any(forbidden_runtime(path) for path in paths), "unexpected Python process in just demo")
            audit_editor_elf(root / Path(native[0].relative_to("/work")))
            print("PASS: just demo builds and starts the native host in a clean container", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--audit-image", action="append", default=[], metavar="IMAGE",
                        help="verify the named final service image contains no Python runtime")
    editor = parser.add_mutually_exclusive_group()
    editor.add_argument("--editor-bundle", type=Path)
    editor.add_argument("--editor-image", help="exercise the final editor image's configured entrypoint")
    editor.add_argument("--demo-checkout", type=Path, help="exercise just demo from this checkout's HEAD")
    parser.add_argument("--demo-image", help="clean Linux dev image containing Node, Rust and Just")
    parser.add_argument("--editor-base-image", help="clean runtime image with the editor's required OS tools")
    parser.add_argument("--fixture", type=Path, help="independently generated DOCX with a writable paragraph")
    parser.add_argument("--guarded-format-fixture", type=Path,
                        help="independently generated #277 thick-underline and mirrorIndents controls")
    parser.add_argument("--original-text", default="Patch me")
    language = parser.add_mutually_exclusive_group()
    language.add_argument("--language-url", help="running private LanguageTool service on this test host")
    language.add_argument("--languagetool-image", help="launch and audit the final LanguageTool image")
    parser.add_argument("--exercise-library", action="store_true",
                        help="write a test document to the disposable database in ROCX_DATABASE_URL")
    args = parser.parse_args()
    if not (args.audit_image or args.editor_bundle or args.editor_image or args.demo_checkout or args.languagetool_image):
        parser.error("select an image audit, editor smoke, or just demo smoke")
    if args.editor_bundle and not args.editor_base_image:
        parser.error("--editor-bundle requires --editor-base-image")
    if args.demo_checkout and not args.demo_image:
        parser.error("--demo-checkout requires --demo-image")
    if (args.editor_bundle or args.editor_image or args.demo_checkout) and not args.fixture:
        parser.error("editor smoke requires --fixture")
    if args.guarded_format_fixture and not (args.editor_bundle or args.editor_image or args.demo_checkout):
        parser.error("--guarded-format-fixture requires an editor smoke")
    if args.exercise_library and (not (args.editor_bundle or args.editor_image) or not os.environ.get("ROCX_DATABASE_URL")):
        parser.error("--exercise-library requires an editor and ROCX_DATABASE_URL set to a disposable test database")
    for image in args.audit_image:
        with created(image) as container:
            audit_runtime(container)
            print(f"PASS: no Python runtime paths in {image} ({docker('inspect', '--format', '{{.Image}}', container)})")
    guarded_source = args.guarded_format_fixture.read_bytes() if args.guarded_format_fixture else None
    with language_service(args.languagetool_image) if args.languagetool_image else nullcontext(args.language_url) as url:
        if args.editor_bundle or args.editor_image:
            check_editor(args.editor_bundle, args.editor_image or args.editor_base_image, args.fixture.read_bytes(),
                         args.original_text, url, args.exercise_library, guarded_source)
        if args.demo_checkout:
            check_demo(args.demo_checkout, args.demo_image, args.fixture.read_bytes(), args.original_text, guarded_source)


if __name__ == "__main__":
    def interrupted(signum, _frame):
        # Unwind the run-owned Docker/temporary directory contexts.
        raise SystemExit(128 + signum)

    signal.signal(signal.SIGHUP, interrupted)
    signal.signal(signal.SIGTERM, interrupted)
    try:
        main()
    except (ValueError, OSError, subprocess.SubprocessError, tarfile.TarError) as error:
        raise SystemExit(f"Deployment qualification failed: {error}") from None
