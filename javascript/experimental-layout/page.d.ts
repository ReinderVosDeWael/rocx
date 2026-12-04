/** Checkout-only prototype. Each array is an owned, mutable JS copy. */
export interface ExperimentalLayoutPage {
  /** Session-local revision, starting at 1. */
  readonly revision: number;
  /** Zero-based page index. */
  readonly index: number;
  /**
   * Rows of 9 words: paragraph index, line index within paragraph, scalar
   * start, scalar end (exclusive), width, first glyph record, glyph count,
   * first caret record, caret count. Glyph/caret record indices are page-local.
   */
  readonly lines: Uint32Array<ArrayBuffer>;
  /**
   * Rows of 5 words: glyph ID, x, y, advance, paragraph-relative scalar
   * cluster. Coordinates are line-relative, in 1/64 pt, with y increasing
   * down from the baseline. Read signed geometry words with `word | 0`
   * (including line width and caret x).
   */
  readonly glyphs: Uint32Array<ArrayBuffer>;
  /** One font size in 1/64 pt per glyph record, in `glyphs` order. */
  readonly glyphSizes: Int32Array<ArrayBuffer>;
  /** One session-local font slot per glyph record, in `glyphs` order. */
  readonly glyphSlots: Uint8Array<ArrayBuffer>;
  /** Largest contributing font size for each line, or its empty-line default. */
  readonly lineSizes: Int32Array<ArrayBuffer>;
  /** Rows of 2 words: paragraph-relative scalar offset, line-relative x. */
  readonly carets: Uint32Array<ArrayBuffer>;
}

/** Physical dimensions, margins, and uniform paragraph spacing in 1/64 pt. */
export interface ExperimentalLayoutPageSpec {
  readonly width: number;
  readonly height: number;
  readonly left: number;
  readonly right: number;
  readonly top: number;
  readonly bottom: number;
  readonly spaceBefore: number;
  readonly spaceAfter: number;
}

/** Physical dimensions and ownership of a page, separate from its packed geometry. */
export interface ExperimentalLayoutPageMetrics {
  /** Zero-based section index. */
  readonly section: number;
  readonly spec: ExperimentalLayoutPageSpec;
}

export interface ExperimentalPhysicalLayoutPage extends ExperimentalLayoutPage {
  /**
   * Six words per line, in the same order as `lines`: paragraph index, line
   * index within paragraph, x, top, baseline, bottom. Coordinates are signed
   * 1/64 pt from the page's upper-left corner, with y increasing down.
   * Add x and baseline to the line-relative glyph x and y when painting.
   */
  readonly rows: Int32Array<ArrayBuffer>;
}

/** Body glyph paint, separate from geometry and scalar offsets. */
export interface ExperimentalLayoutGlyphColorSpan {
  /** Zero-based index into the physical page's rows. */
  readonly row: number;
  /** Inclusive glyph offset in this row's line. */
  readonly start: number;
  /** Exclusive glyph offset in this row's line. */
  readonly end: number;
  /** Red, green and blue channels, 0–255. */
  readonly rgb: readonly [number, number, number];
}

export type ExperimentalLayoutStoryKind = "header" | "footer";

/** One row-local piece of a read-only external story link. */
export interface ExperimentalLayoutStoryLinkRegion {
  readonly paragraph: number;
  readonly start: number;
  readonly end: number;
  readonly target: string;
  readonly row: number;
  readonly left: number;
  readonly right: number;
  readonly top: number;
  readonly bottom: number;
}

/** Read-only geometry and paint for the selected header or footer on a sheet. */
export interface ExperimentalLayoutPageStory {
  /** Physical DOCX part name. */
  readonly partName: string;
  /** Whether the current section inherits this part from a preceding section. */
  readonly inherited: boolean;
  /**
   * `index` identifies the physical sheet. Coordinates are page-local, and
   * paragraph and line indices are local to this story, not the body.
   */
  readonly geometry: ExperimentalPhysicalLayoutPage;
  /** Direct RGB overrides, indexed by this story's rows and glyphs, not the body's. */
  readonly glyphColors: readonly ExperimentalLayoutGlyphColorSpan[];
  readonly links: readonly ExperimentalLayoutStoryLinkRegion[];
  readonly listLabels?: readonly ExperimentalLayoutStoryListLabel[];
}

/** Generated label; its paragraph and clusters are local to the story and label, respectively. */
export interface ExperimentalLayoutStoryListLabel {
  readonly paragraph: number;
  readonly text: string;
  readonly x: number;
  readonly baseline: number;
  readonly glyphs: readonly ExperimentalLayoutTableCellGlyph[];
}

