// Run the real main module with a minimal DOM and deterministic worker delivery.
import assert from "node:assert/strict";
import { test } from "node:test";
import { setImmediate as flush } from "node:timers/promises";

function element() {
  const listeners = new Map();
  const insert = (parent, node, prepend = false) => {
    node.parent = parent;
    if (prepend) parent.children.unshift(node);
    else parent.children.push(node);
  };
  return {
    dataset: {},
    attributes: {},
    children: [],
    style: {},
    addEventListener(type, listener) { listeners.set(type, listener); },
    emit(type, event) { listeners.get(type)?.(event && { preventDefault() {}, ...event }); },
    click() { if (!this.disabled) this.emit("click"); },
    append(...nodes) { for (const node of nodes) insert(this, node); },
    prepend(node) { insert(this, node, true); },
    before(node) {
      node.parent = this.parent;
      this.parent.children.splice(this.parent.children.indexOf(this), 0, node);
    },
    remove() {
      if (this.parent) {
        this.parent.children = this.parent.children.filter((node) => node !== this);
        this.parent = undefined;
      }
    },
    replaceChildren(...nodes) {
      for (const node of this.children) node.parent = undefined;
      this.children = [];
      this.append(...nodes);
    },
    setAttribute(name, value) { this.attributes[name] = String(value); },
    hasPointerCapture() { return false; },
    setPointerCapture() {},
    getBoundingClientRect() { return { left: 5, top: 10, width: 100, height: 200 }; },
  };
}

async function setup(t, {
  renderer = "reference", pageCount = 1, onTerminate = (status) => assert.fail(status),
} = {}) {
  const controls = Object.fromEntries([
    "pages", "change", "open", "styled", "sections", "columns", "stories", "numbered", "tabled", "spanned", "tableheaders", "verticalmerge",
    "tablefragments", "colored", "linked", "pictured", "jpeg", "underlined", "footnoted", "bordered", "storyvariants", "oddsection", "directfonts",
    "editor", "replacement", "apply", "cancel", "download", "status", "diagnostic", "native-input", "editing-surface",
    "source-text", "source-paragraphs",
    "bookmarked", "bookmark-navigation", "bookmark-targets", "bookmark-status",
    "story-linked", "picture-linked", "external-links", "link-page", "show-link-actions", "link-actions", "link-actions-status",
  ].map((id) => [id, element()]));
  const root = {
    dataset: { page: "0" },
    closest() { return this; },
    getScreenCTM() { return { inverse() {} }; },
  };
  const frames = () => controls.pages.children;
  const activeRoot = () => renderer === "svg"
    ? frames()[0].children.find(({ attributes }) => "data-page" in attributes)
    : root;
  controls.pages.contains = (node) => node === activeRoot();
  const requests = [];
  const downloads = [];
  const decodes = [];
  const window = { ...element(), innerHeight: 320, scrollY: 0 };
  const worker = element();
  worker.postMessage = (message) => requests.push(message);
  worker.terminate = () => onTerminate(controls.status.textContent);
  const fakeGlobals = {
    document: {
      body: element(),
      querySelector: (selector) => controls[selector.slice(1)],
      elementFromPoint: activeRoot,
      createElementNS: (_namespace, tag) => ({
        ...element(), tag,
        get dataset() { return { page: this.attributes["data-page"] }; },
        closest() { return this; },
        getBoundingClientRect() { return { left: -10, top: 5, width: 100, height: 200 }; },
      }),
      createElement: (tag) => ({
        ...element(), tag,
        getBoundingClientRect() {
          const index = frames().indexOf(this);
          return { top: index * 216 - window.scrollY, bottom: index * 216 + 200 - window.scrollY };
        },
        click() { downloads.push(this.href); },
        decode() {
          const deferred = Promise.withResolvers();
          decodes.push({ image: this, ...deferred });
          return deferred.promise;
        },
      }),
    },
    window,
    requestAnimationFrame: (fn) => queueMicrotask(fn),
    ResizeObserver: class { observe() {} },
    Worker: class { constructor() { return worker; } },
    ResizeObserver: class { observe() {} },
    DOMPoint: class { matrixTransform() { return { x: 643, y: 640 }; } },
  };
  controls["native-input"].focus = () => { fakeGlobals.document.activeElement = controls["native-input"]; };
  controls["native-input"].blur = () => {
    fakeGlobals.document.activeElement = undefined;
    controls["native-input"].emit("blur");
  };
  for (const [key, value] of Object.entries(fakeGlobals)) globalThis[key] = value;
  t.after(() => {
    for (const key of Object.keys(fakeGlobals)) delete globalThis[key];
  });
  const blobs = [];
  t.mock.method(URL, "createObjectURL", (blob) => {
    blobs.push(blob);
    return `blob:test-${blobs.length}`;
  });
  t.mock.method(globalThis, "setTimeout", () => {});

  await import(`./main.mjs?case=${encodeURIComponent(t.name)}`);
  const reply = (data) => worker.emit("message", {
    data: data.type === "layout" ? { renderer: "reference", imageParts: new Map(), ...data } : data,
  });
  const emptyPage = {
    index: 0, lines: new Uint32Array(), glyphs: new Uint32Array(),
    glyphSizes: new Int32Array(), rows: new Int32Array(), listLabels: [], tableRows: [], glyphColors: [], linkRects: [], underlines: [],
    images: [], spec: { width: 3203, height: 4608 },
  };
  const layout = (request, docx, requestId, geometry, page = emptyPage, painter = renderer) => reply({
    type: "layout", id: request.id, revision: request.revision ?? request.id, requestId, geometry,
    pages: Array.from({ length: pageCount }, (_, index) => ({ ...emptyPage, ...page, index })),
    editable: !!docx, renderer: painter,
    source: docx ? "working-text.docx" : undefined, edition: requestId ? 1 : 0,
  });
  reply({ type: "ready", atlas: { unitsPerEm: 2048, paths: ["M0 0L1 1Z"] } });
  layout(requests.at(-1), false, undefined, undefined, emptyPage, "reference");
  controls.open.click();
  const opened = requests.at(-1);
  assert.equal(opened.docx, true);
  layout(opened, true);

  const pick = () => {
    const pointer = { button: 0, pointerId: 1, clientX: 15, clientY: 105, preventDefault() {} };
    controls.pages.emit("pointerdown", pointer);
    controls.pages.emit("pointerup", pointer);
    const point = requests.at(-1);
    assert.equal(point.type, "point");
    reply({ ...point, focus: { paragraph: 0, offset: 0 } });
    assert.equal(controls.apply.disabled, false);
  };
  return { controls, downloads, requests, blobs, reply, layout, pick, opened, emptyPage, root, frames, decodes, window };
}

const pageSvg = '<svg xmlns="http://www.w3.org/2000/svg"><rect width="100" height="100"/></svg>';

const pointerAt = { button: 0, pointerId: 1, clientX: 15, clientY: 105, preventDefault() {} };
const beforeText = (input, data) => input.emit("beforeinput", {
  inputType: "insertText", data, cancelable: true, preventDefault() {},
});

test("bookmark controls cannot navigate while switching layouts or after replacement", async (t) => {
  const { controls, reply, requests, emptyPage } = await setup(t);
  const nav = controls["bookmark-navigation"];
  const targets = controls["bookmark-targets"];
  assert.equal(nav.hidden, true);
  controls.bookmarked.click();
  const opened = requests.at(-1);
  assert.equal(opened.bookmarkLinks, true);
  reply({ type: "layout", id: opened.id, revision: 4, pages: [emptyPage],
    bookmarkTargets: [{ name: "Destination", page: 0, top: 256 }],
  });
  assert.equal(nav.hidden, false);
  assert.equal(nav.disabled, false);
  const [old] = targets.children;
  assert.equal(old.textContent, "Go to Destination");
  controls.linked.click();
  assert.equal(nav.disabled, true);
  old.emit("click");
  assert.equal(controls["bookmark-status"].textContent, "");
  const next = requests.at(-1);
  reply({ type: "layout", id: next.id, revision: 5, pages: [emptyPage] });
  assert.equal(nav.hidden, true);
  assert.deepEqual(targets.children, []);
  old.emit("click");
  assert.equal(controls["bookmark-status"].textContent, "");
});

