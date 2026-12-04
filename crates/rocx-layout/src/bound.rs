//! Keep click-to-edit operations bound to the same immutable DOCX that
//! supplied the displayed text. A successful preview produces a new document.
use rocx::editor::layout_bridge;
use rocx::editor::{BodyBlock, EditBatch, ImportedDocument, TextInsertion, TextRangeEdit};
use std::sync::Arc;

use crate::{
    Affinity, FlowStyle, LayoutSession, PageSpec, ParagraphSize, PhysicalSnapshot, SizeSpan,
    TextPoint, VisualPosition, import::Projection,
};

mod working_text;

/// Geometry and source for one opening of an imported package. Cloning the
/// geometry does not reopen the DOCX or transfer its edit anchors.
pub struct OpenedPages {
    bound: BoundPages,
    spec: PageSpec,
}

/// One source-bound opening with per-page section geometry instead of a
/// document-wide page specification.
pub struct SectionedPages(BoundPages);

struct BoundPages {
    field_paragraphs: Vec<(usize, layout_bridge::StoredInlineKind)>,
    control_paragraphs: Vec<usize>,
    revision_paragraphs: Vec<usize>,
    page_break_paragraphs: Vec<usize>,
    source: ImportedDocument,
    geometry: Arc<PhysicalSnapshot>,
}

/// One editable paragraph layered over an immutable DOCX. Geometry snapshots
/// can outlive the draft; they cannot target newer edits or exports.
pub struct WorkingPages {
    source_bytes: Vec<u8>,
    source: ImportedDocument,
    session_owner: Arc<()>,
    paragraph: usize,
    original: String,
    text: Vec<String>,
    styles: Vec<FlowStyle>,
    sizes: Vec<ParagraphSize>,
    draft_size: Option<i32>,
    spec: PageSpec,
    geometry: Arc<PhysicalSnapshot>,
}

impl LayoutSession {
    /// Open a single-paragraph draft bound to this layout session and DOCX.
    pub fn open_working_pages(
        &mut self,
        bytes: &[u8],
        paragraph: usize,
    ) -> Result<WorkingPages, String> {
        self.open_working_profile(bytes, paragraph, false)
    }

    /// Open one draft paragraph in the guarded size-aware DOCX profile.
    pub fn open_sized_working_pages(
        &mut self,
        bytes: &[u8],
        paragraph: usize,
    ) -> Result<WorkingPages, String> {
        self.open_working_profile(bytes, paragraph, true)
    }

    fn open_working_profile(
        &mut self,
        bytes: &[u8],
        paragraph: usize,
        sized: bool,
    ) -> Result<WorkingPages, String> {
        let source = ImportedDocument::open(bytes).map_err(|e| e.to_string())?;
        let Projection {
            text,
            page: spec,
            styles,
            sizes,
            draft_sizes,
            ..
        } = self.project(&source, sized)?;
        let Some(BodyBlock::Paragraph(target)) = source.body().get(paragraph) else {
            return Err("source paragraph not found".into());
        };
        let original =
            layout_bridge::working_text(&source, &target.anchor).map_err(|e| e.to_string())?;
        if text.get(paragraph) != Some(&original) {
            return Err("source paragraph differs from its layout projection".into());
        }
        let geometry = Arc::new(self.layout_bound_pages(&text, spec, &styles, &sizes)?);
        Ok(WorkingPages {
            source_bytes: bytes.to_vec(),
            source,
            session_owner: Arc::clone(&self.owner),
            paragraph,
            original,
            text,
            styles,
            sizes,
            draft_size: draft_sizes.get(paragraph).copied(),
            spec,
            geometry,
        })
    }

    /// Open a supported DOCX with its direct paragraph alignment and spacing.
    pub fn open_pages(&mut self, bytes: &[u8]) -> Result<OpenedPages, String> {
        self.open_profile(bytes, false)
    }

    /// Open a supported DOCX using inherited and direct Latin font sizes and
    /// explicit direct automatic line spacing of at least one single line.
    pub fn open_sized_pages(&mut self, bytes: &[u8]) -> Result<OpenedPages, String> {
        self.open_profile(bytes, true)
    }

