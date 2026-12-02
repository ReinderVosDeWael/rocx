// Loaded before main.mjs only by the local Firefox viewport witness.
(() => {
  const pages = document.querySelector("#pages");
  const postMessage = Worker.prototype.postMessage;
  const listen = Worker.prototype.addEventListener;
  const decode = HTMLImageElement.prototype.decode;
  const pending = new Set();
  const images = new WeakMap();
  const forbidden = new Set();
  const held = [];
  const bytes = [];
  const encoder = new TextEncoder();
  let receiving;
  let gate;
  let decoding = 0;
  let sent = 0;
  let mounts = 0;
  let maxMounted = 0;
  let maxMountedSvgBytes = 0;
  let maxPendingReplies = 0;
  let maxDecodes = 0;
  let maxObservedInFlight = 0;
  let forbiddenDecodes = 0;
  let staleMounts = 0;

  function countFlight() {
    maxPendingReplies = Math.max(maxPendingReplies, pending.size);
    maxDecodes = Math.max(maxDecodes, decoding);
    maxObservedInFlight = Math.max(maxObservedInFlight, pending.size + decoding);
  }

  Worker.prototype.postMessage = function (request, ...args) {
    if (request.type === "render-page") {
      sent++;
      pending.add(request.id);
      countFlight();
    }
    return postMessage.call(this, request, ...args);
  };

  function hold(kind, key, release) {
    if (gate !== kind) return false;
    held.push({ ...key, release });
    forbidden.add(key.id);
    return true;
  }

  Worker.prototype.addEventListener = function (type, listener, ...args) {
    if (type !== "message") return listen.call(this, type, listener, ...args);
    return listen.call(this, type, (event) => {
      const { id, layoutId, revision, page, svg } = event.data;
      if (event.data.type !== "page-svg") return listener.call(this, event);
      // Record the raw SVG payload once at receipt (before URL encoding).
      const key = { id, layoutId, revision, page, bytes: encoder.encode(svg ?? "").byteLength };
      bytes.push(key.bytes);
      function deliver() {
        pending.delete(id);
        receiving = key;
        try {
          listener.call(this, event);
        } finally {
          receiving = undefined;
        }
      }
      const delivery = deliver.bind(this);
      if (!hold("reply", key, delivery)) delivery();
    }, ...args);
  };

  HTMLImageElement.prototype.decode = function () {
    if (!receiving || !this.matches("img.page-ink")) return decode.call(this);
    const key = receiving;
    images.set(this, key);
    if (forbidden.has(key.id)) forbiddenDecodes++;
    decoding++;
    countFlight();
    // Only the completion is gated. Firefox still runs the native decode.
    return decode.call(this).then(() => new Promise((resolve) => {
      if (!hold("decode", key, resolve)) resolve();
    })).finally(() => {
      decoding--;
    });
  };

  new MutationObserver((records) => {
    for (const record of records) {
      for (const node of record.addedNodes) {
        if (images.has(node)) {
          mounts++;
          if (forbidden.has(images.get(node).id)) staleMounts++;
        }
      }
    }
    const mounted = [...pages.querySelectorAll("img.page-ink")];
    maxMounted = Math.max(maxMounted, mounted.length);
    maxMountedSvgBytes = Math.max(maxMountedSvgBytes,
      mounted.reduce((sum, img) => sum + images.get(img).bytes, 0));
  }).observe(pages, { subtree: true, childList: true });

  const overlay = (index) => pages.querySelector(`svg[data-page="${index}"]`);
  const ink = (index) => {
    const img = overlay(index)?.previousElementSibling;
    return img?.matches("img.page-ink") && img.complete && img.naturalWidth ? img : null;
  };
  const probe = window.viewportProbe = {
    overlay, ink,
    beginLongDocument() {
      // The fixed startup sample initializes the worker, but is not part of
      // the long document's request, mount, or byte counts.
      if (pending.size || decoding) throw new Error("startup still has paint work in flight");
      bytes.length = 0;
      sent = mounts = maxMounted = maxMountedSvgBytes = maxPendingReplies = maxDecodes = maxObservedInFlight = 0;
    },
    state() {
      return {
        sent, mounts, maxMounted, maxMountedSvgBytes, maxPendingReplies, maxDecodes,
        maxObservedInFlight, pending: pending.size, decoding, staleMounts, forbiddenDecodes,
        held: held.map(({ release, ...key }) => key),
      };
    },
    svgSizes() {
      return { replies: bytes.length, min: Math.min(...bytes), max: Math.max(...bytes) };
    },
    gate(kind) {
      gate = kind;
    },
    release() {
      gate = undefined;
      for (const { release } of held.splice(0)) release();
    },
    // Report the first animation callback with the requested page in view and
    // decoded ink mounted. This may run before the browser paints the frame.
    measure(page, action, { replace = false } = {}) {
      const old = images.get(ink(page))?.id;
      const started = performance.now();
      probe.measurement = null;
      action();
      function inspect() {
        const img = ink(page);
        const rect = overlay(page)?.getBoundingClientRect();
        const key = images.get(img);
        if (key && (!replace || old !== key.id) && rect.top < innerHeight && rect.bottom > 0) {
          probe.measurement = {
            ms: performance.now() - started, width: rect.width, reusedMount: old === key.id, ...key,
          };
        } else {
          requestAnimationFrame(inspect);
        }
      }
      requestAnimationFrame(inspect);
    },
  };
})();