test("external actions are requested on one sheet and require trusted, current activation", async (t) => {
  const { controls, reply, requests, emptyPage, window } = await setup(t);
  const opened = [];
  window.open = (...args) => opened.push(args);
  const panel = controls["external-links"];
  const results = controls["link-actions"];
  assert.equal(panel.hidden, true);
  controls["story-linked"].click();
  const readOnly = requests.at(-1);
  assert.equal(readOnly.hyperlinks, "story");
  reply({ type: "layout", id: readOnly.id, revision: 5, pages: [emptyPage, emptyPage],
    source: "story-linked.docx" });
  assert.equal(panel.hidden, false);
  assert.deepEqual(results.children, []);
  const input = controls["link-page"];
  input.value = "2";
  controls["show-link-actions"].click();
  const request = requests.at(-1);
  assert.deepEqual(request, { type: "link-actions", id: readOnly.id + 1, page: 1, layoutId: readOnly.id, revision: 5 });
  const actions = [
    { kind: "Header", target: "https://example.invalid/header" },
    { kind: "Footer", target: "http://example.invalid/footer" },
    { kind: "Body text", target: "javascript:alert(1)" },
    { kind: "Picture", target: "https://fake.example@real.example/" },
  ];
  reply({ ...request, page: 0, actions });
  assert.deepEqual(results.children, []);
  reply({ ...request, actions });
  assert.deepEqual(results.children.map(node => node.textContent),
    ["Header: https://example.invalid/header", "Footer: http://example.invalid/footer"]);
  const [header, footer] = results.children;
  header.emit("click", { isTrusted: false });
  assert.deepEqual(opened, []);
  footer.emit("click", { isTrusted: true });
  assert.deepEqual(opened, [["http://example.invalid/footer", "_blank", "noopener,noreferrer"]]);
  input.emit("input", {});
  reply({ ...request, actions });
  assert.deepEqual(results.children, []);
  header.emit("click", { isTrusted: true });
  assert.equal(opened.length, 1);
  controls["show-link-actions"].click();
  const old = requests.at(-1);
  controls["picture-linked"].click();
  reply({ ...old, actions });
  assert.deepEqual(results.children, []);
});

test("source reading order and clipboard follow only accepted layout and selection replies", async (t) => {
  const { controls, requests, reply, emptyPage, opened } = await setup(t);
  const input = controls["native-input"];
  const paragraphs = () => controls["source-paragraphs"].children.map((p) => p.textContent);
  const copied = [];
  const copy = () => input.emit("copy", {
    clipboardData: { setData: (...args) => copied.push(args) },
  });
  controls.open.click();
  const source = ["Ae\u0301😀B", "", "one\ntwo"];
  const opening = requests.at(-1);
  const publish = (id, revision, texts, extra) => reply({
    type: "layout", id, revision, pages: [emptyPage], editable: !!texts, sourceParagraphs: texts,
    source: texts ? "working-text.docx" : "rich.docx", ...extra,
  });
  publish(opening.id, opening.id, source);
  assert.deepEqual(paragraphs(), source);
  assert.equal(controls.pages.attributes["aria-hidden"], "true");
  assert.equal(controls["source-text"].hidden, false);

  controls.pages.emit("pointerdown", pointerAt);
  controls.pages.emit("pointerup", pointerAt);
  const hit = requests.at(-1);
  const focus = { paragraph: 0, offset: 4 };
  reply({ ...hit, revision: opened.id, focus, copyText: "old" });
  copy();
  assert.deepEqual(copied, []);
  reply({ ...hit, focus, copyText: "e\u0301😀" });
  copy();
  assert.deepEqual(copied, [["text/plain", "e\u0301😀"]]);

  input.emit("keydown", { key: "ArrowLeft", shiftKey: true });
  const navigation = requests.at(-1);
  assert.equal(navigation.type, "navigate");
  copy();
  assert.equal(copied.length, 1, "pending navigation cannot copy the old selection");
  reply({ ...navigation, type: "navigation", focus, copyText: "😀" });
  copy();
  assert.deepEqual(copied.at(-1), ["text/plain", "😀"]);
  input.emit("compositionstart");
  copy();
  assert.equal(copied.length, 2);
  input.emit("compositionend", { data: "" });
  beforeText(input, "X");
  const edit = requests.at(-1);
  copy();
  assert.equal(copied.length, 2);
  publish(opening.id, opening.id + 1, ["Ae\u0301XB", ...source.slice(1)], {
    requestId: edit.id, geometry: { focus },
  });
  assert.deepEqual(paragraphs(), ["Ae\u0301XB", "", "one\ntwo"]);
  copy();
  assert.equal(copied.length, 2, "a collapsed caret does not overwrite the clipboard");

  controls.tabled.click();
  const rich = requests.at(-1);
  publish(rich.id - 1, opening.id, source);
  assert.deepEqual(paragraphs(), ["Ae\u0301XB", "", "one\ntwo"]);
  publish(rich.id, rich.id + 1, undefined);
  assert.deepEqual(paragraphs(), []);
  assert.equal(controls["source-text"].hidden, true);
  assert.equal(controls.pages.attributes["aria-hidden"], "false");
  copy();
  assert.equal(copied.length, 2);
});

test("typing and paste share the hit/revision queue and continue after rejection", async (t) => {
  const { controls, requests, reply, layout, opened } = await setup(t);
  const input = controls["native-input"];
  controls.pages.emit("pointerdown", pointerAt);
  controls.pages.emit("pointerup", pointerAt);
  const point = requests.at(-1);
  beforeText(input, "a");
  let pastePrevented = false;
  input.emit("paste", {
    clipboardData: { getData: (type) => type === "text/plain" ? "é😀" : "<p>wrong</p>" },
    preventDefault() { pastePrevented = true; },
  });
  assert.equal(pastePrevented, true);
  assert.equal(requests.at(-1), point);
  reply({ ...point, focus: { paragraph: 0, offset: 2 } });
  const first = requests.at(-1);
  assert.deepEqual([first.type, first.text, first.revision, first.pointId], ["edit", "a", opened.id, point.id]);
  layout({ ...opened, revision: opened.id + 1 }, true, first.id, {
    focus: { paragraph: 0, offset: 3 },
  });
  const second = requests.at(-1);
  assert.deepEqual([second.type, second.text, second.revision], ["edit", "é😀", opened.id + 1]);
  beforeText(input, "c");
  reply({ ...second, type: "error", request: "edit", message: "reflow rejected" });
  const third = requests.at(-1);
  assert.deepEqual([third.type, third.text, third.revision], ["edit", "c", opened.id + 1]);
  reply({ ...third, type: "error", request: "edit", message: "reflow rejected" });
  assert.match(controls.diagnostic.textContent, /reflow rejected/);
});

