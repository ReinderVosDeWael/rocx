//! Wire adapter for guarded run and paragraph formatting.

use crate::{
    ApiError, Result,
    json::Object,
    session::{invalid_single_line, scalar_range},
};
use rocx::{
    Color, ParagraphStyleDefinition, ResolvedInline, RunFormat, Underline,
    editor::{
        BodyBlock, EditBatch, GuardedFormatEdit, GuardedFormatParagraph, GuardedFormatRun,
        ImportedDocument, ImportedInlineNode, ImportedParagraph, InlineAction, InlineAnchor,
        InlineEdit, LayoutEdit, LayoutField as Field, LayoutValue as Layout, RunFormatField,
        RunTextEdit, StyleEdit, StyleKind, TextRangeEdit,
    },
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const ORDINARY: [&str; 4] = ["Normal", "Heading1", "Heading2", "Heading3"];

pub(crate) fn validate(kind: &str, value: &Value) -> Result<()> {
    match kind {
        "style" if !value.as_str().is_some_and(|id| ORDINARY.contains(&id)) => {
            Err(ApiError(422, "Unsupported paragraph style."))
        }
        "bold" | "italic" if !value.is_boolean() => {
            Err(ApiError(422, "Expected a boolean format value."))
        }
        "style" | "bold" | "italic" | "paragraphStyle" | "createStyle" | "spacing"
        | "textTools" | "listTools" | "insertTools" | "reviewTools" | "objectTools" => Ok(()),
        _ => Err(ApiError(422, "Unsupported format kind.")),
    }
}

pub(crate) struct Styles(Vec<(String, String)>);

impl Styles {
    pub(crate) fn read(doc: &ImportedDocument) -> Self {
        let Ok(Some(part)) = doc.styles() else {
            return Self(Vec::new());
        };
        let mut counts = BTreeMap::new();
        for id in part.styles.iter().filter_map(|style| style.id.as_ref()) {
            *counts.entry(id).or_insert(0) += 1;
        }
        Self(
            part.styles
                .iter()
                .filter_map(|style| {
                    let id = style.id.as_ref()?;
                    (style.kind == StyleKind::Paragraph && !id.is_empty() && counts[id] == 1).then(
                        || {
                            (
                                id.clone(),
                                style
                                    .name
                                    .clone()
                                    .filter(|name| !name.is_empty())
                                    .unwrap_or_else(|| id.clone()),
                            )
                        },
                    )
                })
                .collect(),
        )
    }

    fn has_paragraph_style(&self, name: &str) -> bool {
        self.0.iter().any(|(id, _)| id == name)
    }

    pub(crate) fn catalog(&self) -> Value {
        let styles = self
            .0
            .iter()
            .map(|(id, name)| json!({"id": id, "name": name}))
            .collect::<Vec<_>>();
        json!({"paragraphStyles": styles, "canCreateStyle": !styles.is_empty()})
    }
}

pub(crate) fn row(
    paragraph: &ImportedParagraph,
    editable: bool,
    proved: Option<&GuardedFormatParagraph>,
) -> Object {
    let mut row = Object::new();
    if editable {
        let line = integer(paragraph, Field::LineHeight, 240.);
        row.insert(
            "paragraphStyleId".into(),
            json!(token(paragraph, Field::StyleId)),
        );
        row.insert(
            "spacing".into(),
            json!({
                "beforePt": integer(paragraph, Field::SpaceBefore, 20.),
                "afterPt": integer(paragraph, Field::SpaceAfter, 20.),
                "lineMultiple": line.filter(|_| token(paragraph, Field::LineRule) == Some("auto")),
            }),
        );
        row.insert("formatCandidate".into(), json!(proved.is_some()));
        row.insert(
            "style".into(),
            json!(proved.and_then(|model| model.style_id.as_deref())),
        );
        row.insert(
            "spans".into(),
            json!(effective_spans(
                proved.map(|model| &model.runs[..]).unwrap_or_default()
            )),
        );
    }
    if let Some(model) = proved {
        row.insert(
            "textTools".into(),
            json!({"spans": direct_spans(&model.runs)}),
        );
    }
    row
}

fn effective_spans(runs: &[GuardedFormatRun]) -> Vec<Value> {
    let mut offset = 0;
    let mut spans: Vec<(usize, usize, bool, bool)> = Vec::new();
    for run in runs {
        let end = offset + run.text.chars().count();
        match spans.last_mut() {
            Some((_, previous_end, bold, italic)) if (*bold, *italic) == (run.bold, run.italic) => {
                *previous_end = end
            }
            _ => spans.push((offset, end, run.bold, run.italic)),
        }
        offset = end;
    }
    spans.into_iter().map(|(start, end, bold, italic)| json!({"start": start, "end": end, "bold": bold, "italic": italic})).collect()
}

fn direct_spans(runs: &[GuardedFormatRun]) -> Vec<Value> {
    let mut offset = 0;
    runs.iter()
        .map(|run| {
            let end = offset + run.text.chars().count();
            let mut span = json!({"start": offset, "end": end});
            offset = end;
            let props = &run.direct;
            for (key, property) in [
                ("fontFamily", json!(props.font)),
                ("fontSize", json!(props.size)),
                ("underline", json!(run.underline_token)),
                ("strike", json!(props.strike)),
                ("color", json!(rgb(props.color.as_ref()))),
                ("script", json!(script(props))),
            ] {
                if !property.is_null() {
                    span[key] = property;
                }
            }
            span
        })
        .collect()
}

fn script(format: &RunFormat) -> Option<&'static str> {
    match (format.superscript, format.subscript) {
        (Some(true), _) => Some("superscript"),
        (_, Some(true)) => Some("subscript"),
        (Some(false), _) | (_, Some(false)) => Some("baseline"),
        _ => None,
    }
}

