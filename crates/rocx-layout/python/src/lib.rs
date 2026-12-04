//! Checkout-only Python consumer of the same kernel.
use kernel::{
    Affinity, CaretMove, LayoutSession, LayoutSnapshot, OpenedPages, PageSpec, PhysicalSnapshot,
    SectionedPages, StoryKind, TextPoint, VisualPosition, WorkingPages, plain_section as project,
};
use pyo3::{
    exceptions::{PyIndexError, PyRuntimeError, PyValueError},
    prelude::*,
    types::PyBytes,
};
use std::sync::{Arc, Mutex, MutexGuard};

#[pyclass(name = "PageSpec", module = "rocx_layout", frozen, get_all)]
struct Spec {
    width: i32,
    height: i32,
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
    space_before: i32,
    space_after: i32,
}

#[pymethods]
impl Spec {
    #[new]
    #[pyo3(signature = (*, width, height, left=0, right=0, top=0, bottom=0, space_before=0, space_after=0))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        width: i32,
        height: i32,
        left: i32,
        right: i32,
        top: i32,
        bottom: i32,
        space_before: i32,
        space_after: i32,
    ) -> Self {
        Self {
            width,
            height,
            left,
            right,
            top,
            bottom,
            space_before,
            space_after,
        }
    }
}

impl From<&Spec> for PageSpec {
    fn from(s: &Spec) -> Self {
        Self {
            width: s.width,
            height: s.height,
            left: s.left,
            right: s.right,
            top: s.top,
            bottom: s.bottom,
            space_before: s.space_before,
            space_after: s.space_after,
        }
    }
}

#[pyfunction]
fn plain_section(docx: &[u8]) -> PyResult<(Vec<String>, Spec)> {
    let doc = rocx::editor::ImportedDocument::open(docx)
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    let (texts, s) = project(&doc).map_err(PyValueError::new_err)?;
    Ok((texts, s.into()))
}

impl From<PageSpec> for Spec {
    fn from(s: PageSpec) -> Self {
        Spec::new(
            s.width,
            s.height,
            s.left,
            s.right,
            s.top,
            s.bottom,
            s.space_before,
            s.space_after,
        )
    }
}

#[pyclass(name = "LayoutSession", module = "rocx_layout")]
struct Session(LayoutSession);

#[pymethods]
impl Session {
    #[new]
    #[pyo3(signature=(font,font_size,*,cache_budget=16777216))]
    fn new(font: Vec<u8>, font_size: i32, cache_budget: usize) -> PyResult<Self> {
        LayoutSession::with_cache_budget(font, font_size, cache_budget)
            .map(Self)
            .map_err(PyValueError::new_err)
    }

    /// Create a session with two named faces in slots 0 (primary) and 1 (alternate).
    #[staticmethod]
    fn with_direct_fonts(
        primary_name: String,
        primary_font: Vec<u8>,
        alternate_name: String,
        alternate_font: Vec<u8>,
        font_size: i32,
    ) -> PyResult<Self> {
        LayoutSession::with_direct_fonts(
            primary_name,
            primary_font,
            alternate_name,
            alternate_font,
            font_size,
        )
        .map(Self)
        .map_err(PyValueError::new_err)
    }

    /// Create a 12 pt session from the exact pinned Book/Bold subsets.
    #[staticmethod]
    fn with_weight_pair(book: Vec<u8>, bold: Vec<u8>) -> PyResult<Self> {
        LayoutSession::with_weight_pair(book, bold)
            .map(Self)
            .map_err(PyValueError::new_err)
    }

    /// Create a 12 pt session with a pinned Oblique face for numbering labels.
    #[staticmethod]
    fn with_numbering_oblique(book: Vec<u8>, oblique: Vec<u8>) -> PyResult<Self> {
        LayoutSession::with_numbering_oblique(book, oblique)
            .map(Self)
            .map_err(PyValueError::new_err)
    }

    #[getter]
    fn cache_stats(&self) -> crate::CacheStats {
        self.0.cache_stats().into()
    }
    fn clear_caches(&mut self) {
        self.0.clear_caches();
    }

