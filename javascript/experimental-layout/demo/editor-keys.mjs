const directions = new Map([
  ["ArrowLeft", "left"], ["ArrowRight", "right"], ["ArrowUp", "up"],
  ["ArrowDown", "down"], ["Home", "lineStart"], ["End", "lineEnd"],
]);

// This first keyboard path is not an IME or clipboard input path.
export function editorKey(event) {
  if (event.defaultPrevented || event.isComposing || event.metaKey ||
      ((event.ctrlKey || event.altKey) && !event.getModifierState?.("AltGraph"))) return;
  const direction = directions.get(event.key);
  if (direction) return { type: "navigate", direction, extend: event.shiftKey };
  if (event.key === "Backspace" || event.key === "Delete") {
    return { type: "edit", text: "", erase: event.key === "Backspace" ? "left" : "right" };
  }
  if (typeof event.key === "string" && [...event.key].length === 1 && !/[\p{Cc}\p{Cs}]/u.test(event.key)) {
    return { type: "edit", text: event.key };
  }
}

export function samePoint(a, b) {
  return a.point.paragraph === b.point.paragraph && a.point.offset === b.point.offset;
}

// Physical navigation may visit both visual stops at a soft wrap. An
// erase crosses that seam, but never crosses a paragraph boundary.
export function eraseEndpoint(snapshot, focus, direction) {
  let other = snapshot.moveCaret(focus, direction);
  if (other && samePoint(focus, other)) other = snapshot.moveCaret(other, direction);
  if (other?.point.paragraph === focus.point.paragraph && !samePoint(focus, other)) return other;
}
