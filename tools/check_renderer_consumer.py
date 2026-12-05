"""Qualify the native and Firefox Wasm page painters without the demo."""

import contextlib
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import shutil
import signal
import socket
import subprocess
import tempfile
from threading import Thread
import time
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen


ROOT = Path(__file__).resolve().parents[1]
WASM = ROOT / "javascript/experimental-layout"
FIXTURES = ROOT / "crates/rocx-layout/tests"
SCENES = (
    "renderer-mixed-sections", "direct-run-colors", "direct-underlines",
    "default-page-stories", "metadata-page-stories", "variant-page-stories", "colored-page-stories",
    "page-cache-stories-plain", "page-cache-stories-locked",
    "odd-page-section", "page-borders",
    "inline-png", "inline-jpeg", "inline-bmp", "inline-tiff", "inline-crop",
    "equal-columns-separator", "decimal-lists", "numbering-alias-override", "numbering-level-replacement-start",
    "mixed-list-labels-legal", "numbering-restart-never", "catalog-numbering-bullets", "catalog-numbering-replacement-ascii",
    "multilevel-overrides-ordered",
    "list-suffix-space", "list-suffix-nothing",
    "numbering-heading-associated",
    "numbering-alignment-right",
    "numbering-punctuation-current",
    "numbering-restart-custom",
    "nested-list-gutters-replacement",
    "numbered-table-cells-separate",
    "numbered-margin-story",
    "catalog-numbering-deep-wide-unstyled",
    "catalog-numbering-deep-wide",
    "inline-ellipse-fit", "inline-ellipse-recolor", "inline-ellipse-spill",
    "math-fraction-stacked", "math-fraction-spill", "math-fraction-literal",
    "column-chart-positive", "column-chart-negative", "column-chart-fractional", "column-chart-wider", "column-chart-zero",
    "labeled-shape-rectangle", "labeled-shape-ellipse",
    "labeled-shape-textbox-mixed",
    "floating-textbox-normal", "floating-textbox-short",
    "inline-flip-horizontal", "inline-flip-vertical", "inline-flip-off",
    "inline-rotation-zero", "inline-rotation-quarter", "inline-rotation-half", "inline-rotation-three-quarter",
    "bookmarks-plain", "bookmarks-overlap", "bookmarks-nested",
    "cross-bookmarks-plain", "cross-bookmarks",
    "hyperlink-break-plain", "hyperlink-break-line",
    "hyperlink-tab-plain", "hyperlink-tab-left",
    "hyperlink-picture-plain", "hyperlink-picture-linked",
    "locked-ref-literal", "locked-ref-simple", "locked-ref-complex", "locked-ref-unresolved",
    "nested-cache-literal", "nested-cache-nested",
    "nested-complex-cache-literal", "nested-complex-cache-nested",
    "header-links-plain", "header-links-local", "header-links-inherited",
    "footer-links-plain", "footer-links-local", "footer-links-inherited",
    "variant-story-links-plain", "variant-story-links-linked",
    "comment-ranges-plain", "comment-ranges-simple", "comment-ranges-rich", "comment-ranges-metadata",
    "cross-comments-plain", "cross-comments-linked",
    "multiple-footnotes", "multiple-footnotes-spill", "direct-hyperlink", "direct-hyperlink-alternate",
    "fixed-grid-table", "horizontal-table-span", "vertical-table-merge",
    "repeated-table-headers", "table-row-fragments", "renderer-table-layers",
    "locked-weight-regular", "locked-weight-off", "locked-weight-bold", "locked-weight-narrow", "locked-weight-terminal",
    "locked-weight-final-text", "locked-weight-tracked-text", "locked-weight-moved-text", "locked-weight-spaced-text",
    "locked-weight-metadata-text", "locked-weight-english-text", "locked-weight-theme-text",
    "weight-cell-regular", "weight-cell-off", "weight-cell-bold", "weight-cell-centered", "weight-cell-look",
    "weight-cell-direct-margins", "weight-cell-inherited-margins",
    "weight-cell-kept-rows", "weight-cell-omitted-rows",
    "weight-cell-next-page",
    "weight-cell-stories",
    "weight-cell-spaced-kept", "weight-cell-english", "weight-cell-theme",
    "weight-cell-header-spacing-plain", "weight-cell-header-spacing-spaced",
    "format-revision-regular-tracked", "format-revision-bold-tracked",
    "default-tabs-300", "default-tabs-480",
)


