// A direct HTTP/browser consumer. No demo, worker protocol, or reference painter.
import init, { ExperimentalLayoutSession } from "./pkg/rocx.js";

function check(condition, label) {
  if (!condition) throw new Error(label);
}

function equal(actual, expected, label) {
  if (Array.isArray(expected)) {
    check(actual?.length === expected.length, `${label}: length`);
    expected.forEach((value, i) => equal(actual[i], value, `${label}[${i}]`));
  } else if (expected && typeof expected === "object") {
    check(actual && Object.keys(actual).length === Object.keys(expected).length, `${label}: keys`);
    for (const [key, value] of Object.entries(expected)) equal(actual[key], value, `${label}.${key}`);
  } else {
    check(actual === expected, label);
  }
}

function diagnostic(paint) {
  try {
    paint();
  } catch (error) {
    check(error instanceof Error, "renderer diagnostic is not an Error");
    return { name: error.name, message: error.message };
  }
  throw new Error("renderer returned SVG for a rejected request");
}

async function fetchFile(path) {
  const response = await fetch(path);
  check(response.ok, `could not fetch ${path}: ${response.status}`);
  return response;
}

const SCALE = 4; // Pixels per point; compare regions, not engine-specific antialiasing.
const pt = value => value / 64;
const dark = (r, g, b) => Math.min(r, g, b) < 235;
const color = (r, g, b, tolerance = 4) => (a, d, e) =>
  Math.abs(r - a) <= tolerance && Math.abs(g - d) <= tolerance && Math.abs(b - e) <= tolerance;

// Logical rows by physical sheet, with * marking a repeated header copy.
const tableScenes = {
  "fixed-grid-table": [[], ["0"], ["1"]],
  "horizontal-table-span": [["0"], ["1"]],
  "vertical-table-merge": [[], ["0", "1"], []],
  "repeated-table-headers": [[], ["0", "1"], ["0*", "2"], []],
  "table-row-fragments": [["0"], ["0"]],
  "renderer-table-layers": [["0", "1"]],
};

async function raster(svg, spec) {
  const url = URL.createObjectURL(new Blob([svg], { type: "image/svg+xml" }));
  try {
    const image = new Image();
    image.src = url;
    await image.decode();
    const canvas = document.createElement("canvas");
    const w = pt(spec.width), h = pt(spec.height);
    check(Math.abs(image.naturalWidth - w * 4 / 3) <= 1 &&
          Math.abs(image.naturalHeight - h * 4 / 3) <= 1,
    "decoded SVG has wrong physical extent");
    canvas.width = Math.ceil(w * SCALE);
    canvas.height = Math.ceil(h * SCALE);
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    ctx.drawImage(image, 0, 0, w * SCALE, h * SCALE);
    const { data } = ctx.getImageData(0, 0, canvas.width, canvas.height);
    const sample = (x, y) => {
      const i = 4 * (Math.floor(y * SCALE) * canvas.width + Math.floor(x * SCALE));
      return data.subarray(i, i + 4);
    };
    const scan = (match, [x0, y0, x1, y1] = [0, 0, w, h], first = false) => {
      let total = 0;
      for (let y = Math.ceil(Math.max(0, y0) * SCALE); y < Math.floor(Math.min(h, y1) * SCALE); y++) {
        for (let x = Math.ceil(Math.max(0, x0) * SCALE); x < Math.floor(Math.min(w, x1) * SCALE); x++) {
          if (match(...sample(x / SCALE, y / SCALE))) {
            if (first) return [(x + 0.5) * 64 / SCALE, (y + 0.5) * 64 / SCALE];
            total++;
          }
        }
      }
      return first ? undefined : total;
    };
    return { w, h, sample, count: scan, find: (match, bounds) => scan(match, bounds, true) };
  } finally {
    URL.revokeObjectURL(url);
  }
}

function tableWitness(name, geometry, page, image) {
  const rows = geometry.pageTableRows(page);
  equal(rows.map(row => `${row.row}${row.repeated_header ? "*" : ""}`),
    tableScenes[name][page], "table rows on this sheet");
  for (const row of rows) {
    equal(row.body_index, 1, "table source slot");
    for (const cell of row.cells) {
      for (const line of cell.rows) {
        equal(geometry.hitTest(page, line.x, line.top), undefined, "table cell leaked a body hit");
        check(image.count(dark, [pt(line.x), pt(line.top), pt(cell.x + cell.width), pt(line.bottom)]) > 0,
          "missing cell ink inside the placed line box");
      }
    }
  }
  if (name === "fixed-grid-table" && page === 1) {
    equal(geometry.page(page).rows.length, 0, "table-only sheet has body rows");
    equal(rows[0].cells.map(cell => cell.rows.length), [2, 1], "wrapped cell and side cell");
  } else if (name === "horizontal-table-span" && page === 0) {
    equal(rows[0].cells.map(cell => [cell.width, cell.rows.length]), [[5120, 1]], "horizontal merge");
    const cell = rows[0].cells[0], line = cell.rows[0];
    check(image.count(dark, [pt(cell.x + 2560), pt(line.top), pt(cell.x + cell.width), pt(line.bottom)]) > 0,
      "merged cell ink stops at the original column seam");
  } else if (name === "vertical-table-merge" && rows.length) {
    equal(rows.map(row => [row.cells[0].row_span, row.cells[0].rows.length]),
      [[2, 3], [0, 0]], "restart and covered cell");
    check(rows[0].cells[0].rows.at(-1).top >= rows[1].top, "merged ink must extend below its restart row");
  } else if (name === "table-row-fragments") {
    const [row] = rows;
    equal([row.fragment_start, row.fragment_end], [2 * page, 2 * page + 2], "split band range");
    equal(row.cells.map(cell => cell.rows.length), page === 0 ? [2, 2] : [2, 0], "split cell line counts");
    if (page === 1) {
      const cell = row.cells[1];
      equal(image.count(dark, [pt(cell.x), pt(row.top), pt(cell.x + cell.width), pt(row.bottom)]),
        0, "exhausted cell printed on the continuation");
    }
  } else if (name === "renderer-table-layers") {
    const continuation = rows[1];
    equal(continuation.top, continuation.bottom, "all-continuation row height");
    equal(continuation.cells.map(cell => [cell.row_span, cell.rows.length]), [[0, 0], [0, 0]],
      "all-continuation row carries no source ink");
    const [png] = geometry.pageImages(page);
    check(color(255, 0, 0)(...image.sample(pt(png.x) + 2, pt(png.top) + 2)),
      "table sheet lost its PNG ink");
  }
  return rows.length ? name : "plain-body";
}

function inertInk(geometry, page, image, bounds, match, label) {
  const point = image.find(match, bounds);
  check(point, `missing ${label} ink`);
  equal(geometry.hitTest(page, ...point), undefined, `${label} ink leaked a body hit`);
}

