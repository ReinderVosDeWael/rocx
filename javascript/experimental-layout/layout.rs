use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

use js_sys::{Array, Int32Array, JsString, Reflect, Uint8Array, Uint32Array};
use rocx::editor::ImportedDocument;
use rocx_layout::{
    Affinity, CaretMove, GlyphColorSpan, LayoutSession, LayoutSnapshot, ListLabel, OpenedPages,
    PageSpec, PhysicalSnapshot, Row, SectionedPages, StoryKind, TextPoint, VisualPosition,
    WorkingPages,
};
use serde::Serialize;
use wasm_bindgen::prelude::*;

const LINE_STRIDE: usize = 9;
const GLYPH_STRIDE: usize = 5;
const CARET_STRIDE: usize = 2;
const ROW_STRIDE: usize = 6;
static LAST_PHYSICAL_SNAPSHOT_ID: AtomicU32 = AtomicU32::new(0);

fn next_physical_snapshot_id() -> Result<u32, JsError> {
    let mut previous = LAST_PHYSICAL_SNAPSHOT_ID.load(Ordering::Relaxed);
    loop {
        let next = previous.checked_add(1).ok_or_else(|| {
            JsError::new("physical snapshot IDs exhausted; reload the Wasm module")
        })?;
        match LAST_PHYSICAL_SNAPSHOT_ID.compare_exchange_weak(
            previous,
            next,
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            Ok(_) => return Ok(next),
            Err(observed) => previous = observed,
        }
    }
}

#[wasm_bindgen(typescript_custom_section)]
const TYPES: &str = include_str!("page.d.ts");

/// Extract the supported plain, single-section input from DOCX bytes.
#[wasm_bindgen(js_name = plainSection, unchecked_return_type = "ExperimentalLayoutSection")]
pub fn plain_section(bytes: &[u8]) -> Result<JsValue, JsError> {
    let doc = ImportedDocument::open(bytes).map_err(|e| JsError::new(&e.to_string()))?;
    let (paragraphs, spec) = rocx_layout::plain_section(&doc).map_err(js_error)?;
    to_js(&Section {
        paragraphs,
        spec: spec.into(),
    })
}

/// Layout session for caller-supplied fonts and a default size (in 1/64 pt).
#[wasm_bindgen]
pub struct ExperimentalLayoutSession {
    session: LayoutSession,
    revision: u32,
    painter: rocx_render::PagePainter,
}

#[wasm_bindgen]
impl ExperimentalLayoutSession {
    #[wasm_bindgen(constructor)]
    pub fn new(
        font: Vec<u8>,
        #[wasm_bindgen(unchecked_param_type = "number")] font_size: JsValue,
    ) -> Result<ExperimentalLayoutSession, JsError> {
        let size = integer(&font_size, "fontSize", 1, i32::MAX.into())? as i32;
        let session = LayoutSession::new(font, size).map_err(js_error)?;
        Ok(Self {
            session,
            revision: 0,
            painter: Default::default(),
        })
    }

    #[wasm_bindgen(js_name = withCacheBudget)]
    pub fn with_cache_budget(
        font: Vec<u8>,
        #[wasm_bindgen(unchecked_param_type = "number")] font_size: JsValue,
        #[wasm_bindgen(unchecked_param_type = "number")] budget: JsValue,
    ) -> Result<ExperimentalLayoutSession, JsError> {
        let size = integer(&font_size, "fontSize", 1, i32::MAX.into())? as i32;
        let budget = integer(&budget, "budget", 0, u32::MAX.into())? as usize;
        Ok(Self {
            session: LayoutSession::with_cache_budget(font, size, budget).map_err(js_error)?,
            revision: 0,
            painter: Default::default(),
        })
    }

    /// Create a session with named primary (slot 0) and alternate (slot 1) faces.
    #[wasm_bindgen(js_name = withDirectFonts)]
    pub fn with_direct_fonts(
        primary_name: String,
        primary_font: Vec<u8>,
        alternate_name: String,
        alternate_font: Vec<u8>,
        #[wasm_bindgen(unchecked_param_type = "number")] font_size: JsValue,
    ) -> Result<ExperimentalLayoutSession, JsError> {
        let size = integer(&font_size, "fontSize", 1, i32::MAX.into())? as i32;
        let session = LayoutSession::with_direct_fonts(
            primary_name,
            primary_font,
            alternate_name,
            alternate_font,
            size,
        )
        .map_err(js_error)?;
        Ok(Self {
            session,
            revision: 0,
            painter: Default::default(),
        })
    }

    /// Create a 12 pt session from the exact pinned Book/Bold subsets.
    #[wasm_bindgen(js_name = withWeightPair)]
    pub fn with_weight_pair(book: Vec<u8>, bold: Vec<u8>) -> Result<Self, JsError> {
        Ok(Self {
            session: LayoutSession::with_weight_pair(book, bold).map_err(js_error)?,
            revision: 0,
            painter: Default::default(),
        })
    }

    /// Create a 12 pt session with a pinned Oblique face for numbering labels.
    #[wasm_bindgen(js_name = withNumberingOblique)]
    pub fn with_numbering_oblique(book: Vec<u8>, oblique: Vec<u8>) -> Result<Self, JsError> {
        Ok(Self {
            session: LayoutSession::with_numbering_oblique(book, oblique).map_err(js_error)?,
            revision: 0,
            painter: Default::default(),
        })
    }

    /// Paint an existing body-only physical page without shaping or reflow.
    #[wasm_bindgen(js_name = paintPageSvg)]
    pub fn paint_page_svg(
        &mut self,
        snapshot: &ExperimentalPhysicalLayoutSnapshot,
        #[wasm_bindgen(unchecked_param_type = "number")] page: JsValue,
    ) -> Result<String, JsValue> {
        let page = integer(&page, "page", 0, u32::MAX.into())? as usize;
        self.painter
            .paint_page_svg(&self.session, &snapshot.snapshot, page)
            .map_err(|error| {
                let js = js_sys::Error::new(&error.to_string());
                js.set_name(error.code());
                JsValue::from(js)
            })
    }

    #[wasm_bindgen(getter,js_name=cacheStats,unchecked_return_type="ExperimentalLayoutCacheStats")]
    pub fn cache_stats(&self) -> Result<JsValue, JsError> {
        let s = self.session.cache_stats();
        to_js(&CacheStats {
            paragraphs: s.paragraphs,
            wrap_variants: s.wrap_variants,
            estimated_bytes: s.estimated_bytes,
            budget_bytes: s.budget_bytes,
        })
    }

    #[wasm_bindgen(js_name=clearCaches)]
    pub fn clear_caches(&mut self) {
        self.session.clear_caches();
        self.painter.clear_cache();
    }