def stage(site, scratch, cli):
    env = {**os.environ, "CARGO_TARGET_DIR": os.environ.get("CARGO_TARGET_DIR", str(scratch / "target"))}
    target = ROOT / env["CARGO_TARGET_DIR"]
    manifest = WASM / "Cargo.toml"
    subprocess.run(
        ["cargo", "build", "--release", "--locked", "--manifest-path", manifest,
         "--target", "wasm32-unknown-unknown"],
        env=env, cwd=ROOT, check=True,
    )
    subprocess.run(
        [cli, "--target", "web", "--out-name", "rocx", "--out-dir", site / "pkg",
         target / "wasm32-unknown-unknown/release/rocx_js_experimental_layout.wasm"],
        check=True,
    )
    font = FIXTURES / "fonts/DejaVuSans-subset.ttf"
    files = [FIXTURES / f"fixtures/physical-{scene}.docx" for scene in SCENES]
    with (site / "native.json").open("wb") as report:
        subprocess.run(
            ["cargo", "run", "--quiet", "--locked", "--manifest-path", manifest,
             "--example", "renderer_consumer", "--", font, *files],
            env=env, cwd=ROOT, check=True, stdout=report,
        )
    for source in [*files, WASM / "renderer-consumer.mjs"]:
        shutil.copyfile(source, site / source.name)
    shutil.copyfile(font, site / "font.ttf")
    shutil.copyfile(font.with_name("DejaVuSans-Bold-subset.ttf"), site / "bold.ttf")
    shutil.copyfile(font.with_name("DejaVuSans-Oblique-subset.ttf"), site / "oblique.ttf")
    (site / "index.html").write_text(
        '<!doctype html><meta charset="utf-8"><title>Renderer qualification</title>'
        '<script type="module" src="./renderer-consumer.mjs"></script>',
        encoding="utf-8",
    )


class QuietHandler(SimpleHTTPRequestHandler):
    def log_message(self, *_args):
        pass


def run_browser(driver, profile, site_url):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]

    def request(path, data=None, method=None):
        url = f"http://127.0.0.1:{port}{path}"
        body = None if data is None else json.dumps(data).encode()
        req = Request(url, body, {"Content-Type": "application/json"}, method=method)
        try:
            with urlopen(req, timeout=60) as response:
                return json.load(response)["value"]
        except HTTPError as err:
            raise RuntimeError(f"WebDriver {path}: {err.read().decode()}") from err

    with subprocess.Popen(
        [driver, "--port", str(port), "--profile-root", profile, "--log", "error"],
    ) as proc:
        try:
            deadline = time.monotonic() + 10
            while True:
                try:
                    if request("/status")["ready"]:
                        break
                except URLError:
                    pass
                if proc.poll() is not None or time.monotonic() >= deadline:
                    raise RuntimeError("geckodriver did not become ready")
                time.sleep(0.1)
            options = {"args": ["-headless"]}
            firefox = os.environ.get("FIREFOX_BIN")
            if firefox:
                options["binary"] = firefox
            session = request("/session", {"capabilities": {"alwaysMatch": {
                "browserName": "firefox", "moz:firefoxOptions": options,
            }}})
            endpoint = f"/session/{session['sessionId']}"
            try:
                request(f"{endpoint}/url", {"url": site_url})
                result = request(f"{endpoint}/execute/async", {
                    "args": [],
                    "script": """
                      const done = arguments[0];
                      if (!window.rendererQualification) {
                        done({error: "renderer consumer module did not start"});
                        return;
                      }
                      window.rendererQualification.then(
                        summary => done({summary}),
                        error => done({error: `${error.message}\\n${error.stack}`}),
                      );
                    """,
                })
                if "error" in result:
                    raise RuntimeError(result["error"])
                print(f"Firefox {session['capabilities']['browserVersion']}: {result['summary']}")
            finally:
                request(endpoint, method="DELETE")
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()


def main():
    driver = shutil.which("geckodriver")
    cli = shutil.which("wasm-bindgen")
    if not driver or not cli:
        raise SystemExit("Requires geckodriver, Firefox, and matching wasm-bindgen on PATH")
    preferred = Path("/tmp/opencode")
    with contextlib.ExitStack() as stack:
        scratch = Path(stack.enter_context(tempfile.TemporaryDirectory(
            prefix="rocx-renderer-", dir=os.environ.get("TMPDIR") or (preferred if preferred.is_dir() else None),
        )))
        site = scratch / "site"
        site.mkdir()
        stage(site, scratch, cli)
        # Firefox Snap does not see the host's /tmp; a home profile works for both builds.
        profile = stack.enter_context(tempfile.TemporaryDirectory(prefix="rocx-renderer-", dir=Path.home()))
        handler = partial(QuietHandler, directory=site)
        server = stack.enter_context(ThreadingHTTPServer(("127.0.0.1", 0), handler))
        thread = Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            run_browser(driver, profile, f"http://127.0.0.1:{server.server_port}/")
        finally:
            server.shutdown()
            thread.join()


if __name__ == "__main__":
    def interrupted(_signal, _frame):
        raise KeyboardInterrupt

    signal.signal(signal.SIGTERM, interrupted)
    main()