    /// Open a guarded single-section DOCX whose paragraphs each use one
    /// effective face from the session's direct font catalog.
    pub fn open_direct_font_pages(&mut self, bytes: &[u8]) -> Result<OpenedPages, String> {
        let (bound, spec) = self.open_direct_font_profile(bytes, false)?;
        Ok(OpenedPages { bound, spec })
    }

    /// Open ordinary body paragraphs across guarded NextPage sections using
    /// one effective Latin face per paragraph from the session's two-face catalog.
    /// Guarded inherited body spacing uses that face's natural row advance.
    /// Read-only header/footer variants use the same effective page selector
    /// as the sized sectioned profile, but must resolve to the primary face
    /// without inherited spacing.
    /// For printable ASCII, the guarded inherited language tuple applies
    /// explicit English shaping to both body and margins.
    /// The guarded inherited minor-Latin theme tuple requires an exact
    /// family match in the supplied static regular face's bytes.
    pub fn open_direct_font_section_pages(
        &mut self,
        bytes: &[u8],
    ) -> Result<SectionedPages, String> {
        self.open_direct_font_profile(bytes, true)
            .map(|(bound, _)| SectionedPages(bound))
    }

    fn open_direct_font_profile(
        &mut self,
        bytes: &[u8],
        sectioned: bool,
    ) -> Result<(BoundPages, PageSpec), String> {
        let (primary, alternate) = self
            .direct_font_names()
            .ok_or("direct font opening requires a two-face catalog")?;
        let source = ImportedDocument::open(bytes).map_err(|e| e.to_string())?;
        let Projection {
            text,
            page: spec,
            sections,
            styles,
            sizes,
            face_slots,
            page_break_paragraphs,
            story_margins,
            even_page_stories,
            ..
        } = crate::import::section_direct_font_flow(
            &source,
            self.size,
            primary,
            alternate,
            self.theme_verified_slots(),
            sectioned,
        )?;
        let geometry = Arc::new(if sectioned {
            let stories = self.prepare_page_stories(
                &source,
                &sections,
                &story_margins,
                even_page_stories,
                true,
            )?;
            let mut geometry = self.layout_sectioned_direct_font_pages(
                &text,
                &sections,
                &styles,
                &sizes,
                &face_slots,
            )?;
            geometry.stories = stories;
            geometry
        } else {
            self.layout_direct_font_pages(&text, spec, &styles, &sizes, &face_slots)?
        });
        Ok((
            BoundPages {
                source,
                geometry,
                field_paragraphs: Vec::new(),
                control_paragraphs: Vec::new(),
                revision_paragraphs: Vec::new(),
                page_break_paragraphs,
            },
            spec,
        ))
    }

    /// Open a one-section DOCX with one locked single-line inline plain-text
    /// control. Only its cached run may select bold. The entire control
    /// paragraph is selectable but read-only. Requires `with_weight_pair`.
    pub fn open_weight_pair_section_pages(
        &mut self,
        bytes: &[u8],
    ) -> Result<SectionedPages, String> {
        if self.weight_pair_bold.is_none() {
            return Err("locked control opening requires the pinned weight-pair session".into());
        }
        let source = ImportedDocument::open(bytes).map_err(|e| e.to_string())?;
        let flow = layout_bridge::resolve_locked_weight_control_flow(&source)
            .map_err(|e| e.to_string())?;
        let page = crate::import::weight_pair_page(&source, "locked control")?;
        let geometry = Arc::new(self.layout_locked_weight_control(&flow, page)?);
        Ok(SectionedPages(BoundPages {
            source,
            geometry,
            field_paragraphs: Vec::new(),
            control_paragraphs: vec![flow.control_paragraph],
            revision_paragraphs: flow.revision_paragraphs,
            page_break_paragraphs: Vec::new(),
        }))
    }