fn rgb(color: Option<&Color>) -> Option<String> {
    match color {
        Some(Color::Rgb([r, g, b])) => Some(format!("#{r:02x}{g:02x}{b:02x}")),
        _ => None,
    }
}

pub(crate) fn token(paragraph: &ImportedParagraph, field: Field) -> Option<&str> {
    match paragraph.layout.get(&field)? {
        Layout::Token(value) => Some(value),
        _ => None,
    }
}

pub(crate) fn integer(paragraph: &ImportedParagraph, field: Field, unit: f64) -> Option<f64> {
    match paragraph.layout.get(&field)? {
        Layout::Integer(value) => Some(f64::from(*value) / unit),
        _ => None,
    }
}

pub(crate) struct Target<'a> {
    pub(crate) slot: usize,
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) kind: &'a str,
    pub(crate) value: &'a Value,
}

pub(crate) fn apply(
    doc: &ImportedDocument,
    paragraph: &ImportedParagraph,
    target: Target<'_>,
) -> Result<Option<Vec<u8>>> {
    match target.kind {
        "spacing" => apply_layout(
            doc,
            paragraph,
            &spacing(target.value).ok_or_else(unsupported)?,
        ),
        "paragraphStyle" => {
            let id = target
                .value
                .as_str()
                .filter(|id| !id.is_empty())
                .ok_or_else(unsupported)?;
            apply_layout(
                doc,
                paragraph,
                &[(Field::StyleId, Some(Layout::Token(id.to_owned())))],
            )
        }
        "createStyle" => create_style(doc, target.value),
        "style" | "bold" | "italic" => {
            let command = match target.kind {
                "style" => GuardedFormatEdit::ParagraphStyle(
                    target.value.as_str().ok_or_else(unsupported)?,
                ),
                "bold" => GuardedFormatEdit::Bold(target.value.as_bool().ok_or_else(unsupported)?),
                _ => GuardedFormatEdit::Italic(target.value.as_bool().ok_or_else(unsupported)?),
            };
            doc.guarded_formatting()
                .and_then(|proof| {
                    proof.preview(&paragraph.anchor, target.start, target.end, command)
                })
                .map_err(|_| unsupported())
        }
        "textTools" => {
            let proof = doc.guarded_formatting().map_err(|_| unsupported())?;
            let model = proof
                .paragraph(&paragraph.anchor)
                .map_err(|_| unsupported())?
                .ok_or_else(unsupported)?;
            let command = TextCommand::decode(target.value).ok_or_else(unsupported)?;
            if target.start >= target.end {
                return Err(unsupported());
            }
            format_selection(doc, paragraph, model, target, command)
        }
        _ => Err(unsupported()),
    }
}

