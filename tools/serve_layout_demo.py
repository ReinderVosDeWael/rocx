"""Run independent Firefox/DOCX checks for the checkout's layout demo."""

import argparse
import os
import socket
import threading
import time
import urllib.request
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[1]
EXPERIMENT = ROOT / "javascript/experimental-layout"


def layout_command(verified_package):
    command = ["node", str(ROOT / "tools/serve_layout_demo.mjs")]
    if verified_package is not None:
        command.extend(["--verified-package", str(verified_package)])
    return command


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
    command = layout_command(args.verified_package)
    if not (args.smoke or args.viewport_witness):
        # Preserve the old command for checkouts/bookmarks without maintaining
        # a second implementation of the launcher or stager.
        command.extend(["--check"] if args.check else ["--port", str(args.port)])
        os.execvp(command[0], command)
    preferred = Path("/tmp/opencode")
    with tempfile.TemporaryDirectory(prefix="rocx-layout-demo.", dir=preferred if preferred.is_dir() else None) as tmp:
        dest = Path(tmp)
        subprocess.run([*command, "--stage", dest], check=True)
        if args.viewport_witness:
            stage_viewport_witness(dest)
        handler = partial(SimpleHTTPRequestHandler, directory=str(dest))
        with ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
            browser_check(
                server, "viewport-witness.mjs" if args.viewport_witness else "smoke.mjs",
                collect_detached=args.collect_detached,
            )


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        pass
    except subprocess.CalledProcessError as exc:
        sys.exit(exc.returncode or 1)