/** Read-only label geometry, separate from body rows, caret offsets and stories. */
export interface ExperimentalLayoutListLabel {
  /** Zero-based body paragraph index. */
  readonly paragraph: number;
  readonly text: string;
  /** Page-local horizontal origin, in 1/64 pt. */
  readonly x: number;
  /** Page-local baseline, in 1/64 pt, increasing down from the top. */
  readonly baseline: number;
  readonly glyphs: readonly ExperimentalLayoutListLabelGlyph[];
}

/** Glyph geometry in 1/64 pt; add the label's x/baseline to paint x/y. */
export interface ExperimentalLayoutListLabelGlyph {
  readonly id: number;
  readonly x: number;
  readonly y: number;
  readonly advance: number;
  /** Local to label text, not an offset into the body paragraph. */
  readonly cluster: number;
  readonly fontSize: number;
  readonly fontSlot: 0 | 1;
}

/** Generated decimal line-number ink, never a body hit or edit target. */
export interface ExperimentalLayoutLineNumberLabel {
  readonly paragraph: number;
  readonly number: number;
  readonly text: string;
  /** Origin, advance and baseline in page-local 1/64 pt. */
  readonly x: number;
  readonly advance: number;
  readonly baseline: number;
  readonly glyphs: readonly ExperimentalLayoutLineNumberGlyph[];
}

export interface ExperimentalLayoutLineNumberGlyph {
  readonly id: number;
  readonly x: number;
  readonly y: number;
  readonly advance: number;
  /** Local to the generated label, not the source paragraph. */
  readonly cluster: number;
  readonly font_size: number;
  readonly font_slot: 0 | 1;
}

/** Read-only body table geometry in page-local 1/64 pt, separate from body text. */
export interface ExperimentalLayoutTableRow {
  readonly repeated_header: boolean;
  /** Zero-based block index in the DOCX body, including non-paragraph blocks. */
  readonly body_index: number;
  /** Zero-based source row index within the table, shared by all its fragments. */
  readonly row: number;
  /** Inclusive start of this fragment's line-band range; 0 for an atomic row. */
  readonly fragment_start: number;
  /** Exclusive end of this fragment's line-band range; 1 for an atomic row. */
  readonly fragment_end: number;
  readonly x: number;
  readonly top: number;
  readonly bottom: number;
  readonly cells: readonly ExperimentalLayoutTableCell[];
}

/** Cell geometry in 1/64 pt; x is page-local. */
export interface ExperimentalLayoutTableCell {
  /** Physical rows covered, or zero for an empty continuation. */
  readonly row_span: number;
  readonly x: number;
  readonly width: number;
  readonly rows: readonly ExperimentalLayoutTableCellRow[];
  readonly lines: readonly ExperimentalLayoutTableCellLine[];
  /** Generated number, not part of the cell paragraph's source text. */
  readonly label?: ExperimentalLayoutTableCellLabel;
}

export interface ExperimentalLayoutTableCellLabel {
  readonly text: string;
  readonly x: number;
  readonly baseline: number;
  /** Clusters are offsets in the generated label, not the cell paragraph. */
  readonly glyphs: readonly ExperimentalLayoutTableCellGlyph[];
}

/** Page-local cell line placement in 1/64 pt. */
export interface ExperimentalLayoutTableCellRow {
  readonly paragraph: 0;
  /** Index into the cell's `lines`. */
  readonly line: number;
  readonly x: number;
  readonly top: number;
  readonly baseline: number;
  readonly bottom: number;
}

/** Cell line content; scalar offsets are local to the cell paragraph. */
export interface ExperimentalLayoutTableCellLine {
  readonly start: number;
  /** Exclusive scalar end. */
  readonly end: number;
  readonly width: number;
  readonly font_size: number;
  readonly glyphs: readonly ExperimentalLayoutTableCellGlyph[];
  readonly carets: readonly ExperimentalLayoutTableCellCaret[];
}

/** Glyph geometry in 1/64 pt; add the cell row's x/baseline to paint x/y. */
export interface ExperimentalLayoutTableCellGlyph {
  readonly id: number;
  readonly x: number;
  readonly y: number;
  readonly advance: number;
  /** Scalar offset within the cell paragraph. */
  readonly cluster: number;
  readonly font_size: number;
  readonly font_slot: 0 | 1;
}

/** Cell-paragraph scalar offset and line-relative x in 1/64 pt. */
export interface ExperimentalLayoutTableCellCaret {
  readonly offset: number;
  readonly x: number;
}