    /// Lay out plain paragraphs, retaining the resulting geometry in Wasm.
    #[wasm_bindgen]
    pub fn layout(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "readonly string[]")] paragraphs: JsValue,
        #[wasm_bindgen(unchecked_param_type = "number")] width: JsValue,
        #[wasm_bindgen(unchecked_param_type = "number")] lines_per_page: JsValue,
    ) -> Result<ExperimentalLayoutSnapshot, JsError> {
        let width = integer(&width, "width", 1, i32::MAX.into())? as i32;
        let lines = integer(&lines_per_page, "linesPerPage", 1, u32::MAX.into())? as usize;
        let paragraphs = read_paragraphs(paragraphs)?;
        let revision = self.next_revision()?;
        let snapshot = self
            .session
            .layout(&paragraphs, width, lines)
            .map_err(js_error)?;
        self.revision = revision;
        Ok(ExperimentalLayoutSnapshot { snapshot, revision })
    }

    /// Lay out plain paragraphs using physical page dimensions and font metrics.
    #[wasm_bindgen(js_name = layoutPages)]
    pub fn layout_pages(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "readonly string[]")] paragraphs: JsValue,
        #[wasm_bindgen(unchecked_param_type = "ExperimentalLayoutPageSpec")] spec: JsValue,
    ) -> Result<ExperimentalPhysicalLayoutSnapshot, JsError> {
        let spec = read_page_spec(&spec)?;
        let paragraphs = read_paragraphs(paragraphs)?;
        let revision = self.next_revision()?;
        let snapshot = self
            .session
            .layout_pages(&paragraphs, spec)
            .map_err(js_error)?;
        let snapshot_id = next_physical_snapshot_id()?;
        self.revision = revision;
        Ok(ExperimentalPhysicalLayoutSnapshot {
            snapshot: Arc::new(snapshot),
            revision,
            snapshot_id,
        })
    }

    /// Open a DOCX and bind its immutable geometry and edit previews to one revision.
    #[wasm_bindgen(js_name = openPages)]
    pub fn open_pages(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Uint8Array")] bytes: JsValue,
    ) -> Result<ExperimentalOpenedPages, JsError> {
        self.open_pages_with(bytes, LayoutSession::open_pages)
    }

    /// Bind geometry and edit previews with resolved font sizes and explicit
    /// direct automatic line spacing of at least one single line.
    #[wasm_bindgen(js_name = openSizedPages)]
    pub fn open_sized_pages(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Uint8Array")] bytes: JsValue,
    ) -> Result<ExperimentalOpenedPages, JsError> {
        self.open_pages_with(bytes, LayoutSession::open_sized_pages)
    }

    /// Open a DOCX in the direct-font profile using the session's named faces.
    #[wasm_bindgen(js_name = openDirectFontPages)]
    pub fn open_direct_font_pages(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Uint8Array")] docx: JsValue,
    ) -> Result<ExperimentalOpenedPages, JsError> {
        self.open_pages_with(docx, LayoutSession::open_direct_font_pages)
    }

    /// Open a DOCX with resolved font sizes and NextPage sections.
    /// Eligible body rows support direct left, center, and right tab stops
    /// without leaders, fallback stops, or soft wrapping.
    #[wasm_bindgen(js_name = openSizedSectionPages)]
    pub fn open_sized_section_pages(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Uint8Array")] bytes: JsValue,
    ) -> Result<ExperimentalSectionedPages, JsError> {
        self.open_section_pages_with(bytes, LayoutSession::open_sized_section_pages)
    }

    /// Open ordinary body paragraphs across NextPage sections with the session's named faces.
    /// Guarded inherited spacing applies only to the body.
    /// Read-only header/footer variants must resolve to the primary face.
    /// The guarded inherited language tuple applies English shaping to printable ASCII.
    /// The inherited minor-Latin theme tuple requires exact supplied face metadata.
    #[wasm_bindgen(js_name = openDirectFontSectionPages)]
    pub fn open_direct_font_section_pages(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Uint8Array")] bytes: JsValue,
    ) -> Result<ExperimentalSectionedPages, JsError> {
        self.open_section_pages_with(bytes, LayoutSession::open_direct_font_section_pages)
    }

    /// Display stored inline control text without enabling control edits.
    #[wasm_bindgen(js_name = openWeightPairSectionPages)]
    pub fn open_weight_pair_section_pages(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Uint8Array")] bytes: JsValue,
    ) -> Result<ExperimentalSectionedPages, JsError> {
        self.open_section_pages_with(bytes, LayoutSession::open_weight_pair_section_pages)
    }

    /// Display a direct bold format revision using the current weight.
    #[wasm_bindgen(js_name = openWeightPairFormatRevisionPages)]
    pub fn open_weight_pair_format_revision_pages(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Uint8Array")] bytes: JsValue,
    ) -> Result<ExperimentalSectionedPages, JsError> {
        self.open_section_pages_with(bytes, LayoutSession::open_weight_pair_format_revision_pages)
    }

    /// Display regular and bold text in one guarded read-only fixed-grid table.
    #[wasm_bindgen(js_name = openWeightPairTablePages)]
    pub fn open_weight_pair_table_pages(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Uint8Array")] bytes: JsValue,
    ) -> Result<ExperimentalSectionedPages, JsError> {
        self.open_section_pages_with(bytes, LayoutSession::open_weight_pair_table_pages)
    }

    /// Open a working-text draft for one zero-based editable paragraph.
    #[wasm_bindgen(js_name = openWorkingPages)]
    pub fn open_working_pages(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Uint8Array")] bytes: JsValue,
        #[wasm_bindgen(unchecked_param_type = "number")] paragraph: JsValue,
    ) -> Result<ExperimentalWorkingPages, JsError> {
        self.open_working_pages_with(bytes, paragraph, LayoutSession::open_working_pages)
    }

    /// Open a working-text draft in the resolved font-size profile.
    #[wasm_bindgen(js_name = openSizedWorkingPages)]
    pub fn open_sized_working_pages(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "Uint8Array")] bytes: JsValue,
        #[wasm_bindgen(unchecked_param_type = "number")] paragraph: JsValue,
    ) -> Result<ExperimentalWorkingPages, JsError> {
        self.open_working_pages_with(bytes, paragraph, LayoutSession::open_sized_working_pages)
    }
}

impl ExperimentalLayoutSession {
    fn open_section_pages_with(
        &mut self,
        bytes: JsValue,
        open: fn(&mut LayoutSession, &[u8]) -> Result<SectionedPages, String>,
    ) -> Result<ExperimentalSectionedPages, JsError> {
        let bytes = docx_bytes(bytes)?;
        let revision = self.next_revision()?;
        let opened = open(&mut self.session, &bytes.to_vec()).map_err(js_error)?;
        let snapshot_id = next_physical_snapshot_id()?;
        self.revision = revision;
        Ok(ExperimentalSectionedPages {
            opened,
            revision,
            snapshot_id,
        })
    }

    fn open_pages_with(
        &mut self,
        bytes: JsValue,
        open: fn(&mut LayoutSession, &[u8]) -> Result<OpenedPages, String>,
    ) -> Result<ExperimentalOpenedPages, JsError> {
        let bytes = docx_bytes(bytes)?;
        let revision = self.next_revision()?;
        let opened = open(&mut self.session, &bytes.to_vec()).map_err(js_error)?;
        let snapshot_id = next_physical_snapshot_id()?;
        self.revision = revision;
        Ok(ExperimentalOpenedPages {
            opened,
            revision,
            snapshot_id,
        })
    }

