import init, { ExperimentalLayoutSession } from "./pkg/rocx.js";

const pt = 64;
const fontSize = 13 * pt;
const docxFontSize = 12 * pt;
const sample = "working-text.docx";
const styled = "physical-font-sizes.docx";
const spec = {
  width: 350 * pt, height: 190 * pt,
  left: 30 * pt, right: 30 * pt, top: 24 * pt, bottom: 24 * pt,
  spaceBefore: 0, spaceAfter: 8 * pt,
};
const paragraphs = [
  "Office hours in the rocx layout lab",
  "Click this paragraph to place a caret, or drag across rows and pages to select text. The browser paints the glyphs, but Wasm decides where each glyph and caret belongs.",
  "Try the ffi in office, the combining accent in cafe\u0301, or this smile 😀. The scalar offset shown below the controls is not a JavaScript string index.",
  "The same pinned font supplies both the shaping data and these outlines. Even when the page is scaled to fit your screen, clicks still map to its original coordinates.",
  "Changing the sample submits a new revision to the same layout session. It clears the previous selection instead of reusing stale geometry.",
];

async function loadAsset(name, method) {
  const response = await fetch(new URL(name, import.meta.url));
  if (!response.ok) throw new Error(`${name}: HTTP ${response.status}`);
  return response[method]();
}

async function start() {
  const [font, atlas] = await Promise.all([
    loadAsset("./font.ttf", "arrayBuffer"),
    loadAsset("./font-atlas.json", "json"),
    init(),
  ]);
  const bytes = new Uint8Array(font);
  let fingerprint = 0x811c9dc5;
  for (const byte of bytes) fingerprint = Math.imul(fingerprint ^ byte, 0x01000193);
  if ((fingerprint >>> 0) !== atlas.fingerprint) {
    throw new Error("font atlas does not match the shaping font");
  }
  const session = new ExperimentalLayoutSession(bytes, fontSize);
  let docxSession;
  let current;
  let latestLayoutId = 0;
  let latestPointId = 0;
  let opening = false;
  let anchor;
  let focus;

  function release(state) {
    state?.snapshot?.free();
    state?.draft?.free();
  }

  function postLayout({ snapshot, layoutId, spec, source, edition }, requestId, geometry) {
    const pages = Array.from({ length: snapshot.pageCount }, (_, i) => {
      const { index, lines, glyphs, glyphSizes, rows } = snapshot.page(i);
      return { index, lines, glyphs, glyphSizes, rows };
    });
    const transfer = pages.flatMap(({ lines, glyphs, glyphSizes, rows }) => [
      lines.buffer, glyphs.buffer, glyphSizes.buffer, rows.buffer,
    ]);
    self.postMessage({
      type: "layout", id: layoutId, requestId, revision: snapshot.revision, pages, spec, source,
      edition, geometry,
    }, transfer);
  }

  // Prepare transferable geometry before releasing the previous opening.
  function publish(next) {
    try {
      postLayout(next);
    } catch (error) {
      release(next);
      throw error;
    }
    release(current);
    current = next;
    anchor = focus = undefined;
  }

  function openDocx(sourceBytes, layoutId, sized) {
    docxSession ??= new ExperimentalLayoutSession(bytes, docxFontSize);
    const draft = sized
      ? docxSession.openSizedWorkingPages(sourceBytes, 2)
      : docxSession.openWorkingPages(sourceBytes, 0);
    const next = { draft, layoutId, source: sized ? styled : sample, edition: 0 };
    try {
      next.spec = draft.spec;
      next.snapshot = draft.geometry();
      return next;
    } catch (error) {
      release(next);
      throw error;
    }
  }

  function describe(snapshot, start, focus) {
    return {
      focus: focus?.point,
      caret: focus && snapshot.caretBox(focus.point, focus.affinity),
      selection: start && focus ? snapshot.selectionRects(start.point, focus.point) : [],
    };
  }

  // Wasm has already committed the mutation. If publishing unexpectedly
  // fails, stop rather than letting the UI operate on an outdated revision.
  function publishDraft(requestId, edition, caret) {
    let snapshot;
    try {
      snapshot = current.draft.geometry();
      const geometry = caret && describe(snapshot, caret, caret);
      postLayout({ ...current, snapshot, edition }, requestId, geometry);
    } catch (error) {
      snapshot?.free();
      release(current);
      current = undefined;
      self.postMessage({ type: "error", message: error.message });
      return;
    }
    current.snapshot.free();
    current = { ...current, snapshot, edition };
    anchor = focus = caret;
  }

  function edit({ id, pointId, text }) {
    if (!current.draft || !anchor || !focus || pointId !== latestPointId) {
      throw new Error("Select a caret or range in the current DOCX before applying an edit.");
    }
    const caret = current.draft.apply(docxSession, anchor, focus, text);
    if (caret === undefined) {
      self.postMessage({
        type: "unchanged", id, layoutId: current.layoutId, revision: current.snapshot.revision,
      });
      return;
    }
    publishDraft(id, current.edition + 1, caret);
  }

  self.onmessage = async ({ data }) => {
    try {
      if (data.type === "layout") {
        if (data.id <= latestLayoutId) return;
        latestLayoutId = data.id;
        opening = true;
        if (data.docx) {
          const sourceBytes = new Uint8Array(await loadAsset(
            `./${data.sized ? styled : sample}`, "arrayBuffer",
          ));
          if (data.id === latestLayoutId) publish(openDocx(sourceBytes, data.id, data.sized));
        } else {
          const text = paragraphs.slice();
          if (data.alternate) text[0] += " — second edition";
          publish({ snapshot: session.layoutPages(text, spec), layoutId: data.id, spec });
        }
        return;
      }

      const { snapshot, layoutId } = current ?? {};
      if (opening || !snapshot || data.layoutId !== layoutId ||
          data.revision !== snapshot.revision) return;
      if (data.type === "edit") {
        edit(data);
        return;
      }
      if (data.type === "cancel" && current.draft) {
        current.draft.cancel(docxSession, snapshot);
        publishDraft(data.id, 0);
        return;
      }
      if (data.type === "download" && current.draft) {
        const bytes = current.draft.exportDocx(snapshot);
        self.postMessage({
          type: "download", id: data.id, layoutId, revision: snapshot.revision, bytes,
        }, [bytes.buffer]);
        return;
      }
      if (data.type !== "point" || data.id <= latestPointId) return;
      latestPointId = data.id;

      const hit = snapshot.hitPosition(data.page, data.x, data.y);
      if (data.begin) anchor = hit;
      if (data.begin || (anchor && hit)) focus = hit;
      self.postMessage({
        type: "point", id: data.id, layoutId, revision: snapshot.revision,
        ...describe(snapshot, anchor, focus),
      });
    } catch (error) {
      if (data.type === "layout" && data.id !== latestLayoutId) return;
      self.postMessage({
        type: "error", id: data.id, request: data.type, layoutId: data.layoutId,
        revision: data.revision,
        source: data.type === "layout" && data.docx
          ? (data.sized ? styled : sample) : current?.source,
        focus: data.type === "edit" ? focus?.point : undefined,
        message: error.message,
      });
    } finally {
      if (data.type === "layout" && data.id === latestLayoutId) opening = false;
    }
  };
  self.postMessage({ type: "ready", atlas });
}

start().catch((error) => self.postMessage({ type: "error", message: error.message }));
