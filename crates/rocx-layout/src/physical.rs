use crate::table_layout::{PreparedTable, PreparedTables, TableInput, TableRow};
use std::{
    collections::{HashMap, hash_map::Entry},
    sync::{Arc, OnceLock, Weak},
};

use serde::Serialize;

use crate::{
    FlowAlign, FlowStyle, LayoutSession, LayoutSnapshot, Line, Page, ParagraphInput, ParagraphSize,
    PlacedLine, SectionStart, Widths, Wrap,
};
use crate::{
    glyph_colors::{self, GlyphColorSpan},
    hyperlinks::{self, BodyPaint, PageLinks},
    inline_images::{self, ImageInput, PageImages, PlacedImage, PreparedImages},
    underlines::{self, UnderlineSegment},
};

/// Page dimensions, margin insets and paragraph spacing, all in 1/64 point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PageSpec {
    pub width: i32,
    pub height: i32,
    pub left: i32,
    pub right: i32,
    pub top: i32,
    pub bottom: i32,
    pub space_before: i32,
    pub space_after: i32,
}

/// Owning section ordinal and page specification for a physical sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PageMetrics {
    pub section: usize,
    pub spec: PageSpec,
}

/// Page-local line bounds. Leading lies outside the half-open row box.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Row {
    pub paragraph: usize,
    pub line: usize,
    pub x: i32,
    pub top: i32,
    pub baseline: i32,
    pub bottom: i32,
}

#[derive(Clone, Debug, Serialize)]
pub struct PhysicalSnapshot {
    pub layout: LayoutSnapshot,
    pub rows: Vec<Arc<Vec<Row>>>,
    #[serde(skip)]
    page_metrics: Vec<PageMetrics>,
    #[serde(skip)]
    pub(crate) page_numbering: Vec<crate::page_numbers::NumberingBand>,
    #[serde(skip)]
    pub(crate) line_numbers: Vec<Vec<crate::LineNumberLabel>>,
    #[serde(skip)]
    pub(crate) column_sheets: Vec<Option<ColumnSheet>>,
    #[serde(skip)]
    paragraph_font_slots: Option<Arc<[Option<u8>]>>,
    #[serde(skip)]
    pub(crate) owner: Arc<()>,
    #[serde(skip)]
    pub(crate) session_owner: Arc<()>,
    #[serde(skip)]
    pub(crate) stories: Vec<crate::PageStories>,
    #[serde(skip)]
    pub(crate) list_labels: Vec<Vec<crate::ListLabel>>,
    #[serde(skip)]
    pub(crate) table_rows: Vec<Arc<Vec<TableRow>>>,
    #[serde(skip)]
    pub(crate) text_pages: Option<Vec<usize>>,
    #[serde(skip)]
    pub(crate) glyph_colors: Vec<Vec<GlyphColorSpan>>,
    #[serde(skip)]
    parity_blanks: Vec<usize>,
    #[serde(skip)]
    pub(crate) links: PageLinks,
    #[serde(skip)]
    pub(crate) bookmarks: Vec<crate::BookmarkRange>,
    pub(crate) comment_ranges: Vec<crate::CommentRange>,
    pub(crate) bookmark_links: Vec<crate::BookmarkLink>,
    #[serde(skip)]
    pub(crate) images: PageImages,
    #[serde(skip)]
    pub(crate) underlines: Vec<Vec<UnderlineSegment>>,
    #[serde(skip)]
    pub(crate) footnotes: Vec<Vec<crate::FootnoteGeometry>>,
    #[serde(skip)]
    pub(crate) page_borders: Vec<Option<Arc<[crate::PageBorderPaint]>>>,
}

impl PhysicalSnapshot {
    /// Generated rule in the gutter, if present. It has no source position.
    pub fn page_column_separator(&self, page: usize) -> Option<ColumnSeparator> {
        self.column_sheets.get(page)?.as_ref()?.separator
    }

    /// Return a homogeneous body paragraph's face slot. Tables, mixed-face
    /// paragraphs, and out-of-range indices have no slot. Legacy text uses 0.
    pub fn paragraph_font_slot(&self, paragraph: usize) -> Option<u8> {
        self.layout.paragraphs.get(paragraph)?;
        self.paragraph_font_slots
            .as_ref()
            .map_or(Some(0), |slots| slots.get(paragraph).copied().flatten())
    }

    /// Return the geometry of the zero-based physical page, if it exists.
    pub fn page_metrics(&self, index: usize) -> Option<PageMetrics> {
        self.page_metrics.get(index).copied()
    }

    /// Whether this sheet only exists to satisfy an odd/even section start.
    pub fn is_parity_blank(&self, index: usize) -> Option<bool> {
        self.rows.get(index)?;
        Some(self.parity_blanks.binary_search(&index).is_ok())
    }

    /// Hit a row by page-local point and resolve the nearest scalar caret.
    pub fn hit_test(&self, page: usize, x: i32, y: i32) -> Option<(usize, u32)> {
        self.hit_position(page, x, y)
            .map(|p| (p.point.paragraph, p.point.offset))
    }
}

#[derive(Debug, Default)]
pub(crate) struct PhysicalCache {
    font_metrics: [OnceLock<Result<FontMetrics, String>>; 2],
    paragraphs: Vec<CachedParagraph>,
    sections: Vec<CachedSection>,
}

#[derive(Debug)]
struct CachedSection {
    geometry: SheetBands,
    // Legacy one-section layouts can revalidate pages across append/truncate.
    bounds: Option<(usize, usize)>,
    pages: Vec<ComposedSheet>,
}

#[derive(Debug)]
struct CachedParagraph {
    note_reserve: i32,
    lines: Weak<Vec<Line>>,
    style: FlowStyle,
    table: Option<Arc<PreparedTable>>,
    image_extent: Option<(i32, i32)>,
}

#[derive(Clone, Copy)]
enum Styles<'a> {
    Uniform(FlowStyle),
    Explicit(&'a [FlowStyle]),
}

impl Styles<'_> {
    fn get(self, paragraph: usize) -> FlowStyle {
        match self {
            Self::Uniform(style) => style,
            Self::Explicit(styles) => styles[paragraph],
        }
    }

    fn validate(self) -> Result<(), String> {
        let styles = match &self {
            Self::Uniform(style) => std::slice::from_ref(style),
            Self::Explicit(styles) => styles,
        };
        if styles
            .iter()
            .any(|style| style.before < 0 || style.after < 0)
        {
            return Err("expected nonnegative paragraph spacing".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PageGeometry {
    width: i32,
    left: i32,
    top: i32,
    limit: i32,
}

struct SectionGeometry {
    start: usize,
    end: usize,
    spec: PageSpec,
    page: PageGeometry,
    right_column: Option<PageGeometry>,
    separator_x: Option<i32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SheetBands {
    first: PageGeometry,
    second: Option<PageGeometry>,
}

impl SheetBands {
    fn new(page: PageGeometry, gap: Option<i32>) -> Result<Self, &'static str> {
        let Some(gap) = gap else {
            return Ok(Self {
                first: page,
                second: None,
            });
        };
        let room = i64::from(page.width) - i64::from(gap);
        if gap < 0 || room < 2 || room % 2 != 0 {
            return Err("expected two equal nonempty columns with exactly representable widths");
        }
        let width = (room / 2) as i32;
        let first = PageGeometry { width, ..page };
        let second = PageGeometry {
            left: page.left + width + gap,
            ..first
        };
        Ok(Self {
            first,
            second: Some(second),
        })
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ColumnHitBand {
    pub(crate) left: i32,
    pub(crate) right: i32,
    pub(crate) rows: std::ops::Range<usize>,
}

#[derive(Clone, Debug)]
pub(crate) struct ColumnSheet {
    pub(crate) hits: [ColumnHitBand; 2],
    separator: Option<ColumnSeparator>,
}

/// Paint-only vertical column rule in physical units (1/64 point).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ColumnSeparator {
    pub x: i32,
    pub top: i32,
    pub bottom: i32,
    pub thickness: i32,
}

const COLUMN_SEPARATOR_THICKNESS: i32 = 13;

struct LineBox {
    left: i64,
    right: i64,
}

impl LineBox {
    fn width(&self) -> i64 {
        self.right - self.left
    }
}

impl PageGeometry {
    /// Endpoints relative to the page content area, before alignment.
    fn line_box(self, style: FlowStyle, first: bool) -> LineBox {
        LineBox {
            left: i64::from(style.left)
                + if first {
                    i64::from(style.first_line)
                } else {
                    0
                },
            right: i64::from(self.width) - i64::from(style.right),
        }
    }

    fn paragraph_widths(self, style: FlowStyle, paragraph: usize) -> Result<Widths, String> {
        let first = self.line_box(style, true);
        let rest = self.line_box(style, false);
        if first.left < 0 || style.left < 0 || style.right < 0 {
            return Err(format!(
                "paragraph {paragraph}: indents must stay within the page content area"
            ));
        }
        let positive_width = |line: LineBox, kind| {
            i32::try_from(line.width())
                .ok()
                .filter(|&width| width > 0)
                .ok_or_else(|| format!("paragraph {paragraph}: {kind} line has no usable width"))
        };
        Ok(Widths {
            first: positive_width(first, "first")?,
            rest: positive_width(rest, "continuation")?,
        })
    }
}

impl TryFrom<PageSpec> for PageGeometry {
    type Error = String;

    fn try_from(spec: PageSpec) -> Result<Self, Self::Error> {
        let width = i64::from(spec.width) - i64::from(spec.left) - i64::from(spec.right);
        let limit = i64::from(spec.height) - i64::from(spec.bottom);
        if [spec.left, spec.right, spec.top, spec.bottom]
            .iter()
            .any(|&value| value < 0)
            || width <= 0
            || limit <= i64::from(spec.top)
        {
            return Err("expected positive page content area and nonnegative margins".into());
        }
        // Nonnegative insets keep both values within the page's i32 dimensions.
        Ok(Self {
            width: width as i32,
            left: spec.left,
            top: spec.top,
            limit: limit as i32,
        })
    }
}

type Cursor = (usize, usize);

#[derive(Clone, Copy)]
struct FlowLines<'a> {
    footnotes: &'a [(usize, i32)],
    paragraphs: &'a [Arc<Vec<Line>>],
    tables: Option<&'a PreparedTables>,
    images: Option<&'a PreparedImages<'a>>,
}

#[derive(Default)]
struct Layers<'a> {
    footnotes: &'a [rocx::editor::layout_bridge::ResolvedFootnote],
    tables: Option<&'a PreparedTables>,
    images: Option<&'a PreparedImages<'a>>,
    paint: BodyPaint<'a>,
    tab_stops: &'a [Vec<crate::text::TabStop>],
    face_plans: &'a [crate::FacePlan<'a>],
    draft_wraps: Option<DraftWraps<'a>>,
}

struct DraftWraps<'a> {
    prior: &'a [Arc<Vec<Line>>],
    edited: usize,
}

pub(crate) struct SectionAssets<'a> {
    pub(crate) footnotes: &'a [rocx::editor::layout_bridge::ResolvedFootnote],
    pub(crate) tables: &'a [TableInput],
    pub(crate) images: &'a [ImageInput],
    pub(crate) paint: BodyPaint<'a>,
    pub(crate) tab_stops: &'a [Vec<crate::text::TabStop>],
}

impl<'a> FlowLines<'a> {
    fn note_reserve(self, block: usize) -> i32 {
        self.footnotes
            .binary_search_by_key(&block, |&(index, _)| index)
            .map_or(0, |index| self.footnotes[index].1)
    }
    fn table(self, block: usize) -> Option<&'a Arc<PreparedTable>> {
        self.tables?.get(&block)
    }

    fn image(self, block: usize) -> Option<&'a ImageInput> {
        self.images?
            .get(&block)
            .copied()
            .filter(|image| image.floating_box().is_none())
    }

    fn next(self, (mut block, mut line): Cursor) -> Option<Cursor> {
        while let Some(text) = self.paragraphs.get(block) {
            let count = if self.image(block).is_some() {
                1
            } else {
                self.table(block)
                    .map_or(text.len(), |table| table.unit_count())
            };
            if line < count {
                return Some((block, line));
            }
            block += 1;
            line = 0;
        }
        None
    }
}

#[derive(Clone, Copy, Debug)]
struct FlowTail {
    cursor: Cursor,
    bottom: i32,
    gap: i64,
    non_text: bool,
}

#[derive(Clone, Debug)]
struct ComposedPage {
    note_reserve: i32,
    rows: Arc<Vec<Row>>,
    tables: Arc<Vec<TableRow>>,
    images: Option<Arc<Vec<PlacedImage>>>,
    layout: Page,
    start: Cursor,
    tail: FlowTail,
    next: Option<Cursor>,
    widow_split: bool,
}

#[derive(Clone, Debug)]
struct ComposedSheet {
    first: ComposedPage,
    right: Option<Box<ComposedRightColumn>>,
}

#[derive(Clone, Debug)]
struct ComposedRightColumn {
    band: ComposedPage,
    rows: Arc<Vec<Row>>,
    layout: Page,
}

impl ComposedSheet {
    fn new(first: ComposedPage, second: Option<ComposedPage>) -> Self {
        let right = second.map(|second| {
            Box::new(ComposedRightColumn {
                rows: Arc::new(
                    first
                        .rows
                        .iter()
                        .chain(second.rows.iter())
                        .cloned()
                        .collect(),
                ),
                layout: Page {
                    lines: first
                        .layout
                        .lines
                        .iter()
                        .chain(second.layout.lines.iter())
                        .cloned()
                        .collect(),
                },
                band: second,
            })
        });
        Self { first, right }
    }

    fn next(&self) -> Option<Cursor> {
        self.right
            .as_ref()
            .map_or(self.first.next, |right| right.band.next)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Metrics {
    ascent: i64,
    descent: i64,
    gap: i64,
    minimum: i64,
}

impl Metrics {
    fn height(self) -> i64 {
        (self.ascent + self.descent).max(self.minimum)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FontMetrics {
    units: Metrics,
    em: i64,
}

impl FontMetrics {
    fn from_font(font: &[u8]) -> Result<Self, String> {
        let face = rustybuzz::Face::from_slice(font, 0).ok_or("invalid font face at index 0")?;
        Ok(Self {
            em: i64::from(face.units_per_em()),
            units: Metrics {
                ascent: i64::from(face.ascender()).max(0),
                descent: (-i64::from(face.descender())).max(0),
                // Negative leading would overlap row hit boxes.
                gap: i64::from(face.line_gap()).max(0),
                minimum: 0,
            },
        })
    }

    fn scale(self, size: i32) -> Result<Metrics, String> {
        let scale = |units: i64| (units * i64::from(size) + self.em / 2) / self.em;
        let metrics = Metrics {
            ascent: scale(self.units.ascent),
            descent: scale(self.units.descent),
            gap: scale(self.units.gap),
            minimum: 0,
        };
        if !(1..=i64::from(i32::MAX)).contains(&metrics.height()) {
            return Err("font row height is zero or overflows layout coordinates".into());
        }
        Ok(metrics)
    }
}

struct RowMetrics {
    font: FontMetrics,
    // Only sizes encountered in this pass; edits do not grow the session cache.
    by_size: HashMap<i32, Metrics>,
}

impl RowMetrics {
    fn new(font: FontMetrics) -> Self {
        Self {
            font,
            by_size: HashMap::new(),
        }
    }

    fn get(&mut self, size: i32) -> Result<Metrics, String> {
        match self.by_size.entry(size) {
            Entry::Occupied(entry) => Ok(*entry.get()),
            Entry::Vacant(entry) => Ok(*entry.insert(self.font.scale(size)?)),
        }
    }

    fn row(&mut self, style: FlowStyle, index: usize, line: &Line) -> Result<Metrics, String> {
        let natural = self.get(style.row_size(index, line))?;
        let mut minimum = i64::from(style.line_minimum);
        if let Some(multiplier) = style.line_multiplier {
            // Scale the single-line advance, including internal font leading.
            // Keep the original leading between rows; the extra space belongs
            // to this row's reservation, not its baseline or hit box.
            let stride = i128::from(natural.height() + natural.gap);
            let scaled = (stride * i128::from(multiplier) + 120) / 240;
            let height = scaled - i128::from(natural.gap);
            minimum = i64::from(
                i32::try_from(height)
                    .map_err(|_| "paragraph auto line height exceeds layout range")?,
            );
        }
        Ok(Metrics { minimum, ..natural })
    }
}

struct BodyMetrics<'a> {
    primary: RowMetrics,
    alternate: Option<RowMetrics>,
    face_plans: &'a [crate::FacePlan<'a>],
}

impl BodyMetrics<'_> {
    fn for_paragraph(&mut self, paragraph: usize) -> &mut RowMetrics {
        if self
            .face_plans
            .get(paragraph)
            .is_some_and(|plan| plan.default == 1)
        {
            self.alternate.as_mut().expect("validated alternate face")
        } else {
            &mut self.primary
        }
    }
}

enum StoryBand<'a> {
    Top,
    Bottom,
    IndependentLines,
    WeightedCell {
        plan: crate::FacePlan<'a>,
        independent_lines: bool,
    },
}

