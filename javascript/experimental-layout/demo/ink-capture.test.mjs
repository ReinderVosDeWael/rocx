import assert from "node:assert/strict";
import test from "node:test";
import { accountCapturedInputs } from "./ink-capture.mjs";

const state = (session, revision, ink, caret) => ({ session, revision, ink, caret });
const input = (session, revision, at) => ({ session, revision, at });
const frame = (session, at, ink, caret) => ({ session, at, ink, caret });

test("only the first frame with independently matching ink and caret settles a revision", () => {
  const report = accountCapturedInputs({
    inputs: [input("a", 1, 100)],
    references: [state("a", 0, "old ink", "old caret"), state("a", 1, "new ink", "new caret")],
    frames: [
      frame("a", 90, "new ink", "new caret"),
      frame("a", 102, "old ink", "new caret"),
      frame("a", 104, "new ink", "old caret"),
      frame("a", 106, "new ink", "new caret"),
      frame("a", 109, "new ink", "new caret"),
    ],
  });
  assert.deepEqual(report.samples, [{
    session: "a", revision: 1, presentedRevision: 1, elapsedMs: 6,
    evidence: "captured-frame", coalesced: false,
  }]);
  assert.equal(report.prematureFrames, 1);
  assert.equal(report.mismatchedFrames, 2);
  assert.deepEqual(report.missing, []);
});

test("unrecognized or ambiguous layers and another opening do not settle an edit", () => {
  const report = accountCapturedInputs({
    inputs: [input("a", 1, 100), input("b", 1, 100)],
    references: [
      state("a", 0, "same ink", "old caret"),
      state("a", 1, "same ink", "new caret"),
      state("b", 0, "previous ink", "previous caret"),
      state("b", 1, "same ink", "new caret"),
    ],
    frames: [
      frame("a", 102, "blank", "new caret"),
      frame("a", 104, "same ink", "new caret"),
      frame("b", 106, "same ink", "new caret"),
      frame("unrelated", 107, "same ink", "new caret"),
    ],
  });
  assert.deepEqual(report.samples.map(({ session }) => session), ["b"]);
  assert.deepEqual(report.missing, [{ session: "a", revision: 1 }]);
  assert.deepEqual(report.unclassified, [
    { session: "a", at: 102, inkRevision: null, caretRevision: 1 },
    { session: "a", at: 104, inkRevision: null, caretRevision: 1 },
    { session: "unrelated", at: 107, inkRevision: null, caretRevision: null },
  ]);
});

test("a skipped revision stays coalesced, not an exact-revision presentation", () => {
  const report = accountCapturedInputs({
    inputs: [input("a", 1, 100), input("a", 2, 102)],
    references: [state("a", 0, "i0", "c0"), state("a", 1, "i1", "c1"), state("a", 2, "i2", "c2")],
    frames: [frame("a", 105, "i2", "c2"), frame("a", 107, "i1", "c1")],
  });
  assert.deepEqual(report.samples.map(({ revision, presentedRevision, coalesced }) =>
    [revision, presentedRevision, coalesced]), [[1, 2, true], [2, 2, false]]);
  assert.equal(report.staleFrames, 1);
});

test("requires the baseline and each applied revision so shared signatures cannot be hidden", () => {
  const inputs = [input("a", 1, 100), input("a", 2, 102)];
  const baseline = state("a", 0, "i0", "c0");
  const first = state("a", 1, "i1", "c1");
  const second = state("a", 2, "i2", "c2");
  assert.throws(() => accountCapturedInputs({
    inputs, references: [first, second], frames: [],
  }), /a baseline and a reference/);
  assert.throws(() => accountCapturedInputs({
    inputs, references: [baseline, second], frames: [],
  }), /a baseline and a reference/);
  assert.throws(() => accountCapturedInputs({
    inputs, references: [first, second, state("a", 3, "i3", "c3")], frames: [],
  }), /baseline to precede/);
});

test("rejects malformed frame data and duplicate reference revisions", () => {
  const reference = state("a", 0, "ink", "caret");
  assert.throws(() => accountCapturedInputs({
    inputs: [], references: [reference, reference], frames: [],
  }), /duplicate reference revision/);
  assert.throws(() => accountCapturedInputs({
    inputs: [], references: [reference], frames: [frame("a", NaN, "ink", "caret")],
  }), /timestamp/);
});
