//! The preserving editor's restricted plain-paragraph formatting profile.
use super::*;
use crate::{ResolvedInline, RunFormat};
use roxmltree::Node as Xml;

mod profile;
use profile::{Catalog, main_blocks, safe_blocks};

/// One command in the guarded direct-body formatting profile.
#[derive(Clone, Copy, Debug)]
pub enum GuardedFormatEdit<'a> {
    Bold(bool),
    Italic(bool),
    ParagraphStyle(&'a str),
}

/// The proved stored and effective formatting of one direct single-text run.
#[derive(Clone, Debug, PartialEq)]
pub struct GuardedFormatRun {
    pub text: String,
    pub direct: RunFormat,
    /// Original admitted underline token, including types not supported by
    /// declarative authoring. Those types allow whole-run but not split edits.
    pub underline_token: Option<String>,
    pub bold: bool,
    pub italic: bool,
}

/// A paragraph admitted by the restricted profile.
#[derive(Clone, Debug, PartialEq)]
pub struct GuardedFormatParagraph {
    pub style_id: Option<String>,
    pub runs: Vec<GuardedFormatRun>,
}

/// One source-bound inspection; invalid individual paragraphs are omitted.
pub struct GuardedFormatting<'a> {
    source: &'a ImportedDocument,
    styles: Catalog,
    paragraphs: BTreeMap<usize, GuardedFormatParagraph>,
}

fn refused() -> Error {
    unsupported("unsupported guarded paragraph formatting shape")
}

impl ImportedDocument {
    /// Prove the authored XML profile, rather than infer eligibility from
    /// partially decoded run properties. This profile only covers a
    /// conventional main part, conventional styles and direct body paragraphs.
    pub fn guarded_formatting(&self) -> Result<GuardedFormatting<'_>> {
        let styles = Catalog::read(self).ok_or_else(refused)?;
        let mut paragraphs = BTreeMap::new();
        let bytes = self
            .package
            .parts
            .get("word/document.xml")
            .ok_or_else(refused)?;
        let source = crate::xml::decode(bytes)?;
        let tree = crate::xml::parse_with_read_budget(&source)?;
        let blocks = main_blocks(tree.root_element()).ok_or_else(refused)?;
        for (index, safe) in safe_blocks(&blocks).into_iter().enumerate() {
            if !safe {
                continue;
            }
            if let Some(model) = self
                .body()
                .get(index)
                .and_then(|block| match block {
                    BodyBlock::Paragraph(paragraph) => Some(paragraph),
                    _ => None,
                })
                .and_then(|native| profile::paragraph(blocks[index], &styles, native))
            {
                paragraphs.insert(index, model);
            }
        }
        Ok(GuardedFormatting {
            source: self,
            styles,
            paragraphs,
        })
    }
}