impl LayoutSession {
    pub(super) fn shape_fonts<'a>(
        &'a self,
        plan: crate::FacePlan<'a>,
    ) -> Result<crate::text::ShapeFonts<'a>, String> {
        let mut bytes = [None; 2];
        for slot in std::iter::once(plan.default).chain(plan.spans.iter().map(|span| span.slot)) {
            let font = self
                .font_for_slot(slot)
                .ok_or_else(|| format!("unavailable font slot {slot}"))?;
            bytes[usize::from(slot)] = Some(font);
        }
        if bytes.iter().all(Option::is_some) {
            self.verify_equal_face_metrics()?;
        }
        Ok(crate::text::ShapeFonts { bytes, plan })
    }

    pub(super) fn verify_equal_face_metrics(&self) -> Result<(), String> {
        let regular = self.physical_font_metrics(0)?;
        let alternate = self.physical_font_metrics(1)?;
        if regular.em != alternate.em {
            return Err("mixed font faces require equal units per em".into());
        }
        if regular != alternate {
            return Err("mixed font faces require equal vertical metrics".into());
        }
        Ok(())
    }

    pub(super) fn layout_locked_weight_control(
        &mut self,
        flow: &rocx::editor::layout_bridge::ResolvedLockedWeightFlow,
        spec: PageSpec,
    ) -> Result<PhysicalSnapshot, String> {
        let styles = flow
            .spacing
            .iter()
            .copied()
            .map(|spacing| {
                let mut style = FlowStyle::default();
                crate::import::apply_resolved_spacing(&mut style, spacing)?;
                Ok(style)
            })
            .collect::<Result<Vec<_>, String>>()?;
        let sizes = flow
            .languages
            .iter()
            .map(|&language| ParagraphSize {
                language,
                ..ParagraphSize::uniform(self.size)
            })
            .collect::<Vec<_>>();
        self.layout_weighted_body(
            &flow.text,
            flow.control_paragraph,
            flow.bold_range.as_ref(),
            spec,
            Some(&styles),
            Some(&sizes),
        )
    }

    pub(super) fn layout_weighted_body(
        &mut self,
        text: &[String],
        paragraph: usize,
        bold_range: Option<&std::ops::Range<u32>>,
        spec: PageSpec,
        styles: Option<&[FlowStyle]>,
        sizes: Option<&[ParagraphSize]>,
    ) -> Result<PhysicalSnapshot, String> {
        let mut spans = Vec::new();
        let mut plans = vec![crate::FacePlan::default(); text.len()];
        if let Some(range) = bold_range {
            let end = u32::try_from(text[paragraph].len()).map_err(|_| "too many scalars")?;
            spans.extend([
                crate::FaceSpan {
                    end: range.start,
                    slot: 0,
                },
                crate::FaceSpan {
                    end: range.end,
                    slot: 1,
                },
            ]);
            if range.end < end {
                spans.push(crate::FaceSpan { end, slot: 0 });
            }
            plans[paragraph].spans = &spans;
        }
        self.layout_page_plan(
            text,
            &[crate::SectionPages::next(text.len(), spec)],
            styles.map_or_else(|| Styles::Uniform(FlowStyle::default()), Styles::Explicit),
            sizes,
            false,
            Layers {
                face_plans: &plans,
                ..Layers::default()
            },
        )
    }

    fn physical_font_metrics(&self, slot: u8) -> Result<FontMetrics, String> {
        let font = self.font_for_slot(slot).ok_or("unavailable font slot")?;
        self.physical.font_metrics[usize::from(slot)]
            .get_or_init(|| FontMetrics::from_font(font))
            .clone()
    }

    /// Lay out a single section with fixed page and paragraph geometry.
    ///
    /// Paragraph before-spacing stays with its first row, even at page top.
    /// Between paragraphs on the same page, the larger of before-spacing,
    /// after-spacing and font leading sets the gap. Rows may split a paragraph
    /// across pages.
    pub fn layout_pages(
        &mut self,
        paragraphs: &[String],
        spec: PageSpec,
    ) -> Result<PhysicalSnapshot, String> {
        self.layout_styled_pages(
            paragraphs,
            spec,
            Styles::Uniform(FlowStyle {
                before: spec.space_before,
                after: spec.space_after,
                ..FlowStyle::default()
            }),
            None,
        )
    }

    /// Lay out one absolute placement style per paragraph, ignoring the
    /// uniform spacing fields in `spec`. A break-before flag starts the
    /// paragraph on a new page only if the current page already has rows.
    /// Keep-lines also starts a new page if the whole paragraph fits there
    /// but would split on the current page.
    pub(crate) fn layout_flow_pages(
        &mut self,
        text: &[String],
        spec: PageSpec,
        styles: &[FlowStyle],
    ) -> Result<PhysicalSnapshot, String> {
        self.layout_styled_pages(text, spec, Styles::Explicit(styles), None)
    }

    /// Lay out resolved size profiles with the same spacing and alignment
    /// rules as uniform flow.
    pub(crate) fn layout_sized_pages(
        &mut self,
        text: &[String],
        spec: PageSpec,
        styles: &[FlowStyle],
        sizes: &[ParagraphSize],
    ) -> Result<PhysicalSnapshot, String> {
        self.layout_styled_pages(text, spec, Styles::Explicit(styles), Some(sizes))
    }

    /// Lay out sized body paragraphs in one section, one face slot per paragraph.
    pub(crate) fn layout_direct_font_pages(
        &mut self,
        text: &[String],
        spec: PageSpec,
        styles: &[FlowStyle],
        sizes: &[ParagraphSize],
        face_slots: &[u8],
    ) -> Result<PhysicalSnapshot, String> {
        self.layout_font_page_plan(
            text,
            &[crate::SectionPages::next(text.len(), spec)],
            styles,
            sizes,
            face_slots,
            false,
        )
    }

    pub(crate) fn layout_sectioned_direct_font_pages(
        &mut self,
        text: &[String],
        sections: &[crate::SectionPages],
        styles: &[FlowStyle],
        sizes: &[ParagraphSize],
        face_slots: &[u8],
    ) -> Result<PhysicalSnapshot, String> {
        self.layout_font_page_plan(text, sections, styles, sizes, face_slots, true)
    }

    fn layout_font_page_plan(
        &mut self,
        text: &[String],
        sections: &[crate::SectionPages],
        styles: &[FlowStyle],
        sizes: &[ParagraphSize],
        face_slots: &[u8],
        sectioned: bool,
    ) -> Result<PhysicalSnapshot, String> {
        if self.direct_font_names().is_none() {
            return Err("direct font layout requires a two-face catalog".into());
        }
        if face_slots.len() != text.len() {
            return Err("expected one font slot per paragraph".into());
        }
        if let Some((index, slot)) = face_slots.iter().enumerate().find(|&(_, &slot)| slot > 1) {
            return Err(format!("paragraph {index}: unavailable font slot {slot}"));
        }
        let face_plans: Vec<_> = face_slots
            .iter()
            .map(|&default| crate::FacePlan {
                default,
                spans: &[],
            })
            .collect();
        self.layout_page_plan(
            text,
            sections,
            Styles::Explicit(styles),
            Some(sizes),
            sectioned,
            Layers {
                face_plans: &face_plans,
                ..Layers::default()
            },
        )
    }

    /// Lay out nonempty consecutive NextPage sections using global body indices.
    pub(crate) fn layout_sectioned_pages(
        &mut self,
        text: &[String],
        sections: &[crate::SectionPages],
        styles: &[FlowStyle],
        sizes: &[ParagraphSize],
    ) -> Result<PhysicalSnapshot, String> {
        self.layout_page_plan(
            text,
            sections,
            Styles::Explicit(styles),
            Some(sizes),
            true,
            Layers::default(),
        )
    }

    pub(crate) fn layout_sectioned_table_pages(
        &mut self,
        text: &[String],
        sections: &[crate::SectionPages],
        styles: &[FlowStyle],
        sizes: &[ParagraphSize],
        input: &[TableInput],
    ) -> Result<PhysicalSnapshot, String> {
        if input.is_empty() {
            return self.layout_sectioned_pages(text, sections, styles, sizes);
        }
        let tables = self.prepare_tables(input, sections)?;
        self.layout_page_plan(
            text,
            sections,
            Styles::Explicit(styles),
            Some(sizes),
            true,
            Layers {
                tables: Some(&tables),
                ..Layers::default()
            },
        )
    }

    pub(crate) fn layout_sectioned_painted_pages(
        &mut self,
        text: &[String],
        sections: &[crate::SectionPages],
        styles: &[FlowStyle],
        sizes: &[ParagraphSize],
        input: &[TableInput],
        paint: BodyPaint<'_>,
    ) -> Result<PhysicalSnapshot, String> {
        if paint.colors.iter().all(Vec::is_empty)
            && paint.links.iter().all(Vec::is_empty)
            && paint.underlines.iter().all(Vec::is_empty)
        {
            return self.layout_sectioned_table_pages(text, sections, styles, sizes, input);
        }
        let tables = (!input.is_empty())
            .then(|| self.prepare_tables(input, sections))
            .transpose()?;
        self.layout_page_plan(
            text,
            sections,
            Styles::Explicit(styles),
            Some(sizes),
            true,
            Layers {
                tables: tables.as_ref(),
                paint,
                ..Layers::default()
            },
        )
    }

    pub(crate) fn layout_sectioned_asset_pages(
        &mut self,
        text: &[String],
        sections: &[crate::SectionPages],
        styles: &[FlowStyle],
        sizes: &[ParagraphSize],
        SectionAssets {
            footnotes,
            tables,
            images,
            paint,
            tab_stops,
        }: SectionAssets<'_>,
    ) -> Result<PhysicalSnapshot, String> {
        if footnotes.is_empty() && images.is_empty() && tab_stops.iter().all(Vec::is_empty) {
            return self
                .layout_sectioned_painted_pages(text, sections, styles, sizes, tables, paint);
        }
        let images = inline_images::prepare(images, sections)?;
        let tables = (!tables.is_empty())
            .then(|| self.prepare_tables(tables, sections))
            .transpose()?;
        if tables
            .as_ref()
            .is_some_and(|tables| images.keys().any(|index| tables.contains_key(index)))
        {
            return Err("image and table projections overlap".into());
        }
        self.layout_page_plan(
            text,
            sections,
            Styles::Explicit(styles),
            Some(sizes),
            true,
            Layers {
                footnotes,
                tables: tables.as_ref(),
                images: (!images.is_empty()).then_some(&images),
                paint,
                tab_stops,
                ..Layers::default()
            },
        )
    }

    /// Compose one read-only story within a page band, independently of body
    /// pagination. The first or last row box is flush with its anchored edge.
    pub(crate) fn layout_story_band(
        &mut self,
        text: &[String],
        styles: &[FlowStyle],
        sizes: &[ParagraphSize],
        spec: PageSpec,
        bottom_anchor: bool,
    ) -> Result<(LayoutSnapshot, Arc<Vec<Row>>), String> {
        let anchor = if bottom_anchor {
            StoryBand::Bottom
        } else {
            StoryBand::Top
        };
        self.layout_bounded_story(text, styles, sizes, spec, anchor)
            .map(|(layout, rows, _)| (layout, rows))
    }

    /// Use the story's cached wrapping and physical line geometry, but
    /// validate every line as a potentially independent paint band.
    pub(crate) fn layout_split_cell(
        &mut self,
        text: &String,
        size: &ParagraphSize,
        spec: PageSpec,
    ) -> Result<(LayoutSnapshot, Arc<Vec<Row>>), String> {
        self.layout_bounded_story(
            std::slice::from_ref(text),
            &[FlowStyle::default()],
            std::slice::from_ref(size),
            spec,
            StoryBand::IndependentLines,
        )
        .map(|(layout, rows, _)| (layout, rows))
    }

    pub(crate) fn layout_weighted_cell(
        &mut self,
        text: &String,
        size: &ParagraphSize,
        spec: PageSpec,
        spans: &[crate::FaceSpan],
        independent_lines: bool,
        style: FlowStyle,
    ) -> Result<(LayoutSnapshot, Arc<Vec<Row>>, i32), String> {
        if self.weight_pair_bold.is_none() {
            return Err("weighted cells require the pinned weight-pair session".into());
        }
        self.layout_bounded_story(
            std::slice::from_ref(text),
            &[style],
            std::slice::from_ref(size),
            spec,
            StoryBand::WeightedCell {
                plan: crate::FacePlan { default: 0, spans },
                independent_lines,
            },
        )
    }

    fn layout_bounded_story(
        &mut self,
        text: &[String],
        styles: &[FlowStyle],
        sizes: &[ParagraphSize],
        spec: PageSpec,
        mode: StoryBand<'_>,
    ) -> Result<(LayoutSnapshot, Arc<Vec<Row>>, i32), String> {
        if styles.len() != text.len() {
            return Err("expected one flow style per paragraph".into());
        }
        let styles = Styles::Explicit(styles);
        styles.validate()?;
        let band = PageGeometry::try_from(spec)?;
        let face_plans = match &mode {
            StoryBand::WeightedCell { plan, .. } => std::slice::from_ref(plan),
            _ => &[],
        };
        let (paragraphs, reuse) = self.paragraph_geometry_filtered(
            text,
            |index| {
                Ok(crate::Wrap {
                    widths: band.paragraph_widths(styles.get(index), index)?,
                    justify: false,
                })
            },
            sizes,
            &[],
            face_plans,
            |_| crate::ParagraphInput::Text,
        )?;
        let flow = FlowLines {
            footnotes: &[],
            paragraphs: &paragraphs,
            tables: None,
            images: None,
        };
        let start = flow.next((0, 0)).ok_or("story band has no rows")?;
        let mut metrics = BodyMetrics {
            primary: RowMetrics::new(self.physical_font_metrics(0)?),
            alternate: None,
            face_plans: &[],
        };
        let mut page = compose_page(flow, styles, band, &mut metrics, start, 0)?;
        if page.next.is_some() {
            return Err("story rows do not fit on one page within the band".into());
        }
        if matches!(mode, StoryBand::Top)
            && i64::from(page.tail.bottom) + i64::from(styles.get(page.tail.cursor.0).after)
                > i64::from(band.limit)
        {
            return Err("header paragraph spacing does not fit its margin band".into());
        }
        let mut occupied = page.rows.last().unwrap().bottom;
        if matches!(mode, StoryBand::WeightedCell { .. }) && styles.get(0) != FlowStyle::default() {
            occupied = page
                .tail
                .bottom
                .checked_add(styles.get(0).after)
                .filter(|&end| end <= band.limit)
                .ok_or("weighted cell paragraph spacing does not fit its row band")?;
        }
        if matches!(mode, StoryBand::Bottom) {
            let offset = band.limit - page.rows.last().unwrap().bottom;
            for row in Arc::make_mut(&mut page.rows) {
                row.top += offset;
                row.baseline += offset;
                row.bottom += offset;
            }
        }
        let face =
            rustybuzz::Face::from_slice(&self.font, 0).ok_or("invalid font face at index 0")?;
        let alt = if matches!(mode, StoryBand::WeightedCell { .. }) {
            Some(
                self.weight_pair_bold
                    .as_ref()
                    .and_then(|font| rustybuzz::Face::from_slice(font, 0))
                    .ok_or("invalid bold cell face at index 0")?,
            )
        } else {
            None
        };
        validate_story_bounds(
            &paragraphs,
            &page.rows,
            styles,
            band,
            [Some(&face), alt.as_ref()],
            matches!(
                mode,
                StoryBand::IndependentLines
                    | StoryBand::WeightedCell {
                        independent_lines: true,
                        ..
                    }
            ),
        )?;
        Ok((
            LayoutSnapshot {
                paragraphs,
                pages: vec![page.layout],
                reuse,
            },
            page.rows,
            occupied,
        ))
    }

    fn layout_styled_pages(
        &mut self,
        paragraphs: &[String],
        spec: PageSpec,
        styles: Styles<'_>,
        sizes: Option<&[ParagraphSize]>,
    ) -> Result<PhysicalSnapshot, String> {
        self.layout_page_plan(
            paragraphs,
            &[crate::SectionPages::next(paragraphs.len(), spec)],
            styles,
            sizes,
            false,
            Layers::default(),
        )
    }

    /// Only a source-bound draft can guarantee that all other paragraph
    /// inputs (including widths and span sizes) are unchanged.
    pub(crate) fn reflow_working_pages(
        &mut self,
        text: &[String],
        spec: PageSpec,
        styles: &[FlowStyle],
        sizes: &[ParagraphSize],
        previous: &PhysicalSnapshot,
        edited: usize,
    ) -> Result<PhysicalSnapshot, String> {
        let prior = &previous.layout.paragraphs;
        debug_assert_eq!(prior.len(), text.len());
        debug_assert!(edited < text.len());
        self.layout_page_plan(
            text,
            &[crate::SectionPages::next(text.len(), spec)],
            Styles::Explicit(styles),
            (!sizes.is_empty()).then_some(sizes),
            false,
            Layers {
                draft_wraps: Some(DraftWraps { prior, edited }),
                ..Layers::default()
            },
        )
    }

    fn layout_page_plan(
        &mut self,
        paragraphs: &[String],
        sections: &[crate::SectionPages],
        styles: Styles<'_>,
        sizes: Option<&[ParagraphSize]>,
        sectioned: bool,
        Layers {
            footnotes,
            tables,
            images,
            paint,
            tab_stops,
            face_plans,
            draft_wraps,
        }: Layers<'_>,
    ) -> Result<PhysicalSnapshot, String> {
        if matches!(styles, Styles::Explicit(styles) if styles.len() != paragraphs.len()) {
            return Err("expected one flow style per paragraph".into());
        }
        if !face_plans.is_empty() && face_plans.len() != paragraphs.len() {
            return Err("expected one font face plan per paragraph".into());
        }
        if sections.last().map(|s| s.end) != Some(paragraphs.len()) {
            return Err("expected sections covering all paragraphs".into());
        }
        let mut plan = Vec::with_capacity(sections.len());
        let mut start = 0;
        for (index, section) in sections.iter().enumerate() {
            if index == 0 && section.start != SectionStart::Next {
                return Err("the first section cannot request parity padding".into());
            }
            if sectioned && (section.end <= start || section.end > paragraphs.len()) {
                return Err(format!(
                    "section {index}: expected a nonempty paragraph range within the body"
                ));
            }
            let page = PageGeometry::try_from(section.spec).map_err(|e| {
                if sectioned {
                    format!("section {index}: {e}")
                } else {
                    e
                }
            })?;
            let bands = SheetBands::new(page, section.columns.map(|columns| columns.gap))
                .map_err(|error| format!("section {index}: {error}"))?;
            if bands.second.is_some()
                && (section.start != SectionStart::Next
                    || !footnotes.is_empty()
                    || tables.is_some_and(|tables| !tables.is_empty())
                    || images.is_some_and(|images| !images.is_empty())
                    || (start..section.end).any(|index| {
                        let style = styles.get(index);
                        style.page_break_before
                            || style.keep_lines
                            || style.keep_next
                            || style.widow_control
                    }))
            {
                return Err(format!(
                    "section {index}: unsupported two-column flow interaction"
                ));
            }
            let separator_x = if let Some(columns) = section.columns.filter(|c| c.separator) {
                if columns.gap < COLUMN_SEPARATOR_THICKNESS || columns.gap % 2 != 0 {
                    return Err(format!(
                        "section {index}: column separator needs an exactly centered rule inside the gutter"
                    ));
                }
                if (start..section.end).any(|i| {
                    let style = styles.get(i);
                    style.before != 0 || style.after != 0
                }) {
                    return Err(format!(
                        "section {index}: column separator with paragraph spacing is unsupported"
                    ));
                }
                Some(bands.first.left + bands.first.width + columns.gap / 2)
            } else {
                None
            };
            plan.push(SectionGeometry {
                start,
                end: section.end,
                spec: section.spec,
                page: bands.first,
                right_column: bands.second,
                separator_x,
            });
            start = section.end;
        }
        styles.validate()?;
        let mut metrics = BodyMetrics {
            primary: RowMetrics::new(self.physical_font_metrics(0)?),
            alternate: face_plans
                .iter()
                .any(|plan| plan.default == 1)
                .then(|| self.physical_font_metrics(1).map(RowMetrics::new))
                .transpose()?,
            face_plans,
        };
        let width_for = |index| {
            let section = &plan[plan.partition_point(|section| section.end <= index)];
            let widths = section.page.paragraph_widths(styles.get(index), index)?;
            if tab_stops
                .get(index)
                .and_then(|stops| stops.last())
                .is_some_and(|stop| {
                    stop.alignment != crate::text::TabAlignment::PeriodicLeft
                        && stop.position > widths.first.min(widths.rest)
                })
            {
                return Err(format!(
                    "body block {index}: explicit tab stop exceeds the text width"
                ));
            }
            Ok(widths)
        };
        if sizes.is_none() {
            // Legacy validation also applies to a document with no rows.
            metrics.primary.get(self.size)?;
        }
        let (geometry, mut reuse) =
            if sizes.is_none() && draft_wraps.is_none() && face_plans.is_empty() {
                self.paragraph_geometry_for(paragraphs, width_for)?
            } else {
                self.paragraph_geometry_filtered(
                    paragraphs,
                    |index| {
                        Ok(Wrap {
                            widths: width_for(index)?,
                            justify: styles.get(index).align == FlowAlign::Justify,
                        })
                    },
                    sizes.unwrap_or_default(),
                    tab_stops,
                    face_plans,
                    |index| {
                        if tables.is_some_and(|t| t.contains_key(&index))
                            || images
                                .and_then(|i| i.get(&index))
                                .is_some_and(|image| image.floating_box().is_none())
                        {
                            ParagraphInput::NonText
                        } else if let Some(draft) = &draft_wraps
                            && index != draft.edited
                        {
                            ParagraphInput::PriorWrap(&draft.prior[index])
                        } else {
                            ParagraphInput::Text
                        }
                    },
                )?
            };
        glyph_colors::validate(&geometry, paint.colors, "body block")?;
        hyperlinks::validate(&geometry, paint.links, "body block")?;
        let underline_metrics = underlines::validate(&self.font, &geometry, paint.underlines)?;
        let mut prepared_notes = Vec::with_capacity(footnotes.len());
        if !footnotes.is_empty() {
            if (0..paragraphs.len()).any(|index| {
                let style = styles.get(index);
                style.keep_next || style.keep_lines || style.widow_control
            }) {
                return Err("footnotes with keep or widow rules are unsupported".into());
            }
            for note in footnotes {
                let section = plan
                    .get(plan.partition_point(|section| section.end <= note.body_index))
                    .ok_or("footnote reference has no owning section")?;
                let body = &geometry[note.body_index];
                let size = body.first().map_or(self.size, |line| line.font_size);
                prepared_notes.push(self.prepare_footnote(note, body, section.spec, size)?);
            }
        }
        let reserves: Vec<_> = prepared_notes
            .iter()
            .map(|note| (note.paragraph, note.reserve))
            .collect();
        let resolved_styles = match styles {
            Styles::Explicit(styles) if styles.iter().any(|style| style.keep_next) => {
                let mut resolved = styles.to_vec();
                resolve_keep_next(&geometry, &mut resolved, &plan, &mut metrics)?;
                Some(resolved)
            }
            _ => None,
        };
        let styles = resolved_styles.as_deref().map_or(styles, Styles::Explicit);
        reuse.page_hits = self.physical.paginate(
            FlowLines {
                footnotes: &reserves,
                paragraphs: &geometry,
                tables,
                images,
            },
            styles,
            &plan,
            sectioned,
            &mut metrics,
        )?;
        let count = self.physical.sections.iter().map(|s| s.pages.len()).sum();
        let mut pages = Vec::with_capacity(count);
        let mut rows = Vec::with_capacity(count);
        let mut page_metrics = Vec::with_capacity(count);
        let mut table_rows = Vec::new();
        let mut parity_blanks = Vec::new();
        let mut column_sheets = plan
            .iter()
            .any(|section| section.right_column.is_some())
            .then(|| Vec::with_capacity(count));
        let mut page_images = PageImages::default();
        let floating =
            images.and_then(|images| images.values().find_map(|image| image.floating_box()));
        for (section, (geometry, cached)) in plan.iter().zip(&self.physical.sections).enumerate() {
            let next_is_odd = rows.len().is_multiple_of(2);
            let needs_blank = match sections[section].start {
                SectionStart::Next => false,
                SectionStart::Odd => !next_is_odd,
                SectionStart::Even => next_is_odd,
            };
            if needs_blank {
                if let Some(columns) = &mut column_sheets {
                    columns.push(None);
                }
                parity_blanks.push(rows.len());
                rows.push(Arc::new(Vec::new()));
                pages.push(Page {
                    lines: Arc::from([]),
                });
                if tables.is_some() {
                    table_rows.push(Arc::new(Vec::new()));
                }
                if let Some(images) = images {
                    page_images.push_page(&[], images);
                }
                page_metrics.push(PageMetrics {
                    section: section - 1,
                    spec: plan[section - 1].spec,
                });
            }
            for sheet in &cached.pages {
                let page = &sheet.first;
                let (layout, placed) = sheet
                    .right
                    .as_ref()
                    .map_or((&page.layout, &page.rows), |right| {
                        (&right.layout, &right.rows)
                    });
                pages.push(layout.clone());
                rows.push(Arc::clone(placed));
                if let Some(columns) = &mut column_sheets {
                    columns.push(geometry.right_column.map(|right| {
                        let band = |page: PageGeometry, rows| ColumnHitBand {
                            left: page.left,
                            right: page.left + page.width,
                            rows,
                        };
                        let split = page.rows.len();
                        let separator = geometry.separator_x.map(|x| ColumnSeparator {
                            x,
                            top: geometry.spec.top,
                            bottom: if sheet.next().is_some() {
                                geometry.spec.height - geometry.spec.bottom
                            } else {
                                // A final sheet uses the deepest occupied column,
                                // even when its second band has no rows.
                                page.rows
                                    .last()
                                    .into_iter()
                                    .chain(
                                        sheet
                                            .right
                                            .iter()
                                            .filter_map(|right| right.band.rows.last()),
                                    )
                                    .map(|row| row.bottom)
                                    .max()
                                    .unwrap_or(geometry.spec.top)
                            },
                            thickness: COLUMN_SEPARATOR_THICKNESS,
                        });
                        ColumnSheet {
                            hits: [
                                band(geometry.page, 0..split),
                                band(right, split..placed.len()),
                            ],
                            separator,
                        }
                    }));
                }
                if tables.is_some() {
                    table_rows.push(Arc::clone(&page.tables));
                }
                if let Some(images) = images {
                    page_images
                        .push_page(page.images.as_deref().map_or(&[], Vec::as_slice), images);
                    if let Some(box_) = floating
                        && placed
                            .binary_search_by_key(&box_.body_index, |row| row.paragraph)
                            .is_ok()
                    {
                        page_images.push_floating_box(box_);
                    }
                }
                page_metrics.push(PageMetrics {
                    section,
                    spec: geometry.spec,
                });
            }
        }
        let text_pages = rows.iter().any(|rows| rows.is_empty()).then(|| {
            rows.iter()
                .enumerate()
                .filter_map(|(page, rows)| (!rows.is_empty()).then_some(page))
                .collect()
        });
        let glyph_colors = glyph_colors::paint(&rows, &geometry, paint.colors);
        let footnotes = crate::footnotes::place(prepared_notes, &rows, &geometry);
        let paragraph_font_slots = (!face_plans.is_empty() || tables.is_some()).then(|| {
            (0..paragraphs.len())
                .map(|index| {
                    if tables.is_some_and(|tables| tables.contains_key(&index)) {
                        return None;
                    }
                    let plan = face_plans.get(index).copied().unwrap_or_default();
                    if plan.spans.is_empty() {
                        return Some(plan.default);
                    }
                    let mut slots = geometry[index]
                        .iter()
                        .flat_map(|line| line.glyphs.iter().map(|glyph| glyph.font_slot));
                    let first = slots.next().unwrap_or(plan.default);
                    slots.all(|slot| slot == first).then_some(first)
                })
                .collect()
        });
        let mut snapshot = PhysicalSnapshot {
            owner: Arc::new(()),
            session_owner: Arc::clone(&self.owner),
            layout: LayoutSnapshot {
                paragraphs: geometry,
                pages,
                reuse,
            },
            rows,
            footnotes,
            page_metrics,
            page_numbering: Vec::new(),
            line_numbers: Vec::new(),
            column_sheets: column_sheets.unwrap_or_default(),
            paragraph_font_slots,
            stories: Vec::new(),
            list_labels: Vec::new(),
            table_rows,
            text_pages,
            glyph_colors,
            parity_blanks,
            links: PageLinks::default(),
            bookmarks: Vec::new(),
            comment_ranges: Vec::new(),
            bookmark_links: Vec::new(),
            images: page_images,
            underlines: Vec::new(),
            page_borders: Vec::new(),
        };
        snapshot.links = hyperlinks::paint(&snapshot, paint.links);
        if let Some(metrics) = underline_metrics {
            snapshot.underlines = underlines::paint(&snapshot, paint.underlines, metrics);
        }
        Ok(snapshot)
    }
}

