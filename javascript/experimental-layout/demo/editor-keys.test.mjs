import assert from "node:assert/strict";
import { test } from "node:test";
import { editorKey, eraseEndpoint } from "./editor-keys.mjs";

test("direct keyboard accepts text, grapheme erases, and selection navigation", () => {
  assert.deepEqual(editorKey({ key: "é" }), { type: "edit", text: "é" });
  assert.deepEqual(editorKey({ key: "𐐷" }), { type: "edit", text: "𐐷" });
  assert.deepEqual(editorKey({ key: "Delete" }), { type: "edit", text: "", erase: "right" });
  assert.deepEqual(editorKey({ key: "ArrowLeft", shiftKey: true }),
    { type: "navigate", direction: "left", extend: true });
  for (const event of [
    { key: "Dead" }, { key: "Enter" }, { key: "Tab" }, { key: "\ud800" },
    { key: "a", ctrlKey: true }, { key: "a", isComposing: true },
    { key: "a", defaultPrevented: true },
  ]) assert.equal(editorKey(event), undefined);
});

test("erase skips the other affinity at a wrap but stops at paragraph boundaries", () => {
  const stop = (paragraph, offset, affinity) => ({ point: { paragraph, offset }, affinity });
  const focus = stop(0, 5, "downstream");
  const otherSide = stop(0, 5, "upstream");
  const beforeCluster = stop(0, 3, "downstream");
  const snapshot = { moveCaret: (pos) => pos === focus ? otherSide : beforeCluster };
  assert.equal(eraseEndpoint(snapshot, focus, "left"), beforeCluster);
  assert.equal(eraseEndpoint({ moveCaret: () => stop(1, 0, "downstream") }, focus, "right"), undefined);
});
