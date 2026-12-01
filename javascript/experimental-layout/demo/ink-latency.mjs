// Account for applied edits against observations of the frame actually shown.
// Input and presentation times must already be normalized to one clock.
export function accountVisibleInputs(inputs, frames) {
  const sessions = new Map();
  const observations = [];
  const samples = [];
  const missing = [];
  let proxyFrames = 0;
  let mismatchedFrames = 0;
  let prematureFrames = 0;
  let staleFrames = 0;
  let coalescedInputs = 0;

  function sessionFor(session) {
    if (typeof session !== "string" || session.length === 0) {
      throw new TypeError("expected a nonempty session identifier");
    }
    if (!sessions.has(session)) {
      sessions.set(session, { inputs: [], frames: [] });
    }
    return sessions.get(session);
  }

  for (const input of inputs) {
    const { revision, at, session } = input;
    validatePoint(revision, at);
    const stream = sessionFor(session).inputs;
    const prior = stream.at(-1);
    if (prior && (revision <= prior.revision || at < prior.at)) {
      throw new RangeError("input revisions and times must be ordered per session");
    }
    stream.push(input);
  }
  for (const frame of frames) {
    const { inkRevision, caretRevision, at, session, evidence } = frame;
    validatePoint(inkRevision, at);
    validatePoint(caretRevision, at);
    const stream = sessionFor(session);
    if (evidence === "proxy") {
      proxyFrames += 1;
      continue;
    }
    if (evidence !== "browser-trace" && evidence !== "captured-frame") {
      throw new TypeError("expected a presentation evidence source");
    }
    if (inkRevision !== caretRevision) {
      mismatchedFrames += 1;
      continue;
    }
    stream.frames.push({ at, revision: inkRevision, evidence });
  }

  for (const [session, stream] of sessions) {
    stream.frames.sort((a, b) => a.at - b.at);
    const inputsByRevision = new Map(stream.inputs.map((input) => [input.revision, input]));
    let nextInput = 0;
    let lastRevision = -1;
    for (const frame of stream.frames) {
      const matchingInput = inputsByRevision.get(frame.revision);
      if (matchingInput && matchingInput.at > frame.at) {
        prematureFrames += 1;
        continue;
      }
      if (frame.revision < lastRevision) {
        staleFrames += 1;
        continue;
      }
      lastRevision = frame.revision;
      const firstInput = nextInput;
      while (nextInput < stream.inputs.length) {
        const input = stream.inputs[nextInput];
        if (input.revision > frame.revision || input.at > frame.at) break;
        const coalesced = input.revision !== frame.revision;
        if (coalesced) coalescedInputs += 1;
        samples.push({
          session,
          revision: input.revision,
          presentedRevision: frame.revision,
          elapsedMs: frame.at - input.at,
          evidence: frame.evidence,
          coalesced,
        });
        nextInput += 1;
      }
      if (nextInput !== firstInput) observations.push({ session, ...frame });
    }
    for (const input of stream.inputs.slice(nextInput)) {
      missing.push({ session, revision: input.revision });
    }
  }

  return {
    samples,
    missing,
    observations,
    coalescedInputs,
    proxyFrames,
    mismatchedFrames,
    prematureFrames,
    staleFrames,
  };
}

function validatePoint(revision, at) {
  if (!Number.isSafeInteger(revision) || revision < 0 || !Number.isFinite(at) || at < 0) {
    throw new RangeError("expected a nonnegative revision and timestamp");
  }
}
