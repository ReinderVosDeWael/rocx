import { PageViewport, viewportToPage, watchPageViewport } from "./page-presentation.mjs";
import { editorKey } from "./editor-keys.mjs";

const pages = document.querySelector("#pages");
const editingSurface = document.querySelector("#editing-surface");
const nativeInput = document.querySelector("#native-input");
const sourceText = document.querySelector("#source-text");
const sourceParagraphs = document.querySelector("#source-paragraphs");
const change = document.querySelector("#change");
const open = document.querySelector("#open");
const styled = document.querySelector("#styled");
const sections = document.querySelector("#sections");
const columns = document.querySelector("#columns");
const stories = document.querySelector("#stories");
const storyvariants = document.querySelector("#storyvariants");
const oddsection = document.querySelector("#oddsection");
const numbered = document.querySelector("#numbered");
const tabled = document.querySelector("#tabled");
const spanned = document.querySelector("#spanned");
const tableheaders = document.querySelector("#tableheaders");
const verticalmerge = document.querySelector("#verticalmerge");
const tablefragments = document.querySelector("#tablefragments");
const colored = document.querySelector("#colored");
const linked = document.querySelector("#linked");
const storyLinked = document.querySelector("#story-linked");
const pictureLinked = document.querySelector("#picture-linked");
const externalLinks = document.querySelector("#external-links");
const linkPage = document.querySelector("#link-page");
const showLinkActions = document.querySelector("#show-link-actions");
const linkActions = document.querySelector("#link-actions");
const linkActionsStatus = document.querySelector("#link-actions-status");
const bookmarked = document.querySelector("#bookmarked");
const bookmarkNavigation = document.querySelector("#bookmark-navigation");
const bookmarkTargets = document.querySelector("#bookmark-targets");
const bookmarkStatus = document.querySelector("#bookmark-status");
const pictured = document.querySelector("#pictured");
const jpeg = document.querySelector("#jpeg");
const underlined = document.querySelector("#underlined");
const footnoted = document.querySelector("#footnoted");
const bordered = document.querySelector("#bordered");
const directfonts = document.querySelector("#directfonts");
const layoutButtons = [change, open, styled, sections, columns, stories, storyvariants, oddsection, numbered, tabled, spanned, tableheaders, verticalmerge, tablefragments, colored, linked, storyLinked, pictureLinked, bookmarked, pictured, jpeg, underlined, footnoted, bordered, directfonts];
const editor = document.querySelector("#editor");
const replace = document.querySelector("#replacement");
const apply = document.querySelector("#apply");
const cancel = document.querySelector("#cancel");
const download = document.querySelector("#download");
const status = document.querySelector("#status");
const diagnostic = document.querySelector("#diagnostic");
const worker = new Worker(new URL("./layout-worker.mjs", import.meta.url), { type: "module" });
const svgNS = "http://www.w3.org/2000/svg";

let atlas;
let views = [];
let alternate = false;
let requestId = 0;
let current;
let pending;
let unpaintedLayout;
let pendingDownload;
let linkRequest;
let pointId = 0;
let picked;
let selectedText;
let pointer;
let awaitingPoint;
let caretLine;
let composing = false;
let compositionCommit;
const inputQueue = [];

const presentation = new PageViewport({
  send: (request) => worker.postMessage(request),
  async prepare(markup) {
    // Use SVG image mode, not inline markup; never insert the painter's nodes.
    const image = document.createElement("img");
    image.alt = "";
    image.className = "page-ink";
    image.draggable = false;
    image.src = `data:image/svg+xml,${encodeURIComponent(markup)}`;
    await image.decode();
    return image;
  },
  mount(image, { page }) {
    const view = views[page];
    view.root.before(image);
    view.image = image;
    return () => {
      image.remove();
      view.image = undefined;
    };
  },
});

function refreshPageViewport() {
  presentation.update((index) => views[index].frame.getBoundingClientRect(), window.innerHeight);
}
watchPageViewport(pages, refreshPageViewport);

function svg(tag, attributes = {}) {
  const node = document.createElementNS(svgNS, tag);
  for (const [name, value] of Object.entries(attributes)) node.setAttribute(name, value);
  return node;
}