    fn layout(
        &mut self,
        paragraphs: Vec<String>,
        width: i32,
        lines_per_page: usize,
    ) -> PyResult<Snapshot> {
        self.0
            .layout(&paragraphs, width, lines_per_page)
            .map(Snapshot)
            .map_err(PyValueError::new_err)
    }

    fn layout_pages(&mut self, paragraphs: Vec<String>, spec: &Spec) -> PyResult<Physical> {
        self.0
            .layout_pages(&paragraphs, spec.into())
            .map(Arc::new)
            .map(Physical)
            .map_err(PyValueError::new_err)
    }
    fn open_pages(&mut self, docx: &[u8]) -> PyResult<Opened> {
        self.0
            .open_pages(docx)
            .map(Mutex::new)
            .map(Opened)
            .map_err(PyValueError::new_err)
    }
    /// Open a DOCX with direct font selection from the session's two faces.
    fn open_direct_font_pages(&mut self, docx: &[u8]) -> PyResult<Opened> {
        self.0
            .open_direct_font_pages(docx)
            .map(Mutex::new)
            .map(Opened)
            .map_err(PyValueError::new_err)
    }
    /// Open a DOCX with resolved font sizes and explicit direct automatic
    /// line spacing of at least one single line.
    fn open_sized_pages(&mut self, docx: &[u8]) -> PyResult<Opened> {
        self.0
            .open_sized_pages(docx)
            .map(Mutex::new)
            .map(Opened)
            .map_err(PyValueError::new_err)
    }
    /// Open a DOCX with resolved font sizes and NextPage sections.
    /// Eligible body rows support direct left, center, and right tab stops
    /// without leaders, fallback stops, or soft wrapping.
    fn open_sized_section_pages(&mut self, docx: &[u8]) -> PyResult<Sectioned> {
        self.0
            .open_sized_section_pages(docx)
            .map(Mutex::new)
            .map(Sectioned)
            .map_err(PyValueError::new_err)
    }
    /// Open ordinary body paragraphs across NextPage sections with the session's named faces.
    /// Guarded inherited spacing applies only to the body.
    /// Read-only header/footer variants must resolve to the primary face.
    /// The guarded inherited language tuple applies English shaping to printable ASCII.
    /// The inherited minor-Latin theme tuple requires exact supplied face metadata.
    fn open_direct_font_section_pages(&mut self, docx: &[u8]) -> PyResult<Sectioned> {
        self.0
            .open_direct_font_section_pages(docx)
            .map(Mutex::new)
            .map(Sectioned)
            .map_err(PyValueError::new_err)
    }
    /// Display stored inline control text without enabling control edits.
    fn open_weight_pair_section_pages(&mut self, docx: &[u8]) -> PyResult<Sectioned> {
        self.0
            .open_weight_pair_section_pages(docx)
            .map(Mutex::new)
            .map(Sectioned)
            .map_err(PyValueError::new_err)
    }
    /// Display a direct bold format revision using the current weight.
    fn open_weight_pair_format_revision_pages(&mut self, docx: &[u8]) -> PyResult<Sectioned> {
        self.0
            .open_weight_pair_format_revision_pages(docx)
            .map(Mutex::new)
            .map(Sectioned)
            .map_err(PyValueError::new_err)
    }
    /// Display regular and bold text in one guarded read-only fixed-grid table.
    fn open_weight_pair_table_pages(&mut self, docx: &[u8]) -> PyResult<Sectioned> {
        self.0
            .open_weight_pair_table_pages(docx)
            .map(Mutex::new)
            .map(Sectioned)
            .map_err(PyValueError::new_err)
    }
    fn open_working_pages(&mut self, docx: &[u8], paragraph: usize) -> PyResult<Working> {
        self.0
            .open_working_pages(docx, paragraph)
            .map(Mutex::new)
            .map(Working)
            .map_err(PyValueError::new_err)
    }
    /// Open a working-text draft in the resolved font-size profile.
    fn open_sized_working_pages(&mut self, docx: &[u8], paragraph: usize) -> PyResult<Working> {
        self.0
            .open_sized_working_pages(docx, paragraph)
            .map(Mutex::new)
            .map(Working)
            .map_err(PyValueError::new_err)
    }
}

#[pyclass(name = "PhysicalSnapshot", module = "rocx_layout", frozen)]
struct Physical(Arc<PhysicalSnapshot>);

