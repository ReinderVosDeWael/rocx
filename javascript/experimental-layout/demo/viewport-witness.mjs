// Standalone headless Firefox #66 diagnostic; no npm dependencies.
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { readFile } from "node:fs/promises";
import { setTimeout as delay } from "node:timers/promises";
import { promisify } from "node:util";

const [url, driver = "http://127.0.0.1:4444"] = process.argv.slice(2);
if (!url) throw new Error("usage: node viewport-witness.mjs STAGED_DEMO_URL [WEBDRIVER_URL]");
const forceCollection = process.env.ROCX_VIEWPORT_FORCE_COLLECTION === "1";
if (forceCollection && new URL(driver).hostname !== "127.0.0.1") {
  throw new Error("forced collection requires a disposable loopback GeckoDriver");
}

let sessionId;
async function command(path, method = "GET", body) {
  const response = await fetch(`${driver}${path}`, {
    method,
    headers: { "Content-Type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: AbortSignal.timeout(20_000),
  });
  const { value } = await response.json();
  if (!response.ok) throw new Error(`${path}: ${value.message}`);
  return value;
}
const session = (path, method, body) => command(`/session/${sessionId}${path}`, method, body);
const evaluate = (fn, ...args) => session("/execute/sync", "POST", {
  script: `const w = window.viewportProbe; return (${fn})(...arguments);`, args,
});
const asyncScript = (script, ...args) => session("/execute/async", "POST", { script, args });

async function minimizeFirefoxMemory() {
  await session("/moz/context", "POST", { context: "chrome" });
  try {
    const error = await asyncScript(`
      const [done] = arguments;
      try {
        const manager = Components.classes["@mozilla.org/memory-reporter-manager;1"]
          .getService(Components.interfaces.nsIMemoryReporterManager);
        manager.minimizeMemoryUsage(() => done(null));
      } catch (error) {
        done(String(error));
      }
    `);
    assert.equal(error, null, "Firefox memory minimization completed");
  } finally {
    await session("/moz/context", "POST", { context: "content" });
  }
}

async function waitFor(fn, label, ...args) {
  const deadline = performance.now() + 10_000;
  do {
    const value = await evaluate(fn, ...args);
    if (value) return value;
    await delay(30);
  } while (performance.now() < deadline);
  assert.fail(`Timed out waiting for ${label}: ${await evaluate(() =>
    document.querySelector("#status")?.textContent + " / " + JSON.stringify(w?.state()))}`);
}
const settle = () => waitFor(() => {
  const { pending, decoding } = w.state();
  return !pending && !decoding;
}, "worker and decode boundary counters to drain");
const source = () => evaluate(() =>
  [...document.querySelectorAll("#source-text:not([hidden]) #source-paragraphs > p")].map((p) => p.textContent));
const original = ["Ae\u0301😀" + " small words".repeat(12) + "B", "Keep", "", "two runs", "one\ntwo",
  ...Array.from({ length: 96 }, (_, i) => `Page witness ${String(i + 1).padStart(3, "0")}: small words across lines.`)];
const actions = (type, actions) => session("/actions", "POST", {
  actions: [{ type, id: type, ...(type === "pointer" && { parameters: { pointerType: "mouse" } }), actions }],
});
const move = (point) => ({ type: "pointerMove", origin: "viewport", duration: 80, ...point });
const down = { type: "pointerDown", button: 0 };
const up = { type: "pointerUp", button: 0 };
const keyDown = (value) => ({ type: "keyDown", value });
const keyUp = (value) => ({ type: "keyUp", value });

async function hit(page, x) {
  return waitFor((page, x) => {
    if (!w.ink(page)) return null;
    const overlay = w.overlay(page);
    const r = overlay.getBoundingClientRect();
    const { width, height } = overlay.viewBox.baseVal;
    return { x: Math.round(r.left + x * 64 / width * r.width), y: Math.round(r.top + 12 * 64 / height * r.height) };
  }, `decoded pointer target on page ${page}`, page, x);
}

const readMeasurement = () => waitFor(() => w.measurement, "visible decoded image in an animation callback");
const svgDigest = (page) => asyncScript(`
  const [page, done] = arguments;
  const src = window.viewportProbe.ink(page).getAttribute("src");
  const raw = decodeURIComponent(src.slice(src.indexOf(",") + 1));
  crypto.subtle.digest("SHA-256", new TextEncoder().encode(raw)).then((buf) =>
    done(Array.from(new Uint8Array(buf))), (err) => done(String(err)));
`, page);

async function scroll(page, zoom) {
  await evaluate((page, zoom) => w.measure(page, () => {
    if (zoom !== null) document.querySelector("#pages").style.zoom = zoom;
    w.overlay(page).scrollIntoView({ block: "start" });
  }), page, zoom ?? null);
  const result = await readMeasurement();
  await settle();
  return result;
}

// ps RSS is an OS process-tree proxy, not a document- or JS-heap measurement.
// No subprocess persists between samples and the browser PID is reported by GeckoDriver.
const exec = promisify(execFile);
async function browserProcesses(pid) {
  const { stdout } = await exec("ps", ["-eo", "pid=,ppid=,rss="], { timeout: 1000 });
  const rows = stdout.trim().split("\n").map((r) => r.trim().split(/\s+/).map(Number));
  if (!rows.some(([p]) => p === pid)) throw new Error("Firefox PID not visible to ps");
  const ids = new Set([pid]);
  let previous;
  do {
    previous = ids.size;
    for (const [p, parent] of rows) if (ids.has(parent)) ids.add(p);
  } while (ids.size > previous);
  return rows.filter(([p]) => ids.has(p));
}

// One Linux process-tree checkpoint. PSS apportions shared mappings but
// still includes Firefox's own non-document work. If any process disappears
// or cannot be inspected, don't present an incomplete sum as a measurement.
async function memoryCheckpoint(pid) {
  const rows = await browserProcesses(pid);
  const ps = await Promise.allSettled(rows.map(async ([p]) => {
    const maps = await readFile(`/proc/${p}/smaps_rollup`, "utf8");
    const m = maps.match(/^Pss:\s+(\d+) kB$/m);
    if (!m) throw new Error("missing Pss in smaps_rollup");
    return Number(m[1]);
  }));
  const unavailable = ps.filter((p) => p.status === "rejected");
  return {
    processes: rows.length,
    summedRssKiB: rows.reduce((sum, [, , rss]) => sum + rss, 0),
    proportionalSetSizeKiB: unavailable.length ? null : ps.reduce((sum, p) => sum + p.value, 0),
    unavailable: unavailable.map(({ reason }) => reason.code ?? reason.message),
  };
}

function memorySampler(pid) {
  let stage = "blank";
  let inProgress;
  let failures = 0;
  const phases = {};
  async function sample() {
    const phase = stage;
    try {
      const rows = await browserProcesses(pid);
      const rss = rows.reduce((sum, [, , kib]) => sum + kib, 0);
      const result = phases[phase] ??= { samples: 0, peakSumRssKiB: 0, maxProcesses: 0 };
      result.samples++;
      result.peakSumRssKiB = Math.max(result.peakSumRssKiB, rss);
      result.maxProcesses = Math.max(result.maxProcesses, rows.length);
    } catch {
      failures++;
    }
  }
  return {
    start() {
      const tick = () => {
        inProgress ??= sample().finally(() => { inProgress = undefined; });
      };
      tick();
      this.timer = setInterval(tick, 100);
    },
    phase(name) { stage = name; },
    async stop() {
      clearInterval(this.timer);
      await inProgress;
      return { intervalMs: 100, failures, phases };
    },
  };
}

let memory;
try {
  const options = { args: ["-headless"], prefs: { "dom.events.testing.asyncClipboard": true } };
  if (process.env.FIREFOX_BIN) options.binary = process.env.FIREFOX_BIN;
  const opened = await command("/session", "POST", {
    capabilities: { alwaysMatch: { browserName: "firefox", "moz:firefoxOptions": options } },
  });
  ({ sessionId } = opened);
  await session("/window/rect", "POST", { width: 900, height: 1000 });
  const pid = opened.capabilities["moz:processID"];
  memory = memorySampler(pid);
  memory.start();
  await delay(400);
  memory.phase("smallStartup");
  await session("/url", "POST", { url: new URL("viewport-witness.html", url).href });
  await waitFor(() => !document.querySelector("#open").disabled && w.ink(0), "settled fixed sample");
  await settle();
  const shortCount = async () => {
    await evaluate(() => document.querySelector("#styled").click());
    await waitFor(() => document.querySelector("#status").textContent.startsWith("physical-font-sizes.docx · original"),
      "small DOCX is committed");
    await scroll(0);
    return evaluate(() => document.querySelectorAll("#pages svg[data-page]").length);
  };
  const shortPages = await shortCount();
  const shortSource = await source();
  assert.ok(shortSource.length > 0 && shortSource.length < original.length);
  const settledBrowserMemory = { smallBefore: await memoryCheckpoint(pid) };
  memory.phase("longOpen");
  const viewport = await evaluate(() => ({ width: innerWidth, height: innerHeight, dpr: devicePixelRatio }));
  await evaluate(() => {
    w.beginLongDocument();
    w.measure(0, () => document.querySelector("#open").click(), { replace: true });
  });
  const first = await readMeasurement();
  await settle();
  const pageCount = await evaluate(() => document.querySelectorAll("#pages svg[data-page]").length);
  assert.ok(pageCount >= 64 && pageCount <= 256, `unexpected fixture page count ${pageCount}`);
  assert.ok(shortPages < pageCount);
  settledBrowserMemory.longOpen = await memoryCheckpoint(pid);
  assert.deepEqual(await source(), original);
  assert.ok(await evaluate(() => document.querySelector("#pages").getAttribute("aria-hidden") === "true"));

  memory.phase("scrollZoomAndCopy");
  await scroll(0);
  const from = await hit(0, 38);
  const to = await hit(1, 20);
  await actions("pointer", [move(to), down, up]);
  const end = await waitFor(() => {
    if (!w.overlay(1).querySelector(".caret")) return null;
    const match = document.querySelector("#status").textContent.match(/paragraph 1 · scalar offset (\d+)$/);
    return match && Number(match[1]);
  }, "point on page 2 maps to paragraph 1 source");
  assert.ok(end > 4);
  await actions("pointer", [move(from), down, move(to), up]);
  await waitFor((end) => [0, 1].every((p) => w.overlay(p).querySelector(".selection")) &&
    document.querySelector("#status").textContent.endsWith(`scalar offset ${end}`), "selection across two pages", end);
  await actions("key", [keyDown("\uE009"), keyDown("c"), keyUp("c"), keyUp("\uE009")]);
  const clipboard = await asyncScript(
    "const done = arguments[0]; navigator.clipboard.readText().then(done, (err) => done(String(err)));",
  );
  assert.equal(clipboard, Array.from(original[0]).slice(4, end).join(""));

  await actions("pointer", [move(from), down, up]);
  await waitFor(() => document.activeElement.id === "native-input" &&
    document.querySelector("#status").textContent.endsWith("scalar offset 4"), "focused caret after emoji");
  // Keep overlay/caret references, but not a strong reference to evicted ink.
  await evaluate(() => {
    const o = w.overlay(0);
    w.anchor = { o, caret: o.querySelector(".caret"), input: document.activeElement, ink: new WeakRef(w.ink(0)) };
  });
  const mid = Math.floor(pageCount / 2);
  const far = pageCount - 4;
  const coldJump = await scroll(mid);
  assert.notEqual(coldJump.id, first.id);
  assert.equal(coldJump.reusedMount, false);
  const coldSvg = await svgDigest(mid);
  assert.equal(coldSvg.length, 32);
  assert.ok(await evaluate(() => {
    const { o, caret, input } = w.anchor;
    return !w.ink(0) && w.overlay(0) === o && o.querySelector(".caret") === caret &&
      document.activeElement === input;
  }), "eviction preserves the active caret and its overlay");
  assert.deepEqual(await source(), original);

  const zoomIn = await scroll(mid, 2);
  const zoomOut = await scroll(mid, 1);
  assert.equal(zoomIn.width, 2 * coldJump.width);
  assert.equal(zoomOut.width, coldJump.width);
  assert.ok(zoomIn.reusedMount && zoomOut.reusedMount, "zoom kept the already mounted SVG");
  const farJump = await scroll(far);
  const evictedRevisit = await scroll(mid);
  assert.equal(evictedRevisit.reusedMount, false);
  assert.notEqual(evictedRevisit.id, coldJump.id);
  assert.equal(evictedRevisit.bytes, coldJump.bytes);
  assert.deepEqual(await svgDigest(mid), coldSvg);
  const backToCaret = await scroll(0);
  assert.notEqual(backToCaret.id, first.id);
  assert.ok(await evaluate(() => {
    const { o, caret, input, ink } = w.anchor;
    const r = caret.getBoundingClientRect();
    const a = input.getBoundingClientRect();
    delete w.anchor;
    return w.overlay(0) === o && o.querySelector(".caret") === caret &&
      document.activeElement === input && w.ink(0) !== ink.deref() &&
      Math.abs(a.left - r.left) < 1 && Math.abs(a.top - r.top) < 1 && Math.abs(a.height - r.height) < 1;
  }), "fresh ink kept caret identity, native focus, and input geometry");

  memory.phase("inFlightTransitions");
  const transitions = [];
  for (const [name, kind, page, selector, expected] of [
    ["edit", "reply", mid, "#apply", "draft 1"],
    ["cancel", "decode", far, "#cancel", "original"],
    ["reopen", "reply", 10, "#open", "original"],
  ]) {
    await evaluate((kind, page) => {
      w.gate(kind);
      w.overlay(page).scrollIntoView({ block: "start" });
    }, kind, page);
    // Keep all four old slots occupied so the gate cannot tag new-revision work.
    const held = await waitFor(() => {
      const { held } = w.state();
      return held.length === 4 && held;
    }, `four real ${kind} completions in flight before ${name}`);
    assert.ok(held.every((item) => item.bytes > 0 && item.revision === held[0].revision));
    await evaluate((selector) => {
      if (selector === "#apply") document.querySelector("#replacement").value = "X";
      document.querySelector(selector).click();
    }, selector);
    const revision = await waitFor((expected, old) => {
      const revision = Number(document.querySelector("#pages").dataset.revision);
      return revision > old && document.querySelector("#status").textContent.includes(expected) && revision;
    }, `${name} committed while old paints were held`, expected, held[0].revision);
    const beforeRelease = await evaluate(() => w.state().held);
    assert.ok(held.every(({ id }) => beforeRelease.some((item) => item.id === id)));
    assert.ok(beforeRelease.every((item) => item.revision === held[0].revision));
    await evaluate(() => w.release());
    const newInk = await scroll(page);
    assert.equal(newInk.revision, revision);
    assert.equal(newInk.layoutId === held[0].layoutId, name !== "reopen");
    assert.deepEqual(await source(), name === "edit"
      ? [original[0].replace("😀", "😀X"), ...original.slice(1)] : original);
    transitions.push({
      name, gate: kind, obsoleteCount: beforeRelease.length, fromOpening: held[0].layoutId,
      toOpening: newInk.layoutId, fromRevision: held[0].revision, toRevision: revision,
    });
  }

  const state = await evaluate(() => ({ ...w.state(), svgSizes: w.svgSizes() }));
  assert.equal(state.staleMounts, 0);
  assert.equal(state.forbiddenDecodes, 0);
  assert.ok(state.maxMounted > 0 && state.maxMounted <= 8);
  assert.equal(state.maxPendingReplies, 4);
  assert.equal(state.maxObservedInFlight, 4);
  assert.equal(state.sent, state.svgSizes.replies);
  settledBrowserMemory.afterChurn = await memoryCheckpoint(pid);
  memory.phase("smallAfterChurn");
  const oldOpening = await evaluate(() => {
    const selector = "#pages svg[data-page], #pages img.page-ink, #source-paragraphs > p";
    const elements = [...document.querySelectorAll(selector)];
    w.longOpeningElements = elements.map(node => [node.localName, new WeakRef(node)]);
    return elements.length;
  });
  assert.ok(oldOpening >= pageCount + original.length);
  assert.equal(await shortCount(), shortPages);
  const remaining = await evaluate(() =>
    w.longOpeningElements.filter(([, ref]) => ref.deref()?.isConnected).length);
  assert.equal(remaining, 0, "no prior opening's overlay, ink or source node remains connected");
  assert.deepEqual(await source(), shortSource);
  settledBrowserMemory.smallAfter = await memoryCheckpoint(pid);
  let detachedCollection;
  if (forceCollection) {
    memory.phase("forcedCollection");
    const live = () => evaluate(() => {
      const byTag = { svg: 0, img: 0, p: 0 };
      for (const [tag, ref] of w.longOpeningElements) {
        if (ref.deref() !== undefined) byTag[tag]++;
      }
      return byTag;
    });
    const before = await live();
    await evaluate(() => { w.liveControl = new WeakRef(w.ink(0)); });
    const rounds = [];
    for (let i = 0; i < 3; i++) {
      await minimizeFirefoxMemory();
      const counts = await live();
      rounds.push(counts);
      if (Object.values(counts).every(count => count === 0)) break;
    }
    const controlRetained = await evaluate(() => w.liveControl.deref() === w.ink(0) && Boolean(w.ink(0)));
    const after = rounds.at(-1);
    detachedCollection = { before, rounds, controlRetained };
    assert.equal(controlRetained, true, "mounted replacement ink survives forced collection");
    assert.deepEqual(after, { svg: 0, img: 0, p: 0 }, `prior opening weak references: ${JSON.stringify(detachedCollection)}`);
    settledBrowserMemory.smallAfterForcedCollection = await memoryCheckpoint(pid);
  }
  await evaluate(() => {
    delete w.longOpeningElements;
    delete w.liveControl;
  });
  console.log(JSON.stringify({
    evidence: "headless Firefox: animation-callback DOM/decoded-ink proxies, zero presentation samples",
    browser: `Firefox ${opened.capabilities.browserVersion}`, viewport, pageCount,
    clipboard: { paragraph: 0, start: 4, end, scalars: Array.from(clipboard).length },
    actionToVisibleDecodedDomProxy: { first, coldJump, zoomIn, zoomOut, farJump, evictedRevisit, backToCaret },
    transitions, state, sampledBrowserProcessTreeRss: await memory.stop(),
    replacement: { shortPages, priorOpeningNodes: oldOpening, stillConnected: remaining, detachedCollection },
    settledBrowserMemory,
  }, null, 2));
} finally {
  await memory?.stop();
  if (sessionId) await session("", "DELETE");
}
