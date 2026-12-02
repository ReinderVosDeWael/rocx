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
    const count = (match, [x0, y0, x1, y1] = [0, 0, w, h]) => {
      let total = 0;
      for (let y = Math.ceil(Math.max(0, y0) * SCALE); y < Math.floor(Math.min(h, y1) * SCALE); y++) {
        for (let x = Math.ceil(Math.max(0, x0) * SCALE); x < Math.floor(Math.min(w, x1) * SCALE); x++) {
          if (match(...sample(x / SCALE, y / SCALE))) total++;
        }
      }
      return total;
    };
    return { w, h, sample, count };
  } finally {
    URL.revokeObjectURL(url);
  }
}

// Expectations are from the independent DOCX fixture descriptions and generators,
// not native SVG sampling. Return one witness per successfully decoded page.
async function witness(name, geometry, page, spec, svg) {
  if (name === "direct-hyperlink") return "";
  const image = await raster(svg, spec);
  const { w, h, sample, count } = image;
  check(color(255, 255, 255, 0)(...sample(1, 1)) && sample(1, 1)[3] === 255, "missing white paper");
  if (geometry.isParityBlank(page)) {
    const nonwhite = (r, g, b, a) => r !== 255 || g !== 255 || b !== 255 || a !== 255;
    equal(count(nonwhite), 0, "parity sheet is not opaque white");
    return "blank";
  }
  check(count(dark) > 0, "unexpected empty sheet");
  if (name === "renderer-mixed-sections") {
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
    equal(labels.map(label => label.text), ["1.", "2.", "1.", "3.", "2."], "displayed list counters");
    for (const { baseline, x } of labels) {
      check(count(dark, [pt(x), pt(baseline) - 10, 39, pt(baseline) + 1]) > 0, "missing list gutter ink");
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
  const foreign = new ExperimentalLayoutSession(font, 768);
  let painted = 0, rejected = 0, rasters = 0, errors = 0;
  const witnesses = new Set();
  try {
    for (const ref of reports) {
      const source = session.openSizedSectionPages(new Uint8Array(await (await fetchFile(ref.file)).arrayBuffer()));
      const geometry = source.geometry();
      const name = ref.file.replace(/^physical-/, "").replace(/\.docx$/, "");
      try {
        equal(geometry.pageCount, ref.pages.length, `${name}: page count`);
        equal(diagnostic(() => session.paintPageSvg(geometry, geometry.pageCount)), ref.outOfRange, `${name}: range`);
        equal(diagnostic(() => foreign.paintPageSvg(geometry, 0)), ref.foreign, `${name}: ownership`);
        equal([ref.outOfRange.name, ref.foreign.name], ["PageOutOfRange", "ForeignSnapshot"], "error categories");
        errors += 2;
        for (const [page, expected] of ref.pages.entries()) {
          try {
            const metrics = geometry.pageMetrics(page);
            equal(metrics, expected.metrics, "sheet metrics");
            equal([...geometry.page(page).rows], expected.rows, "body row geometry");
            equal(geometry.isParityBlank(page), expected.parityBlank, "parity");
            if (geometry.pageLinks(page).length) {
              const error = diagnostic(() => session.paintPageSvg(geometry, page));
              equal(error, { name: "UnsupportedLayer", message: `unsupported Links on page ${page}` }, "link rejection");
              equal(error, expected.paint.error, "native link rejection");
              rejected++;
            } else {
              const svg = session.paintPageSvg(geometry, page);
              // Exact JS string equality is byte equality for this UTF-8 SVG.
              equal(svg, expected.paint.svg, "native SVG parity");
              painted++;
              const feature = await witness(name, geometry, page, metrics.spec, svg);
              if (feature) {
                witnesses.add(feature);
                rasters++;
              }
            }
          } catch (error) {
            throw new Error(`${ref.file}, sheet ${page + 1}: ${error.message}`, { cause: error });
          }
        }
        // Rejection before or between paints may not poison the session.
        const retry = ref.pages.findIndex(page => page.paint.svg !== undefined);
        if (retry !== -1) equal(session.paintPageSvg(geometry, retry), ref.pages[retry].paint.svg, `${name}: retry`);
      } finally {
        geometry.free();
        source.free();
      }
    }
  } finally {
    foreign.free();
    session.free();
  }
  check(rejected > 0, "fixture never reached the unsupported link layer");
  for (const feature of ["blank", "direct-underlines", "inline-png", "inline-jpeg"]) {
    check(witnesses.has(feature), `fixture never reached the ${feature} raster witness`);
  }
  return { fixtures: reports.length, painted, rejected, rasters, diagnostics: errors + rejected };
})();