#[pyclass(name = "VisualPosition", module = "rocx_layout", frozen)]
struct Position(VisualPosition);

#[pymethods]
impl Position {
    #[getter]
    fn paragraph(&self) -> usize {
        self.0.point.paragraph
    }
    #[getter]
    fn offset(&self) -> u32 {
        self.0.point.offset
    }
    #[getter]
    fn downstream(&self) -> bool {
        self.0.affinity == Affinity::Downstream
    }
    #[getter]
    fn preferred_x(&self) -> Option<i32> {
        self.0.preferred_x
    }
}

#[pyclass(name = "OpenedPages", module = "rocx_layout", frozen)]
struct Opened(Mutex<OpenedPages>);

impl Opened {
    fn inner(&self) -> PyResult<MutexGuard<'_, OpenedPages>> {
        self.0
            .lock()
            .map_err(|_| PyRuntimeError::new_err("document lock poisoned"))
    }
}

#[pymethods]
impl Opened {
    #[getter]
    fn geometry(&self) -> PyResult<Physical> {
        Ok(Physical(Arc::clone(self.inner()?.geometry())))
    }
    #[getter]
    fn spec(&self) -> PyResult<Spec> {
        Ok(self.inner()?.spec().into())
    }
    fn preview_insert<'py>(
        &self,
        py: Python<'py>,
        page: usize,
        x: i32,
        y: i32,
        text: &str,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let bytes = self
            .inner()?
            .preview_insert(page, x, y, text)
            .map_err(PyValueError::new_err)?;
        Ok(PyBytes::new(py, &bytes))
    }
    fn preview_replace<'py>(
        &self,
        py: Python<'py>,
        anchor: (usize, u32),
        focus: (usize, u32),
        text: &str,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let point = |(paragraph, offset)| TextPoint { paragraph, offset };
        let bytes = self
            .inner()?
            .preview_replace(point(anchor), point(focus), text)
            .map_err(PyValueError::new_err)?;
        Ok(PyBytes::new(py, &bytes))
    }
}

#[pyclass(name = "SectionedPages", module = "rocx_layout", frozen)]
struct Sectioned(Mutex<SectionedPages>);

impl Sectioned {
    fn inner(&self) -> PyResult<MutexGuard<'_, SectionedPages>> {
        self.0
            .lock()
            .map_err(|_| PyRuntimeError::new_err("document lock poisoned"))
    }
}

#[pymethods]
impl Sectioned {
    #[getter]
    fn geometry(&self) -> PyResult<Physical> {
        Ok(Physical(Arc::clone(self.inner()?.geometry())))
    }
    fn preview_insert<'py>(
        &self,
        py: Python<'py>,
        page: usize,
        x: i32,
        y: i32,
        text: &str,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let bytes = self
            .inner()?
            .preview_insert(page, x, y, text)
            .map_err(PyValueError::new_err)?;
        Ok(PyBytes::new(py, &bytes))
    }
    fn preview_replace<'py>(
        &self,
        py: Python<'py>,
        anchor: (usize, u32),
        focus: (usize, u32),
        text: &str,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let point = |(paragraph, offset)| TextPoint { paragraph, offset };
        let bytes = self
            .inner()?
            .preview_replace(point(anchor), point(focus), text)
            .map_err(PyValueError::new_err)?;
        Ok(PyBytes::new(py, &bytes))
    }
}

#[pyclass(name = "WorkingPages", module = "rocx_layout", frozen)]
struct Working(Mutex<WorkingPages>);

impl Working {
    fn inner(&self) -> PyResult<MutexGuard<'_, WorkingPages>> {
        self.0
            .lock()
            .map_err(|_| PyRuntimeError::new_err("document lock poisoned"))
    }
}