function paintGlyphs({ lines, glyphs, glyphSizes, rows, fontSlots }, ink, paintGlyph, colors = []) {
  const lineStride = 9, rowStride = 6, glyphStride = 5;
  const fills = new Map();
  for (const { row, start, end, rgb } of colors) {
    const first = lines[row * lineStride + 5];
    const fill = `rgb(${rgb.join(",")})`;
    for (let glyph = first + start; glyph < first + end; glyph++) fills.set(glyph, fill);
  }
  for (let i = 0; i < lines.length / lineStride; i++) {
    const first = lines[i * lineStride + 5];
    const count = lines[i * lineStride + 6];
    const x = rows[i * rowStride + 2];
    const baseline = rows[i * rowStride + 4];
    for (let glyph = first; glyph < first + count; glyph++) {
      const j = glyph * glyphStride;
      // The wire stores signed glyph positions in Uint32Array words.
      paintGlyph(ink, glyphs[j], x + (glyphs[j + 1] | 0),
        baseline + (glyphs[j + 2] | 0), glyphSizes[glyph], fills.get(glyph), fontSlots?.[i]);
    }
  }
}

function paintTableRows(tableRows, paintGlyph) {
  const ink = svg("g", { "pointer-events": "none" });
  for (const { body_index, row, fragment_start, fragment_end, cells, repeated_header } of tableRows) {
    const attrs = {
      "data-table-row": row, "data-body-index": body_index,
      "data-fragment-start": fragment_start, "data-fragment-end": fragment_end,
    };
    if (repeated_header) attrs["data-repeated-header"] = "true";
    const tableRow = svg("g", attrs);
    for (const [index, { rows, lines, row_span }] of cells.entries()) {
      const cell = svg("g", { "data-table-cell": index });
      if (row_span !== undefined && row_span !== 1) cell.setAttribute("data-table-row-span", row_span);
      // Paint only the fragment's placed cell rows, already in page-local coordinates.
      for (const { line, x, baseline } of rows) {
        for (const glyph of lines[line].glyphs) {
          paintGlyph(cell, glyph.id, x + glyph.x, baseline + glyph.y, glyph.font_size);
        }
      }
      tableRow.append(cell);
    }
    ink.append(tableRow);
  }
  return ink;
}

function imageDataUrl({ mimeType, bytes }) {
  if (!["image/png", "image/jpeg", "image/gif", "image/bmp"].includes(mimeType)) {
    throw new Error("unexpected inline image media type");
  }
  // The worker supplies only validated internal media. Bound each argument list
  // and align chunks to three bytes so only the final chunk can have padding.
  const chunkSize = 12 * 1024;
  let href = `data:${mimeType};base64,`;
  for (let start = 0; start < bytes.length; start += chunkSize) {
    href += btoa(String.fromCharCode(...bytes.subarray(start, start + chunkSize)));
  }
  return href;
}

function paintPageBorders(root, borders, behind) {
  const edges = borders?.filter((edge) => edge.behind === behind);
  if (!edges?.length) return;
  const layer = svg("g", {
    "data-page-borders": behind ? "back" : "front", "pointer-events": "none", "aria-hidden": "true",
  });
  for (const { side, style, left, right, top, bottom, rgb } of edges) {
    const color = `rgb(${rgb.join(",")})`;
    const attrs = { "data-page-border": side };
    if (style === "single") {
      layer.append(svg("rect", {
        ...attrs, x: left, y: top, width: right - left, height: bottom - top, fill: color,
      }));
    } else {
      const vertical = side === "left" || side === "right";
      const thickness = vertical ? right - left : bottom - top;
      const center = vertical ? left + thickness / 2 : top + thickness / 2;
      layer.append(svg("line", {
        ...attrs,
        x1: vertical ? center : left, y1: vertical ? top : center,
        x2: vertical ? center : right, y2: vertical ? bottom : center,
        stroke: color, "stroke-width": thickness, "stroke-linecap": "butt",
        "stroke-dasharray": `${3 * thickness} ${2 * thickness}`,
      }));
    }
  }
  root.append(layer);
}

function paintLinkRegions(root, rects) {
  if (!rects?.length) return;
  const links = svg("g", { "data-link-regions": "", "pointer-events": "none", "aria-hidden": "true" });
  for (const { left, right, top, bottom } of rects) {
    links.append(svg("rect", {
      class: "link-region", x: left, y: top, width: right - left, height: bottom - top,
    }));
  }
  root.append(links);
}