pub(crate) fn apply_layout(
    doc: &ImportedDocument,
    paragraph: &ImportedParagraph,
    fields: &[(Field, Option<Layout>)],
) -> Result<Option<Vec<u8>>> {
    if paragraph.has_opaque_content || paragraph.mark_revision.is_some() {
        return Err(unsupported());
    }
    let edits = fields
        .iter()
        .map(|(field, value)| {
            LayoutEdit::Paragraph(paragraph.anchor.clone(), *field, value.clone())
        })
        .collect::<Vec<_>>();
    // Only the full package-payload comparison can establish a no-op.
    doc.preview_layout(&edits)
        .and_then(|preview| preview.to_docx())
        .map(Some)
        .map_err(|_| unsupported())
}

pub(crate) fn measurement(value: &Value, minimum: f64) -> Option<i32> {
    let value = value.as_f64()?;
    let wire = value * 20.;
    (value >= minimum && wire.abs() <= f64::from(i32::MAX) && (wire - wire.round()).abs() < 1e-8)
        .then(|| wire.round() as i32)
}

fn spacing(value: &Value) -> Option<Vec<(Field, Option<Layout>)>> {
    let values = value.as_object()?;
    let mut changes = Vec::new();
    for (key, value) in values {
        match key.as_str() {
            "beforePt" => changes.push((
                Field::SpaceBefore,
                Some(Layout::Integer(measurement(value, 0.)?)),
            )),
            "afterPt" => changes.push((
                Field::SpaceAfter,
                Some(Layout::Integer(measurement(value, 0.)?)),
            )),
            "lineMultiple" => {
                let height = match value.as_f64()? {
                    1. => 240,
                    1.15 => 276,
                    1.5 => 360,
                    2. => 480,
                    _ => return None,
                };
                changes.push((Field::LineHeight, Some(Layout::Integer(height))));
                changes.push((Field::LineRule, Some(Layout::Token("auto".into()))));
            }
            _ => return None,
        }
    }
    (!changes.is_empty()).then_some(changes)
}

fn rgb_value(value: &Value) -> Option<[u8; 3]> {
    let text = value.as_str()?.strip_prefix('#')?;
    if text.len() != 6 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some([0, 2, 4].map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("checked hexadecimal")))
}

fn bounded_name(value: &str) -> Option<&str> {
    let name = value.trim();
    (!name.is_empty()
        && name.chars().count() <= 80
        && !invalid_single_line(value)
        && !value.contains(|c| matches!(c, '\u{7f}'..='\u{9f}')))
    .then_some(name)
}

fn font_size(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .filter(|size| (1. ..=1638.).contains(size) && (size * 2.).fract() == 0.)
}

fn style_definition(value: &Value) -> Option<ParagraphStyleDefinition> {
    let (name, base, size, color) = if let Some(name) = value.as_str() {
        (name, "Normal", None, None)
    } else {
        let values = value.as_object()?;
        crate::json::fields(values, &["name", "basedOn"], &["fontSizePt", "color"]).ok()?;
        let size = if let Some(value) = values.get("fontSizePt") {
            Some(font_size(value)?)
        } else {
            None
        };
        let color = if let Some(value) = values.get("color") {
            Some(rgb_value(value)?)
        } else {
            None
        };
        (
            values.get("name")?.as_str()?,
            values.get("basedOn")?.as_str()?,
            size,
            color,
        )
    };
    let name = bounded_name(name)?;
    if name.contains([',', ';']) || base.is_empty() {
        return None;
    }
    Some(ParagraphStyleDefinition {
        name: name.to_owned(),
        base_style: Some(base.to_owned()),
        font_size: size,
        color,
        ..Default::default()
    })
}