    fn open_working_pages_with(
        &mut self,
        bytes: JsValue,
        paragraph: JsValue,
        open: fn(&mut LayoutSession, &[u8], usize) -> Result<WorkingPages, String>,
    ) -> Result<ExperimentalWorkingPages, JsError> {
        let bytes = docx_bytes(bytes)?;
        let paragraph = integer(&paragraph, "paragraph", 0, u32::MAX.into())? as usize;
        let revision = self.next_revision()?;
        let working = open(&mut self.session, &bytes.to_vec(), paragraph).map_err(js_error)?;
        let snapshot_id = next_physical_snapshot_id()?;
        self.revision = revision;
        Ok(ExperimentalWorkingPages {
            working,
            revision,
            snapshot_id,
        })
    }

    fn next_revision(&self) -> Result<u32, JsError> {
        self.revision
            .checked_add(1)
            .ok_or_else(|| JsError::new("layout revision exhausted; create a new session"))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CacheStats {
    paragraphs: usize,
    wrap_variants: usize,
    estimated_bytes: usize,
    budget_bytes: usize,
}

/// Immutable result. Call `free()` from JavaScript when no longer needed.
#[wasm_bindgen]
pub struct ExperimentalLayoutSnapshot {
    snapshot: LayoutSnapshot,
    revision: u32,
}

#[wasm_bindgen]
impl ExperimentalLayoutSnapshot {
    #[wasm_bindgen(getter)]
    pub fn revision(&self) -> u32 {
        self.revision
    }

    #[wasm_bindgen(getter, js_name = pageCount)]
    pub fn page_count(&self) -> usize {
        self.snapshot.pages.len()
    }

    #[wasm_bindgen(getter, unchecked_return_type = "ExperimentalLayoutReuse")]
    pub fn reuse(&self) -> Result<JsValue, JsError> {
        page_reuse(&self.snapshot)
    }

    /// Copy geometry for one zero-based page. Missing pages return undefined.
    #[wasm_bindgen(unchecked_return_type = "ExperimentalLayoutPage | undefined")]
    pub fn page(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<JsValue, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as u32;
        page_geometry(&self.snapshot, self.revision, index, None)
    }

    /// Find a scalar caret on a visual row; no hit returns undefined.
    #[wasm_bindgen(js_name = hitRow, unchecked_return_type = "ExperimentalLayoutHit | undefined")]
    pub fn hit_row(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] page: JsValue,
        #[wasm_bindgen(unchecked_param_type = "number")] row: JsValue,
        #[wasm_bindgen(unchecked_param_type = "number")] x: JsValue,
    ) -> Result<JsValue, JsError> {
        let page = integer(&page, "page", 0, u32::MAX.into())? as usize;
        let row = integer(&row, "row", 0, u32::MAX.into())? as usize;
        let x = coordinate(&x, "x")?;
        hit(self.revision, self.snapshot.hit_row(page, row, x))
    }
}

/// Immutable physical result. Call `free()` from JavaScript when no longer needed.
#[wasm_bindgen]
pub struct ExperimentalPhysicalLayoutSnapshot {
    snapshot: Arc<PhysicalSnapshot>,
    revision: u32,
    snapshot_id: u32,
}

#[wasm_bindgen]
impl ExperimentalPhysicalLayoutSnapshot {
    #[wasm_bindgen(getter)]
    pub fn revision(&self) -> u32 {
        self.revision
    }

    #[wasm_bindgen(getter, js_name = pageCount)]
    pub fn page_count(&self) -> usize {
        self.snapshot.layout.pages.len()
    }

    #[wasm_bindgen(getter, unchecked_return_type = "ExperimentalLayoutReuse")]
    pub fn reuse(&self) -> Result<JsValue, JsError> {
        page_reuse(&self.snapshot.layout)
    }

    /// Return the body paragraph's face slot, or undefined when it has no slot.
    #[wasm_bindgen(js_name = paragraphFontSlot, unchecked_return_type = "0 | 1 | undefined")]
    pub fn paragraph_font_slot(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] paragraph: JsValue,
    ) -> Result<Option<u8>, JsError> {
        let paragraph = integer(&paragraph, "paragraph", 0, u32::MAX.into())? as usize;
        Ok(self.snapshot.paragraph_font_slot(paragraph))
    }

    /// Copy geometry for one zero-based page. Missing pages return undefined.
    #[wasm_bindgen(unchecked_return_type = "ExperimentalPhysicalLayoutPage | undefined")]
    pub fn page(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<JsValue, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as u32;
        let rows = self
            .snapshot
            .rows
            .get(index as usize)
            .map(|rows| rows.as_slice());
        page_geometry(&self.snapshot.layout, self.revision, index, rows)
    }

