"""Build the checkout's experimental layout demo and serve it on localhost."""

import argparse
import os
import socket
import threading
import time
import urllib.request
from functools import partial
from hashlib import sha256
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[1]
EXPERIMENT = ROOT / "javascript/experimental-layout"
FIXTURES = ROOT / "crates/rocx-layout/tests"
FONT_SHA = "ac6e1cd9abc68c06cd7a56ea128d79b55fc0af4bc0be247b9f3737bf01ee11e4"
ALTERNATE_FONT_SHA = "0afd785d3eb73a66dcd69e9c9fa64426705d07b4812d6945aa60731812c5c208"


def stage_verified_package(dest, verified):
    """Copy the parity step's Wasm and JS; verify both files as served."""
    package = dest / "pkg"
    shutil.copytree(verified / "pkg", package)
    sums = "".join(
        f"{sha256((package / name).read_bytes()).hexdigest()}  {name}\n"
        for name in ("rocx.js", "rocx_bg.wasm")
    )
    if sums != (verified / "SHA256SUMS").read_text(encoding="ascii"):
        raise SystemExit("Staged layout package differs from the parity build")
    print("Staged layout JS and Wasm match the parity build SHA-256 digests.")


def stage(dest, verified_package=None):
    target = (ROOT / os.environ.get("CARGO_TARGET_DIR", "target")).resolve()
    if verified_package is None:
        cli = shutil.which("wasm-bindgen")
        if not cli:
            local_cli = target / "release/wasm-bindgen"
            cli = str(local_cli) if local_cli.is_file() else None
        if not cli or subprocess.check_output([cli, "--version"], text=True).strip() != "wasm-bindgen 0.2.130":
            raise SystemExit("Install the matching CLI: cargo install wasm-bindgen-cli --version 0.2.130 --locked")
    for name in (
        "index.html", "style.css", "main.mjs", "layout-worker.mjs",
        "page-presentation.mjs", "editor-keys.mjs", "source-selection.mjs",
    ):
        shutil.copyfile(EXPERIMENT / "demo" / name, dest / name)
    for prefix, filename, digest, license_name in (
        ("font", "DejaVuSans-subset.ttf", FONT_SHA, "LICENSE.txt"),
        ("alternate-font", "NotoSans-subset.ttf", ALTERNATE_FONT_SHA, "LICENSE-NotoSans.txt"),
    ):
        font = FIXTURES / "fonts" / filename
        if sha256(font.read_bytes()).hexdigest() != digest:
            raise SystemExit(f"Pinned layout fixture font checksum differs: {filename}")
        shutil.copyfile(font, dest / f"{prefix}.ttf")
        shutil.copyfile(FIXTURES / "fonts" / license_name, dest / f"{prefix.upper()}-LICENSE.txt")
        with (dest / f"{prefix}-atlas.json").open("wb") as atlas:
            subprocess.run(
                ["cargo", "run", "--locked", "--quiet", "-p", "rocx-layout",
                 "--example", "font_atlas", "--", font],
                cwd=ROOT, stdout=atlas, check=True,
            )
    for name in (
        "working-text.docx", "physical-font-sizes.docx", "physical-next-page-sections.docx",
        "physical-equal-columns-separator.docx",
        "physical-direct-faces-alt.docx",
        "physical-inherited-faces.docx",
        "physical-default-page-stories.docx", "physical-decimal-lists.docx",
        "physical-fixed-grid-table.docx",
        "physical-horizontal-table-span.docx",
        "physical-repeated-table-headers.docx",
        "physical-vertical-table-merge.docx",
        "physical-minimum-table-row-height.docx",
        "physical-exact-table-row-height.docx",
        "physical-exact-table-row-height-clip.docx",
        "physical-table-row-fragments.docx",
        "physical-direct-run-colors.docx",
        "physical-direct-hyperlink.docx",
        "physical-variant-story-links-linked.docx",
        "physical-hyperlink-picture-linked.docx",
        "physical-bookmark-link.docx",
        "physical-inline-png.docx",
        "physical-inline-jpeg.docx",
        "physical-minimum-line-spacing.docx",
        "physical-direct-underlines.docx",
        "physical-direct-left-tabs.docx",
        "physical-stored-simple-field.docx",
        "physical-stored-complex-field.docx",
        "physical-final-text-revisions.docx",
        "physical-inline-plain-text-control.docx",
        "physical-direct-footnote.docx",
        "physical-direct-footnote-long.docx",
        "physical-multiple-footnotes.docx",
        "physical-roman-lists.docx",
        "physical-letter-lists.docx",
        "physical-two-level-lists.docx",
        "physical-variant-page-stories.docx",
        "physical-odd-page-section.docx",
        "physical-page-borders.docx",
    ):
        shutil.copyfile(FIXTURES / "fixtures" / name, dest / name)
    if verified_package is not None:
        stage_verified_package(dest, verified_package)
        return
    subprocess.run(
        ["cargo", "build", "--locked", "--release", "--manifest-path", EXPERIMENT / "Cargo.toml",
         "--target", "wasm32-unknown-unknown", "--target-dir", target],
        cwd=ROOT, check=True,
    )
    subprocess.run(
        [cli, "--target", "web", "--out-dir", dest / "pkg", "--out-name", "rocx",
         target / "wasm32-unknown-unknown/release/rocx_js_experimental_layout.wasm"],
        check=True,
    )