function renderPage(page, source, imageUrls, alternateAtlas) {
  const { index, spec: { width, height } } = page;
  const root = svg("svg", {
    class: source ? "page docx" : "page", "data-page": index, viewBox: `0 0 ${width} ${height}`,
    role: "img", "aria-label": `Layout page ${index + 1}`, "data-page-renderer": "reference",
  });
  if (page.parityBlank) root.setAttribute("data-parity-blank", "true");
  const defs = svg("defs");
  const highlight = svg("g");
  const ink = svg("g");
  const cursor = svg("g");
  root.append(defs);
  paintPageBorders(root, page.borders, true);
  paintLinkRegions(root, page.linkRects);
  root.append(highlight, ink);

  // Glyph IDs are local to a face. All ink layers still share the page's defs.
  const atlases = [atlas, alternateAtlas];
  const defined = new Set();
  function paintGlyph(layer, id, x, y, size, fill, slot = 0) {
    const face = atlases[slot];
    const path = face?.paths[id];
    if (path === undefined) throw new Error(`missing glyph outline ${id} in font slot ${slot}`);
    if (!path) return; // e.g. space
    const name = alternateAtlas ? `page-${index}-face-${slot}-glyph-${id}` : `page-${index}-glyph-${id}`;
    if (!defined.has(name)) {
      defs.append(svg("path", { id: name, d: path }));
      defined.add(name);
    }
    const scale = size / face.unitsPerEm;
    // Only the font outline needs its y axis flipped.
    const attrs = {
      href: `#${name}`, transform: `translate(${x} ${y}) scale(${scale} ${-scale})`,
    };
    if (fill !== undefined) attrs.fill = fill;
    if (alternateAtlas) attrs["data-font-slot"] = slot;
    layer.append(svg("use", attrs));
  }

  paintGlyphs(page, ink, paintGlyph, page.glyphColors);
  for (const { left, right, top, thickness, rgb } of page.underlines) {
    const attrs = {
      "data-underline": "", "pointer-events": "none",
      x: left, y: top, width: right - left, height: thickness,
    };
    if (rgb) attrs.fill = `rgb(${rgb.join(",")})`;
    ink.append(svg("rect", attrs));
  }
  for (const note of page.footnotes ?? []) {
    const group = svg("g", { "data-footnote": note.source_id, "pointer-events": "none" });
    const paint = (line, x, baseline) => {
      for (const glyph of line.glyphs) {
        paintGlyph(group, glyph.id, x + glyph.x, baseline + glyph.y, glyph.font_size);
      }
    };
    paint(note.marker[0], note.marker_x, note.marker_baseline);
    for (const row of note.story.rows) {
      paint(note.story.layout.paragraphs[row.paragraph][row.line], row.x, row.baseline);
    }
    root.append(group);
  }
  for (const kind of ["header", "footer"]) {
    const story = page[kind];
    if (!story) continue;
    const marginInk = svg("g", {
      "data-story": kind, "data-part-name": story.partName, "data-inherited": story.inherited,
      "pointer-events": "none",
    });
    paintGlyphs(story.geometry, marginInk, paintGlyph, story.glyphColors);
    root.append(marginInk);
  }
  if (page.listLabels.length) {
    const labelInk = svg("g", { "pointer-events": "none" });
    for (const { paragraph, text, x, baseline, glyphs } of page.listLabels) {
      const label = svg("g", { "data-list-label": text, "data-paragraph": paragraph });
      for (const glyph of glyphs) {
        paintGlyph(label, glyph.id, x + glyph.x, baseline + glyph.y, glyph.fontSize);
      }
      labelInk.append(label);
    }
    root.append(labelInk);
  }
  if (page.tableRows.length) root.append(paintTableRows(page.tableRows, paintGlyph));
  for (const { body_index, x, top, width, numerator, denominator, rule_top, rule_thickness } of page.fractions ?? []) {
    const group = svg("g", { "data-fraction": body_index, "pointer-events": "none", fill: "black" });
    for (const operand of [numerator, denominator]) {
      for (const glyph of operand.glyphs) {
        paintGlyph(group, glyph.id, x + operand.x + glyph.x, top + operand.baseline + glyph.y, glyph.font_size);
      }
    }
    group.append(svg("rect", { x, y: top + rule_top, width, height: rule_thickness }));
    root.append(group);
  }
  for (const { body_index, part_name, x, top, width, height, crop, flip_horizontal, flip_vertical, rotation_degrees } of page.images) {
    const href = imageUrls.get(part_name);
    if (!href) throw new Error("missing paint data for a placed image");
    if (crop) {
      const [l, t, r, b] = crop;
      const viewport = svg("svg", {
        "data-body-index": body_index, "pointer-events": "none", overflow: "hidden",
        x, y: top, width, height, preserveAspectRatio: "none",
        viewBox: `${l} ${t} ${100000 - l - r} ${100000 - t - b}`,
      });
      viewport.append(svg("image", {
        x: 0, y: 0, width: 100000, height: 100000, href, preserveAspectRatio: "none",
      }));
      root.append(viewport);
      continue;
    }
    const flip = flip_horizontal || flip_vertical;
    const rotate = rotation_degrees !== undefined && rotation_degrees !== 0;
    const transform = rotate ? {
      transform: `translate(${rotation_degrees === 270 ? x : x + width} ${rotation_degrees === 90 ? top : top + height}) rotate(${rotation_degrees})`,
    } : flip ? {
      transform: `translate(${flip_horizontal ? x + width : x} ${flip_vertical ? top + height : top}) scale(${flip_horizontal ? -1 : 1} ${flip_vertical ? -1 : 1})`,
    } : {};
    root.append(svg("image", {
      "data-body-index": body_index, "pointer-events": "none",
      x: flip || rotate ? 0 : x, y: flip || rotate ? 0 : top, width, height, href, preserveAspectRatio: "none", ...transform,
    }));
  }
  for (const { body_index, rgb, x, top, width, height } of page.ellipses ?? []) {
    root.append(svg("ellipse", {
      "data-body-index": body_index, "pointer-events": "none",
      cx: x + width / 2, cy: top + height / 2, rx: width / 2, ry: height / 2,
      fill: `rgb(${rgb.join(",")})`,
    }));
  }
  paintPageBorders(root, page.borders, false);
  root.append(cursor);
  return { root, highlight, cursor };
}

