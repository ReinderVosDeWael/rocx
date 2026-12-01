// DOM text input positions use UTF-16; layout edit offsets count Unicode scalars.
// A scalar boundary is not necessarily a valid layout caret (e.g. inside a
// combining sequence). Callers must still use the layout edit/selection guard.
export function inputSelectionToScalars(text, start, end) {
  const boundaries = scalarBoundaries(text);
  if (start > end) throw new RangeError("expected an ordered input selection");
  return { start: scalarAt(boundaries, start), end: scalarAt(boundaries, end) };
}

export function scalarSelectionToInput(text, start, end) {
  const boundaries = scalarBoundaries(text);
  if (
    !Number.isSafeInteger(start) || !Number.isSafeInteger(end) ||
    start < 0 || end < start || end >= boundaries.length
  ) {
    throw new RangeError("scalar selection is outside the text");
  }
  return { start: boundaries[start], end: boundaries[end] };
}

function scalarBoundaries(text) {
  if (typeof text !== "string") throw new TypeError("expected input text");
  const boundaries = [0];
  let offset = 0;
  for (const scalar of text) {
    const code = scalar.codePointAt(0);
    if (code >= 0xd800 && code <= 0xdfff) {
      throw new RangeError("input text contains an unpaired surrogate");
    }
    offset += scalar.length;
    boundaries.push(offset);
  }
  return boundaries;
}

function scalarAt(boundaries, offset) {
  const index = boundaries.indexOf(offset);
  if (index === -1) throw new RangeError("input offset is not a UTF-16 scalar boundary");
  return index;
}