#[pymethods]
impl Working {
    #[getter]
    fn geometry(&self) -> PyResult<Physical> {
        Ok(Physical(Arc::clone(self.inner()?.geometry())))
    }
    #[getter]
    fn spec(&self) -> PyResult<Spec> {
        Ok(self.inner()?.spec().into())
    }
    #[getter]
    fn paragraph(&self) -> PyResult<usize> {
        Ok(self.inner()?.paragraph())
    }
    /// Source-order body paragraphs for this draft geometry, without soft wraps.
    fn source_paragraphs(&self, current: &Physical) -> PyResult<Vec<String>> {
        self.inner()?
            .source_paragraphs(&current.0)
            .map(<[String]>::to_vec)
            .map_err(PyValueError::new_err)
    }
    fn apply(
        &self,
        session: &mut Session,
        anchor: &Position,
        focus: &Position,
        text: &str,
    ) -> PyResult<Option<Position>> {
        self.inner()?
            .apply(&mut session.0, &anchor.0, &focus.0, text)
            .map(|position| position.map(Position))
            .map_err(PyValueError::new_err)
    }
    fn cancel(&self, session: &mut Session, current: &Physical) -> PyResult<()> {
        self.inner()?
            .cancel(&mut session.0, &current.0)
            .map_err(PyValueError::new_err)
    }
    fn export_docx<'py>(
        &self,
        py: Python<'py>,
        current: &Physical,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let bytes = self
            .inner()?
            .export_docx(&current.0)
            .map_err(PyValueError::new_err)?;
        Ok(PyBytes::new(py, &bytes))
    }
}

#[pymethods]
impl Physical {
    #[getter]
    fn page_count(&self) -> usize {
        self.0.rows.len()
    }

    /// Face slot of a homogeneous body paragraph. Legacy text uses slot 0;
    /// mixed paragraphs, tables and out-of-range indices return None.
    fn paragraph_font_slot(&self, paragraph: usize) -> Option<u8> {
        self.0.paragraph_font_slot(paragraph)
    }

    /// Section index and physical dimensions of a zero-based page, or None.
    fn page_metrics(&self, index: usize) -> Option<PageMetrics> {
        self.0.page_metrics(index).map(PageMetrics)
    }

    fn is_parity_blank(&self, index: usize) -> Option<bool> {
        self.0.is_parity_blank(index)
    }

