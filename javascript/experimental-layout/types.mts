import init, {
  ExperimentalLayoutSession,
  plainSection,
  type ExperimentalLayoutCaretBox,
  type ExperimentalLayoutGlyphColorSpan,
  type ExperimentalLayoutImagePlacement,
  type ExperimentalLayoutImagePaint,
  type ExperimentalLayoutEllipsePlacement,
  type ExperimentalLayoutFractionPlacement,
  type ExperimentalLayoutChartPlacement,
  type ExperimentalLayoutLabeledShapePlacement,
  type ExperimentalLayoutTextBoxPlacement,
  type ExperimentalLayoutLinkRegion,
  type ExperimentalLayoutBookmarkLink,
  type ExperimentalLayoutBookmarkRange,
  type ExperimentalLayoutCommentRange,
  type ExperimentalLayoutPageBorderPaint,
  type ExperimentalLayoutColumnSeparator,
  type ExperimentalLayoutPageNumberLabel,
  type ExperimentalLayoutLineNumberLabel,
  type ExperimentalLayoutUnderlineSegment,
  type ExperimentalLayoutListLabel,
  type ExperimentalLayoutPageMetrics,
  type ExperimentalLayoutPageStory,
  type ExperimentalLayoutSelectionRect,
  type ExperimentalLayoutTableRow,
  type ExperimentalLayoutVisualPosition,
  type ExperimentalOpenedPages,
  type ExperimentalSectionedPages,
  type ExperimentalWorkingPages,
} from "./pkg/rocx.js";

await init();
const session = new ExperimentalLayoutSession(new Uint8Array(), 768);
const bounded = ExperimentalLayoutSession.withCacheBudget(new Uint8Array(), 768, 4096);
const weighted = ExperimentalLayoutSession.withWeightPair(new Uint8Array(), new Uint8Array());
const obliqueNumbering = ExperimentalLayoutSession.withNumberingOblique(new Uint8Array(), new Uint8Array());
obliqueNumbering.openSizedSectionPages(new Uint8Array());
obliqueNumbering.free();
const locked: ExperimentalSectionedPages = weighted.openWeightPairSectionPages(new Uint8Array());
const weightedTable: ExperimentalSectionedPages = weighted.openWeightPairTablePages(new Uint8Array());
const formatRevision: ExperimentalSectionedPages = weighted.openWeightPairFormatRevisionPages(new Uint8Array());
void formatRevision;
weightedTable.free();
locked.free();
weighted.free();
// @ts-expect-error The second pinned font is required, rather than a name or fallback.
ExperimentalLayoutSession.withWeightPair(new Uint8Array());
const cacheCharge: number = bounded.cacheStats.estimatedBytes;
bounded.clearCaches();
bounded.free();
void cacheCharge;
const snapshot = session.layout(["A", ""] as const, 2200, 2);
const glyphs: Uint32Array | undefined = snapshot.page(0)?.glyphs;
const offset: number | undefined = snapshot.hitRow(0, 0, 0)?.offset;
const shapedHits: number = snapshot.reuse.shapedHits;
const page = snapshot.page(0);
if (page) {
  const transfer: Transferable[] = [
    page.lines.buffer, page.glyphs.buffer, page.glyphSizes.buffer, page.glyphSlots.buffer,
    page.carets.buffer,
  ];
  void transfer;
}
// @ts-expect-error Page arrays contain numbers, not glyph objects.
snapshot.page(0)?.glyphs[0]?.advance;
// @ts-expect-error Layout accepts known string inputs, not arbitrary values.
session.layout([0], 2200, 2);
// @ts-expect-error A hit exposes a scalar offset, not a UTF-16 index.
snapshot.hitRow(0, 0, 0)?.utf16Index;
// @ts-expect-error The reuse field names use camelCase.
snapshot.reuse.shaped_hits;

