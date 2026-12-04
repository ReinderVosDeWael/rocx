// Standalone Firefox WebDriver smoke; no npm dependencies.
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { copyFile, mkdtemp, readdir, readFile, rm } from "node:fs/promises";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const [url, driver = "http://127.0.0.1:4444"] = process.argv.slice(2);
if (!url) throw new Error("usage: node smoke.mjs DEMO_URL [WEBDRIVER_URL]");

async function command(path, method = "GET", body) {
  const response = await fetch(`${driver}${path}`, {
    method,
    headers: { "Content-Type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const { value } = await response.json();
  if (!response.ok) throw new Error(`${path}: ${value.message}`);
  return value;
}

// Firefox Snap has a private /tmp; use a non-hidden directory in HOME for
// actual WebDriver downloads, and remove it even if the smoke fails.
const scratch = await mkdtemp(join(process.env.HOME, "rocx-layout-download-"));
const options = {
  args: ["-headless"],
  prefs: {
    "browser.download.folderList": 2,
    "browser.download.dir": scratch,
    "browser.download.useDownloadDir": true,
    "browser.download.always_ask_before_handling_new_types": false,
    "dom.events.testing.asyncClipboard": true,
  },
};
if (process.env.FIREFOX_BIN) options.binary = process.env.FIREFOX_BIN;
let sessionId;
const session = (path, method, body) => command(`/session/${sessionId}${path}`, method, body);
const evaluate = (fn, ...args) => session("/execute/sync", "POST", {
  script: `return (${fn})(...arguments);`, args,
});

async function waitFor(check, label, ...args) {
  for (let i = 0; i < 100; i++) {
    if (await evaluate(check, ...args)) return;
    const status = await evaluate(() => document.querySelector("#status")?.textContent);
    if (status?.includes("error:")) throw new Error(status);
    await delay(50);
  }
  const status = await evaluate(() => document.querySelector("#status")?.textContent);
  assert.fail(`Timed out: ${label} (${status})`);
}

const waitForInk = (page) => waitFor((page) => {
  const overlays = [...document.querySelectorAll('svg[data-page-renderer="svg"]')]
    .filter((overlay) => page === null || Number(overlay.dataset.page) === page);
  return overlays.length > 0 && overlays.every((overlay) => {
    const image = overlay.previousElementSibling;
    return image?.matches("img.page-ink") && image.complete && image.naturalWidth > 0;
  });
}, "decoded Rust SVG page images", page ?? null);

async function showInkPage(page) {
  await evaluate((page) => document.querySelector(`svg[data-page="${page}"]`).scrollIntoView({ block: "center" }), page);
  await waitForInk(page);
}

async function checkThirdPageEviction() {
  const bounds = () => {
    const last = document.querySelector('svg[data-page="2"]');
    const { top, width, height } = last.getBoundingClientRect();
    const relativeTop = top - document.querySelector('svg[data-page="0"]').getBoundingClientRect().top;
    return [relativeTop, width, height].map((value) => Math.round(value * 1000) / 1000);
  };
  await showInkPage(2);
  const initialBounds = await evaluate(bounds);
  await evaluate(() => {
    window.retainedOverlay = document.querySelector('svg[data-page="2"]');
    window.evictedInk = window.retainedOverlay.previousElementSibling;
    // Put the scrollport before the three sheets so only the first two are
    // prefetched. Do not change the page stack's own sizing or markup.
    document.querySelector("main").style.paddingTop = `${innerHeight + 100}px`;
    window.scrollTo(0, 0);
  });
  await waitFor(() => !window.retainedOverlay.previousElementSibling, "off-window SVG ink eviction");
  assert.deepEqual(await evaluate(bounds), initialBounds, "eviction did not move or resize the sheet");
  await evaluate(() => { document.querySelector("main").style.paddingTop = ""; });
  await showInkPage(2);
  assert.ok(await evaluate(() => {
    const last = document.querySelector('svg[data-page="2"]');
    return last === window.retainedOverlay && last.previousElementSibling !== window.evictedInk;
  }), "scrolling back decodes fresh ink without replacing the overlay");
  assert.deepEqual(await evaluate(bounds), initialBounds);
  await evaluate(() => { delete window.retainedOverlay; delete window.evictedInk; });
}

async function readTablePage(index) {
  await showInkPage(index);
  return evaluate(async (index) => {
    const overlay = document.querySelector(`svg[data-page="${index}"]`);
    const image = overlay.previousElementSibling;
    const svg = new DOMParser().parseFromString(await (await fetch(image.src)).text(), "image/svg+xml");
    const spec = svg.documentElement.getAttribute("viewBox");
    if (spec !== overlay.getAttribute("viewBox") || overlay.querySelector("use, [data-table-row]")) {
      throw new Error("the hit overlay must use the image's bounds without painting table or body ink");
    }
    const [, , width, height] = spec.split(" ").map(Number);
    const canvas = document.createElement("canvas");
    canvas.width = image.naturalWidth * 4;
    canvas.height = image.naturalHeight * 4;
    const context = canvas.getContext("2d");
    context.drawImage(image, 0, 0, canvas.width, canvas.height);
    const pixels = context.getImageData(0, 0, canvas.width, canvas.height).data;
    const dx = width / canvas.width, dy = height / canvas.height;
    const glyph = (use) => {
      const id = use.getAttribute("href").slice(1);
      const outline = svg.getElementById(id);
      if (!/^f0g\d+$/.test(id) || !outline?.matches("defs > path")) {
        throw new Error(`missing page-local outline for ${id}`);
      }
      const [, x, y] = use.getAttribute("transform")
        .match(/^translate\((-?\d+) (-?\d+)\) scale\(0\.375 -0\.375\)$/).map(Number);
      const path = new Path2D(outline.getAttribute("d"));
      // Look for a dark pixel from the installed image inside this 12 pt
      // outline, not just within the bounding box of nearby ink.
      for (let j = Math.max(0, Math.floor((y - 768) / dy));
        j < Math.min(canvas.height, (y + 192) / dy); j++) {
        for (let i = Math.max(0, Math.floor((x - 192) / dx));
          i < Math.min(canvas.width, (x + 768) / dx); i++) {
          const offset = (j * canvas.width + i) * 4;
          const px = (i + 0.5) * dx, py = (j + 0.5) * dy;
          if (pixels[offset + 3] === 255 && pixels[offset] < 128 &&
              context.isPointInPath(path, (px - x) / 0.375, (y - py) / 0.375)) {
            return { id, y, point: [px / 64, py / 64] };
          }
        }
      }
      throw new Error(`no decoded pixel for glyph ${id} at ${x}, ${y} on page ${index}`);
    };
    return {
      spec,
      body: Array.from(svg.querySelectorAll("svg > g > use"), glyph),
      rows: Array.from(svg.querySelectorAll("[data-table-row]"), (row) => {
        if (row.parentElement.getAttribute("pointer-events") !== "none") {
          throw new Error("table paint must be inert");
        }
        return {
          identity: [Number(row.dataset.bodyIndex), Number(row.dataset.tableRow)],
          range: [Number(row.dataset.fragmentStart), Number(row.dataset.fragmentEnd)],
          repeated: row.hasAttribute("data-repeated-header"),
          cells: Array.from(row.querySelectorAll("[data-table-cell]"), (cell) => ({
            span: Number(cell.dataset.tableRowSpan ?? 1),
            glyphs: Array.from(cell.querySelectorAll("use"), glyph),
          })),
        };
      }),
    };
  }, index);
}

async function readTablePages() {
  const pages = await evaluate(() => [...document.querySelectorAll("svg.docx")].map(({ dataset }) => ({
    index: Number(dataset.page), renderer: dataset.pageRenderer,
  })));
  assert.ok(pages.length > 0 && pages.every(({ renderer }) => renderer === "svg"), "table uses the shared SVG path");
  const result = [];
  for (const { index } of pages) result.push(await readTablePage(index));
  return result;
}

function pagePoint(page, x, y) {
  const svg = document.querySelector(`svg[data-page="${page}"]`);
  const ink = svg.previousElementSibling;
  if (ink?.matches("img.page-ink")) {
    const rect = ink.getBoundingClientRect();
    const { width, height } = svg.viewBox.baseVal;
    return {
      x: Math.round(rect.left + x * 64 / width * rect.width),
      y: Math.round(rect.top + y * 64 / height * rect.height),
      duration: 50,
    };
  }
  const point = new DOMPoint(x * 64, y * 64).matrixTransform(svg.getScreenCTM());
  return { x: Math.round(point.x), y: Math.round(point.y), duration: 50 };
}

const move = (point) => ({ type: "pointerMove", origin: "viewport", ...point });
const down = { type: "pointerDown", button: 0 };
const up = { type: "pointerUp", button: 0 };
const mouse = (...actions) => session("/actions", "POST", {
  actions: [{ type: "pointer", id: "mouse", parameters: { pointerType: "mouse" }, actions }],
});
const keyboard = (...actions) => session("/actions", "POST", {
  actions: [{ type: "key", id: "keyboard", actions }],
});
const keyDown = (value) => ({ type: "keyDown", value });
const keyUp = (value) => ({ type: "keyUp", value });
const tap = (key) => [keyDown(key), keyUp(key)];

const click = (selector) => evaluate((selector) => document.querySelector(selector).click(), selector);
const sourceParagraphs = () => evaluate(() =>
  Array.from(document.querySelectorAll("#source-text:not([hidden]) #source-paragraphs > p"), (p) => p.textContent));
const choose = async (from, to = from) => {
  await waitForInk();
  await mouse(move(from), down, move(to), up);
  await waitFor(() => !document.querySelector("#apply").disabled, "DOCX caret or selection");
};

async function applyText(text) {
  await evaluate((text) => {
    document.querySelector("#replacement").value = text;
    document.querySelector("#apply").click();
  }, text);
}

async function saveDownload(name) {
  const filename = "working-text-draft.docx";
  await click("#download");
  for (let i = 0; i < 100; i++) {
    const files = await readdir(scratch);
    if (files.includes(filename) && !files.some((file) => file.endsWith(".part"))) {
      await copyFile(join(scratch, filename), join(scratch, `${name}.docx`));
      await rm(join(scratch, filename));
      return;
    }
    await delay(50);
  }
  assert.fail(`Timed out waiting for browser download: ${name}`);
}

// Instrument the real worker's public Wasm calls without changing the demo.
async function traceDraftCalls(base) {
  const api = await import(new URL("pkg/rocx.js", base));
  for (const [type, methods] of [
    [api.ExperimentalLayoutSession, ["openWorkingPages", "openPages"]],
    [api.ExperimentalOpenedPages, ["previewInsert", "previewReplace"]],
    [api.ExperimentalWorkingPages, ["apply", "exportDocx"]],
  ]) {
    for (const name of methods) {
      const method = type.prototype[name];
      type.prototype[name] = function (...args) {
        const start = performance.now();
        try {
          return method.apply(this, args);
        } finally {
          self.postMessage({ type: "trace", name, ms: performance.now() - start });
        }
      };
    }
  }
  await import(new URL("layout-worker.mjs", base));
}

try {
  ({ sessionId } = await command("/session", "POST", {
    capabilities: { alwaysMatch: { browserName: "firefox", "moz:firefoxOptions": options } },
  }));
  // A narrow viewport also exercises the screen-to-page scale transform.
  await session("/window/rect", "POST", { width: 435, height: 1000 });
  await session("/url", "POST", { url });
  await waitForInk();
  assert.ok(await evaluate(() => {
    const images = document.querySelectorAll("img.page-ink");
    const surface = document.createElement("canvas");
    const ctx = surface.getContext("2d");
    ctx.drawImage(images[0], 0, 0, surface.width, surface.height);
    const pixels = ctx.getImageData(0, 0, surface.width, surface.height).data;
    return images.length >= 2 && pixels.some((byte, i) => i % 4 === 0 && byte < 128) &&
      images[0].getBoundingClientRect().width > 0 && !document.querySelector("svg.page use, #pages canvas");
  }), "decoded SVG image contains ink; there are no inline glyphs");

  // The sample controls can wrap differently across Firefox builds. Position
  // the first sheet before measuring both ends of the cross-sheet drag.
  await evaluate(() => document.querySelector('svg[data-page="0"]').scrollIntoView({ block: "start" }));
  const start = await evaluate(pagePoint, 0, 31, 30);
  const end = await evaluate(pagePoint, 1, 130, 30);
  assert.ok(await evaluate((points) => points.every(({ x, y }) => x >= 0 && x < innerWidth && y >= 0 && y < innerHeight),
    [start, end]), "both drag points are visible in the narrow viewport");
  await mouse(move(start), down, up);
  await waitFor(() => document.querySelector(".caret")?.getAttribute("x1") === "1920", "caret");
  assert.match(await evaluate(() => document.querySelector("#status").textContent),
    /paragraph 1 · scalar offset 0$/);

  await mouse(move(start), down, move(end), up);
  await waitFor(() => [0, 1].every((page) =>
    document.querySelector(`svg[data-page="${page}"] .selection`)), "cross-page selection");
  assert.ok(await evaluate(() => document.querySelector('svg[data-page="1"] .caret')));

  const margin = await evaluate(pagePoint, 0, 30, 12);
  await mouse(move(margin), down, up);
  await waitFor(() => document.querySelector("#status").textContent.endsWith("no text hit") &&
    !document.querySelector(".caret, .selection"), "click in margin clears selection");

  // Put a caret back so the reflow must clear painted geometry.
  await mouse(move(start), down, up);
  await waitFor(() => document.querySelector(".caret"), "caret before reflow");
  const firstPageInk = () => document.querySelector(".page-frame img").src;
  const originalInk = await evaluate(firstPageInk);

  // Queue several layouts in one event turn: only the last may paint.
  await evaluate(() => {
    const pages = document.querySelector("#pages");
    const change = document.querySelector("#change");
    window.painted = [];
    const observer = new MutationObserver(() => {
      if (pages.dataset.revision) window.painted.push(pages.dataset.revision);
    });
    observer.observe(pages, { attributes: true, attributeFilter: ["data-revision"] });
    change.click();
    change.click();
    change.click();
  });
  await waitFor(() => document.querySelector("#pages").dataset.revision === "4", "latest layout");
  await waitForInk();
  assert.deepEqual(await evaluate(() => window.painted), ["4"]);
  assert.equal(await evaluate(() => !!document.querySelector(".caret, .selection")), false);
  assert.notEqual(await evaluate(firstPageInk), originalInk, "latest sample has different glyphs");

  const result = await session("/execute/async", "POST", {
    args: [],
    script: `
      const done = arguments[0];
      const worker = new Worker("./layout-worker.mjs", { type: "module" });
      const seen = [], rendered = [];
      let revision, wrapRow, wrap, caretOnHitRow;
      const finish = (value) => { worker.terminate(); done(value); };
      worker.onerror = (event) => finish(event.message);
      worker.onmessage = ({ data }) => {
        if (data.type === "error") return finish(data.message);
        if (data.type === "ready") worker.postMessage({ type: "layout", id: 1 });
        if (data.type === "layout") {
          revision = data.revision;
          const { lines, rows } = data.pages[0];
          // Click the trailing edge of a wrapped row. Downstream affinity
          // at that scalar stop would incorrectly paint on the next row.
          for (let i = 0; i + 9 < lines.length; i += 9) {
            if (lines[i] === lines[i + 9] && lines[i + 3] === lines[i + 11]) {
              wrapRow = i / 9;
              break;
            }
          }
          if (wrapRow === undefined) return finish("sample lacks a soft wrap");
          const above = wrapRow * 6;
          const below = above + 6;
          const rowY = (i) => Math.round((rows[i + 3] + rows[i + 5]) / 2);
          wrap = {
            paragraph: lines[wrapRow * 9], offset: lines[wrapRow * 9 + 3],
            upstream: { x: rows[above + 2] + (lines[wrapRow * 9 + 4] | 0), y: rowY(above), top: rows[above + 3] },
            downstream: { x: rows[below + 2], y: rowY(below), top: rows[below + 3] },
          };
          const point = {
            type: "point", page: 0, begin: true,
            x: wrap.upstream.x, y: wrap.upstream.y,
          };
          const render = { type: "render-page", layoutId: 1, revision, page: 0 };
          worker.postMessage({ ...render, id: 1, layoutId: 0 });
          worker.postMessage({ ...render, id: 2, revision: revision - 1 });
          worker.postMessage({ ...render, id: 3, page: -1 });
          worker.postMessage({ ...render, id: 4 });
          worker.postMessage({ ...point, id: 1, layoutId: 0, revision: data.revision });
          worker.postMessage({ ...point, id: 2, layoutId: 1, revision: data.revision - 1 });
          worker.postMessage({ ...point, id: 3, layoutId: 1, revision: data.revision });
        }
        if (data.type === "page-svg") {
          if (!data.svg?.startsWith("<svg")) return finish(data.error ?? "missing SVG");
          rendered.push([data.id, data.layoutId, data.revision, data.page]);
        }
        if (data.type === "point") {
          seen.push(data.id);
          if (data.id === 3) {
            caretOnHitRow = data.caret?.row === wrapRow;
            const anchor = { type: "point", id: 4, layoutId: 1, revision, page: 0,
              begin: true, x: 31 * 64, y: 30 * 64 };
            worker.postMessage(anchor);
            worker.postMessage({ ...anchor, id: 5, page: 1, begin: false, x: 130 * 64 });
          }
          if (data.id === 5) finish({ seen, rendered, caretOnHitRow, wrap,
            drag: { focus: data.focus, selection: data.selection } });
        }
      };
    `,
  });
  assert.deepEqual(result.rendered, [[4, 1, 1, 0]], "worker paints only the exact snapshot and page");
  assert.deepEqual(result.seen, [3, 4, 5], "worker ignores stale point requests");
  assert.equal(result.caretOnHitRow, true);

  // Return to the unmodified fixed title so the real pointer hits can be
  // compared with the independent worker's scalar stop and row coordinates.
  await click("#change");
  await waitFor(() => document.querySelector("#pages").dataset.revision === "5", "original fixed text again");
  await waitForInk();
  await session("/window/rect", "POST", { width: 1030, height: 1000 });
  const baseWidth = await evaluate(() => {
    // Allow the doubled page to fit instead of hitting the demo column's
    // responsive width cap. Keep the real page and image CSS unchanged.
    document.querySelector("main").style.maxWidth = "none";
    window.stableImage = document.querySelector("img.page-ink");
    return window.stableImage.getBoundingClientRect().width;
  });
  const { paragraph, offset, upstream, downstream } = result.wrap;
  for (const zoom of [1, 2]) {
    const width = await evaluate((zoom) => {
      document.querySelector("#pages").style.zoom = zoom;
      document.querySelector('svg[data-page="0"]').scrollIntoView({ block: "start" });
      return document.querySelector('svg[data-page="0"]').getBoundingClientRect().width;
    }, zoom);
    assert.equal(width, baseWidth * zoom, `actual page size at ${zoom * 100}%`);
    for (const stop of [upstream, downstream]) {
      // Stay just inside the row: a viewport pixel rounded outward at the
      // exact caret edge would fall outside the layout hit region.
      const x = stop.x / 64 + (stop === upstream ? -0.75 : 0.75);
      await mouse(move(await evaluate(pagePoint, 0, x, stop.y / 64)), down, up);
      await waitFor((top, paragraph, offset) => (
        document.querySelector(".caret")?.getAttribute("y1") === String(top) &&
        document.querySelector("#status").textContent.endsWith(`paragraph ${paragraph + 1} · scalar offset ${offset}`)
      ), `wrap row at ${zoom * 100}%`, stop.top, paragraph, offset);
    }
    await mouse(move(await evaluate(pagePoint, 0, 31, 30)), down,
      move(await evaluate(pagePoint, 1, 130, 30)), up);
    await waitFor(() => [0, 1].every((page) =>
      document.querySelector(`svg[data-page="${page}"] .selection`)), `drag at ${zoom * 100}%`);
    assert.deepEqual(await evaluate(() => [...document.querySelectorAll(".selection")].map((rect) => {
      const n = (name) => Number(rect.getAttribute(name));
      return {
        page: Number(rect.ownerSVGElement.dataset.page),
        left: n("x"), right: n("x") + n("width"), top: n("y"), bottom: n("y") + n("height"),
      };
    })), result.drag.selection.map(({ page, left, right, top, bottom }) => ({ page, left, right, top, bottom })),
    `drag selection matches layout at ${zoom * 100}%`);
    assert.match(await evaluate(() => document.querySelector("#status").textContent),
      new RegExp(`paragraph ${result.drag.focus.paragraph + 1} · scalar offset ${result.drag.focus.offset}$`));
    assert.equal(await evaluate(() => document.querySelector("img.page-ink") === window.stableImage), true);
  }
  await evaluate(() => {
    document.querySelector("#pages").style.zoom = "1";
    document.querySelector("main").style.maxWidth = "";
    window.scrollTo(0, 0);
  });
  await session("/window/rect", "POST", { width: 435, height: 1000 });
  console.log("Firefox SVG images: wrap hits and cross-page selection at 100% and 200% without changing ink");

  await click("#open");
  await waitFor(() => document.querySelector("#status").textContent.includes("working-text.docx · original"),
    "opened DOCX");
  await waitForInk();
  assert.equal(await evaluate(() => document.querySelector("svg.docx").getAttribute("viewBox")),
    "0 0 4163 4608");
  const originalSource = ["Ae\u0301😀B", "Keep", "", "two runs", "one\ntwo"];
  assert.deepEqual(await sourceParagraphs(), originalSource);
  assert.equal(await evaluate(() => document.querySelector("#pages").getAttribute("aria-hidden")), "true");
  await saveDownload("original");

  // These physical coordinates target the fixture at its pinned 12 pt.
  await evaluate(() => document.querySelector('svg[data-page="0"]').scrollIntoView({ block: "center" }));
  const insertPoint = await evaluate(pagePoint, 0, 38, 12);
  await choose(insertPoint);
  assert.match(await evaluate(() => document.querySelector("#status").textContent),
    /paragraph 1 · scalar offset 4$/);
  await applyText(" small words");
  await waitFor(() => document.querySelector("#status").textContent.includes("draft 1"),
    "insert reflows");
  assert.match(await evaluate(() => document.querySelector("#status").textContent),
    /paragraph 1 · scalar offset 16$/);
  assert.ok(await evaluate(() => document.querySelector(".caret") && !document.querySelector(".selection")));
  await saveDownload("insert");
  await waitForInk();
  const panelInsertInk = await evaluate(() => document.querySelector("img.page-ink").src);
  assert.deepEqual(await sourceParagraphs(), ["Ae\u0301😀 small wordsB", ...originalSource.slice(1)]);

  // Reverse-select from the terminal caret on the second row through the
  // combining cluster and astral scalar on the first. Read the actual
  // clipboard, not data from a simulated ClipboardEvent.
  await choose(await evaluate(pagePoint, 0, 52, 40), await evaluate(pagePoint, 0, 18, 12));
  assert.match(await evaluate(() => document.querySelector("#status").textContent), /scalar offset 1$/);
  assert.ok(await evaluate(() => document.querySelectorAll(".selection").length > 1));
  await evaluate(() => {
    window.trustedCopy = false;
    document.querySelector("#native-input").addEventListener("copy", (e) => {
      window.trustedCopy = e.isTrusted;
    }, { once: true });
  });
  await keyboard(keyDown("\uE009"), ...tap("c"), keyUp("\uE009"));
  assert.ok(await evaluate(() => window.trustedCopy));
  const copiedText = await session("/execute/async", "POST", {
    args: [],
    script: `const done = arguments[0];
      navigator.clipboard.readText().then(done, (error) => done(String(error)));`,
  });
  assert.equal(copiedText, "e\u0301😀 small wordsB");
  console.log("Firefox trusted clipboard copy: reversed wrapped selection retains exact source scalars");

  const accentStart = await evaluate(pagePoint, 0, 18, 12);
  const accentEnd = await evaluate(pagePoint, 0, 26, 12);
  await choose(accentEnd, accentStart); // Reversed drag across the whole combining cluster.
  assert.match(await evaluate(() => document.querySelector("#status").textContent),
    /paragraph 1 · scalar offset 1$/);
  assert.ok(await evaluate(() => !!document.querySelector(".selection")));
  await applyText("o\u0301");
  await waitFor(() => document.querySelector("#status").textContent.includes("draft 2"),
    "replacement reflows");
  await saveDownload("replace");

  await evaluate(() => document.querySelector('svg[data-page="0"]').scrollIntoView({ block: "center" }));
  const deleteStart = await evaluate(pagePoint, 0, 46, 40);
  // The terminal caret is at 54.03 pt. Aim inside its hit region rather
  // than at the edge, where rounding to a screen pixel can miss the row.
  const deleteEnd = await evaluate(pagePoint, 0, 52, 40);
  await choose(deleteStart, deleteEnd);
  assert.match(await evaluate(() => document.querySelector("#status").textContent),
    /paragraph 1 · scalar offset 17$/);
  await applyText("");
  await waitFor(() => document.querySelector("#status").textContent.includes("draft 3"),
    "deletion reflows");
  await saveDownload("delete");

  const beforeFailure = await evaluate(() => document.querySelector("#pages").dataset.revision);
  await applyText("");
  await waitFor(() => document.querySelector("#diagnostic").textContent === "No text changed.",
    "no-op retains the draft");
  assert.equal(await evaluate(() => document.querySelector("#pages").dataset.revision), beforeFailure);

  await applyText("א");
  await waitFor(() => document.querySelector("#diagnostic").textContent.includes("U+05D0"),
    "unsupported insertion fails reflow");
  assert.match(await evaluate(() => document.querySelector("#diagnostic").textContent),
    /working-text\.docx · paragraph 1, scalar offset 16.*U\+05D0/);
  assert.equal(await evaluate(() => document.querySelector("#pages").dataset.revision), beforeFailure);
  assert.ok(await evaluate(() => !document.querySelector("#apply").disabled &&
    !!document.querySelector(".caret")));
  assert.deepEqual(await sourceParagraphs(), ["Ao\u0301😀 small words", ...originalSource.slice(1)]);
  await saveDownload("after-rejection");

  await click("#cancel");
  await waitFor(() => document.querySelector("#status").textContent.includes("working-text.docx · original"),
    "cancel restores original text");
  assert.notEqual(await evaluate(() => document.querySelector("#pages").dataset.revision), beforeFailure);
  assert.ok(await evaluate(() => document.querySelector("#apply").disabled &&
    !document.querySelector(".caret, .selection")));
  assert.deepEqual(await sourceParagraphs(), originalSource);
  await saveDownload("after-cancel");

  const checker = fileURLToPath(new URL("./check-downloads.py", import.meta.url));
  const { stdout } = await promisify(execFile)(process.env.PYTHON ?? "python3", [checker, scratch]);
  console.log(stdout.trim());

  // Trusted keyboard events go to the rendered page, not the Apply field.
  await waitForInk();
  await evaluate(() => document.querySelector('svg[data-page="0"]').scrollIntoView({ block: "center" }));
  await choose(await evaluate(pagePoint, 0, 38, 12));
  const focusedAtCaret = () => {
    const input = document.querySelector("#native-input");
    const caret = document.querySelector(".caret");
    if (document.activeElement !== input || !caret) return false;
    const a = input.getBoundingClientRect(), b = caret.getBoundingClientRect();
    return Math.abs(a.left - b.left) < 1 && Math.abs(a.top - b.top) < 1 &&
      Math.abs(a.height - b.height) < 1;
  };
  assert.ok(await evaluate(focusedAtCaret));
  await keyboard(...[..." small wordsXY"].flatMap(tap));
  await waitFor(() => document.querySelector("#status").textContent.endsWith("scalar offset 18"),
    "a burst of direct typing reaches the rendered caret");
  await keyboard(keyDown("\uE008"), ...tap("\uE012"), keyUp("\uE008"));
  await waitFor(() => document.querySelector(".selection") &&
    document.querySelector("#status").textContent.endsWith("scalar offset 17"), "Shift+Left selects Y");
  await keyboard(...tap("Z"), ...tap("\uE003"));
  await waitFor(() => document.querySelector("#status").textContent.includes("draft 16") &&
    document.querySelector("#status").textContent.endsWith("scalar offset 17"), "replace Y and erase Z");
  await keyboard(...tap("\uE012"));
  await waitFor(() => !document.querySelector("#apply").disabled, "left navigation resolves");
  // At a soft wrap, Left can move to the other visual stop at the same scalar.
  if (await evaluate(() => document.querySelector("#status").textContent.endsWith("scalar offset 17"))) {
    await keyboard(...tap("\uE012"));
  }
  await waitFor(() => document.querySelector("#status").textContent.endsWith("scalar offset 16"), "move before X");
  await keyboard(...tap("\uE017"));
  await waitFor(() => document.querySelector("#status").textContent.includes("draft 17") &&
    document.querySelector("#status").textContent.endsWith("scalar offset 16") &&
    document.querySelector(".caret") && !document.querySelector(".selection"), "typed replacement and both erase keys");
  await waitForInk();
  assert.ok(await evaluate(focusedAtCaret), "reflow keeps browser focus at the new caret");
  assert.equal(await evaluate(() => document.querySelector("img.page-ink").src), panelInsertInk);
  await saveDownload("keyboard");
  assert.deepEqual(await readFile(join(scratch, "keyboard.docx")), await readFile(join(scratch, "insert.docx")));
  console.log("Firefox direct typing: queued edits, Shift selection, both erase keys, and exact DOCX export");

  await click("#open");
  await waitFor(() => document.querySelector("#status").textContent.includes("working-text.docx · original"),
    "original revision for paste");
  await waitForInk();
  await evaluate(() => document.querySelector('svg[data-page="0"]').scrollIntoView({ block: "center" }));
  await choose(await evaluate(pagePoint, 0, 38, 12));
  await evaluate(() => { document.querySelector("#pages").style.zoom = "2"; });
  await waitFor(focusedAtCaret, "native input follows the scaled caret");
  await evaluate(() => { document.querySelector("#pages").style.zoom = ""; });
  await waitFor(focusedAtCaret, "native input returns to the unscaled caret");
  const clipboard = await session("/execute/async", "POST", {
    args: [" small words"],
    script: `
      const [text, done] = arguments;
      const input = document.activeElement;
      window.trustedPaste = false;
      input.addEventListener("paste", (event) => { window.trustedPaste = event.isTrusted; }, { once: true });
      navigator.clipboard.writeText(text).then(() => done(null), (error) => done(String(error)));
    `,
  });
  assert.equal(clipboard, null);
  await keyboard(keyDown("\uE009"), ...tap("v"), keyUp("\uE009"));
  await waitFor(() => window.trustedPaste &&
    document.querySelector("#status").textContent.endsWith("scalar offset 16"), "trusted Firefox clipboard paste");
  await saveDownload("paste");
  assert.deepEqual(await readFile(join(scratch, "paste.docx")), await readFile(join(scratch, "insert.docx")));

  await choose(await evaluate(pagePoint, 0, 26, 12), await evaluate(pagePoint, 0, 18, 12));
  await evaluate(() => {
    const input = document.activeElement;
    input.dispatchEvent(new CompositionEvent("compositionstart"));
    input.value = "o";
    input.dispatchEvent(new InputEvent("input", {
      inputType: "insertCompositionText", isComposing: true, data: "o",
    }));
  });
  assert.ok(await evaluate(() => document.querySelector("#status").textContent.includes("draft 1") &&
    !!document.querySelector(".selection")));
  await evaluate(() => {
    const input = document.activeElement;
    input.dispatchEvent(new CompositionEvent("compositionend", { data: "o\u0301" }));
    input.dispatchEvent(new InputEvent("beforeinput", {
      cancelable: true, inputType: "insertText", data: "o\u0301",
    }));
  });
  await waitFor(() => document.querySelector("#status").textContent.includes("draft 2") &&
    !!document.querySelector(".caret") && !document.querySelector(".selection"), "synthetic composition commit");
  await saveDownload("composition");
  assert.deepEqual(await readFile(join(scratch, "composition.docx")), await readFile(join(scratch, "replace.docx")));
  console.log("Firefox trusted clipboard paste and synthetic composition events: exact DOCX exports");

  await click("#open");
  await waitFor(() => document.querySelector("#status").textContent.includes("working-text.docx · original"),
    "original revision for viewport input");
  await showInkPage(0);
  await choose(await evaluate(pagePoint, 0, 38, 12));
  await applyText(" small words".repeat(24));
  await waitFor(() => document.querySelector("#status").textContent.includes("draft 1") &&
    document.querySelectorAll("#pages svg.page").length >= 6, "expanded editable draft");
  await showInkPage(0);
  const firstDraftPoint = await evaluate(pagePoint, 0, 20, 12);
  await mouse(move(firstDraftPoint), down, up);
  await waitFor(focusedAtCaret, "native input on the first page of the expanded draft");
  await keyboard(...tap("\uE011")); // Home: first scalar of the rendered row.
  await waitFor(() => !document.querySelector("#apply").disabled &&
    document.querySelector("#status").textContent.endsWith("scalar offset 0"),
    "first scalar before scrolling");
  await evaluate(() => {
    const overlay = document.querySelector('svg[data-page="0"]');
    const ink = overlay.previousElementSibling;
    window.beforeEviction = {
      overlay, ink, source: ink.currentSrc, caret: overlay.querySelector(".caret"),
      input: document.activeElement,
      revision: document.querySelector("#pages").dataset.revision,
    };
    [...document.querySelectorAll("#pages svg.page")].at(-1).scrollIntoView({ block: "center" });
  });
  await waitFor(() => !window.beforeEviction.ink.isConnected, "eviction of the focused first page's ink");
  assert.ok(await evaluate(focusedAtCaret), "off-window ink eviction did not move or blur native input");
  assert.deepEqual(await sourceParagraphs(),
    [`Ae\u0301😀${" small words".repeat(24)}B`, ...originalSource.slice(1)]);
  await showInkPage(0);
  assert.ok(await evaluate(() => {
    const { overlay, ink, source, caret, input, revision } = window.beforeEviction;
    delete window.beforeEviction;
    return overlay === document.querySelector('svg[data-page="0"]') &&
      caret === overlay.querySelector(".caret") && document.activeElement === input &&
      overlay.previousElementSibling !== ink && overlay.previousElementSibling.currentSrc === source &&
      revision === document.querySelector("#pages").dataset.revision;
  }), "fresh ink retained the existing caret, page overlay, and revision");
  assert.ok(await evaluate(focusedAtCaret), "repaint kept native input focused at the same caret");
  await keyboard(...tap("X"));
  await waitFor(() => document.querySelector("#status").textContent.includes("draft 2") &&
    document.querySelector("#status").textContent.endsWith("scalar offset 1"),
  "trusted typing without refocusing after eviction and repaint");
  await waitFor(focusedAtCaret, "native input follows the post-eviction edit");
  await click("#cancel");
  await waitFor(() => document.querySelector("#status").textContent.includes("working-text.docx · original"),
    "discard expanded viewport draft");
  console.log("Firefox native input: focus, caret, and trusted typing survive ink eviction and repaint");

  const trace = await session("/execute/async", "POST", {
    args: [traceDraftCalls.toString()],
    script: `
      const [instrument, done] = arguments;
      const url = URL.createObjectURL(new Blob([
        '(' + instrument + ')(' + JSON.stringify(location.href) + ')',
      ], { type: "text/javascript" }));
      const worker = new Worker(url, { type: "module" });
      const calls = [];
      let firstExport;
      const finish = (value) => { worker.terminate(); URL.revokeObjectURL(url); done(value); };
      worker.onerror = (event) => finish(event.message);
      worker.onmessage = ({ data }) => {
        if (data.type === "error") return finish(data.message);
        if (data.type === "trace") calls.push([data.name, data.ms]);
        if (data.type === "ready") worker.postMessage({ type: "layout", id: 1, docx: true });
        if (data.type === "layout" && !data.requestId) {
          const { rows } = data.pages[0];
          worker.postMessage({ type: "point", id: 1, layoutId: 1, revision: data.revision,
            page: 0, begin: true, x: rows[2], y: rows[3] });
        }
        if (data.type === "point") {
          const edit = { type: "edit", id: 2, layoutId: 1, revision: data.revision,
            pointId: 1, text: "Z" };
          worker.postMessage({ ...edit, layoutId: 0 });
          worker.postMessage({ ...edit, revision: data.revision - 1 });
          worker.postMessage(edit);
        }
        if (data.type === "layout" && data.requestId) {
          const download = { type: "download", id: data.requestId + 1, layoutId: 1,
            revision: data.revision };
          if (data.requestId === 2) {
            worker.postMessage({ ...download, revision: data.revision - 1 });
            worker.postMessage(download);
            worker.postMessage({ ...download, type: "edit", id: 4, pointId: 1, text: "Q" });
          } else {
            worker.postMessage(download);
          }
        }
        if (data.type === "download") {
          if (data.id === 3) firstExport = data.bytes;
          else if (data.id === 5) finish({ calls, different: !!firstExport &&
            (firstExport.length !== data.bytes.length ||
              firstExport.some((byte, i) => byte !== data.bytes[i])) });
        }
      };
    `,
  });
  assert.deepEqual(trace?.calls?.map(([name]) => name),
    ["openWorkingPages", "apply", "exportDocx", "apply", "exportDocx"], JSON.stringify(trace));
  assert.equal(trace.different, true, "exports capture the two different click-time revisions");
  console.log(`Firefox worker API trace (ms): ${trace.calls.map(([name, ms]) => `${name}=${ms}`).join(", ")}`);

  await click("#styled");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-font-sizes.docx · original"),
    "opened mixed-size DOCX");
  await waitForInk();
  assert.equal(await evaluate(() => document.querySelector("svg.docx").getAttribute("viewBox")),
    "0 0 4611 5376");
  assert.deepEqual(await evaluate(() => [...new Set(
    Array.from(document.querySelectorAll(".page-frame.docx img"), (image) =>
      Array.from(decodeURIComponent(image.src.split(",")[1]).matchAll(/scale\(([^ ]+)/g),
        (match) => Number(match[1]))).flat(),
  )].sort((a, b) => a - b)), [672 / 2048, 1248 / 2048]);
  console.log("Firefox styled DOCX: inherited and direct font sizes painted from Wasm glyphs");

  await click("#sections");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-next-page-sections.docx · read-only"),
    "opened multi-section DOCX");
  await waitForInk();
  // Fixture sizes in twips: 1600 × 1800, then 2480 × 2200; viewBoxes use 1/64 pt.
  assert.deepEqual(await evaluate(() => Array.from(document.querySelectorAll("svg.docx"), (page) => {
    const ink = page.previousElementSibling?.getBoundingClientRect();
    return ink?.width > 0 && ink.height > 0 ? page.getAttribute("viewBox") : null;
  })), ["0 0 5120 5760", "0 0 7936 7040"]);

  await evaluate(() => document.querySelector('svg[data-page="1"]').scrollIntoView({ block: "center" }));
  // Paragraph 3 ("Alpha Delta") starts at (12 pt, 14 pt) on this page.
  const afterA = await evaluate(pagePoint, 1, 20, 20);
  await mouse(move(afterA), down, up);
  await waitFor(() => document.querySelector('svg[data-page="1"] .caret') &&
    document.querySelector("#status").textContent.endsWith("paragraph 3 · scalar offset 1"),
    "scalar hit on later section");
  const insideWord = await evaluate(pagePoint, 1, 38, 20);
  await mouse(move(afterA), down, move(insideWord), up);
  await waitFor(() => document.querySelector('svg[data-page="1"] .selection'),
    "selection on later section");
  assert.ok(await evaluate(() => document.querySelector("#editor").hidden &&
    ["#apply", "#cancel", "#download"].every((id) => document.querySelector(id).disabled)));
  await click("#open");
  await waitFor(() => document.querySelector("#status").textContent.includes("working-text.docx · original") &&
    !document.querySelector("#editor").hidden && !document.querySelector(".caret, .selection"),
    "switch from read-only section pages back to working draft");
  console.log("Firefox multi-section DOCX: different visible page sizes, later-page scalar hit and selection");
  await click("#columns");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-equal-columns-separator.docx · read-only"),
    "opened equal columns");
  await waitForInk();
  const rulePixels = await evaluate(() => [...document.querySelectorAll("img.page-ink")].map((image) => {
    const canvas = document.createElement("canvas");
    canvas.width = 640;
    canvas.height = 380;
    const context = canvas.getContext("2d");
    context.drawImage(image, 0, 0, canvas.width, canvas.height);
    return [900, 2200].map((y) => {
      const pixel = (x) => context.getImageData(x, Math.floor(y / 8), 1, 1).data[0];
      return Math.min(pixel(319), pixel(320)) < 248 && pixel(308) === 255 && pixel(332) === 255;
    });
  }));
  assert.deepEqual(rulePixels, [[true, true], [true, false]], "decoded gutter rule ends at the final occupied row");
  await evaluate(() => document.querySelector('svg[data-page="0"]').scrollIntoView({ block: "center" }));
  const columnInk = () => document.querySelector('svg[data-page="0"]').previousElementSibling.src;
  const originalColumnInk = await evaluate(columnInk);
  const rightColumn = await evaluate(pagePoint, 0, 2852 / 64, 680 / 64);
  await mouse(move(rightColumn), down, up);
  await waitFor(() => document.querySelector("#status").textContent.endsWith("paragraph 3 · scalar offset 0"),
    "right-column pointer resolves to the correct source paragraph");
  const gutter = await evaluate(pagePoint, 0, 2560 / 64, 680 / 64);
  await mouse(move(gutter), down, up);
  await waitFor(() => document.querySelector("#status").textContent.endsWith("no text hit") &&
    !document.querySelector(".caret, .selection"), "clicking the visible gutter rule produces no text hit");
  const columnDragStart = await evaluate(pagePoint, 0, 800 / 64, 1574 / 64);
  const columnDragEnd = await evaluate(pagePoint, 0, 3200 / 64, 680 / 64);
  await mouse(move(columnDragStart), down, move(columnDragEnd), up);
  await waitFor(() => document.querySelectorAll('svg[data-page="0"] .selection').length === 2 &&
    document.querySelector(".caret"), "selection crosses columns in source order");
  assert.equal(await evaluate(columnInk), originalColumnInk, "column selection leaves page ink unchanged");
  console.log("Firefox equal columns: decoded rule, right-column hit, no rule hit, and source-order drag");

  await click("#stories");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-default-page-stories.docx · read-only"),
    "opened default header and footer DOCX");
  await waitForInk();
  assert.ok(await evaluate(() => document.querySelector("#editor").hidden &&
    ["#apply", "#cancel", "#download"].every((id) => document.querySelector(id).disabled)));
  const readStoryInk = (margins = []) => evaluate(async (margins) => {
    return await Promise.all([...document.querySelectorAll("img.page-ink")].map(async (image) => {
      const source = await (await fetch(image.src)).text();
      const doc = new DOMParser().parseFromString(source, "image/svg+xml");
      const page = doc.documentElement;
      const [,, width, height] = page.getAttribute("viewBox").split(" ").map(Number);
      const groups = [...page.querySelectorAll("g[data-story]")].map((group) => ({
        kind: group.getAttribute("data-story"),
        glyphs: [...group.querySelectorAll("use")].map((glyph) => {
          const href = glyph.getAttribute("href");
          if (!doc.getElementById(href.slice(1))?.parentElement?.matches("defs")) {
            throw Error("missing page-local story outline");
          }
          return [href, glyph.getAttribute("transform")];
        }),
      }));
      const canvas = document.createElement("canvas");
      canvas.width = image.naturalWidth * 2;
      canvas.height = image.naturalHeight * 2;
      const context = canvas.getContext("2d");
      context.drawImage(image, 0, 0, canvas.width, canvas.height);
      const { data } = context.getImageData(0, 0, canvas.width, canvas.height);
      const dark = (top, bottom) => {
        for (let y = Math.ceil(top * canvas.height / height); y < bottom * canvas.height / height; y++) {
          for (let x = 0; x < canvas.width; x++) {
            const index = 4 * (y * canvas.width + x);
            if (data[index] < 100 && data[index + 1] < 100 && data[index + 2] < 100 && data[index + 3] === 255) {
              return [(x + 0.5) * width / canvas.width / 64, (y + 0.5) * height / canvas.height / 64];
            }
          }
        }
        return null;
      };
      const number = Number(image.nextElementSibling.dataset.page);
      const [bodyTop, bodyBottom] = margins[number] ?? [0, height];
      return {
        groups, header: dark(0, bodyTop), footer: dark(bodyBottom, height),
        hasInk: Boolean(dark(0, height)), spec: page.getAttribute("viewBox"),
      };
    }));
  }, margins);
  const marginStories = await readStoryInk([[3200, 7552], [3200, 7552], [3328, 8320]]);
  const groupKinds = ({ groups }) => groups.map(({ kind }) => kind);
  assert.deepEqual(marginStories.map(groupKinds), Array.from({ length: 3 }, () => ["header", "footer"]));
  assert.ok(marginStories.every(({ header, footer }) => header && footer), "decoded ink appears in both margins");
  assert.deepEqual(marginStories[0], marginStories[1], "stories repeat on the first section's continuation page");
  assert.notDeepEqual(marginStories[0].groups[0].glyphs, marginStories[2].groups[0].glyphs,
    "inherited header uses the later page's geometry");
  const glyphIds = (group) => group.glyphs.map(([href]) => href).join(" ");
  assert.deepEqual(marginStories[0].groups.map(glyphIds), marginStories[2].groups.map(glyphIds),
    "inherited margins retain their glyph identities");

  await evaluate(() => document.querySelector('svg[data-page="0"]').scrollIntoView({ block: "center" }));
  const bodyStart = await evaluate(pagePoint, 0, 12, 55);
  const bodyEnd = await evaluate(pagePoint, 0, 35, 55);
  for (const kind of ["header", "footer"]) {
    await mouse(move(bodyStart), down, move(bodyEnd), up);
    await waitFor(() => document.querySelector('svg[data-page="0"] .selection') &&
      document.querySelector("#status").textContent.includes("paragraph 1 · scalar offset"),
    "body selection with visible margin stories");
    const marginGlyph = await evaluate(pagePoint, 0, ...marginStories[0][kind]);
    await mouse(move(marginGlyph), down, up);
    await waitFor(() => document.querySelector("#status").textContent.endsWith("no text hit") &&
      !document.querySelector(".caret, .selection"), `click on ${kind} ink clears body selection without a hit`);
  }
  console.log("Firefox header and footer DOCX: direct and inherited stories repeat without body hits");

  const numberedFixture = "physical-decimal-lists.docx";
  const response = await fetch(new URL(numberedFixture, url));
  assert.equal(response.ok, true, `GET ${numberedFixture}: ${response.status}`);
  assert.deepEqual(Buffer.from(await response.arrayBuffer()), await readFile(new URL(
    `../../../crates/rocx-layout/tests/fixtures/${numberedFixture}`, import.meta.url,
  )), "the served numbered DOCX matches the source fixture byte for byte");
  await click("#numbered");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-decimal-lists.docx · read-only"),
    "opened directly numbered DOCX");
  await waitForInk();
  assert.ok(await evaluate(() => document.querySelector("#editor").hidden &&
    ["#apply", "#cancel", "#download"].every((id) => document.querySelector(id).disabled)));
  // Match fixtures/decimal-lists.md exactly, including independent list instances
  // and the single label on the wrapping fourth paragraph.
  const listLabels = await evaluate(async () => {
    const presented = await Promise.all([...document.querySelectorAll("img.page-ink")].map(async (image) => {
      const index = Number(image.nextElementSibling.dataset.page);
      const book = new DOMParser().parseFromString(await (await fetch(image.src)).text(), "image/svg+xml");
      const spec = book.documentElement.getAttribute("viewBox");
      const [,, width, height] = spec.split(" ").map(Number);
      const canvas = document.createElement("canvas");
      canvas.width = image.naturalWidth * 2;
      canvas.height = image.naturalHeight * 2;
      const context = canvas.getContext("2d");
      context.drawImage(image, 0, 0, canvas.width, canvas.height);
      const { data } = context.getImageData(0, 0, canvas.width, canvas.height);
      const point = (top, bottom) => {
        for (let y = Math.ceil(top * canvas.height / height); y < bottom * canvas.height / height; y++) {
          for (let x = Math.ceil(1024 * canvas.width / width); x < 1536 * canvas.width / width; x++) {
            if (data[4 * (y * canvas.width + x)] < 100) {
              return [(x + 0.5) * width / canvas.width / 64, (y + 0.5) * height / canvas.height / 64];
            }
          }
        }
        return null;
      };
      return [...book.querySelectorAll("[data-list-label]")].map((label) => {
        const glyphs = [...label.querySelectorAll("use")].map((glyph) => {
          const href = glyph.getAttribute("href");
          if (!book.getElementById(href.slice(1))?.parentElement?.matches("defs")) {
            throw Error("missing page-local list outline");
          }
          return href;
        });
        const [, x, baseline] = label.querySelector("use").getAttribute("transform")
          .match(/^translate\((\d+) (\d+)\) scale\(0\.375 -0\.375\)$/).map(Number);
        return { index, paragraph: Number(label.getAttribute("data-list-label")), spec,
          glyphs, baseline, x, ink: point(baseline - 10 * 64, baseline) };
      });
    }));
    return presented.flat();
  });
  assert.deepEqual(listLabels.map(({ paragraph }) => paragraph), [1, 3, 4, 5, 6]);
  const [one, two, anotherOne, three, anotherTwo] = listLabels.map(({ glyphs }) => glyphs);
  assert.deepEqual(one, anotherOne);
  assert.deepEqual(two, anotherTwo);
  assert.equal(new Set([one[0], two[0], three[0]]).size, 3);
  assert.equal(new Set(listLabels.map(({ glyphs }) => glyphs[1])).size, 1);
  assert.ok(listLabels.every(({ spec, x, glyphs, ink }) =>
    spec === "0 0 7040 14080" && x === 16 * 64 && glyphs.length === 2 && ink),
  "12 pt outline glyphs produce pixels in the list gutter");

  const firstLabelPage = listLabels[0].index;
  await evaluate((page) => document.querySelector(`svg[data-page="${page}"]`).scrollIntoView({ block: "center" }), firstLabelPage);
  // The fixture's explicit tab stop puts "First" at 40 pt. Use the
  // label baseline to aim inside the first row regardless of line height.
  const y = listLabels[0].baseline / 64 - 4;
  const listBodyStart = await evaluate(pagePoint, firstLabelPage, 41, y);
  const listBodyEnd = await evaluate(pagePoint, firstLabelPage, 56, y);
  const labelGlyph = await evaluate(pagePoint, firstLabelPage, ...listLabels[0].ink);
  const tabGap = await evaluate(pagePoint, firstLabelPage, 35, y);
  const leftMargin = await evaluate(pagePoint, firstLabelPage, 5, y);
  await mouse(move(listBodyStart), down, up);
  await waitFor(() => document.querySelector(".caret")?.getAttribute("x1") === "2560" &&
    document.querySelector("#status").textContent.endsWith("paragraph 2 · scalar offset 0"),
  "body starts at the tab stop with no synthetic scalar prefix");
  for (const [area, point] of [["label ink", labelGlyph], ["tab gap", tabGap], ["left margin", leftMargin]]) {
    await mouse(move(listBodyStart), down, move(listBodyEnd), up);
    await waitFor(() => document.querySelector(".selection"), "selection in numbered body text");
    await mouse(move(point), down, up);
    await waitFor(() => document.querySelector("#status").textContent.endsWith("no text hit") &&
      !document.querySelector(".caret, .selection"), `click on ${area} clears body selection without a hit`);
  }
  console.log("Firefox numbered DOCX: decoded decimal labels, selectable body and no margin hits");

  const tableFixture = "physical-fixed-grid-table.docx";
  const tableResponse = await fetch(new URL(tableFixture, url));
  assert.equal(tableResponse.ok, true, `GET ${tableFixture}: ${tableResponse.status}`);
  assert.deepEqual(Buffer.from(await tableResponse.arrayBuffer()), await readFile(new URL(
    `../../../crates/rocx-layout/tests/fixtures/${tableFixture}`, import.meta.url,
  )), "the served fixed-grid DOCX matches the source fixture byte for byte");
  await click("#tabled");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-fixed-grid-table.docx · read-only"),
    "opened fixed-grid table DOCX");
  assert.ok(await evaluate(() => document.querySelector("#editor").hidden &&
    ["#apply", "#cancel", "#download"].every((id) => document.querySelector(id).disabled)));
  const tablePages = await readTablePages();
  const baselines = ({ glyphs }) => new Set(glyphs.map(({ y }) => y)).size;
  assert.deepEqual(tablePages.map(({ body, rows }) => ({
    bodyInk: body.length > 0,
    rows: rows.map(({ identity, range, cells }) => ({ identity, range, cells: cells.map(baselines) })),
  })), [
    { bodyInk: true, rows: [] },
    { bodyInk: false, rows: [{ identity: [1, 0], range: [0, 1], cells: [2, 1] }] },
    { bodyInk: true, rows: [{ identity: [1, 1], range: [0, 1], cells: [1, 1] }] },
  ], "the first table row wraps on a table-only sheet; the second shares a sheet with body text");
  assert.ok(tablePages.every(({ spec }) => spec === "0 0 7040 4000"), "table-only sheets retain physical bounds");

  await checkThirdPageEviction();
  assert.deepEqual(await readTablePage(2), tablePages[2], "the repainted sheet retains its table and body ink");
  const checkInertCell = async (page, { glyphs }, label, which = 0) => {
    await showInkPage(page);
    await mouse(move(await evaluate(pagePoint, page, ...glyphs.at(which).point)), down, up);
    await waitFor(() => document.querySelector("#status").textContent.endsWith("no text hit") &&
      !document.querySelector(".caret, .selection"), label);
  };
  await checkInertCell(1, tablePages[1].rows[0].cells[0], "no hit on the table-only sheet");

  await showInkPage(2);
  const afterTable = tablePages[2].body;
  const afterTableStart = await evaluate(pagePoint, 2, ...afterTable[0].point);
  const afterTableEnd = await evaluate(pagePoint, 2, ...afterTable.at(-1).point);
  await mouse(move(afterTableStart), down, move(afterTableEnd), up);
  await waitFor(() => document.querySelector('svg[data-page="2"] .selection') &&
    document.querySelector("#status").textContent.includes("paragraph 3 · scalar offset"),
  "body selection after the table retains its original body slot");
  await checkInertCell(2, tablePages[2].rows[0].cells[0], "click on table ink clears body selection without a hit");
  console.log("Firefox fixed-grid DOCX: decoded cell ink, viewport repaint and body-only selection");

  await click("#spanned");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-horizontal-table-span.docx · read-only"),
    "opened horizontal table span DOCX");
  const spanPages = await readTablePages();
  assert.deepEqual(spanPages.map(({ rows }) => rows.flatMap(({ cells }) => cells.map(baselines))),
    [[1], [1, 1]], "the first physical cell uses its full span without repagination artifacts");
  await checkInertCell(0, spanPages[0].rows[0].cells[0], "no hit on merged cell ink");
  console.log("Firefox table spans: one merged cell before two ordinary cells, on two sheets");

  await click("#tableheaders");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-repeated-table-headers.docx · read-only"),
    "opened repeated table headers DOCX");
  const headerPages = await readTablePages();
  assert.deepEqual(headerPages.map(({ rows }) => rows.map(({ identity, repeated, cells }) =>
    [identity[1], repeated, cells.some(({ glyphs }) => glyphs.length > 0)])),
  [[], [[0, false, true], [1, false, true]], [[0, true, true], [2, false, true]], []]);
  const headerGlyphIds = (page) => headerPages[page].rows[0].cells.map(({ glyphs }) => glyphs.map(({ id }) => id));
  assert.deepEqual(headerGlyphIds(1), headerGlyphIds(2), "the same header glyphs repeat on the continuation sheet");
  await checkInertCell(2, headerPages[2].rows[0].cells[0], "no body hit on repeated header ink");
  console.log("Firefox repeated headers: paint repeats on the continuation sheet without text stops");

  await click("#verticalmerge");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-vertical-table-merge.docx · read-only"),
    "opened vertical merge DOCX");
  const verticalPages = await readTablePages();
  assert.deepEqual(verticalPages.map(({ rows }) => rows.flatMap(({ cells }) => cells
    .filter(({ span }) => span !== 1).map((cell) => [cell.span, baselines(cell)]))), [[], [[2, 3], [0, 0]], []]);
  const merged = verticalPages[1].rows.flatMap(({ cells }) => cells).find(({ span }) => span === 2);
  await checkInertCell(1, merged, "no body hit on vertically merged text", -1);
  console.log("Firefox vertical table merge: both rows stay together and the empty continuation adds no ink");

  await click("#tablefragments");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-table-row-fragments.docx · read-only") ||
    document.querySelector("#diagnostic").textContent, "opened split table row DOCX");
  assert.equal(await evaluate(() => document.querySelector("#diagnostic").textContent), "");
  const fragments = await readTablePages();
  assert.deepEqual(fragments.map(({ rows }) => rows.map(({ identity, range, cells }) => ({
    identity, range, counts: cells.map(({ glyphs }) => glyphs.length),
  }))), [
    [{ identity: [1, 0], range: [0, 2], counts: [2, 2] }],
    [{ identity: [1, 0], range: [2, 4], counts: [2, 0] }],
  ]);
  const [firstFragment, secondFragment] = fragments.map(({ rows }) => rows[0].cells.flatMap(({ glyphs }) => glyphs));
  const ink = [...firstFragment, ...secondFragment];
  assert.equal(new Set(ink.map(({ id }) => id)).size, 6, "each of A/B/C/D and X/Z paints once");
  assert.ok(fragments.every(({ body }) => body.length > 0));
  assert.ok(Math.max(...fragments[0].body.map(({ y }) => y)) < Math.min(...firstFragment.map(({ y }) => y)),
    "Before paints above the first fragment");
  assert.ok(Math.min(...fragments[1].body.map(({ y }) => y)) > Math.max(...secondFragment.map(({ y }) => y)),
    "After paints below the continuation");
  await checkInertCell(1, fragments[1].rows[0].cells[0], "no body hit on table continuation ink");
  console.log("Firefox split table row: distinct bands on two sheets, no continuation ink in the exhausted cell");

  const declaredRows = await evaluate(async () => {
    const wasm = await import(new URL("pkg/rocx.js", location.href));
    await wasm.default();
    const bytes = async (name) => new Uint8Array(await (await fetch(new URL(name, location.href))).arrayBuffer());
    const layout = new wasm.ExperimentalLayoutSession(await bytes("font.ttf"), 768);
    try {
      const metrics = [];
      for (const rule of ["minimum", "exact"]) {
        const opened = layout.openSizedSectionPages(await bytes(`physical-${rule}-table-row-height.docx`));
        const geometry = opened.geometry();
        try {
          const [row] = geometry.pageTableRows(2);
          const text = geometry.caretBox({ paragraph: 2, offset: 0 }, "downstream");
          const ink = row.cells[0].rows[0];
          metrics.push([geometry.pageCount, row.bottom - row.top, text.page,
            geometry.hitTest(2, ink.x, ink.top) === undefined]);
        } finally {
          geometry.free();
          opened.free();
        }
      }
      const clipping = await bytes("physical-exact-table-row-height-clip.docx");
      let diagnostic;
      try {
        layout.openSizedSectionPages(clipping).free();
      } catch (error) {
        diagnostic = String(error);
      }
      return { metrics, diagnostic };
    } finally {
      layout.free();
    }
  });
  assert.deepEqual(declaredRows.metrics, [[4, 2240, 3, true], [4, 2240, 3, true]],
    "Firefox's Wasm uses the explicit heights and keeps body hits out of table cells");
  assert.match(declaredRows.diagnostic, /exact row cell does not fit without clipping/);
  const lineSpacing = await evaluate(async () => {
    const wasm = await import(new URL("pkg/rocx.js", location.href));
    await wasm.default();
    const bytes = async (name) => new Uint8Array(await (await fetch(new URL(name, location.href))).arrayBuffer());
    const layout = new wasm.ExperimentalLayoutSession(await bytes("font.ttf"), 768);
    const opened = layout.openSizedPages(await bytes("physical-minimum-line-spacing.docx"));
    const geometry = opened.geometry();
    try {
      const beta = geometry.caretBox({ paragraph: 1, offset: 6 }, "downstream");
      const after = geometry.caretBox({ paragraph: 2, offset: 0 }, "downstream");
      return [geometry.pageCount, beta.page, beta.bottom - beta.top, after.top - beta.top,
        geometry.hitTest(1, beta.x, beta.bottom + 1) === undefined];
    } finally {
      geometry.free();
      opened.free();
      layout.free();
    }
  });
  assert.deepEqual(lineSpacing, [2, 1, 894, 1280, true],
    "Firefox's Wasm distinguishes reserved line space from text hits");

  const colorFixture = "physical-direct-run-colors.docx";
  const colorResponse = await fetch(new URL(colorFixture, url));
  assert.equal(colorResponse.ok, true, `GET ${colorFixture}: ${colorResponse.status}`);
  assert.deepEqual(Buffer.from(await colorResponse.arrayBuffer()), await readFile(new URL(
    `../../../crates/rocx-layout/tests/fixtures/${colorFixture}`, import.meta.url,
  )), "the served run color DOCX matches the source fixture byte for byte");
  await click("#colored");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-direct-run-colors.docx · read-only"),
    "opened run color DOCX");
  await waitForInk();
  assert.ok(await evaluate(() => document.querySelector("#editor").hidden &&
    ["#apply", "#cancel", "#download"].every((id) => document.querySelector(id).disabled)));

  const {
    actual, expected, uniqueOutlines, missing, inkSources, rasterColors,
    start: colorDragStart, end: colorDragEnd,
  } = await evaluate(async (fixture) => {
    const wasm = await import(new URL("pkg/rocx.js", location.href));
    await wasm.default();
    const load = (name) => fetch(new URL(name, location.href));
    const bytes = async (name) => new Uint8Array(await (await load(name)).arrayBuffer());
    const atlas = await (await load("font-atlas.json")).json();
    const layout = new wasm.ExperimentalLayoutSession(await bytes("font.ttf"), 768);
    const opened = layout.openSizedSectionPages(await bytes(fixture));
    const geometry = opened.geometry();
    try {
      let start, end;
      const expected = Array.from({ length: geometry.pageCount }, (_, index) => {
        const { lines, glyphs, glyphSizes, rows } = geometry.page(index);
        const spans = geometry.pageGlyphColors(index);
        const visible = [];
        for (let row = 0; row < lines.length / 9; row++) {
          const [first, count] = lines.subarray(row * 9 + 5, row * 9 + 7);
          const [x, top, baseline, bottom] = rows.subarray(row * 6 + 2, row * 6 + 6);
          const firstVisible = visible.length;
          for (let offset = 0; offset < count; offset++) {
            const glyph = first + offset;
            const id = glyphs[glyph * 5];
            if (!atlas.paths[id]) continue;
            const span = spans.find((span) => span.row === row && span.start <= offset && offset < span.end);
            const scale = glyphSizes[glyph] / atlas.unitsPerEm;
            const gx = x + (glyphs[glyph * 5 + 1] | 0);
            const gy = baseline + (glyphs[glyph * 5 + 2] | 0);
            const fill = span ? `#${span.rgb.map((c) => c.toString(16).padStart(2, "0")).join("")}` : "#000000";
            visible.push([`#f0g${id}`, `translate(${gx} ${gy}) scale(${scale} ${-scale})`, fill, !!span]);
          }
          if (!start && visible.length - firstVisible > 1 && visible.slice(firstVisible).some((glyph) => glyph[3])) {
            const width = lines[row * 9 + 4] | 0;
            start = [index, (x + width / 4) / 64, (top + bottom) / 128];
            end = [index, (x + width * 3 / 4) / 64, (top + bottom) / 128];
          }
        }
        return visible;
      });
      const images = [...document.querySelectorAll("#pages img.page-ink")];
      const pages = await Promise.all(images.map(async (image) =>
        new DOMParser().parseFromString(await (await fetch(image.src)).text(), "image/svg+xml")));
      const knownColors = [[192, 32, 48], [32, 80, 176], [0, 0, 0]];
      const raster = new Set();
      for (const image of images) {
        const canvas = document.createElement("canvas");
        canvas.width = image.naturalWidth * 4;
        canvas.height = image.naturalHeight * 4;
        const context = canvas.getContext("2d");
        context.drawImage(image, 0, 0, canvas.width, canvas.height);
        const pixels = context.getImageData(0, 0, canvas.width, canvas.height).data;
        for (let i = 0; i < pixels.length; i += 4) {
          for (const [index, [r, g, b]] of knownColors.entries()) {
            if (pixels[i] === r && pixels[i + 1] === g && pixels[i + 2] === b && pixels[i + 3] === 255) {
              raster.add(index);
            }
          }
        }
      }
      return {
        expected, start, end, inkSources: images.map((image) => image.src),
        rasterColors: [...raster].sort(),
        actual: pages.map((page) => [...page.querySelectorAll("svg > g > use")].map((use) => [
          use.getAttribute("href"), use.getAttribute("transform"), use.getAttribute("fill") ?? "#000000", use.hasAttribute("fill"),
        ])),
        uniqueOutlines: pages.every((page) => {
          const paths = [...page.querySelectorAll("defs path")];
          return paths.length === new Set(paths.map((path) => path.id)).size &&
            paths.every((path) => path.getAttribute("d") === atlas.paths[Number(path.id.slice(3))] &&
              !path.hasAttribute("fill"));
        }),
        missing: geometry.pageGlyphColors(geometry.pageCount) === undefined,
      };
    } finally {
      geometry.free();
      opened.free();
      layout.free();
    }
  }, colorFixture);
  assert.ok(uniqueOutlines && missing, "uncolored shared outlines and undefined for a missing sheet");
  assert.deepEqual(new Set(actual.flat().map((glyph) => glyph[2])),
    new Set(["#c02030", "#2050b0", "#000000"]),
    "both fixture colors and default black appear on visible glyphs");
  assert.deepEqual(rasterColors, [0, 1, 2], "both run colors and black are visible in the decoded images");
  assert.deepEqual(actual, expected, "only the specified row-local glyphs receive fills, without changing geometry");

  assert.ok(colorDragStart && colorDragEnd, "fixture has a selectable colored row with multiple glyphs");
  await evaluate((index) => document.querySelector(`svg[data-page="${index}"]`).scrollIntoView({ block: "center" }), colorDragStart[0]);
  const colorStart = await evaluate(pagePoint, ...colorDragStart);
  const colorEnd = await evaluate(pagePoint, ...colorDragEnd);
  await mouse(move(colorStart), down, move(colorEnd), up);
  await waitFor(() => document.querySelector(".selection") && document.querySelector(".caret") &&
    document.querySelector("#status").textContent.includes("scalar offset"), "colored body text remains selectable");
  assert.deepEqual(await evaluate(() => [...document.querySelectorAll("#pages img.page-ink")].map((img) => img.src)),
    inkSources, "the selection overlay leaves the displayed colored ink in place");
  console.log("Firefox SVG run colors: decoded RGB ink, shared outlines and scalar selection");

  const linkFixture = "physical-direct-hyperlink.docx";
  const linkResponse = await fetch(new URL(linkFixture, url));
  assert.equal(linkResponse.ok, true, `GET ${linkFixture}: ${linkResponse.status}`);
  assert.deepEqual(Buffer.from(await linkResponse.arrayBuffer()), await readFile(new URL(
    `../../../crates/rocx-layout/tests/fixtures/${linkFixture}`, import.meta.url,
  )), "the served hyperlink DOCX matches the source fixture byte for byte");
  const pageUrl = await session("/url");
  const windows = await session("/window/handles");
  await click("#linked");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-direct-hyperlink.docx · read-only"),
    "opened hyperlink DOCX");
  assert.ok(await evaluate(() => [...document.querySelectorAll("svg.docx")].every(
    (page) => page.dataset.pageRenderer === "svg" && !page.querySelector("use, rect.link-region"),
  )), "the hyperlink sample uses shared SVG ink with separate interaction layers");
  assert.ok(await evaluate(() => document.querySelector("#editor").hidden &&
    ["#apply", "#cancel", "#download"].every((id) => document.querySelector(id).disabled)));

  const linkGeometry = await evaluate(async (fixture) => {
    const wasm = await import(new URL("pkg/rocx.js", location.href));
    await wasm.default();
    const bytes = async (name) => new Uint8Array(await (await fetch(name)).arrayBuffer());
    const layout = new wasm.ExperimentalLayoutSession(await bytes("font.ttf"), 768);
    const opened = layout.openSizedSectionPages(await bytes(fixture));
    const geometry = opened.geometry();
    try {
      const links = Array.from({ length: geometry.pageCount }, (_, i) => geometry.pageLinks(i)).flat();
      const actual = [...document.querySelectorAll(".page-links rect.link-region")].map((rect) => [
        Number(rect.closest(".page-frame").querySelector("svg[data-page]").dataset.page),
        ...["x", "y", "width", "height"].map((attr) => Number(rect.getAttribute(attr))),
        getComputedStyle(rect).pointerEvents, getComputedStyle(rect).fill,
      ]);
      return {
        links, actual, missing: geometry.pageLinks(geometry.pageCount) === undefined,
        selection: geometry.selectionRects({ paragraph: 0, offset: 4 }, { paragraph: 0, offset: 15 }),
      };
    } finally {
      geometry.free();
      opened.free();
      layout.free();
    }
  }, linkFixture);
  const target = "https://example.invalid/original";
  assert.deepEqual(linkGeometry.links.map(({ paragraph, start, end, target }) => [paragraph, start, end, target]), [
    [0, 4, 15, target], [0, 4, 15, target],
  ], "each wrapped fragment retains the stored target and full source scalar range");
  assert.equal(linkGeometry.missing, true);
  assert.deepEqual(linkGeometry.links.map(({ rect }) => rect), linkGeometry.selection,
    "the wrapped link occupies the same rectangles as its scalar selection");
  assert.deepEqual(linkGeometry.actual, linkGeometry.selection.map(({ page, left, right, top, bottom }) => [
    page, left, top, right - left, bottom - top, "none", "rgb(188, 233, 235)",
  ]), "the demo visibly paints inert rectangles over the link's source range");

  const { page, left, right, top, bottom } = linkGeometry.links[0].rect;
  await showInkPage(page);
  const sharedLinkSvg = await evaluate(async (page) => {
    const overlay = document.querySelector(`svg[data-page="${page}"]`);
    window.linkInk = overlay.previousElementSibling;
    return (await fetch(window.linkInk.src)).text();
  }, page);
  assert.match(sharedLinkSvg, /<use href="#f0g\d+"/);
  assert.doesNotMatch(sharedLinkSvg, /<a\b|example\.invalid|data-link|selection|caret/);

  // A decoded ink image alone cannot witness the cyan backdrop: check the
  // actual page composite for both the marking and the glyphs within it.
  const composite = await evaluate(async (screenshot) => {
    const image = new Image();
    image.src = `data:image/png;base64,${screenshot}`;
    await image.decode();
    const canvas = document.createElement("canvas");
    canvas.width = image.naturalWidth;
    canvas.height = image.naturalHeight;
    const ctx = canvas.getContext("2d");
    ctx.drawImage(image, 0, 0);
    const scale = canvas.width / innerWidth;
    return [...document.querySelectorAll(".page-links rect.link-region")].map((rect) => {
      const box = rect.getBoundingClientRect();
      const x = Math.ceil(box.left * scale), y = Math.ceil(box.top * scale);
      const w = Math.floor(box.right * scale) - x, h = Math.floor(box.bottom * scale) - y;
      const { data } = ctx.getImageData(x, y, w, h);
      let marking = 0, glyphs = 0;
      for (let i = 0; i < data.length; i += 4) {
        const [r, g, b] = data.subarray(i, i + 3);
        if (Math.abs(r - 188) <= 4 && Math.abs(g - 233) <= 4 && Math.abs(b - 235) <= 4) marking++;
        if (Math.max(r, g, b) < 60) glyphs++;
      }
      return { marking, glyphs };
    });
  }, await session("/screenshot"));
  assert.equal(composite.length, 2);
  assert.ok(composite.every(({ marking, glyphs }) => marking > 20 && glyphs > 20),
    `both wrapped fragments keep cyan markings behind dark body ink: ${JSON.stringify(composite)}`);
  const linkStart = await evaluate(pagePoint, page, (left * 3 + right) / 256, (top + bottom) / 128);
  const linkEnd = await evaluate(pagePoint, page, (left + right * 3) / 256, (top + bottom) / 128);
  await mouse(move(linkStart), down, up);
  await waitFor(() => document.querySelector(".caret") && /paragraph 1 · scalar offset [5-9]$/.test(
    document.querySelector("#status").textContent), "genuine click inside hyperlink yields a body caret");
  await mouse(move(linkStart), down, move(linkEnd), up);
  await waitFor(() => document.querySelector(".selection") && document.querySelector(".caret") &&
    /paragraph 1 · scalar offset (?:[6-9]|10)$/.test(document.querySelector("#status").textContent),
  "genuine drag within hyperlink yields a body selection");
  assert.equal(await session("/url"), pageUrl);
  assert.deepEqual(await session("/window/handles"), windows);
  assert.ok(await evaluate((target) => !document.querySelector("svg.docx a") &&
    !document.querySelector("#pages").innerHTML.includes(target) && !performance.getEntriesByName(target).length,
  target), "hyperlink target is not emitted as DOM or requested by the page");
  assert.ok(await evaluate((page) => {
    const ink = document.querySelector(`svg[data-page="${page}"]`).previousElementSibling;
    const retained = ink === window.linkInk;
    delete window.linkInk;
    return retained;
  }, page), "hit and selection retain the displayed image");
  console.log("Firefox SVG hyperlinks: composited wrap markings, real scalar hit and selection, no navigation");

  const inspectActions = async (page, expected) => {
    await evaluate((page) => {
      const input = document.querySelector("#link-page");
      input.value = page;
      input.dispatchEvent(new Event("input"));
    }, String(page));
    await click("#show-link-actions");
    await waitFor(() => document.querySelector("#link-actions-status").textContent.includes("destination"),
      `external action metadata on page ${page}`);
    assert.deepEqual(await evaluate(() => Array.from(
      document.querySelectorAll("#link-actions button"), button => button.textContent,
    )), expected);
  };
  await evaluate(() => {
    window.realOpenForLinkProbe = window.open;
    window.linkProbeCalls = [];
    window.open = (...args) => { window.linkProbeCalls.push(args); };
  });
  await inspectActions(page + 1, [`Body text: ${target}`]);
  assert.deepEqual(await evaluate(() => window.linkProbeCalls), []);
  await click("#story-linked");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-variant-story-links-linked.docx"),
    "opened owner-local story link sample");
  await inspectActions(4, [
    "Header: https://example.invalid/1-first-header", "Footer: https://example.invalid/0-first-footer",
  ]);
  // A genuine keyboard event activates only the selected owner-local URL.
  await session("/window", "POST", { handle: await session("/window") });
  await evaluate(() => document.querySelectorAll("#link-actions button")[1].focus());
  await waitFor(() => document.hasFocus() && document.activeElement === document.querySelectorAll("#link-actions button")[1],
    "external link action focused");
  await keyboard(...tap(" "));
  await waitFor(() => window.linkProbeCalls.length === 1, "trusted footer link action");
  assert.deepEqual(await evaluate(() => window.linkProbeCalls), [
    ["https://example.invalid/0-first-footer", "_blank", "noopener,noreferrer"],
  ]);
  await click("#picture-linked");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-hyperlink-picture-linked.docx"),
    "opened linked picture sample");
  await inspectActions(2, ["Picture: https://example.invalid/picture"]);
  assert.deepEqual(await evaluate(() => {
    window.open = window.realOpenForLinkProbe;
    const calls = window.linkProbeCalls;
    delete window.realOpenForLinkProbe;
    delete window.linkProbeCalls;
    return calls;
  }), [["https://example.invalid/0-first-footer", "_blank", "noopener,noreferrer"]]);
  assert.equal(await session("/url"), pageUrl);
  assert.deepEqual(await session("/window/handles"), windows);
  console.log("Firefox explicit external link actions: wrapped body, selected header/footer owner, and picture");

  await click("#bookmarked");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-bookmark-link.docx · read-only"),
    "opened bookmark-link DOCX");
  const bookmark = await evaluate(async () => {
    const wasm = await import(new URL("pkg/rocx.js", location.href));
    await wasm.default();
    const bytes = async (name) => new Uint8Array(await (await fetch(name)).arrayBuffer());
    const layout = new wasm.ExperimentalLayoutSession(await bytes("font.ttf"), 768);
    const opened = layout.openSizedSectionPages(await bytes("physical-bookmark-link.docx"));
    const geometry = opened.geometry();
    try {
      const [link] = geometry.bookmarkLinks();
      return {
        source: geometry.caretBox({ paragraph: link.paragraph, offset: link.start + 1 }, "downstream"),
        target: geometry.caretBox({ paragraph: link.target.paragraph, offset: link.target.start }, "downstream"),
      };
    } finally {
      geometry.free();
      opened.free();
      layout.free();
    }
  });
  assert.ok(bookmark.target.page > bookmark.source.page);
  assert.deepEqual(await evaluate(() => Array.from(document.querySelectorAll("#bookmark-targets button"),
    (button) => button.textContent)), ["Go to Destination"], "two links share one destination control");
  await evaluate((index) => document.querySelector(`svg[data-page="${index}"]`).scrollIntoView({ block: "center" }),
    bookmark.source.page);
  const sourcePoint = await evaluate(pagePoint, bookmark.source.page, bookmark.source.x / 64,
    (bookmark.source.top + bookmark.source.bottom) / 128);
  await mouse(move(sourcePoint), down, up);
  await waitFor(() => /paragraph 1 · scalar offset 4$/.test(document.querySelector("#status").textContent),
    "ordinary click in the source link still places a caret");
  assert.equal(await evaluate(() => document.querySelector("#bookmark-status").textContent), "");
  // Firefox ESR may deliver synthetic key events to the selected element
  // without performing native activation when its content window is inactive.
  await session("/window", "POST", { handle: await session("/window") });
  await evaluate(() => document.querySelector("#bookmark-targets button").focus());
  await waitFor(() => document.hasFocus() && document.activeElement === document.querySelector("#bookmark-targets button"),
    "bookmark button is focused in the active document");
  await keyboard(...tap(" "));
  await waitFor((page, top) => {
    const root = document.querySelector(`svg[data-page="${page}"]`);
    const { y } = new DOMPoint(0, top).matrixTransform(root.getScreenCTM());
    return document.activeElement === root && y >= 0 && y < innerHeight &&
      document.querySelector("#bookmark-status").textContent === `Destination · page ${page + 1}`;
  }, "keyboard jump focuses the destination sheet and brings its row into view", bookmark.target.page, bookmark.target.top);
  assert.ok(await evaluate((page) => document.querySelector(`svg[data-page="${page}"] .caret`) &&
    !document.querySelector("svg.docx a"), bookmark.source.page), "jump preserves document selection and does not add links to SVG");
  assert.equal(await session("/url"), pageUrl);
  assert.deepEqual(await session("/window/handles"), windows);
  await click("#linked");
  await waitFor(() => document.querySelector("#bookmark-navigation").hidden &&
    document.querySelector("#bookmark-targets").childElementCount === 0, "another document clears bookmark controls");
  console.log("Firefox bookmark jump: guarded destination, keyboard focus, unchanged source caret and URL");

  const pngFixture = "physical-inline-png.docx";
  const pngSource = new URL(`../../../crates/rocx-layout/tests/fixtures/${pngFixture}`, import.meta.url);
  const pngResponse = await fetch(new URL(pngFixture, url));
  assert.equal(pngResponse.ok, true, `GET ${pngFixture}: ${pngResponse.status}`);
  assert.deepEqual(Buffer.from(await pngResponse.arrayBuffer()), await readFile(pngSource),
    "served image DOCX matches the source fixture");
  const embeddedBytes = async (source, part) => {
    const { stdout } = await promisify(execFile)(process.env.PYTHON ?? "python3", [
      "-c", "import base64, sys, zipfile; print(base64.b64encode(zipfile.ZipFile(sys.argv[1]).read(sys.argv[2])).decode())",
      fileURLToPath(source), part,
    ]);
    return stdout.trim();
  };
  const pngBytes = await embeddedBytes(pngSource, "word/media/image1.png");
  await click("#pictured");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-inline-png.docx · read-only"),
    "opened inline PNG DOCX");
  await waitForInk();
  const readImagePages = (mime) => evaluate(async (mime) => {
    const result = [];
    for (const ink of document.querySelectorAll("#pages img.page-ink")) {
      const page = new DOMParser().parseFromString(await (await fetch(ink.src)).text(), "image/svg+xml");
      const [, , pageWidth, pageHeight] = page.documentElement.getAttribute("viewBox").split(" ").map(Number);
      const images = [];
      for (const image of page.querySelectorAll("defs image")) {
        const href = image.getAttribute("href");
        if (!href.startsWith(`data:${mime};base64,`)) throw new Error("incorrect image URL MIME");
        const bitmap = new Image();
        bitmap.src = href;
        await bitmap.decode();
        const transform = page.querySelector(`use[href="#${image.id}"]`).getAttribute("transform");
        const rect = transform.match(/^translate\((-?\d+) (-?\d+)\) scale\((\d+) (\d+)\)$/).slice(1).map(Number);
        const [left, top] = rect;
        // Sample the actual presented image, not a separately constructed crop.
        // Letterboxing a square would leave these left-edge samples white.
        const canvas = document.createElement("canvas");
        canvas.width = ink.naturalWidth * 4;
        canvas.height = ink.naturalHeight * 4;
        const context = canvas.getContext("2d");
        context.drawImage(ink, 0, 0, canvas.width, canvas.height);
        const sample = (x, y) => [...context.getImageData(
          Math.floor(x * canvas.width / pageWidth), Math.floor(y * canvas.height / pageHeight), 1, 1,
        ).data];
        images.push({
          rect, preserveAspectRatio: image.getAttribute("preserveAspectRatio"),
          bitmap: [bitmap.naturalWidth, bitmap.naturalHeight],
          leftEdgePixels: [1, 32].map((y) => sample(left + 64, top + y * 64)),
          href,
        });
      }
      result.push({ text: Boolean(page.querySelector('use[href^="#f"]')), images });
    }
    return result;
  }, mime);
  const imagePages = await readImagePages("image/png");
  assert.deepEqual(imagePages, [
    { text: true, images: [] },
    { text: false, images: [{
      rect: [640, 640, 2560, 2176], preserveAspectRatio: "none", bitmap: [2, 2],
      leftEdgePixels: [[255, 0, 0, 255], [0, 0, 255, 255]],
      href: `data:image/png;base64,${pngBytes}`,
    }] },
    { text: true, images: [] },
  ], "the image-only sheet stretches the original square bitmap to its declared extent");
  const presentedMedia = () => document.querySelector('svg[data-page="1"]').previousElementSibling.src;
  const pngInk = await evaluate(presentedMedia);
  await evaluate(() => document.querySelector('svg[data-page="1"]').scrollIntoView({ block: "center" }));
  const imageStart = await evaluate(pagePoint, 1, 20, 20);
  const imageEnd = await evaluate(pagePoint, 1, 40, 35);
  await mouse(move(imageStart), down, move(imageEnd), up);
  await waitFor(() => document.querySelector("#status").textContent.endsWith("no text hit") &&
    !document.querySelector(".caret, .selection") && document.querySelector("#editor").hidden,
  "image-only sheet has no caret or selection");
  assert.equal(await evaluate(presentedMedia), pngInk);
  console.log("Firefox SVG inline PNG: original bytes, decoded edges, and no text hit");

  await checkThirdPageEviction();
  console.log("Firefox viewport: eviction and fresh ink leave the sheet's overlay and bounds unchanged");

  const jpegFixture = "physical-inline-jpeg.docx";
  const jpegSource = new URL(`../../../crates/rocx-layout/tests/fixtures/${jpegFixture}`, import.meta.url);
  const jpegResponse = await fetch(new URL(jpegFixture, url));
  assert.equal(jpegResponse.ok, true, `GET ${jpegFixture}: ${jpegResponse.status}`);
  assert.deepEqual(Buffer.from(await jpegResponse.arrayBuffer()), await readFile(jpegSource));
  await click("#jpeg");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-inline-jpeg.docx · read-only"),
    "opened inline JPEG DOCX");
  await waitForInk();
  const jpegPages = await readImagePages("image/jpeg");
  const [jpegImage] = jpegPages[1].images;
  assert.deepEqual(jpegPages.map(({ text, images }) => [text, images.length]), [[true, 0], [false, 1], [true, 0]]);
  const { leftEdgePixels, ...jpegPaint } = jpegImage;
  assert.deepEqual(jpegPaint, {
    rect: [640, 640, 2560, 2176], preserveAspectRatio: "none", bitmap: [16, 16],
    href: `data:image/jpeg;base64,${await embeddedBytes(jpegSource, "word/media/image1.jpg")}`,
  });
  for (const pixel of leftEdgePixels) {
    assert.ok(pixel.every((value, channel) => Math.abs(value - [24, 96, 180, 255][channel]) <= 2),
      `stretched JPEG ink should reach its left edge: ${pixel}`);
  }
  console.log("Firefox SVG inline JPEG: original bytes, exact extent and decoded edge pixels");

  await click("#storyvariants");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-variant-page-stories.docx · read-only"),
    "opened first/even story DOCX");
  await showInkPage(1);
  await waitForInk();
  const variants = await readStoryInk();
  assert.deepEqual(variants.map(groupKinds), [["header"], ["header"], ["header", "footer"], ["header"]]);
  const headerIds = (page) => glyphIds(page.groups[0]);
  assert.equal(new Set(variants.slice(0, 3).map(headerIds)).size, 3);
  assert.equal(headerIds(variants[0]), headerIds(variants[3]));
  console.log("Firefox page variants: title precedence and deliberate blank footers");
  await click("#oddsection");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-odd-page-section.docx · read-only"),
    "opened odd-start section DOCX");
  // Center the middle sheet so the two-page prefetch on either side covers
  // this five-sheet fixture before comparing all of its painted pages.
  await showInkPage(2);
  await waitForInk();
  const paritySheets = await readStoryInk();
  assert.deepEqual(paritySheets.map((s) => s.hasInk), [true, true, true, false, true]);
  assert.deepEqual(paritySheets[3].groups, []);
  assert.equal(paritySheets[3].spec, paritySheets[2].spec);
  assert.equal(headerIds(paritySheets[4]), headerIds(paritySheets[0]));
  await evaluate(() => document.querySelector('svg[data-page="3"]').scrollIntoView({ block: "center" }));
  const blankPoint = await evaluate(pagePoint, 3, 12, 55);
  await mouse(move(blankPoint), down, up);
  await waitFor(() => document.querySelector("#status").textContent.endsWith("no text hit"), "parity blank does not admit a caret");
  console.log("Firefox odd section start: a fully blank fourth sheet precedes the authored fifth sheet");

  await click("#underlined");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-direct-underlines.docx · read-only"),
    "direct underlines sample");
  await waitForInk();
  const underlines = await evaluate(async () => {
    const image = document.querySelector("#pages img.page-ink");
    const documentSvg = new DOMParser().parseFromString(await (await fetch(image.src)).text(), "image/svg+xml");
    const [, , width, height] = documentSvg.documentElement.getAttribute("viewBox").split(" ").map(Number);
    const canvas = document.createElement("canvas");
    canvas.width = image.naturalWidth * 8;
    canvas.height = image.naturalHeight * 8;
    const context = canvas.getContext("2d");
    context.drawImage(image, 0, 0, canvas.width, canvas.height);
    return [...documentSvg.querySelectorAll("svg > g > rect")].map((rect) => {
      const [x, y, w, h] = ["x", "y", "width", "height"].map((name) => Number(rect.getAttribute(name)));
      const fill = rect.getAttribute("fill");
      const sx = Math.floor((x + w / 2) * canvas.width / width);
      const sy = Math.floor((y + h / 2) * canvas.height / height);
      const [r, g, b] = context.getImageData(sx, sy, 1, 1).data;
      const visible = fill ? b > r + 30 && b > g + 25 : Math.max(r, g, b) < 100;
      return [fill, w > 0 && h > 0, visible];
    });
  });
  assert.deepEqual(underlines, [[null, true, true], ["#253c99", true, true], ["#253c99", true, true]]);
  console.log("Firefox SVG underlines: decoded default and RGB ink across the wrap");

  const tabSelection = await evaluate(async () => {
    const wasm = await import(new URL("pkg/rocx.js", location.href));
    await wasm.default();
    const bytes = async (name) => new Uint8Array(await (await fetch(new URL(name, location.href))).arrayBuffer());
    const layout = new wasm.ExperimentalLayoutSession(await bytes("font.ttf"), 768);
    const opened = layout.openSizedSectionPages(await bytes("physical-direct-left-tabs.docx"));
    const geometry = opened.geometry();
    try {
      return [1, 5].map((offset) => {
        const [rect] = geometry.selectionRects({ paragraph: 0, offset }, { paragraph: 0, offset: offset + 1 });
        const hit = geometry.hitPosition(rect.page, rect.right - 1, rect.top);
        return [rect.page, rect.row, rect.right, hit.point.offset];
      });
    } finally {
      geometry.free();
      opened.free();
      layout.free();
    }
  });
  assert.deepEqual(tabSelection, [[0, 0, 1920, 2], [0, 1, 1920, 6]]);
  console.log("Firefox explicit left tabs: selectable blank advances at the declared stop");

  const readOnlyInline = (fixture, errorPattern) => evaluate(async (fixture, errorPattern) => {
    const wasm = await import(new URL("pkg/rocx.js", location.href));
    await wasm.default();
    const bytes = async (name) => new Uint8Array(await (await fetch(new URL(name, location.href))).arrayBuffer());
    const layout = new wasm.ExperimentalLayoutSession(await bytes("font.ttf"), 768);
    const opened = layout.openSizedSectionPages(await bytes(fixture));
    const geometry = opened.geometry();
    try {
      const point = { paragraph: 0, offset: 4 };
      const caret = geometry.caretBox(point, "downstream");
      const selected = geometry.selectionRects(point, { paragraph: 0, offset: 15 });
      let refused = false;
      try {
        opened.previewInsert(caret.page, caret.x, caret.top, "!");
      } catch (error) {
        refused = String(error).includes(errorPattern);
      }
      return [selected.length, geometry.hitPosition(caret.page, caret.x, caret.top).point.offset, refused];
    } finally {
      geometry.free();
      opened.free();
      layout.free();
    }
  }, fixture, errorPattern);
  assert.deepEqual(await readOnlyInline("physical-stored-simple-field.docx", "simple field paragraphs are read-only"), [2, 4, true]);
  assert.deepEqual(await readOnlyInline("physical-stored-complex-field.docx", "complex field paragraphs are read-only"), [2, 4, true]);
  console.log("Firefox stored fields: wrapped scalar text with no edit preview");
  assert.deepEqual(await readOnlyInline("physical-final-text-revisions.docx", "tracked revision paragraphs are read-only"), [2, 4, true]);
  console.log("Firefox final tracked text: inserted scalars select; revision paragraphs are read-only");
  assert.deepEqual(await readOnlyInline("physical-inline-plain-text-control.docx", "content control paragraphs are read-only"), [2, 4, true]);
  console.log("Firefox inline controls: stored scalars select; control paragraphs are read-only");
  const faceFixture = "physical-direct-faces-alt.docx";
  for (const [served, source] of [
    [faceFixture, `fixtures/${faceFixture}`],
    ["font.ttf", "fonts/DejaVuSans-subset.ttf"],
    ["alternate-font.ttf", "fonts/NotoSans-subset.ttf"],
  ]) {
    const response = await fetch(new URL(served, url));
    assert.equal(response.ok, true, `GET ${served}: ${response.status}`);
    assert.deepEqual(Buffer.from(await response.arrayBuffer()), await readFile(new URL(
      `../../../crates/rocx-layout/tests/${source}`, import.meta.url,
    )), `${served} matches the pinned checkout asset`);
  }
  await click("#directfonts");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-direct-faces-alt.docx · read-only"),
    "opened direct font DOCX");
  assert.ok(await evaluate(() => document.querySelector('svg.docx[data-page-renderer="reference"]') &&
    !document.querySelector("#pages img.page-ink")),
    "alternate font faces still use the reference painter");
  const faces = await evaluate(async (fixture) => {
    const wasm = await import(new URL("pkg/rocx.js", location.href));
    await wasm.default();
    const load = (name) => fetch(new URL(name, location.href));
    const bytes = async (name) => new Uint8Array(await (await load(name)).arrayBuffer());
    const atlases = await Promise.all(["font-atlas.json", "alternate-font-atlas.json"]
      .map(async (name) => (await load(name)).json()));
    const session = wasm.ExperimentalLayoutSession.withDirectFonts(
      "Layout Primary", await bytes("font.ttf"), "Layout Alternate", await bytes("alternate-font.ttf"), 768,
    );
    const opened = session.openDirectFontPages(await bytes(fixture));
    const geometry = opened.geometry();
    try {
      const slots = [0, 1, 2].map((paragraph) => geometry.paragraphFontSlot(paragraph));
      const seen = [new Map(), new Map()];
      let drag;
      const expected = Array.from({ length: geometry.pageCount }, (_, index) => {
        const { lines, glyphs, glyphSizes, rows } = geometry.page(index);
        const visible = [];
        for (let row = 0; row < lines.length / 9; row++) {
          const paragraph = lines[row * 9];
          const slot = slots[paragraph];
          const { paths, unitsPerEm } = atlases[slot];
          const [width, first, count] = lines.subarray(row * 9 + 4, row * 9 + 7);
          const [x, top, baseline, bottom] = rows.subarray(row * 6 + 2, row * 6 + 6);
          if (paragraph === 1 && !drag) {
            drag = [0.2, 0.8].map((fraction) => [index, (x + width * fraction) / 64, (top + bottom) / 128]);
          }
          for (let glyph = first; glyph < first + count; glyph++) {
            const [id, dx, dy] = glyphs.subarray(glyph * 5, glyph * 5 + 3);
            if (!paths[id]) continue;
            seen[slot].set(id, paths[id]);
            const scale = glyphSizes[glyph] / unitsPerEm;
            visible.push([slot, paths[id], `translate(${x + (dx | 0)} ${baseline + (dy | 0)}) scale(${scale} ${-scale})`]);
          }
        }
        return visible;
      });
      const inherited = session.openDirectFontPages(await bytes("physical-inherited-faces.docx"));
      const inheritedGeometry = inherited.geometry();
      let inheritedSlots;
      try {
        inheritedSlots = [0, 1, 2, 3].map((p) => inheritedGeometry.paragraphFontSlot(p));
      } finally {
        inheritedGeometry.free();
        inherited.free();
      }
      return {
        slots, drag, expected, inheritedSlots,
        upem: atlases.map((atlas) => atlas.unitsPerEm),
        collision: [...seen[0]].some(([id, path]) => seen[1].has(id) && seen[1].get(id) !== path),
        readOnly: document.querySelector("#editor").hidden &&
          ["#apply", "#cancel", "#download"].every((id) => document.querySelector(id).disabled),
        actual: [...document.querySelectorAll("svg.docx")].map((page) =>
          [...page.querySelectorAll(":scope > g > use")].map((use) => {
            const path = document.getElementById(use.getAttribute("href").slice(1));
            return [Number(use.getAttribute("data-font-slot")), path?.getAttribute("d"), use.getAttribute("transform")];
          })),
      };
    } finally {
      geometry.free();
      opened.free();
      session.free();
    }
  }, faceFixture);
  assert.deepEqual(faces.slots, [0, 1, 1]);
  assert.deepEqual(faces.inheritedSlots, [0, 1, 1, 1]);
  assert.deepEqual(faces.upem, [2048, 1000]);
  assert.ok(faces.collision, "the sample contains conflicting outlines at the same numeric glyph ID");
  assert.deepEqual(faces.actual, faces.expected, "Firefox resolves each painted outline and scale against its selected face");
  assert.ok(faces.readOnly && faces.drag, "alternate text is visible without draft controls");
  await evaluate((index) => document.querySelector(`svg[data-page="${index}"]`).scrollIntoView({ block: "center" }), faces.drag[0][0]);
  const faceStart = await evaluate(pagePoint, ...faces.drag[0]);
  const faceEnd = await evaluate(pagePoint, ...faces.drag[1]);
  await mouse(move(faceStart), down, move(faceEnd), up);
  await waitFor(() => document.querySelector(".selection") && document.querySelector(".caret") &&
    document.querySelector("#status").textContent.includes("paragraph 2 · scalar offset"), "alternate-face body text remains selectable");
  console.log("Firefox direct fonts: pinned faces paint distinct outlines and scales, with scalar selection");

  await click("#footnoted");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-direct-footnote-long.docx · read-only"),
    "footnote sample");
  await waitForInk();
  const readNoteInk = () => evaluate(async () => {
    const pages = await Promise.all([...document.querySelectorAll("img.page-ink")].map(async (image) => {
      const page = Number(image.nextElementSibling.dataset.page);
      const doc = new DOMParser().parseFromString(await (await fetch(image.src)).text(), "image/svg+xml");
      const [,, width, height] = doc.documentElement.getAttribute("viewBox").split(" ").map(Number);
      const canvas = document.createElement("canvas");
      canvas.width = image.naturalWidth * 2;
      canvas.height = image.naturalHeight * 2;
      const context = canvas.getContext("2d");
      context.drawImage(image, 0, 0, canvas.width, canvas.height);
      const { data } = context.getImageData(0, 0, canvas.width, canvas.height);
      const inkAt = (glyph, glyphSize) => {
        const [, x, y, scale] = glyph.getAttribute("transform")
          .match(/^translate\((-?\d+) (-?\d+)\) scale\(([\d.]+) -[\d.]+\)$/).map(Number);
        const top = Math.max(0, Math.floor((y - glyphSize) * canvas.height / height));
        const bottom = Math.min(canvas.height, Math.ceil(y * canvas.height / height));
        const left = Math.max(0, Math.floor(x * canvas.width / width));
        const right = Math.min(canvas.width, Math.ceil((x + glyphSize) * canvas.width / width));
        for (let py = top; py < bottom; py++) {
          for (let px = left; px < right; px++) {
            if (data[4 * (py * canvas.width + px)] < 100) {
              return { scale, baseline: y, point: [
                (px + 0.5) * width / canvas.width / 64, (py + 0.5) * height / canvas.height / 64,
              ] };
            }
          }
        }
        return { scale, baseline: y, point: null };
      };
      return [...doc.querySelectorAll("g[data-footnote]")].map((region) => {
        const [marker, firstStory, ...rest] = region.querySelectorAll("use");
        return { page, number: Number(region.getAttribute("data-footnote")), glyphs: rest.length + 2,
          marker: inkAt(marker, 512), story: inkAt(firstStory, 768) };
      });
    }));
    return pages.flat();
  });
  const notes = await readNoteInk();
  assert.deepEqual(notes.map(({ page, number }) => [page, number]), [[1, 1]]);
  const [note] = notes;
  assert.ok(note.glyphs > 3 && note.marker.point && note.story.point);
  assert.deepEqual([note.marker.scale, note.story.scale], [0.25, 0.375]);
  assert.ok(note.marker.baseline < note.story.baseline);
  const noteImage = () => document.querySelector('svg[data-page="1"]').previousElementSibling.src;
  const displayedNote = await evaluate(noteImage);
  for (const { point } of [note.marker, note.story]) {
    await evaluate(([x, y]) => {
      const page = document.querySelector('svg[data-page="1"]');
      page.scrollIntoView({ block: "center" });
      const ctm = page.getScreenCTM();
      const projected = new DOMPoint(x * 64, y * 64).matrixTransform(ctm);
      if (projected.y < 180 || projected.y > innerHeight - 100) {
        scrollBy(0, projected.y - innerHeight / 2);
      }
    }, point);
    const target = await evaluate(pagePoint, note.page, ...point);
    await mouse(move(target), down, up);
    await waitFor(() => document.querySelector("#status").textContent.endsWith("no text hit") &&
      !document.querySelector(".caret, .selection"), "note ink is not a body text hit");
  }
  assert.equal(await evaluate(noteImage), displayedNote);
  console.log("Firefox footnotes: decoded marker and note ink do not create a body caret");
  await click("#footnoted");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-multiple-footnotes.docx · read-only"),
    "stacked footnote sample");
  await waitForInk();
  const stacked = await readNoteInk();
  assert.deepEqual(stacked.map(({ page, number }) => [page, number]), [[0, 1], [0, 2]]);
  assert.ok(stacked.every(({ marker, story }) => marker.point && story.point));
  assert.ok(stacked[0].story.baseline < stacked[1].story.baseline);
  console.log("Firefox stacked footnotes: both note bands paint on the first sheet in reference order");
  await click("#bordered");
  await waitFor(() => document.querySelector("#status").textContent.includes("physical-page-borders.docx · read-only"),
    "page-border sample");
  const borderSamples = new Map([[0, [[288, 520], [288, 640], [512, 432]]],
    [5, [[1184, 1140], [1184, 1312], [1400, 1072]]]]);
  assert.equal(await evaluate(() => document.querySelectorAll("#pages svg.page").length), 6);
  const sheets = [];
  for (let index = 0; index < 6; index++) {
    await showInkPage(index);
    sheets.push(await evaluate(async (index, points) => {
      const image = document.querySelector(`svg[data-page="${index}"]`).previousElementSibling;
      const page = new DOMParser()
        .parseFromString(await (await fetch(image.src)).text(), "image/svg+xml").documentElement;
      const children = [...page.children];
      const ink = children.findIndex((child) => child.localName === "g");
      const edges = children.flatMap((child, i) => {
        if (child.localName !== "line" && !(child.localName === "rect" && child.hasAttribute("x"))) return [];
        return [[i < ink ? "back" : "front", child.localName]];
      });
      if (!points.length) return { edges, pixels: [] };
      const [, , width, height] = page.getAttribute("viewBox").split(" ").map(Number);
      const canvas = document.createElement("canvas");
      canvas.width = image.naturalWidth * 8;
      canvas.height = image.naturalHeight * 8;
      const context = canvas.getContext("2d");
      context.drawImage(image, 0, 0, canvas.width, canvas.height);
      const pixels = points.map(([x, y]) => [...context.getImageData(
        Math.floor(x * canvas.width / width), Math.floor(y * canvas.height / height), 1, 1,
      ).data].slice(0, 3));
      return { edges, pixels };
    }, index, borderSamples.get(index) ?? []));
  }
  assert.deepEqual(sheets.map(({ edges }) => edges), [
    [["back", "line"], ["back", "line"], ["back", "rect"], ["back", "rect"]],
    [], [], [], [], [["front", "line"], ["front", "rect"]],
  ]);
  const expectedPixels = [
    [96, 96, 96], [255, 255, 255], [32, 48, 96],
    [0, 68, 136], [255, 255, 255], [136, 68, 34],
  ];
  const actualPixels = sheets.flatMap(({ pixels }) => pixels);
  assert.equal(actualPixels.length, expectedPixels.length);
  for (const [index, expected] of expectedPixels.entries()) {
    const actual = actualPixels[index];
    assert.ok(actual.every((channel, i) => Math.abs(channel - expected[i]) <= 20),
      `decoded border pixel ${actual} should match ${expected}`);
  }
  await showInkPage(0);
  await evaluate(() => { window.borderInk = document.querySelector('svg[data-page="0"]').previousElementSibling; });
  const borderPoint = await evaluate(pagePoint, 0, 288 / 64, 520 / 64);
  await mouse(move(borderPoint), down, up);
  await waitFor(() => document.querySelector("#status").textContent.endsWith("no text hit") &&
    !document.querySelector(".caret, .selection"), "border ink does not admit a text hit");
  assert.ok(await evaluate(() => {
    const stable = document.querySelector('svg[data-page="0"]').previousElementSibling === window.borderInk;
    delete window.borderInk;
    return stable;
  }));
  console.log("Firefox SVG page borders: section-local front/back ink, decoded dashes and gap, no text hit");
  const [romans, nested, letters] = await evaluate(async () => {
    const wasm = await import(new URL("pkg/rocx.js", location.href));
    await wasm.default();
    const bytes = async (name) => new Uint8Array(await (await fetch(new URL(name, location.href))).arrayBuffer());
    const layout = new wasm.ExperimentalLayoutSession(await bytes("font.ttf"), 768);
    try {
      const labels = [];
      for (const fixture of ["physical-roman-lists.docx", "physical-two-level-lists.docx", "physical-letter-lists.docx"]) {
        const opened = layout.openSizedSectionPages(await bytes(fixture));
        const geometry = opened.geometry();
        try {
          labels.push(Array.from({ length: geometry.pageCount }, (_, page) => geometry.pageListLabels(page))
            .flat().map((label) => label.text));
        } finally {
          geometry.free();
          opened.free();
        }
      }
      return labels;
    } finally {
      layout.free();
    }
  });
  assert.deepEqual(romans, ["IV.", "V.", "IV.", "VI.", "V."]);
  console.log("Firefox Roman lists: subtractive and ordinary labels keep independent counters");
  assert.deepEqual(nested, ["2.", "2.3.", "2.", "2.3.", "2.4.", "3.", "3.3."]);
  console.log("Firefox two-level lists: child counts restart under a new parent");
  assert.deepEqual(letters, ["Z.", "AA.", "Z.", "BB.", "AA."]);
  console.log("Firefox alphabetic lists: repeated-letter rollover keeps independent counters");
} finally {
  try {
    if (sessionId) await session("", "DELETE");
  } finally {
    await rm(scratch, { recursive: true, force: true });
  }
}