    /// Copy read-only story geometry for one zero-based sheet, or return undefined.
    #[wasm_bindgen(js_name = pageStory, unchecked_return_type = "ExperimentalLayoutPageStory | undefined")]
    pub fn page_story(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
        #[wasm_bindgen(unchecked_param_type = "ExperimentalLayoutStoryKind")] kind: JsValue,
    ) -> Result<JsValue, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as u32;
        let kind = match kind.as_string().as_deref() {
            Some("header") => StoryKind::Header,
            Some("footer") => StoryKind::Footer,
            _ => return Err(JsError::new("kind must be 'header' or 'footer'")),
        };
        let Some(story) = self.snapshot.page_story(index as usize, kind) else {
            return Ok(JsValue::UNDEFINED);
        };
        let page = story
            .layout
            .pages
            .first()
            .ok_or_else(|| JsError::new("story geometry has no page"))?;
        to_js(&PageStory {
            part_name: &story.part_name,
            inherited: story.inherited,
            glyph_colors: &story.glyph_colors,
            links: &story.links,
            list_labels: &story.list_labels,
            geometry: encode_page(
                &story.layout,
                page,
                self.revision,
                index,
                Some(story.rows.as_slice()),
            ),
        })
    }

    /// Copy list labels for a zero-based sheet: [] if empty, undefined if missing.
    #[wasm_bindgen(js_name = pageListLabels, unchecked_return_type = "readonly ExperimentalLayoutListLabel[] | undefined")]
    pub fn page_list_labels(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<JsValue, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as usize;
        let Some(labels) = self.snapshot.page_list_labels(index) else {
            return Ok(JsValue::UNDEFINED);
        };
        let labels: Vec<_> = labels.iter().map(PageListLabel::from).collect();
        to_js(&labels)
    }

    /// Copy gutter line numbers: [] if unpainted, undefined if missing.
    #[wasm_bindgen(js_name = pageLineNumbers, unchecked_return_type = "readonly ExperimentalLayoutLineNumberLabel[] | undefined")]
    pub fn page_line_numbers(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<JsValue, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as usize;
        match self.snapshot.page_line_numbers(index) {
            Some(labels) => to_js(&labels),
            None => Ok(JsValue::UNDEFINED),
        }
    }

    /// Copy table row fragments for a zero-based sheet: [] if empty, undefined if missing.
    /// Rust's serialized row records expose `fragment_start` and `fragment_end`.
    #[wasm_bindgen(js_name = pageTableRows, unchecked_return_type = "readonly ExperimentalLayoutTableRow[] | undefined")]
    pub fn page_table_rows(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<JsValue, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as usize;
        let Some(rows) = self.snapshot.page_table_rows(index) else {
            return Ok(JsValue::UNDEFINED);
        };
        to_js(&rows)
    }

    /// Copy body glyph colors for a zero-based sheet: [] if empty, undefined if missing.
    #[wasm_bindgen(js_name = pageGlyphColors, unchecked_return_type = "readonly ExperimentalLayoutGlyphColorSpan[] | undefined")]
    pub fn page_glyph_colors(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<JsValue, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as usize;
        let Some(colors) = self.snapshot.page_glyph_colors(index) else {
            return Ok(JsValue::UNDEFINED);
        };
        to_js(&colors)
    }

    /// Copy body link regions for a zero-based sheet: [] if empty, undefined if missing.
    #[wasm_bindgen(js_name = pageLinks, unchecked_return_type = "readonly ExperimentalLayoutLinkRegion[] | undefined")]
    pub fn page_links(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<JsValue, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as usize;
        let Some(links) = self.snapshot.page_links(index) else {
            return Ok(JsValue::UNDEFINED);
        };
        to_js(&links)
    }

    /// Copy read-only source bookmark ranges in body order, or [].
    #[wasm_bindgen(unchecked_return_type = "readonly ExperimentalLayoutBookmarkRange[]")]
    pub fn bookmarks(&self) -> Result<JsValue, JsError> {
        to_js(&self.snapshot.bookmarks())
    }

    /// Copy read-only same-document bookmark links in source body/inline order, or [].
    #[wasm_bindgen(js_name = bookmarkLinks, unchecked_return_type = "readonly ExperimentalLayoutBookmarkLink[]")]
    pub fn bookmark_links(&self) -> Result<JsValue, JsError> {
        to_js(&self.snapshot.bookmark_links())
    }

    /// Copy read-only comment anchors and stories.
    #[wasm_bindgen(js_name = commentRanges, unchecked_return_type = "readonly ExperimentalLayoutCommentRange[]")]
    pub fn comment_ranges(&self) -> Result<JsValue, JsError> {
        to_js(&self.snapshot.comment_ranges())
    }

    /// Copy body underline paint: [] if empty, undefined if the sheet is missing.
    #[wasm_bindgen(js_name = pageUnderlines, unchecked_return_type = "readonly ExperimentalLayoutUnderlineSegment[] | undefined")]
    pub fn page_underlines(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<JsValue, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as usize;
        let Some(underlines) = self.snapshot.page_underlines(index) else {
            return Ok(JsValue::UNDEFINED);
        };
        underlines
            .serialize(&serde_wasm_bindgen::Serializer::new().serialize_missing_as_null(true))
            .map_err(|error| JsError::new(&error.to_string()))
    }

    /// Serialize the separate note and body marker; undefined if the page has no note.
    #[wasm_bindgen(js_name = pageFootnoteJson)]
    pub fn page_footnote_json(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<Option<String>, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as usize;
        self.snapshot
            .page_footnote(index)
            .map(serde_json::to_string)
            .transpose()
            .map_err(|error| JsError::new(&error.to_string()))
    }

    /// Serialize all footnotes; "[]" on an empty sheet, undefined on a missing page.
    #[wasm_bindgen(js_name = pageFootnotesJson)]
    pub fn page_footnotes_json(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<Option<String>, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as usize;
        self.snapshot
            .page_footnotes(index)
            .map(serde_json::to_string)
            .transpose()
            .map_err(|error| JsError::new(&error.to_string()))
    }

    /// Return display metadata separately from the physical sheet index.
    #[wasm_bindgen(js_name = pageNumberLabel, unchecked_return_type = "ExperimentalLayoutPageNumberLabel | undefined")]
    pub fn page_number_label(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<JsValue, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as usize;
        match self.snapshot.page_number_label(index) {
            Some(label) => to_js(&label),
            None => Ok(JsValue::UNDEFINED),
        }
    }

    /// Copy the generated gutter rule, or return undefined if absent.
    #[wasm_bindgen(js_name = pageColumnSeparator, unchecked_return_type = "ExperimentalLayoutColumnSeparator | undefined")]
    pub fn page_column_separator(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<JsValue, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as usize;
        match self.snapshot.page_column_separator(index) {
            Some(rule) => to_js(&rule),
            None => Ok(JsValue::UNDEFINED),
        }
    }

    /// Copy page border paint: [] if unpainted, undefined if the sheet is missing.
    #[wasm_bindgen(js_name = pageBorders, unchecked_return_type = "readonly ExperimentalLayoutPageBorderPaint[] | undefined")]
    pub fn page_borders(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<JsValue, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as usize;
        let Some(borders) = self.snapshot.page_borders(index) else {
            return Ok(JsValue::UNDEFINED);
        };
        to_js(&borders)
    }

    /// Copy body image placements for a zero-based sheet: [] if empty, undefined if missing.
    #[wasm_bindgen(js_name = pageImages, unchecked_return_type = "readonly ExperimentalLayoutImagePlacement[] | undefined")]
    pub fn page_images(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<JsValue, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as usize;
        let Some(images) = self.snapshot.page_images(index) else {
            return Ok(JsValue::UNDEFINED);
        };
        to_js(&images)
    }

    /// Copy solid inline ellipse placements for a zero-based page.
    #[wasm_bindgen(js_name = pageEllipses, unchecked_return_type = "readonly ExperimentalLayoutEllipsePlacement[] | undefined")]
    pub fn page_ellipses(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<JsValue, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as usize;
        let Some(ellipses) = self.snapshot.page_ellipses(index) else {
            return Ok(JsValue::UNDEFINED);
        };
        to_js(&ellipses)
    }

    /// Copy stacked fraction placements for a zero-based page.
    #[wasm_bindgen(js_name = pageFractions, unchecked_return_type = "readonly ExperimentalLayoutFractionPlacement[] | undefined")]
    pub fn page_fractions(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<JsValue, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as usize;
        let Some(fractions) = self.snapshot.page_fractions(index) else {
            return Ok(JsValue::UNDEFINED);
        };
        to_js(&fractions)
    }

    /// Copy standalone chart placements for a zero-based page.
    #[wasm_bindgen(js_name = pageCharts, unchecked_return_type = "readonly ExperimentalLayoutChartPlacement[] | undefined")]
    pub fn page_charts(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<JsValue, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as usize;
        let Some(charts) = self.snapshot.page_charts(index) else {
            return Ok(JsValue::UNDEFINED);
        };
        to_js(&charts)
    }

    /// Copy standalone labeled rectangle and ellipse placements.
    #[wasm_bindgen(js_name = pageLabeledShapes, unchecked_return_type = "readonly ExperimentalLayoutLabeledShapePlacement[] | undefined")]
    pub fn page_labeled_shapes(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<JsValue, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as usize;
        let Some(shapes) = self.snapshot.page_labeled_shapes(index) else {
            return Ok(JsValue::UNDEFINED);
        };
        to_js(&shapes)
    }

    /// Copy standalone inline text box placements.
    #[wasm_bindgen(js_name = pageTextBoxes, unchecked_return_type = "readonly ExperimentalLayoutTextBoxPlacement[] | undefined")]
    pub fn page_text_boxes(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<JsValue, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as usize;
        let Some(boxes) = self.snapshot.page_text_boxes(index) else {
            return Ok(JsValue::UNDEFINED);
        };
        to_js(&boxes)
    }

    /// Copy a supported internal PNG part by name, or return undefined if absent.
    #[wasm_bindgen(js_name = imagePng, unchecked_return_type = "Uint8Array<ArrayBuffer> | undefined")]
    pub fn image_png(&self, part_name: &str) -> JsValue {
        self.snapshot
            .image_png(part_name)
            .map_or(JsValue::UNDEFINED, |png| Uint8Array::from(png).into())
    }

    /// Copy the original bytes of a supported image, or return undefined if absent.
    #[wasm_bindgen(js_name = imageBytes, unchecked_return_type = "Uint8Array<ArrayBuffer> | undefined")]
    pub fn image_bytes(&self, part_name: &str) -> JsValue {
        self.snapshot
            .image_bytes(part_name)
            .map_or(JsValue::UNDEFINED, |bytes| Uint8Array::from(bytes).into())
    }

    /// Copy the browser-compatible paint MIME and payload, independently of source bytes.
    #[wasm_bindgen(js_name = imagePaint, unchecked_return_type = "ExperimentalLayoutImagePaint | undefined")]
    pub fn image_paint(&self, part_name: &str) -> JsValue {
        self.snapshot
            .image_paint(part_name)
            .map_or(JsValue::UNDEFINED, |(mime, bytes)| {
                Array::of2(&JsValue::from_str(mime), &Uint8Array::from(bytes).into()).into()
            })
    }

    /// True if a sheet exists only to satisfy section-start parity, or undefined if missing.
    #[wasm_bindgen(js_name = isParityBlank)]
    pub fn is_parity_blank(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<Option<bool>, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as usize;
        Ok(self.snapshot.is_parity_blank(index))
    }

    /// Return the section index and dimensions of one zero-based page, or undefined.
    #[wasm_bindgen(js_name = pageMetrics, unchecked_return_type = "ExperimentalLayoutPageMetrics | undefined")]
    pub fn page_metrics(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] index: JsValue,
    ) -> Result<JsValue, JsError> {
        let index = integer(&index, "page", 0, u32::MAX.into())? as usize;
        let Some(metrics) = self.snapshot.page_metrics(index) else {
            return Ok(JsValue::UNDEFINED);
        };
        to_js(&PageMetrics {
            section: metrics.section,
            spec: metrics.spec.into(),
        })
    }

    /// Find the nearest scalar caret at page-relative coordinates.
    #[wasm_bindgen(js_name = hitTest, unchecked_return_type = "ExperimentalLayoutHit | undefined")]
    pub fn hit_test(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] page: JsValue,
        #[wasm_bindgen(unchecked_param_type = "number")] x: JsValue,
        #[wasm_bindgen(unchecked_param_type = "number")] y: JsValue,
    ) -> Result<JsValue, JsError> {
        let page = integer(&page, "page", 0, u32::MAX.into())? as usize;
        let x = coordinate(&x, "x")?;
        let y = coordinate(&y, "y")?;
        hit(self.revision, self.snapshot.hit_test(page, x, y))
    }

    /// Hit a visual caret, retaining the side of a soft wrap.
    #[wasm_bindgen(js_name = hitPosition, unchecked_return_type = "ExperimentalLayoutVisualPosition | undefined")]
    pub fn hit_position(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] page: JsValue,
        #[wasm_bindgen(unchecked_param_type = "number")] x: JsValue,
        #[wasm_bindgen(unchecked_param_type = "number")] y: JsValue,
    ) -> Result<JsValue, JsError> {
        let page = integer(&page, "page", 0, u32::MAX.into())? as usize;
        let x = coordinate(&x, "x")?;
        let y = coordinate(&y, "y")?;
        self.write_position(self.snapshot.hit_position(page, x, y))
    }

    /// Move a caret within this snapshot, retaining preferred x on vertical moves.
    #[wasm_bindgen(js_name = moveCaret, unchecked_return_type = "ExperimentalLayoutVisualPosition | undefined")]
    pub fn move_caret(
        &self,
        #[wasm_bindgen(unchecked_param_type = "ExperimentalLayoutVisualPosition")]
        position: JsValue,
        #[wasm_bindgen(unchecked_param_type = "ExperimentalLayoutCaretMove")] direction: JsValue,
    ) -> Result<JsValue, JsError> {
        let direction = match direction.as_string().as_deref() {
            Some("left") => CaretMove::Left,
            Some("right") => CaretMove::Right,
            Some("up") => CaretMove::Up,
            Some("down") => CaretMove::Down,
            Some("lineStart") => CaretMove::LineStart,
            Some("lineEnd") => CaretMove::LineEnd,
            _ => return Err(JsError::new("invalid caret move direction")),
        };
        let moved = self
            .read_position(&position)?
            .and_then(|position| self.snapshot.move_caret(&position, direction));
        self.write_position(moved)
    }

    /// Look up a page-local caret box for a paragraph-relative scalar point.
    #[wasm_bindgen(js_name = caretBox, unchecked_return_type = "ExperimentalLayoutCaretBox | undefined")]
    pub fn caret_box(
        &self,
        #[wasm_bindgen(unchecked_param_type = "ExperimentalLayoutTextPoint")] point: JsValue,
        #[wasm_bindgen(unchecked_param_type = "ExperimentalLayoutAffinity")] affinity: JsValue,
    ) -> Result<JsValue, JsError> {
        let point = read_point(&point, "point")?;
        let affinity = read_affinity(&affinity)?;
        self.snapshot
            .caret_box(point, affinity)
            .map_or(Ok(JsValue::UNDEFINED), |value| to_js(&value))
    }

    /// Find page-local selection rectangles between two scalar points.
    #[wasm_bindgen(js_name = selectionRects, unchecked_return_type = "readonly ExperimentalLayoutSelectionRect[] | undefined")]
    pub fn selection_rects(
        &self,
        #[wasm_bindgen(unchecked_param_type = "ExperimentalLayoutTextPoint")] anchor: JsValue,
        #[wasm_bindgen(unchecked_param_type = "ExperimentalLayoutTextPoint")] focus: JsValue,
    ) -> Result<JsValue, JsError> {
        let anchor = read_point(&anchor, "anchor")?;
        let focus = read_point(&focus, "focus")?;
        self.snapshot
            .selection_rects(anchor, focus)
            .map_or(Ok(JsValue::UNDEFINED), |value| to_js(&value))
    }
}

