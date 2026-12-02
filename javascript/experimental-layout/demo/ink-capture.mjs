import { accountVisibleInputs } from "./ink-latency.mjs";

// Offline adapter: signatures must be derived independently from the ink and
// caret regions of the *same* captured frame, not DOM attributes or a screenshot
// taken after the fact. References are settled, known states at the same view
// and capture settings. Capture and trusted input timestamps must share a clock.
export function accountCapturedInputs({ inputs, references, frames }) {
  const edits = new Map();
  for (const { session, revision } of inputs) {
    if (!edits.has(session)) edits.set(session, new Set());
    edits.get(session).add(revision);
  }
  const openings = new Map();
  for (const { session, revision, ink, caret } of references) {
    if (!session || typeof session !== "string" || !Number.isSafeInteger(revision) ||
        revision < 0 || !signature(ink) || !signature(caret)) {
      throw new TypeError("expected a session, revision and two reference signatures");
    }
    if (!openings.has(session)) openings.set(session, {
      revisions: new Set(), ink: new Map(), caret: new Map(),
    });
    const opening = openings.get(session);
    if (opening.revisions.has(revision)) throw new RangeError("duplicate reference revision");
    opening.revisions.add(revision);
    index(opening.ink, ink, revision);
    index(opening.caret, caret, revision);
  }

  // The original state and *every* applied edit matter, even if no frame
  // carried them. Omitting one could make a shared signature look unique.
  for (const [session, revisions] of edits) {
    const known = openings.get(session)?.revisions;
    if (!known || known.size !== revisions.size + 1 ||
        [...revisions].some((revision) => !known.has(revision))) {
      throw new RangeError("expected a baseline and a reference for every applied revision");
    }
    const [baseline] = [...known].filter((revision) => !revisions.has(revision));
    if ([...revisions].some((revision) => revision <= baseline)) {
      throw new RangeError("expected the baseline to precede all applied revisions");
    }
  }

  const classified = [];
  const unclassified = [];
  for (const { session, at, ink, caret } of frames) {
    if (!session || typeof session !== "string" || !Number.isFinite(at) || at < 0 ||
        !signature(ink) || !signature(caret)) {
      throw new TypeError("expected a session, timestamp and two captured signatures");
    }
    const opening = edits.has(session) ? openings.get(session) : undefined;
    const inkRevision = opening?.ink.get(ink) ?? null;
    const caretRevision = opening?.caret.get(caret) ?? null;
    if (inkRevision === null || caretRevision === null) {
      unclassified.push({ session, at, inkRevision, caretRevision });
    } else {
      classified.push({ session, at, inkRevision, caretRevision, evidence: "captured-frame" });
    }
  }

  return { ...accountVisibleInputs(inputs, classified), unclassified };
}

function signature(value) {
  return typeof value === "string" && value.length > 0;
}

function index(map, value, revision) {
  // A shared signature (e.g. no ink change after a trailing space) cannot
  // independently identify either revision. Never guess from the other layer.
  map.set(value, map.has(value) ? null : revision);
}