function imagePage({ index, spec, linkRects }, source) {
  const { width, height } = spec;
  const frame = document.createElement("div");
  frame.className = source ? "page-frame docx" : "page-frame";
  const root = svg("svg", {
    class: source ? "page docx" : "page", "data-page": index, viewBox: `0 0 ${width} ${height}`,
    width, height, // Keep the intrinsic aspect ratio before and after ink is mounted.
    role: "img", "aria-label": `Layout page ${index + 1}`, "data-page-renderer": "svg",
  });
  if (linkRects?.length) {
    frame.className += " has-link-regions";
    const backdrop = svg("svg", {
      class: "page-links", viewBox: `0 0 ${width} ${height}`,
      "pointer-events": "none", "aria-hidden": "true",
    });
    paintLinkRegions(backdrop, linkRects);
    frame.append(backdrop);
  }
  const highlight = svg("g");
  const cursor = svg("g");
  root.append(highlight, cursor);
  frame.append(root);
  return { root, frame, spec, highlight, cursor };
}

function sourceStatus() {
  const { source, editable, edition, revision } = current;
  const state = editable ? (edition ? `draft ${edition}` : "original") : "read-only";
  const label = source ? `${source} · ${state} · ` : "";
  return `${label}Revision ${revision}`;
}

function syncEditor() {
  if (current) {
    for (const button of layoutButtons) button.disabled = !!pending && pending.type !== "layout";
  }
  editor.hidden = !current?.editable;
  nativeInput.disabled = editor.hidden;
  nativeInput.tabIndex = picked ? 0 : -1;
  apply.disabled = editor.hidden || !!pending || pointer !== undefined || !picked || composing;
  cancel.disabled = editor.hidden || !!pending || pointer !== undefined;
  download.disabled = editor.hidden || !!pending || !!pendingDownload;
  bookmarkNavigation.disabled = !current || !!pending;
  externalLinks.disabled = !current?.source || !!current.editable || !!pending;
}

function positionInput() {
  const rect = caretLine?.getBoundingClientRect();
  const surface = editingSurface.getBoundingClientRect();
  if (rect && surface.width && surface.height) {
    nativeInput.style.left = `${100 * (rect.left - surface.left) / surface.width}%`;
    nativeInput.style.top = `${100 * (rect.top - surface.top) / surface.height}%`;
    nativeInput.style.height = `${100 * rect.height / surface.height}%`;
  } else {
    nativeInput.style.left = nativeInput.style.top = nativeInput.style.height = "";
  }
}
new ResizeObserver(positionInput).observe(editingSurface);

function showGeometry({ caret, focus, selection, copyText }) {
  for (const { cursor, highlight } of views) {
    cursor.replaceChildren();
    highlight.replaceChildren();
  }
  for (const { page, left, right, top, bottom } of selection ?? []) {
    views[page].highlight.append(svg("rect", {
      class: "selection", x: left, y: top, width: right - left, height: bottom - top,
    }));
  }
  caretLine = undefined;
  if (caret) {
    caretLine = svg("line", {
      class: "caret", x1: caret.x, x2: caret.x, y1: caret.top, y2: caret.bottom,
    });
    views[caret.page].cursor.append(caretLine);
  }
  positionInput();
  picked = focus;
  selectedText = copyText;
  status.textContent = focus
    ? `${sourceStatus()} · paragraph ${focus.paragraph + 1} · scalar offset ${focus.offset}`
    : `${sourceStatus()} · no text hit`;
  syncEditor();
}

