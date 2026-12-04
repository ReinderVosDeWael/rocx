import init, { ExperimentalLayoutSession } from "./pkg/rocx.js";
import { matchesPageSnapshot } from "./page-presentation.mjs";
import { sourceSelection } from "./source-selection.mjs";

const pt = 64;
const fontSize = 13 * pt;
const docxFontSize = 12 * pt;
const sample = "working-text.docx";
const styled = "physical-font-sizes.docx";
const sections = "physical-next-page-sections.docx";
const columns = "physical-equal-columns-separator.docx";
const stories = "physical-default-page-stories.docx";
const storyvariants = "physical-variant-page-stories.docx";
const oddsection = "physical-odd-page-section.docx";
const numbered = "physical-decimal-lists.docx";
const tabled = "physical-fixed-grid-table.docx";
const spanned = "physical-horizontal-table-span.docx";
const tableheaders = "physical-repeated-table-headers.docx";
const verticalmerge = "physical-vertical-table-merge.docx";
const tablefragments = "physical-table-row-fragments.docx";
const colored = "physical-direct-run-colors.docx";
const linked = "physical-direct-hyperlink.docx";
const storyLinked = "physical-variant-story-links-linked.docx";
const pictureLinked = "physical-hyperlink-picture-linked.docx";
const bookmarked = "physical-bookmark-link.docx";
const pictured = "physical-inline-png.docx";
const jpeg = "physical-inline-jpeg.docx";
const underlined = "physical-direct-underlines.docx";
const footnoted = "physical-direct-footnote-long.docx";
const stackedNotes = "physical-multiple-footnotes.docx";
const bordered = "physical-page-borders.docx";
const directFaces = "physical-direct-faces-alt.docx";
// Opt in fixtures whose complete ink is supported. Keep the other rich
// layers on the reference painter instead of displaying partial SVG ink.
const svgSources = new Set([
  undefined, sample, styled, sections, columns, stories, storyvariants, oddsection,
  numbered, tabled, spanned, tableheaders, verticalmerge, tablefragments,
  colored, linked, bookmarked, underlined, bordered, pictured, jpeg, footnoted, stackedNotes,
  storyLinked, pictureLinked,
]);
const lineStride = 9;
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

function layoutSource({
  docx, sized, sectioned, equalColumns, pageStories, decimalLists, fixedGridTables,
  tableSpan, repeatedTableHeaders, verticalTableMerge, tableRowFragments,
  runColors, hyperlinks, bookmarkLinks, inlinePng, inlineJpeg, runUnderlines, footnotes, directFonts, pageBorders,
}) {
  if (pageBorders) return bordered;
  if (directFonts) return directFaces;
  if (footnotes === "stacked") return stackedNotes;
  if (footnotes) return footnoted;
  if (runUnderlines) return underlined;
  if (inlinePng) return pictured;
  if (inlineJpeg) return jpeg;
  if (hyperlinks === "story") return storyLinked;
  if (hyperlinks === "picture") return pictureLinked;
  if (hyperlinks) return linked;
  if (bookmarkLinks) return bookmarked;
  if (runColors) return colored;
  if (tableRowFragments) return tablefragments;
  if (verticalTableMerge) return verticalmerge;
  if (repeatedTableHeaders) return tableheaders;
  if (tableSpan) return spanned;
  if (fixedGridTables) return tabled;
  if (decimalLists) return numbered;
  if (pageStories === "variants") return storyvariants;
  if (pageStories === "odd-section") return oddsection;
  if (pageStories) return stories;
  if (equalColumns) return columns;
  if (sectioned) return sections;
  if (docx) return sized ? styled : sample;
}

async function loadFace(asset) {
  const [font, atlas] = await Promise.all([
    loadAsset(`./${asset}.ttf`, "arrayBuffer"),
    loadAsset(`./${asset}-atlas.json`, "json"),
  ]);
  const bytes = new Uint8Array(font);
  let fingerprint = 0x811c9dc5;
  for (const byte of bytes) fingerprint = Math.imul(fingerprint ^ byte, 0x01000193);
  if ((fingerprint >>> 0) !== atlas.fingerprint) {
    throw new Error(`${asset} atlas does not match the shaping font`);
  }
  return { bytes, atlas };
}