/// For each linked paragraph, compute its movable suffix height starting at
/// the top of its first row. Work backwards so chains cost one pass, and cap
/// accumulated heights beyond the available area.
fn resolve_keep_next(
    paragraphs: &[Arc<Vec<Line>>],
    styles: &mut [FlowStyle],
    plan: &[SectionGeometry],
    metrics: &mut BodyMetrics<'_>,
) -> Result<(), String> {
    for section in plan {
        let room = i64::from(section.page.limit) - i64::from(section.page.top);
        let overflow = room + 1;
        let mut next: Option<(FlowStyle, Metrics, i64)> = None;
        for i in (section.start..section.end).rev() {
            let style = styles[i];
            let following = next.filter(|(style, _, _)| !style.page_break_before);
            let links_forward = style.keep_next && following.is_some();
            let linked_from_previous =
                i > section.start && styles[i - 1].keep_next && !style.page_break_before;
            if !links_forward && !linked_from_previous {
                next = None;
                continue;
            }
            let Some((first, rest)) = paragraphs[i].split_first() else {
                next = None;
                continue;
            };
            let metrics = metrics.for_paragraph(i);
            let first = metrics.row(style, 0, first)?;
            let mut height = first.height();
            let mut last_gap = first.gap;
            for (index, line) in rest.iter().enumerate() {
                if height >= overflow {
                    break;
                }
                let row = metrics.row(style, index + 1, line)?;
                height += last_gap.max(row.gap) + row.height();
                last_gap = row.gap;
            }
            if let Some((following, first, tail)) = following.filter(|_| links_forward) {
                let gap = last_gap
                    .max(first.gap)
                    .max(i64::from(style.after))
                    .max(i64::from(following.before));
                height += gap + tail;
                if height + i64::from(style.before) <= room {
                    styles[i].keep_next_height = height;
                }
            }
            next = Some((style, first, height.min(overflow)));
        }
    }
    Ok(())
}

impl PhysicalCache {
    fn paginate(
        &mut self,
        flow: FlowLines<'_>,
        styles: Styles<'_>,
        plan: &[SectionGeometry],
        sectioned: bool,
        metrics: &mut BodyMetrics<'_>,
    ) -> Result<usize, String> {
        let mut sections = Vec::with_capacity(plan.len());
        let mut hits = 0;
        for (index, section) in plan.iter().enumerate() {
            let geometry = SheetBands {
                first: section.page,
                second: section.right_column,
            };
            let bounds = sectioned.then_some((section.start, section.end));
            let previous = self
                .sections
                .get(index)
                .filter(|old| old.geometry == geometry && old.bounds == bounds)
                .map_or(&[][..], |old| &old.pages);
            let mut previous = previous.iter().peekable();
            let mut pages = Vec::new();
            // Slice at the exclusive end but keep the global index base;
            // composition and cached lookahead walk only forward from start.
            let lines = FlowLines {
                paragraphs: &flow.paragraphs[..section.end],
                ..flow
            };
            let mut next = lines.next((section.start, 0));
            while let Some(start) = next {
                while previous.peek().is_some_and(|p| p.first.start() < start) {
                    previous.next();
                }
                if let Some(cached) = previous.peek()
                    && cached.first.start() == start
                    && cached.matches(lines, styles, &self.paragraphs, geometry, metrics)?
                {
                    next = cached.next();
                    pages.push((*cached).clone());
                    previous.next();
                    hits += 1;
                } else {
                    let mut compose = |band, start: Cursor| {
                        let before = if start.1 == 0 {
                            styles.get(start.0).before
                        } else {
                            0
                        };
                        compose_page(lines, styles, band, metrics, start, before)
                    };
                    let first = compose(geometry.first, start)?;
                    let second = if let (Some(band), Some(cursor)) = (geometry.second, first.next) {
                        Some(compose(band, cursor)?)
                    } else {
                        None
                    };
                    let sheet = ComposedSheet::new(first, second);
                    next = sheet.next();
                    pages.push(sheet);
                }
            }
            sections.push(CachedSection {
                geometry,
                bounds,
                pages,
            });
        }
        // Preserve the previous successful layout on errors. Weak identities
        // let the paragraph cache evict geometry independently of these rows.
        self.paragraphs = flow
            .paragraphs
            .iter()
            .enumerate()
            .map(|(index, lines)| CachedParagraph {
                note_reserve: flow.note_reserve(index),
                lines: Arc::downgrade(lines),
                style: styles.get(index),
                table: flow.table(index).cloned(),
                image_extent: flow.image(index).map(|image| (image.width, image.height)),
            })
            .collect();
        self.sections = sections;
        Ok(hits)
    }
}

impl ComposedSheet {
    fn matches(
        &self,
        flow: FlowLines<'_>,
        styles: Styles<'_>,
        previous: &[CachedParagraph],
        bands: SheetBands,
        metrics: &mut BodyMetrics<'_>,
    ) -> Result<bool, String> {
        if !self
            .first
            .matches(flow, styles, previous, bands.first, metrics)?
        {
            return Ok(false);
        }
        match (&self.right, bands.second) {
            (Some(right), Some(band)) => right.band.matches(flow, styles, previous, band, metrics),
            (None, Some(_)) => Ok(self.first.next.is_none()),
            (None, None) => Ok(true),
            (Some(_), None) => Ok(false),
        }
    }
}

impl ComposedPage {
    fn start(&self) -> Cursor {
        self.start
    }