    /// Open one explicitly weighted run, with or without a direct bold
    /// format revision. Uses current weight only; the tracked paragraph
    /// is selectable but read-only. Requires `with_weight_pair`.
    pub fn open_weight_pair_format_revision_pages(
        &mut self,
        bytes: &[u8],
    ) -> Result<SectionedPages, String> {
        if self.weight_pair_bold.is_none() {
            return Err("format revision opening requires the pinned weight-pair session".into());
        }
        let source = ImportedDocument::open(bytes).map_err(|e| e.to_string())?;
        let flow = layout_bridge::resolve_format_weight_flow(&source).map_err(|e| e.to_string())?;
        let spec = crate::import::weight_pair_page(&source, "format revision")?;
        let geometry = Arc::new(self.layout_weighted_body(
            &flow.text,
            flow.weight_paragraph,
            flow.bold_range.as_ref(),
            spec,
            None,
            None,
        )?);
        Ok(SectionedPages(BoundPages {
            source,
            geometry,
            field_paragraphs: Vec::new(),
            control_paragraphs: Vec::new(),
            revision_paragraphs: if flow.tracked {
                vec![flow.weight_paragraph]
            } else {
                Vec::new()
            },
            page_break_paragraphs: Vec::new(),
        }))
    }

    /// Open one fixed-grid, read-only table with optional direct bold text in
    /// its cells. Cell text is not addressable as a body caret or edit range.
    /// Requires `with_weight_pair`; ordinary body paragraphs remain regular.
    pub fn open_weight_pair_table_pages(&mut self, bytes: &[u8]) -> Result<SectionedPages, String> {
        if self.weight_pair_bold.is_none() {
            return Err("weighted table opening requires the pinned weight-pair session".into());
        }
        let source = ImportedDocument::open(bytes).map_err(|e| e.to_string())?;
        let flow =
            layout_bridge::resolve_weighted_table_flow(&source).map_err(|e| e.to_string())?;
        let (sections, margins) = crate::import::weighted_table_sections(&source)?;
        let stories =
            self.prepare_page_stories(&source, &sections, &margins, flow.even_page_stories, true)?;
        let table = crate::import::project_weighted_table(flow.table, flow.cells)?;
        let sizes: Vec<_> = flow
            .languages
            .into_iter()
            .map(|language| ParagraphSize {
                language,
                ..ParagraphSize::uniform(12 * 64)
            })
            .collect();
        let styles = flow
            .centered
            .into_iter()
            .zip(flow.spacing)
            .map(|(center, spacing)| {
                let mut style = FlowStyle {
                    align: if center {
                        crate::FlowAlign::Center
                    } else {
                        crate::FlowAlign::Left
                    },
                    ..FlowStyle::default()
                };
                crate::import::apply_resolved_spacing(&mut style, spacing)?;
                Ok(style)
            })
            .collect::<Result<Vec<_>, String>>()?;
        let mut geometry =
            self.layout_sectioned_table_pages(&flow.text, &sections, &styles, &sizes, &[table])?;
        geometry.stories = stories;
        Ok(SectionedPages(BoundPages {
            source,
            geometry: Arc::new(geometry),
            field_paragraphs: Vec::new(),
            control_paragraphs: Vec::new(),
            revision_paragraphs: Vec::new(),
            page_break_paragraphs: Vec::new(),
        }))
    }

    fn open_profile(&mut self, bytes: &[u8], sized: bool) -> Result<OpenedPages, String> {
        let source = ImportedDocument::open(bytes).map_err(|e| e.to_string())?;
        let Projection {
            text,
            page: spec,
            styles,
            sizes,
            ..
        } = self.project(&source, sized)?;
        let geometry = Arc::new(self.layout_bound_pages(&text, spec, &styles, &sizes)?);
        Ok(OpenedPages {
            spec,
            bound: BoundPages {
                source,
                geometry,
                field_paragraphs: Vec::new(),
                control_paragraphs: Vec::new(),
                revision_paragraphs: Vec::new(),
                page_break_paragraphs: Vec::new(),
            },
        })
    }

