import assert from "node:assert/strict";
import test from "node:test";

import { inputSelectionToScalars, scalarSelectionToInput } from "./input-offsets.mjs";

test("round-trips browser selections across astral input", () => {
  const text = "A😃字𐐷";
  assert.deepEqual(inputSelectionToScalars(text, 1, 6), { start: 1, end: 4 });
  assert.deepEqual(scalarSelectionToInput(text, 1, 4), { start: 1, end: 6 });
  assert.deepEqual(inputSelectionToScalars("", 0, 0), { start: 0, end: 0 });
});

test("does not round a UTF-16 position inside a surrogate pair", () => {
  assert.throws(() => inputSelectionToScalars("A😃", 2, 3), /scalar boundary/);
  assert.throws(() => inputSelectionToScalars("A\ud800", 0, 1), /unpaired surrogate/);
});

test("keeps combining marks as scalars and leaves valid caret policy to layout", () => {
  assert.deepEqual(inputSelectionToScalars("e\u0301", 1, 2), { start: 1, end: 2 });
  assert.deepEqual(scalarSelectionToInput("e\u0301", 1, 2), { start: 1, end: 2 });
});

test("rejects reversed and out-of-bounds selections", () => {
  assert.throws(() => inputSelectionToScalars("ab", 2, 1), /ordered/);
  assert.throws(() => inputSelectionToScalars("ab", 0, 3), /scalar boundary/);
  assert.throws(() => scalarSelectionToInput("ab", -1, 1), /outside/);
  assert.throws(() => scalarSelectionToInput("ab", 0, 3), /outside/);
});