fn create_style(doc: &ImportedDocument, value: &Value) -> Result<Option<Vec<u8>>> {
    let definition = style_definition(value).ok_or_else(unsupported)?;
    if !Styles::read(doc).has_paragraph_style(definition.base_style.as_deref().unwrap_or_default())
    {
        return Err(unsupported());
    }
    doc.preview_edits(EditBatch {
        styles: &[StyleEdit::Add(definition.into())],
        ..Default::default()
    })
    .and_then(|preview| preview.to_docx())
    .map(Some)
    .map_err(|_| unsupported())
}

enum TextCommand<'a> {
    Underline(bool),
    Strike(bool),
    Color([u8; 3]),
    Font(&'a str),
    Size(f64),
    Script(&'a str),
    Case(bool),
    Clear,
}

impl<'a> TextCommand<'a> {
    fn decode(value: &'a Value) -> Option<Self> {
        let values = value.as_object()?;
        let command = values.get("command")?.as_str()?;
        if command == "clear" && values.len() == 1 {
            return Some(Self::Clear);
        }
        if values.len() != 2 {
            return None;
        }
        let value = values.get("value")?;
        Some(match command {
            "underline" => Self::Underline(value.as_bool()?),
            "strike" => Self::Strike(value.as_bool()?),
            "color" => Self::Color(rgb_value(value)?),
            "fontFamily" => Self::Font(bounded_name(value.as_str()?)?),
            "fontSize" => Self::Size(font_size(value)?),
            "script" => Self::Script(
                value
                    .as_str()
                    .filter(|s| matches!(*s, "superscript" | "subscript" | "baseline"))?,
            ),
            "changeCase" => Self::Case(match value.as_str()? {
                "upper" => true,
                "lower" => false,
                _ => return None,
            }),
            _ => return None,
        })
    }

    fn changed(&self, run: &GuardedFormatRun) -> Option<(GuardedFormatRun, InlineAction)> {
        let mut next = run.clone();
        let mut set = RunFormat::default();
        let mut clear = Vec::new();
        let format = &mut next.direct;
        match *self {
            Self::Underline(value) => {
                let (setting, token) = if value {
                    (Underline::Single, "single")
                } else {
                    (Underline::None, "none")
                };
                format.underline = Some(setting);
                set.underline = Some(setting);
                next.underline_token = Some(token.into());
            }
            Self::Strike(value) => {
                format.strike = Some(value);
                set.strike = Some(value);
            }
            Self::Color(value) => {
                format.color = Some(Color::Rgb(value));
                set.color = format.color;
            }
            Self::Font(font) => {
                format.font = Some(font.into());
                set.font = format.font.clone();
            }
            Self::Size(value) => {
                format.size = Some(value);
                set.size = Some(value);
            }
            Self::Script(value) => {
                (format.superscript, format.subscript) = match value {
                    "superscript" => (Some(true), None),
                    "subscript" => (None, Some(true)),
                    _ => (Some(false), Some(false)),
                };
                (set.superscript, set.subscript) = (format.superscript, format.subscript);
            }
            Self::Clear => {
                use RunFormatField as F;
                for (present, field) in [
                    (format.font.take().is_some(), F::Font),
                    (format.size.take().is_some(), F::Size),
                    (format.color.take().is_some(), F::Color),
                    (format.bold.take().is_some(), F::Bold),
                    (format.italic.take().is_some(), F::Italic),
                    (
                        format.underline.take().is_some() | next.underline_token.take().is_some(),
                        F::Underline,
                    ),
                    (format.strike.take().is_some(), F::Strike),
                    (format.all_caps.take().is_some(), F::AllCaps),
                    (format.small_caps.take().is_some(), F::SmallCaps),
                    (
                        format.bold_complex_script.take().is_some(),
                        F::BoldComplexScript,
                    ),
                    (
                        format.italic_complex_script.take().is_some(),
                        F::ItalicComplexScript,
                    ),
                    (
                        format.size_complex_script.take().is_some(),
                        F::SizeComplexScript,
                    ),
                    (
                        format.superscript.take().is_some() | format.subscript.take().is_some(),
                        F::VerticalAlignment,
                    ),
                ] {
                    if present {
                        clear.push(field);
                    }
                }
            }
            Self::Case(_) => return None,
        }
        (next != *run).then_some((
            next,
            InlineAction::PatchFormat {
                set: Box::new(set),
                clear,
            },
        ))
    }
}

fn format_selection(
    doc: &ImportedDocument,
    paragraph: &ImportedParagraph,
    model: &GuardedFormatParagraph,
    target: Target<'_>,
    command: TextCommand<'_>,
) -> Result<Option<Vec<u8>>> {
    if let TextCommand::Case(upper) = command {
        return change_case(doc, paragraph, &model.runs, target.start, target.end, upper);
    }
    let mut offset = 0;
    let mut wanted = Vec::new();
    let mut first = Vec::new();
    let mut patches = Vec::new();
    let mut splits = Vec::new();
    for (index, run) in model.runs.iter().enumerate() {
        let size = run.text.chars().count();
        let left = target.start.saturating_sub(offset).min(size);
        let right = target.end.saturating_sub(offset).min(size);
        offset += size;
        let Some((next, patch)) = (left < right).then(|| command.changed(run)).flatten() else {
            wanted.push(run.clone());
            continue;
        };
        let anchor = run_anchor(paragraph, index)?.clone();
        if left == 0 && right == size {
            patches.push(InlineEdit {
                target: anchor,
                action: patch,
            });
            wanted.push(next);
            continue;
        }
        // An admitted inspection-only underline is not authorable in a
        // new fragment, even though native patches can retain the whole run.
        if run.underline_token.is_some() && run.direct.underline.is_none() {
            return Err(unsupported());
        }
        let parts = [(0, left, run), (left, right, &next), (right, size, run)]
            .into_iter()
            .filter(|(start, end, _)| start < end)
            .map(|(start, end, template)| {
                let mut part = template.clone();
                part.text = scalar_range(&run.text, start, end)
                    .expect("bounded by proved text length")
                    .into();
                part
            })
            .collect::<Vec<_>>();
        first.push(RunTextEdit {
            target: anchor,
            text: parts[0].text.clone(),
        });
        splits.push((index, (left == 0).then_some(patch), parts[1..].to_vec()));
        wanted.extend(parts);
    }
    if first.is_empty() && patches.is_empty() {
        return Ok(None);
    }
    let mut output = doc
        .preview_edits(EditBatch {
            run_text: &first,
            inline_edits: &patches,
            ..Default::default()
        })
        .and_then(|preview| preview.to_docx())
        .map_err(|_| unsupported())?;
    // Reopening gives each private fragment a valid native anchor. Working
    // backwards keeps earlier run indexes stable while adding later ones.
    for (index, first_patch, parts) in splits.into_iter().rev() {
        for (layer, piece) in parts.into_iter().enumerate() {
            let mut format = piece.direct;
            let baseline = script(&format) == Some("baseline");
            if baseline {
                format.superscript = None;
                format.subscript = None;
            }
            output = edit_staged_run(
                &output,
                target.slot,
                index + layer,
                InlineAction::InsertAfter(ResolvedInline::Text {
                    text: piece.text,
                    format,
                    comment: None,
                    revision: None,
                }),
            )?;
            if baseline {
                let set = RunFormat {
                    superscript: Some(false),
                    subscript: Some(false),
                    ..Default::default()
                };
                output = edit_staged_run(
                    &output,
                    target.slot,
                    index + layer + 1,
                    InlineAction::PatchFormat {
                        set: Box::new(set),
                        clear: Vec::new(),
                    },
                )?;
            }
        }
        if let Some(patch) = first_patch {
            output = edit_staged_run(&output, target.slot, index, patch)?;
        }
    }
    let current = crate::session::native_open(&output)?;
    let final_p = imported_paragraph(&current, target.slot)?;
    let proof = current.guarded_formatting().map_err(|_| unsupported())?;
    let result = proof
        .paragraph(&final_p.anchor)
        .map_err(|_| unsupported())?
        .ok_or_else(unsupported)?;
    if result.style_id != model.style_id
        || final_p.layout != paragraph.layout
        || result.runs.len() != wanted.len()
        || result.runs.iter().zip(wanted).any(|(got, want)| {
            got.text != want.text
                || got.direct != want.direct
                || got.underline_token != want.underline_token
        })
    {
        return Err(unsupported());
    }
    Ok(Some(output))
}

fn edit_staged_run(
    bytes: &[u8],
    slot: usize,
    index: usize,
    action: InlineAction,
) -> Result<Vec<u8>> {
    let doc = crate::session::native_open(bytes)?;
    let target = run_anchor(imported_paragraph(&doc, slot)?, index)?.clone();
    doc.preview_edits(EditBatch {
        inline_edits: &[InlineEdit { target, action }],
        ..Default::default()
    })
    .and_then(|preview| preview.to_docx())
    .map_err(|_| unsupported())
}

fn run_anchor(paragraph: &ImportedParagraph, index: usize) -> Result<&InlineAnchor> {
    match paragraph.inline_structure.get(index) {
        Some(ImportedInlineNode::Run(run)) => Ok(&run.anchor),
        _ => Err(unsupported()),
    }
}

fn change_case(
    doc: &ImportedDocument,
    paragraph: &ImportedParagraph,
    runs: &[GuardedFormatRun],
    start: usize,
    end: usize,
    upper: bool,
) -> Result<Option<Vec<u8>>> {
    let convert = if upper {
        str::to_uppercase
    } else {
        str::to_lowercase
    };
    let selected = scalar_range(&paragraph.text, start, end).ok_or_else(unsupported)?;
    let converted = convert(selected);
    if selected == converted {
        return Ok(None);
    }
    let mut scalar = 0;
    let mut converted_pos = 0;
    let mut edits = Vec::new();
    for run in runs {
        let size = run.text.chars().count();
        let left = start.saturating_sub(scalar).min(size);
        let right = end.saturating_sub(scalar).min(size);
        if left < right {
            let text = scalar_range(&run.text, left, right).ok_or_else(unsupported)?;
            // The whole-string mapping supplies contextual forms; an isolated
            // fragment determines how many scalars belong to its original run.
            let count = convert(text).chars().count();
            let next = scalar_range(&converted, converted_pos, converted_pos + count)
                .ok_or_else(unsupported)?;
            if text != next {
                edits.push(TextRangeEdit {
                    target: paragraph.anchor.clone(),
                    start: scalar + left,
                    end: scalar + right,
                    text: next.to_owned(),
                });
            }
            converted_pos += count;
        }
        scalar += size;
    }
    if converted_pos != converted.chars().count() {
        return Err(unsupported());
    }
    doc.preview_edits(EditBatch {
        ranges: &edits,
        ..Default::default()
    })
    .and_then(|preview| preview.to_docx())
    .map(Some)
    .map_err(|_| unsupported())
}

fn imported_paragraph(doc: &ImportedDocument, slot: usize) -> Result<&ImportedParagraph> {
    match doc.body().get(slot) {
        Some(BodyBlock::Paragraph(p)) => Ok(p),
        _ => Err(unsupported()),
    }
}

pub(crate) fn unsupported() -> ApiError {
    ApiError(422, "rocx does not support formatting this target.")
}