    /// Open guarded sectioned DOCX body flow with resolved Latin sizes.
    /// Guarded fixed-grid body tables and atomic inline pictures are read-only
    /// and retain their body slots.
    /// Eligible body rows support direct left, center, and right tab stops
    /// without leaders, fallback stops, or soft wrapping.
    /// Direct `both` alignment on ordinary Latin body paragraphs expands
    /// interior spaces on soft wraps only, without changing scalar offsets.
    /// The guarded inherited-spacing subset is separate: ordinary body text
    /// and hard line breaks can consume before/after twips and explicit auto
    /// line height from document defaults and the selected paragraph style.
    /// A separate guarded single-column profile exposes gutter line numbers
    /// via [`PhysicalSnapshot::page_line_numbers`] and excludes justification.
    /// Use [`PhysicalSnapshot::page_metrics`] to size each sheet independently.
    pub fn open_sized_section_pages(&mut self, bytes: &[u8]) -> Result<SectionedPages, String> {
        let source = ImportedDocument::open(bytes).map_err(|e| e.to_string())?;
        let Projection {
            text,
            sections,
            section_numbering,
            line_numbering,
            page_borders,
            mut styles,
            sizes,
            story_margins,
            even_page_stories,
            tables,
            colors,
            underlines,
            tab_stops,
            field_paragraphs,
            control_paragraphs,
            revision_paragraphs,
            page_break_paragraphs,
            links,
            bookmarks,
            bookmark_links,
            comment_ranges,
            images,
            footnotes,
            ..
        } = crate::import::sectioned_flow(&source, self.size, &self.font)?;
        let list_labels = self.prepare_list_labels(&source, &mut styles, &sizes)?;
        let stories = self.prepare_page_stories(
            &source,
            &sections,
            &story_margins,
            even_page_stories,
            false,
        )?;
        if line_numbering.is_some()
            && (!stories.is_empty() || list_labels.iter().any(Option::is_some))
        {
            return Err("line numbering with margin stories or lists is unsupported".into());
        }
        let borders = crate::page_borders::prepare(&sections, page_borders, &stories)?;
        let mut geometry = self.layout_sectioned_asset_pages(
            &text,
            &sections,
            &styles,
            &sizes,
            crate::physical::SectionAssets {
                footnotes: &footnotes,
                tab_stops: &tab_stops,
                tables: &tables,
                images: &images,
                paint: crate::hyperlinks::BodyPaint {
                    colors: &colors,
                    underlines: &underlines,
                    links: &links,
                },
            },
        )?;
        geometry.set_bookmarks(bookmarks)?;
        geometry.set_bookmark_links(bookmark_links)?;
        geometry.set_comment_ranges(comment_ranges)?;
        geometry.set_page_numbering(&section_numbering)?;
        geometry.stories = stories;
        geometry.place_page_borders(&borders);
        geometry.place_list_labels(&list_labels, self)?;
        if let Some(numbering) = line_numbering {
            self.place_line_numbers(&mut geometry, &numbering)?;
        }
        Ok(SectionedPages(BoundPages {
            source,
            geometry: Arc::new(geometry),
            field_paragraphs,
            control_paragraphs,
            revision_paragraphs,
            page_break_paragraphs,
        }))
    }

    fn project(&self, doc: &ImportedDocument, sized: bool) -> Result<Projection, String> {
        if sized {
            crate::import::section_sized_flow(doc, self.size)
        } else {
            let (text, page, styles) = crate::import::section_flow(doc)?;
            Ok(Projection {
                text,
                page,
                styles,
                sizes: Vec::new(),
                face_slots: Vec::new(),
                draft_sizes: Vec::new(),
                sections: Vec::new(),
                section_numbering: Vec::new(),
                line_numbering: None,
                page_borders: Vec::new(),
                story_margins: Vec::new(),
                even_page_stories: false,
                tables: Vec::new(),
                colors: Vec::new(),
                underlines: Vec::new(),
                tab_stops: Vec::new(),
                field_paragraphs: Vec::new(),
                control_paragraphs: Vec::new(),
                revision_paragraphs: Vec::new(),
                page_break_paragraphs: Vec::new(),
                links: Vec::new(),
                bookmarks: Vec::new(),
                bookmark_links: Vec::new(),
                comment_ranges: Vec::new(),
                images: Vec::new(),
                footnotes: Vec::new(),
            })
        }
    }