impl ExperimentalPhysicalLayoutSnapshot {
    fn read_position(&self, position: &JsValue) -> Result<Option<VisualPosition>, JsError> {
        check_record(position, "position")?;
        let token = |name| integer(&get_field(position, name)?, name, 1, u32::MAX.into());
        if token("revision")? as u32 != self.revision {
            return Err(JsError::new("stale caret position revision"));
        }
        if token("snapshotId")? as u32 != self.snapshot_id {
            return Err(JsError::new("caret position belongs to another snapshot"));
        }
        let point = read_point(&get_field(position, "point")?, "point")?;
        let affinity = read_affinity(&get_field(position, "affinity")?)?;
        let preferred_x = get_field(position, "preferredX")?;
        let preferred_x = if preferred_x.is_undefined() {
            None
        } else {
            Some(coordinate(&preferred_x, "preferredX")?)
        };
        Ok(self.snapshot.visual_position(point, affinity, preferred_x))
    }

    fn write_position(&self, position: Option<VisualPosition>) -> Result<JsValue, JsError> {
        let Some(position) = position else {
            return Ok(JsValue::UNDEFINED);
        };
        to_js(&VersionedPosition {
            revision: self.revision,
            snapshot_id: self.snapshot_id,
            point: position.point,
            affinity: match position.affinity {
                Affinity::Upstream => "upstream",
                Affinity::Downstream => "downstream",
            },
            preferred_x: position.preferred_x,
        })
    }
}