test("composition commits once after an in-flight edit and drops preedit on cancel or blur", async (t) => {
  const { controls, requests, reply, layout, pick, opened } = await setup(t);
  const input = controls["native-input"];
  pick();
  beforeText(input, "a");
  const first = requests.at(-1);
  input.emit("compositionstart");
  input.value = "preedit";
  input.emit("beforeinput", { inputType: "insertCompositionText", data: "preedit", isComposing: true });
  input.emit("input", { inputType: "insertCompositionText", data: "preedit", isComposing: true });
  input.emit("keydown", { key: "ArrowLeft" });
  assert.equal(input.value, "preedit");
  assert.equal(requests.at(-1), first);
  input.emit("compositionend", { data: "o\u0301😀" });
  beforeText(input, "o\u0301😀"); // Alternate browser ordering: duplicate committed text.
  input.emit("input", { inputType: "insertFromComposition", data: "o\u0301😀" });
  assert.equal(input.value, "");
  assert.equal(requests.at(-1), first);
  layout({ ...opened, revision: opened.id + 1 }, true, first.id, { focus: { paragraph: 0, offset: 1 } });
  const commit = requests.at(-1);
  assert.deepEqual([commit.type, commit.text, commit.revision], ["edit", "o\u0301😀", opened.id + 1]);
  reply({ ...commit, type: "unchanged" });
  assert.equal(requests.at(-1), commit, "no duplicate composition command");
  input.emit("compositionstart");
  input.emit("compositionend", { data: "" });
  input.emit("compositionstart");
  input.blur();
  input.emit("compositionend", { data: "stale" });
  assert.equal(requests.at(-1), commit, "cancel and blur leave the draft alone");
  pick();
  input.emit("input", { inputType: "insertText", data: "😀" });
  assert.equal(requests.at(-1).text, "😀", "noncancelable browser input fallback");
});

test("reopening fences stale browser input and a new keystroke can repeat a commit", async (t) => {
  const { controls, requests, reply, layout, pick } = await setup(t);
  const input = controls["native-input"];
  pick();
  input.emit("compositionstart");
  input.emit("compositionend", { data: "e" });
  const commit = requests.at(-1);
  input.emit("keydown", { key: "e" });
  beforeText(input, "e");
  reply({ ...commit, type: "unchanged" });
  const typed = requests.at(-1);
  assert.notEqual(typed, commit);
  assert.equal(typed.text, "e");
  reply({ ...typed, type: "unchanged" });
  input.emit("compositionstart");
  controls.open.click();
  const reopened = requests.at(-1);
  layout(reopened, true);
  pick();
  const picked = requests.at(-1);
  input.emit("compositionend", { data: "stale" });
  input.emit("input", { inputType: "insertFromComposition", data: "stale" });
  assert.equal(requests.at(-1), picked);
});

test("SVG demo discards late ink and points across edit and reopen", async (t) => {
  const { controls, requests, reply, layout, pick, opened, frames, decodes } =
    await setup(t, { renderer: "svg", pageCount: 2 });
  const render = () => requests.filter(({ type }) => type === "render-page").slice(-2);
  const respond = (request) => reply({ ...request, type: "page-svg", svg: pageSvg });
  const paint = async (request) => {
    respond(request);
    decodes.at(-1).resolve();
    await flush();
    return decodes.at(-1).image;
  };

  const [first, late] = render();
  const firstImage = await paint(first);
  assert.equal(frames()[0].children[0], firstImage);
  pick();
  const picked = requests.at(-1);
  assert.deepEqual([picked.page, picked.x, picked.y], [0, 801, 2304]);
  assert.deepEqual(render(), [first, late], "a hit did not request page ink");
  controls.apply.click();
  const edit = requests.at(-1);
  layout({ ...opened, revision: opened.id + 1 }, true, edit.id);
  const [updated, decoding] = render();
  const editImage = await paint(updated);
  respond(late);
  reply({ ...picked, focus: { paragraph: 0, offset: 99 },
    caret: { page: 0, x: 1, top: 2, bottom: 3 } });
  await flush();
  assert.equal(decodes.length, 2, "late edit reply never started decoding");
  assert.equal(frames()[0].children[0], editImage);
  assert.equal(frames()[0].children[1].children[1].children.length, 0, "no stale caret");

  respond(decoding);
  const abandoned = decodes.at(-1);
  controls.open.click();
  const reopen = requests.at(-1);
  assert.equal(reopen.type, "layout");
  layout({ ...reopen, revision: updated.revision }, true); // Coincident revision, different opening.
  const [, reopened] = render();
  const currentImage = await paint(reopened);
  abandoned.resolve();
  respond(decoding);
  await flush();
  assert.equal(decodes.length, 4, "duplicate old opening never started decoding again");
  assert.equal(frames()[1].children[0], currentImage);
  assert.equal(frames()[1].children.filter(({ tag }) => tag === "img").length, 1);
});

test("failed SVG opening keeps installed ink and only reissues missing pages", async (t) => {
  const { controls, requests, reply, opened, frames, decodes } =
    await setup(t, { renderer: "svg", pageCount: 2 });
  const [first, missing] = requests.slice(-2);
  const respond = (request) => reply({ ...request, type: "page-svg", svg: pageSvg });
  respond(first);
  decodes[0].resolve();
  await flush();
  const installed = frames()[0].children[0];
  controls.open.click();
  const failed = requests.at(-1);
  reply({ type: "error", request: "layout", id: failed.id, message: "Could not open" });
  const retry = requests.at(-1);
  assert.equal(requests.at(-2), failed, "only one render request was retried");
  assert.deepEqual({ ...retry, id: missing.id }, missing);
  assert.notEqual(retry.id, missing.id);
  assert.equal(retry.layoutId, opened.id);
  respond(missing);
  respond(retry);
  assert.equal(decodes.length, 2);
  decodes[1].resolve();
  await flush();
  assert.equal(frames()[0].children[0], installed);
  assert.equal(frames()[1].children[0], decodes[1].image);
});

test("a current SVG painter error is visible and does not install fallback ink", async (t) => {
  const terminated = [];
  const { requests, reply, frames, decodes } = await setup(t, {
    renderer: "svg", onTerminate: (status) => terminated.push(status),
  });
  const request = requests.at(-1);
  reply({ ...request, type: "page-svg", error: "UnsupportedLayer: unsupported Images on page 0" });
  await flush();
  assert.deepEqual(terminated,
    ["Layout demo error: SVG page 1: UnsupportedLayer: unsupported Images on page 0"]);
  assert.deepEqual(decodes, []);
  assert.deepEqual(frames()[0].children.map(({ tag }) => tag), ["svg"]);
});