    fn matches(
        &self,
        flow: FlowLines<'_>,
        styles: Styles<'_>,
        old: &[CachedParagraph],
        mut page: PageGeometry,
        metrics: &mut BodyMetrics<'_>,
    ) -> Result<bool, String> {
        let last = self.tail;
        let (last_block, last_line) = last.cursor;
        let first = self.start().0;
        let range = first..=last_block;
        let current = flow.paragraphs;
        let (Some(current_range), Some(old_range)) = (current.get(range.clone()), old.get(range))
        else {
            return Ok(false);
        };
        if current_range
            .iter()
            .zip(old_range)
            .enumerate()
            .any(|(index, (lines, old))| {
                let block = first + index;
                if old.note_reserve != flow.note_reserve(block) {
                    return true;
                }
                if let Some(image) = flow.image(block) {
                    return old.image_extent != Some((image.width, image.height))
                        || old.style != styles.get(block);
                }
                if let Some(table) = flow.table(block) {
                    let begin = if block == first { self.start.1 } else { 0 };
                    let end = if block == last_block {
                        last_line + 1
                    } else {
                        table.unit_count()
                    };
                    // Match only this page's fragments, but require tables
                    // ending inside the page to consume the same slots.
                    return old.table.as_ref().is_none_or(|previous| {
                        old.style != styles.get(block)
                            || (block != last_block && previous.unit_count() != table.unit_count())
                            || !table.matches_range(previous, begin, end)
                    });
                }
                let style = styles.get(block);
                let placement = FlowStyle {
                    page_break_before: old.style.page_break_before,
                    ..style
                };
                // Only a paragraph starting inside these rows can change
                // their placement via a break-before flag. Conservatively
                // invalidate all pages consuming a changed keep-lines flag.
                // Wrapped identity includes the face even for empty rows.
                old.table.is_some()
                    || old.image_extent.is_some()
                    || Arc::as_ptr(lines) != old.lines.as_ptr()
                    || placement != old.style
                    || (index != 0 && !lines.is_empty() && style.page_break_before)
            })
            || self.next != flow.next((last_block, last_line + 1))
        {
            return Ok(false);
        }
        // The lookahead need not match its old geometry, but it must still
        // force a break, either explicitly or by a row or paragraph fit.
        let Some((paragraph, line)) = self.next else {
            return Ok(true);
        };
        page.limit -= self.note_reserve;
        if self.widow_split {
            // This continuation is within the last paragraph already matched
            // above, so its wrap and the entire placed segment are unchanged.
            return Ok(true);
        }
        if let Some(image) = flow.image(paragraph) {
            let top = following_top(last, paragraph, styles, 0);
            return Ok(top + i64::from(image.height) > i64::from(page.limit));
        }
        if let Some(table) = flow.table(paragraph) {
            let top = following_top(last, paragraph, styles, 0);
            return Ok(top + table.start_height(line) > i64::from(page.limit));
        }
        let style = styles.get(paragraph);
        if line == 0 && style.page_break_before {
            return Ok(true);
        }
        let metrics = metrics.for_paragraph(paragraph);
        let next_metrics = metrics.row(style, line, &current[paragraph][line])?;
        let top = following_top(
            last,
            paragraph,
            styles,
            if last.non_text {
                0
            } else {
                last.gap.max(next_metrics.gap)
            },
        );
        if top + next_metrics.height() + i64::from(flow.note_reserve(paragraph))
            > i64::from(page.limit)
        {
            return Ok(true);
        }
        if line == 0 && keep_next_break(style, page, top) {
            return Ok(true);
        }
        if line == 0
            && style.keep_lines
            && keep_lines_break(&current[paragraph], style, page, metrics, next_metrics, top)?
        {
            return Ok(true);
        }
        if style.widow_control && last_block != paragraph {
            return Ok(
                widow_limit(&current[paragraph], line, style, page, metrics, top, true)?
                    == Some(line),
            );
        }
        Ok(false)
    }
}

fn keep_next_break(style: FlowStyle, page: PageGeometry, top: i64) -> bool {
    style.keep_next_height > 0 && top + style.keep_next_height > i64::from(page.limit)
}

/// Return the first line to defer, or no constraint beyond regular row fit.
/// If the remaining paragraph cannot satisfy two rows per page, ordinary
/// splitting still guarantees progress on a fresh page.
fn widow_limit(
    lines: &[Line],
    start: usize,
    style: FlowStyle,
    page: PageGeometry,
    metrics: &mut RowMetrics,
    top: i64,
    has_previous: bool,
) -> Result<Option<usize>, String> {
    let remaining = lines.len() - start;
    if remaining < 2 {
        return Ok(None);
    }
    let limit = i64::from(page.limit);
    let fit = fit_rows(lines, start, style, metrics, top, limit)?;
    if fit == remaining {
        return Ok(None);
    }
    let last_pair = lines.len() - 2;
    let fresh_top = i64::from(page.top)
        + if start == 0 {
            i64::from(style.before)
        } else {
            0
        };
    if fit >= 3
        && remaining - fit == 1
        && fit_rows(lines, last_pair, style, metrics, i64::from(page.top), limit)? == 2
    {
        return Ok(Some(last_pair));
    }
    if has_previous && (fit == 1 || fit == 2 && remaining == 3) {
        let needed = if remaining == 3 { 3 } else { 2 };
        if fit_rows(
            &lines[..start + needed],
            start,
            style,
            metrics,
            fresh_top,
            limit,
        )? == needed
        {
            return Ok(Some(start));
        }
    }
    Ok(None)
}

fn fit_rows(
    lines: &[Line],
    start: usize,
    style: FlowStyle,
    metrics: &mut RowMetrics,
    top: i64,
    limit: i64,
) -> Result<usize, String> {
    let mut bottom = top;
    let mut previous_gap = None;
    for (index, line) in lines.iter().enumerate().skip(start) {
        let row = metrics.row(style, index, line)?;
        bottom += previous_gap.map_or(0, |gap| row.gap.max(gap)) + row.height();
        if bottom > limit {
            return Ok(index - start);
        }
        previous_gap = Some(row.gap);
    }
    Ok(lines.len() - start)
}

// The first row already fits in the current remainder, whose first-row top
// cannot precede the fresh top. Measure from the fresh top and stop as soon
// as normal splitting becomes necessary.
fn keep_lines_break(
    lines: &[Line],
    style: FlowStyle,
    page: PageGeometry,
    metrics: &mut RowMetrics,
    first: Metrics,
    current_top: i64,
) -> Result<bool, String> {
    let fresh_top = i64::from(page.top) + i64::from(style.before);
    let limit = i64::from(page.limit);
    let mut bottom = fresh_top + first.height();
    let mut previous_gap = first.gap;
    for (index, line) in lines.iter().enumerate().skip(1) {
        let row_metrics = metrics.row(style, index, line)?;
        bottom += previous_gap.max(row_metrics.gap) + row_metrics.height();
        if bottom > limit {
            return Ok(false);
        }
        previous_gap = row_metrics.gap;
    }
    Ok(bottom + (current_top - fresh_top) > limit)
}

fn compose_page(
    flow: FlowLines<'_>,
    styles: Styles<'_>,
    mut page: PageGeometry,
    metrics: &mut BodyMetrics<'_>,
    start: Cursor,
    first_before: i32,
) -> Result<ComposedPage, String> {
    let mut rows: Vec<Row> = Vec::new();
    let mut tables = Vec::new();
    let mut images = Vec::new();
    let mut notes_reserved = 0;
    let mut next = Some(start);
    let mut tail: Option<FlowTail> = None;
    let mut widow_stop = None;
    let mut widow_split = false;
    if let Some(table) = flow.table(start.0)
        && start.1 >= table.header_rows
    {
        let mut top = page.top;
        for header in &table.rows[..table.header_rows] {
            let mut placed = header.placed(page.left, top);
            placed.repeated_header = true;
            top = placed.bottom;
            tail = Some(FlowTail {
                cursor: (start.0, header.row),
                bottom: top,
                gap: 0,
                non_text: true,
            });
            tables.push(placed);
        }
    }
    while let Some((paragraph, line)) = next {
        if let Some(image) = flow.image(paragraph) {
            let top = tail.map_or(i64::from(page.top), |previous| {
                following_top(previous, paragraph, styles, 0)
            });
            let bottom = top + i64::from(image.height);
            if bottom > i64::from(page.limit) {
                if tail.is_none() {
                    return Err(format!(
                        "body block {paragraph}: image does not fit on a page"
                    ));
                }
                break;
            }
            images.push(PlacedImage {
                body_index: paragraph,
                x: page.left,
                top: top as i32,
            });
            tail = Some(FlowTail {
                cursor: (paragraph, line),
                bottom: bottom as i32,
                gap: 0,
                non_text: true,
            });
            next = flow.next((paragraph, line + 1));
            continue;
        }
        if let Some(table) = flow.table(paragraph) {
            let top = tail.map_or(i64::from(page.top), |previous| {
                following_top(previous, paragraph, styles, 0)
            });
            if top + table.start_height(line) > i64::from(page.limit) {
                if tail.is_none() {
                    let (row, _) = table.locate(line);
                    return Err(format!(
                        "body block {paragraph}, table row {row}: row does not fit on a page"
                    ));
                }
                break;
            }
            let (placed, end) = table.place(line, page.left, top as i32, page.limit);
            tail = Some(FlowTail {
                cursor: (paragraph, end - 1),
                bottom: placed.bottom,
                gap: 0,
                non_text: true,
            });
            tables.push(placed);
            next = flow.next((paragraph, end));
            continue;
        }
        let paragraphs = flow.paragraphs;
        let style = styles.get(paragraph);
        if line == 0 && style.page_break_before && tail.is_some() {
            break;
        }
        let wrapped = &paragraphs[paragraph][line];
        let metrics = metrics.for_paragraph(paragraph);
        let row_metrics = metrics.row(style, line, wrapped)?;
        let top = if let Some(previous) = tail {
            following_top(
                previous,
                paragraph,
                styles,
                if previous.non_text {
                    0
                } else {
                    previous.gap.max(row_metrics.gap)
                },
            )
        } else {
            i64::from(page.top) + i64::from(first_before)
        };
        let baseline = top + row_metrics.ascent;
        let bottom = baseline + row_metrics.descent;
        let reserved_bottom = top + row_metrics.height();
        let note_reserve = flow.note_reserve(paragraph);
        if reserved_bottom + i64::from(note_reserve) > i64::from(page.limit) {
            if tail.is_none() {
                return Err(format!(
                    "paragraph {paragraph}, line {line}: row does not fit on a page"
                ));
            }
            break;
        }
        page.limit -= note_reserve;
        notes_reserved += note_reserve;
        if line == 0 && tail.is_some() {
            if keep_next_break(style, page, top) {
                break;
            }
            if style.keep_lines
                && keep_lines_break(
                    &paragraphs[paragraph],
                    style,
                    page,
                    metrics,
                    row_metrics,
                    top,
                )?
            {
                break;
            }
        }
        if style.widow_control {
            if widow_stop == Some((paragraph, line)) {
                widow_split = true;
                break;
            }
            if tail.is_none_or(|last| last.cursor.0 != paragraph)
                && let Some(stop) = widow_limit(
                    &paragraphs[paragraph],
                    line,
                    style,
                    page,
                    metrics,
                    top,
                    tail.is_some(),
                )?
            {
                if stop == line {
                    break;
                }
                widow_stop = Some((paragraph, stop));
            }
        }
        let width = i64::from(wrapped.width);
        let line_box = page.line_box(style, line == 0);
        let spare = (line_box.width() - width).max(0);
        let offset = match style.align {
            FlowAlign::Left | FlowAlign::Justify => 0,
            FlowAlign::Center => spare / 2,
            FlowAlign::Right => spare,
        };
        let x = i64::from(page.left) + line_box.left + offset;
        let overflow =
            |_| format!("paragraph {paragraph}, line {line}: physical x coordinate overflows");
        i32::try_from(x + width).map_err(overflow)?;
        // Nonnegative margins and metrics bound these coordinates by limit.
        rows.push(Row {
            paragraph,
            line,
            x: i32::try_from(x).map_err(overflow)?,
            top: top as i32,
            baseline: baseline as i32,
            bottom: bottom as i32,
        });
        tail = Some(FlowTail {
            cursor: (paragraph, line),
            bottom: reserved_bottom as i32,
            gap: row_metrics.gap,
            non_text: false,
        });
        next = flow.next((paragraph, line + 1));
    }
    let lines = rows
        .iter()
        .map(|row| PlacedLine {
            paragraph: row.paragraph,
            line: row.line,
        })
        .collect();
    Ok(ComposedPage {
        note_reserve: notes_reserved,
        rows: Arc::new(rows),
        tables: Arc::new(tables),
        images: (!images.is_empty()).then(|| Arc::new(images)),
        layout: Page { lines },
        start,
        tail: tail.expect("a page places at least its first flow item"),
        next,
        widow_split,
    })
}

