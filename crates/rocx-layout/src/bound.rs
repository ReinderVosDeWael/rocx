//! Keep click-to-edit operations bound to the same immutable DOCX that
//! supplied the displayed text. A successful preview produces a new document.
use rocx::editor::layout_bridge;
use rocx::editor::{BodyBlock, EditBatch, ImportedDocument, TextInsertion, TextRangeEdit};
use std::sync::Arc;

use crate::{
    Affinity, FlowStyle, LayoutSession, PageSpec, PhysicalSnapshot, TextPoint, VisualPosition,
};

mod working_text;

/// Geometry and source for one opening of an imported package. Cloning the
/// geometry does not reopen the DOCX or transfer its edit anchors.
pub struct OpenedPages {
    source: ImportedDocument,
    spec: PageSpec,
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
        let source = ImportedDocument::open(bytes).map_err(|e| e.to_string())?;
        let (text, spec, styles) = crate::import::section_flow(&source)?;
        let Some(BodyBlock::Paragraph(target)) = source.body().get(paragraph) else {
            return Err("source paragraph not found".into());
        };
        let original =
            layout_bridge::working_text(&source, &target.anchor).map_err(|e| e.to_string())?;
        if text.get(paragraph) != Some(&original) {
            return Err("source paragraph differs from its layout projection".into());
        }
        let geometry = Arc::new(self.layout_flow_pages(&text, spec, &styles)?);
        Ok(WorkingPages {
            source_bytes: bytes.to_vec(),
            source,
            session_owner: Arc::clone(&self.owner),
            paragraph,
            original,
            text,
            styles,
            spec,
            geometry,
        })
    }

    /// Open a supported DOCX with its direct paragraph alignment and spacing.
    pub fn open_pages(&mut self, bytes: &[u8]) -> Result<OpenedPages, String> {
        let source = ImportedDocument::open(bytes).map_err(|e| e.to_string())?;
        let (text, spec, styles) = crate::import::section_flow(&source)?;
        let geometry = Arc::new(self.layout_flow_pages(&text, spec, &styles)?);
        Ok(OpenedPages {
            source,
            spec,
            geometry,
        })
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
        let previous = std::mem::replace(&mut self.text[self.paragraph], candidate);
        let result = session
            .layout_flow_pages(&self.text, self.spec, &self.styles)
            .and_then(|geometry| {
                let offset = geometry.layout.paragraphs[self.paragraph]
                    .iter()
                    .flat_map(|line| &line.carets)
                    .find(|stop| stop.offset >= offset)
                    .ok_or("no caret after draft edit")?
                    .offset;
                let caret = geometry
                    .visual_position(
                        TextPoint {
                            paragraph: self.paragraph,
                            offset,
                        },
                        Affinity::Downstream,
                        None,
                    )
                    .ok_or("no visual caret after draft edit")?;
                Ok((geometry, caret))
            });
        match result {
            Ok((geometry, caret)) => {
                self.geometry = Arc::new(geometry);
                Ok(Some(caret))
            }
            Err(error) => {
                self.text[self.paragraph] = previous;
                Err(error)
            }
        }
    }

    /// Restore the original paragraph with fresh geometry and caret ownership.
    pub fn cancel(
        &mut self,
        session: &mut LayoutSession,
        current: &PhysicalSnapshot,
    ) -> Result<(), String> {
        self.check_session(session)?;
        self.check_geometry(current)?;
        let previous = std::mem::replace(&mut self.text[self.paragraph], self.original.clone());
        match session.layout_flow_pages(&self.text, self.spec, &self.styles) {
            Ok(geometry) => {
                self.geometry = Arc::new(geometry);
                Ok(())
            }
            Err(error) => {
                self.text[self.paragraph] = previous;
                Err(error)
            }
        }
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
        &self.geometry
    }

    /// Produce DOCX bytes by inserting at a hit on this specific snapshot.
    /// The underlying editor checks whether this paragraph is editable.
    pub fn preview_insert(
        &self,
        page: usize,
        x: i32,
        y: i32,
        text: &str,
    ) -> Result<Vec<u8>, String> {
        let (index, offset) = self
            .geometry
            .hit_test(page, x, y)
            .ok_or("no text at page point")?;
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

    /// Replace or delete a selection within one editable paragraph. Endpoints
    /// count source scalars and must be valid visual caret stops in this
    /// snapshot. Multi-paragraph selections can be drawn but not replaced.
    pub fn preview_replace(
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