/** Inputs extracted from a DOCX in the supported plain-section profile. */
export interface ExperimentalLayoutSection {
  readonly paragraphs: readonly string[];
  readonly spec: ExperimentalLayoutPageSpec;
}

export interface ExperimentalLayoutTextPoint {
  /** Zero-based index into the supplied paragraphs. */
  readonly paragraph: number;
  /** Unicode scalar offset in that paragraph, not a UTF-16 index. */
  readonly offset: number;
}

export interface ExperimentalLayoutHit extends ExperimentalLayoutTextPoint {
  readonly revision: number;
}

/** Which row receives the caret at a shared scalar boundary. */
export type ExperimentalLayoutAffinity = "upstream" | "downstream";

export type ExperimentalLayoutCaretMove = "left" | "right" | "up" | "down" | "lineStart" | "lineEnd";

/** A visual caret belonging to one physical snapshot in the current Wasm instance. */
export interface ExperimentalLayoutVisualPosition {
  readonly point: ExperimentalLayoutTextPoint;
  readonly affinity: ExperimentalLayoutAffinity;
  readonly revision: number;
  readonly snapshotId: number;
  /** Page-local horizontal target in 1/64 pt, retained across vertical moves. */
  readonly preferredX?: number;
}

/** Caret bounds in page-local 1/64 pt. Page and row indices are zero-based. */
export interface ExperimentalLayoutCaretBox {
  readonly page: number;
  readonly row: number;
  readonly x: number;
  readonly top: number;
  readonly bottom: number;
}

/** Selection bounds in page-local 1/64 pt. Page and row indices are zero-based. */
export interface ExperimentalLayoutSelectionRect {
  readonly page: number;
  readonly row: number;
  readonly left: number;
  readonly right: number;
  readonly top: number;
  readonly bottom: number;
}

/** One body hyperlink fragment on a page row, with the full source link's range. */
export interface ExperimentalLayoutLinkRegion {
  readonly paragraph: number;
  /** Inclusive paragraph scalar offset. */
  readonly start: number;
  /** Exclusive paragraph scalar offset. */
  readonly end: number;
  /** Stored target metadata; this API does not navigate. */
  readonly target: string;
  readonly rect: ExperimentalLayoutSelectionRect;
}

export interface ExperimentalLayoutCommentRun {
  readonly text: string;
  readonly bold: boolean;
}

/** A read-only comment story attached to a half-open body scalar range. */
export interface ExperimentalLayoutCommentRange {
  readonly id: number;
  readonly part_name: string;
  readonly paragraph: number;
  readonly start: number;
  /** End paragraph when it differs from the start paragraph. */
  readonly end_paragraph?: number;
  readonly end: number;
  readonly author?: string;
  readonly initials?: string;
  readonly date?: string;
  readonly paragraphs: readonly (readonly ExperimentalLayoutCommentRun[])[];
}

/** One read-only bookmark range in original body coordinates. */
export interface ExperimentalLayoutBookmarkRange {
  readonly name: string;
  readonly paragraph: number;
  /** Inclusive paragraph scalar offset. */
  readonly start: number;
  /** End paragraph when it differs from the start paragraph. */
  readonly end_paragraph?: number;
  /** Exclusive paragraph scalar offset. */
  readonly end: number;
}

/** One same-document link: half-open source scalar offsets and the resolved body bookmark. */
export interface ExperimentalLayoutBookmarkLink {
  readonly paragraph: number;
  readonly start: number;
  readonly end: number;
  readonly target: ExperimentalLayoutBookmarkRange;
}

/** One atomically placed body image. Geometry uses page-local 1/64 pt. */
export interface ExperimentalLayoutImagePlacement {
  /** Zero-based position in the source body. */
  readonly body_index: number;
  /** Internal package part name; pass it to imageBytes, not fetch. */
  readonly part_name: string;
  readonly mime_type: "image/png" | "image/jpeg" | "image/gif" | "image/bmp" | "image/tiff";
  /** Insets in [left, top, right, bottom] order, in 1/1000 percent. */
  readonly crop?: readonly [left: number, top: number, right: number, bottom: number];
  readonly flip_horizontal?: boolean;
  readonly flip_vertical?: boolean;
  readonly rotation_degrees?: 0 | 90 | 180 | 270;
  readonly link_target?: string;
  readonly x: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
}

export type ExperimentalLayoutImagePaint = readonly [
  mime: "image/png" | "image/jpeg" | "image/gif" | "image/bmp",
  bytes: Uint8Array<ArrayBuffer>,
];