impl GuardedFormatting<'_> {
    /// An anchor from another opening is an error, not an unformatted row.
    pub fn paragraph(&self, anchor: &ParagraphAnchor) -> Result<Option<&GuardedFormatParagraph>> {
        if !Arc::ptr_eq(&anchor.snapshot, &self.source.snapshot) {
            return Err(unsupported(
                "anchor belongs to a different document snapshot",
            ));
        }
        Ok(self.paragraphs.get(&anchor.body_index))
    }

    /// Stage a scalar-range toggle or whole-paragraph style change without
    /// mutating the source. `None` means no edit; rejected edits emit no bytes.
    pub fn preview(
        &self,
        anchor: &ParagraphAnchor,
        start: usize,
        end: usize,
        edit: GuardedFormatEdit<'_>,
    ) -> Result<Option<Vec<u8>>> {
        let model = self.paragraph(anchor)?.ok_or_else(refused)?;
        let total = model.runs.iter().map(|run| run.text.chars().count()).sum();
        if start > end || end > total {
            return Err(refused());
        }
        let (prop, value) = match edit {
            GuardedFormatEdit::ParagraphStyle(id) => {
                if !["Normal", "Heading1", "Heading2", "Heading3"].contains(&id)
                    || model
                        .runs
                        .iter()
                        .any(|run| self.styles.effective(Some(id), &run.direct).is_none())
                {
                    return Err(refused());
                }
                if model.style_id.as_deref() == Some(id) {
                    return Ok(None);
                }
                let edit = LayoutEdit::Paragraph(
                    anchor.clone(),
                    LayoutField::StyleId,
                    Some(LayoutValue::Token(id.into())),
                );
                return self.source.preview_layout(&[edit])?.to_docx().map(Some);
            }
            GuardedFormatEdit::Bold(value) => (RunToggle::Bold, value),
            GuardedFormatEdit::Italic(value) => (RunToggle::Italic, value),
        };
        if start == end {
            return Err(refused());
        }
        self.toggle(anchor.body_index, model, start, end, prop, value)
    }

    fn toggle(
        &self,
        slot: usize,
        model: &GuardedFormatParagraph,
        start: usize,
        end: usize,
        prop: RunToggle,
        value: bool,
    ) -> Result<Option<Vec<u8>>> {
        let mut offset = 0;
        let mut first = Vec::new();
        let mut whole = Vec::new();
        let mut splits = Vec::new();
        let mut expected = Vec::new();
        let source = runs(self.source, slot)?;
        for (index, (run, native)) in model.runs.iter().zip(source).enumerate() {
            let len = run.text.chars().count();
            let left = start.saturating_sub(offset).min(len);
            let right = end.saturating_sub(offset).min(len);
            offset += len;
            let already = if matches!(prop, RunToggle::Bold) {
                run.bold
            } else {
                run.italic
            };
            if left >= right || already == value {
                expected.push(run.clone());
                continue;
            }
            let mut selected = run.clone();
            if matches!(prop, RunToggle::Bold) {
                selected.direct.bold = Some(value);
            } else {
                selected.direct.italic = Some(value);
            }
            if left == 0 && right == len {
                whole.push(InlineEdit {
                    target: native.anchor.clone(),
                    action: InlineAction::SetToggle(prop, Some(value)),
                });
                expected.push(selected);
                continue;
            }
            if run.underline_token.is_some() && run.direct.underline.is_none() {
                return Err(unsupported(
                    "this stored underline cannot be authored in split run fragments",
                ));
            }
            let pieces: Vec<_> = [(0, left, run), (left, right, &selected), (right, len, run)]
                .into_iter()
                .filter(|(a, b, _)| a < b)
                .map(|(a, b, template)| {
                    let mut piece = template.clone();
                    piece.text = run.text.chars().skip(a).take(b - a).collect();
                    piece
                })
                .collect();
            first.push(RunTextEdit {
                target: native.anchor.clone(),
                text: pieces[0].text.clone(),
            });
            splits.push((index, left == 0, pieces[1..].to_vec()));
            expected.extend(pieces);
        }
        if whole.is_empty() && first.is_empty() {
            return Ok(None);
        }
        let mut output = self
            .source
            .preview_edits(EditBatch {
                inline_edits: &whole,
                run_text: &first,
                ..Default::default()
            })?
            .to_docx()?;
        // A contiguous range creates fragments in at most two boundary runs.
        // Reopen after each insertion so every consumed anchor names the
        // current private snapshot, never an obsolete source index.
        for (index, patch_first, pieces) in splits.into_iter().rev() {
            for (layer, piece) in pieces.into_iter().enumerate() {
                let doc = ImportedDocument::open(&output)?;
                let target = run_anchor(&doc, slot, index + layer)?;
                let mut direct = piece.direct;
                let baseline = direct.superscript == Some(false) && direct.subscript == Some(false);
                if baseline {
                    direct.superscript = None;
                    direct.subscript = None;
                }
                let insert = InlineAction::InsertAfter(ResolvedInline::Text {
                    text: piece.text,
                    format: direct,
                    comment: None,
                    revision: None,
                });
                output = inline(&doc, target, insert)?;
                if baseline {
                    let doc = ImportedDocument::open(&output)?;
                    let target = run_anchor(&doc, slot, index + layer + 1)?;
                    let set = RunFormat {
                        superscript: Some(false),
                        subscript: Some(false),
                        ..Default::default()
                    };
                    output = inline(
                        &doc,
                        target,
                        InlineAction::PatchFormat {
                            set: Box::new(set),
                            clear: Vec::new(),
                        },
                    )?;
                }
            }
            if patch_first {
                let doc = ImportedDocument::open(&output)?;
                let target = run_anchor(&doc, slot, index)?;
                output = inline(&doc, target, InlineAction::SetToggle(prop, Some(value)))?;
            }
        }
        let doc = ImportedDocument::open(&output)?;
        let binding = doc.guarded_formatting()?;
        let result = binding.paragraphs.get(&slot).ok_or_else(refused)?;
        if result.style_id != model.style_id
            || result.runs.len() != expected.len()
            || result.runs.iter().zip(expected).any(|(actual, expected)| {
                actual.text != expected.text
                    || actual.direct != expected.direct
                    || actual.underline_token != expected.underline_token
            })
        {
            return Err(refused());
        }
        Ok(Some(output))
    }
}

fn runs(doc: &ImportedDocument, slot: usize) -> Result<Vec<&ImportedRun>> {
    let Some(BodyBlock::Paragraph(paragraph)) = doc.body().get(slot) else {
        return Err(refused());
    };
    paragraph
        .inline_structure
        .iter()
        .map(|node| match node {
            ImportedInlineNode::Run(run) => Ok(run),
            _ => Err(refused()),
        })
        .collect()
}

fn run_anchor(doc: &ImportedDocument, slot: usize, index: usize) -> Result<InlineAnchor> {
    Ok(runs(doc, slot)?
        .get(index)
        .ok_or_else(refused)?
        .anchor
        .clone())
}

fn inline(doc: &ImportedDocument, target: InlineAnchor, action: InlineAction) -> Result<Vec<u8>> {
    doc.preview_edits(EditBatch {
        inline_edits: &[InlineEdit { target, action }],
        ..Default::default()
    })?
    .to_docx()
}