test("a scroll jump bounds the ink pipeline and evicts images without moving hit overlays", async (t) => {
  const { requests, reply, frames, decodes, window } = await setup(t, { renderer: "svg", pageCount: 128 });
  const renders = () => requests.filter(({ type }) => type === "render-page");
  const respond = (request) => reply({ ...request, type: "page-svg", svg: pageSvg });
  const imageAt = (page) => frames()[page].children.find(({ tag }) => tag === "img");
  const scrollTo = async (page) => {
    window.scrollY = page * 216;
    window.emit("scroll");
    await flush();
  };

  const initial = renders();
  assert.deepEqual(initial.map(({ page }) => page), [0, 1, 2, 3]);
  const overlay = frames()[0].children[0];
  respond(initial[0]);
  const abandoned = decodes[0];
  for (const page of [16, 40, 24]) {
    await scrollTo(page);
    assert.deepEqual(renders(), initial, "abandoned worker replies and decodes still occupy their slots");
  }
  for (const request of initial.slice(1)) respond(request);
  await flush();
  assert.equal(decodes.length, 1, "off-window SVG replies never started decoding");
  assert.deepEqual(renders().slice(4).map(({ page }) => page), [24, 25, 26]);
  abandoned.resolve();
  await flush();
  assert.equal(imageAt(0), undefined, "abandoned decode did not publish");
  assert.deepEqual(renders().slice(4).map(({ page }) => page), [24, 25, 26, 23]);

  const paint = async (request) => {
    const before = decodes.length;
    respond(request);
    if (decodes.length > before) decodes.at(-1).resolve();
    await flush();
  };
  for (let i = 4; i < renders().length; i++) await paint(renders()[i]);
  assert.deepEqual(renders().slice(4).map(({ page }) => page), [24, 25, 26, 23, 27, 22]);
  const settled = renders().length;
  const retained = imageAt(25);
  assert.ok(retained);
  assert.equal(frames().filter(({ children }) => children.some(({ tag }) => tag === "img")).length, 6);
  await scrollTo(25);
  assert.equal(imageAt(25), retained);
  assert.equal(imageAt(22), undefined);

  // When a tall viewport contains >8 visible pages, the same ceiling applies.
  window.innerHeight = 5000;
  window.emit("resize");
  await flush();
  for (let i = settled; i < renders().length; i++) await paint(renders()[i]);
  assert.deepEqual(frames().flatMap((_, page) => imageAt(page) ? [page] : []), [25, 26, 27, 28, 29, 30, 31, 32]);

  await scrollTo(0);
  assert.equal(imageAt(25), undefined);
  assert.equal(frames().length, 128);
  assert.equal(frames()[0].children[0], overlay, "the original hit overlay remains in place");
  const revisited = renders().findLast(({ page }) => page === 0);
  assert.notEqual(revisited.id, initial[0].id);
  respond(initial[0]);
  assert.equal(imageAt(0), undefined);
  await paint(revisited);
  assert.ok(imageAt(0));
});

test("the same outline is painted at each glyph's resolved size", async (t) => {
  const { controls, requests, layout } = await setup(t);
  controls.open.click();
  layout(requests.at(-1), true, undefined, undefined, {
    index: 0,
    lines: Uint32Array.of(0, 0, 0, 2, 600, 0, 2, 0, 0),
    glyphs: Uint32Array.of(0, 0, 0, 200, 0, 0, 200, -20, 400, 1),
    glyphSizes: Int32Array.of(512, 1024),
    rows: Int32Array.of(0, 0, 100, 0, 800, 900),
  });
  const [page] = controls.pages.children;
  const uses = page.children.flatMap(({ children }) => children.filter(({ tag }) => tag === "use"));
  assert.deepEqual(uses.map(({ attributes }) => attributes), [
    { href: "#page-0-glyph-0", transform: "translate(100 800) scale(0.25 -0.25)" },
    { href: "#page-0-glyph-0", transform: "translate(300 780) scale(0.5 -0.5)" },
  ]);
});

test("two face slots keep colliding glyph IDs and units per em separate", async (t) => {
  const { controls, requests, reply, emptyPage, layout } = await setup(t);
  controls.directfonts.click();
  const request = requests.at(-1);
  assert.equal(request.directFonts, true);
  const page = {
    ...emptyPage,
    lines: Uint32Array.of(
      0, 0, 0, 1, 600, 0, 1, 0, 0,
      1, 0, 0, 1, 600, 1, 1, 0, 0,
      1, 1, 1, 2, 600, 2, 1, 0, 0,
    ),
    rows: Int32Array.of(0, 0, 100, 500, 800, 900, 1, 0, 100, 1300, 1600, 1700, 1, 1, 100, 2100, 2400, 2500),
    glyphs: Uint32Array.of(0, 0, 0, 600, 0, 0, 0, -20, 600, 0, 0, 0, 0, 600, 1),
    glyphSizes: Int32Array.of(768, 768, 768),
  };
  reply({
    type: "layout", id: request.id, revision: 1, source: "physical-direct-faces-alt.docx",
    editable: false, alternateAtlas: { unitsPerEm: 1000, paths: ["M0 0L7 8Z"] },
    pages: [{ ...page, fontSlots: Uint8Array.of(0, 1, 1) }],
  });
  const [defs, , body] = controls.pages.children[0].children;
  assert.deepEqual(defs.children.map(({ attributes }) => attributes), [
    { id: "page-0-face-0-glyph-0", d: "M0 0L1 1Z" },
    { id: "page-0-face-1-glyph-0", d: "M0 0L7 8Z" },
  ]);
  assert.deepEqual(body.children.map(({ attributes }) => attributes), [
    { href: "#page-0-face-0-glyph-0", transform: "translate(100 800) scale(0.375 -0.375)", "data-font-slot": "0" },
    { href: "#page-0-face-1-glyph-0", transform: "translate(100 1580) scale(0.768 -0.768)", "data-font-slot": "1" },
    { href: "#page-0-face-1-glyph-0", transform: "translate(100 2400) scale(0.768 -0.768)", "data-font-slot": "1" },
  ]);
  assert.equal(controls.editor.hidden, true);

  controls.open.click();
  const legacyRequest = requests.at(-1);
  assert.equal(legacyRequest.directFonts, false);
  layout(legacyRequest, true, undefined, undefined, page);
  const [legacyDefs, , legacyBody] = controls.pages.children[0].children;
  assert.equal(legacyDefs.children.length, 1);
  assert.equal(legacyDefs.children[0].attributes.id, "page-0-glyph-0");
  assert.equal(legacyBody.children[1].attributes.transform, "translate(100 1580) scale(0.375 -0.375)");
  assert.equal(controls.editor.hidden, false);
});

test("row-local glyph colors affect only body uses, not shared paths or selection", async (t) => {
  const { controls, requests, reply, emptyPage } = await setup(t);
  controls.colored.click();
  const request = requests.at(-1);
  assert.equal(request.runColors, true);
  const line = (first, count) => [0, 0, 0, 0, 0, first, count, 0, 0];
  const glyph = (x) => [0, x, 0, 200, 0];
  const row = (baseline) => [0, 0, 100, baseline - 200, baseline, baseline + 100];
  const story = {
    lines: Uint32Array.of(...line(0, 1)), rows: Int32Array.of(...row(600)),
    glyphs: Uint32Array.of(...glyph(0)), glyphSizes: Int32Array.of(512),
  };
  reply({
    type: "layout", id: request.id, revision: 4, source: "physical-direct-run-colors.docx",
    editable: false,
    pages: [{
      ...emptyPage,
      lines: Uint32Array.of(...line(0, 1), ...line(1, 3)),
      rows: Int32Array.of(...row(800), ...row(1600)),
      glyphs: Uint32Array.of(...glyph(0), ...glyph(0), ...glyph(200), ...glyph(400)),
      glyphSizes: Int32Array.of(512, 512, 512, 512),
      glyphColors: [
        { row: 0, start: 0, end: 1, rgb: [0, 0, 0] },
        { row: 1, start: 1, end: 2, rgb: [15, 100, 200] },
      ],
      header: { partName: "word/header1.xml", inherited: false, geometry: story },
      listLabels: [{
        paragraph: 0, text: "1.", x: 50, baseline: 800,
        glyphs: [{ id: 0, x: 0, y: 0, fontSize: 512 }],
      }],
      tableRows: [{
         body_index: 1, row: 0, fragment_start: 0, fragment_end: 1, cells: [{
          rows: [{ line: 0, x: 100, baseline: 2300 }],
          lines: [{ glyphs: [{ id: 0, x: 0, y: 0, font_size: 512 }] }],
        }],
      }],
    }],
  });
  const [defs, highlight, body, header, labels, tables, cursor] = controls.pages.children[0].children;
  assert.deepEqual(defs.children.map(({ attributes }) => attributes), [
    { id: "page-0-glyph-0", d: "M0 0L1 1Z" },
  ]);
  assert.deepEqual(body.children.map(({ attributes }) => [attributes.href, attributes.fill]), [
    ["#page-0-glyph-0", "rgb(0,0,0)"], ["#page-0-glyph-0", undefined],
    ["#page-0-glyph-0", "rgb(15,100,200)"], ["#page-0-glyph-0", undefined],
  ]);
  for (const glyph of [header.children[0], labels.children[0].children[0],
    tables.children[0].children[0].children[0]]) {
    assert.equal(glyph.attributes.href, "#page-0-glyph-0");
    assert.equal(glyph.attributes.fill, undefined);
  }
  assert.equal(controls.editor.hidden, true);
  const pointer = { button: 0, pointerId: 1 };
  controls.pages.emit("pointerdown", pointer);
  controls.pages.emit("pointerup", pointer);
  const point = requests.at(-1);
  assert.deepEqual([point.type, point.layoutId, point.revision], ["point", request.id, 4]);
  reply({
    ...point, focus: { paragraph: 0, offset: 2 },
    caret: { page: 0, x: 300, top: 1400, bottom: 1700 },
    selection: [{ page: 0, left: 100, right: 300, top: 1400, bottom: 1700 }],
  });
  assert.equal(cursor.children[0].attributes.class, "caret");
  assert.equal(highlight.children[0].attributes.class, "selection");
  assert.equal(body.children[2].attributes.fill, "rgb(15,100,200)");
  assert.match(controls.status.textContent, /read-only.*scalar offset 2$/);
});