    fn layout_bound_pages(
        &mut self,
        text: &[String],
        spec: PageSpec,
        styles: &[FlowStyle],
        sizes: &[ParagraphSize],
    ) -> Result<PhysicalSnapshot, String> {
        if sizes.is_empty() {
            self.layout_flow_pages(text, spec, styles)
        } else {
            self.layout_sized_pages(text, spec, styles, sizes)
        }
    }
}

impl WorkingPages {
    pub fn geometry(&self) -> &Arc<PhysicalSnapshot> {
        &self.geometry
    }
    pub fn spec(&self) -> PageSpec {
        self.spec
    }
    pub fn paragraph(&self) -> usize {
        self.paragraph
    }

    /// The guarded body text in source paragraph order at this draft revision.
    /// Includes empty paragraphs and authored line breaks, never layout wraps.
    pub fn source_paragraphs(&self, current: &PhysicalSnapshot) -> Result<&[String], String> {
        self.check_geometry(current)?;
        Ok(&self.text)
    }

    fn check_session(&self, session: &LayoutSession) -> Result<(), String> {
        if !Arc::ptr_eq(&self.session_owner, &session.owner) {
            return Err("draft belongs to another layout session".into());
        }
        Ok(())
    }

    fn check_geometry(&self, current: &PhysicalSnapshot) -> Result<(), String> {
        if !Arc::ptr_eq(&self.geometry.owner, &current.owner) {
            return Err("stale or foreign draft geometry".into());
        }
        Ok(())
    }

    fn reflow_candidate<T>(
        &mut self,
        session: &mut LayoutSession,
        candidate: String,
        accept: impl FnOnce(&PhysicalSnapshot) -> Result<T, String>,
    ) -> Result<T, String> {
        let previous_spans = if let Some(size) = self.draft_size {
            let profile = &mut self.sizes[self.paragraph];
            let end = u32::try_from(candidate.chars().count()).map_err(|_| "too many scalars")?;
            let spans = if end > 0 && size != profile.default {
                vec![SizeSpan { end, size }]
            } else {
                Vec::new()
            };
            Some(std::mem::replace(&mut profile.spans, spans))
        } else {
            None
        };
        let previous = std::mem::replace(&mut self.text[self.paragraph], candidate);
        match session
            .reflow_working_pages(
                &self.text,
                self.spec,
                &self.styles,
                &self.sizes,
                &self.geometry,
                self.paragraph,
            )
            .and_then(|geometry| accept(&geometry).map(|value| (geometry, value)))
        {
            Ok((geometry, value)) => {
                self.geometry = Arc::new(geometry);
                Ok(value)
            }
            Err(error) => {
                self.text[self.paragraph] = previous;
                if let Some(spans) = previous_spans {
                    self.sizes[self.paragraph].spans = spans;
                }
                Err(error)
            }
        }
    }

    /// Splice current scalar caret stops and reflow without touching the DOCX.
    /// The returned caret belongs to the new geometry. `None` is a no-op.
    pub fn apply(
        &mut self,
        session: &mut LayoutSession,
        anchor: &VisualPosition,
        focus: &VisualPosition,
        text: &str,
    ) -> Result<Option<VisualPosition>, String> {
        self.check_session(session)?;
        for position in [anchor, focus] {
            if !self.geometry.owns_position(position) {
                return Err("stale or foreign draft position".into());
            }
            if position.point.paragraph != self.paragraph {
                return Err("selection must stay in the draft paragraph".into());
            }
            if self
                .geometry
                .caret_box(position.point, position.affinity)
                .is_none()
            {
                return Err("selection endpoint is not a caret stop".into());
            }
        }
        layout_bridge::validate_working_text(text).map_err(|e| e.to_string())?;
        let a = anchor.point.offset;
        let b = focus.point.offset;
        let (start, end) = (a.min(b), a.max(b));
        let candidate =
            working_text::replace_scalar_range(&self.text[self.paragraph], start, end, text)?;
        if candidate == self.text[self.paragraph] {
            return Ok(None);
        }
        let offset = u32::try_from(text.chars().count())
            .ok()
            .and_then(|count| start.checked_add(count))
            .ok_or("draft caret offset overflow")?;
        let paragraph = self.paragraph;
        self.reflow_candidate(session, candidate, |geometry| {
            let offset = geometry.layout.paragraphs[paragraph]
                .iter()
                .flat_map(|line| &line.carets)
                .find(|stop| stop.offset >= offset)
                .ok_or("no caret after draft edit")?
                .offset;
            geometry
                .visual_position(TextPoint { paragraph, offset }, Affinity::Downstream, None)
                .map(Some)
                .ok_or_else(|| "no visual caret after draft edit".into())
        })
    }