function requestLayout({
  docx = false, sized = false, sectioned = false, equalColumns = false, pageStories = false, decimalLists = false,
  fixedGridTables = false,
  tableSpan = false,
  repeatedTableHeaders = false,
  verticalTableMerge = false,
  tableRowFragments = false,
  runColors = false,
  hyperlinks = false,
  bookmarkLinks = false,
  inlinePng = false,
  inlineJpeg = false,
  runUnderlines = false,
  footnotes = false,
  pageBorders = false,
  directFonts = false,
} = {}) {
  if (pointer !== undefined && pages.hasPointerCapture(pointer)) {
    pages.releasePointerCapture(pointer);
  }
  pointer = undefined;
  awaitingPoint = undefined;
  inputQueue.length = 0;
  resetNativeInput();
  nativeInput.blur();
  pending = { type: "layout", id: ++requestId };
  clearLinkActions();
  presentation.setSnapshot();
  diagnostic.textContent = "";
  syncEditor();
  worker.postMessage({
    ...pending, docx, sized, sectioned, equalColumns, pageStories, decimalLists, fixedGridTables, tableSpan,
    repeatedTableHeaders, verticalTableMerge, tableRowFragments,
    runColors, hyperlinks, bookmarkLinks, inlinePng, inlineJpeg, runUnderlines, footnotes, directFonts, pageBorders, alternate,
  });
}

function fail(message) {
  status.textContent = `Layout demo error: ${message}`;
  for (const button of layoutButtons) button.disabled = true;
  current = undefined;
  inputQueue.length = 0;
  resetNativeInput();
  presentation.setSnapshot();
  showSourceText();
  showBookmarkTargets();
  clearLinkActions();
  externalLinks.hidden = true;
  unpaintedLayout = pendingDownload = undefined;
  syncEditor();
  worker.terminate();
}

function isCurrent({ layoutId, revision }) {
  return current?.id === layoutId && current?.revision === revision;
}

function matchesDownload({ id, layoutId, revision }) {
  return pendingDownload && pendingDownload.id === id && pendingDownload.layoutId === layoutId &&
    pendingDownload.revision === revision;
}

function showSourceText(paragraphs) {
  sourceText.hidden = !paragraphs;
  // The source region replaces the ink in the reading order, not the
  // native input control, which stays beside the pages in the DOM.
  pages.setAttribute("aria-hidden", !!paragraphs);
  sourceParagraphs.replaceChildren(...(paragraphs ?? []).map((text) => {
    const node = document.createElement("p");
    node.textContent = text;
    return node;
  }));
}

function showBookmarkTargets(targets = [], layoutId, revision) {
  bookmarkStatus.textContent = "";
  bookmarkNavigation.hidden = targets.length === 0;
  bookmarkTargets.replaceChildren(...targets.map(({ name, page, top }) => {
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = `Go to ${name}`;
    button.addEventListener("click", () => {
      if (pending || !isCurrent({ layoutId, revision })) return;
      const { root } = views[page];
      root.setAttribute("tabindex", "-1");
      root.focus({ preventScroll: true });
      const { y } = new DOMPoint(0, top).matrixTransform(root.getScreenCTM());
      window.scrollBy(0, y - window.innerHeight / 2);
      bookmarkStatus.textContent = `${name} · page ${page + 1}`;
    });
    return button;
  }));
}

function clearLinkActions(message = "") {
  linkRequest = undefined;
  linkActions.replaceChildren();
  linkActionsStatus.textContent = message;
}

function matchesLinkRequest(data) {
  return !pending && isCurrent(data) && linkRequest && linkRequest.id === data.id;
}