test("each table row fragment paints only its own cell placements", async (t) => {
  const { controls, requests, reply, emptyPage } = await setup(t);
  controls.tablefragments.click();
  const request = requests.at(-1);
  assert.equal(request.tableRowFragments, true);
  const cell = (x, baselines) => ({
    rows: baselines.map((baseline, line) => ({ line, x, baseline })),
    lines: baselines.map(() => ({ glyphs: [{ id: 0, x: 0, y: 0, font_size: 512 }] })),
  });
  const page = (index, start, end, cells) => ({
    ...emptyPage, index,
    tableRows: [{ body_index: 1, row: 0, fragment_start: start, fragment_end: end, cells }],
  });
  reply({
    type: "layout", id: request.id, revision: 4, source: "physical-table-row-fragments.docx",
    editable: false,
    pages: [
      page(0, 0, 2, [cell(100, [1600, 2400]), cell(800, [1600, 2400])]),
      page(1, 2, 4, [cell(100, [800, 1600]), cell(800, [])]),
    ],
  });
  const painted = controls.pages.children.map(({ children }) => {
    const table = children.find(({ children }) => children.some((node) => "data-table-row" in node.attributes));
    const [row] = table.children;
    assert.equal(table.children.length, 1);
    assert.equal(table.attributes["pointer-events"], "none");
    return [row.attributes, row.children.map(({ children }) => children.map(({ attributes }) =>
      [attributes.href, attributes.transform]))];
  });
  const row = (start, end) => ({
    "data-table-row": "0", "data-body-index": "1",
    "data-fragment-start": String(start), "data-fragment-end": String(end),
  });
  const uses = (page, x, ...baselines) => baselines.map((baseline) => [
    `#page-${page}-glyph-0`, `translate(${x} ${baseline}) scale(0.25 -0.25)`,
  ]);
  assert.deepEqual(painted, [
    [row(0, 2), [uses(0, 100, 1600, 2400), uses(0, 800, 1600, 2400)]],
    [row(2, 4), [uses(1, 100, 800, 1600), []]],
  ]);
  assert.equal(controls.editor.hidden, true);
});

test("link rectangles are inert paint beneath ordinary body selection", async (t) => {
  const { controls, requests, reply, emptyPage } = await setup(t);
  controls.linked.click();
  const request = requests.at(-1);
  assert.equal(request.hyperlinks, true);
  const rect = { page: 0, row: 0, left: 100, right: 300, top: 450, bottom: 750 };
  reply({
    type: "layout", id: request.id, revision: 4, source: "physical-direct-hyperlink.docx",
    editable: false, pages: [{ ...emptyPage, linkRects: [rect] }],
  });
  const [defs, links, highlight] = controls.pages.children[0].children;
  assert.equal(defs.tag, "defs");
  assert.equal(links.attributes["pointer-events"], "none");
  assert.deepEqual(links.children.map(({ tag, attributes }) => [tag, attributes]), [
    ["rect", { class: "link-region", x: "100", y: "450", width: "200", height: "300" }],
  ]);
  assert.equal(controls.editor.hidden, true);
  const pointer = { button: 0, pointerId: 1 };
  controls.pages.emit("pointerdown", pointer);
  controls.pages.emit("pointermove", pointer);
  controls.pages.emit("pointerup", pointer);
  const point = requests.at(-1);
  assert.deepEqual([point.type, point.layoutId, point.revision], ["point", request.id, 4]);
  reply({ ...point, focus: { paragraph: 0, offset: 8 }, selection: [rect] });
  assert.equal(highlight.children[0].attributes.class, "selection");
  assert.equal(links.children[0].attributes.class, "link-region");
  assert.match(controls.status.textContent, /read-only.*scalar offset 8$/);
});

test("SVG link markings survive ink eviction but not a different opening", async (t) => {
  const { controls, requests, reply, layout, emptyPage, frames, decodes, window } =
    await setup(t, { renderer: "svg", pageCount: 8 });
  const previous = requests.filter(({ type }) => type === "render-page");
  controls.linked.click();
  const request = requests.at(-1);
  const rect = { page: 0, row: 0, left: 100, right: 300, top: 450, bottom: 750 };
  reply({
    type: "layout", renderer: "svg", id: request.id, revision: 4, source: "physical-direct-hyperlink.docx",
    editable: false, pages: Array.from({ length: 8 }, (_, index) => ({
      ...emptyPage, index, linkRects: index === 0 ? [rect] : [],
    })),
  });
  for (const old of previous) reply({ ...old, type: "page-svg", svg: pageSvg });
  await flush();
  const [backdrop, geometry] = frames()[0].children;
  const [links] = backdrop.children;
  assert.equal(backdrop.attributes.viewBox, geometry.attributes.viewBox);
  assert.equal(backdrop.attributes["pointer-events"], "none");
  assert.equal(links.attributes["aria-hidden"], "true");
  assert.deepEqual(links.children.map(({ tag, attributes }) => [tag, attributes]), [
    ["rect", { class: "link-region", x: "100", y: "450", width: "200", height: "300" }],
  ]);
  const render = () => requests.filter(({ type, layoutId }) => type === "render-page" && layoutId === request.id);
  const [first, ...otherPages] = render();
  assert.deepEqual([first.type, first.layoutId, first.revision], ["render-page", request.id, 4]);
  reply({ ...first, type: "page-svg", svg: pageSvg });
  const decoded = decodes.at(-1);
  decoded.resolve();
  await flush();
  const settle = async (pages) => {
    for (const render of pages) {
      const before = decodes.length;
      reply({ ...render, type: "page-svg", svg: pageSvg });
      if (decodes.length > before) decodes.at(-1).resolve();
    }
    await flush();
  };
  await settle(otherPages);
  assert.deepEqual(frames()[0].children, [backdrop, decoded.image, geometry]);

  controls.pages.emit("pointerdown", pointerAt);
  controls.pages.emit("pointerup", pointerAt);
  const point = requests.at(-1);
  assert.deepEqual([point.type, point.layoutId, point.revision], ["point", request.id, 4]);
  reply({ ...point, focus: { paragraph: 0, offset: 8 }, selection: [rect] });
  assert.equal(geometry.children[0].children[0].attributes.class, "selection");
  assert.deepEqual(frames()[0].children, [backdrop, decoded.image, geometry]);

  window.scrollY = 1200;
  const beforeJump = render().length;
  window.emit("scroll");
  await flush();
  assert.deepEqual(frames()[0].children, [backdrop, geometry]);
  await settle(render().slice(beforeJump));
  window.scrollY = 0;
  window.emit("scroll");
  await flush();
  const retry = render().findLast(({ page }) => page === 0);
  assert.notEqual(retry.id, first.id);
  assert.deepEqual({ ...retry, id: first.id }, first);
  reply({ ...retry, type: "page-svg", svg: pageSvg });
  const late = decodes.at(-1);
  controls.open.click();
  layout({ ...requests.at(-1), revision: 4 }, true);
  late.resolve();
  await flush();
  assert.deepEqual(frames()[0].children.map(({ tag }) => tag), ["svg"]);
  assert.notEqual(frames()[0].children[0], geometry);
});