/// DOCX source with immutable layout. Call `free()` when no longer needed.
#[wasm_bindgen]
pub struct ExperimentalOpenedPages {
    opened: OpenedPages,
    revision: u32,
    snapshot_id: u32,
}

#[wasm_bindgen]
impl ExperimentalOpenedPages {
    #[wasm_bindgen(getter)]
    pub fn revision(&self) -> u32 {
        self.revision
    }

    #[wasm_bindgen(getter, unchecked_return_type = "ExperimentalLayoutPageSpec")]
    pub fn spec(&self) -> Result<JsValue, JsError> {
        to_js(&SectionSpec::from(self.opened.spec()))
    }

    /// Return a separately owned handle sharing this opening's immutable geometry.
    #[wasm_bindgen]
    pub fn geometry(&self) -> ExperimentalPhysicalLayoutSnapshot {
        ExperimentalPhysicalLayoutSnapshot {
            snapshot: Arc::clone(self.opened.geometry()),
            revision: self.revision,
            snapshot_id: self.snapshot_id,
        }
    }

    /// Insert text at the scalar hit in this opening. Returns a new DOCX.
    #[wasm_bindgen(js_name = previewInsert)]
    pub fn preview_insert(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] page: JsValue,
        #[wasm_bindgen(unchecked_param_type = "number")] x: JsValue,
        #[wasm_bindgen(unchecked_param_type = "number")] y: JsValue,
        #[wasm_bindgen(unchecked_param_type = "string")] text: JsValue,
    ) -> Result<Vec<u8>, JsError> {
        let (page, x, y, text) = read_insert(page, x, y, text)?;
        self.opened
            .preview_insert(page, x, y, &text)
            .map_err(js_error)
    }

    /// Replace a nonempty selection in one editable paragraph; empty text deletes.
    #[wasm_bindgen(js_name = previewReplace)]
    pub fn preview_replace(
        &self,
        #[wasm_bindgen(unchecked_param_type = "ExperimentalLayoutTextPoint")] anchor: JsValue,
        #[wasm_bindgen(unchecked_param_type = "ExperimentalLayoutTextPoint")] focus: JsValue,
        #[wasm_bindgen(unchecked_param_type = "string")] text: JsValue,
    ) -> Result<Vec<u8>, JsError> {
        let (anchor, focus, text) = read_replace(anchor, focus, text)?;
        self.opened
            .preview_replace(anchor, focus, &text)
            .map_err(js_error)
    }
}

/// DOCX source with immutable sectioned layout. Call `free()` when no longer needed.
#[wasm_bindgen]
pub struct ExperimentalSectionedPages {
    opened: SectionedPages,
    revision: u32,
    snapshot_id: u32,
}

#[wasm_bindgen]
impl ExperimentalSectionedPages {
    #[wasm_bindgen(getter)]
    pub fn revision(&self) -> u32 {
        self.revision
    }

    /// Return a separately owned handle sharing this opening's immutable geometry.
    pub fn geometry(&self) -> ExperimentalPhysicalLayoutSnapshot {
        ExperimentalPhysicalLayoutSnapshot {
            snapshot: Arc::clone(self.opened.geometry()),
            revision: self.revision,
            snapshot_id: self.snapshot_id,
        }
    }

    /// Insert text at the scalar hit in this opening. Returns a new DOCX.
    #[wasm_bindgen(js_name = previewInsert)]
    pub fn preview_insert(
        &self,
        #[wasm_bindgen(unchecked_param_type = "number")] page: JsValue,
        #[wasm_bindgen(unchecked_param_type = "number")] x: JsValue,
        #[wasm_bindgen(unchecked_param_type = "number")] y: JsValue,
        #[wasm_bindgen(unchecked_param_type = "string")] text: JsValue,
    ) -> Result<Vec<u8>, JsError> {
        let (page, x, y, text) = read_insert(page, x, y, text)?;
        self.opened
            .preview_insert(page, x, y, &text)
            .map_err(js_error)
    }

    /// Replace a nonempty selection in one editable paragraph; empty text deletes.
    #[wasm_bindgen(js_name = previewReplace)]
    pub fn preview_replace(
        &self,
        #[wasm_bindgen(unchecked_param_type = "ExperimentalLayoutTextPoint")] anchor: JsValue,
        #[wasm_bindgen(unchecked_param_type = "ExperimentalLayoutTextPoint")] focus: JsValue,
        #[wasm_bindgen(unchecked_param_type = "string")] text: JsValue,
    ) -> Result<Vec<u8>, JsError> {
        let (anchor, focus, text) = read_replace(anchor, focus, text)?;
        self.opened
            .preview_replace(anchor, focus, &text)
            .map_err(js_error)
    }
}

/// Working text in one DOCX paragraph. Call `free()` when no longer needed.
#[wasm_bindgen]
pub struct ExperimentalWorkingPages {
    working: WorkingPages,
    revision: u32,
    snapshot_id: u32,
}

#[wasm_bindgen]
impl ExperimentalWorkingPages {
    #[wasm_bindgen(getter, unchecked_return_type = "ExperimentalLayoutPageSpec")]
    pub fn spec(&self) -> Result<JsValue, JsError> {
        to_js(&SectionSpec::from(self.working.spec()))
    }

    #[wasm_bindgen(getter)]
    pub fn paragraph(&self) -> usize {
        self.working.paragraph()
    }

    /// Source-order body paragraphs for this draft geometry, without soft wraps.
    #[wasm_bindgen(js_name = sourceParagraphs, unchecked_return_type = "string[]")]
    pub fn source_paragraphs(
        &self,
        current: &ExperimentalPhysicalLayoutSnapshot,
    ) -> Result<JsValue, JsError> {
        to_js(
            &self
                .working
                .source_paragraphs(&current.snapshot)
                .map_err(js_error)?,
        )
    }

