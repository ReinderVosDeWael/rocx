//! Experimental, font-pinned layout for fixed grids and physical pages.
//! Coordinates are 1/64 point; source offsets count Unicode scalar values.

mod bookmarks;
mod bound;
mod column_charts;
mod footnotes;
mod glyph_colors;
mod hyperlinks;
mod import;
mod inline_images;
mod labeled_shapes;
mod line_numbers;
mod list_labels;
mod math_fractions;
mod navigation;
#[doc(hidden)]
pub mod outline;
mod page_borders;
mod page_numbers;
mod pages;
mod physical;
mod selection;
mod stories;
mod table_layout;
mod text_boxes;
mod underlines;
pub use bookmarks::{BookmarkLink, BookmarkRange};
pub use comments::{CommentRange, CommentRun};
mod comments;
pub use bound::{OpenedPages, SectionedPages, WorkingPages};
pub use column_charts::{
    ChartColumn, ChartLabel, ChartPlacement, ChartRect, ChartTick, ObjectLabel,
};
pub use footnotes::FootnoteGeometry;
pub use glyph_colors::GlyphColorSpan;
pub use hyperlinks::LinkRegion;
pub use import::plain_section;
pub use inline_images::{EllipsePlacement, ImagePlacement};
pub use labeled_shapes::LabeledShapePlacement;
pub use line_numbers::LineNumberLabel;
pub use list_labels::ListLabel;
pub use math_fractions::{FractionOperand, FractionPlacement};
pub use navigation::{CaretMove, VisualPosition};
pub use page_borders::{PageBorderPaint, PageBorderSide, PageBorderStyle};
pub use page_numbers::PageNumberLabel;
pub use physical::{ColumnSeparator, PageMetrics, PageSpec, PhysicalSnapshot, Row};
pub use rocx::editor::layout_bridge::ShapeOutlinePaint;
pub use selection::{Affinity, CaretBox, SelectionRect, TextPoint};
pub(crate) use stories::PageStories;
pub use stories::{StoryGeometry, StoryKind, StoryLinkRegion};
pub use table_layout::{TableCell, TableCellLabel, TableRow};
pub use text_boxes::{TextBoxLabel, TextBoxPlacement};
pub use underlines::UnderlineSegment;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum FlowAlign {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FlowStyle {
    pub page_break_before: bool,
    pub keep_lines: bool,
    pub keep_next: bool,
    pub widow_control: bool,
    // Composed from current section geometry; zero means no movable chain.
    pub keep_next_height: i64,
    pub align: FlowAlign,
    pub before: i32,
    pub after: i32,
    pub left: i32,
    pub right: i32,
    pub first_line: i32,
    pub first_line_min_size: i32,
    pub line_minimum: i32,
    // In 240ths of a single line. None is also the canonical single-line style.
    pub line_multiplier: Option<i32>,
}

impl FlowStyle {
    fn row_size(self, index: usize, line: &Line) -> i32 {
        if index == 0 {
            line.font_size.max(self.first_line_min_size)
        } else {
            line.font_size
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Widths {
    pub first: i32,
    pub rest: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Wrap {
    widths: Widths,
    justify: bool,
}
mod text;

use rocx::editor::layout_bridge::LatinLanguage;
use std::{
    hash::{BuildHasher, RandomState},
    mem::size_of,
    sync::Arc,
};

use lru::LruCache;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Glyph {
    pub id: u32,
    /// Session-local face containing this glyph ID.
    pub font_slot: u8,
    pub x: i32,
    pub y: i32,
    pub advance: i32,
    pub cluster: u32,
    /// Resolved font size in 1/64 point for painting this outline.
    pub font_size: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Caret {
    pub offset: u32,
    pub x: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Line {
    pub start: u32,
    pub end: u32,
    pub width: i32,
    /// Largest contributing font size, or the paragraph default if empty.
    pub font_size: i32,
    pub glyphs: Vec<Glyph>,
    pub carets: Vec<Caret>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PlacedLine {
    pub paragraph: usize,
    pub line: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Page {
    pub lines: Arc<[PlacedLine]>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Reuse {
    /// Shaping-cache hits; reusing a draft's existing lines needs no lookup.
    pub shaped_hits: usize,
    /// Paragraph wraps reused from the cache or the active draft snapshot.
    pub line_hits: usize,
    pub page_hits: usize,
}

/// Current session-owned paragraph-cache charges. These exclude fonts,
/// checkpoint arrays, allocator/bookkeeping overhead and externally held
/// snapshots; `estimated_bytes` is not process or Wasm linear-memory usage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct CacheStats {
    pub paragraphs: usize,
    pub wrap_variants: usize,
    pub estimated_bytes: usize,
    pub budget_bytes: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct LayoutSnapshot {
    pub paragraphs: Vec<Arc<Vec<Line>>>,
    pub pages: Vec<Page>,
    pub reuse: Reuse,
}

enum ParagraphInput<'a> {
    Text,
    NonText,
    PriorWrap(&'a Arc<Vec<Line>>),
}

impl LayoutSnapshot {
    /// Return the paragraph index and nearest scalar caret on a visual row.
    pub fn hit_row(&self, page: usize, row: usize, x: i32) -> Option<(usize, u32)> {
        let placement = self.pages.get(page)?.lines.get(row)?;
        let line = self
            .paragraphs
            .get(placement.paragraph)?
            .get(placement.line)?;
        if !(0..=line.width).contains(&x) {
            return None;
        }
        // LTR shaping produces monotone x. Resolve equidistant hits to the
        // earlier stop, including several stops rounded to the same x.
        let caret = nearest_caret(line, x)?;
        Some((placement.paragraph, caret.offset))
    }
}

fn nearest_caret(line: &Line, x: i32) -> Option<&Caret> {
    let right = line.carets.partition_point(|c| c.x < x);
    match (
        right.checked_sub(1).map(|i| &line.carets[i]),
        line.carets.get(right),
    ) {
        (Some(left), r) if r.is_none_or(|r| left.x.abs_diff(x) <= r.x.abs_diff(x)) => line
            .carets
            .get(line.carets.partition_point(|c| c.x < left.x)),
        (_, r) => r,
    }
}

struct Entry {
    text: Arc<str>,
    face_slot: u8,
    face_spans: Vec<FaceSpan>,
    language: Option<LatinLanguage>,
    default_size: i32,
    sizes: Vec<SizeSpan>,
    shaped: text::Shaped,
    // MRU first. A repeated string can occur in several differently indented
    // paragraphs in the same revision without the widths evicting each other.
    wraps: [Option<Wrapped>; 4],
    base_cost: usize,
    cost: usize,
}

struct Wrapped {
    wrap: Wrap,
    tabs: Box<[text::TabStop]>,
    lines: Arc<Vec<Line>>,
    cost: usize,
}

impl Entry {
    fn matches(
        &self,
        text: &str,
        default_size: i32,
        sizes: &[SizeSpan],
        faces: FacePlan<'_>,
        language: Option<LatinLanguage>,
    ) -> bool {
        self.text.as_ref() == text
            && self.face_slot == faces.default
            && self.face_spans == faces.spans
            && self.language == language
            && self.default_size == default_size
            && self.sizes == sizes
    }

    fn lines(&mut self, wrap: Wrap, tabs: &[text::TabStop]) -> Option<Arc<Vec<Line>>> {
        let index = self.wraps.iter().position(|v| {
            v.as_ref()
                .is_some_and(|v| v.wrap == wrap && &*v.tabs == tabs)
        })?;
        self.wraps[..=index].rotate_right(1);
        Some(Arc::clone(&self.wraps[0].as_ref()?.lines))
    }

    fn remember(
        &mut self,
        wrap: Wrap,
        tabs: &[text::TabStop],
        lines: &Arc<Vec<Line>>,
        budget: usize,
    ) {
        let cost = lines.capacity() * size_of::<Line>()
            + lines
                .iter()
                .map(|l| {
                    l.glyphs.capacity() * size_of::<Glyph>()
                        + l.carets.capacity() * size_of::<Caret>()
                })
                .sum::<usize>()
            + std::mem::size_of_val(tabs);
        // A large output can be returned to the caller without evicting every
        // usable wrap variant or dropping an otherwise cacheable shape.
        if self.base_cost > budget || cost > budget - self.base_cost {
            return;
        }
        while self.cost > budget - cost || self.wraps.last().unwrap().is_some() {
            let last = self
                .wraps
                .iter()
                .rposition(Option::is_some)
                .expect("variant to evict");
            self.cost -= self.wraps[last].take().unwrap().cost;
        }
        self.wraps.rotate_right(1);
        self.wraps[0] = Some(Wrapped {
            wrap,
            tabs: tabs.into(),
            lines: Arc::clone(lines),
            cost,
        });
        self.cost += cost;
    }
}

type ParagraphGeometry = Vec<Arc<Vec<Line>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct SizeSpan {
    pub end: u32,
    pub size: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct FaceSpan {
    end: u32,
    slot: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct FacePlan<'a> {
    // Also the metrics authority for an empty row.
    default: u8,
    // Empty for a uniform paragraph; otherwise covers all source scalars.
    spans: &'a [FaceSpan],
}

impl FacePlan<'_> {
    fn coalesced(self, text: &str) -> Result<Vec<FaceSpan>, String> {
        if self.spans.is_empty() {
            return Ok(Vec::new());
        }
        let scalar_count = text.chars().count();
        let mut result: Vec<FaceSpan> = Vec::new();
        let mut previous = 0;
        for &span in self.spans {
            if span.end <= previous || span.end as usize > scalar_count {
                return Err(format!(
                    "invalid font face span end at scalar offset {}",
                    span.end
                ));
            }
            if let Some(last) = result.last_mut().filter(|last| last.slot == span.slot) {
                last.end = span.end;
            } else {
                result.push(span);
            }
            previous = span.end;
        }
        if previous as usize != scalar_count {
            return Err("font face spans do not cover all text scalars".into());
        }
        if result.len() == 1 && result[0].slot == self.default {
            return Ok(Vec::new());
        }
        Ok(result)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ParagraphSize {
    pub default: i32,
    pub spans: Vec<SizeSpan>,
    pub language: Option<LatinLanguage>,
}

impl ParagraphSize {
    const fn uniform(default: i32) -> Self {
        Self {
            default,
            spans: Vec::new(),
            language: None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SectionPages {
    pub end: usize,
    pub spec: PageSpec,
    pub start: SectionStart,
    pub columns: Option<EqualColumns>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct EqualColumns {
    pub gap: i32,
    pub separator: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SectionStart {
    Next,
    Odd,
    Even,
}

impl SectionPages {
    fn next(end: usize, spec: PageSpec) -> Self {
        Self {
            end,
            spec,
            start: SectionStart::Next,
            columns: None,
        }
    }
}

struct DirectFonts {
    primary_name: String,
    alternate_name: String,
    alternate_font: Arc<[u8]>,
    theme_verified: [bool; 2],
}

fn matches_theme_family(bytes: &[u8], expected: &str) -> bool {
    use rustybuzz::ttf_parser::{Face, PlatformId, Weight, Width, name_id};

    let Ok(face) = Face::parse(bytes, 0) else {
        return false;
    };
    if expected.len() > 128
        || face.tables().os2.is_none()
        || !face.is_regular()
        || face.is_bold()
        || face.is_italic()
        || face.weight() != Weight::Normal
        || face.width() != Width::Normal
        || face.is_variable()
    {
        return false;
    }
    let Some(cmap) = face.tables().cmap else {
        return false;
    };
    // Rustybuzz prefers a Windows Symbol cmap if one exists. Its ASCII
    // code-point remapping is not a verified Latin theme-font route.
    if cmap
        .subtables
        .into_iter()
        .any(|table| table.platform_id == PlatformId::Windows && table.encoding_id == 0)
        || !cmap.subtables.into_iter().any(|table| table.is_unicode())
    {
        return false;
    }
    let mut family = false;
    for record in face.names() {
        let unicode = record.platform_id == PlatformId::Unicode
            || (record.platform_id == PlatformId::Windows && matches!(record.encoding_id, 1 | 10));
        if matches!(
            record.name_id,
            name_id::FAMILY | name_id::TYPOGRAPHIC_FAMILY | name_id::WWS_FAMILY
        ) && unicode
        {
            // Compare without allocating or accepting aliases, case folding,
            // malformed UTF-16, or a conflicting typographic family.
            let (units, trailing) = record.name.as_chunks::<2>();
            if !trailing.is_empty()
                || !units
                    .iter()
                    .copied()
                    .map(u16::from_be_bytes)
                    .eq(expected.encode_utf16())
            {
                return false;
            }
            family |= record.name_id == name_id::FAMILY;
        }
    }
    family
}

/// Font faces and default size are immutable session inputs. Paragraph text,
/// resolved sizes, face plan and explicit language identify cached shapes.
pub struct LayoutSession {
    owner: Arc<()>,
    font: Arc<[u8]>,
    direct_fonts: Option<DirectFonts>,
    weight_pair_bold: Option<Arc<[u8]>>,
    numbering_oblique: Option<Arc<[u8]>>,
    size: i32,
    entries: LruCache<u64, Entry>,
    cache_hash: RandomState,
    used: usize,
    budget: usize,
    pages: pages::PageCache,
    physical: physical::PhysicalCache,
}

impl LayoutSession {
    pub fn new(font: Vec<u8>, font_size: i32) -> Result<Self, String> {
        Self::with_cache_budget(font, font_size, 16 << 20)
    }

    /// Open a 12 pt session for the exact pinned DejaVu Sans Book/Bold subsets
    /// (slot 0 and slot 1). The supplied bytes are verified in that order.
    pub fn with_weight_pair(book: Vec<u8>, bold: Vec<u8>) -> Result<Self, String> {
        use sha2::{Digest, Sha256};
        const BOOK: &str = "ac6e1cd9abc68c06cd7a56ea128d79b55fc0af4bc0be247b9f3737bf01ee11e4";
        const BOLD: &str = "a8af352a6475348ef855f1b1bbb58c3aee4a12cf5137af6d238c5af4a1f1975a";
        if book.len() != 52_736
            || bold.len() != 46_716
            || format!("{:x}", Sha256::digest(&book)) != BOOK
            || format!("{:x}", Sha256::digest(&bold)) != BOLD
        {
            return Err("expected the pinned DejaVu Sans Book/Bold pair in that order".into());
        }
        let mut session = Self::new(book, 12 * 64)?;
        session.weight_pair_bold = Some(bold.into());
        session.verify_equal_face_metrics()?;
        Ok(session)
    }

    /// Use the pinned Book/Oblique pair at 12 pt for generated numbering.
    /// Slot 1 is only selected by a qualified italic list label.
    pub fn with_numbering_oblique(book: Vec<u8>, oblique: Vec<u8>) -> Result<Self, String> {
        use sha2::{Digest, Sha256};
        const BOOK: &str = "ac6e1cd9abc68c06cd7a56ea128d79b55fc0af4bc0be247b9f3737bf01ee11e4";
        const OBLIQUE: &str = "ff1046f09ad200d2713f8b8e9309efaff8c3f08e4b5cba31fff012dc9a16945e";
        if book.len() != 52_736
            || oblique.len() != 53_532
            || format!("{:x}", Sha256::digest(&book)) != BOOK
            || format!("{:x}", Sha256::digest(&oblique)) != OBLIQUE
        {
            return Err("expected the pinned DejaVu Sans Book/Oblique pair in that order".into());
        }
        let mut session = Self::new(book, 12 * 64)?;
        session.numbering_oblique = Some(oblique.into());
        session.verify_equal_face_metrics()?;
        Ok(session)
    }

    /// Create a session with two named, caller-supplied faces at index zero.
    /// The primary face is slot 0 and remains the default for legacy layout.
    pub fn with_direct_fonts(
        primary_name: String,
        primary_font: Vec<u8>,
        alternate_name: String,
        alternate_font: Vec<u8>,
        font_size: i32,
    ) -> Result<Self, String> {
        if primary_name.is_empty() || alternate_name.is_empty() || primary_name == alternate_name {
            return Err("expected distinct nonempty direct font names".into());
        }
        let mut session = Self::new(primary_font, font_size)?;
        if rustybuzz::Face::from_slice(&alternate_font, 0).is_none() {
            return Err("expected a valid alternate font face at index 0".into());
        }
        session.direct_fonts = Some(DirectFonts {
            theme_verified: [
                matches_theme_family(&session.font, &primary_name),
                matches_theme_family(&alternate_font, &alternate_name),
            ],
            primary_name,
            alternate_name,
            alternate_font: alternate_font.into(),
        });
        Ok(session)
    }

    pub(crate) fn direct_font_names(&self) -> Option<(&str, &str)> {
        let direct = self.direct_fonts.as_ref()?;
        Some((&direct.primary_name, &direct.alternate_name))
    }

    pub(crate) fn theme_verified_slots(&self) -> [bool; 2] {
        self.direct_fonts
            .as_ref()
            .map_or([false; 2], |direct| direct.theme_verified)
    }

    fn font_for_slot(&self, slot: u8) -> Option<&[u8]> {
        match slot {
            0 => Some(&self.font),
            1 => self.alternate_font().map(AsRef::as_ref),
            _ => None,
        }
    }

    fn alternate_font(&self) -> Option<&Arc<[u8]>> {
        self.weight_pair_bold
            .as_ref()
            .or(self.numbering_oblique.as_ref())
            .or_else(|| {
                self.direct_fonts
                    .as_ref()
                    .map(|direct| &direct.alternate_font)
            })
    }

    /// Immutable face bytes at index zero, in glyph face-slot order.
    /// Returns `None` if `snapshot` was produced by a different session.
    /// The `Arc` allocation identifies each face for the lifetime of a cache.
    pub fn physical_font_resources(
        &self,
        snapshot: &PhysicalSnapshot,
    ) -> Option<[Option<Arc<[u8]>>; 2]> {
        Arc::ptr_eq(&self.owner, &snapshot.session_owner)
            .then(|| [Some(Arc::clone(&self.font)), self.alternate_font().cloned()])
    }

    /// Inspect cache occupancy on demand, without changing recency.
    pub fn cache_stats(&self) -> CacheStats {
        CacheStats {
            paragraphs: self.entries.len(),
            wrap_variants: self
                .entries
                .iter()
                .map(|(_, e)| e.wraps.iter().flatten().count())
                .sum(),
            estimated_bytes: self.used,
            budget_bytes: self.budget,
        }
    }

    /// Discard reusable paragraph geometry and pagination checkpoints under
    /// host memory pressure. Existing snapshots and their positions stay valid.
    pub fn clear_caches(&mut self) {
        self.entries = LruCache::unbounded();
        self.used = 0;
        self.pages = Default::default();
        self.physical = Default::default();
    }

    /// Approximate byte budget for paragraph shaping and wrapping. Page
    /// composition separately retains the previous document's checkpoint data.
    pub fn with_cache_budget(font: Vec<u8>, size: i32, budget: usize) -> Result<Self, String> {
        if size <= 0 || rustybuzz::Face::from_slice(&font, 0).is_none() {
            return Err("expected a valid font face and positive size".into());
        }
        Ok(Self {
            owner: Arc::new(()),
            font: font.into(),
            direct_fonts: None,
            weight_pair_bold: None,
            numbering_oblique: None,
            size,
            // Grow on demand. Enforce both limits at insertion, without
            // allocating a full hash table for a one-paragraph session.
            entries: LruCache::unbounded(),
            cache_hash: RandomState::new(),
            budget,
            used: 0,
            pages: Default::default(),
            physical: Default::default(),
        })
    }

    pub fn layout(
        &mut self,
        paragraphs: &[String],
        width: i32,
        lines_per_page: usize,
    ) -> Result<LayoutSnapshot, String> {
        if width <= 0 || lines_per_page == 0 {
            return Err("expected positive width and lines per page".into());
        }
        let (geometry, mut reuse) = self.paragraph_geometry(paragraphs, width)?;
        let (pages, hits) = self.pages.paginate(&geometry, lines_per_page)?;
        reuse.page_hits = hits;
        Ok(LayoutSnapshot {
            paragraphs: geometry,
            pages,
            reuse,
        })
    }

    fn paragraph_geometry(
        &mut self,
        paragraphs: &[String],
        width: i32,
    ) -> Result<(ParagraphGeometry, Reuse), String> {
        self.paragraph_geometry_for(paragraphs, |_| {
            Ok(Widths {
                first: width,
                rest: width,
            })
        })
    }

    fn paragraph_geometry_for(
        &mut self,
        paragraphs: &[String],
        width_for: impl Fn(usize) -> Result<Widths, String>,
    ) -> Result<(ParagraphGeometry, Reuse), String> {
        self.paragraph_geometry_sized(paragraphs, width_for, &[])
    }

    fn paragraph_geometry_sized(
        &mut self,
        paragraphs: &[String],
        width_for: impl Fn(usize) -> Result<Widths, String>,
        sizes: &[ParagraphSize],
    ) -> Result<(ParagraphGeometry, Reuse), String> {
        self.paragraph_geometry_filtered(
            paragraphs,
            |index| {
                Ok(Wrap {
                    widths: width_for(index)?,
                    justify: false,
                })
            },
            sizes,
            &[],
            &[],
            |_| ParagraphInput::Text,
        )
    }

    fn paragraph_geometry_filtered<'a>(
        &mut self,
        paragraphs: &[String],
        wrap_for: impl Fn(usize) -> Result<Wrap, String>,
        sizes: &[ParagraphSize],
        tab_stops: &[Vec<text::TabStop>],
        face_plans: &[FacePlan<'_>],
        input: impl Fn(usize) -> ParagraphInput<'a>,
    ) -> Result<(ParagraphGeometry, Reuse), String> {
        if !sizes.is_empty() && sizes.len() != paragraphs.len() {
            return Err("expected one size profile per paragraph".into());
        }
        let mut reuse = Reuse::default();
        let mut geometry = Vec::with_capacity(paragraphs.len());
        for (index, paragraph) in paragraphs.iter().enumerate() {
            match input(index) {
                ParagraphInput::NonText => {
                    geometry.push(Arc::new(Vec::new()));
                    continue;
                }
                ParagraphInput::PriorWrap(lines) => {
                    reuse.line_hits += 1;
                    geometry.push(Arc::clone(lines));
                    continue;
                }
                ParagraphInput::Text => {}
            }
            let text = paragraph.as_str();
            let tabs = tab_stops.get(index).map_or(&[][..], Vec::as_slice);
            if tabs.is_empty() && text.contains('\t') {
                return Err(format!(
                    "paragraph {index}: unsupported text character U+0009 without direct tab stops"
                ));
            }
            let wrap = wrap_for(index)?;
            if wrap.justify && !tabs.is_empty() {
                return Err(format!(
                    "paragraph {index}: justification with tabs is unsupported"
                ));
            }
            let (default_size, spans, language) =
                sizes.get(index).map_or((self.size, &[][..], None), |size| {
                    (size.default, size.spans.as_slice(), size.language)
                });
            let faces = face_plans.get(index).copied().unwrap_or_default();
            let coalesced = faces
                .coalesced(text)
                .map_err(|e| format!("paragraph {index}: {e}"))?;
            let faces = FacePlan {
                spans: &coalesced,
                ..faces
            };
            let key = self
                .cache_hash
                .hash_one((text, default_size, spans, faces, language));
            if let Some(lines) = self
                .entries
                .get_mut(&key)
                .filter(|e| e.matches(text, default_size, spans, faces, language))
                .and_then(|e| e.lines(wrap, tabs))
            {
                reuse.shaped_hits += 1;
                reuse.line_hits += 1;
                geometry.push(lines);
                continue;
            }
            let cached = self.entries.pop(&key);
            if let Some(entry) = &cached {
                self.used -= entry.cost;
            }
            // A hash collision may evict an unrelated entry, never reuse it.
            let mut entry =
                match cached.filter(|e| e.matches(text, default_size, spans, faces, language)) {
                    Some(entry) => {
                        reuse.shaped_hits += 1;
                        entry
                    }
                    None => {
                        let fonts = self
                            .shape_fonts(faces)
                            .map_err(|e| format!("paragraph {index}: {e}"))?;
                        let shaped = text::shape_with_faces(
                            text,
                            fonts,
                            default_size,
                            spans,
                            !tabs.is_empty(),
                            language,
                        )
                        .map_err(|e| format!("paragraph {index}: {e}"))?;
                        let cost = size_of::<Entry>()
                            + text.len()
                            + std::mem::size_of_val(spans)
                            + coalesced.capacity() * size_of::<FaceSpan>()
                            + shaped.heap_bytes();
                        Entry {
                            text: Arc::from(text),
                            face_slot: faces.default,
                            face_spans: coalesced,
                            language,
                            default_size,
                            sizes: spans.to_vec(),
                            shaped,
                            wraps: std::array::from_fn(|_| None),
                            base_cost: cost,
                            cost,
                        }
                    }
                };
            let wrapped = if wrap.justify {
                text::wrap_justified(&entry.shaped, wrap.widths)
            } else if tabs.is_empty() {
                text::wrap_widths(&entry.shaped, wrap.widths)
            } else {
                text::wrap_with_tabs(&entry.shaped, wrap.widths, tabs)
            };
            let wrapped = wrapped.map(Arc::new);
            if let Ok(lines) = &wrapped {
                entry.remember(wrap, tabs, lines, self.budget);
            }
            if entry.cost <= self.budget {
                while self.used > self.budget - entry.cost || self.entries.len() >= 8192 {
                    self.used -= self.entries.pop_lru().unwrap().1.cost;
                }
                self.used += entry.cost;
                self.entries.put(key, entry);
            }
            geometry.push(wrapped.map_err(|e| format!("paragraph {index}: {e}"))?);
        }
        Ok((geometry, reuse))
    }
}

#[cfg(test)]
mod cache_tests {
    use super::*;

    #[test]
    fn direct_font_catalog_requires_distinct_names_and_valid_index_zero_faces() {
        let font = include_bytes!("../tests/fonts/DejaVuSans-subset.ttf").as_slice();
        let make =
            |primary: &str, primary_font: &[u8], alternate: &str, alternate_font: &[u8], size| {
                LayoutSession::with_direct_fonts(
                    primary.into(),
                    primary_font.to_vec(),
                    alternate.into(),
                    alternate_font.to_vec(),
                    size,
                )
            };
        for (primary, alternate) in [("", "B"), ("A", ""), ("A", "A")] {
            assert!(make(primary, font, alternate, font, 768).is_err());
        }
        for (primary, alternate, size) in
            [(font, &[][..], 768), (&[][..], font, 768), (font, font, 0)]
        {
            assert!(make("A", primary, "B", alternate, size).is_err());
        }
        let direct = make("A", font, "a", font, 768).unwrap();
        assert_eq!(direct.direct_font_names(), Some(("A", "a")));
        let legacy = LayoutSession::new(font.to_vec(), 768).unwrap();
        assert_eq!(legacy.direct_font_names(), None);
    }

    #[test]
    fn clear_releases_charged_geometry_but_preserves_prior_hittable_snapshots() {
        let mut s = LayoutSession::new(
            include_bytes!("../tests/fonts/DejaVuSans-subset.ttf").to_vec(),
            768,
        )
        .unwrap();
        let paras = vec!["alpha".to_string(), "beta".to_string()];
        let before = s.layout(&paras, 5_000, 2).unwrap();
        s.layout(&paras, 7_000, 2).unwrap();
        let stats = s.cache_stats();
        assert_eq!((stats.paragraphs, stats.wrap_variants), (2, 4));
        assert!(stats.estimated_bytes > 0 && stats.estimated_bytes <= stats.budget_bytes);
        s.clear_caches();
        assert_eq!(
            s.cache_stats(),
            CacheStats {
                paragraphs: 0,
                wrap_variants: 0,
                estimated_bytes: 0,
                budget_bytes: stats.budget_bytes
            }
        );
        let cold = s.layout(&paras, 5_000, 2).unwrap();
        assert_eq!(cold.reuse, Reuse::default());
        assert_eq!(cold.paragraphs, before.paragraphs);
        assert_eq!(before.hit_row(0, 1, 0), Some((1, 0)));
    }

    #[test]
    fn distinct_first_line_widths_share_shape_and_retain_recent_wraps() {
        let mut s = LayoutSession::new(
            include_bytes!("../tests/fonts/DejaVuSans-subset.ttf").to_vec(),
            768,
        )
        .unwrap();
        let text = vec!["aa aa aa".to_owned(); 2];
        let widths = |i| {
            Ok(Widths {
                first: if i == 0 { 600 } else { 2400 },
                rest: 3000,
            })
        };
        let (first, stats) = s.paragraph_geometry_for(&text, widths).unwrap();
        assert_eq!((stats.shaped_hits, stats.line_hits), (1, 0));
        assert_ne!(first[0][0].end, first[1][0].end);
        let (second, stats) = s.paragraph_geometry_for(&text, widths).unwrap();
        assert_eq!((stats.shaped_hits, stats.line_hits), (2, 2));
        assert!(Arc::ptr_eq(&first[0], &second[0]) && Arc::ptr_eq(&first[1], &second[1]));
        // Insert three further profiles; recently hit second profile survives
        // the fourth slot's LRU eviction, the original first profile does not.
        for rest in [3100, 3200, 3300] {
            s.paragraph_geometry_for(&text[..1], |_| Ok(Widths { first: 600, rest }))
                .unwrap();
        }
        let (_, hit) = s.paragraph_geometry_for(&text[..1], |_| widths(1)).unwrap();
        assert_eq!(hit.line_hits, 1);
        let (_, miss) = s.paragraph_geometry_for(&text[..1], |_| widths(0)).unwrap();
        assert_eq!((miss.shaped_hits, miss.line_hits), (1, 0));
    }

    #[test]
    fn nearest_caret_uses_first_coincident_stop_at_an_exact_hit_or_tie() {
        let line = Line {
            font_size: 768,
            start: 0,
            end: 3,
            width: 10,
            glyphs: vec![],
            carets: [0, 4, 4, 10]
                .into_iter()
                .enumerate()
                .map(|(i, x)| Caret {
                    offset: i as u32,
                    x,
                })
                .collect(),
        };
        let snapshot = LayoutSnapshot {
            paragraphs: vec![Arc::new(vec![line])],
            pages: vec![Page {
                lines: vec![PlacedLine {
                    paragraph: 0,
                    line: 0,
                }]
                .into(),
            }],
            reuse: Reuse::default(),
        };
        for (x, expected) in [(2, 0), (4, 1), (5, 1), (7, 1), (8, 3)] {
            assert_eq!(snapshot.hit_row(0, 0, x), Some((0, expected)));
        }
    }

    #[test]
    fn byte_pressure_evicts_least_recent_paragraph_and_keeps_old_hits_valid() {
        let font = include_bytes!("../tests/fonts/DejaVuSans-subset.ttf");
        let make = || LayoutSession::new(font.to_vec(), 12 * 64).unwrap();
        let input = |text: &str| vec![text.to_owned()];
        let costs = ["aaa", "bbb", "ccc"].map(|s| {
            let mut probe = make();
            probe.layout(&input(s), 10_000, 1).unwrap();
            probe.cache_stats().estimated_bytes
        });
        let budget = costs.iter().sum::<usize>() - costs.iter().min().unwrap();
        let mut session = LayoutSession::with_cache_budget(font.to_vec(), 12 * 64, budget).unwrap();
        let first = session.layout(&input("aaa"), 10_000, 1).unwrap();
        session.layout(&input("bbb"), 10_000, 1).unwrap();
        assert_eq!(
            session
                .layout(&input("aaa"), 10_000, 1)
                .unwrap()
                .reuse
                .line_hits,
            1
        );
        session.layout(&input("ccc"), 10_000, 1).unwrap();
        let reused = session.layout(&input("aaa"), 10_000, 1).unwrap();
        assert_eq!(reused.reuse.line_hits, 1);
        assert!(Arc::ptr_eq(&first.paragraphs[0], &reused.paragraphs[0]));
        assert_eq!(
            session
                .layout(&input("bbb"), 10_000, 1)
                .unwrap()
                .reuse
                .shaped_hits,
            0
        );
        assert_eq!(
            first.hit_row(0, 0, first.paragraphs[0][0].width),
            Some((0, 3))
        );
    }
}