test("the underline sample paints copied segments without taking pointer input", async (t) => {
  const { controls, requests, reply, emptyPage } = await setup(t);
  controls.underlined.click();
  const request = requests.at(-1);
  assert.equal(request.runUnderlines, true);
  reply({
    type: "layout", id: request.id, revision: 4, source: "physical-direct-underlines.docx", editable: false,
    pages: [{ ...emptyPage, underlines: [{ left: 100, right: 300, top: 450, thickness: 24, rgb: [37, 60, 153] }] }],
  });
  const [, , ink] = controls.pages.children[0].children;
  assert.deepEqual(ink.children[0].attributes, {
    "data-underline": "", "pointer-events": "none", x: "100", y: "450", width: "200", height: "24",
    fill: "rgb(37,60,153)",
  });
});

test("page borders paint below and above body ink without taking pointer input", async (t) => {
  const { controls, requests, reply, emptyPage } = await setup(t);
  controls.bordered.click();
  const request = requests.at(-1);
  assert.equal(request.pageBorders, true);
  reply({
    type: "layout", id: request.id, revision: 4, source: "physical-page-borders.docx", editable: false,
    pages: [{ ...emptyPage, borders: [
      { side: "left", style: "dashed", behind: true, rgb: [96, 96, 96], left: 256, right: 320, top: 384, bottom: 6016 },
      { side: "top", style: "single", behind: false, rgb: [32, 48, 96], left: 256, right: 11264, top: 384, bottom: 480 },
    ] }],
  });
  const [, back, , , front, cursor] = controls.pages.children[0].children;
  assert.ok(cursor);
  assert.equal(back.attributes["data-page-borders"], "back");
  assert.equal(front.attributes["data-page-borders"], "front");
  assert.equal(back.attributes["pointer-events"], "none");
  assert.equal(front.attributes["pointer-events"], "none");
  assert.deepEqual(back.children[0].attributes, {
    "data-page-border": "left", x1: "288", x2: "288", y1: "384", y2: "6016",
    stroke: "rgb(96,96,96)", "stroke-width": "64", "stroke-linecap": "butt", "stroke-dasharray": "192 128",
  });
  assert.deepEqual(front.children[0].attributes, {
    "data-page-border": "top", x: "256", y: "384", width: "11008", height: "96", fill: "rgb(32,48,96)",
  });
});

test("footnote note and marker outlines paint without taking pointer input", async (t) => {
  const { controls, requests, reply, emptyPage } = await setup(t);
  controls.footnoted.click();
  const request = requests.at(-1);
  assert.equal(request.footnotes, true);
  const line = { glyphs: [{ id: 0, x: 10, y: 0, font_size: 512 }] };
  reply({
    type: "layout", id: request.id, revision: 4, source: "physical-direct-footnote-long.docx", editable: false,
    pages: [{
      ...emptyPage,
      footnotes: [{
        source_id: "1",
        marker: [line],
        marker_x: 100,
        marker_baseline: 300,
        story: { rows: [{ paragraph: 0, line: 0, x: 200, baseline: 650 }], layout: { paragraphs: [[line]] } },
      }],
    }],
  });
  const page = controls.pages.children[0];
  const note = page.children.find((node) => node.attributes["data-footnote"] === "1");
  assert.equal(note.attributes["pointer-events"], "none");
  assert.equal(note.children.length, 2);
});

test("an image-only sheet paints internal bytes at the placement without a text hit", async (t) => {
  const { controls, requests, reply, emptyPage } = await setup(t);
  controls.pictured.click();
  const request = requests.at(-1);
  assert.equal(request.inlinePng, true);
  const part = "word/media/image1.png";
  const png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQI12NgYGD4DwABBAEAgLvRWwAAAABJRU5ErkJggg==";
  reply({
    type: "layout", id: request.id, revision: 4, source: "physical-inline-png.docx", editable: false,
    imageParts: new Map([[part, { mimeType: "image/png", bytes: Buffer.from(png, "base64") }]]),
    pages: [{
      ...emptyPage,
      images: [{ body_index: 1, part_name: part, mime_type: "image/png", x: 64, top: 128, width: 2560, height: 2176 }],
    }],
  });
  const [page] = controls.pages.children;
  const [image] = page.children.filter(({ tag }) => tag === "image");
  assert.deepEqual(image.attributes, {
    "data-body-index": "1", "pointer-events": "none", x: "64", y: "128",
    width: "2560", height: "2176", href: `data:image/png;base64,${png}`, preserveAspectRatio: "none",
  });
  assert.equal(controls.editor.hidden, true);
  const pointer = { button: 0, pointerId: 1 };
  controls.pages.emit("pointerdown", pointer);
  controls.pages.emit("pointerup", pointer);
  const point = requests.at(-1);
  assert.deepEqual([point.type, point.layoutId, point.revision, point.page], ["point", request.id, 4, 0]);
  reply({ ...point, selection: [] });
  assert.match(controls.status.textContent, /read-only.*no text hit$/);
  assert.ok(page.children.filter(({ tag }) => tag === "g").every(({ children }) => !children.length));
});

test("image paint uses the worker MIME rather than the package part suffix", async (t) => {
  const { controls, requests, reply, emptyPage } = await setup(t);
  controls.jpeg.click();
  const request = requests.at(-1);
  assert.equal(request.inlineJpeg, true);
  const part = "word/media/selected.png";
  const bytes = Buffer.of(0xff, 0xd8, 0xff, 0xd9);
  reply({
    type: "layout", id: request.id, revision: 1, source: "physical-inline-jpeg.docx", editable: false,
    imageParts: new Map([[part, { mimeType: "image/jpeg", bytes }]]),
    pages: [{
      ...emptyPage,
      images: [{ body_index: 1, part_name: part, mime_type: "image/jpeg", x: 64, top: 128, width: 2560, height: 2176 }],
    }],
  });
  const [page] = controls.pages.children;
  const image = page.children.find(({ tag }) => tag === "image");
  assert.equal(image.attributes.href, `data:image/jpeg;base64,${bytes.toString("base64")}`);
});

test("cropped picture uses an inert viewport without changing its paint payload", async (t) => {
  const { controls, requests, reply, emptyPage } = await setup(t);
  controls.pictured.click();
  const request = requests.at(-1);
  const part = "word/media/image1.png";
  const bytes = Buffer.of(137, 80, 78, 71);
  reply({
    type: "layout", id: request.id, revision: 1, source: "physical-inline-crop.docx", editable: false,
    imageParts: new Map([[part, { mimeType: "image/png", bytes }]]),
    pages: [{
      ...emptyPage,
      images: [{ body_index: 1, part_name: part, mime_type: "image/png", x: 64, top: 128,
        width: 2560, height: 2176, crop: [50000, 50000, 0, 0] }],
    }],
  });
  const [page] = controls.pages.children;
  const viewport = page.children.find(({ tag }) => tag === "svg");
  assert.deepEqual(viewport.attributes, {
    "data-body-index": "1", "pointer-events": "none", overflow: "hidden",
    x: "64", y: "128", width: "2560", height: "2176",
    preserveAspectRatio: "none", viewBox: "50000 50000 50000 50000",
  });
  const [image] = viewport.children;
  assert.equal(image.tag, "image");
  assert.equal(image.attributes.href, `data:image/png;base64,${bytes.toString("base64")}`);
});