fn validate_story_bounds(
    paragraphs: &[Arc<Vec<Line>>],
    rows: &[Row],
    styles: Styles<'_>,
    band: PageGeometry,
    faces: [Option<&rustybuzz::Face<'_>>; 2],
    independent_lines: bool,
) -> Result<(), String> {
    for row in rows {
        let (top, bottom) = if independent_lines {
            (row.top, row.bottom)
        } else {
            (band.top, band.limit)
        };
        let line = &paragraphs[row.paragraph][row.line];
        if i64::from(line.width)
            > band
                .line_box(styles.get(row.paragraph), row.line == 0)
                .width()
        {
            return Err(format!(
                "paragraph {}, line {}: story line exceeds its available width",
                row.paragraph, row.line
            ));
        }
        for glyph in &line.glyphs {
            let face = faces
                .get(usize::from(glyph.font_slot))
                .copied()
                .flatten()
                .ok_or("unavailable story glyph face")?;
            let id = rustybuzz::ttf_parser::GlyphId(glyph.id as u16);
            let Some(bounds) = face.glyph_bounding_box(id) else {
                // A space and other glyphs without outlines have no ink.
                continue;
            };
            // Compare without rounding fractional ink edges inward. Glyph
            // positions are y-down, but outline coordinates are y-up.
            let em = i64::from(face.units_per_em());
            let left = i64::from(band.left) * em;
            let right = left + i64::from(band.width) * em;
            let (top, bottom) = (i64::from(top) * em, i64::from(bottom) * em);
            let x = (i64::from(row.x) + i64::from(glyph.x)) * em;
            let y = (i64::from(row.baseline) + i64::from(glyph.y)) * em;
            let size = i64::from(glyph.font_size);
            if x + i64::from(bounds.x_min) * size < left
                || x + i64::from(bounds.x_max) * size > right
                || y - i64::from(bounds.y_max) * size < top
                || y - i64::from(bounds.y_min) * size > bottom
            {
                return Err(format!(
                    "paragraph {}, line {}: story glyph ink exceeds the band",
                    row.paragraph, row.line
                ));
            }
        }
    }
    Ok(())
}

fn following_top(previous: FlowTail, paragraph: usize, styles: Styles<'_>, gap: i64) -> i64 {
    let gap = if previous.cursor.0 == paragraph {
        gap
    } else {
        gap.max(i64::from(styles.get(previous.cursor.0).after))
            .max(i64::from(styles.get(paragraph).before))
    };
    i64::from(previous.bottom) + gap
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Affinity, CaretMove, FacePlan, FaceSpan, SizeSpan, TextPoint};

    const FONT: &[u8] = include_bytes!("../tests/fonts/DejaVuSans-subset.ttf");
    const BOLD: &[u8] = include_bytes!("../tests/fonts/DejaVuSans-Bold-subset.ttf");
    const ALTERNATE_FONT: &[u8] = include_bytes!("../tests/fonts/NotoSans-subset.ttf");
    const SIZE: i32 = 12 * 64;
    // The fixture's hhea ascent/descent (1901/-483 design units, 2048 UPEM).
    const ASCENT: i32 = 713;
    const DESCENT: i32 = 181;
    const ROW_HEIGHT: i32 = ASCENT + DESCENT;
    const LARGE_SIZE: i32 = 2 * SIZE;
    const LARGE_ASCENT: i32 = 1426;
    const LARGE_DESCENT: i32 = 362;
    const LARGE_HEIGHT: i32 = LARGE_ASCENT + LARGE_DESCENT;
    const LEADING: i32 = 9;
    const LARGE_LEADING: i32 = 18;

    fn session() -> LayoutSession {
        LayoutSession::new(FONT.to_vec(), SIZE).unwrap()
    }

    fn direct_session() -> LayoutSession {
        LayoutSession::with_direct_fonts(
            "Primary".into(),
            FONT.to_vec(),
            "Alternate".into(),
            ALTERNATE_FONT.to_vec(),
            SIZE,
        )
        .unwrap()
    }

    fn weight_session(bold: &[u8]) -> LayoutSession {
        // Register real immutable resources. These internal test names are
        // not OOXML family/weight authority; the openers do not use spans.
        LayoutSession::with_direct_fonts(
            "Book".into(),
            FONT.to_vec(),
            "Bold".into(),
            bold.to_vec(),
            SIZE,
        )
        .unwrap()
    }

    fn mixed_layout(
        session: &mut LayoutSession,
        text: &[String],
        width: i32,
        height: i32,
        spans: &[FaceSpan],
    ) -> Result<PhysicalSnapshot, String> {
        let mut sheet = spec(height);
        sheet.width = sheet.left + width + sheet.right;
        let mut plans = vec![FacePlan::default(); text.len()];
        plans[0].spans = spans;
        session.layout_page_plan(
            text,
            &[crate::SectionPages::next(text.len(), sheet)],
            Styles::Uniform(FlowStyle::default()),
            None,
            false,
            Layers {
                face_plans: &plans,
                ..Layers::default()
            },
        )
    }

    const MIXED: [FaceSpan; 3] = [
        FaceSpan { end: 4, slot: 0 },
        FaceSpan { end: 7, slot: 1 },
        FaceSpan { end: 11, slot: 0 },
    ];

    #[test]
    fn mixed_weight_oracle_keeps_one_pen_and_source_stops() {
        let text = input(&["See Afi now", "After"]);
        let mut engine = weight_session(BOLD);
        assert_eq!(
            engine.physical_font_metrics(0),
            engine.physical_font_metrics(1)
        );
        let regular = mixed_layout(&mut engine, &text, 4669, ROW_HEIGHT * 2, &[]).unwrap();
        let mixed = mixed_layout(&mut engine, &text, 4669, ROW_HEIGHT * 2, &MIXED).unwrap();
        assert_eq!(mixed.rows, regular.rows);
        assert_eq!(mixed.layout.reuse.line_hits, 1); // Only "After" is unchanged.
        assert_eq!(mixed.layout.reuse.page_hits, 0);
        assert_eq!(mixed.paragraph_font_slot(0), None);
        assert_eq!(mixed.paragraph_font_slot(1), Some(0));
        assert_eq!(regular.layout.paragraphs[0][0].width, 4515);
        let line = &mixed.layout.paragraphs[0][0];
        assert_eq!((line.start, line.end, line.width), (0, 11, 4669));
        assert_eq!(
            line.glyphs
                .iter()
                .filter(|g| g.font_slot == 1)
                .map(|g| (g.id, g.cluster))
                .collect::<Vec<_>>(),
            [(34, 4), (326, 5)],
        );
        let row = &mixed.rows[0][0];
        assert_eq!((row.baseline - row.top, row.bottom - row.top), (713, 894));
        for (offset, x) in [(4, 1677), (5, 2271), (6, 2556), (7, 2840)] {
            let point = TextPoint {
                paragraph: 0,
                offset,
            };
            let caret = mixed.caret_box(point, Affinity::Upstream).unwrap();
            assert_eq!(
                (caret.x, caret.top, caret.bottom),
                (row.x + x, row.top, row.bottom)
            );
            assert_eq!(mixed.hit_test(0, caret.x, caret.top), Some((0, offset)));
        }
        let start = TextPoint {
            paragraph: 0,
            offset: 3,
        };
        let end = TextPoint {
            paragraph: 0,
            offset: 8,
        };
        let selection = mixed.selection_rects(start, end).unwrap();
        assert_eq!(selection.len(), 1);
        assert_eq!(mixed.selection_rects(end, start), Some(selection));
        let mut visual = mixed
            .visual_position(start, Affinity::Upstream, None)
            .unwrap();
        for offset in 4..=8 {
            visual = mixed.move_caret(&visual, CaretMove::Right).unwrap();
            assert_eq!(visual.point.offset, offset);
        }
        for offset in (3..8).rev() {
            visual = mixed.move_caret(&visual, CaretMove::Left).unwrap();
            assert_eq!(visual.point.offset, offset);
        }
        let narrow = mixed_layout(&mut engine, &text, 4668, ROW_HEIGHT * 2, &MIXED).unwrap();
        assert_eq!(
            narrow.layout.paragraphs[0]
                .iter()
                .map(|line| (line.start, line.end))
                .collect::<Vec<_>>(),
            [(0, 8), (8, 11)]
        );
        assert_eq!(narrow.rows.len(), 2);
        assert_eq!(narrow.layout.reuse.shaped_hits, 2);
        for (affinity, row, expected_x) in [
            (Affinity::Upstream, 0, narrow.layout.paragraphs[0][0].width),
            (Affinity::Downstream, 1, 0),
        ] {
            let caret = narrow.caret_box(end, affinity).unwrap();
            assert_eq!(
                (caret.page, caret.row, caret.x),
                (0, row, spec(0).left + expected_x)
            );
            let hit = narrow.hit_position(caret.page, caret.x, caret.top).unwrap();
            assert_eq!((hit.point, hit.affinity), (end, affinity));
        }
        let spill = mixed_layout(&mut engine, &text, 4668, ROW_HEIGHT * 2 - 1, &MIXED).unwrap();
        assert_eq!(spill.rows[0].len(), 1);
        let cold = mixed_layout(
            &mut weight_session(BOLD),
            &text,
            4668,
            ROW_HEIGHT * 2 - 1,
            &MIXED,
        )
        .unwrap();
        assert_eq!(spill.rows, cold.rows);
        assert_eq!(spill.layout.paragraphs, cold.layout.paragraphs);
        let back = mixed_layout(&mut engine, &text, 4669, ROW_HEIGHT * 2, &[]).unwrap();
        assert_eq!(back.rows, regular.rows);
        assert_eq!(back.layout.paragraphs, regular.layout.paragraphs);
    }

    #[test]
    fn font_seams_split_only_different_roles_and_canonical_runs_share_cache() {
        let mut engine = weight_session(BOLD);
        let text = input(&["fi", "AV"]);
        let same = mixed_layout(&mut engine, &text, 5000, 2000, &[]).unwrap();
        let regular = |end| FaceSpan { end, slot: 0 };
        let bold = |end| FaceSpan { end, slot: 1 };
        let coalesced =
            mixed_layout(&mut engine, &text, 5000, 2000, &[regular(1), regular(2)]).unwrap();
        assert_eq!(coalesced.layout.reuse.line_hits, 2);
        assert_eq!(coalesced.layout.reuse.page_hits, 1);
        assert_eq!(same.layout.paragraphs[0][0].glyphs[0].id, 347);
        assert_eq!(same.layout.paragraphs[0][0].glyphs.len(), 1);
        let split = mixed_layout(&mut engine, &text, 5000, 2000, &[regular(1), bold(2)]).unwrap();
        assert_eq!(
            split.layout.paragraphs[0][0]
                .glyphs
                .iter()
                .map(|g| (g.font_slot, g.id, g.cluster))
                .collect::<Vec<_>>(),
            [(0, 71, 0), (1, 74, 1)]
        );
        let kern =
            mixed_layout(&mut engine, &text[1..], 5000, 2000, &[regular(1), bold(2)]).unwrap();
        assert_eq!(same.layout.paragraphs[1][0].width, 1002);
        assert_eq!(kern.layout.paragraphs[0][0].width, 1120);
        let wrap = mixed_layout(
            &mut engine,
            &input(&["W WWW"]),
            1800,
            4000,
            &[regular(3), bold(5)],
        )
        .unwrap();
        assert_eq!(wrap.layout.paragraphs[0][0].end, 2); // Space, not the face seam.
        // Both plans render the same text with the same slot sequence, even
        // if the authored bold range consists of two separate runs.
        let text = input(&["See Afi now"]);
        let a = mixed_layout(&mut engine, &text, 4669, 2000, &MIXED).unwrap();
        let b = mixed_layout(
            &mut engine,
            &text,
            4669,
            2000,
            &[regular(4), bold(5), bold(7), regular(11)],
        )
        .unwrap();
        assert_eq!((b.layout.reuse.line_hits, b.layout.reuse.page_hits), (1, 1));
        assert!(Arc::ptr_eq(
            &a.layout.paragraphs[0],
            &b.layout.paragraphs[0]
        ));
        assert!(Arc::ptr_eq(&a.rows[0], &b.rows[0]));
    }

    #[test]
    fn face_spans_and_resources_fail_closed_before_geometry() {
        let mut engine = weight_session(BOLD);
        let text = input(&["e\u{301}"]);
        let cut = [FaceSpan { end: 1, slot: 0 }, FaceSpan { end: 2, slot: 1 }];
        assert_eq!(
            mixed_layout(&mut engine, &text, 5000, 2000, &cut).unwrap_err(),
            "paragraph 0: font face changes inside a grapheme at scalar offset 1"
        );
        let text = input(&["See Afi now"]);
        for (spans, diagnostic) in [
            (&MIXED[..2], "do not cover all text scalars"),
            (
                &[FaceSpan { end: 12, slot: 0 }][..],
                "invalid font face span end",
            ),
            (
                &[FaceSpan { end: 11, slot: 2 }][..],
                "unavailable font slot 2",
            ),
        ] {
            assert!(
                mixed_layout(&mut engine, &text, 5000, 2000, spans)
                    .unwrap_err()
                    .contains(diagnostic)
            );
        }
        assert!(
            mixed_layout(&mut session(), &text, 5000, 2000, &MIXED)
                .unwrap_err()
                .contains("unavailable font slot 1")
        );
        assert!(
            mixed_layout(&mut direct_session(), &text, 5000, 2000, &MIXED)
                .unwrap_err()
                .contains("equal units per em")
        );
        let changed = session_with_leading();
        assert!(
            mixed_layout(
                &mut weight_session(&changed.font),
                &text,
                5000,
                2000,
                &MIXED
            )
            .unwrap_err()
            .contains("equal vertical metrics")
        );
        assert_eq!(engine.cache_stats().paragraphs, 0);
    }

    fn session_with_leading() -> LayoutSession {
        // The fixture has zero line gap. Set hhea.lineGap to 24 design
        // units (9 layout units at SIZE), leaving shaping data intact.
        session_with_hhea(8, 24)
    }

    fn session_with_hhea(offset: usize, value: i16) -> LayoutSession {
        let mut font = FONT.to_vec();
        let tables = usize::from(u16::from_be_bytes(font[4..6].try_into().unwrap()));
        let hhea = font[12..12 + 16 * tables]
            .as_chunks::<16>()
            .0
            .iter()
            .find(|entry| &entry[..4] == b"hhea")
            .unwrap();
        let hhea = u32::from_be_bytes(hhea[8..12].try_into().unwrap()) as usize;
        font[hhea + offset..hhea + offset + 2].copy_from_slice(&value.to_be_bytes());
        LayoutSession::new(font, SIZE).unwrap()
    }

    fn uniform_size(size: i32) -> ParagraphSize {
        ParagraphSize::uniform(size)
    }

    fn spec(content_height: i32) -> PageSpec {
        PageSpec {
            width: 10_000,
            height: 20 + content_height + 30,
            left: 10,
            right: 15,
            top: 20,
            bottom: 30,
            space_before: 0,
            space_after: 0,
        }
    }

    fn input(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).into()).collect()
    }

    #[test]
    fn two_columns_roll_in_source_order_and_reuse_only_complete_sheets() {
        let mut engine = session();
        let mut text = input(&["A", "B", "C", "D", "E"]);
        let page = spec(2 * ROW_HEIGHT);
        let sections = [crate::SectionPages {
            columns: Some(crate::EqualColumns {
                gap: 101,
                separator: false,
            }),
            ..crate::SectionPages::next(text.len(), page)
        }];
        let styles = [FlowStyle::default(); 5];
        let sizes = [const { ParagraphSize::uniform(SIZE) }; 5];
        let lay = |engine: &mut LayoutSession, text: &[String]| {
            engine
                .layout_sectioned_pages(text, &sections, &styles, &sizes)
                .unwrap()
        };
        let first = lay(&mut engine, &text);
        assert_eq!(first.rows.len(), 2);
        let positions = |page: usize| {
            first.rows[page]
                .iter()
                .map(|row| (row.paragraph, row.x, row.top))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            positions(0),
            [(0, 10, 20), (1, 10, 914), (2, 5048, 20), (3, 5048, 914)]
        );
        assert_eq!(positions(1), [(4, 10, 20)]);
        assert_eq!(first.page_metrics(0).unwrap().spec, page);
        assert_eq!(first.hit_test(0, 10, 20), Some((0, 0)));
        assert_eq!(first.hit_test(0, 5048, 20), Some((2, 0)));
        assert_eq!(first.hit_test(0, 4947, 20), None);
        assert_eq!(first.hit_test(1, 5048, 20), None);
        assert_eq!(first.layout.pages[0].lines.len(), 4);

        let warm = lay(&mut engine, &text);
        assert_eq!(warm.layout.reuse.page_hits, 2);
        assert!(Arc::ptr_eq(&first.rows[0], &warm.rows[0]));
        text[2] = "Changed".into();
        let edited = lay(&mut engine, &text);
        let cold = lay(&mut session(), &text);
        assert_eq!(edited.layout.reuse.page_hits, 1);
        assert!(!Arc::ptr_eq(&warm.rows[0], &edited.rows[0]));
        assert!(Arc::ptr_eq(&warm.rows[1], &edited.rows[1]));
        assert_eq!(edited.rows, cold.rows);
        assert_eq!(edited.layout.pages, cold.layout.pages);
    }

    #[test]
    fn direct_font_faces_wrap_and_measure_independently_and_reuse_warm_geometry() {
        let mut engine = direct_session();
        let text = input(&["WWWW\n", "WWWW\n"]);
        let standalone = |font: &[u8], sheet| {
            LayoutSession::new(font.to_vec(), SIZE)
                .unwrap()
                .layout_pages(&text[..1], sheet)
                .unwrap()
        };
        let mut sheet = spec(4000);
        let full_widths = [FONT, ALTERNATE_FONT]
            .map(|font| standalone(font, sheet).layout.paragraphs[0][0].width);
        assert_ne!(full_widths[0], full_widths[1]);
        sheet.width = full_widths.into_iter().min().unwrap() + sheet.left + sheet.right;
        let expected = [FONT, ALTERNATE_FONT].map(|font| standalone(font, sheet));
        assert_ne!(expected[0].rows[0].len(), expected[1].rows[0].len());
        assert_ne!(
            expected[0].rows[0][0].baseline - sheet.top,
            expected[1].rows[0][0].baseline - sheet.top
        );

        let mut styles = [FlowStyle::default(); 2];
        styles[1].page_break_before = true;
        let sizes = [SIZE; 2].map(uniform_size);
        let layout = |engine: &mut LayoutSession| {
            engine
                .layout_direct_font_pages(&text, sheet, &styles, &sizes, &[0, 1])
                .unwrap()
        };
        let cold = layout(&mut engine);
        assert_eq!(cold.layout.reuse.shaped_hits, 0);
        assert_eq!(cold.rows.len(), 2);
        for (slot, standalone) in expected.iter().enumerate() {
            assert_eq!(cold.paragraph_font_slot(slot), Some(slot as u8));
            let mut standalone_lines = standalone.layout.paragraphs[0].as_ref().clone();
            for glyph in standalone_lines
                .iter_mut()
                .flat_map(|line| &mut line.glyphs)
            {
                glyph.font_slot = slot as u8;
            }
            assert_eq!(*cold.layout.paragraphs[slot], standalone_lines);
            assert!(
                cold.layout.paragraphs[slot]
                    .last()
                    .unwrap()
                    .glyphs
                    .is_empty()
            );
            assert_eq!(cold.rows[slot].len(), standalone.rows[0].len());
            for (row, expected) in cold.rows[slot].iter().zip(standalone.rows[0].iter()) {
                assert_eq!(
                    *row,
                    Row {
                        paragraph: slot,
                        ..expected.clone()
                    }
                );
            }
        }
        assert_eq!(cold.paragraph_font_slot(2), None);

        let warm = layout(&mut engine);
        assert_eq!(
            (warm.layout.reuse.shaped_hits, warm.layout.reuse.line_hits),
            (2, 2)
        );
        assert_eq!(warm.layout.reuse.page_hits, 2);
        assert_eq!(warm.rows, cold.rows);
        assert_eq!(warm.layout.pages, cold.layout.pages);

        let legacy = engine.layout_pages(&text[..1], sheet).unwrap();
        assert_eq!(legacy.layout.reuse.line_hits, 1);
        assert_eq!(legacy.paragraph_font_slot(0), Some(0));
        assert_eq!(legacy.rows, expected[0].rows);
    }

    #[test]
    fn deferred_empty_paragraph_revalidates_fit_after_face_change() {
        let mut engine = direct_session();
        let text = input(&["A", ""]);
        let sheet = spec(2 * ROW_HEIGHT);
        let styles = [FlowStyle::default(); 2];
        let sizes = [SIZE; 2].map(uniform_size);
        let layout = |engine: &mut LayoutSession, slot| {
            engine
                .layout_direct_font_pages(&text, sheet, &styles, &sizes, &[0, slot])
                .unwrap()
        };

        let deferred = layout(&mut engine, 1);
        assert_eq!(deferred.rows.len(), 2);
        assert_eq!(deferred.paragraph_font_slot(1), Some(1));
        assert_eq!(layout(&mut engine, 1).layout.reuse.page_hits, 2);

        let joined = layout(&mut engine, 0);
        let cold = layout(&mut direct_session(), 0);
        assert_eq!(joined.rows, cold.rows);
        assert_eq!(joined.layout.pages, cold.layout.pages);
        assert_eq!(joined.layout.paragraphs, cold.layout.paragraphs);
        assert_eq!(joined.rows.len(), 1);
        assert_eq!(joined.rows[0][1].bottom, sheet.height - sheet.bottom);
        assert_eq!(joined.layout.reuse.page_hits, 0);
        assert_eq!(joined.layout.reuse.line_hits, 1);
        assert_eq!(joined.paragraph_font_slot(1), Some(0));
        assert_eq!(deferred.paragraph_font_slot(1), Some(1));

        let split_again = layout(&mut engine, 1);
        assert_eq!(split_again.rows, deferred.rows);
        assert_eq!(split_again.layout.reuse.line_hits, 2);
        assert_eq!(split_again.layout.reuse.page_hits, 0);
    }

    #[test]
    fn direct_font_layout_rejects_invalid_slots_and_does_not_fallback() {
        let mut engine = direct_session();
        let text = input(&["😀"]);
        let styles = [FlowStyle::default()];
        let sizes = [uniform_size(SIZE)];
        let layout = |engine: &mut LayoutSession, slots| {
            engine.layout_direct_font_pages(&text, spec(2000), &styles, &sizes, slots)
        };
        assert!(
            layout(&mut session(), &[0])
                .unwrap_err()
                .contains("catalog")
        );
        assert!(
            layout(&mut engine, &[])
                .unwrap_err()
                .contains("one font slot")
        );
        assert!(
            layout(&mut engine, &[2])
                .unwrap_err()
                .contains("font slot 2")
        );
        assert!(layout(&mut engine, &[0]).is_ok());
        assert!(
            layout(&mut engine, &[1])
                .unwrap_err()
                .contains("paragraph 0: missing font glyph at scalar offset 0")
        );
    }

    #[test]
    fn footnote_reservation_exact_fit_and_one_unit_spill() {
        use rocx::editor::layout_bridge::ResolvedFootnote;
        let mut session = session();
        let text = input(&["Before", "Ref"]);
        let styles = [FlowStyle::default(); 2];
        let sizes = [(); 2].map(|_| uniform_size(SIZE));
        let note = |body_index, number| ResolvedFootnote {
            body_index,
            inline_index: 1,
            source_id: format!("{}", body_index + 1),
            part_name: "word/footnotes.xml".into(),
            paragraphs: input(&[" Note"]),
            number,
            format: rocx::NoteNumberFormat::Decimal,
        };
        let layout = |session: &mut LayoutSession, height, footnotes: &[ResolvedFootnote]| {
            session
                .layout_sectioned_asset_pages(
                    &text,
                    &[crate::SectionPages::next(2, spec(height))],
                    &styles,
                    &sizes,
                    SectionAssets {
                        footnotes,
                        tables: &[],
                        images: &[],
                        paint: BodyPaint::default(),
                        tab_stops: &[],
                    },
                )
                .unwrap()
        };
        let single = [note(1, 1)];
        let exact = layout(&mut session, 3 * ROW_HEIGHT + 128, &single);
        assert_eq!(exact.rows.len(), 1);
        assert_eq!(
            exact.rows[0][1].bottom + 128,
            exact.page_footnote(0).unwrap().story.rows[0].top
        );
        let spill = layout(&mut session, 3 * ROW_HEIGHT + 127, &single);
        assert_eq!(spill.rows.len(), 2);
        assert_eq!(spill.layout.reuse.line_hits, 2);
        assert!(spill.page_footnote(0).is_none());
        assert!(spill.page_footnote(1).is_some());

        let mut paragraphs = note(1, 1);
        paragraphs.paragraphs.push("More".into());
        let paragraphs = [paragraphs];
        let exact = layout(&mut session, 4 * ROW_HEIGHT + 128, &paragraphs);
        assert_eq!(exact.rows.len(), 1);
        let rows = &exact.page_footnote(0).unwrap().story.rows;
        assert_eq!(exact.rows[0][1].bottom + 128, rows[0].top);
        assert_eq!(rows[0].bottom, rows[1].top);
        let spill = layout(&mut session, 4 * ROW_HEIGHT + 127, &paragraphs);
        assert_eq!(spill.rows.len(), 2);
        assert!(spill.page_footnote(0).is_none());
        assert_eq!(spill.page_footnote(1).unwrap().story.rows.len(), 2);

        let multiple = [note(0, 1), note(1, 2)];
        let exact = layout(&mut session, 4 * ROW_HEIGHT + 256, &multiple);
        let [first, second] = exact.page_footnotes(0).unwrap() else {
            panic!("both notes should fit on the first sheet");
        };
        assert_eq!(exact.rows[0][1].bottom + 128, first.story.rows[0].top);
        assert_eq!(first.story.rows[0].bottom + 128, second.story.rows[0].top);
        let spill = layout(&mut session, 4 * ROW_HEIGHT + 255, &multiple);
        assert_eq!(spill.page_footnote(0).unwrap().number, 1);
        assert_eq!(spill.page_footnote(1).unwrap().number, 2);
        assert_eq!(spill.layout.reuse.line_hits, 2);
    }

    #[test]
    fn cached_table_band_lookahead_respects_footnote_reserve() {
        use crate::table_layout::CellInput;
        use rocx::editor::layout_bridge::ResolvedFootnote;

        let mut session = session();
        let text = input(&["Ref", ""]);
        let styles = [FlowStyle::default(); 2];
        let sizes = [(); 2].map(|_| uniform_size(SIZE));
        let notes = [ResolvedFootnote {
            body_index: 0,
            inline_index: 1,
            source_id: "1".into(),
            part_name: "word/footnotes.xml".into(),
            paragraphs: input(&[" Note"]),
            number: 1,
            format: rocx::NoteNumberFormat::Decimal,
        }];
        let tables = [TableInput {
            body_index: 1,
            width: 3000,
            align: FlowAlign::Left,
            header_rows: 0,
            row_minimum: vec![0],
            row_exact: vec![None],
            row_split: vec![crate::table_layout::TableRowSplit::Explicit],
            margins: [0; 4],
            rows: vec![vec![CellInput {
                text: "A\nB\nC".into(),
                numbering: None,
                size: uniform_size(SIZE),
                face_spans: Vec::new(),
                style: FlowStyle::default(),
                has_other_run_sizes: false,
                width: 3000,
                row_span: 1,
            }]],
        }];
        let layout = |session: &mut LayoutSession| {
            session
                .layout_sectioned_asset_pages(
                    &text,
                    &[crate::SectionPages::next(2, spec(4 * ROW_HEIGHT + 128))],
                    &styles,
                    &sizes,
                    SectionAssets {
                        footnotes: &notes,
                        tables: &tables,
                        images: &[],
                        paint: BodyPaint::default(),
                        tab_stops: &[],
                    },
                )
                .unwrap()
        };
        let cold = layout(&mut session);
        assert_eq!(cold.rows.len(), 2);
        assert_eq!(cold.paragraph_font_slot(0), Some(0));
        assert_eq!(cold.paragraph_font_slot(1), None);
        let head = &cold.table_rows[0][0];
        assert_eq!((head.fragment_start, head.fragment_end), (0, 2));
        assert_eq!(
            head.bottom + 128,
            cold.page_footnote(0).unwrap().story.rows[0].top
        );
        assert_eq!(cold.table_rows[1][0].fragment_start, 2);
        let warm = layout(&mut session);
        assert_eq!(warm.layout.reuse.page_hits, 2);
        assert_eq!(warm.table_rows, cold.table_rows);
    }

    #[test]
    fn auto_line_spacing_scales_natural_leading_once_and_respects_exact_fit() {
        let style = FlowStyle {
            line_multiplier: Some(300),
            ..FlowStyle::default()
        };
        let mut session = session_with_leading();
        let text = input(&["A\nB"]);
        let stride = ((ROW_HEIGHT + LEADING) * 300 + 120) / 240;
        let height = 2 * stride - LEADING;
        let exact = session
            .layout_sized_pages(&text, spec(height), &[style], &[uniform_size(SIZE)])
            .unwrap();
        assert_eq!(exact.rows.len(), 1);
        let [first, second] = exact.rows[0].as_slice() else {
            panic!("expected two rows on the first page");
        };
        assert_eq!(second.top - first.top, stride);
        assert_eq!(second.bottom - second.top, ROW_HEIGHT);
        let spill = session
            .layout_sized_pages(&text, spec(height - 1), &[style], &[uniform_size(SIZE)])
            .unwrap();
        assert_eq!(spill.rows.len(), 2);
        assert_eq!(spill.layout.reuse.line_hits, 1);
    }

    #[test]
    fn minimum_line_spacing_counts_for_exact_fit_keep_next_and_widows() {
        let layout = |text: &[&str], styles: &[FlowStyle], height| {
            let sizes = vec![uniform_size(SIZE); text.len()];
            session()
                .layout_sized_pages(&input(text), spec(height), styles, &sizes)
                .unwrap()
                .rows
                .iter()
                .map(|rows| rows.len())
                .collect::<Vec<_>>()
        };
        let minimum = FlowStyle {
            line_minimum: 1100,
            ..FlowStyle::default()
        };
        assert_eq!(layout(&["A\nB"], &[minimum], 2200), [2]);
        assert_eq!(layout(&["A\nB"], &[minimum], 2199), [1, 1]);
        assert_eq!(
            layout(
                &["A", "B", "C"],
                &[
                    FlowStyle::default(),
                    FlowStyle {
                        keep_next: true,
                        ..minimum
                    },
                    minimum,
                ],
                2300,
            ),
            [1, 2]
        );
        assert_eq!(
            layout(
                &["A\nB\nC\nD"],
                &[FlowStyle {
                    widow_control: true,
                    ..minimum
                }],
                3300,
            ),
            [2, 2]
        );
    }

    #[test]
    fn story_band_exact_fit_and_one_unit_spill() {
        let mut engine = session();
        let text = input(&["A", "B"]);
        let styles = [
            FlowStyle {
                before: 7,
                after: 13,
                ..FlowStyle::default()
            },
            FlowStyle::default(),
        ];
        let sizes = [(); 2].map(|_| uniform_size(SIZE));
        let band = spec(2 * ROW_HEIGHT + 13);
        let (layout, rows) = engine
            .layout_story_band(&text, &styles, &sizes, band, false)
            .unwrap();
        assert_eq!(layout.pages.len(), 1);
        assert_eq!(
            &*layout.pages[0].lines,
            &[
                PlacedLine {
                    paragraph: 0,
                    line: 0
                },
                PlacedLine {
                    paragraph: 1,
                    line: 0
                },
            ]
        );
        assert_eq!(rows[0].top, band.top);
        assert_eq!(rows[1].top - rows[0].bottom, 13);
        assert_eq!(rows[1].bottom, band.height - band.bottom);

        let spill = PageSpec {
            bottom: band.bottom + 1,
            ..band
        };
        let error = engine
            .layout_story_band(&text, &styles, &sizes, spill, false)
            .unwrap_err();
        assert!(error.contains("do not fit on one page"));
        assert!(
            engine
                .layout_story_band(&[], &[], &[], band, false)
                .is_err()
        );
    }

    #[test]
    fn footer_anchors_last_row_and_preserves_body_pagination_checkpoints() {
        let mut engine = session();
        let body_text = input(&["body\nbody", "last"]);
        let body_spec = spec(2 * ROW_HEIGHT);
        let body = engine.layout_pages(&body_text, body_spec).unwrap();
        assert!(body.stories.is_empty());

        let story = input(&["A\nB"]);
        let styles = [FlowStyle {
            align: FlowAlign::Right,
            ..FlowStyle::default()
        }];
        let sizes = [uniform_size(SIZE)];
        let slack = 42;
        let band = spec(2 * ROW_HEIGHT + slack);
        let (header, header_rows) = engine
            .layout_story_band(&story, &styles, &sizes, band, false)
            .unwrap();
        let (footer, footer_rows) = engine
            .layout_story_band(&story, &styles, &sizes, band, true)
            .unwrap();
        assert_eq!(footer_rows[1].bottom, band.height - band.bottom);
        assert_eq!(footer.reuse.line_hits, 1);
        assert_eq!(footer.reuse.page_hits, 0);
        assert!(Arc::ptr_eq(&header.paragraphs[0], &footer.paragraphs[0]));
        for (header, footer) in header_rows.iter().zip(footer_rows.iter()) {
            assert_eq!(
                *footer,
                Row {
                    top: header.top + slack,
                    baseline: header.baseline + slack,
                    bottom: header.bottom + slack,
                    ..header.clone()
                }
            );
        }
        let repeated = engine.layout_pages(&body_text, body_spec).unwrap();
        assert_eq!(repeated.layout.reuse.page_hits, body.rows.len());
        for (old, new) in body.rows.iter().zip(&repeated.rows) {
            assert!(Arc::ptr_eq(old, new));
        }
    }

    #[test]
    fn story_band_rejects_advance_overflow_and_ink_overhang() {
        let mut engine = session();
        let styles = [FlowStyle::default()];
        let sizes = [uniform_size(SIZE)];
        let band = spec(ROW_HEIGHT);
        let narrow = PageSpec {
            width: band.left + 1 + band.right,
            ..band
        };
        let error = engine
            .layout_story_band(&input(&["A"]), &styles, &sizes, narrow, false)
            .unwrap_err();
        assert!(error.contains("available width"));
        // This pinned face's j has negative left side bearing.
        let error = engine
            .layout_story_band(&input(&["j"]), &styles, &sizes, band, false)
            .unwrap_err();
        assert!(error.contains("glyph ink"));

        // Reduce ascender without modifying outlines: A's ink reaches
        // above its row box. A footer has room for it above the shifted row.
        let mut engine = session_with_hhea(4, 1000);
        let text = input(&["A"]);
        let error = engine
            .layout_story_band(&text, &styles, &sizes, band, false)
            .unwrap_err();
        assert!(error.contains("glyph ink"));
        assert!(
            engine
                .layout_story_band(&text, &styles, &sizes, band, true)
                .is_ok()
        );
    }

    #[test]
    fn next_page_sections_wrap_and_place_with_owning_geometry() {
        let wide = spec(5 * ROW_HEIGHT);
        let prefix = session().layout_pages(&input(&["a "]), wide).unwrap();
        let prefix_width = prefix.layout.paragraphs[0][0].width;
        let narrow = PageSpec {
            width: 220 + prefix_width + wide.right,
            left: 220,
            top: 88,
            ..wide
        };
        let text = input(&["a a", "", "a a", "b"]);
        let mut styles = [FlowStyle::default(); 4];
        styles[1].after = 2 * ROW_HEIGHT;
        styles[2].before = 13;
        let sizes = [(); 4].map(|_| uniform_size(SIZE));
        let mut sections = [
            crate::SectionPages::next(2, wide),
            crate::SectionPages::next(4, narrow),
        ];
        let mut engine = session();
        let first = engine
            .layout_sectioned_pages(&text, &sections, &styles, &sizes)
            .unwrap();
        assert_eq!(first.rows.len(), 2);
        assert_eq!(first.rows[0].len(), 2);
        assert_eq!(first.rows[1].len(), 3);
        assert_eq!(first.layout.paragraphs[0][0].end, 3);
        assert_eq!(first.layout.paragraphs[2][0].end, 2);
        let empty = &first.rows[0][1];
        assert_eq!(first.hit_test(0, empty.x, empty.top), Some((1, 0)));
        let second_start = &first.rows[1][0];
        assert_eq!(second_start.paragraph, 2);
        assert_eq!(second_start.x, narrow.left);
        assert_eq!(second_start.top, narrow.top + styles[2].before);
        assert_eq!(
            first.hit_test(1, narrow.left, second_start.top),
            Some((2, 0))
        );
        assert_eq!(
            first.page_metrics(0),
            Some(PageMetrics {
                section: 0,
                spec: wide
            })
        );
        assert_eq!(
            first.page_metrics(1),
            Some(PageMetrics {
                section: 1,
                spec: narrow
            })
        );
        assert_eq!(first.page_metrics(2), None);

        sections[1].spec.width = wide.width;
        let changed = engine
            .layout_sectioned_pages(&text, &sections, &styles, &sizes)
            .unwrap();
        let cold = session()
            .layout_sectioned_pages(&text, &sections, &styles, &sizes)
            .unwrap();
        assert_eq!(changed.rows, cold.rows);
        assert_eq!(changed.layout.pages, cold.layout.pages);
        assert_eq!(changed.layout.paragraphs, cold.layout.paragraphs);
        assert_eq!(changed.layout.reuse.page_hits, 1);
        assert!(Arc::ptr_eq(&first.rows[0], &changed.rows[0]));
        assert_eq!(changed.rows[1].len(), 2);
        assert_eq!(changed.page_metrics(1), cold.page_metrics(1));
        assert_eq!(changed.page_metrics(1).unwrap().spec.width, wide.width);
    }

    #[test]
    fn section_pages_reuse_rows_when_an_earlier_section_gains_a_sheet() {
        let page = spec(2 * ROW_HEIGHT);
        let page2 = PageSpec {
            top: page.top + 20,
            height: page.height + 20,
            ..page
        };
        let sections = [
            crate::SectionPages::next(1, page),
            crate::SectionPages::next(2, page2),
        ];
        let styles = [FlowStyle::default(); 2];
        let sizes = [(); 2].map(|_| uniform_size(SIZE));
        let mut text = input(&["a\nb", "c\nd\ne"]);
        let mut engine = session();
        let first = engine
            .layout_sectioned_pages(&text, &sections, &styles, &sizes)
            .unwrap();
        assert_eq!(first.rows.len(), 3);

        text[0].push_str("\nx");
        let changed = engine
            .layout_sectioned_pages(&text, &sections, &styles, &sizes)
            .unwrap();
        let cold = session()
            .layout_sectioned_pages(&text, &sections, &styles, &sizes)
            .unwrap();
        assert_eq!(changed.layout.reuse.page_hits, 2);
        assert_eq!(changed.rows.len(), 4);
        assert_eq!(changed.rows, cold.rows);
        assert_eq!(changed.layout.pages, cold.layout.pages);
        assert_eq!(changed.layout.paragraphs, cold.layout.paragraphs);
        for i in 1..=2 {
            assert!(Arc::ptr_eq(&first.rows[i], &changed.rows[i + 1]));
            assert_eq!(changed.page_metrics(i + 1), first.page_metrics(i));
        }
        assert_eq!(changed.page_metrics(1), first.page_metrics(0));
    }

    #[test]
    fn rejects_empty_and_invalid_section_ranges_but_keeps_legacy_empty_layouts() {
        let page = spec(ROW_HEIGHT);
        let text = input(&["a", "b", "c"]);
        let styles = [FlowStyle::default(); 3];
        let sizes = [(); 3].map(|_| uniform_size(SIZE));
        let mut engine = session();
        for ends in [
            &[][..],
            &[0, 3],
            &[1, 1, 3],
            &[3, 3],
            &[2],
            &[4],
            &[2, 1, 3],
            &[4, 3],
        ] {
            let sections = ends
                .iter()
                .map(|&end| crate::SectionPages::next(end, page))
                .collect::<Vec<_>>();
            assert!(
                engine
                    .layout_sectioned_pages(&text, &sections, &styles, &sizes)
                    .is_err(),
                "accepted ends {ends:?}"
            );
        }
        assert!(
            engine
                .layout_sectioned_pages(&[], &[crate::SectionPages::next(0, page)], &[], &[])
                .is_err()
        );
        for empty in [
            engine.layout_pages(&[], page).unwrap(),
            engine.layout_flow_pages(&[], page, &[]).unwrap(),
            engine.layout_sized_pages(&[], page, &[], &[]).unwrap(),
        ] {
            assert!(empty.rows.is_empty());
            assert_eq!(empty.page_metrics(0), None);
        }
        let legacy = engine.layout_pages(&text, page).unwrap();
        assert_eq!(
            legacy.page_metrics(2),
            Some(PageMetrics {
                section: 0,
                spec: page
            })
        );
    }

    #[test]
    fn section_cache_checks_bounds_and_preserves_last_success_after_late_failure() {
        let page = spec(ROW_HEIGHT);
        let text = input(&["a", "b", "c"]);
        let styles = [FlowStyle::default(); 3];
        let sizes = [(); 3].map(|_| uniform_size(SIZE));
        let mut sections = [
            crate::SectionPages::next(1, page),
            crate::SectionPages::next(3, page),
        ];
        let mut engine = session();
        let first = engine
            .layout_sectioned_pages(&text, &sections, &styles, &sizes)
            .unwrap();
        sections[0].end = 2;
        sections[1].spec.height -= 1;
        let error = engine
            .layout_sectioned_pages(&text, &sections, &styles, &sizes)
            .unwrap_err();
        assert!(error.contains("paragraph 2, line 0: row does not fit"));
        sections[0].end = 1;
        sections[1].spec = page;
        let repeated = engine
            .layout_sectioned_pages(&text, &sections, &styles, &sizes)
            .unwrap();
        assert_eq!(repeated.layout.reuse.page_hits, 3);
        for (old, new) in first.rows.iter().zip(&repeated.rows) {
            assert!(Arc::ptr_eq(old, new));
        }

        sections[0].end = 2;
        let rebound = engine
            .layout_sectioned_pages(&text, &sections, &styles, &sizes)
            .unwrap();
        assert_eq!(rebound.layout.reuse.page_hits, 0);
        assert_eq!(rebound.rows, first.rows);
        assert_eq!(rebound.page_metrics(1).unwrap().section, 0);
        assert_eq!(first.page_metrics(1).unwrap().section, 1);
    }

    #[test]
    fn exact_bottom_fits_and_one_unit_less_breaks_between_rows() {
        let mut engine = session();
        let text = input(&["A😀\nB"]);
        let page = PageSpec {
            space_before: 13,
            ..spec(2 * ROW_HEIGHT + 13)
        };
        let full = engine.layout_pages(&text, page).unwrap();
        assert_eq!(full.rows.len(), 1);
        assert_eq!(full.rows[0].len(), 2);
        let end = &full.rows[0][1];
        assert_eq!((end.paragraph, end.line, end.x), (0, 1, page.left));
        assert_eq!(end.top, page.top + page.space_before + ROW_HEIGHT);
        assert_eq!(end.baseline, end.top + ASCENT);
        assert_eq!(end.bottom, page.height - page.bottom);

        let split = engine
            .layout_pages(
                &text,
                PageSpec {
                    height: page.height - 1,
                    ..page
                },
            )
            .unwrap();
        assert_eq!(split.layout.reuse.page_hits, 0);
        assert_eq!(split.rows.len(), 2);
        assert_eq!(split.rows[1][0].top, page.top);
        assert_eq!(split.hit_test(1, page.left, page.top), Some((0, 3)));
    }

    #[test]
    fn page_break_before_can_be_set_and_cleared_at_exact_fit() {
        let mut engine = session();
        let page = spec(2 * ROW_HEIGHT);
        let text = input(&["a\nb", "c", "d", "e\nf"]);
        let mut styles = [FlowStyle::default(); 4];
        styles[3].page_break_before = true;
        let unbroken = engine.layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(unbroken.rows.len(), 3);
        assert_eq!(unbroken.rows[1][1].paragraph, 2);
        assert_eq!(unbroken.rows[1][1].bottom, page.height - page.bottom);

        styles[2].page_break_before = true;
        let split = engine.layout_flow_pages(&text, page, &styles).unwrap();
        let cold = session().layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(split.rows, cold.rows);
        assert_eq!(split.layout.pages, cold.layout.pages);
        assert_eq!(split.layout.paragraphs, cold.layout.paragraphs);
        assert_eq!(split.layout.reuse.line_hits, text.len());
        assert_eq!(split.layout.reuse.page_hits, 2);
        assert_eq!(split.rows.len(), 4);
        assert_eq!(split.rows[1].len(), 1);
        assert_eq!(split.rows[2][0].paragraph, 2);
        assert_eq!(split.rows[2][0].top, page.top);
        assert!(Arc::ptr_eq(&unbroken.rows[0], &split.rows[0]));
        assert!(Arc::ptr_eq(&unbroken.rows[2], &split.rows[3]));
        let warm = engine.layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(warm.layout.reuse.page_hits, 4);

        styles[2].page_break_before = false;
        let cleared = engine.layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(cleared.rows, unbroken.rows);
        assert_eq!(cleared.layout.pages, unbroken.layout.pages);
        assert_eq!(cleared.layout.paragraphs, unbroken.layout.paragraphs);
        assert_eq!(cleared.layout.reuse.line_hits, text.len());
        assert_eq!(cleared.layout.reuse.page_hits, 2);
        assert!(Arc::ptr_eq(&warm.rows[0], &cleared.rows[0]));
        assert!(Arc::ptr_eq(&warm.rows[3], &cleared.rows[2]));

        // The last paragraph already started on a new page by vertical fit.
        styles[3].page_break_before = false;
        let naturally_split = engine.layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(naturally_split.layout.reuse.page_hits, 3);
        assert_eq!(naturally_split.rows, cleared.rows);
        assert_eq!(naturally_split.layout.pages, cleared.layout.pages);
    }

    #[test]
    fn first_paragraph_break_does_not_create_blank_or_split_continuation_rows() {
        let mut engine = session();
        let text = input(&["a a a"]);
        let mut page = spec(2 * ROW_HEIGHT);
        let prefix = engine.layout_pages(&input(&["a "]), page).unwrap();
        page.width = page.left + prefix.layout.paragraphs[0][0].width + page.right;
        let unflagged = engine.layout_pages(&text, page).unwrap();
        let styles = [FlowStyle {
            page_break_before: true,
            ..FlowStyle::default()
        }];
        let flagged = session().layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(flagged.rows.len(), 2);
        assert_eq!(flagged.rows[0].len(), 2);
        assert_eq!(flagged.rows[0][0].line, 0);
        assert_eq!(flagged.rows[0][1].line, 1);
        assert_eq!(flagged.rows[1][0].line, 2);
        assert_eq!(flagged.rows[1][0].top, page.top);
        assert_eq!(flagged.rows, unflagged.rows);
        assert_eq!(flagged.layout.pages, unflagged.layout.pages);
        assert_eq!(flagged.layout.paragraphs, unflagged.layout.paragraphs);

        let warm = engine.layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(warm.layout.reuse.page_hits, 2);
        assert_eq!(warm.rows, flagged.rows);
        assert!(Arc::ptr_eq(&unflagged.rows[0], &warm.rows[0]));
        assert!(Arc::ptr_eq(&unflagged.rows[1], &warm.rows[1]));
    }

    #[test]
    fn widow_control_balances_a_final_single_row_and_reuses_stable_pages() {
        let mut engine = session();
        let text = input(&["a\nb\nc\nd\ne\nf\ng"]);
        let styles = [FlowStyle {
            widow_control: true,
            ..FlowStyle::default()
        }];
        let page = spec(3 * ROW_HEIGHT);
        let rows =
            |snapshot: &PhysicalSnapshot| snapshot.rows.iter().map(|r| r.len()).collect::<Vec<_>>();
        let cold = engine.layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(rows(&cold), [3, 2, 2]);
        assert_eq!(cold.rows[2][0].line, 5);
        let warm = engine.layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(warm.layout.reuse.page_hits, 3);
        assert_eq!(cold.rows, warm.rows);
        assert_eq!(
            rows(
                &engine
                    .layout_flow_pages(&text, spec(ROW_HEIGHT), &styles)
                    .unwrap()
            ),
            [1; 7]
        );
    }

    #[test]
    fn widow_control_can_defer_an_unstarted_paragraph_and_revalidate_lookahead() {
        let mut engine = session();
        let styles = [
            FlowStyle::default(),
            FlowStyle::default(),
            FlowStyle {
                widow_control: true,
                ..FlowStyle::default()
            },
        ];
        let page = spec(3 * ROW_HEIGHT);
        let text = input(&["a", "b", "c\nd\ne"]);
        let before = engine.layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!([before.rows[0].len(), before.rows[1].len()], [2, 3]);
        let warm = engine.layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(warm.layout.reuse.page_hits, 2);
        let shorter = input(&["a", "b", "c"]);
        let after = engine.layout_flow_pages(&shorter, page, &styles).unwrap();
        let cold = session()
            .layout_flow_pages(&shorter, page, &styles)
            .unwrap();
        assert_eq!(after.layout.reuse.page_hits, 0);
        assert_eq!(after.rows, cold.rows);
        assert_eq!(after.rows[0].len(), 3);
    }

    #[test]
    fn keep_next_respects_exact_fit_explicit_breaks_and_section_boundaries() {
        let mut engine = session();
        let text = input(&["a", "b", "c", "d"]);
        let mut styles = [FlowStyle::default(); 4];
        styles[1].keep_next = true;
        styles[2].keep_next = true;
        styles[2].after = 17;
        styles[3].before = 11;
        let page = spec(3 * ROW_HEIGHT + styles[2].after);
        let exact = engine.layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!([exact.rows[0].len(), exact.rows[1].len()], [1, 3]);
        assert_eq!(exact.rows[1][2].bottom, page.height - page.bottom);
        let shorter = PageSpec {
            bottom: page.bottom + 1,
            ..page
        };
        let oversized = engine.layout_flow_pages(&text, shorter, &styles).unwrap();
        assert_eq!([oversized.rows[0].len(), oversized.rows[1].len()], [2, 2]);
        assert_eq!(oversized.layout.reuse.line_hits, text.len());

        styles[2].page_break_before = true;
        let forced = engine.layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!([forced.rows[0].len(), forced.rows[1].len()], [2, 2]);
        styles[2].page_break_before = false;
        let sections = [
            crate::SectionPages::next(2, page),
            crate::SectionPages::next(4, page),
        ];
        let sized = [SIZE; 4].map(uniform_size);
        let sectioned = engine
            .layout_sectioned_pages(&text, &sections, &styles, &sized)
            .unwrap();
        assert_eq!([sectioned.rows[0].len(), sectioned.rows[1].len()], [2, 2]);
        assert_eq!(sectioned.page_metrics(1).unwrap().section, 1);
    }

    #[test]
    fn keep_lines_uses_actual_row_heights_leading_and_collapsed_spacing() {
        let mut engine = session_with_leading();
        let text = input(&["a", "b\nC\nd"]);
        let styles = [
            FlowStyle {
                after: 23,
                ..FlowStyle::default()
            },
            FlowStyle {
                before: 13,
                after: 100,
                keep_lines: true,
                ..FlowStyle::default()
            },
        ];
        let sizes = [
            uniform_size(SIZE),
            ParagraphSize {
                default: SIZE,
                language: None,
                spans: vec![
                    SizeSpan { end: 2, size: SIZE },
                    SizeSpan {
                        end: 3,
                        size: LARGE_SIZE,
                    },
                    SizeSpan { end: 5, size: SIZE },
                ],
            },
        ];
        let page = spec(3 * ROW_HEIGHT + LARGE_HEIGHT + 2 * LARGE_LEADING + styles[0].after);
        let exact = engine
            .layout_sized_pages(&text, page, &styles, &sizes)
            .unwrap();
        assert_eq!(exact.rows.len(), 1);
        let rows = &exact.rows[0];
        assert_eq!(rows[1].top - rows[0].bottom, styles[0].after);
        assert_eq!(rows[2].top - rows[1].bottom, LARGE_LEADING);
        assert_eq!(rows[3].top - rows[2].bottom, LARGE_LEADING);
        assert_eq!(rows[3].bottom, page.height - page.bottom);

        let spill = engine
            .layout_sized_pages(
                &text,
                PageSpec {
                    bottom: page.bottom + 1,
                    ..page
                },
                &styles,
                &sizes,
            )
            .unwrap();
        assert_eq!(spill.layout.reuse.line_hits, text.len());
        assert_eq!(spill.rows.len(), 2);
        assert_eq!(spill.rows[0].len(), 1);
        assert_eq!(spill.rows[1].len(), 3);
        assert_eq!(spill.rows[1][0].top, page.top + styles[1].before);
    }

    #[test]
    fn keep_lines_fits_fresh_exactly_but_falls_back_to_splitting_when_oversized() {
        let mut engine = session();
        let text = input(&["a", "b\nc\nd"]);
        let mut styles = [
            FlowStyle::default(),
            FlowStyle {
                before: 13,
                keep_lines: true,
                ..FlowStyle::default()
            },
        ];
        let page = spec(styles[1].before + 3 * ROW_HEIGHT);
        let exact = engine.layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(exact.rows.len(), 2);
        assert_eq!(exact.rows[0].len(), 1);
        assert_eq!(exact.rows[1].len(), 3);
        assert_eq!(exact.rows[1][2].bottom, page.height - page.bottom);

        let page = PageSpec {
            bottom: page.bottom + 1,
            ..page
        };
        let oversized = engine.layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(oversized.rows.len(), 2);
        assert_eq!(oversized.rows[0].len(), 2);
        assert_eq!(oversized.rows[0][1].paragraph, 1);
        assert_eq!(oversized.rows[1][0].line, 1);
        assert_eq!(oversized.rows[1][0].top, page.top);

        styles[1].page_break_before = true;
        let forced = engine.layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(forced.rows.len(), 3);
        assert_eq!(forced.rows[0].len(), 1);
        assert_eq!(forced.rows[1].len(), 2);
        assert_eq!(forced.rows[1][0].top, page.top + styles[1].before);
        assert_eq!(forced.rows[2][0].top, page.top);
        assert_eq!(forced.rows[2][0].line, 2);
    }

    #[test]
    fn cached_keep_lines_break_follows_lookahead_flags_and_wrapped_fit() {
        let mut engine = session();
        let mut page = spec(2 * ROW_HEIGHT);
        let prefix = engine.layout_pages(&input(&["b "]), page).unwrap();
        page.width = page.left + prefix.layout.paragraphs[0][0].width + page.right;
        let mut text = input(&["a\na", "a", "b b", "e\ne"]);
        let mut styles = [FlowStyle::default(); 4];
        styles[3].page_break_before = true;

        for (keep_lines, page_hits) in [(true, 0), (true, 4), (false, 2), (true, 2)] {
            styles[2].keep_lines = keep_lines;
            let warm = engine.layout_flow_pages(&text, page, &styles).unwrap();
            let cold = session().layout_flow_pages(&text, page, &styles).unwrap();
            assert_eq!(warm.rows, cold.rows);
            assert_eq!(warm.layout.pages, cold.layout.pages);
            assert_eq!(warm.layout.paragraphs, cold.layout.paragraphs);
            assert_eq!(warm.layout.paragraphs[2].len(), 2);
            assert_eq!(warm.layout.reuse.page_hits, page_hits);
            assert_eq!(warm.rows[1].len(), if keep_lines { 1 } else { 2 });
            assert_eq!(warm.rows[2][0].line, usize::from(!keep_lines));
        }
        let warm = engine.layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(warm.layout.reuse.line_hits, text.len());
        assert_eq!(warm.layout.reuse.page_hits, warm.rows.len());

        // Same lookahead cursor and first row metrics; the third wrapped row
        // makes the paragraph oversized and removes the old early break.
        text[2] = "b b b".into();
        let oversized = engine.layout_flow_pages(&text, page, &styles).unwrap();
        let cold = session().layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(oversized.rows, cold.rows);
        assert_eq!(oversized.layout.pages, cold.layout.pages);
        assert_eq!(oversized.rows[1].len(), 2);
        assert_eq!(oversized.rows[2][0].line, 1);
        assert_eq!(oversized.layout.reuse.line_hits, text.len() - 1);
        assert_eq!(oversized.layout.reuse.page_hits, 2);
        assert!(Arc::ptr_eq(&oversized.rows[0], &warm.rows[0]));
        assert!(Arc::ptr_eq(&oversized.rows[3], &warm.rows[3]));
    }

    #[test]
    fn overlaps_paragraph_spacing_and_translates_hits_without_hitting_gaps() {
        let mut engine = session();
        let mut page = spec(2 * ROW_HEIGHT + 18);
        page.space_before = 7;
        page.space_after = 11;
        let physical = engine.layout_pages(&input(&["A😀", ""]), page).unwrap();
        assert_eq!(physical.rows.len(), 1);
        let first = &physical.rows[0][0];
        let second = &physical.rows[0][1];
        assert_eq!(first.top, page.top + page.space_before);
        assert_eq!(second.top - first.bottom, page.space_after);
        assert_eq!(second.bottom, page.height - page.bottom);
        let width = physical.layout.paragraphs[0][0].width;
        assert_eq!(
            physical.hit_test(0, first.x + width, first.baseline),
            Some((0, 2))
        );
        assert_eq!(physical.layout.hit_row(0, 0, width), Some((0, 2)));
        assert_eq!(physical.hit_test(0, first.x + width + 1, first.top), None);
        assert_eq!(physical.hit_test(0, i32::MIN, first.top), None);
        assert_eq!(physical.hit_test(0, first.x, first.top - 1), None);
        assert_eq!(physical.hit_test(0, first.x, first.bottom), None);
        assert_eq!(physical.hit_test(0, second.x, second.top), Some((1, 0)));
        assert_eq!(physical.hit_test(0, second.x, second.bottom), None);
        assert_eq!(physical.hit_test(1, first.x, first.top), None);

        let split = PageSpec {
            height: page.height - 1,
            ..page
        };
        let physical = engine.layout_pages(&input(&["A😀", ""]), split).unwrap();
        assert_eq!(physical.rows.len(), 2);
        assert_eq!(physical.rows[1][0].top, split.top + split.space_before);
    }

    #[test]
    fn wraps_to_content_width_instead_of_full_page_width() {
        let mut engine = session();
        let page = spec(2 * ROW_HEIGHT);
        let prefix = engine.layout_pages(&input(&["a "]), page).unwrap();
        let width = prefix.layout.paragraphs[0][0].width;
        let narrow = PageSpec {
            left: 2 * width,
            width: 3 * width + page.right,
            ..page
        };
        let physical = engine.layout_pages(&input(&["a b"]), narrow).unwrap();
        assert_eq!(physical.rows[0].len(), 2);
        let first_width = physical.layout.paragraphs[0][0].width;
        assert_eq!(
            physical.hit_test(0, narrow.left + first_width, narrow.top),
            Some((0, 2))
        );
    }

    #[test]
    fn first_and_hanging_indents_change_wrapping_but_do_not_repeat_after_lf() {
        let mut engine = session();
        let text = input(&["a b\nc"]);
        let mut page = spec(ROW_HEIGHT);
        let unindented = engine.layout_pages(&text, page).unwrap();
        let first_hard_line = unindented.layout.paragraphs[0][0].width;
        let prefix_width = unindented.layout.paragraphs[0][0]
            .carets
            .iter()
            .find(|caret| caret.offset == 2)
            .unwrap()
            .x;
        let mut style = FlowStyle {
            left: 32,
            right: 16,
            first_line: first_hard_line - prefix_width + 3,
            align: FlowAlign::Center,
            ..FlowStyle::default()
        };
        page.width = page.left + style.left + first_hard_line + 4 + style.right + page.right;

        let positive = engine.layout_flow_pages(&text, page, &[style]).unwrap();
        assert_eq!(positive.rows.len(), 3);
        let lines = &positive.layout.paragraphs[0];
        assert_eq!(lines[0].end, 2);
        assert_eq!(lines[2].start, 4);
        // The first row has a single unit of spare width, rounded down.
        assert_eq!(
            positive.rows[0][0].x,
            page.left + style.left + style.first_line
        );
        for (index, line) in lines.iter().enumerate().skip(1) {
            let centered = (first_hard_line + 4 - line.width) / 2;
            assert_eq!(positive.rows[index][0].x, page.left + style.left + centered);
        }
        let warm = engine.layout_flow_pages(&text, page, &[style]).unwrap();
        assert_eq!(warm.layout.reuse.line_hits, 1);
        assert_eq!(warm.layout.reuse.page_hits, 3);
        assert!(Arc::ptr_eq(lines, &warm.layout.paragraphs[0]));
        assert!(Arc::ptr_eq(&positive.rows[0], &warm.rows[0]));

        style.align = FlowAlign::Left;
        style.first_line = -style.left;
        let hanging = engine.layout_flow_pages(&text, page, &[style]).unwrap();
        assert_eq!(hanging.rows.len(), 2);
        assert_eq!(hanging.layout.paragraphs[0][0].end, 3);
        assert_eq!(hanging.rows[0][0].x, page.left);
        assert_eq!(hanging.rows[1][0].x, page.left + style.left);
        assert_eq!(hanging.layout.reuse.shaped_hits, 1);
        assert_eq!(hanging.layout.reuse.line_hits, 0);
        assert_eq!(hanging.layout.reuse.page_hits, 0);
        let cold = session().layout_flow_pages(&text, page, &[style]).unwrap();
        assert_eq!(hanging.rows, cold.rows);
        assert_eq!(hanging.layout.paragraphs, cold.layout.paragraphs);
    }

    #[test]
    fn right_aligned_rows_end_at_the_right_indent_and_overlong_rows_keep_their_start() {
        let mut engine = session();
        let mut page = spec(2 * ROW_HEIGHT);
        let text = input(&["a\nb"]);
        let style = FlowStyle {
            left: 30,
            right: 40,
            first_line: 10,
            align: FlowAlign::Right,
            ..FlowStyle::default()
        };
        let wide = engine.layout_flow_pages(&text, page, &[style]).unwrap();
        for (row, line) in wide.rows[0].iter().zip(wide.layout.paragraphs[0].iter()) {
            assert_eq!(row.x + line.width, page.width - page.right - style.right);
        }

        page.width = page.left + style.left + style.first_line + 1 + style.right + page.right;
        let narrow = engine.layout_flow_pages(&text, page, &[style]).unwrap();
        assert_eq!(
            narrow.rows[0][0].x,
            page.left + style.left + style.first_line
        );
        assert_eq!(narrow.rows[0][1].x, page.left + style.left);
    }

    #[test]
    fn rejects_out_of_content_indents_and_nonpositive_line_boxes() {
        let mut engine = session();
        let page = spec(ROW_HEIGHT);
        let usable = page.width - page.left - page.right;
        let text = input(&["a"]);
        for (left, right, first_line, reason) in [
            (0, 0, -1, "stay within"),
            (-1, 0, 2, "stay within"),
            (0, -1, 0, "stay within"),
            (0, 0, usable, "first line"),
            (1, usable - 1, -1, "continuation line"),
            (i32::MAX, i32::MAX, i32::MAX, "first line"),
        ] {
            let style = FlowStyle {
                left,
                right,
                first_line,
                ..FlowStyle::default()
            };
            let error = engine.layout_flow_pages(&text, page, &[style]).unwrap_err();
            assert!(error.contains(reason), "{error}");
        }
    }

    #[test]
    fn moving_a_paragraph_box_without_resizing_it_reuses_wrapping_not_placement() {
        let mut engine = session();
        let page = spec(ROW_HEIGHT);
        let text = input(&["a", "b"]);
        let mut styles = [
            FlowStyle::default(),
            FlowStyle {
                left: 20,
                right: 10,
                first_line: -5,
                ..FlowStyle::default()
            },
        ];
        let before = engine.layout_flow_pages(&text, page, &styles).unwrap();
        styles[1].left += 5;
        styles[1].right -= 5;
        let after = engine.layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(after.layout.reuse.line_hits, 2);
        assert_eq!(after.layout.reuse.page_hits, 1);
        assert!(Arc::ptr_eq(&before.rows[0], &after.rows[0]));
        assert!(Arc::ptr_eq(
            &before.layout.paragraphs[1],
            &after.layout.paragraphs[1],
        ));
        assert_eq!(before.rows[1][0].x, page.left + 15);
        assert_eq!(after.rows[1][0].x, page.left + 20);
    }

    #[test]
    fn leading_is_between_rows_not_in_the_hit_box_or_at_the_end_of_a_page() {
        let mut engine = session_with_leading();
        let page = spec(3 * ROW_HEIGHT + 2 * LEADING);
        let styles = [
            FlowStyle {
                after: 5,
                ..FlowStyle::default()
            },
            FlowStyle {
                before: 3,
                ..FlowStyle::default()
            },
        ];
        let composed = engine
            .layout_flow_pages(&input(&["A\nB", "C"]), page, &styles)
            .unwrap();
        assert_eq!(composed.rows.len(), 1);
        let rows = &composed.rows[0];
        assert_eq!(rows[1].top - rows[0].bottom, LEADING);
        assert_eq!(rows[2].top - rows[1].bottom, LEADING);
        assert_eq!(rows[2].bottom, page.height - page.bottom);
    }

    #[test]
    fn mixed_rows_use_per_line_ascenders_and_max_leading_at_exact_fit() {
        let mut engine = session_with_leading();
        let text = input(&["aB\nc\n", "D"]);
        let sizes = [
            ParagraphSize {
                default: LARGE_SIZE,
                language: None,
                spans: vec![
                    SizeSpan { end: 1, size: SIZE },
                    SizeSpan {
                        end: 2,
                        size: LARGE_SIZE,
                    },
                    SizeSpan { end: 5, size: SIZE },
                ],
            },
            uniform_size(SIZE),
        ];
        let styles = [
            FlowStyle {
                before: 5,
                after: 15,
                ..FlowStyle::default()
            },
            FlowStyle {
                before: 11,
                after: 23,
                ..FlowStyle::default()
            },
        ];
        let page = spec(styles[0].before + 2 * (LARGE_HEIGHT + ROW_HEIGHT) + 3 * LARGE_LEADING);
        let exact = engine
            .layout_sized_pages(&text, page, &styles, &sizes)
            .unwrap();
        assert_eq!(exact.rows.len(), 1);
        let rows = &exact.rows[0];
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].top, page.top + styles[0].before);
        // The first row mixes two sizes; the trailing empty row uses the
        // paragraph default, not the last text size or the session size.
        for (row, (ascent, descent)) in rows.iter().zip([
            (LARGE_ASCENT, LARGE_DESCENT),
            (ASCENT, DESCENT),
            (LARGE_ASCENT, LARGE_DESCENT),
            (ASCENT, DESCENT),
        ]) {
            assert_eq!(row.baseline - row.top, ascent);
            assert_eq!(row.bottom - row.baseline, descent);
        }
        for pair in rows.windows(2) {
            assert_eq!(pair[1].top - pair[0].bottom, LARGE_LEADING);
        }
        assert_eq!(rows[3].bottom, page.height - page.bottom);

        let split = engine
            .layout_sized_pages(
                &text,
                PageSpec {
                    bottom: page.bottom + 1,
                    ..page
                },
                &styles,
                &sizes,
            )
            .unwrap();
        assert_eq!(split.layout.reuse.line_hits, 2);
        assert_eq!(split.layout.reuse.page_hits, 0);
        assert_eq!(split.rows.len(), 2);
        assert_eq!(&*split.rows[0], &rows[..3]);
        assert_eq!(split.rows[1][0].top, page.top + styles[1].before);
    }

    #[test]
    fn cached_break_uses_new_lookahead_size_even_when_lookahead_is_rewrapped() {
        let mut engine = session_with_leading();
        let page = spec(LARGE_HEIGHT + LARGE_LEADING + ROW_HEIGHT);
        let text = input(&["A", "B"]);
        let mut styles = [FlowStyle::default(); 2];
        let mut sizes = [uniform_size(LARGE_SIZE), uniform_size(LARGE_SIZE)];
        let first = engine
            .layout_sized_pages(&text, page, &styles, &sizes)
            .unwrap();
        assert_eq!(first.rows.len(), 2);

        sizes[1].default = SIZE + 1; // Rounding adds one unit to the ascent.
        styles[1].left = 17; // A different line box, not just a metrics change.
        let still_breaks = engine
            .layout_sized_pages(&text, page, &styles, &sizes)
            .unwrap();
        assert_eq!(still_breaks.layout.reuse.line_hits, 1);
        assert_eq!(still_breaks.layout.reuse.page_hits, 1);
        assert!(Arc::ptr_eq(&first.rows[0], &still_breaks.rows[0]));
        assert_eq!(still_breaks.rows.len(), 2);
        assert_eq!(still_breaks.rows[1][0].baseline, page.top + ASCENT + 1);

        sizes[1].default = SIZE;
        let exact = engine
            .layout_sized_pages(&text, page, &styles, &sizes)
            .unwrap();
        let cold = session_with_leading()
            .layout_sized_pages(&text, page, &styles, &sizes)
            .unwrap();
        assert_eq!(exact.layout.reuse.page_hits, 0);
        assert_eq!(exact.rows, cold.rows);
        assert_eq!(exact.layout.pages, cold.layout.pages);
        assert_eq!(exact.rows.len(), 1);
        assert_eq!(exact.rows[0][1].bottom, page.height - page.bottom);
        let warm = engine
            .layout_sized_pages(&text, page, &styles, &sizes)
            .unwrap();
        assert_eq!(warm.layout.reuse.page_hits, 1);
        assert!(Arc::ptr_eq(&exact.rows[0], &warm.rows[0]));
    }

    #[test]
    fn alignment_changes_only_physical_placement_and_preserves_neighboring_pages() {
        let mut engine = session();
        let mut page = spec(ROW_HEIGHT);
        let text = input(&["a", "b", "c", "d"]);
        let uniform = engine.layout_pages(&text, page).unwrap();
        let center_width = uniform.layout.paragraphs[1][0].width;
        page.width = page.left + page.right + center_width + 301;
        let uniform = engine.layout_pages(&text, page).unwrap();

        // Explicit styles override both uniform spacings, including when zero.
        page.space_before = 50;
        page.space_after = 51;
        let mut styles = [FlowStyle::default(); 4];
        let before = engine.layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(before.layout.reuse.page_hits, 4);
        assert_eq!(before.rows, uniform.rows);

        styles[1].align = FlowAlign::Center;
        styles[2].align = FlowAlign::Right;
        let after = engine.layout_flow_pages(&text, page, &styles).unwrap();
        let cold = session().layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(after.layout.reuse.shaped_hits, 4);
        assert_eq!(after.layout.reuse.line_hits, 4);
        assert_eq!(after.layout.reuse.page_hits, 2);
        assert_eq!(after.rows, cold.rows);
        assert_eq!(after.layout.pages, cold.layout.pages);
        for (old, new) in before
            .layout
            .paragraphs
            .iter()
            .zip(&after.layout.paragraphs)
        {
            assert!(Arc::ptr_eq(old, new));
        }
        for index in [0, 3] {
            assert!(Arc::ptr_eq(&before.rows[index], &after.rows[index]));
        }
        assert_eq!(after.rows[1][0].x, page.left + 150);
        assert_eq!(
            after.rows[2][0].x + after.layout.paragraphs[2][0].width,
            page.width - page.right
        );
        assert_eq!(after.hit_test(1, page.left + 150, page.top), Some((1, 0)));
        assert_eq!(after.hit_test(1, page.left, page.top), None);
        assert_eq!(before.hit_test(1, page.left, page.top), Some((1, 0)));
    }

    #[test]
    fn spacing_lookahead_changes_the_break_only_when_the_row_can_fit() {
        let mut engine = session();
        let page = spec(2 * ROW_HEIGHT + 7);
        let text = input(&["a", "b", "c", "d"]);
        let mut styles = [FlowStyle::default(); 4];
        styles[1].before = 9;
        let before = engine.layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(
            before
                .rows
                .iter()
                .map(|rows| rows.len())
                .collect::<Vec<_>>(),
            [1, 1, 2]
        );
        assert_eq!(before.rows[1][0].top, page.top + 9);

        styles[1].before = 8;
        let still_breaks = engine.layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(still_breaks.layout.reuse.page_hits, 2);
        assert!(Arc::ptr_eq(&before.rows[0], &still_breaks.rows[0]));
        assert_eq!(still_breaks.rows[1][0].top, page.top + 8);

        styles[1].before = 7;
        let after = engine.layout_flow_pages(&text, page, &styles).unwrap();
        let cold = session().layout_flow_pages(&text, page, &styles).unwrap();
        assert_eq!(after.rows, cold.rows);
        assert_eq!(after.layout.pages, cold.layout.pages);
        assert_eq!(after.layout.reuse.page_hits, 1);
        assert_eq!(after.rows[0][1].bottom, page.height - page.bottom);
        assert_eq!(after.rows[0][1].top - after.rows[0][0].bottom, 7);
        assert!(Arc::ptr_eq(&before.rows[2], &after.rows[1]));
        assert_eq!(before.rows[0].len(), 1);
        assert_eq!(before.rows[1][0].top, page.top + 9);
        assert_eq!(before.hit_test(1, page.left, page.top + 9), Some((1, 0)));
        assert_eq!(after.hit_test(1, page.left, page.top + 9), Some((2, 0)));
    }

    #[test]
    fn explicit_styles_require_one_per_paragraph_and_keep_overlong_rows_at_the_margin() {
        let mut engine = session();
        let page = PageSpec {
            width: 11,
            right: 0,
            ..spec(ROW_HEIGHT)
        };
        let text = input(&["a"]);
        assert!(
            engine
                .layout_flow_pages(&text, page, &[])
                .unwrap_err()
                .contains("one flow style")
        );
        let style = FlowStyle {
            align: FlowAlign::Right,
            ..FlowStyle::default()
        };
        let fit = engine.layout_flow_pages(&text, page, &[style]).unwrap();
        assert!(fit.layout.paragraphs[0][0].width > 1);
        assert_eq!(fit.rows[0][0].x, page.left);
    }

    #[test]
    fn rejects_unusable_area_and_layout_overflow() {
        let mut engine = session();
        let text = input(&["abc"]);
        assert!(
            engine
                .layout_pages(&text, spec(ROW_HEIGHT - 1))
                .unwrap_err()
                .contains("row does not fit")
        );
        let page = PageSpec {
            space_before: i32::MAX,
            ..spec(ROW_HEIGHT)
        };
        assert!(
            engine
                .layout_pages(&text, page)
                .unwrap_err()
                .contains("row does not fit")
        );
        let page = PageSpec {
            width: i32::MAX,
            left: i32::MAX,
            right: i32::MAX,
            ..spec(ROW_HEIGHT)
        };
        assert!(
            engine
                .layout_pages(&text, page)
                .unwrap_err()
                .contains("positive page content area")
        );
        let page = PageSpec {
            width: i32::MAX,
            left: i32::MAX - 1,
            right: 0,
            ..spec(ROW_HEIGHT)
        };
        assert!(
            engine
                .layout_pages(&text, page)
                .unwrap_err()
                .contains("physical x coordinate overflows")
        );
    }

    #[test]
    fn reuses_both_placement_buffers_across_repeat_and_page_shift() {
        let mut engine = session();
        let page = spec(2 * ROW_HEIGHT);
        let text = input(&["a\nb", "c\nd", "e\nf"]);
        let before = engine.layout_pages(&text, page).unwrap();
        assert_eq!(before.layout.reuse.page_hits, 0);
        let repeated = engine.layout_pages(&text, page).unwrap();
        assert_eq!(repeated.layout.reuse.page_hits, 3);
        assert!(!Arc::ptr_eq(&before.owner, &repeated.owner));
        assert!(Arc::ptr_eq(&before.owner, &before.clone().owner));
        let encoded = serde_json::to_value(&before).unwrap();
        assert!(encoded.get("owner").is_none());

        let edited = input(&["a\nb", "c\nd\nX\nY", "e\nf"]);
        let after = engine.layout_pages(&edited, page).unwrap();
        let cold = session().layout_pages(&edited, page).unwrap();
        assert_eq!(after.layout.reuse.page_hits, 2);
        assert_eq!(after.rows, cold.rows);
        assert_eq!(after.layout.pages, cold.layout.pages);
        for (old, new) in [(0, 0), (2, 3)] {
            assert!(Arc::ptr_eq(&repeated.rows[old], &before.rows[old]));
            assert!(Arc::ptr_eq(&after.rows[new], &before.rows[old]));
            assert!(Arc::ptr_eq(
                &after.layout.pages[new].lines,
                &before.layout.pages[old].lines,
            ));
        }
        assert!(!Arc::ptr_eq(&after.rows[1], &before.rows[1]));
    }

    #[test]
    fn revalidates_old_document_end_when_input_is_appended() {
        let mut engine = session();
        let page = spec(2 * ROW_HEIGHT);
        let empty = engine.layout_pages(&[], page).unwrap();
        assert!(empty.rows.is_empty());
        let before = engine.layout_pages(&input(&["a"]), page).unwrap();
        let after = engine.layout_pages(&input(&["a", "b"]), page).unwrap();
        assert_eq!(after.layout.reuse.page_hits, 0);
        assert_eq!(before.rows[0].len(), 1);
        assert_eq!(after.rows[0].len(), 2);
    }
}