function showExternalActions(data) {
  const request = linkRequest;
  const buttons = [];
  for (const { kind, target } of data.actions) {
    if (typeof target !== "string" || !/^https?:\/\//i.test(target)) continue;
    let url;
    try { url = new URL(target); } catch { continue; }
    if (!["https:", "http:"].includes(url.protocol) || url.username || url.password) continue;
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = `${kind}: ${url.href}`;
    button.addEventListener("click", (event) => {
      if (event?.isTrusted && linkRequest === request && matchesLinkRequest(data)) {
        window.open(url.href, "_blank", "noopener,noreferrer");
      }
    });
    buttons.push(button);
  }
  linkActions.replaceChildren(...buttons);
  linkActionsStatus.textContent = buttons.length
    ? `${buttons.length} external destination${buttons.length === 1 ? "" : "s"} on page ${data.page + 1}.`
    : `No supported external links on page ${data.page + 1}.`;
}

function paintLayout(data) {
  if (data.renderer === "svg") {
    views = data.pages.map((page) => imagePage(page, data.source));
  } else if (data.renderer === "reference") {
    const imageUrls = new Map();
    for (const [part, media] of data.imageParts) imageUrls.set(part, imageDataUrl(media));
    views = data.pages.map((page) => renderPage(page, data.source, imageUrls, data.alternateAtlas));
  } else {
    throw new Error("missing or unknown layout renderer");
  }
  pages.replaceChildren(...views.map(({ root, frame }) => frame ?? root));
  showSourceText(data.sourceParagraphs);
  const { id, revision, source, editable, edition } = data;
  current = { id, revision, source, editable, edition };
  clearLinkActions();
  externalLinks.hidden = !source || !!editable;
  linkPage.value = "1";
  linkPage.max = String(views.length);
  showBookmarkTargets(data.bookmarkTargets, id, revision);
  pages.dataset.revision = revision;
  status.textContent = `${sourceStatus()} · ${views.length} pages`;
  unpaintedLayout = pending = picked = selectedText = undefined;
  replace.value = "";
  if (data.geometry) showGeometry(data.geometry);
  else {
    caretLine = undefined;
    positionInput();
    syncEditor();
  }
  resumePagePresentation();
  sendNextInput();
}

function resumePagePresentation() {
  presentation.setSnapshot(current && {
    layoutId: current.id, revision: current.revision, pageCount: views[0]?.frame ? views.length : 0,
  });
  refreshPageViewport();
}

function showDiagnostic({ source, focus, message }) {
  const location = focus ? ` · paragraph ${focus.paragraph + 1}, scalar offset ${focus.offset}` : "";
  diagnostic.textContent = `${source ?? "Fixed sample"}${location} — ${message}`;
}

function downloadDocx(bytes) {
  const url = URL.createObjectURL(new Blob([bytes], {
    type: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
  }));
  const link = document.createElement("a");
  link.href = url;
  link.download = "working-text-draft.docx";
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 30_000);
}

worker.addEventListener("error", (event) => fail(event.message));
worker.addEventListener("message", ({ data }) => {
  try {
    if (data.type === "ready") {
      atlas = data.atlas;
      for (const button of layoutButtons) button.disabled = false;
      requestLayout();
    } else if (data.type === "layout") {
      if (pending?.type === "layout" && data.requestId === undefined) {
        if (data.id === pending.id) {
          paintLayout(data);
        } else if (data.id < pending.id && data.id > (unpaintedLayout?.id ?? current?.id ?? 0)) {
          // The worker already committed this layout. Keep it hidden while the
          // newer request is pending, but recover it if that request fails.
          unpaintedLayout = data;
        }
      } else if ((pending?.type === "edit" || pending?.type === "cancel") &&
                 data.id === current.id && data.requestId === pending.id &&
                 data.revision > current.revision) {
        paintLayout(data);
      }
    } else if (data.type === "unchanged" && pending?.type === "edit" &&
               data.id === pending.id && isCurrent(data)) {
      pending = undefined;
      diagnostic.textContent = "No text changed.";
      syncEditor();
      resumePagePresentation();
      sendNextInput();
    } else if (data.type === "navigation" && pending?.type === "navigate" &&
               data.id === pending.id && isCurrent(data)) {
      pending = undefined;
      showGeometry(data);
      sendNextInput();
    } else if (data.type === "page-svg") {
      presentation.accept(data).catch((error) => {
        if (isCurrent(data)) fail(`SVG page ${data.page + 1}: ${error.message}`);
      });
    } else if (data.type === "link-actions" && matchesLinkRequest(data) && data.page === linkRequest.page) {
      showExternalActions(data);
    } else if (data.type === "point" && !pending && isCurrent(data) && data.id === pointId) {
      awaitingPoint = undefined;
      showGeometry(data);
      sendNextInput();
    } else if (data.type === "download" && matchesDownload(data)) {
      pendingDownload = undefined;
      syncEditor();
      downloadDocx(data.bytes);
    } else if (data.type === "error") {
      if (!data.request) {
        fail(data.message);
      } else if (data.request === "download" && matchesDownload(data)) {
        pendingDownload = undefined;
        showDiagnostic(data);
        syncEditor();
      } else if (data.request === "link-actions" && matchesLinkRequest(data)) {
        clearLinkActions("Could not inspect links on this page.");
      } else if ((data.request === pending?.type && data.id === pending.id &&
                  (data.request === "layout" || isCurrent(data))) ||
                 (!pending && isCurrent(data) && data.request === "point" && data.id === pointId)) {
        const restore = data.request === "layout" && unpaintedLayout;
        const wasPending = !!pending;
        // A rejected edit/navigation leaves the worker caret and revision
        // intact. The next queued command can still use them.
        if (data.request === "point" || data.request === "layout") inputQueue.length = 0;
        awaitingPoint = undefined;
        if (restore) paintLayout(unpaintedLayout);
        showDiagnostic(data);
        pending = undefined;
        syncEditor();
        if (wasPending && !restore) resumePagePresentation();
        sendNextInput();
      }
    }
  } catch (error) {
    fail(error.message);
  }
});