test("margin stories share outlines with body ink without sharing selection layers", async (t) => {
  const { controls, requests, reply, emptyPage } = await setup(t);
  controls.stories.click();
  const request = requests.at(-1);
  assert.equal(request.pageStories, true);
  const ink = (baseline, size) => ({
    lines: Uint32Array.of(0, 0, 0, 1, 600, 0, 1, 0, 0),
    glyphs: Uint32Array.of(0, 0, 0, 200, 0),
    glyphSizes: Int32Array.of(size),
    rows: Int32Array.of(0, 0, 100, 0, baseline, 900),
  });
  reply({
    type: "layout", id: request.id, revision: 1, source: "physical-default-page-stories.docx",
    editable: false,
    pages: [{
      ...emptyPage, ...ink(1600, 768),
      header: {
        partName: "word/header1.xml", inherited: false, geometry: ink(800, 512),
        glyphColors: [{ row: 0, start: 0, end: 1, rgb: [192, 32, 48] }],
      },
      footer: { partName: "word/footer1.xml", inherited: false, geometry: ink(4000, 1024) },
    }],
    geometry: {
      selection: [{ page: 0, left: 100, right: 300, top: 800, bottom: 1700 }],
      caret: { page: 0, x: 100, top: 800, bottom: 1700 },
    },
  });
  const [defs, highlight, body, header, footer, cursor] = controls.pages.children[0].children;
  assert.equal(defs.children.length, 1);
  assert.equal(defs.children[0].attributes.id, "page-0-glyph-0");
  assert.deepEqual([body, header, footer].map((layer) => layer.children.map(({ attributes }) => attributes)), [
    [{ href: "#page-0-glyph-0", transform: "translate(100 1600) scale(0.375 -0.375)" }],
    [{ href: "#page-0-glyph-0", transform: "translate(100 800) scale(0.25 -0.25)", fill: "rgb(192,32,48)" }],
    [{ href: "#page-0-glyph-0", transform: "translate(100 4000) scale(0.5 -0.5)" }],
  ]);
  assert.deepEqual([header, footer].map(({ attributes }) => attributes["data-story"]), ["header", "footer"]);
  assert.equal(highlight.children[0].attributes.class, "selection");
  assert.equal(cursor.children[0].attributes.class, "caret");
  assert.equal(controls.editor.hidden, true);
});

test("copied list labels share outlines without adding selectable text", async (t) => {
  const { controls, requests, reply, emptyPage } = await setup(t);
  controls.numbered.click();
  const request = requests.at(-1);
  assert.equal(request.decimalLists, true);
  reply({
    type: "layout", id: request.id, revision: 5, source: "physical-decimal-lists.docx",
    editable: false,
    pages: [{
      ...emptyPage,
      lines: Uint32Array.of(0, 0, 0, 1, 200, 0, 1, 0, 0),
      glyphs: Uint32Array.of(0, 0, 0, 200, 0),
      glyphSizes: Int32Array.of(1024),
      rows: Int32Array.of(0, 0, 1000, 600, 800, 900),
      listLabels: [{
        paragraph: 0, text: "1.", x: 650, baseline: 800,
        glyphs: [{ id: 0, x: -7, y: -11, advance: 100, cluster: 0, fontSize: 512 }],
      }],
    }, { ...emptyPage, index: 1 }],
    geometry: {
      focus: { paragraph: 0, offset: 1 },
      caret: { page: 0, x: 1200, top: 600, bottom: 900 },
      selection: [{ page: 0, left: 1000, right: 1200, top: 600, bottom: 900 }],
    },
  });
  const [first, second] = controls.pages.children;
  const [defs, highlight, body, labelInk, cursor] = first.children;
  const [label] = labelInk.children;
  assert.deepEqual(label.attributes, { "data-list-label": "1.", "data-paragraph": "0" });
  assert.equal(labelInk.attributes["pointer-events"], "none");
  assert.equal(defs.children.length, 1);
  assert.equal(body.children[0].attributes.href, "#page-0-glyph-0");
  assert.deepEqual(label.children.map(({ attributes }) => attributes), [
    { href: "#page-0-glyph-0", transform: "translate(643 789) scale(0.25 -0.25)" },
  ]);
  assert.equal(second.children.length, 4, "empty list-label arrays add no layer");
  assert.equal(controls.editor.hidden, true);
  assert.ok(["apply", "cancel", "download"].every((id) => controls[id].disabled));
  assert.equal(cursor.children.length, 1);
  assert.equal(highlight.children.length, 1);

  const pointer = { button: 0, pointerId: 1 };
  controls.pages.emit("pointerdown", pointer);
  assert.deepEqual(requests.at(-1), {
    type: "point", id: 1, layoutId: request.id, revision: 5, begin: true,
    page: 0, x: 643, y: 640,
  });
  controls.pages.emit("pointerup", pointer);
  reply({ ...requests.at(-1), selection: [] });
  assert.equal(cursor.children.length, 0);
  assert.equal(highlight.children.length, 0);
  assert.match(controls.status.textContent, /^physical-decimal-lists\.docx · read-only.*no text hit$/);
});

test("fixed-grid cells paint page-local outlines on a sheet without body rows", async (t) => {
  const { controls, requests, reply, emptyPage, root } = await setup(t);
  controls.tabled.click();
  const request = requests.at(-1);
  assert.equal(request.fixedGridTables, true);
  const glyph = (x, y, font_size) => ({ id: 0, x, y, advance: 100, cluster: 0, font_size });
  reply({
    type: "layout", id: request.id, revision: 7, source: "physical-fixed-grid-table.docx",
    editable: false,
    pages: [emptyPage, {
      ...emptyPage, index: 1, tableRows: [{
        body_index: 1, row: 0, fragment_start: 0, fragment_end: 1,
        x: 500, top: 500, bottom: 1900,
        cells: [{
          x: 500, width: 1000,
          rows: [{ line: 1, x: 618, baseline: 800 }, { line: 0, x: 620, baseline: 1600 }],
          lines: [{ glyphs: [glyph(50, 0, 1024)] }, { glyphs: [glyph(-7, -11, 512)] }],
        }, {
          x: 1500, width: 1000,
          rows: [{ line: 0, x: 1618, baseline: 800 }],
          lines: [{ glyphs: [glyph(0, 0, 768)] }],
        }],
      }],
    }],
  });
  const [first, second] = controls.pages.children;
  assert.equal(first.children.length, 4, "an empty table array adds no layer");
  assert.equal(second.attributes["data-page"], "1");
  const [defs, highlight, body, tableInk, cursor] = second.children;
  assert.equal(defs.children.length, 1, "all cells reuse the same page-local outline");
  assert.equal(body.children.length, 0, "cell glyphs do not create body ink");
  assert.equal(tableInk.attributes["pointer-events"], "none");
  const [row] = tableInk.children;
  assert.deepEqual(row.attributes, {
    "data-table-row": "0", "data-body-index": "1", "data-fragment-start": "0", "data-fragment-end": "1",
  });
  assert.deepEqual(row.children.map((cell) => cell.attributes["data-table-cell"]), ["0", "1"]);
  assert.deepEqual(row.children.flatMap((cell) => cell.children.map(({ attributes }) => attributes)), [
    { href: "#page-1-glyph-0", transform: "translate(611 789) scale(0.25 -0.25)" },
    { href: "#page-1-glyph-0", transform: "translate(670 1600) scale(0.5 -0.5)" },
    { href: "#page-1-glyph-0", transform: "translate(1618 800) scale(0.375 -0.375)" },
  ]);
  assert.equal(controls.editor.hidden, true);

  root.dataset.page = "1";
  const pointer = { button: 0, pointerId: 1 };
  controls.pages.emit("pointerdown", pointer);
  controls.pages.emit("pointerup", pointer);
  const point = requests.at(-1);
  assert.deepEqual([point.type, point.layoutId, point.revision, point.page], ["point", request.id, 7, 1]);
  reply({ ...point, selection: [] });
  assert.equal(highlight.children.length, 0);
  assert.equal(cursor.children.length, 0);
  assert.match(controls.status.textContent, /^physical-fixed-grid-table\.docx · read-only.*no text hit$/);
});

