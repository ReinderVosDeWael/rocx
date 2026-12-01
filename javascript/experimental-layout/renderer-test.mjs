import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const [glue, fontPath, fixtureDir, svgPath, firstSectionSvg, secondSectionSvg, colorsSvg,
  underlinesSvg, ...mixedSectionSvgs] = process.argv.slice(2);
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
const unsupported = session.openSizedSectionPages(await load("physical-inline-png"));
const bordered = session.openSizedSectionPages(await load("physical-page-borders"));
const page = source.geometry();
const sectionPages = sections.geometry();
const mixedPages = mixed.geometry();
const coloredPages = colors.geometry();
const underlinedPages = underlines.geometry();
const withImage = unsupported.geometry();
const withBorders = bordered.geometry();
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
  assert.equal(mixedSectionSvgs.length, mixedPages.pageCount);
  for (const [index, path] of mixedSectionSvgs.entries()) {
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
  const imagePage = Array.from({ length: withImage.pageCount }, (_, i) => i)
    .find(i => withImage.pageImages(i)?.length);
  assert.notEqual(imagePage, undefined);
  assert.throws(() => session.paintPageSvg(withImage, imagePage), { name: "UnsupportedLayer" });
  const borderPage = Array.from({ length: withBorders.pageCount }, (_, i) => i)
    .find(i => withBorders.pageBorders(i)?.length);
  assert.notEqual(borderPage, undefined);
  assert.throws(() => session.paintPageSvg(withBorders, borderPage), {
    name: "UnsupportedLayer",
    message: /PageBorders/,
  });
  session.clearCaches();
  assert.equal(session.paintPageSvg(page, 0), native);
} finally {
  withBorders.free();
  withImage.free();
  underlinedPages.free();
  coloredPages.free();
  sectionPages.free();
  mixedPages.free();
  page.free();
  unsupported.free();
  bordered.free();
  underlines.free();
  colors.free();
  sections.free();
  mixed.free();
  source.free();
  foreignSession.free();
  session.free();
}
