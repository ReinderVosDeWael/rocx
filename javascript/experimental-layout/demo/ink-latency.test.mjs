import assert from "node:assert/strict";
import test from "node:test";

import { accountVisibleInputs } from "./ink-latency.mjs";

function input(revision, at, session = "first") {
  return { session, revision, at };
}

function frame(revision, at, options = {}) {
  return {
    session: "first",
    inkRevision: revision,
    caretRevision: revision,
    evidence: "captured-frame",
    at,
    ...options,
  };
}

test("first observed cumulative frame accounts for each coalesced input", () => {
  const result = accountVisibleInputs(
    [input(1, 5), input(2, 10), input(3, 30)],
    [frame(2, 22), frame(2, 25), frame(3, 41, { evidence: "browser-trace" })],
  );
  assert.deepEqual(
    result.samples.map(({ revision, presentedRevision, elapsedMs, coalesced }) => [
      revision, presentedRevision, elapsedMs, coalesced,
    ]),
    [[1, 2, 17, true], [2, 2, 12, false], [3, 3, 11, false]],
  );
  assert.equal(result.coalescedInputs, 1);
  assert.equal(result.observations.length, 2);
  assert.deepEqual(result.missing, []);
});

test("a proxy, mismatched caret, or unrelated session does not qualify input", () => {
  const result = accountVisibleInputs(
    [input(1, 5), input(1, 7, "second")],
    [
      frame(1, 10, { evidence: "proxy" }),
      frame(1, 12, { caretRevision: 0 }),
      frame(1, 20, { session: "second" }),
    ],
  );
  assert.deepEqual(result.samples.map(({ session, elapsedMs }) => [session, elapsedMs]), [["second", 13]]);
  assert.deepEqual(result.missing, [{ session: "first", revision: 1 }]);
  assert.equal(result.proxyFrames, 1);
  assert.equal(result.mismatchedFrames, 1);
});

test("counts a visible rollback and does not assign an input to earlier ink", () => {
  const result = accountVisibleInputs(
    [input(2, 10), input(3, 21)],
    [frame(2, 16), frame(1, 17), frame(3, 20), frame(3, 27)],
  );
  assert.deepEqual(result.samples.map(({ elapsedMs }) => elapsedMs), [6, 6]);
  assert.equal(result.staleFrames, 1);
  assert.equal(result.prematureFrames, 1);
});

test("rejects a duplicate or reordered edit instead of silently dropping it", () => {
  assert.throws(() => accountVisibleInputs([input(1, 9), input(1, 10)], []), /ordered/);
  assert.throws(() => accountVisibleInputs([input(1, 9), input(2, 8)], []), /ordered/);
});