change.addEventListener("click", () => {
  alternate = !alternate;
  requestLayout();
});
open.addEventListener("click", () => requestLayout({ docx: true }));
styled.addEventListener("click", () => requestLayout({ docx: true, sized: true }));
sections.addEventListener("click", () => requestLayout({ docx: true, sectioned: true }));
columns.addEventListener("click", () => requestLayout({ docx: true, equalColumns: true }));
stories.addEventListener("click", () => requestLayout({ docx: true, pageStories: true }));
storyvariants.addEventListener("click", () => requestLayout({ docx: true, pageStories: "variants" }));
oddsection.addEventListener("click", () => requestLayout({ docx: true, pageStories: "odd-section" }));
numbered.addEventListener("click", () => requestLayout({ docx: true, decimalLists: true }));
tabled.addEventListener("click", () => requestLayout({ docx: true, fixedGridTables: true }));
spanned.addEventListener("click", () => requestLayout({ docx: true, tableSpan: true }));
tableheaders.addEventListener("click", () => requestLayout({ docx: true, repeatedTableHeaders: true }));
verticalmerge.addEventListener("click", () => requestLayout({ docx: true, verticalTableMerge: true }));
tablefragments.addEventListener("click", () => requestLayout({ docx: true, tableRowFragments: true }));
colored.addEventListener("click", () => requestLayout({ docx: true, runColors: true }));
linked.addEventListener("click", () => requestLayout({ docx: true, hyperlinks: true }));
storyLinked.addEventListener("click", () => requestLayout({ docx: true, hyperlinks: "story" }));
pictureLinked.addEventListener("click", () => requestLayout({ docx: true, hyperlinks: "picture" }));
linkPage.addEventListener("input", () => clearLinkActions());
showLinkActions.addEventListener("click", () => {
  if (externalLinks.hidden || externalLinks.disabled) return;
  const page = Number(linkPage.value) - 1;
  clearLinkActions();
  if (!Number.isSafeInteger(page) || page < 0 || page >= views.length) {
    linkActionsStatus.textContent = `Enter a page from 1 to ${views.length}.`;
    return;
  }
  linkRequest = { type: "link-actions", id: ++requestId, page, layoutId: current.id, revision: current.revision };
  worker.postMessage(linkRequest);
});
bookmarked.addEventListener("click", () => requestLayout({ docx: true, bookmarkLinks: true }));
pictured.addEventListener("click", () => requestLayout({ docx: true, inlinePng: true }));
jpeg.addEventListener("click", () => requestLayout({ docx: true, inlineJpeg: true }));
underlined.addEventListener("click", () => requestLayout({ docx: true, runUnderlines: true }));
directfonts.addEventListener("click", () => requestLayout({ docx: true, directFonts: true }));
bordered.addEventListener("click", () => requestLayout({ docx: true, pageBorders: true }));
let footnoteSample = true;
footnoted.addEventListener("click", () => {
  requestLayout({ docx: true, footnotes: footnoteSample });
  footnoteSample = footnoteSample === true ? "stacked" : true;
});
function sendCommand(command) {
  pending = { type: command.type, id: ++requestId };
  if (command.type === "edit") presentation.setSnapshot();
  diagnostic.textContent = "";
  syncEditor();
  worker.postMessage({
    ...command, ...pending, layoutId: current.id, revision: current.revision, pointId,
  });
}

function sendNextInput() {
  if (awaitingPoint !== undefined || pending || pointer !== undefined) return;
  if (!current?.editable || !picked) {
    inputQueue.length = 0;
  } else if (inputQueue.length) {
    sendCommand(inputQueue.shift());
  }
}

function acceptsInput() {
  return document.activeElement === nativeInput && current?.editable && pointer === undefined &&
    (!pending || pending.type === "edit" || pending.type === "navigate") &&
    (picked || awaitingPoint !== undefined);
}

function enqueueInput(command) {
  inputQueue.push(command);
  sendNextInput();
}

function resetNativeInput() {
  composing = false;
  compositionCommit = undefined;
  nativeInput.value = "";
}