    /// Restore the original paragraph with fresh geometry and caret ownership.
    pub fn cancel(
        &mut self,
        session: &mut LayoutSession,
        current: &PhysicalSnapshot,
    ) -> Result<(), String> {
        self.check_session(session)?;
        self.check_geometry(current)?;
        self.reflow_candidate(session, self.original.clone(), |_| Ok(()))
    }

    /// Export from the immutable source, without rebasing or changing the draft.
    pub fn export_docx(&self, current: &PhysicalSnapshot) -> Result<Vec<u8>, String> {
        self.check_geometry(current)?;
        let Some((start, end, text)) =
            working_text::changed_span(&self.original, &self.text[self.paragraph])
        else {
            return Ok(self.source_bytes.clone());
        };
        let Some(BodyBlock::Paragraph(source)) = self.source.body().get(self.paragraph) else {
            return Err("source paragraph not found".into());
        };
        let target = source.anchor.clone();
        let preview = if start == end {
            self.source.preview_edits(EditBatch {
                text_insertions: &[TextInsertion {
                    target,
                    position: start,
                    text: text.into(),
                }],
                ..Default::default()
            })
        } else {
            self.source.preview_edits(EditBatch {
                ranges: &[TextRangeEdit {
                    target,
                    start,
                    end,
                    text: text.into(),
                }],
                ..Default::default()
            })
        };
        preview.and_then(|p| p.to_docx()).map_err(|e| e.to_string())
    }
}

impl OpenedPages {
    pub fn spec(&self) -> PageSpec {
        self.spec
    }
    pub fn geometry(&self) -> &Arc<PhysicalSnapshot> {
        &self.bound.geometry
    }

    /// Produce DOCX bytes by inserting at a hit on this specific snapshot.
    /// The underlying editor checks whether this paragraph is editable.
    /// This one-shot preview validates the native edit, not whether the
    /// result still meets this layout profile. Use a working draft to
    /// require successful reflow before accepting an edit.
    pub fn preview_insert(
        &self,
        page: usize,
        x: i32,
        y: i32,
        text: &str,
    ) -> Result<Vec<u8>, String> {
        self.bound.preview_insert(page, x, y, text)
    }

    /// Replace or delete a selection within one editable paragraph. Endpoints
    /// count source scalars and must be valid visual caret stops.
    /// Like [`Self::preview_insert`], this does not validate the result's layout.
    pub fn preview_replace(
        &self,
        anchor: TextPoint,
        focus: TextPoint,
        text: &str,
    ) -> Result<Vec<u8>, String> {
        self.bound.preview_replace(anchor, focus, text)
    }
}

impl SectionedPages {
    pub fn geometry(&self) -> &Arc<PhysicalSnapshot> {
        &self.0.geometry
    }

    /// Native insertion preview at a page-local hit in this opening.
    pub fn preview_insert(
        &self,
        page: usize,
        x: i32,
        y: i32,
        text: &str,
    ) -> Result<Vec<u8>, String> {
        self.0.preview_insert(page, x, y, text)
    }

    /// Native replacement or deletion preview in one source paragraph.
    pub fn preview_replace(
        &self,
        anchor: TextPoint,
        focus: TextPoint,
        text: &str,
    ) -> Result<Vec<u8>, String> {
        self.0.preview_replace(anchor, focus, text)
    }
}