def browser_check(server, script="smoke.mjs", *, collect_detached=False):
    """Run Firefox against the staged site; release driver, server and profile."""
    if not shutil.which("geckodriver"):
        raise SystemExit("The browser checks require geckodriver and Firefox")
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    driver_url = f"http://127.0.0.1:{port}"
    # Firefox Snap and geckodriver need a mutually visible profile directory.
    with tempfile.TemporaryDirectory(prefix="rocx-layout-firefox-", dir=Path.home()) as profile:
        args = ["geckodriver", "--port", str(port), "--profile-root", profile, "--log", "error"]
        if collect_detached:
            args.append("--allow-system-access")
        proc = subprocess.Popen(args, stdout=sys.stderr)
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            deadline = time.monotonic() + 10
            while True:
                if proc.poll() is not None:
                    raise SystemExit("geckodriver exited before accepting connections")
                try:
                    with urllib.request.urlopen(f"{driver_url}/status", timeout=1):
                        break
                except OSError:
                    if time.monotonic() >= deadline:
                        raise SystemExit("geckodriver did not become ready")
                    time.sleep(0.1)
            env = {**os.environ, "PYTHON": sys.executable}
            env["ROCX_VIEWPORT_FORCE_COLLECTION"] = "1" if collect_detached else "0"
            snap = Path("/snap/firefox/current/usr/lib/firefox/firefox")
            if snap.is_file():
                env.setdefault("FIREFOX_BIN", str(snap.resolve()))
            subprocess.run(
                ["node", EXPERIMENT / "demo" / script, f"http://127.0.0.1:{server.server_port}/", driver_url],
                env=env, check=True, timeout=120,
            )
        finally:
            server.shutdown()
            thread.join()
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()


def stage_viewport_witness(dest):
    from docx import Document

    fixture = dest / "working-text.docx"
    doc = Document(fixture)
    doc.paragraphs[0].runs[0].text = "Ae\u0301😀" + " small words" * 12 + "B"
    for i in range(1, 97):
        doc.add_paragraph(f"Page witness {i:03}: small words across lines.")
    doc.save(fixture)
    html = (dest / "index.html").read_text()
    module = '<script type="module" src="./main.mjs"></script>'
    assert html.count(module) == 1
    (dest / "viewport-witness.html").write_text(html.replace(
        module, '<script src="./viewport-probe.js"></script>\n' + module,
    ))
    shutil.copyfile(EXPERIMENT / "demo/viewport-probe.js", dest / "viewport-probe.js")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8000, help="HTTP port (default: 8000)")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--check", action="store_true", help="Build and verify staging, then exit")
    modes.add_argument("--smoke", action="store_true", help="Verify real Firefox layout, edits and downloads (requires python-docx, Node and geckodriver)")
    modes.add_argument("--viewport-witness", action="store_true", help="Run the long-DOCX Firefox viewport diagnostic (requires python-docx, Node and geckodriver)")
    parser.add_argument("--collect-detached", action="store_true", help="With --viewport-witness, request forced Firefox collection in the disposable test profile")
    parser.add_argument("--verified-package", type=Path, help="Stage a parity-tested pkg/ directory with its SHA256SUMS instead of rebuilding Wasm")
    args = parser.parse_args()
    if args.collect_detached and not args.viewport_witness:
        parser.error("--collect-detached requires --viewport-witness")
    preferred = Path("/tmp/opencode")
    with tempfile.TemporaryDirectory(prefix="rocx-layout-demo.", dir=preferred if preferred.is_dir() else None) as tmp:
        dest = Path(tmp)
        stage(dest, args.verified_package)
        if args.check:
            print("Layout demo staged successfully.")
            return
        if args.viewport_witness:
            stage_viewport_witness(dest)
        handler = partial(SimpleHTTPRequestHandler, directory=str(dest))
        browser = args.smoke or args.viewport_witness
        with ThreadingHTTPServer(("127.0.0.1", 0 if browser else args.port), handler) as server:
            if browser:
                browser_check(
                    server, "viewport-witness.mjs" if args.viewport_witness else "smoke.mjs",
                    collect_detached=args.collect_detached,
                )
                return
            print(f"Open http://127.0.0.1:{server.server_port}/ (Ctrl-C to stop)", flush=True)
            server.serve_forever()


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        pass
    except subprocess.CalledProcessError as exc:
        sys.exit(exc.returncode or 1)