    /// Page rows paired with line geometry, including sizes in 1/64 pt and glyph font slots.
    fn page_json(&self, index: usize) -> PyResult<String> {
        let rows = self
            .0
            .rows
            .get(index)
            .ok_or_else(|| PyIndexError::new_err("unknown page"))?;
        let rows: Vec<_> = rows
            .iter()
            .map(|r| (r, &self.0.layout.paragraphs[r.paragraph][r.line]))
            .collect();
        serde_json::to_string(&rows).map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize the selected "header" or "footer", or return None if absent.
    /// `glyph_colors` indexes this story's rows and glyphs, not the body's.
    /// `links` are read-only regions in story-local coordinates.
    fn page_story_json(&self, index: usize, kind: &str) -> PyResult<Option<String>> {
        let kind = match kind {
            "header" => StoryKind::Header,
            "footer" => StoryKind::Footer,
            _ => return Err(PyValueError::new_err("kind must be 'header' or 'footer'")),
        };
        self.0
            .page_story(index, kind)
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize read-only list labels for a zero-based page; return `"[]"` if empty
    /// or None if the page is missing. Label x/baseline are page-local; glyph x/y
    /// and clusters are label-local. Geometry and font_size use 1/64 pt.
    fn page_list_labels_json(&self, index: usize) -> PyResult<Option<String>> {
        self.0
            .page_list_labels(index)
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Return separate gutter label paint, or None for a missing sheet.
    fn page_line_numbers_json(&self, index: usize) -> PyResult<Option<String>> {
        self.0
            .page_line_numbers(index)
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize read-only table rows for a zero-based page; return `"[]"` if empty
    /// or None if the page is missing. Cell row coordinates are page-local,
    /// with line indices into that cell's lines. Geometry uses 1/64 pt.
    fn page_table_rows_json(&self, index: usize) -> PyResult<Option<String>> {
        self.0
            .page_table_rows(index)
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize body glyph colors for a zero-based page; return `"[]"` if empty
    /// or None if the page is missing. Each span identifies a page row and a
    /// half-open range of glyph offsets local to its line.
    fn page_glyph_colors_json(&self, index: usize) -> PyResult<Option<String>> {
        self.0
            .page_glyph_colors(index)
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize body link regions for a zero-based page; return `"[]"` if empty
    /// or None if missing. Offsets are the full link's half-open paragraph scalar range;
    /// rectangles use page-local 1/64 pt. Targets are metadata only.
    fn page_links_json(&self, index: usize) -> PyResult<Option<String>> {
        self.0
            .page_links(index)
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize read-only source bookmark ranges in body order, or `"[]"`.
    fn bookmarks_json(&self) -> PyResult<String> {
        serde_json::to_string(self.0.bookmarks()).map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize same-document bookmark links in source body/inline order, or `"[]"`.
    fn bookmark_links_json(&self) -> PyResult<String> {
        serde_json::to_string(self.0.bookmark_links())
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize read-only comment anchors and stories, or `"[]"`.
    fn comment_ranges_json(&self) -> PyResult<String> {
        serde_json::to_string(self.0.comment_ranges())
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize page-local underline paint, or return None for a missing page.
    fn page_underlines_json(&self, index: usize) -> PyResult<Option<String>> {
        self.0
            .page_underlines(index)
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize the separate footnote story and body marker for one page.
    fn page_footnote_json(&self, index: usize) -> PyResult<Option<String>> {
        self.0
            .page_footnote(index)
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize all footnotes on the sheet in reference order.
    fn page_footnotes_json(&self, index: usize) -> PyResult<Option<String>> {
        self.0
            .page_footnotes(index)
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize the logical number label, or return None if the sheet has none.
    fn page_number_label_json(&self, index: usize) -> PyResult<Option<String>> {
        self.0
            .page_number_label(index)
            .map(|label| serde_json::to_string(&label))
            .transpose()
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize the generated gutter rule, or return None if absent.
    fn page_column_separator_json(&self, index: usize) -> PyResult<Option<String>> {
        self.0
            .page_column_separator(index)
            .map(|rule| serde_json::to_string(&rule))
            .transpose()
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize border paint; `"[]"` on an unpainted sheet, None on a missing sheet.
    fn page_borders_json(&self, index: usize) -> PyResult<Option<String>> {
        self.0
            .page_borders(index)
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize body image placements in page-local 1/64 pt. Return `"[]"` if
    /// the zero-based page has no images or None if the page is missing.
    fn page_images_json(&self, index: usize) -> PyResult<Option<String>> {
        self.0
            .page_images(index)
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize solid inline ellipse placements in page-local 1/64 pt.
    fn page_ellipses_json(&self, index: usize) -> PyResult<Option<String>> {
        self.0
            .page_ellipses(index)
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize atomic stacked fraction placements in page-local 1/64 pt.
    fn page_fractions_json(&self, index: usize) -> PyResult<Option<String>> {
        self.0
            .page_fractions(index)
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize standalone chart placement and paint in page-local 1/64 pt.
    fn page_charts_json(&self, index: usize) -> PyResult<Option<String>> {
        self.0
            .page_charts(index)
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize labeled shape placements in page-local 1/64 pt.
    fn page_labeled_shapes_json(&self, index: usize) -> PyResult<Option<String>> {
        self.0
            .page_labeled_shapes(index)
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Serialize inline DrawingML text boxes in page-local 1/64 pt.
    fn page_text_boxes_json(&self, index: usize) -> PyResult<Option<String>> {
        self.0
            .page_text_boxes(index)
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| PyValueError::new_err(e.to_string()))
    }

    /// Copy a supported internal PNG part by name, or return None if absent.
    fn image_png<'py>(&self, py: Python<'py>, part_name: &str) -> Option<Bound<'py, PyBytes>> {
        self.0.image_png(part_name).map(|png| PyBytes::new(py, png))
    }

    /// Copy the original bytes of a supported image, or return None if absent.
    fn image_bytes<'py>(&self, py: Python<'py>, part_name: &str) -> Option<Bound<'py, PyBytes>> {
        self.0
            .image_bytes(part_name)
            .map(|bytes| PyBytes::new(py, bytes))
    }

    /// Copy the browser-compatible paint MIME and payload, independently of the source bytes.
    fn image_paint<'py>(
        &self,
        py: Python<'py>,
        part_name: &str,
    ) -> Option<(&'static str, Bound<'py, PyBytes>)> {
        self.0
            .image_paint(part_name)
            .map(|(mime, bytes)| (mime, PyBytes::new(py, bytes)))
    }

    fn hit_test(&self, page: usize, x: i32, y: i32) -> Option<(usize, u32)> {
        self.0.hit_test(page, x, y)
    }

    fn hit_position(&self, page: usize, x: i32, y: i32) -> Option<Position> {
        self.0.hit_position(page, x, y).map(Position)
    }
    #[pyo3(signature=(paragraph,offset,*,downstream=false,preferred_x=None))]
    fn visual_position(
        &self,
        paragraph: usize,
        offset: u32,
        downstream: bool,
        preferred_x: Option<i32>,
    ) -> Option<Position> {
        self.0
            .visual_position(
                TextPoint { paragraph, offset },
                if downstream {
                    Affinity::Downstream
                } else {
                    Affinity::Upstream
                },
                preferred_x,
            )
            .map(Position)
    }
    fn move_caret(&self, position: &Position, direction: &str) -> PyResult<Option<Position>> {
        use CaretMove::*;
        let motion = match direction {
            "left" => Left,
            "right" => Right,
            "up" => Up,
            "down" => Down,
            "line_start" => LineStart,
            "line_end" => LineEnd,
            _ => {
                return Err(PyValueError::new_err(
                    "expected left, right, up, down, line_start or line_end",
                ));
            }
        };
        Ok(self.0.move_caret(&position.0, motion).map(Position))
    }

    #[pyo3(signature = (paragraph, offset, *, downstream=false))]
    fn caret_box(
        &self,
        paragraph: usize,
        offset: u32,
        downstream: bool,
    ) -> Option<crate::CaretBox> {
        self.0
            .caret_box(
                TextPoint { paragraph, offset },
                if downstream {
                    Affinity::Downstream
                } else {
                    Affinity::Upstream
                },
            )
            .map(Into::into)
    }

    fn selection_rects(
        &self,
        anchor: (usize, u32),
        focus: (usize, u32),
    ) -> Option<Vec<crate::SelectionRect>> {
        let point = |(paragraph, offset)| TextPoint { paragraph, offset };
        self.0
            .selection_rects(point(anchor), point(focus))
            .map(|rows| rows.into_iter().map(Into::into).collect())
    }

    #[getter]
    fn reuse(&self) -> (usize, usize, usize) {
        let r = self.0.layout.reuse;
        (r.shaped_hits, r.line_hits, r.page_hits)
    }
}

#[pyclass(name = "LayoutSnapshot", module = "rocx_layout", frozen)]
struct Snapshot(LayoutSnapshot);

#[pymethods]
impl Snapshot {
    #[getter]
    fn page_count(&self) -> usize {
        self.0.pages.len()
    }

    /// Page placements paired with line geometry, including line and glyph sizes in 1/64 pt.
    fn page_json(&self, index: usize) -> PyResult<String> {
        let page = self
            .0
            .pages
            .get(index)
            .ok_or_else(|| PyIndexError::new_err("unknown page"))?;
        let rows: Vec<_> = page
            .lines
            .iter()
            .map(|p| (p, &self.0.paragraphs[p.paragraph][p.line]))
            .collect();
        serde_json::to_string(&rows).map_err(|e| PyValueError::new_err(e.to_string()))
    }

    fn hit_row(&self, page: usize, row: usize, x: i32) -> Option<(usize, u32)> {
        self.0.hit_row(page, row, x)
    }

    #[getter]
    fn reuse(&self) -> (usize, usize, usize) {
        let r = self.0.reuse;
        (r.shaped_hits, r.line_hits, r.page_hits)
    }
}

#[pyclass(module = "rocx_layout", frozen)]
struct PageMetrics(kernel::PageMetrics);

#[pymethods]
impl PageMetrics {
    /// Zero-based section index.
    #[getter]
    fn section(&self) -> usize {
        self.0.section
    }
    #[getter]
    fn spec(&self) -> Spec {
        self.0.spec.into()
    }
}

// Python value records mirror the small immutable geometry/telemetry records;
// the native kernel has no extension-module dependency or build flags.
macro_rules! record {
    ($name:ident {$($field:ident:$ty:ty),+}) => {
        #[pyclass(module="rocx_layout",frozen,get_all)]
        struct $name { $( $field:$ty, )+ }
        impl From<kernel::$name> for $name {
            fn from(value:kernel::$name)->Self { Self { $($field:value.$field,)+ } }
        }
    };
}
record!(CaretBox {
    page: usize,
    row: usize,
    x: i32,
    top: i32,
    bottom: i32
});
record!(SelectionRect {
    page: usize,
    row: usize,
    left: i32,
    right: i32,
    top: i32,
    bottom: i32
});
record!(CacheStats {
    paragraphs: usize,
    wrap_variants: usize,
    estimated_bytes: usize,
    budget_bytes: usize
});

#[pymodule]
fn rocx_layout(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Session>()?;
    m.add_class::<Snapshot>()?;
    m.add_class::<Spec>()?;
    m.add_class::<Physical>()?;
    m.add_class::<Opened>()?;
    m.add_class::<Sectioned>()?;
    m.add_class::<Working>()?;
    m.add_class::<Position>()?;
    m.add_class::<PageMetrics>()?;
    m.add_class::<crate::CaretBox>()?;
    m.add_class::<crate::SelectionRect>()?;
    m.add_class::<crate::CacheStats>()?;
    m.add_function(wrap_pyfunction!(plain_section, m)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_table_rows_json_serializes_cell_geometry_and_distinguishes_missing_pages() {
        let mut session = Session::new(
            include_bytes!("../../tests/fonts/DejaVuSans-subset.ttf").to_vec(),
            768,
            1 << 20,
        )
        .unwrap();
        let geometry = session
            .open_sized_section_pages(include_bytes!(
                "../../tests/fixtures/physical-fixed-grid-table.docx"
            ))
            .unwrap()
            .geometry()
            .unwrap();
        assert_eq!(
            geometry.page_table_rows_json(0).unwrap().as_deref(),
            Some("[]")
        );
        assert_eq!(
            geometry
                .page_table_rows_json(geometry.page_count())
                .unwrap(),
            None
        );

        let page = geometry.page_table_rows_json(1).unwrap().unwrap();
        let rows: Vec<serde_json::Value> = serde_json::from_str(&page).unwrap();
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row["body_index"], 1);
        assert_eq!(row["row"], 0);
        let cells = row["cells"].as_array().unwrap();
        assert_eq!(cells.len(), 2);
        let placements = cells[0]["rows"].as_array().unwrap();
        let lines = cells[0]["lines"].as_array().unwrap();
        assert_eq!(placements.len(), 2);
        assert_eq!(lines.len(), placements.len());
        for (index, placement) in placements.iter().enumerate() {
            assert_eq!(placement["paragraph"], 0);
            assert_eq!(placement["line"], index);
            assert_eq!(lines[index]["font_size"], 768);
            assert_eq!(lines[index]["glyphs"][0]["font_size"], 768);
        }
    }

    #[test]
    fn page_list_labels_json_distinguishes_empty_and_missing_pages() {
        let mut session = Session::new(
            include_bytes!("../../tests/fonts/DejaVuSans-subset.ttf").to_vec(),
            768,
            1 << 20,
        )
        .unwrap();
        let geometry = session
            .layout_pages(
                vec!["A".into()],
                &Spec::new(10_000, 10_000, 0, 0, 0, 0, 0, 0),
            )
            .unwrap();
        assert_eq!(
            geometry.page_list_labels_json(0).unwrap().as_deref(),
            Some("[]")
        );
        assert_eq!(
            geometry
                .page_list_labels_json(geometry.page_count())
                .unwrap(),
            None
        );
    }

    #[test]
    fn page_list_labels_json_keeps_labels_separate_from_body_rows() {
        let mut session = Session::new(
            include_bytes!("../../tests/fonts/DejaVuSans-subset.ttf").to_vec(),
            768,
            1 << 20,
        )
        .unwrap();
        let geometry = session
            .open_sized_section_pages(include_bytes!(
                "../../tests/fixtures/physical-decimal-lists.docx"
            ))
            .unwrap()
            .geometry()
            .unwrap();
        let mut found = Vec::new();
        for index in 0..geometry.page_count() {
            let labels: Vec<serde_json::Value> =
                serde_json::from_str(&geometry.page_list_labels_json(index).unwrap().unwrap())
                    .unwrap();
            let body: Vec<(serde_json::Value, serde_json::Value)> =
                serde_json::from_str(&geometry.page_json(index).unwrap()).unwrap();
            for label in labels {
                let (row, _) = body
                    .iter()
                    .find(|(row, _)| row["paragraph"] == label["paragraph"] && row["line"] == 0)
                    .unwrap();
                assert_eq!(label["baseline"], row["baseline"]);
                assert!(label["x"].as_i64().unwrap() < row["x"].as_i64().unwrap());
                let glyphs = label["glyphs"].as_array().unwrap();
                assert!(!glyphs.is_empty());
                for glyph in glyphs {
                    assert_eq!(glyph["font_size"], 768);
                    assert!(glyph["cluster"].as_u64().unwrap() < 2);
                }
                found.push((
                    label["paragraph"].as_u64().unwrap(),
                    label["text"].as_str().unwrap().to_owned(),
                ));
            }
        }
        assert_eq!(
            found,
            [(1, "1."), (3, "2."), (4, "1."), (5, "3."), (6, "2.")].map(|(p, t)| (p, t.to_owned()))
        );
    }

    #[test]
    fn literal_bullet_labels_repaint_without_changing_body_json() {
        let mut session = Session::new(
            include_bytes!("../../tests/fonts/DejaVuSans-subset.ttf").to_vec(),
            768,
            1 << 20,
        )
        .unwrap();
        let decimal = session
            .open_sized_section_pages(include_bytes!(
                "../../tests/fixtures/physical-decimal-lists.docx"
            ))
            .unwrap()
            .geometry()
            .unwrap();
        let bullets = session
            .open_sized_section_pages(include_bytes!(
                "../../tests/fixtures/physical-bullet-lists.docx"
            ))
            .unwrap()
            .geometry()
            .unwrap();
        assert_eq!(bullets.reuse().2, bullets.page_count());
        let mut count = 0;
        for page in 0..bullets.page_count() {
            assert_eq!(
                bullets.page_json(page).unwrap(),
                decimal.page_json(page).unwrap()
            );
            let paint: Vec<serde_json::Value> =
                serde_json::from_str(&bullets.page_list_labels_json(page).unwrap().unwrap())
                    .unwrap();
            for label in paint {
                assert_eq!(label["text"], "•");
                let x = label["x"].as_i64().unwrap() as i32;
                let y = label["baseline"].as_i64().unwrap() as i32;
                assert_eq!(bullets.hit_test(page, x, y), None);
                count += 1;
            }
        }
        assert_eq!(count, 5);
    }

    #[test]
    fn page_story_json_reports_repeated_and_inherited_geometry() {
        let mut session = Session::new(
            include_bytes!("../../tests/fonts/DejaVuSans-subset.ttf").to_vec(),
            768,
            1 << 20,
        )
        .unwrap();
        let opened = session
            .open_sized_section_pages(include_bytes!(
                "../../tests/fixtures/physical-default-page-stories.docx"
            ))
            .unwrap();
        let geometry = opened.geometry().unwrap();
        let story = |index, kind| {
            let json = geometry.page_story_json(index, kind).unwrap().unwrap();
            serde_json::from_str::<serde_json::Value>(&json).unwrap()
        };
        for (index, header_rows) in [(0, 2), (1, 2), (2, 1)] {
            for (kind, rows) in [("header", header_rows), ("footer", 1)] {
                let value = story(index, kind);
                assert_eq!(value["part_name"], format!("word/{kind}1.xml"));
                assert_eq!(value["inherited"], index == 2);
                assert_eq!(value["rows"].as_array().unwrap().len(), rows);
                assert_eq!(value["layout"]["pages"].as_array().unwrap().len(), 1);
                assert_eq!(value["rows"][0]["paragraph"], 0);
                assert_eq!(value["rows"][0]["line"], 0);
            }
        }
        assert!(geometry.page_story_json(3, "header").unwrap().is_none());
        assert!(geometry.page_story_json(0, "default").is_err());

        let without_stories = session
            .open_sized_section_pages(include_bytes!(
                "../../tests/fixtures/physical-next-page-sections.docx"
            ))
            .unwrap()
            .geometry()
            .unwrap();
        assert_eq!(without_stories.page_story_json(0, "footer").unwrap(), None);
    }
}