const section = plainSection(new Uint8Array());
const physical = session.layoutPages(section.paragraphs, section.spec);
const svg: string = session.paintPageSvg(physical, 0);
void svg;
// @ts-expect-error Painting requires a physical, not fixed-grid, snapshot.
session.paintPageSvg(snapshot, 0);
// @ts-expect-error The page index must be a number.
session.paintPageSvg(physical, "0");
const physicalPage = physical.page(0);
if (physicalPage) {
  const rows: Int32Array<ArrayBuffer> = physicalPage.rows;
  const sizes: Int32Array<ArrayBuffer> = physicalPage.glyphSizes;
  const slots: Uint8Array<ArrayBuffer> = physicalPage.glyphSlots;
  const transfer: Transferable[] = [rows.buffer, physicalPage.glyphs.buffer, sizes.buffer, slots.buffer];
  void transfer;
}
const labels: readonly ExperimentalLayoutListLabel[] | undefined = physical.pageListLabels(0);
const label = labels?.[0];
if (label) {
  const text: string = label.text;
  const size: number | undefined = label.glyphs[0]?.fontSize;
  // @ts-expect-error Label fields are read-only.
  label.baseline = 0;
  // @ts-expect-error Label glyph arrays are read-only.
  label.glyphs.pop();
  // @ts-expect-error Label glyph fields are read-only.
  label.glyphs[0]!.x = 0;
  // @ts-expect-error Glyph font size is camelCase.
  label.glyphs[0]?.font_size;
  void [text, size];
}
// @ts-expect-error The list label array is read-only.
labels?.pop();
// @ts-expect-error A missing sheet returns undefined.
physical.pageListLabels(0).length;
// @ts-expect-error List labels require a numeric sheet index.
physical.pageListLabels("0");
// @ts-expect-error Only physical snapshots have list labels.
snapshot.pageListLabels(0);
const tableRows: readonly ExperimentalLayoutTableRow[] | undefined = physical.pageTableRows(0);
const cellLabelText: string | undefined = tableRows?.[0]?.cells[0]?.label?.text;
const blank: boolean | undefined = physical.isParityBlank(0);
void blank;
// @ts-expect-error The page index is numeric.
physical.isParityBlank("0");
const tableRow = tableRows?.[0];
if (tableRow) {
  const fragmentStart: number = tableRow.fragment_start;
  const fragmentEnd: number = tableRow.fragment_end;
  // @ts-expect-error Fragment fields retain their Rust spelling.
  tableRow.fragmentStart;
  // @ts-expect-error Fragment fields are read-only.
  tableRow.fragment_end = 4;
  void [fragmentStart, fragmentEnd];
}
const cell = tableRow?.cells[0];
const placement = cell?.rows[0];
if (tableRow && cell && placement) {
  const bodyIndex: number = tableRow.body_index;
  const paragraph: 0 = placement.paragraph;
  const line = cell.lines[placement.line];
  const lineSize: number = line.font_size;
  const glyphSize: number | undefined = line.glyphs[0]?.font_size;
  const caretOffset: number | undefined = line.carets[0]?.offset;
  // @ts-expect-error Rust table record keys are not camelCase.
  tableRow.bodyIndex;
  // @ts-expect-error Glyph keys are not camelCase either.
  line.glyphs[0]?.fontSize;
  // @ts-expect-error Nested table geometry is read-only.
  line.glyphs[0]!.x = 0;
  void [bodyIndex, paragraph, lineSize, glyphSize, caretOffset];
}
// @ts-expect-error The table row array is read-only.
tableRows?.pop();
// @ts-expect-error A missing sheet returns undefined.
physical.pageTableRows(0).length;
// @ts-expect-error Table rows require a numeric sheet index.
physical.pageTableRows("0");
// @ts-expect-error Only physical snapshots have table rows.
snapshot.pageTableRows(0);
const colors: readonly ExperimentalLayoutGlyphColorSpan[] | undefined = physical.pageGlyphColors(0);
const color = colors?.[0];
if (color) {
  const row: number = color.row;
  const start: number = color.start;
  const end: number = color.end;
  const rgb: readonly [number, number, number] = color.rgb;
  // @ts-expect-error Color span fields are read-only.
  color.row = 0;
  // @ts-expect-error The color channels are a read-only RGB tuple.
  color.rgb[0] = 0;
  void [row, start, end, rgb];
}
// @ts-expect-error The glyph color array is read-only.
colors?.pop();
// @ts-expect-error A missing sheet returns undefined.
physical.pageGlyphColors(0).length;
// @ts-expect-error Glyph colors require a numeric sheet index.
physical.pageGlyphColors("0");
// @ts-expect-error Only physical snapshots have glyph colors.
snapshot.pageGlyphColors(0);
const links: readonly ExperimentalLayoutLinkRegion[] | undefined = physical.pageLinks(0);
const bookmarks: readonly ExperimentalLayoutBookmarkRange[] = physical.bookmarks();
void bookmarks;
const bookmarkLinks: readonly ExperimentalLayoutBookmarkLink[] = physical.bookmarkLinks();
const bookmarkEndParagraph: number | undefined = bookmarkLinks[0]?.target.end_paragraph;
void bookmarkEndParagraph;
const comments: readonly ExperimentalLayoutCommentRange[] = physical.commentRanges();
void comments;
const underlines: readonly ExperimentalLayoutUnderlineSegment[] | undefined = physical.pageUnderlines(0);
const footnote: string | undefined = physical.pageFootnoteJson(0);
const footnotes: string | undefined = physical.pageFootnotesJson(0);
const borders: readonly ExperimentalLayoutPageBorderPaint[] | undefined = physical.pageBorders(0);
const separator: ExperimentalLayoutColumnSeparator | undefined = physical.pageColumnSeparator(0);
const pageLabel: ExperimentalLayoutPageNumberLabel | undefined = physical.pageNumberLabel(0);
const pageLabelText: string | undefined = pageLabel?.text;
void pageLabelText;
const lineLabels: readonly ExperimentalLayoutLineNumberLabel[] | undefined = physical.pageLineNumbers(0);
const lineFontSize: number | undefined = lineLabels?.[0]?.glyphs[0]?.font_size;
void lineFontSize;
// @ts-expect-error Line-number paint is read-only.
lineLabels?.pop();
// @ts-expect-error Only physical snapshots have line-number paint.
snapshot.pageLineNumbers(0);
// @ts-expect-error Page indices are numbers.
physical.pageLineNumbers("0");
const separatorBottom: number | undefined = separator?.bottom;
void separatorBottom;
void borders;
// @ts-expect-error page indices are numbers
physical.pageBorders("0");
// @ts-expect-error Border paint is read-only.
borders?.pop();
void footnotes;
void footnote;
// @ts-expect-error page indices are numbers
physical.pageFootnoteJson("0");
// @ts-expect-error page indices are numbers
physical.pageFootnotesJson("0");
const underlineColor: readonly [number, number, number] | null | undefined = underlines?.[0]?.rgb;
void underlineColor;
// @ts-expect-error page indices are numbers
physical.pageUnderlines("0");
const link = links?.[0];
if (link) {
  const { paragraph, start, end }: { paragraph: number; start: number; end: number } = link;
  const target: string = link.target;
  const rect: ExperimentalLayoutSelectionRect = link.rect;
  // @ts-expect-error Link fields are read-only.
  link.target = "";
  // @ts-expect-error Nested link geometry is read-only.
  link.rect.left = 0;
  void [paragraph, start, end, target, rect];
}
// @ts-expect-error The link array is read-only.
links?.pop();
// @ts-expect-error A missing sheet returns undefined.
physical.pageLinks(0).length;
// @ts-expect-error Link regions require a numeric sheet index.
physical.pageLinks("0");
// @ts-expect-error Only physical snapshots have link regions.
snapshot.pageLinks(0);
const images: readonly ExperimentalLayoutImagePlacement[] | undefined = physical.pageImages(0);
const ellipses: readonly ExperimentalLayoutEllipsePlacement[] | undefined = physical.pageEllipses(0);
const fractions: readonly ExperimentalLayoutFractionPlacement[] | undefined = physical.pageFractions(0);
const charts: readonly ExperimentalLayoutChartPlacement[] | undefined = physical.pageCharts(0);
const labeledShapes: readonly ExperimentalLayoutLabeledShapePlacement[] | undefined = physical.pageLabeledShapes(0);
const textBoxes: readonly ExperimentalLayoutTextBoxPlacement[] | undefined = physical.pageTextBoxes(0);
void ellipses;
const image = images?.[0];
if (image) {
  const { body_index, x, top, width, height }: Record<"body_index" | "x" | "top" | "width" | "height", number> = image;
  const png: Uint8Array<ArrayBuffer> | undefined = physical.imagePng(image.part_name);
  const media: Uint8Array<ArrayBuffer> | undefined = physical.imageBytes(image.part_name);
  const painted: ExperimentalLayoutImagePaint | undefined = physical.imagePaint(image.part_name);
  const paintMime: "image/png" | "image/jpeg" | "image/gif" | "image/bmp" | undefined = painted?.[0];
  const mime: "image/png" | "image/jpeg" | "image/gif" | "image/bmp" | "image/tiff" = image.mime_type;
  const crop: readonly [number, number, number, number] | undefined = image.crop;
  const flipHorizontal: boolean | undefined = image.flip_horizontal;
  const rotation: 0 | 90 | 180 | 270 | undefined = image.rotation_degrees;
  void rotation;
  const externalTarget: string | undefined = image.link_target;
  void externalTarget;
  const flipVertical: boolean | undefined = image.flip_vertical;
  // @ts-expect-error Image placement keys follow Rust, not camelCase.
  image.partName;
  // @ts-expect-error Image placements are read-only.
  image.width = 0;
  void [body_index, x, top, width, height, png, media, paintMime, mime, crop, flipHorizontal, flipVertical];
}
// @ts-expect-error The image placement array is read-only.
images?.pop();
// @ts-expect-error A missing sheet returns undefined.
physical.pageImages(0).length;
// @ts-expect-error Image placements require a numeric sheet index.
physical.pageImages("0");
// @ts-expect-error Image data requires an internal part name.
physical.imagePng(0);
// @ts-expect-error Image data requires an internal part name.
physical.imageBytes(0);
// @ts-expect-error A part name may not resolve to PNG bytes.
physical.imagePng("missing.png").length;
// @ts-expect-error Only physical snapshots expose image placements and bytes.
snapshot.pageImages(0);
// @ts-expect-error Only physical snapshots expose image placements and bytes.
snapshot.imagePng("missing.png");
// @ts-expect-error Only physical snapshots expose image bytes.
snapshot.imageBytes("missing.jpg");
const hit = physical.hitTest(0, 0, 0);
if (hit) {
  const caret: ExperimentalLayoutCaretBox | undefined = physical.caretBox(hit, "upstream");
  const selection: readonly ExperimentalLayoutSelectionRect[] | undefined =
    physical.selectionRects(hit, { paragraph: 0, offset: 1 });
  void [caret, selection];
}
const visual = physical.hitPosition(0, 0, 0);
if (visual) {
  const moved: ExperimentalLayoutVisualPosition | undefined = physical.moveCaret(visual, "lineEnd");
  const preferred: number | undefined = moved?.preferredX;
  // @ts-expect-error Directions are a closed set of camelCase spellings.
  physical.moveCaret(visual, "line-end");
  // @ts-expect-error A text point alone has no snapshot identity.
  physical.moveCaret(visual.point, "right");
  void preferred;
}
// @ts-expect-error The physical API uses x/y coordinates, not line indices.
physical.hitRow(0, 0, 0);
// @ts-expect-error Only physical pages have page-relative row boxes.
snapshot.page(0)?.rows;
// @ts-expect-error The spec requires explicit margins and spacing.
session.layoutPages(["A"], { width: 1000, height: 2000 });
// @ts-expect-error Affinity is a closed union.
physical.caretBox({ paragraph: 0, offset: 0 }, "left");
// @ts-expect-error The adapter accepts DOCX bytes, not a path.
plainSection("document.docx");
const opened = session.openPages(new Uint8Array());
const openedGeometry = opened.geometry();
const openedRevision: number = opened.revision;
const openedWidth: number = opened.spec.width;
const a = { paragraph: 0, offset: 0 };
const b = { paragraph: 0, offset: 1 };
const inserted: Uint8Array = opened.previewInsert(0, 0, 0, "A");
const replaced: Uint8Array = opened.previewReplace(a, b, "");
// @ts-expect-error Previews take text, not replacement bytes.
opened.previewReplace(a, b, new Uint8Array());
// @ts-expect-error Opening takes a byte buffer, not a parsed spec or number array.
session.openPages([0]);
opened.free();
openedGeometry.free();
void [openedRevision, openedWidth, inserted, replaced];
const sized = session.openSizedPages(new Uint8Array());
const sizedGeometry = sized.geometry();
const firstSize: number | undefined = sizedGeometry.page(0)?.glyphSizes[0];
// @ts-expect-error Sized opening also takes a byte buffer.
session.openSizedPages([0]);
sizedGeometry.free();
sized.free();
void firstSize;
const directFonts = ExperimentalLayoutSession.withDirectFonts(
  "Primary", new Uint8Array(), "Alternate", new Uint8Array(), 768,
);
const directOpened: ExperimentalOpenedPages = directFonts.openDirectFontPages(new Uint8Array());
const directGeometry = directOpened.geometry();
const slot: 0 | 1 | undefined = directGeometry.paragraphFontSlot(0);
// @ts-expect-error A body index may have no slot.
const requiredSlot: 0 | 1 = directGeometry.paragraphFontSlot(0);
// @ts-expect-error The catalog takes interleaved names and byte buffers.
ExperimentalLayoutSession.withDirectFonts("Primary", "Alternate", new Uint8Array(), new Uint8Array(), 768);
// @ts-expect-error Font size is numeric.
ExperimentalLayoutSession.withDirectFonts("Primary", new Uint8Array(), "Alternate", new Uint8Array(), "768");
// @ts-expect-error Direct-font opening requires DOCX bytes.
directFonts.openDirectFontPages([0]);
// @ts-expect-error Paragraph slots require a numeric body index.
directGeometry.paragraphFontSlot("0");
// @ts-expect-error Only physical snapshots expose paragraph font slots.
snapshot.paragraphFontSlot(0);
const directPage = directGeometry.page(0);
if (directPage) {
  const transfer: Transferable[] = [directPage.rows.buffer, directPage.glyphs.buffer];
  void transfer;
}
directGeometry.free();
directOpened.free();
const sectionedFonts: ExperimentalSectionedPages = directFonts.openDirectFontSectionPages(new Uint8Array());
// @ts-expect-error Sectioned direct-font opening requires DOCX bytes.
directFonts.openDirectFontSectionPages([0]);
sectionedFonts.free();
directFonts.free();
void [slot, requiredSlot];
const sectioned: ExperimentalSectionedPages = session.openSizedSectionPages(new Uint8Array());
const sectionedRevision: number = sectioned.revision;
const sectionedGeometry = sectioned.geometry();
const metrics: ExperimentalLayoutPageMetrics | undefined = sectionedGeometry.pageMetrics(0);
const sectionIndex: number | undefined = metrics?.section;
const sectionWidth: number | undefined = metrics?.spec.width;
const story: ExperimentalLayoutPageStory | undefined = sectionedGeometry.pageStory(0, "header");
const storyLabelText: string | undefined = story?.listLabels?.[0]?.text;
const storyLink: string | undefined = story?.links[0]?.target;
void storyLink;
const footerPart: string | undefined = sectionedGeometry.pageStory(1, "footer")?.partName;
if (story) {
  const inherited: boolean = story.inherited;
  const sheet: number = story.geometry.index;
  const storyColors: readonly ExperimentalLayoutGlyphColorSpan[] = story.glyphColors;
  const transfer: Transferable[] = [story.geometry.rows.buffer, story.geometry.glyphs.buffer];
  void [inherited, sheet, storyColors, transfer];
}
// @ts-expect-error Story geometry requires a numeric sheet index.
sectionedGeometry.pageStory("0", "header");
// @ts-expect-error Story kind is a closed union.
sectionedGeometry.pageStory(0, "default");
// @ts-expect-error Missing stories have no geometry.
sectionedGeometry.pageStory(0, "header").geometry;
// @ts-expect-error Only physical snapshots have page stories.
snapshot.pageStory(0, "header");
const sectionInserted: Uint8Array = sectioned.previewInsert(0, 0, 0, "A");
const sectionReplaced: Uint8Array = sectioned.previewReplace(a, b, "");
// @ts-expect-error Sectioned openings do not have one document-wide spec.
sectioned.spec;
// @ts-expect-error Sectioned opening requires DOCX bytes.
session.openSizedSectionPages([0]);
// @ts-expect-error Page metrics require a numeric index.
sectionedGeometry.pageMetrics("0");
// @ts-expect-error An out-of-range page has no metrics.
sectionedGeometry.pageMetrics(0).spec;
// @ts-expect-error Only physical snapshots have page metrics.
snapshot.pageMetrics(0);
// @ts-expect-error Previews take text, not bytes.
sectioned.previewReplace(a, b, new Uint8Array());
sectioned.free();
sectionedGeometry.free();
void [sectionedRevision, sectionIndex, sectionWidth, footerPart, sectionInserted, sectionReplaced];
const draft: ExperimentalWorkingPages = session.openWorkingPages(new Uint8Array(), 0);
const current = draft.geometry();
const paragraph: number = draft.paragraph;
const sourceParagraphs: string[] = draft.sourceParagraphs(current);
// @ts-expect-error A revision number is not a geometry handle.
draft.sourceParagraphs(current.revision);
void sourceParagraphs;
const draftWidth: number = draft.spec.width;
const draftCaret = current.hitPosition(0, 0, 0);
if (draftCaret) {
  const edited: ExperimentalLayoutVisualPosition | undefined =
    draft.apply(session, draftCaret, draftCaret, "😀");
  // @ts-expect-error Edits require snapshot-owned visual positions.
  draft.apply(session, draftCaret.point, draftCaret, "");
  // @ts-expect-error Replacement text is a string.
  draft.apply(session, draftCaret, draftCaret, new Uint8Array());
  void edited;
}
const exported: Uint8Array = draft.exportDocx(current);
draft.cancel(session, current);
// @ts-expect-error A revision number is not a geometry handle.
draft.exportDocx(current.revision);
// @ts-expect-error A draft requires the zero-based target paragraph.
session.openWorkingPages(new Uint8Array());
current.free();
draft.free();
const sizedDraft: ExperimentalWorkingPages = session.openSizedWorkingPages(new Uint8Array(), 0);
// @ts-expect-error A sized draft also requires a target paragraph.
session.openSizedWorkingPages(new Uint8Array());
sizedDraft.free();
void [paragraph, draftWidth, exported];
physical.free();
snapshot.free();
session.free();
void [glyphs, offset, shapedHits];
