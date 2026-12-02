// The worker supplies native hit/navigation stops, measured in Unicode
// scalars. Only the guarded body projection has a complete source transcript.
export function sourceSelection(paragraphs, anchor, focus) {
  if (!paragraphs || !anchor || !focus) return;
  const validPoint = ({ paragraph, offset }) => Number.isInteger(paragraph) &&
    paragraph >= 0 && paragraph < paragraphs.length && Number.isInteger(offset) && offset >= 0;
  if (!validPoint(anchor) || !validPoint(focus)) return;
  if (anchor.paragraph > focus.paragraph ||
      anchor.paragraph === focus.paragraph && anchor.offset > focus.offset) {
    [anchor, focus] = [focus, anchor];
  }
  if (anchor.paragraph === focus.paragraph && anchor.offset === focus.offset) return;
  const first = anchor.paragraph;
  const last = focus.paragraph;
  const slice = (text, from, to) => {
    const scalars = Array.from(text);
    const end = to ?? scalars.length;
    if (end < from || end > scalars.length) return;
    return scalars.slice(from, end).join("");
  };
  if (first === last) return slice(paragraphs[first], anchor.offset, focus.offset);
  const start = slice(paragraphs[first], anchor.offset);
  const end = slice(paragraphs[last], 0, focus.offset);
  if (start !== undefined && end !== undefined) {
    return [start, ...paragraphs.slice(first + 1, last), end].join("\n");
  }
}