function storyWitness(name, geometry, page, { section, spec }, image) {
  // Sheet prediction from variant-page-stories.md; RGB from generate_colored_page_stories.py.
  const colored = name === "colored-page-stories";
  const red = color(192, 32, 48), blue = color(32, 80, 176), violet = color(99, 48, 153);
  const headerPart = colored ? [2, 3, 1, 2][page] : 1;
  const headerRows = colored ? [[red], [blue], [red, blue], [red]][page]
    : section === 0 && !name.startsWith("page-cache-stories-") ? [dark, dark] : [dark];
  const footerRows = !colored || page === 2 ? [colored ? violet : dark] : [];
  const bodyBottom = image.h - pt(spec.bottom);
  for (const [kind, rows, band] of [
    ["header", headerRows, [0, pt(spec.top)]],
    ["footer", footerRows, [bodyBottom, image.h]],
  ]) {
    const story = geometry.pageStory(page, kind);
    if (!rows.length) {
      equal(story, undefined, `unselected ${kind} story`);
      equal(image.count(dark, [0, band[0], image.w, band[1]]), 0, `unselected ${kind} ink`);
      continue;
    }
    equal(story?.inherited, section === 1, `${kind} inheritance`);
    equal(story.partName, `word/${kind}${kind === "header" ? headerPart : 1}.xml`, `${kind} part`);
    equal(story.geometry.rows.length, rows.length * 6, `${kind} row count`);
    rows.forEach((expectedInk, i) => {
      const [, , x, top, , bottom] = story.geometry.rows.slice(i * 6, i * 6 + 6);
      equal(x, spec.left, `${kind} left margin`);
      check(pt(top) >= band[0] && pt(bottom) <= band[1], `${kind} row escapes its band`);
      const bounds = [pt(x), pt(top), image.w - pt(spec.right), pt(bottom)];
      inertInk(geometry, page, image, bounds, expectedInk, `${kind} row ${i}`);
      if (colored) {
        for (const unused of [red, blue, violet].filter(match => match !== expectedInk)) {
          equal(image.count(unused, bounds), 0, `unexpected RGB on ${kind} row ${i}`);
        }
        if (kind === "footer") {
          inertInk(geometry, page, image, bounds, color(0, 0, 0), "default-black footer run");
        }
      }
    });
  }
  if (colored) {
    equal(image.count((...rgb) => red(...rgb) || blue(...rgb) || violet(...rgb),
      [0, pt(spec.top), image.w, bodyBottom]), 0, "story RGB leaked into body ink");
  }
  return section === 1 ? name : "local-story";
}