    /// Return a separately owned handle sharing the current immutable geometry.
    pub fn geometry(&self) -> ExperimentalPhysicalLayoutSnapshot {
        ExperimentalPhysicalLayoutSnapshot {
            snapshot: Arc::clone(self.working.geometry()),
            revision: self.revision,
            snapshot_id: self.snapshot_id,
        }
    }

    /// Edit between current visual positions and return the new caret, or undefined on a no-op.
    #[wasm_bindgen(unchecked_return_type = "ExperimentalLayoutVisualPosition | undefined")]
    pub fn apply(
        &mut self,
        session: &mut ExperimentalLayoutSession,
        #[wasm_bindgen(unchecked_param_type = "ExperimentalLayoutVisualPosition")] anchor: JsValue,
        #[wasm_bindgen(unchecked_param_type = "ExperimentalLayoutVisualPosition")] focus: JsValue,
        #[wasm_bindgen(unchecked_param_type = "string")] text: JsValue,
    ) -> Result<JsValue, JsError> {
        let current = self.geometry();
        let anchor = current
            .read_position(&anchor)?
            .ok_or_else(|| JsError::new("anchor is not a caret stop"))?;
        let focus = current
            .read_position(&focus)?
            .ok_or_else(|| JsError::new("focus is not a caret stop"))?;
        let text = edit_text(text)?;
        // Reserve both tokens before mutating the native draft. Publish them only on change.
        let revision = session.next_revision()?;
        let snapshot_id = next_physical_snapshot_id()?;
        let Some(caret) = self
            .working
            .apply(&mut session.session, &anchor, &focus, &text)
            .map_err(js_error)?
        else {
            return Ok(JsValue::UNDEFINED);
        };
        self.publish(session, revision, snapshot_id);
        self.geometry().write_position(Some(caret))
    }

    /// Restore the original text, invalidating the current revision.
    pub fn cancel(
        &mut self,
        session: &mut ExperimentalLayoutSession,
        current: &ExperimentalPhysicalLayoutSnapshot,
    ) -> Result<(), JsError> {
        let revision = session.next_revision()?;
        let snapshot_id = next_physical_snapshot_id()?;
        self.working
            .cancel(&mut session.session, &current.snapshot)
            .map_err(js_error)?;
        self.publish(session, revision, snapshot_id);
        Ok(())
    }

    /// Encode the active working text against its retained original DOCX.
    #[wasm_bindgen(js_name = exportDocx)]
    pub fn export_docx(
        &self,
        current: &ExperimentalPhysicalLayoutSnapshot,
    ) -> Result<Vec<u8>, JsError> {
        self.working
            .export_docx(&current.snapshot)
            .map_err(js_error)
    }
}

impl ExperimentalWorkingPages {
    fn publish(
        &mut self,
        session: &mut ExperimentalLayoutSession,
        revision: u32,
        snapshot_id: u32,
    ) {
        session.revision = revision;
        self.revision = revision;
        self.snapshot_id = snapshot_id;
    }
}

fn page_geometry(
    snapshot: &LayoutSnapshot,
    revision: u32,
    index: u32,
    rows: Option<&[Row]>,
) -> Result<JsValue, JsError> {
    let Some(page) = snapshot.pages.get(index as usize) else {
        return Ok(JsValue::UNDEFINED);
    };
    to_js(&encode_page(snapshot, page, revision, index, rows))
}

fn encode_page(
    snapshot: &LayoutSnapshot,
    page: &rocx_layout::Page,
    revision: u32,
    index: u32,
    rows: Option<&[Row]>,
) -> PackedPage {
    let mut lines = Vec::with_capacity(page.lines.len() * LINE_STRIDE);
    let mut glyphs = Vec::new();
    let mut glyph_sizes = Vec::new();
    let mut glyph_slots = Vec::new();
    let mut line_sizes = Vec::with_capacity(page.lines.len());
    let mut carets = Vec::new();
    for placement in page.lines.iter() {
        let line = &snapshot.paragraphs[placement.paragraph][placement.line];
        line_sizes.push(line.font_size);
        lines.extend([
            placement.paragraph as u32,
            placement.line as u32,
            line.start,
            line.end,
            line.width as u32,
            (glyphs.len() / GLYPH_STRIDE) as u32,
            line.glyphs.len() as u32,
            (carets.len() / CARET_STRIDE) as u32,
            line.carets.len() as u32,
        ]);
        for glyph in &line.glyphs {
            glyphs.extend([
                glyph.id,
                glyph.x as u32,
                glyph.y as u32,
                glyph.advance as u32,
                glyph.cluster,
            ]);
            glyph_sizes.push(glyph.font_size);
            glyph_slots.push(glyph.font_slot);
        }
        for caret in &line.carets {
            carets.extend([caret.offset, caret.x as u32]);
        }
    }
    let rows = rows.map(|rows| {
        let mut words = Vec::with_capacity(rows.len() * ROW_STRIDE);
        for row in rows {
            words.extend([
                row.paragraph as i32,
                row.line as i32,
                row.x,
                row.top,
                row.baseline,
                row.bottom,
            ]);
        }
        RowBuffer(Int32Array::from(words.as_slice()))
    });
    PackedPage {
        revision,
        index,
        lines: Uint32Array::from(lines.as_slice()),
        glyphs: Uint32Array::from(glyphs.as_slice()),
        glyph_sizes: Int32Array::from(glyph_sizes.as_slice()),
        glyph_slots: Uint8Array::from(glyph_slots.as_slice()),
        line_sizes: Int32Array::from(line_sizes.as_slice()),
        carets: Uint32Array::from(carets.as_slice()),
        rows,
    }
}

fn hit(revision: u32, hit: Option<(usize, u32)>) -> Result<JsValue, JsError> {
    match hit {
        Some((paragraph, offset)) => to_js(&Hit {
            revision,
            paragraph,
            offset,
        }),
        None => Ok(JsValue::UNDEFINED),
    }
}