async function start() {
  const [{ bytes, atlas }] = await Promise.all([loadFace("font"), init()]);
  const session = new ExperimentalLayoutSession(bytes, fontSize);
  let docxSession;
  let directFontSession;
  let alternateAtlas;
  let current;
  let latestLayoutId = 0;
  let latestPointId = 0;
  let opening = false;
  let anchor;
  let focus;

  function release(state) {
    state?.snapshot?.free();
    state?.draft?.free();
    state?.opened?.free();
  }

  function postLayout(state, requestId, geometry) {
    const { snapshot, layoutId, source, edition, draft, opened } = state;
    const sourceParagraphs = state.sourceParagraphs = draft?.sourceParagraphs(snapshot);
    const transfer = [];
    const imageParts = new Map();
    // Paint gets only page-local rectangles. Actions query targets on demand.
    // Fixed text and working drafts do not admit hyperlinks.
    const linkPages = opened ? Array.from({ length: snapshot.pageCount }, (_, i) =>
      snapshot.pageLinks(i)?.map(({ rect }) => rect) ?? []) : [];
    // Bookmark navigation is explicit and separate from external link paint.
    // Export only unique, guarded destinations and their current page offsets.
    const bookmarkTargets = new Map();
    if (source === bookmarked) {
      for (const { target } of snapshot.bookmarkLinks()) {
        const { name, paragraph, start: offset } = target;
        if (bookmarkTargets.has(name)) continue;
        const caret = snapshot.caretBox({ paragraph, offset }, "downstream");
        if (!caret) throw new Error(`missing guarded bookmark destination ${name}`);
        bookmarkTargets.set(name, { name, page: caret.page, top: caret.top });
      }
    }
    // Only the direct-link sample has qualified the shared ink + link backdrop
    // combination. Don't drop markings if another rich source gains links.
    const renderer = svgSources.has(source) &&
      (source === linked || !linkPages.some((rects) => rects.length)) ? "svg" : "reference";
    function pack({ lines, glyphs, glyphSizes, rows }) {
      transfer.push(lines.buffer, glyphs.buffer, glyphSizes.buffer, rows.buffer);
      return { lines, glyphs, glyphSizes, rows };
    }

    const pages = Array.from({ length: snapshot.pageCount }, (_, i) => {
      const body = snapshot.page(i);
      const metrics = snapshot.pageMetrics(i);
      if (!metrics) throw new Error(`missing metrics for page ${i + 1}`);
      const linkRects = linkPages[i] ?? [];
      if (renderer === "svg") {
        // The demo's geometry smoke uses line/row positions as its hit oracle.
        // The image path needs no glyph buffers or other copied paint layers.
        const { index, lines, rows } = body;
        transfer.push(lines.buffer, rows.buffer);
        return { index, spec: metrics.spec, lines, rows, linkRects };
      }
      // Image placements are copied metadata; buffers are transferred once per internal part.
      const images = snapshot.pageImages(i) ?? [];
      for (const { part_name } of images) {
        if (imageParts.has(part_name)) continue;
        const paint = snapshot.imagePaint(part_name);
        if (!paint) throw new Error("missing internal media for a placed image");
        const [mimeType, bytes] = paint;
        imageParts.set(part_name, { mimeType, bytes });
        transfer.push(bytes.buffer);
      }
      // Other paint layers are copied JS data, not transferable geometry buffers.
      const page = {
        index: body.index, spec: metrics.spec, ...pack(body), listLabels: snapshot.pageListLabels(i),
        tableRows: snapshot.pageTableRows(i) ?? [],
        glyphColors: snapshot.pageGlyphColors(i),
        underlines: snapshot.pageUnderlines(i),
        footnotes: JSON.parse(snapshot.pageFootnotesJson(i) ?? "[]"),
        borders: snapshot.pageBorders(i) ?? [],
        linkRects,
        images,
        ellipses: snapshot.pageEllipses(i) ?? [],
        fractions: snapshot.pageFractions(i) ?? [],
        parityBlank: snapshot.isParityBlank(i),
      };
      if (source === directFaces) {
        // A body line's first packed word is its source paragraph index.
        const slots = new Uint8Array(body.lines.length / lineStride);
        for (let row = 0; row < slots.length; row++) {
          const slot = snapshot.paragraphFontSlot(body.lines[row * lineStride]);
          if (slot !== 0 && slot !== 1) throw new Error(`missing font slot for body row ${row}`);
          slots[row] = slot;
        }
        page.fontSlots = slots;
        transfer.push(slots.buffer);
      }
      if (opened) {
        for (const kind of ["header", "footer"]) {
          const story = snapshot.pageStory(i, kind);
          if (story) {
            const { partName, inherited, geometry, glyphColors } = story;
            page[kind] = { partName, inherited, geometry: pack(geometry), glyphColors };
          }
        }
      }
      return page;
    });
    self.postMessage({
      type: "layout", id: layoutId, requestId, revision: snapshot.revision, pages, source,
      editable: !!draft, edition, geometry, imageParts, renderer, sourceParagraphs,
      bookmarkTargets: [...bookmarkTargets.values()],
      ...(source === directFaces && { alternateAtlas }),
    }, transfer);
    return renderer;
  }

  // Prepare transferable geometry before releasing the previous opening.
  function publish(next) {
    try {
      next.renderer = postLayout(next);
    } catch (error) {
      release(next);
      throw error;
    }
    release(current);
    current = next;
    anchor = focus = undefined;
  }

  function openDocx(sourceBytes, layoutId, source) {
    const next = { layoutId, source };
    try {
      if (source === directFaces) {
        next.session = directFontSession;
        next.opened = directFontSession.openDirectFontPages(sourceBytes);
        next.snapshot = next.opened.geometry();
      } else {
        docxSession ??= new ExperimentalLayoutSession(bytes, docxFontSize);
        next.session = docxSession;
        if ([sections, columns, stories, storyvariants, oddsection, numbered, tabled, spanned, tableheaders, verticalmerge, tablefragments, colored, linked, storyLinked, pictureLinked, bookmarked, pictured, jpeg, underlined, footnoted, stackedNotes, bordered].includes(source)) {
          next.opened = docxSession.openSizedSectionPages(sourceBytes);
          next.snapshot = next.opened.geometry();
        } else {
          next.draft = source === styled
            ? docxSession.openSizedWorkingPages(sourceBytes, 2)
            : docxSession.openWorkingPages(sourceBytes, 0);
          next.edition = 0;
          next.snapshot = next.draft.geometry();
        }
      }
      return next;
    } catch (error) {
      release(next);
      throw error;
    }
  }

  function describe(snapshot, start, focus, sourceParagraphs) {
    return {
      focus: focus?.point,
      caret: focus && snapshot.caretBox(focus.point, focus.affinity),
      selection: start && focus ? snapshot.selectionRects(start.point, focus.point) : [],
      copyText: sourceSelection(sourceParagraphs, start?.point, focus?.point),
    };
  }

  // Wasm has already committed the mutation. If publishing unexpectedly
  // fails, stop rather than letting the UI operate on an outdated revision.
  function publishDraft(requestId, edition, caret) {
    const next = { ...current, edition, snapshot: undefined };
    try {
      const snapshot = next.snapshot = current.draft.geometry();
      const geometry = caret && describe(snapshot, caret, caret);
      postLayout(next, requestId, geometry);
    } catch (error) {
      next.snapshot?.free();
      release(current);
      current = undefined;
      self.postMessage({ type: "error", message: error.message });
      return;
    }
    current.snapshot.free();
    current = next;
    anchor = focus = caret;
  }

  function edit({ id, pointId, text, erase }) {
    if (!current.draft || !anchor || !focus || pointId !== latestPointId) {
      throw new Error("Select a caret or range in the current DOCX before applying an edit.");
    }
    const collapsed = samePoint(anchor, focus);
    const start = erase && collapsed ? eraseEndpoint(current.snapshot, focus, erase) : anchor;
    const caret = start && current.draft.apply(docxSession, start, focus, text);
    if (caret === undefined) {
      self.postMessage({
        type: "unchanged", id, layoutId: current.layoutId, revision: current.snapshot.revision,
      });
      return;
    }
    publishDraft(id, current.edition + 1, caret);
  }

  function navigate({ id, pointId, direction, extend }) {
    if (!current.draft || !anchor || !focus || pointId !== latestPointId) {
      throw new Error("Select a caret or range in the current DOCX before moving the caret.");
    }
    const { snapshot, layoutId } = current;
    if (!extend && !samePoint(anchor, focus) && (direction === "left" || direction === "right")) {
      const a = anchor.point;
      const b = focus.point;
      const anchorFirst = a.paragraph < b.paragraph || a.paragraph === b.paragraph && a.offset < b.offset;
      if (anchorFirst === (direction === "left")) focus = anchor;
    } else {
      focus = snapshot.moveCaret(focus, direction) ?? focus;
    }
    if (!extend) anchor = focus;
    self.postMessage({
      type: "navigation", id, layoutId, revision: snapshot.revision,
      ...describe(snapshot, anchor, focus, current.sourceParagraphs),
    });
  }

  function renderPage({ id, page }, snapshot, layoutId) {
    const reply = { type: "page-svg", id, page, layoutId, revision: snapshot.revision };
    try {
      const svg = current.session.paintPageSvg(snapshot, page);
      self.postMessage({ ...reply, svg });
    } catch (error) {
      self.postMessage({ ...reply, error: `${error.name}: ${error.message}` });
    }
  }

  function linkActions({ id, page, layoutId, revision }, snapshot) {
    const actions = new Map();
    const add = (kind, target) => {
      if (target !== undefined) actions.set(JSON.stringify([kind, target]), { kind, target });
    };
    for (const { target } of snapshot.pageLinks(page) ?? []) add("Body text", target);
    for (const { link_target } of snapshot.pageImages(page) ?? []) add("Picture", link_target);
    for (const [role, label] of [["header", "Header"], ["footer", "Footer"]]) {
      for (const { target } of snapshot.pageStory(page, role)?.links ?? []) add(label, target);
    }
    self.postMessage({ type: "link-actions", id, page, layoutId, revision, actions: [...actions.values()] });
  }

  self.onmessage = async ({ data }) => {
    try {
      if (data.type === "layout") {
        if (data.id <= latestLayoutId) return;
        latestLayoutId = data.id;
        opening = true;
        const source = layoutSource(data);
        if (source) {
          const [docx, face] = await Promise.all([
            loadAsset(`./${source}`, "arrayBuffer"),
            source === directFaces && !directFontSession ? loadFace("alternate-font") : undefined,
          ]);
          if (data.id !== latestLayoutId) return;
          if (face) {
            directFontSession = ExperimentalLayoutSession.withDirectFonts(
              "Layout Primary", bytes, "Layout Alternate", face.bytes, docxFontSize,
            );
            alternateAtlas = face.atlas;
          }
          publish(openDocx(new Uint8Array(docx), data.id, source));
        } else {
          const text = paragraphs.slice();
          if (data.alternate) text[0] += " — second edition";
          publish({ snapshot: session.layoutPages(text, spec), layoutId: data.id, session });
        }
        return;
      }

      const { snapshot, layoutId } = current ?? {};
      if (opening || !snapshot || data.layoutId !== layoutId ||
          data.revision !== snapshot.revision) return;
      if (data.type === "render-page") {
        if (current.renderer === "svg" && matchesPageSnapshot({
          layoutId, revision: snapshot.revision, pageCount: snapshot.pageCount,
        }, data)) renderPage(data, snapshot, layoutId);
        return;
      }
      if (data.type === "link-actions") {
        if (current.opened && matchesPageSnapshot({
          layoutId, revision: snapshot.revision, pageCount: snapshot.pageCount,
        }, data)) linkActions(data, snapshot);
        return;
      }
      if (data.type === "edit") {
        edit(data);
        return;
      }
      if (data.type === "navigate") {
        navigate(data);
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
        ...describe(snapshot, anchor, focus, current.sourceParagraphs),
      });
    } catch (error) {
      if (data.type === "layout" && data.id !== latestLayoutId) return;
      self.postMessage({
        type: "error", id: data.id, request: data.type, layoutId: data.layoutId,
        revision: data.revision,
        source: data.type === "layout" ? layoutSource(data) : current?.source,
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
import { eraseEndpoint, samePoint } from "./editor-keys.mjs";
