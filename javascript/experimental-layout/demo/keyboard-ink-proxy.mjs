// Headless Firefox browser proxy, deliberately separate from display evidence.
import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { setTimeout as delay } from "node:timers/promises";
import { accountVisibleInputs } from "./ink-latency.mjs";

const [url, driver = "http://127.0.0.1:4444"] = process.argv.slice(2);
if (!url) throw new Error("usage: node keyboard-ink-proxy.mjs DEMO_URL [WEBDRIVER_URL]");

let sessionId;
async function command(path, method = "GET", body) {
  const response = await fetch(`${driver}${path}`, {
    method,
    headers: { "Content-Type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: AbortSignal.timeout(30_000),
  });
  const { value } = await response.json();
  if (!response.ok) throw new Error(`${path}: ${value.message}`);
  return value;
}
const session = (path, method, body) => command(`/session/${sessionId}${path}`, method, body);
const evaluate = (fn, ...args) => session("/execute/sync", "POST", {
  script: `${readLayers}\nreturn (${fn})(...arguments);`, args,
});

async function waitFor(fn, label, ...args) {
  const deadline = performance.now() + 10_000;
  do {
    const result = await evaluate(fn, ...args);
    if (result) return result;
    await delay(25);
  } while (performance.now() < deadline);
  assert.fail(`Timed out waiting for ${label}: ${await evaluate(() => document.querySelector("#status").textContent)}`);
}

function readLayers() {
  const pages = document.querySelector("#pages");
  const caret = pages.querySelector(".caret");
  const overlay = caret?.closest('svg[data-page-renderer="svg"]');
  const ink = overlay?.previousElementSibling;
  if (!ink?.matches("img.page-ink") || !ink.complete || !ink.naturalWidth) return null;
  const input = document.querySelector("#native-input");
  const anchor = input?.getBoundingClientRect();
  const line = caret.getBoundingClientRect();
  return {
    revision: Number(pages.dataset.revision),
    ink: ink.currentSrc,
    caret: JSON.stringify([overlay.dataset.page, ...["x1", "x2", "y1", "y2"].map((a) => caret.getAttribute(a))]),
    focusedAtCaret: !!anchor && document.activeElement === input &&
      Math.abs(anchor.left - line.left) < 1 && Math.abs(anchor.top - line.top) < 1 &&
      Math.abs(anchor.height - line.height) < 1,
  };
}

async function openAndPick() {
  await evaluate(() => document.querySelector("#open").click());
  const point = await waitFor(() => {
    if (!document.querySelector("#status").textContent.includes("working-text.docx · original")) return null;
    const overlay = document.querySelector('svg[data-page="0"]');
    const ink = overlay?.previousElementSibling;
    if (!ink?.matches("img.page-ink") || !ink.complete || !ink.naturalWidth) return null;
    overlay.scrollIntoView({ block: "center" });
    const rect = ink.getBoundingClientRect();
    const { width, height } = overlay.viewBox.baseVal;
    // Same page-local hit as the download smoke: after the fixture's emoji.
    return {
      x: Math.round(rect.left + 38 * 64 / width * rect.width),
      y: Math.round(rect.top + 12 * 64 / height * rect.height),
    };
  }, "working-text fixture, original decoded ink");
  await session("/actions", "POST", { actions: [{
    type: "pointer", id: "mouse", parameters: { pointerType: "mouse" }, actions: [
      { type: "pointerMove", origin: "viewport", ...point },
      { type: "pointerDown", button: 0 }, { type: "pointerUp", button: 0 },
    ],
  }] });
  return waitFor(() => {
    const state = readLayers();
    return document.querySelector("#status").textContent.endsWith("scalar offset 4") &&
      state?.focusedAtCaret && state;
  }, "native input focused at the original caret");
}

function arm(expected, baselineRevision) {
  const input = document.querySelector("#native-input");
  const record = { keys: [], textInputs: [], animationCallbacks: 0, match: null };
  window.keyboardInkProxy = record;
  function onKey(event) {
    if (!event.isTrusted || event.repeat || event.key !== "X" || event.target !== input) return;
    record.keys.push(event.timeStamp);
    if (record.keys.length === 1) requestAnimationFrame(observe);
  }
  function onTextInput(event) {
    if (event.isTrusted && !event.isComposing && event.inputType === "insertText" &&
        event.data === "X" && event.target === input) record.textInputs.push(event.timeStamp);
  }
  function observe() {
    record.animationCallbacks++;
    const state = readLayers();
    if (state?.focusedAtCaret && state.revision === baselineRevision + 1 &&
        state.ink === expected.ink && state.caret === expected.caret) {
      record.match = { at: performance.now(), revision: state.revision };
    } else {
      requestAnimationFrame(observe);
    }
  }
  window.addEventListener("keydown", onKey, { capture: true });
  window.addEventListener("beforeinput", onTextInput, { capture: true });
}

try {
  const options = { args: ["-headless"] };
  if (process.env.FIREFOX_BIN) options.binary = process.env.FIREFOX_BIN;
  const opened = await command("/session", "POST", {
    capabilities: { alwaysMatch: { browserName: "firefox", "moz:firefoxOptions": options } },
  });
  ({ sessionId } = opened);
  await session("/window/rect", "POST", { width: 435, height: 1000 });
  await session("/url", "POST", { url });
  await waitFor(() => !document.querySelector("#open").disabled, "demo ready");

  // The Apply path establishes the settled target ink and caret without
  // assuming that an updated DOM revision labels both layers correctly.
  const original = await openAndPick();
  await evaluate(() => {
    document.querySelector("#replacement").value = "X";
    document.querySelector("#apply").click();
  });
  const expected = await waitFor(() => document.querySelector("#status").textContent.endsWith("scalar offset 5") &&
    readLayers(), "control edit with settled ink and caret");
  assert.equal(expected.revision, original.revision + 1);
  assert.notEqual(expected.ink, original.ink);
  assert.notEqual(expected.caret, original.caret);

  const baseline = await openAndPick();
  assert.equal(baseline.ink, original.ink);
  assert.equal(baseline.caret, original.caret);
  await evaluate(arm, { ink: expected.ink, caret: expected.caret }, baseline.revision);
  await session("/actions", "POST", { actions: [{
    type: "key", id: "keyboard", actions: [{ type: "keyDown", value: "X" }, { type: "keyUp", value: "X" }],
  }] });
  const { keys, textInputs, animationCallbacks, match } = await waitFor(() => window.keyboardInkProxy.match &&
    window.keyboardInkProxy, "trusted input and matching DOM layers in one animation callback");
  assert.equal(keys.length, 1);
  assert.equal(textInputs.length, 1);
  const [at] = keys;
  assert.ok(at > 0 && textInputs[0] >= at && match.at >= textInputs[0],
    "events and observation use the document's performance clock");

  const opening = randomUUID();
  const accounting = accountVisibleInputs([{ session: opening, revision: match.revision, at }], [{
    session: opening, inkRevision: match.revision, caretRevision: match.revision, at: match.at, evidence: "proxy",
  }]);
  assert.equal(accounting.proxyFrames, 1);
  assert.equal(accounting.samples.length, 0);
  assert.deepEqual(accounting.missing, [{ session: opening, revision: match.revision }]);
  console.log(JSON.stringify({
    evidence: "proxy", qualifiesDisplay: false,
    browser: `Firefox ${opened.capabilities.browserVersion}`, headless: true,
    scenario: "isolated X insertion after emoji in working-text.docx",
    trustedKeydowns: keys.length, trustedTextInputs: textInputs.length,
    animationCallbacks, revision: match.revision,
    keydownToMatchingDomMs: match.at - at, accounting,
  }, null, 2));
} finally {
  if (sessionId) await session("", "DELETE");
}
