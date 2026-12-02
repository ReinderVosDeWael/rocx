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

  cancel(page) {
    this.#pending.delete(page);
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

export const PAGE_INK_LIMIT = 8;
export const PAGE_FLIGHT_LIMIT = 4;
const PREFETCH = 2;

// The demo lays out an ordered, non-overlapping vertical stack. Use actual
// CSS-pixel bounds (including zoom) without reading every sheet on scroll.
// The returned order is visible first, then nearest neighbors on each side.
export function viewportPages(pageCount, rectAt, viewportHeight) {
  let first = 0;
  let end = pageCount;
  while (first < end) {
    const mid = first + Math.floor((end - first) / 2);
    if (rectAt(mid).bottom <= 0) first = mid + 1;
    else end = mid;
  }
  const desired = [];
  let after = first;
  while (after < pageCount && desired.length < PAGE_INK_LIMIT && rectAt(after).top < viewportHeight) {
    desired.push(after++);
  }
  for (let distance = 0; distance < PREFETCH && desired.length < PAGE_INK_LIMIT; distance++) {
    const next = after + distance;
    const prior = first - distance - 1;
    if (next < pageCount) desired.push(next);
    if (prior >= 0 && desired.length < PAGE_INK_LIMIT) desired.push(prior);
  }
  return desired;
}

export function watchPageViewport(container, refresh) {
  let queued = false;
  const schedule = () => {
    if (queued) return;
    queued = true;
    requestAnimationFrame(() => {
      queued = false;
      refresh();
    });
  };
  // The window is the scrollport; the container can also resize on CSS zoom.
  window.addEventListener("scroll", schedule, { passive: true });
  window.addEventListener("resize", schedule);
  new ResizeObserver(schedule).observe(container);
}

// Keep worker replies and image decodes on the same budget. Cancellation
// invalidates publication immediately, but still occupies a slot until the
// worker replies (and any started decode settles). This prevents fast scrolls
// and opening changes from filling the worker queue or starting many decodes.
export class PageViewport {
  #presentation;
  #send;
  #snapshot;
  #retained;
  #desired = [];
  #flights = new Map();
  #active = new Map();
  #mounted = new Map();

  // mount publishes synchronously and returns a disposer for that exact image.
  constructor({ send, prepare, mount }) {
    this.#send = send;
    this.#presentation = new PagePresentation({
      prepare,
      present: (image, request) => this.#mounted.set(request.page, mount(image, request)),
    });
  }

  // Suspend before a worker transition. Keep already decoded ink if the
  // displayed snapshot survives (failed edit/open or no-op).
  setSnapshot(snapshot) {
    this.#presentation.setSnapshot(snapshot);
    this.#snapshot = snapshot && { ...snapshot };
    this.#desired = [];
    this.#active.clear();
    if (!snapshot) return;
    if (snapshot.layoutId !== this.#retained?.layoutId ||
        snapshot.revision !== this.#retained.revision ||
        snapshot.pageCount !== this.#retained.pageCount) {
      for (const remove of this.#mounted.values()) remove();
      this.#mounted.clear();
      this.#retained = this.#snapshot;
    }
  }

  update(rectAt, viewportHeight) {
    if (!this.#snapshot) return;
    this.#desired = viewportPages(this.#snapshot.pageCount, rectAt, viewportHeight);
    const keep = new Set(this.#desired);
    for (const [page, remove] of this.#mounted) {
      if (keep.has(page)) continue;
      remove();
      this.#mounted.delete(page);
    }
    for (const page of this.#active.keys()) {
      if (keep.has(page)) continue;
      this.#presentation.cancel(page);
      this.#active.delete(page);
    }
    this.#pump();
  }

  #pump() {
    for (const page of this.#desired) {
      if (this.#flights.size >= PAGE_FLIGHT_LIMIT) break;
      if (this.#active.has(page) || this.#mounted.has(page)) continue;
      const request = this.#presentation.request(page);
      this.#active.set(page, request.id);
      this.#flights.set(request.id, { request, receiving: false });
      this.#send(request);
    }
  }

  async accept(message) {
    const flight = this.#flights.get(message?.id);
    if (!flight || flight.receiving || message.type !== "page-svg") return false;
    const { id, page, layoutId, revision } = flight.request;
    if (page !== message.page || layoutId !== message.layoutId || revision !== message.revision) return false;
    // A corrupt body is a current painter error, not a reason to retry forever.
    const valid = typeof message.svg === "string" && message.svg.length && message.error === undefined ||
      typeof message.error === "string" && message.svg === undefined;
    flight.receiving = true;
    let installed;
    try {
      installed = await this.#presentation.accept(valid ? message : {
        type: "page-svg", id, page, layoutId, revision, error: "malformed page reply",
      });
    } finally {
      this.#flights.delete(id);
      if (this.#active.get(page) === id) this.#active.delete(page);
    }
    this.#pump();
    return installed;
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