nativeInput.addEventListener("blur", () => {
  resetNativeInput();
  syncEditor();
});
nativeInput.addEventListener("keydown", (event) => {
  compositionCommit = undefined;
  if (!acceptsInput() || composing) return;
  const command = editorKey(event);
  if (!command) return;
  event.preventDefault();
  enqueueInput(command);
});
nativeInput.addEventListener("paste", (event) => {
  event.preventDefault();
  compositionCommit = undefined;
  const text = event.clipboardData?.getData("text/plain");
  if (text && !composing && acceptsInput()) enqueueInput({ type: "edit", text });
});
nativeInput.addEventListener("copy", (event) => {
  // ClipboardEvent data must be set synchronously. The cached text came from
  // the worker reply that installed the displayed selection, never the DOM.
  event.preventDefault();
  if (acceptsInput() && picked && !pending && awaitingPoint === undefined &&
      !composing && selectedText) {
    event.clipboardData?.setData("text/plain", selectedText);
  }
});
nativeInput.addEventListener("compositionstart", () => {
  compositionCommit = undefined;
  composing = !!acceptsInput();
  syncEditor();
});
nativeInput.addEventListener("compositionend", ({ data }) => {
  const commit = composing && acceptsInput() && data;
  resetNativeInput();
  syncEditor();
  if (!commit) return;
  // Some event sequences expose the same commit again as insertText.
  // Keep a one-shot fence for the immediate follow-up, not later typing.
  const fence = compositionCommit = { data };
  setTimeout(() => {
    if (compositionCommit === fence) compositionCommit = undefined;
  }, 0);
  enqueueInput({ type: "edit", text: data });
});

function insertBrowserText(event) {
  const duplicate = compositionCommit && compositionCommit.data === event.data;
  compositionCommit = undefined;
  if (!duplicate && !event.isComposing && event.data && acceptsInput()) {
    enqueueInput({ type: "edit", text: event.data });
  }
}

nativeInput.addEventListener("beforeinput", (event) => {
  if (composing || event.isComposing || event.inputType === "insertCompositionText") return;
  if (!event.cancelable) return; // Read the subsequent input event instead.
  event.preventDefault();
  if (event.inputType === "insertText") insertBrowserText(event);
});
nativeInput.addEventListener("input", (event) => {
  if (composing || event.isComposing) return;
  nativeInput.value = "";
  if (event.inputType === "insertText") insertBrowserText(event);
});
apply.addEventListener("click", () => sendCommand({ type: "edit", text: replace.value }));
cancel.addEventListener("click", () => {
  resetNativeInput();
  pending = { type: "cancel", id: ++requestId };
  presentation.setSnapshot();
  diagnostic.textContent = "";
  syncEditor();
  worker.postMessage({ ...pending, layoutId: current.id, revision: current.revision });
});
download.addEventListener("click", () => {
  pendingDownload = {
    type: "download", id: ++requestId, layoutId: current.id, revision: current.revision,
  };
  syncEditor();
  worker.postMessage(pendingDownload);
});

function sendPoint(event, begin) {
  // Pointer capture keeps drag events coming, but elementFromPoint gives the
  // actual page under the pointer rather than the captured container.
  const target = document.elementFromPoint(event.clientX, event.clientY);
  const root = target?.closest("svg.page") ?? target?.closest(".page-frame")?.lastElementChild;
  if (!root || !pages.contains(root) || pending || !current) return false;
  const page = Number(root.dataset.page);
  const view = views[page];
  let point;
  if (view?.frame) {
    if (!view.image) return false;
    point = viewportToPage(event.clientX, event.clientY, root.getBoundingClientRect(), view.spec);
    if (!point) return false;
  } else {
    const matrix = root.getScreenCTM();
    if (!matrix) return false;
    const { x, y } = new DOMPoint(event.clientX, event.clientY).matrixTransform(matrix.inverse());
    point = { x: Math.round(x), y: Math.round(y) };
  }
  worker.postMessage({
    type: "point", id: ++pointId, layoutId: current.id, revision: current.revision, begin,
    page, ...point,
  });
  awaitingPoint = pointId;
  picked = undefined;
  syncEditor();
  return true;
}

pages.addEventListener("pointerdown", (event) => {
  if (event.button !== 0 || pointer !== undefined || !sendPoint(event, true)) return;
  event.preventDefault();
  if (current.editable) {
    if (composing) {
      resetNativeInput();
      nativeInput.blur();
    }
    nativeInput.focus({ preventScroll: true });
  }
  pages.setPointerCapture(event.pointerId);
  pointer = event.pointerId;
  syncEditor();
});
pages.addEventListener("pointermove", (event) => {
  if (event.pointerId === pointer) sendPoint(event, false);
});
pages.addEventListener("pointerup", (event) => {
  if (event.pointerId !== pointer) return;
  sendPoint(event, false);
  pointer = undefined;
  syncEditor();
  sendNextInput();
});
pages.addEventListener("lostpointercapture", (event) => {
  if (event.pointerId === pointer) {
    pointer = undefined;
    syncEditor();
    sendNextInput();
  }
});
