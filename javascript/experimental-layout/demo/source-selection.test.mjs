import assert from "node:assert/strict";
import { test } from "node:test";
import { sourceSelection } from "./source-selection.mjs";

const paragraphs = ["Ae\u0301😀 small wordsB", "Keep", "", "two runs", "one\ntwo"];
const at = (paragraph, offset) => ({ paragraph, offset });

test("copy uses Unicode scalar endpoints in either direction, without soft wraps", () => {
  assert.equal(sourceSelection(paragraphs, at(0, 3), at(0, 4)), "😀");
  assert.equal(sourceSelection(paragraphs, at(0, 17), at(0, 1)), "e\u0301😀 small wordsB");
  // At both affinities of one wrap stop, the source range is empty.
  assert.equal(sourceSelection(paragraphs, at(0, 5), at(0, 5)), undefined);
});

test("copy retains paragraph boundaries, empty paragraphs and authored breaks", () => {
  assert.equal(sourceSelection(paragraphs, at(4, 5), at(0, 16)), "B\nKeep\n\ntwo runs\none\nt");
  assert.equal(sourceSelection(paragraphs, at(1, 4), at(2, 0)), "\n");
});

test("missing source or an invalid endpoint cannot yield partial text", () => {
  assert.equal(sourceSelection(undefined, at(0, 0), at(1, 0)), undefined);
  assert.equal(sourceSelection(paragraphs, at(0, 0), undefined), undefined);
  for (const endpoint of [at(0, 18), at(4, 8), at(0, -1), at(5, 0), at(0, 0.5)]) {
    assert.equal(sourceSelection(paragraphs, at(0, 0), endpoint), undefined);
  }
});