// Expectations are from the independent DOCX fixture descriptions and generators,
// not native SVG sampling. Return one witness per successfully decoded page.
async function witness(name, geometry, page, metrics, svg) {
  const { spec } = metrics;
  const image = await raster(svg, spec);
  const { w, h, sample, count } = image;
  check(color(255, 255, 255, 0)(...sample(1, 1)) && sample(1, 1)[3] === 255, "missing white paper");
  if (geometry.isParityBlank(page)) {
    const nonwhite = (r, g, b, a) => r !== 255 || g !== 255 || b !== 255 || a !== 255;
    equal(count(nonwhite), 0, "parity sheet is not opaque white");
    return "blank";
  }
  check(count(dark) > 0, "unexpected empty sheet");
  if (name.startsWith("locked-weight-")) {
    const finalText = name.endsWith("-text");
    if (finalText) {
      const point = offset => ({ paragraph: 1, offset });
      const start = geometry.caretBox(point(5), "downstream");
      const end = geometry.caretBox(point(8), "upstream");
      if (start.page === page) {
        equal(geometry.hitPosition(page, start.x, start.top).point, point(5), "final text source hit");
        check(count(dark, [pt(start.x), pt(start.top), pt(end.x), pt(end.bottom)]) > 0,
          "missing decoded inserted text");
        equal(count(dark, [pt(end.x) + 2, pt(end.top), w, pt(end.bottom)]), 0, "deleted text leaked paint");
      }
    }
    if (page !== 0) return "plain-body";
    const isBold = finalText || name.endsWith("-bold") || name.endsWith("-narrow") || name.endsWith("-terminal");
    equal(svg.includes('href="#f1g34"'), isBold, "cache A slot");
    equal(svg.includes('href="#f1g326"'), isBold, "cache ligature slot");
    check(!/<a\b|selection|caret|sdt|content-control/.test(svg), "control interaction leaked into paint");
    const point = offset => ({ paragraph: 0, offset });
    const a = geometry.caretBox(point(4), "downstream");
    const next = geometry.caretBox(point(5), "downstream");
    equal(geometry.hitPosition(a.page, a.x, a.top).point, point(4), "cached A source hit");
    check(count(dark, [pt(a.x), pt(a.top), pt(next.x), pt(a.bottom)]) > 0, "missing decoded cache A");
    if (name.endsWith("-bold")) {
      const doc = new DOMParser().parseFromString(svg, "image/svg+xml");
      const path = slot => doc.querySelector(`path[id="f${slot}g34"]`)?.getAttribute("d");
      check(path(0) && path(1) && path(0) !== path(1), "numeric glyph-ID collision lost outline identity");
      const plain = geometry.caretBox({ paragraph: 1, offset: 0 }, "downstream");
      const end = geometry.caretBox({ paragraph: 1, offset: 1 }, "downstream");
      check(count(dark, [pt(plain.x), pt(plain.top), pt(end.x), pt(plain.bottom)]) > 0,
        "missing decoded regular A");
    }
    return name;
  } else if (name.startsWith("default-tabs-")) {
    const point = offset => ({ paragraph: 0, offset });
    const left = geometry.caretBox(point(0), "downstream").x;
    const pitch = name.endsWith("-300") ? 960 : 1536;
    for (const [i, offset] of [1, 3].entries()) {
      const a = geometry.caretBox(point(offset), "downstream");
      const b = geometry.caretBox(point(offset + 1), "downstream");
      equal(b.x - left, pitch * (i + 1), "default tab field origin");
      equal(count(dark, [pt(a.x) + 1, pt(a.top), pt(b.x) - 1, pt(b.bottom)]), 0, "default tab gap ink");
      equal(geometry.hitPosition(page, b.x - 1, b.top).point, point(offset + 1), "default tab gap hit");
    }
    return name;
  } else if (name.startsWith("format-revision-")) {
    const point = offset => ({ paragraph: 1, offset });
    const a = geometry.caretBox(point(4), "downstream");
    if (a.page !== page) return "plain-body";
    const b = geometry.caretBox(point(5), "downstream");
    equal(svg.includes('href="#f1g34"'), name.includes("-bold-"), "current A weight");
    equal(geometry.hitPosition(page, a.x, a.top).point, point(4), "tracked A source hit");
    check(count(dark, [pt(a.x), pt(a.top), pt(b.x), pt(a.bottom)]) > 0, "missing decoded tracked A");
    return name;
  } else if (name === "weight-cell-kept-rows" || name === "weight-cell-omitted-rows") {
    const rows = geometry.pageTableRows(page);
    if (!rows.length) return "plain-body";
    for (const row of rows) {
      for (const cell of row.cells) for (const line of cell.rows) {
        equal(geometry.hitTest(page, line.x, line.top), undefined, "weighted fragments do not create body hits");
        check(count(dark, [pt(line.x), pt(line.top), pt(cell.x + cell.width), pt(line.bottom)]) > 0,
          "missing decoded weighted cell fragment");
      }
      if (row.row === 0 && row.fragment_start === 0) {
        equal(page, name.endsWith("omitted-rows") ? 0 : 1, "weighted row split sheet");
        check(svg.includes('href="#f1g'), "missing bold outline in first weighted fragment");
      }
    }
    return name;
  } else if (name.startsWith("weight-cell-")) {
    const [row] = geometry.pageTableRows(page);
    if (name.startsWith("weight-cell-header-spacing-")) {
      const header = geometry.pageStory(page, "header").geometry.rows;
      equal(header.length, 12, "two pinned header rows");
      for (const offset of [0, 6]) {
        const [, , x, top, , bottom] = header.slice(offset, offset + 6);
        inertInk(geometry, page, image, [pt(x), pt(top), image.w, pt(bottom)],
          dark, "inherited header ink");
      }
      return name;
    }
    const spaced = ["weight-cell-spaced-kept", "weight-cell-english", "weight-cell-theme"].includes(name);
    if (spaced && page > 0) {
      equal(row, undefined, "spacing moves only the following body onto this sheet");
      return "plain-body";
    }
    if (name === "weight-cell-stories") {
      for (const kind of ["header", "footer"]) {
        const story = geometry.pageStory(page, kind);
        equal(story.inherited, page === 1, "weighted story inheritance");
        const [, , x, top, , bottom] = story.geometry.rows;
        inertInk(geometry, page, image, [pt(x), pt(top), image.w, pt(bottom)],
          dark, "weighted margin story");
      }
      if (page === 1) {
        equal(row, undefined, "weighted table stays on the first sheet");
        return name;
      }
    }
    if (name === "weight-cell-next-page") {
      equal(metrics.spec.width, (page === 0 ? 150 : 165) * 64, "weighted section width");
      if (page !== 0) {
        equal(row, undefined, "table remains in the first section");
        return "plain-body";
      }
    }
    const [cell] = row.cells;
    const bold = !name.endsWith("-regular") && !name.endsWith("-off");
    equal(cell.lines.length, bold ? 2 : 1, "weighted cell wrap");
    const doc = new DOMParser().parseFromString(svg, "image/svg+xml");
    const tableUses = [...doc.querySelectorAll("[data-table-cell] use")];
    equal(tableUses.some(use => use.getAttribute("href").startsWith("#f1g")), bold, "weighted table outline slot");
    for (const line of cell.rows) {
      equal(geometry.hitTest(page, line.x, line.top), undefined, "cell has no body hit");
      check(count(dark, [pt(line.x), pt(line.top), pt(cell.x + cell.width), pt(line.bottom)]) > 0,
        "missing decoded cell row");
    }
    if (spaced) {
      const last = cell.rows.at(-1);
      check(row.bottom - last.bottom >= 640, "missing weighted cell paragraph after space");
      equal(count(dark, [pt(last.x), pt(last.bottom) + 2, pt(cell.x + cell.width), pt(row.bottom)]),
        0, "weighted cell spacing is not ink");
    }
    return name;
  } else if (Object.hasOwn(tableScenes, name)) {
    return tableWitness(name, geometry, page, image);
  } else if (name.startsWith("page-cache-stories-") ||
      ["default-page-stories", "metadata-page-stories", "colored-page-stories"].includes(name)) {
    return storyWitness(name, geometry, page, metrics, image);
  } else if (name.startsWith("direct-hyperlink")) {
    const links = geometry.pageLinks(page);
    equal(links.map(({ paragraph, start, end, target }) => [paragraph, start, end, target]),
      page === 0 ? Array.from({ length: 2 }, () => [
        0, 4, 15, `https://example.invalid/${name.endsWith("-alternate") ? "alternate" : "original"}`,
      ]) : [], "wrapped link metadata");
    check(!/<a\b|example\.invalid|data-link|selection|caret/.test(svg), "interaction leaked into SVG");
    equal(count(color(188, 233, 235)), 0, "demo link markings leaked into page ink");
    if (!links.length) return "plain-body";
    equal(links.map(({ rect }) => rect),
      geometry.selectionRects({ paragraph: 0, offset: 4 }, { paragraph: 0, offset: 15 }),
      "link rectangles and scalar selection");
    const caret = geometry.caretBox({ paragraph: 0, offset: 4 }, "downstream");
    equal(geometry.hitPosition(caret.page, caret.x, caret.top).point, { paragraph: 0, offset: 4 }, "body hit in link");
    for (const { rect: { left, right, top, bottom } } of links) {
      check(count(dark, [pt(left), pt(top), pt(right), pt(bottom)]) > 0, "missing linked glyphs");
    }
  } else if (name === "renderer-mixed-sections") {
    equal([w, h], [[80, 90], [124, 110]][page], "authored sheet extent");
  } else if (name === "direct-run-colors") {
    check(count(color(192, 32, 48)) > 0 && count(color(32, 80, 176)) > 0, "missing authored run ink");
  } else if (name === "direct-underlines") {
    const segments = geometry.pageUnderlines(page);
    if (!segments.length) return "plain-body";
    for (const { left, right, top, thickness } of segments) {
      check(count(dark, [pt(left), pt(top) - 0.25, pt(right), pt(top + thickness) + 0.25]) >
        pt(right - left) * SCALE / 2, "missing solid underline ink");
    }
  } else if (name === "variant-page-stories" || name === "odd-page-section") {
    check(count(dark, [0, 0, w, pt(spec.top)]) > 0, "missing selected header");
    // Only the first section's default sheet selects a non-empty footer.
    equal(count(dark, [0, h - pt(spec.bottom), w, h]) > 0, page === 2, "footer slot");
  } else if (name === "page-borders") {
    const back = count(color(32, 48, 96)) > 0;
    const front = count(color(136, 68, 34)) > 0;
    equal([back, front], [page === 0, page === 5], "section border colors/visibility");
  } else if (name.startsWith("floating-textbox-") && geometry.pageTextBoxes(page).length) {
    const [box] = geometry.pageTextBoxes(page);
    equal([page, box.floating, pt(box.x), pt(box.top)], [name.endsWith("-short") ? 1 : 0, true, 112, 28],
      "foreground box follows the anchor without changing the page-relative position");
    const [left, top] = [pt(box.x), pt(box.top)];
    const bounds = [left, top, left + pt(box.width), top + pt(box.height)];
    const blue = color(32, 80, 176);
    check(count(blue, bounds) > 0, "decoded floating box ink");
    equal(count(blue), count(blue, bounds), "floating ink stays inside its box");
    const doc = new DOMParser().parseFromString(svg, "image/svg+xml");
    const layer = doc.querySelector("g[data-floating-text-box]");
    const body = doc.querySelector('svg > g[fill="black"]');
    check(body.compareDocumentPosition(layer) & Node.DOCUMENT_POSITION_FOLLOWING, "floating ink paints above body");
    equal(layer.querySelectorAll("g[clip-path] > g[data-box-label]").length, 2, "clipped lines");
    return name;
  } else if (name === "labeled-shape-textbox-mixed" && geometry.pageTextBoxes(page).length) {
    const [box] = geometry.pageTextBoxes(page);
    const [left, top] = [pt(box.x), pt(box.top)];
    const [right, bottom] = [left + pt(box.width), top + pt(box.height)];
    const [first, second] = box.lines;
    equal(box.lines.map(({label}) => label.text), ["First line", "Second line"], "text box lines");
    const split = top + pt(first.label.baseline) + 2;
    const blue = color(32, 80, 176), red = color(192, 32, 48);
    check(count(blue, [left, top, right, split]) > 0 &&
      count(red, [left, split, right, bottom]) > 0, "separate decoded colored lines");
    equal(count(blue), count(blue, [left, top, right, bottom]), "blue ink stays in box");
    equal(count(red), count(red, [left, top, right, bottom]), "red ink stays in box");
    const doc = new DOMParser().parseFromString(svg, "image/svg+xml");
    const ink = doc.querySelector("g[data-inline-text-box] > g[clip-path]");
    equal([...ink.querySelectorAll("g[data-box-label]")].map(el => el.getAttribute("fill")),
      ["#2050b0", "#c02030"], "two box lines in clipped paint order");
    equal(geometry.hitTest(page, box.x + second.label.x, box.top + second.label.baseline), undefined,
      "text box label is not a body hit");
    return name;
  } else if (name.startsWith("labeled-shape-") && geometry.pageLabeledShapes(page).length) {
    const [shape] = geometry.pageLabeledShapes(page);
    const rectangle = name.endsWith("-rectangle");
    equal([shape.geometry, shape.label.text], rectangle ? ["rect", "Rect"] : ["ellipse", "Oval"], "shape label");
    const [left, top] = [pt(shape.x), pt(shape.top)];
    const [right, bottom] = [left + pt(shape.width), top + pt(shape.height)];
    const box = [left, top, right, bottom];
    const fill = color(240, 239, 224), label = color(32, 80, 176);
    check(count(fill, box) > 0 && count(label, box) > 0, "decoded shape fill and label ink");
    equal(count(label), count(label, box), "label ink stays inside the declared shape box");
    check((rectangle ? fill : color(255, 255, 255))(...sample(left + 2, top + 2)), "shape corner fill policy");
    const doc = new DOMParser().parseFromString(svg, "image/svg+xml");
    const ink = doc.querySelector("g[data-labeled-shape] > g[clip-path]");
    check(ink?.querySelector(`${rectangle ? "rect" : "ellipse"}[stroke] + g[data-shape-label] use`),
      "outlined shape paints before shaped text");
    equal(geometry.hitTest(page, shape.x + shape.width / 2, shape.top + shape.height / 2), undefined, "shape label is not a body hit");
    return name;
  } else if (name.startsWith("column-chart-") && geometry.pageCharts(page).length) {
    const [chart] = geometry.pageCharts(page);
    const barInk = color(79, 129, 189);
    equal(chart.columns.map(c => c.label.text), ["East", "West", "North"], "category order");
    const values = { positive: 300, negative: -300, fractional: 325, wider: 300, zero: 0 };
    equal(chart.columns[1].value_hundredths, values[name.slice("column-chart-".length)], "signed saved value");
    for (const { bar } of chart.columns) {
      if (!bar) continue;
      const centerX = chart.x + Math.floor((bar.left + bar.right) / 2);
      const centerY = chart.top + Math.floor((bar.top + bar.bottom) / 2);
      check(barInk(...sample(pt(centerX), pt(centerY))), "missing decoded bar fill");
      equal(geometry.hitTest(page, centerX, centerY), undefined, "chart bar is not a body hit");
    }
    const box = [pt(chart.x), pt(chart.top), pt(chart.x + chart.width), pt(chart.top + chart.height)];
    equal(count(barInk), count(barInk, box), "chart ink stays inside the declared box");
    const doc = new DOMParser().parseFromString(svg, "image/svg+xml");
    const ink = doc.querySelector("g[data-chart] > g[clip-path]");
    check(ink && ink.querySelector("path[data-chart-axes] + use"), "axes and shaped label paint");
    equal(ink.querySelectorAll("rect[data-column-value-hundredths]").length,
      name === "column-chart-zero" ? 2 : 3, "one bar per nonzero chart value");
    return name;
  } else if (/^math-fraction-(stacked|spill)$/.test(name) && geometry.pageFractions(page).length) {
    const [fraction] = geometry.pageFractions(page);
    equal(page, name.endsWith("-spill") ? 1 : 0, "atomic fraction page");
    const [left, top] = [pt(fraction.x), pt(fraction.top)];
    const right = left + pt(fraction.width);
    const bottom = top + pt(fraction.height);
    const rule = top + pt(fraction.rule_top);
    const ruleBottom = rule + pt(fraction.rule_thickness);
    check(count(dark, [left, top, right, rule]) > 0, "missing numerator ink");
    check(count(dark, [left, ruleBottom, right, bottom]) > 0, "missing denominator ink");
    check(dark(...sample((left + right) / 2, (rule + ruleBottom) / 2)), "missing fraction rule ink");
    const doc = new DOMParser().parseFromString(svg, "image/svg+xml");
    equal(doc.querySelectorAll("g[data-fraction] use").length, 5, "five operand glyphs");
    equal(geometry.hitTest(page, fraction.x + 1, fraction.top + fraction.rule_top), undefined, "fraction is not a body hit");
    return name;
  } else if (name === "math-fraction-literal") {
    equal(geometry.pageFractions(page), [], "ordinary slash text has no fraction box");
    check(!svg.includes("data-fraction"), "fraction ink leaked into literal control");
    return name;
  } else if (name.startsWith("inline-ellipse-")) {
    if (!geometry.pageEllipses(page).length) return "plain-body";
    const [ellipse] = geometry.pageEllipses(page);
    const rgb = name.endsWith("-recolor") ? [176, 64, 112] : [32, 144, 80];
    equal(ellipse.rgb, rgb, "authored ellipse fill");
    equal(page, name.endsWith("-spill") ? 1 : 0, "one-unit ellipse spill");
    const [left, top] = [pt(ellipse.x), pt(ellipse.top)];
    check(color(...rgb)(...sample(left + pt(ellipse.width) / 2, top + pt(ellipse.height) / 2)),
      "missing decoded ellipse fill");
    check(color(255, 255, 255)(...sample(left + 1, top + 1)), "ellipse paints its bounding-box corner");
    equal(geometry.hitTest(page, ellipse.x + 10, ellipse.top + 10), undefined, "no body hit in ellipse");
    return name;
  } else if (name.startsWith("inline-flip-") && geometry.pageImages(page).length) {
    const [picture] = geometry.pageImages(page);
    const colors = [[24, 96, 180], [224, 104, 48], [40, 144, 72], [144, 48, 112]];
    const mode = name.slice("inline-flip-".length);
    const expected = { horizontal: [1, 0, 3, 2], vertical: [2, 3, 0, 1], off: [0, 1, 2, 3] }[mode];
    equal([picture.flip_horizontal, picture.flip_vertical], {
      horizontal: [true, undefined], vertical: [undefined, true], off: [false, false],
    }[mode], "authored picture flip switches");
    [[11, 12], [48, 12], [11, 42], [48, 42]].forEach(([x, y], i) => {
      check(color(...colors[expected[i]])(...sample(x, y)), "incorrect flipped quadrant");
    });
    check(color(255, 255, 255)(...sample(9, 20)) && color(255, 255, 255)(...sample(51, 20)),
      "flipped ink escapes the declared extent");
    equal(geometry.hitTest(page, picture.x + 10, picture.top + 10), undefined, "flip leaked a body hit");
    return name;
  } else if (name.startsWith("inline-rotation-") && geometry.pageImages(page).length) {
    const [image] = geometry.pageImages(page);
    const x = pt(image.x), y = pt(image.top), size = pt(image.width);
    const mode = name.slice("inline-rotation-".length);
    const [degrees, order] = {
      zero: [0, [0, 1, 2, 3]], quarter: [90, [2, 0, 3, 1]],
      half: [180, [3, 2, 1, 0]], "three-quarter": [270, [1, 3, 0, 2]],
    }[mode];
    const colors = [[24, 96, 180], [224, 104, 48], [40, 144, 72], [144, 48, 112]];
    equal(image.rotation_degrees, degrees, "authored right angle");
    equal(image.width, image.height, "square rotated image");
    for (const [i, [dx, dy]] of [[.25, .25], [.75, .25], [.25, .75], [.75, .75]].entries()) {
      check(color(...colors[order[i]])(...sample(x + size * dx, y + size * dy)), "wrong rotated quadrant");
    }
    for (const px of [x - 1, x + size + 1]) {
      check(color(255, 255, 255)(...sample(px, y + size / 2)), "rotated ink escapes the declared extent");
    }
    equal(geometry.hitTest(page, image.x + 10, image.top + 10), undefined, "rotation leaked a body hit");
    return name;
  } else if (name === "inline-crop" && geometry.pageImages(page).length) {
    const [cropped] = geometry.pageImages(page);
    equal(cropped.crop, [50000, 50000, 0, 0], "authored source rectangle");
    const expected = color(144, 48, 112);
    for (const [x, y] of [[11, 12], [48, 12], [11, 42], [48, 42]]) {
      check(expected(...sample(x, y)), "cropped source quadrant does not fill the drawing");
    }
    check(color(255, 255, 255)(...sample(9, 20)) && color(255, 255, 255)(...sample(51, 20)),
      "crop ink escapes the declared extent");
    equal(geometry.hitTest(page, cropped.x + 10, cropped.top + 10), undefined, "crop leaked a body hit");
    return name;
  } else if ((name === "inline-bmp" || name === "inline-tiff") && geometry.pageImages(page).length) {
    const [bmp] = geometry.pageImages(page);
    equal(bmp.mime_type, name === "inline-tiff" ? "image/tiff" : "image/bmp", "embedded bitmap MIME");
    equal(geometry.imagePaint(bmp.part_name)[0], "image/bmp", "browser bitmap MIME");
    check(color(24, 96, 180)(...sample(11, 12)) && color(224, 104, 48)(...sample(48, 12)) &&
      color(40, 144, 72)(...sample(11, 42)) && color(144, 48, 112)(...sample(48, 42)),
    "BMP padding, vertical row order or stretched bounds differ");
    check(color(255, 255, 255)(...sample(9, 20)) && color(255, 255, 255)(...sample(51, 20)),
      "BMP ink escapes declared extent");
  } else if ((name === "inline-png" || name === "inline-jpeg") && geometry.pageImages(page).length) {
    // Source sets x=y=10pt and stretches the square bitmap to 40×34pt.
    // Interior points near opposite edges fail if the picture is letterboxed.
    check(color(255, 255, 255)(...sample(9, 20)) && color(255, 255, 255)(...sample(51, 20)),
      "image ink escapes declared extent");
    const png = name === "inline-png";
    check((png ? color(255, 0, 0) : color(24, 96, 180))(...sample(11, 12)) &&
      (png ? color(127, 255, 127) : color(24, 96, 180))(...sample(48, 12)),
    "missing or letterboxed image ink");
    if (png) {
      check(color(0, 0, 255)(...sample(11, 42)) && color(255, 255, 255)(...sample(48, 42)),
        "PNG alpha or bottom row differs");
    }
    return name;
  } else if (name === "equal-columns-separator") {
    check(count(dark, [39.5, 11, 40.5, 19]) > 25, "missing vertical gutter rule");
    equal(count(dark, [39.5, 30, 40.5, 35]) > 0, page === 0, "gutter rule after last occupied row");
  } else if (name === "decimal-lists") {
    const labels = geometry.pageListLabels(page);
    equal(labels.map(({ paragraph, text }) => [paragraph, text]),
      [[1, "1."], [3, "2."], [4, "1."], [5, "3."], [6, "2."]], "displayed list counters");
    const { rows } = geometry.page(page);
    let continuations = 0;
    for (let i = 0; i < rows.length; i += 6) {
      const [paragraph, line, x, top, baseline, bottom] = rows.slice(i, i + 6);
      const label = labels.find(label => label.paragraph === paragraph);
      if (!label) continue;
      // Authored 10pt margin, 30pt body indent, and 24pt hanging indent.
      equal([pt(label.x), pt(x)], [16, 40], "label and list text origins");
      const bounds = [pt(label.x), pt(top), pt(x), pt(bottom)];
      if (line === 0) {
        equal(label.baseline, baseline, "label and first body baseline");
        inertInk(geometry, page, image, bounds, dark, "list gutter");
        equal(geometry.hitPosition(page, x, top)?.point, { paragraph, offset: 0 }, "first body stop");
      } else {
        equal(count(dark, bounds), 0, "wrapped list row repeated the label");
        continuations++;
      }
    }
    check(continuations > 0, "fixture never wrapped a list item");
  } else if (name === "numbered-margin-story") {
    for (const [kind, expected] of [["header", ["4.", "5."]], ["footer", ["4."]]]) {
      const story = geometry.pageStory(page, kind);
      equal(story.listLabels.map(label => label.text), expected, "owner-local numbering");
      const rows = story.geometry.rows;
      for (const label of story.listLabels) {
        for (let i = 0; i < rows.length; i += 6) {
          const [paragraph, line, x, top, baseline, bottom] = rows.slice(i, i + 6);
          if (label.paragraph !== paragraph || line !== 0) continue;
          equal(label.baseline, baseline, "numbered story baseline");
          inertInk(geometry, page, image, [pt(label.x), pt(top), pt(x), pt(bottom)],
            dark, "margin story number");
          break;
        }
      }
    }
  } else if (name === "numbered-table-cells-separate") {
    for (const row of geometry.pageTableRows(page)) {
      for (const { rows, label } of row.cells) {
        const first = rows[0];
        equal(label.text, `${4 + row.row}.`, "cell-local counter across pages");
        equal(pt(first.x - label.x), 14, "cell label gutter");
        inertInk(geometry, page, image, [pt(label.x), pt(first.top), pt(first.x), pt(first.bottom)],
          dark, "cell numbering");
      }
    }
  } else if (name === "numbering-alignment-right") {
    for (const label of geometry.pageListLabels(page)) {
      const caret = geometry.caretBox({ paragraph: label.paragraph, offset: 0 }, "downstream");
      check(pt(label.x) >= 0 && pt(label.x) < 36, "right-aligned label precedes the anchor");
      equal(pt(caret.x), 72, "right-aligned label keeps the default tab");
      inertInk(geometry, page, image, [pt(label.x), pt(caret.top), 36, pt(caret.bottom)],
        dark, "right-aligned numbering label");
    }
  } else if (name === "list-suffix-space" || name === "list-suffix-nothing") {
    for (const label of geometry.pageListLabels(page)) {
      const caret = geometry.caretBox({ paragraph: label.paragraph, offset: 0 }, "downstream");
      equal(pt(label.x), 10, "separator does not move the label");
      check(pt(caret.x) > 10 && pt(caret.x) < 46, "non-tab separator keeps text before the default stop");
      inertInk(geometry, page, image, [10, pt(caret.top), pt(caret.x), pt(caret.bottom)],
        dark, "non-tab separator label");
    }
  } else if (name === "catalog-numbering-bullets" || name === "catalog-numbering-replacement-ascii") {
    for (const label of geometry.pageListLabels(page)) {
      const caret = geometry.caretBox({ paragraph: label.paragraph, offset: 0 }, "downstream");
      const text = name === "catalog-numbering-bullets" ? "•" : "(vi)";
      equal([label.text, pt(label.x), pt(caret.x)], [text, 10, 46], "catalog default label");
      inertInk(geometry, page, image, [10, pt(caret.top), 46, pt(caret.bottom)], dark,
        "catalog label gutter");
    }
  } else if (["numbering-alias-override", "numbering-level-replacement-start",
    "mixed-list-labels-legal", "numbering-restart-never", "multilevel-overrides-ordered",
    "numbering-heading-associated", "numbering-punctuation-current",
    "numbering-restart-custom", "nested-list-gutters-replacement",
    "catalog-numbering-deep-wide-unstyled", "catalog-numbering-deep-wide"].includes(name)) {
    const expected = new Map({
      "numbering-alias-override": [[8, "2.1.1.1.1.1.1.1.7."], [12, "2.1.1.1.1.1.1.1.8."],
        [14, "2.1.1.1.1.1.1.2.7."], [15, "2.2."], [24, "3.1.1.1.1.1.1.1.7."]],
      "numbering-level-replacement-start": [[1, "vi."], [3, "vii."], [4, "1."], [5, "viii."], [6, "2."]],
      "mixed-list-labels-legal": [[1, "iv."], [2, "2.4.1."], [8, "2.iv.1.1.1.1.1.1.3."], [15, "v."], [18, "3.4.1."]],
      "numbering-restart-never": [[8, "2.1.1.1.1.1.1.1.3."], [12, "2.1.1.1.1.1.1.1.4."],
        [14, "2.1.1.1.1.1.1.2.5."], [24, "3.1.1.1.1.1.1.1.6."]],
      "multilevel-overrides-ordered": [[0, "7."], [1, "iv."], [8, "7.iv.1.1.1.1.1.1.0."],
        [9, "2."], [12, "7.iv.1.1.1.1.1.1.1."], [24, "8.iv.1.1.1.1.1.1.0."]],
      "numbering-heading-associated": [[0, "2."], [8, "2.1.1.1.1.1.1.1.3."], [15, "2.2."]],
      "numbering-punctuation-current": [[0, "b)"], [1, "(4)"], [2, "b.IV.1."], [15, "(5)"]],
      "numbering-restart-custom": [[8, "2.1.1.1.1.1.1.1.3."], [14, "2.1.1.1.1.1.1.2.5."],
        [24, "3.1.1.1.1.1.1.1.3."]],
      "nested-list-gutters-replacement": [[1, "(4)"], [2, "1."], [3, "1."], [10, "1."], [17, "(4)"]],
      "catalog-numbering-deep-wide-unstyled": [[0, "g)"], [1, "(4)"], [8, "0."]],
      "catalog-numbering-deep-wide": [[0, "g)"], [1, "(4)"], [8, "0."]],
    }[name]);
    for (const label of geometry.pageListLabels(page)) {
      if (expected.has(label.paragraph)) equal(label.text, expected.get(label.paragraph), "concrete counter");
      if (name === "catalog-numbering-deep-wide") {
        check(label.glyphs.every(g => g.fontSlot === Number(label.paragraph === 0)), "effective oblique root only");
      }
      const caret = geometry.caretBox({ paragraph: label.paragraph, offset: 0 }, "downstream");
      equal(caret.page, page, "label owner sheet");
      inertInk(geometry, page, image, [pt(label.x), pt(caret.top), pt(caret.x), pt(caret.bottom)],
        dark, "concrete list label gutter");
    }
  } else if (name.startsWith("multiple-footnotes")) {
    const notes = JSON.parse(geometry.pageFootnotesJson(page));
    const expected = name.endsWith("-spill") ? [[1], [2]] : [[1, 2]];
    equal(notes.map(note => note.number), expected[page] ?? [], "note order");
    for (const { marker_x, marker_baseline, story } of notes) {
      check(count(dark, [pt(marker_x), pt(marker_baseline) - 8, pt(marker_x) + 4, pt(marker_baseline)]) > 0,
        "missing raised note marker");
      const row = story.rows[0];
      check(count(dark, [pt(row.x), pt(row.top), w - pt(spec.right), pt(row.bottom)]) > 0,
        "missing note story ink");
    }
  }
  return name;
}