test("a failed reset paints the latest worker commit skipped during fast switching", async (t) => {
  const { controls, requests, reply, layout, opened } = await setup(t);
  controls.change.click();
  const fixed = requests.at(-1);
  controls.open.click();
  const committed = requests.at(-1);
  controls.open.click();
  const newest = requests.at(-1);
  layout(fixed);
  layout(committed, true);
  assert.equal(controls.pages.dataset.revision, opened.id, "do not paint while newest is pending");
  reply({
    type: "error", id: newest.id, request: "layout", source: "working-text.docx", message: "load failed",
  });
  assert.match(controls.diagnostic.textContent, /working-text\.docx.*load failed/);
  assert.equal(controls.pages.dataset.revision, committed.id);
  controls.download.click();
  assert.deepEqual(requests.at(-1), {
    type: "download", id: newest.id + 1, layoutId: committed.id, revision: committed.id,
  });
});

test("a failed reset without a new commit keeps the current DOCX and caret", async (t) => {
  const { controls, requests, reply, pick, opened } = await setup(t);
  pick();
  controls.open.click();
  const failed = requests.at(-1);
  reply({ type: "error", id: failed.id, request: "layout", message: "load failed" });
  assert.equal(controls.pages.dataset.revision, opened.id);
  controls.apply.click();
  assert.equal(requests.at(-1).type, "edit");
  assert.equal(requests.at(-1).revision, opened.id);
});

test("a skipped sectioned layout recovered after a failed switch stays read-only and selectable", async (t) => {
  const { controls, requests, reply, opened, emptyPage, root } = await setup(t);
  controls.sections.click();
  const sectioned = requests.at(-1);
  assert.equal(sectioned.sectioned, true);
  controls.styled.click();
  const newest = requests.at(-1);
  reply({
    type: "layout", id: sectioned.id, revision: 1, source: "physical-next-page-sections.docx",
    editable: false, pages: [emptyPage, { ...emptyPage, index: 1, spec: { width: 7936, height: 7040 } }],
  });
  assert.equal(controls.pages.dataset.revision, opened.id);
  reply({
    type: "error", id: newest.id, request: "layout", source: "physical-font-sizes.docx",
    message: "load failed",
  });
  assert.match(controls.diagnostic.textContent, /^physical-font-sizes\.docx/);
  assert.match(controls.status.textContent, /^physical-next-page-sections\.docx · read-only/);
  assert.deepEqual(controls.pages.children.map((page) => page.attributes.viewBox), [
    "0 0 3203 4608", "0 0 7936 7040",
  ]);

  root.dataset.page = "1";
  const pointer = { button: 0, pointerId: 1 };
  controls.pages.emit("pointerdown", pointer);
  controls.pages.emit("pointerup", pointer);
  const point = requests.at(-1);
  assert.deepEqual([point.type, point.page, point.layoutId, point.revision], ["point", 1, sectioned.id, 1]);
  reply({
    ...point, focus: { paragraph: 2, offset: 1 },
    caret: { page: 1, x: 640, top: 600, bottom: 1400 },
    selection: [{ page: 1, left: 600, right: 640, top: 600, bottom: 1400 }],
  });
  const [, second] = controls.pages.children;
  assert.equal(second.children[1].children[0].attributes.class, "selection");
  assert.equal(second.children[3].children[0].attributes.class, "caret");
  assert.match(controls.status.textContent, /paragraph 3 · scalar offset 1$/);
  assert.equal(controls.editor.hidden, true);
  assert.ok(["apply", "cancel", "download"].every((id) => controls[id].disabled));
});

test("no-op and rejected edits keep the revision and selection for retry", async (t) => {
  const { controls, requests, reply, layout, pick, opened } = await setup(t);
  pick();
  controls.apply.click();
  const noop = requests.at(-1);
  reply({ ...noop, type: "unchanged", revision: noop.revision + 1 });
  assert.equal(controls.apply.disabled, true);
  reply({ ...noop, type: "unchanged" });
  assert.equal(controls.apply.disabled, false);
  assert.equal(controls.pages.dataset.revision, opened.id);

  controls.replacement.value = "invalid";
  controls.apply.click();
  const rejected = requests.at(-1);
  reply({ ...rejected, type: "error", request: "edit", message: "unsupported text" });
  assert.match(controls.diagnostic.textContent, /unsupported text/);
  assert.equal(controls.apply.disabled, false);
  assert.equal(controls.pages.dataset.revision, opened.id);

  controls.replacement.value = "A";
  controls.apply.click();
  const accepted = requests.at(-1);
  assert.equal(accepted.revision, noop.revision);
  assert.equal(accepted.pointId, noop.pointId);
  const geometry = { focus: { paragraph: 0, offset: 1 } };
  layout(opened, true, accepted.id, geometry);
  assert.equal(controls.apply.disabled, true, "same-revision mutation reply cannot repaint");
  layout({ ...opened, revision: opened.id + 1 }, true, accepted.id, geometry);
  assert.equal(controls.apply.disabled, false, "new draft caret can be edited without another hit");
  assert.match(controls.status.textContent, /scalar offset 1$/);

  controls.cancel.click();
  const cancel = requests.at(-1);
  assert.equal(cancel.type, "cancel");
  assert.equal(cancel.revision, opened.id + 1);
  layout({ ...opened, revision: opened.id + 2 }, true, cancel.id);
  assert.equal(controls.apply.disabled, true, "cancel clears the caret");
});

for (const afterEditReply of [false, true]) {
  const phase = afterEditReply ? "after the new revision paints" : "while the edit is pending";
  test(`download honors its original revision ${phase}`, async (t) => {
    const { controls, requests, downloads, blobs, reply, layout, pick, opened } = await setup(t);
    pick();
    controls.download.click();
    const requested = requests.at(-1);
    assert.equal(requested.type, "download");
    controls.replacement.value = "A";
    controls.apply.click();
    const edit = requests.at(-1);
    assert.equal(edit.type, "edit");
    const finishEdit = () => layout({ id: opened.id, revision: opened.id + 1 }, true, edit.id);
    if (afterEditReply) finishEdit();

    controls.download.click();
    assert.equal(requests.at(-1), edit, "do not send a second in-flight download");
    const bytes = Uint8Array.of(7, 11, 42);
    reply({ ...requested, revision: requested.revision + 1, bytes });
    reply({ ...requested, layoutId: requested.layoutId + 1, bytes });
    assert.deepEqual(downloads, [], "wrong-revision and wrong-layout replies cannot download");
    reply({ ...requested, bytes });
    reply({ ...requested, bytes });
    assert.deepEqual(downloads, ["blob:test-1"], "the matching response downloads exactly once");
    assert.deepEqual(new Uint8Array(await blobs[0].arrayBuffer()), bytes);
    if (!afterEditReply) finishEdit();
    assert.equal(controls.download.disabled, false);
  });
}
