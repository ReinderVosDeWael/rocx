const isPageIndex = (page) => Number.isSafeInteger(page) && page >= 0;
const isSnapshot = (snapshot) => snapshot &&
  Number.isSafeInteger(snapshot.layoutId) && snapshot.layoutId > 0 &&
  Number.isSafeInteger(snapshot.revision) && snapshot.revision > 0 &&
  isPageIndex(snapshot.pageCount);

// The worker can use this before painting its current snapshot. layoutId is
// the demo's opening ID, not an ID belonging to a reusable Wasm session.
export function matchesPageSnapshot(snapshot, message) {
  return !!isSnapshot(snapshot) && !!message && message.layoutId === snapshot.layoutId &&
    message.revision === snapshot.revision && isPageIndex(message.page) &&
    message.page < snapshot.pageCount;
}

// One instance per worker connection. Keep it across edits and reopens so
// request IDs aren't recycled, even if a failed edit restores the same key.
export class PagePresentation {
  #snapshot;
  #nextId = 0;
  #pending = new Map();
  #prepare;
  #present;

  constructor({ prepare, present }) {
    this.#prepare = prepare;
    this.#present = present;
  }

  // Call without a snapshot when starting an edit, cancel, or open. Install
  // new keys only after the layout reply is accepted (or restore the retained
  // keys on failure/no-op). The caller owns the corresponding DOM transition.
  setSnapshot(snapshot) {
    if (snapshot !== undefined && !isSnapshot(snapshot)) throw new TypeError("invalid page snapshot key");
    this.#snapshot = snapshot && {
      layoutId: snapshot.layoutId, revision: snapshot.revision, pageCount: snapshot.pageCount,
    };
    this.#pending.clear();
  }

  request(page) {
    if (!this.#snapshot || !isPageIndex(page) || page >= this.#snapshot.pageCount) return;
    const { layoutId, revision } = this.#snapshot;
    const request = Object.freeze({ type: "render-page", id: ++this.#nextId, layoutId, revision, page });
    this.#pending.set(page, { request, preparing: false });
    return request;
  }

  async accept(message) {
    if (message?.type !== "page-svg" || !matchesPageSnapshot(this.#snapshot, message)) return false;
    const { id, page, svg, error } = message;
    const pending = this.#pending.get(page);
    if (!pending || pending.request.id !== id || pending.preparing) return false;
    if (typeof error === "string" && svg === undefined) {
      this.#pending.delete(page);
      throw new Error(error);
    }
    if (typeof svg !== "string" || !svg.length || error !== undefined) return false;

    // Prepare off-DOM, e.g. decode an SVG image. No operation that awaits can
    // publish: presentation must run synchronously after the final guard.
    pending.preparing = true;
    let image;
    try {
      image = await this.#prepare(svg, pending.request);
    } catch (failure) {
      if (this.#pending.get(page) !== pending) return false;
      this.#pending.delete(page);
      throw failure;
    }
    if (this.#pending.get(page) !== pending) return false;
    this.#pending.delete(page);
    this.#present(image, pending.request);
    return true;
  }
}

// rect is the actual ink rectangle in viewport CSS pixels (not the page
// wrapper, border, or a letterboxed box). Read it at the event: scrolling and
// axis-aligned zoom are already reflected in its origin and dimensions.
export function viewportToPage(clientX, clientY, rect, { width, height }) {
  const { left, top, width: viewWidth, height: viewHeight } = rect;
  if (![clientX, clientY, left, top, viewWidth, viewHeight, width, height].every(Number.isFinite) ||
      viewWidth <= 0 || viewHeight <= 0 || width <= 0 || height <= 0) return;
  const x = clientX - left;
  const y = clientY - top;
  if (x < 0 || y < 0 || x >= viewWidth || y >= viewHeight) return;
  return { x: Math.round(x / viewWidth * width), y: Math.round(y / viewHeight * height) };
}