fn page_reuse(snapshot: &LayoutSnapshot) -> Result<JsValue, JsError> {
    let reuse = snapshot.reuse;
    to_js(&Reuse {
        shaped_hits: reuse.shaped_hits,
        line_hits: reuse.line_hits,
        page_hits: reuse.page_hits,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PackedPage {
    revision: u32,
    index: u32,
    #[serde(with = "serde_wasm_bindgen::preserve")]
    lines: Uint32Array,
    #[serde(with = "serde_wasm_bindgen::preserve")]
    glyphs: Uint32Array,
    #[serde(with = "serde_wasm_bindgen::preserve")]
    glyph_sizes: Int32Array,
    #[serde(with = "serde_wasm_bindgen::preserve")]
    glyph_slots: Uint8Array,
    #[serde(with = "serde_wasm_bindgen::preserve")]
    line_sizes: Int32Array,
    #[serde(with = "serde_wasm_bindgen::preserve")]
    carets: Uint32Array,
    #[serde(skip_serializing_if = "Option::is_none")]
    rows: Option<RowBuffer>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PageStory<'a> {
    part_name: &'a str,
    inherited: bool,
    glyph_colors: &'a [GlyphColorSpan],
    links: &'a [rocx_layout::StoryLinkRegion],
    #[serde(skip_serializing_if = "<[rocx_layout::ListLabel]>::is_empty")]
    list_labels: &'a [rocx_layout::ListLabel],
    geometry: PackedPage,
}

#[derive(Serialize)]
struct PageListLabel<'a> {
    paragraph: usize,
    text: &'a str,
    x: i32,
    baseline: i32,
    glyphs: Vec<ListLabelGlyph>,
}

impl<'a> From<&'a ListLabel> for PageListLabel<'a> {
    fn from(label: &'a ListLabel) -> Self {
        Self {
            paragraph: label.paragraph,
            text: &label.text,
            x: label.x,
            baseline: label.baseline,
            glyphs: label
                .glyphs
                .iter()
                .map(|glyph| ListLabelGlyph {
                    id: glyph.id,
                    x: glyph.x,
                    y: glyph.y,
                    advance: glyph.advance,
                    cluster: glyph.cluster,
                    font_size: glyph.font_size,
                    font_slot: glyph.font_slot,
                })
                .collect(),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ListLabelGlyph {
    id: u32,
    x: i32,
    y: i32,
    advance: i32,
    cluster: u32,
    font_size: i32,
    font_slot: u8,
}

#[derive(Serialize)]
#[serde(transparent)]
struct RowBuffer(#[serde(with = "serde_wasm_bindgen::preserve")] Int32Array);

#[derive(Serialize)]
struct Hit {
    revision: u32,
    paragraph: usize,
    offset: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct VersionedPosition {
    revision: u32,
    snapshot_id: u32,
    point: TextPoint,
    affinity: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    preferred_x: Option<i32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Reuse {
    shaped_hits: usize,
    line_hits: usize,
    page_hits: usize,
}

#[derive(Serialize)]
struct Section {
    paragraphs: Vec<String>,
    spec: SectionSpec,
}

#[derive(Serialize)]
struct PageMetrics {
    section: usize,
    spec: SectionSpec,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SectionSpec {
    width: i32,
    height: i32,
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
    space_before: i32,
    space_after: i32,
}

impl From<PageSpec> for SectionSpec {
    fn from(spec: PageSpec) -> Self {
        Self {
            width: spec.width,
            height: spec.height,
            left: spec.left,
            right: spec.right,
            top: spec.top,
            bottom: spec.bottom,
            space_before: spec.space_before,
            space_after: spec.space_after,
        }
    }
}

fn edit_text(value: JsValue) -> Result<String, JsError> {
    if !value.is_string() {
        return Err(JsError::new("text must be a string"));
    }
    let text: JsString = value.unchecked_into();
    if !text.is_well_formed() {
        return Err(JsError::new("text: malformed UTF-16 (unpaired surrogate)"));
    }
    Ok(String::from(text))
}

fn read_insert(
    page: JsValue,
    x: JsValue,
    y: JsValue,
    text: JsValue,
) -> Result<(usize, i32, i32, String), JsError> {
    let page = integer(&page, "page", 0, u32::MAX.into())? as usize;
    let x = coordinate(&x, "x")?;
    let y = coordinate(&y, "y")?;
    Ok((page, x, y, edit_text(text)?))
}

fn read_replace(
    anchor: JsValue,
    focus: JsValue,
    text: JsValue,
) -> Result<(TextPoint, TextPoint, String), JsError> {
    let anchor = read_point(&anchor, "anchor")?;
    let focus = read_point(&focus, "focus")?;
    Ok((anchor, focus, edit_text(text)?))
}

fn docx_bytes(value: JsValue) -> Result<Uint8Array, JsError> {
    value
        .dyn_into()
        .map_err(|_| JsError::new("bytes must be a Uint8Array"))
}

fn read_paragraphs(value: JsValue) -> Result<Vec<String>, JsError> {
    if !Array::is_array(&value) {
        return Err(JsError::new("paragraphs must be an array of strings"));
    }
    let input: Array = value.unchecked_into();
    input
        .iter()
        .enumerate()
        .map(|(index, text)| {
            if !text.is_string() {
                return Err(JsError::new(&format!("paragraph {index} must be a string")));
            }
            let text: JsString = text.unchecked_into();
            if !text.is_well_formed() {
                return Err(JsError::new(&format!(
                    "paragraph {index}: malformed UTF-16 (unpaired surrogate)"
                )));
            }
            Ok(String::from(text))
        })
        .collect()
}

fn read_page_spec(spec: &JsValue) -> Result<PageSpec, JsError> {
    check_record(spec, "page spec")?;
    let field = |name| coordinate(&get_field(spec, name)?, name);
    Ok(PageSpec {
        width: field("width")?,
        height: field("height")?,
        left: field("left")?,
        right: field("right")?,
        top: field("top")?,
        bottom: field("bottom")?,
        space_before: field("spaceBefore")?,
        space_after: field("spaceAfter")?,
    })
}

fn read_point(point: &JsValue, name: &str) -> Result<TextPoint, JsError> {
    check_record(point, name)?;
    let field = |name| integer(&get_field(point, name)?, name, 0, u32::MAX.into());
    Ok(TextPoint {
        paragraph: field("paragraph")? as usize,
        offset: field("offset")? as u32,
    })
}

fn read_affinity(affinity: &JsValue) -> Result<Affinity, JsError> {
    match affinity.as_string().as_deref() {
        Some("upstream") => Ok(Affinity::Upstream),
        Some("downstream") => Ok(Affinity::Downstream),
        _ => Err(JsError::new("affinity must be 'upstream' or 'downstream'")),
    }
}

fn check_record(value: &JsValue, name: &str) -> Result<(), JsError> {
    if !value.is_object() || Array::is_array(value) {
        return Err(JsError::new(&format!("{name} must be an object")));
    }
    Ok(())
}

fn get_field(value: &JsValue, name: &str) -> Result<JsValue, JsError> {
    Reflect::get(value, &JsValue::from_str(name))
        .map_err(|_| JsError::new(&format!("failed to read {name}")))
}

fn coordinate(value: &JsValue, name: &str) -> Result<i32, JsError> {
    Ok(integer(value, name, i32::MIN.into(), i32::MAX.into())? as i32)
}

fn integer(value: &JsValue, name: &str, min: i64, max: i64) -> Result<i64, JsError> {
    value
        .as_f64()
        .filter(|n| (min as f64..=max as f64).contains(n) && n.fract() == 0.0)
        .map(|n| n as i64)
        .ok_or_else(|| JsError::new(&format!("{name} must be an integer in {min}..={max}")))
}

fn to_js(value: &impl Serialize) -> Result<JsValue, JsError> {
    serde_wasm_bindgen::to_value(value).map_err(|error| JsError::new(&error.to_string()))
}

fn js_error(message: String) -> JsError {
    JsError::new(&message)
}
