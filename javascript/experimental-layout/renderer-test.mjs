import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const [glue, fontPath, fixtureDir, svgPath, firstSectionSvg, secondSectionSvg, colorsSvg,
  underlinesSvg, firstMixedSvg, secondMixedSvg, backBorderSvg, frontBorderSvg, pngSvg, jpegSvg,
  firstStorySvg, evenStorySvg, defaultStorySvg, parityBlankSvg,
  firstColumnRuleSvg, lastColumnRuleSvg, listLabelsSvg, stackedNotesSvg,
  firstSpilledNotesSvg, secondSpilledNotesSvg] = process.argv.slice(2);
const glueUrl = pathToFileURL(resolve(glue));
const { default: init, ExperimentalLayoutSession } = await import(glueUrl);
await init({ module_or_path: await readFile(new URL("./rocx_bg.wasm", glueUrl)) });
const font = await readFile(fontPath);
const load = name => readFile(join(fixtureDir, `${name}.docx`));
const native = await readFile(svgPath, "utf8");
const session = new ExperimentalLayoutSession(font, 768);
const foreignSession = new ExperimentalLayoutSession(font, 768);
const source = session.openSizedSectionPages(await load("physical-font-sizes"));
const sections = session.openSizedSectionPages(await load("physical-next-page-sections"));
const mixed = session.openSizedSectionPages(await load("physical-renderer-mixed-sections"));
const colors = session.openSizedSectionPages(await load("physical-direct-run-colors"));
const underlines = session.openSizedSectionPages(await load("physical-direct-underlines"));
const linked = session.openSizedSectionPages(await load("physical-direct-hyperlink"));
const linkedAlternate = session.openSizedSectionPages(await load("physical-direct-hyperlink-alternate"));
const png = session.openSizedSectionPages(await load("physical-inline-png"));
const jpeg = session.openSizedSectionPages(await load("physical-inline-jpeg"));
const bordered = session.openSizedSectionPages(await load("physical-page-borders"));
const variants = session.openSizedSectionPages(await load("physical-variant-page-stories"));
const oddSection = session.openSizedSectionPages(await load("physical-odd-page-section"));
const ruled = session.openSizedSectionPages(await load("physical-equal-columns-separator"));
const listed = session.openSizedSectionPages(await load("physical-decimal-lists"));
const stacked = session.openSizedSectionPages(await load("physical-multiple-footnotes"));
const spilled = session.openSizedSectionPages(await load("physical-multiple-footnotes-spill"));
const page = source.geometry();
const sectionPages = sections.geometry();
const mixedPages = mixed.geometry();
const coloredPages = colors.geometry();
const underlinedPages = underlines.geometry();
const withLinks = linked.geometry();
const withAlternateLinks = linkedAlternate.geometry();
const pngPages = png.geometry();
const jpegPages = jpeg.geometry();
const withBorders = bordered.geometry();
const variantPages = variants.geometry();
const oddPages = oddSection.geometry();
const ruledPages = ruled.geometry();
const listPages = listed.geometry();
const stackedPages = stacked.geometry();
const spilledPages = spilled.geometry();
try {
  assert.match(native, /<path id="f0g\d+" d="M[\d -]+[LQ]/);
  assert.match(native, /scale\(0\.328125 -0\.328125\)/);
  assert.match(native, /scale\(0\.609375 -0\.609375\)/);
  assert.equal(session.paintPageSvg(page, 0), native);
  assert.equal(sectionPages.pageCount, 2);
  for (const [index, path] of [firstSectionSvg, secondSectionSvg].entries()) {
    const expected = await readFile(path, "utf8");
    assert.match(expected, /<use href="#f0g\d+"/);
    assert.equal(session.paintPageSvg(sectionPages, index), expected);
  }
  const colored = await readFile(colorsSvg, "utf8");
  assert.match(colored, /<use [^>]+ fill="#c02030"\/>/);
  assert.match(colored, /<use [^>]+ fill="#2050b0"\/>/);
  assert.equal(session.paintPageSvg(coloredPages, 0), colored);
  const underlined = await readFile(underlinesSvg, "utf8");
  assert.match(underlined, /<rect x="[^"]+" y="[^"]+" [^>]+ fill="#253c99"\/>/);
  assert.equal(session.paintPageSvg(underlinedPages, 0), underlined);
  assert.equal(mixedPages.pageCount, 2);
  for (const [index, path] of [firstMixedSvg, secondMixedSvg].entries()) {
    const expected = await readFile(path, "utf8");
    assert.match(expected, /scale\(0\.375 -0\.375\)/);
    assert.match(expected, /scale\(0\.609375 -0\.609375\)/);
    assert.equal(session.paintPageSvg(mixedPages, index), expected);
  }
  const cacheStats = session.cacheStats;
  assert.equal(session.paintPageSvg(page, 0), native);
  assert.deepEqual(session.cacheStats, cacheStats);
  assert.throws(() => session.paintPageSvg(page, page.pageCount), { name: "PageOutOfRange" });
  assert.throws(() => foreignSession.paintPageSvg(page, 0), { name: "ForeignSnapshot" });
  for (const scene of ["fixed-grid-table", "horizontal-table-span", "vertical-table-merge",
    "repeated-table-headers", "table-row-fragments", "renderer-table-layers"]) {
    const opened = session.openSizedSectionPages(await load(`physical-${scene}`));
    const snapshot = opened.geometry();
    try {
      const selection = () => snapshot.selectionRects({ paragraph: 0, offset: 0 }, { paragraph: 2, offset: 5 });
      const before = selection();
      assert.deepEqual(before.map(rect => rect.page), [0, snapshot.pageCount - 1]);
      assert.equal(snapshot.caretBox({ paragraph: 1, offset: 0 }, "downstream"), undefined);
      for (let i = 0; i < snapshot.pageCount; i++) {
        const expected = await readFile(join(dirname(svgPath), `${scene}-${i}.svg`), "utf8");
        assert.equal(session.paintPageSvg(snapshot, i), expected, `${scene} page ${i}`);
        for (const row of snapshot.pageTableRows(i)) {
          for (const cell of row.cells) {
            for (const line of cell.rows) assert.equal(snapshot.hitTest(i, line.x, line.top), undefined);
          }
        }
      }
      assert.deepEqual(selection(), before);
    } finally {
      snapshot.free();
      opened.free();
    }
  }
  assert.equal(withLinks.pageCount, 2);
  assert.deepEqual(withLinks.pageLinks(0).map(({ rect }) => rect),
    withLinks.selectionRects({ paragraph: 0, offset: 4 }, { paragraph: 0, offset: 15 }));
  assert.notEqual(withLinks.pageLinks(0)[0].target, withAlternateLinks.pageLinks(0)[0].target);
  for (let page = 0; page < withLinks.pageCount; page++) {
    const svg = session.paintPageSvg(withLinks, page);
    assert.equal(svg, session.paintPageSvg(withAlternateLinks, page));
    assert.match(svg, /<use href="#f0g\d+"/);
    assert.doesNotMatch(svg, /<a\b|example\.invalid|data-link|selection|caret/);
  }
  for (const [pages, path, mime] of [[pngPages, pngSvg, "image/png"], [jpegPages, jpegSvg, "image/jpeg"]]) {
    const expected = await readFile(path, "utf8");
    const svg = session.paintPageSvg(pages, 1);
    assert.equal(svg, expected);
    assert.match(svg, /preserveAspectRatio="none"/);
    assert.match(svg, /translate\(640 640\) scale\(2560 2176\)/);
    const [, embeddedMime, payload] = svg.match(/href="data:(image\/[^;]+);base64,([^"]+)"/);
    assert.equal(embeddedMime, mime);
    const [image] = pages.pageImages(1);
    assert.deepEqual(Buffer.from(payload, "base64"), Buffer.from(pages.imageBytes(image.part_name)));
  }
  assert.equal(withBorders.pageCount, 6);
  for (const [index, path] of [[0, backBorderSvg], [5, frontBorderSvg]]) {
    const svg = await readFile(path, "utf8");
    assert.match(svg, /stroke-dasharray="192 128"/);
    assert.equal(session.paintPageSvg(withBorders, index), svg);
  }
  for (const [index, path] of [firstStorySvg, evenStorySvg, defaultStorySvg].entries()) {
    const svg = await readFile(path, "utf8");
    assert.match(svg, /<g data-story="header"[^>]*>\n<use /);
    assert.equal(svg.includes('data-story="footer"'), index === 2);
    assert.equal(session.paintPageSvg(variantPages, index), svg);
  }
  const blank = await readFile(parityBlankSvg, "utf8");
  assert.doesNotMatch(blank, /<use |data-story=/);
  assert.equal(session.paintPageSvg(oddPages, 3), blank);
  for (const [index, path] of [firstColumnRuleSvg, lastColumnRuleSvg].entries()) {
    const svg = await readFile(path, "utf8");
    assert.match(svg, /<line data-column-separator="" x1="2560" x2="2560"/);
    assert.equal(session.paintPageSvg(ruledPages, index), svg);
  }
  const listSvg = await readFile(listLabelsSvg, "utf8");
  assert.deepEqual(
    [...listSvg.matchAll(/<g data-list-label="(\d+)" fill="black">\n<use /g)].map(([, p]) => Number(p)),
    [1, 3, 4, 5, 6],
  );
  assert.equal(session.paintPageSvg(listPages, 0), listSvg);
  for (const [pages, index, path, numbers] of [
    [stackedPages, 0, stackedNotesSvg, [1, 2]],
    [spilledPages, 0, firstSpilledNotesSvg, [1]],
    [spilledPages, 1, secondSpilledNotesSvg, [2]],
  ]) {
    const noteSvg = await readFile(path, "utf8");
    assert.deepEqual(
      [...noteSvg.matchAll(/<g data-footnote="(\d+)" fill="black">\n<use /g)].map(([, n]) => Number(n)),
      numbers,
    );
    assert.equal(session.paintPageSvg(pages, index), noteSvg);
  }
  session.clearCaches();
  assert.equal(session.paintPageSvg(page, 0), native);
} finally {
  spilledPages.free();
  stackedPages.free();
  spilled.free();
  stacked.free();
  listPages.free();
  listed.free();
  ruledPages.free();
  ruled.free();
  oddPages.free();
  variantPages.free();
  withBorders.free();
  jpegPages.free();
  pngPages.free();
  withAlternateLinks.free();
  withLinks.free();
  underlinedPages.free();
  coloredPages.free();
  sectionPages.free();
  mixedPages.free();
  page.free();
  linkedAlternate.free();
  linked.free();
  jpeg.free();
  png.free();
  bordered.free();
  oddSection.free();
  variants.free();
  underlines.free();
  colors.free();
  sections.free();
  mixed.free();
  source.free();
  foreignSession.free();
  session.free();
}