window.rendererQualification = (async () => {
  await init();
  const font = new Uint8Array(await (await fetchFile("font.ttf")).arrayBuffer());
  const reports = await (await fetchFile("native.json")).json();
  const session = new ExperimentalLayoutSession(font, 768);
  const weightPair = ExperimentalLayoutSession.withWeightPair(
    font, new Uint8Array(await (await fetchFile("bold.ttf")).arrayBuffer()),
  );
  const obliquePair = ExperimentalLayoutSession.withNumberingOblique(
    font, new Uint8Array(await (await fetchFile("oblique.ttf")).arrayBuffer()),
  );
  const foreign = new ExperimentalLayoutSession(font, 768);
  let painted = 0, rasters = 0, errors = 0;
  const witnesses = new Set();
  const originalLinkInk = [];
  const plainMarginInk = [];
  const literalPageInk = [];
  const unmarkedBookmarkInk = [];
  const unmarkedCrossBookmarkInk = [];
  const plainLinkBreakInk = [];
  const plainLinkTabInk = [];
  const plainLinkPictureInk = [];
  const literalRefInk = [];
  const literalNestedCacheInk = new Map();
  const plainStoryLinkInk = { header: [], footer: [] };
  const plainVariantLinkInk = [];
  const unmarkedCommentInk = [];
  const unmarkedCrossCommentInk = [];
  try {
    for (const ref of reports) {
      const locked = ref.file.startsWith("physical-locked-weight-");
      const weightedTable = ref.file.startsWith("physical-weight-cell-");
      const formatRevision = ref.file.startsWith("physical-format-revision-");
      const engine = ref.file === "physical-catalog-numbering-deep-wide.docx" ? obliquePair :
        locked || weightedTable || formatRevision ? weightPair : session;
      const bytes = new Uint8Array(await (await fetchFile(ref.file)).arrayBuffer());
      const source = weightedTable ? engine.openWeightPairTablePages(bytes) :
        formatRevision ? engine.openWeightPairFormatRevisionPages(bytes) :
        locked ? engine.openWeightPairSectionPages(bytes) : engine.openSizedSectionPages(bytes);
      const geometry = source.geometry();
      const name = ref.file.replace(/^physical-/, "").replace(/\.docx$/, "");
      try {
        equal(geometry.pageCount, ref.pages.length, `${name}: page count`);
        if (["default-page-stories", "metadata-page-stories", "colored-page-stories"].includes(name)) {
          equal(geometry.pageCount, name === "colored-page-stories" ? 4 : 3, "authored story fixture page count");
        }
        if (Object.hasOwn(tableScenes, name)) {
          equal(geometry.pageCount, tableScenes[name].length, "authored table fixture page count");
          const before = { paragraph: 0, offset: 0 }, after = { paragraph: 2, offset: 5 };
          equal(geometry.selectionRects(before, after).map(rect => rect.page),
            [0, geometry.pageCount - 1], "table cell text leaked into the body selection");
          equal(geometry.caretBox({ paragraph: 1, offset: 0 }, "downstream"), undefined,
            "table slot leaked a body caret");
        }
        equal(diagnostic(() => engine.paintPageSvg(geometry, geometry.pageCount)), ref.outOfRange, `${name}: range`);
        equal(diagnostic(() => foreign.paintPageSvg(geometry, 0)), ref.foreign, `${name}: ownership`);
        equal([ref.outOfRange.name, ref.foreign.name], ["PageOutOfRange", "ForeignSnapshot"], "error categories");
        errors += 2;
        for (const [page, expected] of ref.pages.entries()) {
          try {
            const metrics = geometry.pageMetrics(page);
            equal(metrics, expected.metrics, "sheet metrics");
            equal([...geometry.page(page).rows], expected.rows, "body row geometry");
            equal(["header", "footer"].map(kind => {
              const story = geometry.pageStory(page, kind);
              return story ? {
                partName: story.partName, inherited: story.inherited,
                rows: [...story.geometry.rows], glyphColors: story.glyphColors,
              } : null;
            }), expected.stories, "selected margin story geometry");
            equal(geometry.pageListLabels(page).map(({ paragraph, text, x, baseline }) =>
              [paragraph, text, x, baseline]), expected.listLabels, "list label geometry");
            equal(geometry.pageTableRows(page), expected.tableRows, "table fragment and cell geometry");
            equal(geometry.pageEllipses(page), expected.ellipses, "ellipse geometry");
            equal(geometry.pageFractions(page), expected.fractions, "fraction geometry");
            equal(geometry.pageCharts(page), expected.charts, "chart geometry");
            equal(geometry.pageLabeledShapes(page), expected.labeledShapes, "labeled shape geometry");
            equal(geometry.pageTextBoxes(page), expected.textBoxes, "text box geometry");
            equal(geometry.pageLinks(page), expected.links, "page link metadata");
            equal(geometry.isParityBlank(page), expected.parityBlank, "parity");
            const svg = engine.paintPageSvg(geometry, page);
            // Exact JS string equality is byte equality for this UTF-8 SVG.
            equal(svg, expected.paint.svg, "native SVG parity");
            if (name === "direct-hyperlink") originalLinkInk[page] = svg;
            if (name === "direct-hyperlink-alternate") equal(svg, originalLinkInk[page], "target-only ink parity");
            if (name === "default-page-stories") plainMarginInk[page] = svg;
            if (name === "metadata-page-stories") equal(svg, plainMarginInk[page], "stored story ink matches plain text");
            if (name === "page-cache-stories-plain") literalPageInk[page] = svg;
            if (name === "page-cache-stories-locked") equal(svg, literalPageInk[page], "locked page cache is not evaluated");
            if (name === "bookmarks-plain") unmarkedBookmarkInk[page] = svg;
            if (name === "cross-bookmarks-plain") unmarkedCrossBookmarkInk[page] = svg;
            if (name === "hyperlink-break-plain") plainLinkBreakInk[page] = svg;
            if (name === "hyperlink-tab-plain") plainLinkTabInk[page] = svg;
            if (name === "hyperlink-picture-plain") plainLinkPictureInk[page] = svg;
            if (name === "hyperlink-picture-linked") {
              equal(svg, plainLinkPictureInk[page], "linked picture paints identically without activating the target");
              equal(geometry.pageLinks(page), [], "linked picture does not become a body text link");
              if (page === 1) {
                const [image] = geometry.pageImages(page);
                equal(image.link_target, "https://example.invalid/picture", "picture retains guarded destination");
                equal(geometry.hitTest(page, image.x + 1, image.top + 1), undefined, "linked picture has no body hit");
              }
            }
            if (name === "locked-ref-literal") literalRefInk[page] = svg;
            const cache = /^(nested-(?:complex-)?cache)-(literal|nested)$/.exec(name);
            if (cache) {
              const [, profile, variant] = cache;
              const key = `${profile}:${page}`;
              if (variant === "literal") literalNestedCacheInk.set(key, svg);
              else {
                equal(svg, literalNestedCacheInk.get(key), "nested cache paints only saved RGB text");
                const rgb = profile === "nested-cache" ? [32, 80, 176] : [192, 32, 48];
                equal(geometry.pageGlyphColors(page).map(span => span.rgb), [rgb], "saved result RGB");
              }
            }
            const storyLinkCase = /^(header|footer)-links-(plain|local|inherited)$/.exec(name);
            if (name === "variant-story-links-plain") plainVariantLinkInk[page] = svg;
            if (name === "variant-story-links-linked") {
              equal(svg, plainVariantLinkInk[page], "first/even story link preserves the selected part's ink");
              const slot = ["first", "even", "default", "first"][page];
              equal(geometry.pageLinks(page), [], "variant story links are never body links");
              for (const role of ["header", "footer"]) {
                const story = geometry.pageStory(page, role);
                if (slot === "default") {
                  equal(story.links, [], "default slot has no variant link regions");
                  continue;
                }
                const owner = page === 3 && role === "header" ? 1 : 0;
                check(story.links.length > 0, `${slot} ${role} links are present`);
                for (const { target, left, top } of story.links) {
                  equal(target, `https://example.invalid/${owner}-${slot}-${role}`, "variant owner-local link");
                  equal(geometry.hitTest(page, left, top), undefined, "variant link is not a body hit");
                }
              }
            }
            if (storyLinkCase) {
              const [, role, mode] = storyLinkCase;
              if (mode === "plain") {
                plainStoryLinkInk[role][page] = svg;
              } else {
                equal(svg, plainStoryLinkInk[role][page], "owner-local story link leaves page ink unchanged");
                const story = geometry.pageStory(page, role);
                const owner = page === 2 && mode === "local" ? "local" : "first";
                check(story.links.length > 0, `${role} links are present`);
                for (const { target, left, top } of story.links) {
                  equal(target, `https://example.invalid/${owner}-${role}`, "relationship ID is story-local");
                  equal(geometry.hitTest(page, left, top), undefined, "story region is not a body hit");
                }
              }
            }
            if (["locked-ref-simple", "locked-ref-complex", "locked-ref-unresolved"].includes(name)) {
              equal(svg, literalRefInk[page], "locked REF paints literal saved text independently of the target");
              equal(geometry.bookmarkLinks(), [], "locked REF does not create a navigation target");
            }
            if (name === "hyperlink-tab-left") {
              equal(svg, plainLinkTabInk[page], "linked left tab preserves the plain page ink");
              if (page === 0) {
                const [region] = geometry.pageLinks(page);
                equal([region.start, region.end], [3, 6], "left tab remains inside the source range");
              }
            }
            if (name === "hyperlink-break-line") {
              equal(svg, plainLinkBreakInk[page], "linked hard break preserves the plain page ink");
              const links = geometry.pageLinks(page);
              if (page === 0) {
                equal(links.map(({ start, end }) => [start, end]), [[4, 15], [4, 15]], "two line regions share one range");
                check(links[0].rect.top < links[1].rect.top, "hard-break link regions stay on distinct lines");
              } else {
                equal(links, [], "no link regions on the following sheet");
              }
            }
            if (name === "comment-ranges-plain") unmarkedCommentInk[page] = svg;
            if (name === "cross-comments-plain") unmarkedCrossCommentInk[page] = svg;
            if (name === "cross-comments-linked") {
              equal(svg, unmarkedCrossCommentInk[page], "cross-paragraph comments do not change paint");
              const ranges = geometry.commentRanges();
              equal(ranges.map(c => [c.paragraph, c.end_paragraph]), [[0, 3], [1, 4]], "crossing comment owners");
              for (const c of ranges) {
                equal(geometry.caretBox({ paragraph: c.paragraph, offset: c.start }, "downstream").page, c.paragraph, "start sheet");
                equal(geometry.caretBox({ paragraph: c.end_paragraph, offset: c.end }, "downstream").page, c.end_paragraph, "end sheet");
              }
            }
            if (["comment-ranges-simple", "comment-ranges-rich", "comment-ranges-metadata"].includes(name)) {
              equal(svg, unmarkedCommentInk[page], "comment anchors and stories do not alter page ink");
            }
            if (name === "cross-bookmarks") {
              equal(svg, unmarkedCrossBookmarkInk[page], "cross-paragraph bookmarks do not affect ink");
              for (const { target } of geometry.bookmarkLinks()) {
                const start = geometry.caretBox({ paragraph: target.paragraph, offset: target.start }, "downstream");
                const end = geometry.caretBox({ paragraph: target.end_paragraph, offset: target.end }, "downstream");
                equal([start.page, end.page], [1, 2], "bookmark jump and end resolve to distinct sheets");
              }
            }
            if (name === "bookmarks-overlap" || name === "bookmarks-nested") {
              equal(svg, unmarkedBookmarkInk[page], "bookmark markup does not affect page ink");
              equal(geometry.bookmarkLinks().map(({ target }) => target), geometry.bookmarks(), "distinct bookmark targets");
            }
            painted++;
            const feature = await witness(name, geometry, page, metrics, svg);
            if (feature) {
              witnesses.add(feature);
              rasters++;
            }
          } catch (error) {
            throw new Error(`${ref.file}, sheet ${page + 1}: ${error.message}`, { cause: error });
          }
        }
        // Rejection before or between paints may not poison the session.
        const retry = ref.pages.findIndex(page => page.paint.svg !== undefined);
        if (retry !== -1) equal(engine.paintPageSvg(geometry, retry), ref.pages[retry].paint.svg, `${name}: retry`);
      } finally {
        geometry.free();
        source.free();
      }
    }
  } finally {
    foreign.free();
    weightPair.free();
    obliquePair.free();
    session.free();
  }
  for (const feature of ["blank", "direct-underlines", "inline-png", "inline-jpeg", "inline-bmp", "inline-tiff", "inline-crop",
    "inline-flip-horizontal", "inline-flip-vertical", "inline-flip-off",
    "inline-rotation-zero", "inline-rotation-quarter", "inline-rotation-half", "inline-rotation-three-quarter",
    "inline-ellipse-fit", "inline-ellipse-recolor", "inline-ellipse-spill",
    "math-fraction-stacked", "math-fraction-spill", "math-fraction-literal",
    "column-chart-positive", "column-chart-negative", "column-chart-fractional", "column-chart-wider", "column-chart-zero",
    "labeled-shape-rectangle", "labeled-shape-ellipse",
    "labeled-shape-textbox-mixed",
    "floating-textbox-normal", "floating-textbox-short",
    "default-page-stories", "metadata-page-stories", "colored-page-stories", "decimal-lists", "numbering-alias-override",
    "numbering-level-replacement-start",
    "mixed-list-labels-legal",
    "numbering-restart-never",
    "catalog-numbering-bullets",
    "catalog-numbering-replacement-ascii",
    "multilevel-overrides-ordered",
    "list-suffix-space", "list-suffix-nothing",
    "numbering-heading-associated",
    "numbering-alignment-right",
    "numbering-punctuation-current",
    "numbering-restart-custom",
    "nested-list-gutters-replacement",
    "numbered-table-cells-separate",
    "numbered-margin-story",
    "catalog-numbering-deep-wide-unstyled",
    "catalog-numbering-deep-wide",
    "page-cache-stories-plain", "page-cache-stories-locked",
    "direct-hyperlink", "direct-hyperlink-alternate", "locked-weight-regular", "locked-weight-off",
    "locked-weight-bold", "locked-weight-narrow", "locked-weight-terminal", "weight-cell-regular", "weight-cell-off",
    "locked-weight-final-text", "locked-weight-tracked-text", "locked-weight-moved-text", "locked-weight-spaced-text",
    "locked-weight-metadata-text", "locked-weight-english-text", "locked-weight-theme-text",
    "weight-cell-bold", "weight-cell-centered", "weight-cell-look", "format-revision-regular-tracked", "format-revision-bold-tracked",
    "weight-cell-direct-margins", "weight-cell-inherited-margins",
    "weight-cell-kept-rows", "weight-cell-omitted-rows",
    "weight-cell-next-page",
    "weight-cell-stories",
    "weight-cell-spaced-kept", "weight-cell-english", "weight-cell-theme",
    "weight-cell-header-spacing-plain", "weight-cell-header-spacing-spaced",
    "default-tabs-300", "default-tabs-480",
    ...Object.keys(tableScenes)]) {
    check(witnesses.has(feature), `fixture never reached the ${feature} raster witness`);
  }
  return { fixtures: reports.length, painted, rasters, diagnostics: errors };
})();