impl BoundPages {
    fn ensure_editable_paragraph(&self, paragraph: usize) -> Result<(), String> {
        if self.geometry.images.floating_box_anchor == Some(paragraph) {
            return Err(
                "floating text box anchor paragraphs are read-only in this layout profile".into(),
            );
        }
        if self.page_break_paragraphs.binary_search(&paragraph).is_ok() {
            return Err("inline page-break paragraphs are read-only in this layout profile".into());
        }
        if self.geometry.has_footnote_reference(paragraph) {
            return Err(
                "footnote reference paragraphs are read-only in this layout profile".into(),
            );
        }
        if self.geometry.has_hyperlink(paragraph) || self.geometry.has_bookmark_link(paragraph) {
            return Err("hyperlink paragraphs are read-only in this layout profile".into());
        }
        if self.geometry.has_bookmark(paragraph) {
            return Err("bookmark paragraphs are read-only in this layout profile".into());
        }
        if self.geometry.comment_ranges().iter().any(|range| {
            (range.paragraph..=range.end_paragraph.unwrap_or(range.paragraph)).contains(&paragraph)
        }) {
            return Err("comment paragraphs are read-only in this layout profile".into());
        }
        if let Ok(slot) = self
            .field_paragraphs
            .binary_search_by_key(&paragraph, |&(index, _)| index)
        {
            let kind = match self.field_paragraphs[slot].1 {
                layout_bridge::StoredInlineKind::ComplexField { .. } => "complex",
                _ => "simple",
            };
            return Err(format!(
                "{kind} field paragraphs are read-only in this layout profile"
            ));
        }
        if self.control_paragraphs.binary_search(&paragraph).is_ok() {
            return Err("content control paragraphs are read-only in this layout profile".into());
        }
        if self.revision_paragraphs.binary_search(&paragraph).is_ok() {
            return Err("tracked revision paragraphs are read-only in this layout profile".into());
        }
        Ok(())
    }

    fn preview_insert(&self, page: usize, x: i32, y: i32, text: &str) -> Result<Vec<u8>, String> {
        let (index, offset) = self
            .geometry
            .hit_test(page, x, y)
            .ok_or("no text at page point")?;
        self.ensure_editable_paragraph(index)?;
        let Some(BodyBlock::Paragraph(p)) = self.source.body().get(index) else {
            return Err("source paragraph not found".into());
        };
        let operation = TextInsertion {
            target: p.anchor.clone(),
            position: offset as usize,
            text: text.to_owned(),
        };
        self.source
            .preview_edits(EditBatch {
                text_insertions: std::slice::from_ref(&operation),
                ..Default::default()
            })
            .and_then(|preview| preview.to_docx())
            .map_err(|e| e.to_string())
    }

    fn preview_replace(
        &self,
        anchor: TextPoint,
        focus: TextPoint,
        text: &str,
    ) -> Result<Vec<u8>, String> {
        if anchor.paragraph != focus.paragraph || anchor == focus {
            return Err("expected a nonempty selection in one paragraph".into());
        }
        let (start, end) = if anchor < focus {
            (anchor, focus)
        } else {
            (focus, anchor)
        };
        self.ensure_editable_paragraph(start.paragraph)?;
        for endpoint in [start, end] {
            self.geometry
                .caret_box(endpoint, Affinity::Upstream)
                .ok_or("selection endpoint is not a caret stop")?;
        }
        let Some(BodyBlock::Paragraph(p)) = self.source.body().get(start.paragraph) else {
            return Err("source paragraph not found".into());
        };
        let operation = TextRangeEdit {
            target: p.anchor.clone(),
            start: start.offset as usize,
            end: end.offset as usize,
            text: text.to_owned(),
        };
        self.source
            .preview_edits(EditBatch {
                ranges: std::slice::from_ref(&operation),
                ..Default::default()
            })
            .and_then(|preview| preview.to_docx())
            .map_err(|e| e.to_string())
    }
}