export interface ExperimentalLayoutEllipsePlacement {
  readonly body_index: number;
  readonly rgb: readonly [number, number, number];
  readonly x: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
}

/** Offsets are box-relative in 1/64 pt; clusters are local to this text. */
export interface ExperimentalLayoutObjectLabel {
  readonly text: string;
  readonly x: number;
  readonly baseline: number;
  readonly glyphs: readonly (Omit<ExperimentalLayoutTableCellGlyph, "cluster" | "font_slot"> & {
    readonly cluster: number;
    readonly font_slot: 0;
  })[];
}

export type ExperimentalLayoutFractionOperand = ExperimentalLayoutObjectLabel;

/** Page-local shape box and centered box-relative text in 1/64 pt. */
export interface ExperimentalLayoutLabeledShapePlacement {
  readonly body_index: number;
  readonly geometry: "rect" | "ellipse";
  readonly x: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
  readonly fill: readonly [number, number, number];
  readonly outline?: { readonly width: number; readonly rgb: readonly [number, number, number] };
  readonly label: ExperimentalLayoutObjectLabel;
  readonly text_rgb: readonly [number, number, number];
}

/** Atomic text box and box-relative lines in 1/64 pt, not body offsets. */
export interface ExperimentalLayoutTextBoxPlacement {
  readonly body_index: number;
  readonly x: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
  readonly floating: boolean;
  readonly lines: readonly {
    readonly label: ExperimentalLayoutObjectLabel;
    readonly rgb: readonly [number, number, number];
  }[];
}

export interface ExperimentalLayoutChartRect {
  readonly left: number;
  readonly top: number;
  readonly right: number;
  readonly bottom: number;
}

/** A page-local chart box with relative chart paint data, in 1/64 pt. */
export interface ExperimentalLayoutChartPlacement {
  readonly body_index: number;
  readonly part_name: string;
  readonly x: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
  readonly plot: ExperimentalLayoutChartRect;
  readonly zero_y: number;
  readonly ticks: readonly {
    readonly value_hundredths: number;
    readonly y: number;
    readonly label: ExperimentalLayoutObjectLabel;
  }[];
  readonly columns: readonly {
    readonly value_hundredths: number;
    readonly bar?: ExperimentalLayoutChartRect;
    readonly label: ExperimentalLayoutObjectLabel;
  }[];
}

/** A page-local atomic fraction with a box-relative full-width rule, in 1/64 pt. */
export interface ExperimentalLayoutFractionPlacement {
  readonly body_index: number;
  readonly x: number;
  readonly top: number;
  readonly width: number;
  readonly height: number;
  readonly numerator: ExperimentalLayoutFractionOperand;
  readonly denominator: ExperimentalLayoutFractionOperand;
  readonly rule_top: number;
  readonly rule_thickness: number;
}

/** Display metadata, independent of zero-based physical sheet indices. */
export interface ExperimentalLayoutPageNumberLabel {
  readonly number: number;
  readonly text: string;
}

/** A generated vertical gutter rule, in 1/64 point. */
export interface ExperimentalLayoutColumnSeparator {
  readonly x: number;
  readonly top: number;
  readonly bottom: number;
  readonly thickness: number;
}

/** Page-local border stroke band in 1/64 pt, outside the hit layer. */
export interface ExperimentalLayoutPageBorderPaint {
  readonly side: "left" | "right" | "top" | "bottom";
  readonly style: "single" | "dashed";
  readonly rgb: readonly [number, number, number];
  readonly behind: boolean;
  readonly left: number;
  readonly top: number;
  readonly right: number;
  readonly bottom: number;
}

/** Solid underline paint in page-local 1/64 pt, with a half-open scalar range. */
export interface ExperimentalLayoutUnderlineSegment {
  readonly paragraph: number;
  readonly start: number;
  readonly end: number;
  readonly left: number;
  readonly right: number;
  readonly top: number;
  readonly thickness: number;
  /** Null uses the renderer's ordinary text color. */
  readonly rgb: readonly [number, number, number] | null;
}

export interface ExperimentalLayoutReuse {
  readonly shapedHits: number;
  readonly lineHits: number;
  readonly pageHits: number;
}

/** Paragraph-cache accounting only; excludes fonts, snapshots and page checkpoints. */
export interface ExperimentalLayoutCacheStats {
  readonly paragraphs: number;
  readonly wrapVariants: number;
  readonly estimatedBytes: number;
  readonly budgetBytes: number;
}
