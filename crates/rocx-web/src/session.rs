//! Bounded process-local openings. Preview/commit store bytes, never replay edits.

use crate::{
    ApiError, Result, formatting,
    insert_tools::Inserts,
    json::{self as wire, Object},
    list_tools::Lists,
    object_tools, review_tools,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::{RngCore, rngs::OsRng};
use rocx::editor_demo::MAX_DOCX;
use rocx::{
    editor::{
        BodyBlock, EditBatch, EditPreview, ImportedDocument, ImportedInline, ImportedInlineNode,
        ImportedParagraph, LayoutField, LayoutValue, TextInsertion, TextRangeEdit, TrackedText,
    },
    editor_demo::{MAX_EXPANDED, MAX_PARTS, preserving_leading_title, same_package_payloads},
    opc::ReadLimits,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, Instant},
};
const MAX_ROWS: usize = 2000;
const MAX_ROW_TEXT: usize = 128 * 1024;
const MAX_PASSAGE: usize = 16 * 1024;
const MAX_OPENINGS: usize = 4;
const MAX_EDITED_REVISIONS: usize = 2;
const MAX_UNDO: usize = 2;
const MAX_SELECTIONS: usize = 16;
const MAX_PREVIEWS: usize = 4;
const OPEN_TTL: Duration = Duration::from_secs(30 * 60);
const SELECTION_TTL: Duration = Duration::from_secs(2 * 60);
const PREVIEW_TTL: Duration = Duration::from_secs(5 * 60);

pub(crate) type Bytes = Arc<[u8]>;

#[derive(Clone)]
struct Revision {
    bytes: Bytes,
    digest: String,
}

impl Revision {
    fn new(bytes: Bytes) -> Self {
        let digest = format!("{:x}", Sha256::digest(bytes.as_ref()));
        Self { bytes, digest }
    }
}

struct Row {
    id: String,
    text: String,
    index: usize,
    scalar_len: Option<usize>,
    editable: bool,
    writable: bool,
    formatting: Object,
}

impl Row {
    fn model(&self) -> Value {
        let mut fields = self.formatting.clone();
        fields.insert("id".into(), json!(self.id));
        fields.insert("text".into(), json!(self.text));
        fields.insert(
            "candidate".into(),
            json!(self.editable && !self.text.is_empty()),
        );
        fields.insert("writeCandidate".into(), json!(self.writable));
        Value::Object(fields)
    }
}

struct Opening {
    id: String,
    expires: Instant,
    // Oldest first. The oldest entry is always the original; the last is the head.
    revisions: VecDeque<(String, Revision)>,
    projection: Projection,
    undo: VecDeque<Revision>,
}

impl Opening {
    fn head(&self) -> &(String, Revision) {
        self.revisions
            .back()
            .expect("opening always has a revision")
    }

    fn original(&self) -> &(String, Revision) {
        self.revisions
            .front()
            .expect("opening always has an original")
    }

    fn row(&self, row_id: &str) -> Result<&Row> {
        self.projection
            .rows
            .iter()
            .find(|row| row.id == row_id)
            .ok_or_else(stale)
    }

    fn model(&self) -> Value {
        json!({
            "opening": self.id, "revision": self.head().0, "originalRevision": self.original().0,
            "sourceSha256": self.head().1.digest, "rows": self.projection.rows.iter().map(Row::model).collect::<Vec<_>>(),
            "catalog": self.projection.catalog, "canUndo": !self.undo.is_empty(),
        })
    }

    fn check_live(&self) -> Result<()> {
        if self.expires <= Instant::now() {
            Err(stale())
        } else {
            Ok(())
        }
    }
}

struct Selection {
    id: String,
    opening: String,
    revision: String,
    expires: Instant,
    slot: usize,
    start: usize,
    end: usize,
    before: String,
}

struct Preview {
    id: String,
    opening: String,
    revision: String,
    expires: Instant,
    output: Revision,
    rows: Option<Projection>,
}

struct Projection {
    rows: Vec<Row>,
    catalog: Value,
}

#[derive(Default)]
pub(crate) struct Sessions {
    openings: VecDeque<Opening>,
    selections: VecDeque<Selection>,
    previews: VecDeque<Preview>,
}

enum Publish {
    Edit,
    Undo,
    Restore,
}

impl Sessions {
    fn sweep(&mut self) {
        let now = Instant::now();
        self.openings.retain(|opening| opening.expires > now);
        let live = |id: &str| self.openings.iter().any(|opening| opening.id == id);
        self.selections
            .retain(|record| record.expires > now && live(record.opening.as_str()));
        self.previews
            .retain(|record| record.expires > now && live(record.opening.as_str()));
    }

    fn head(&self, id: &str, revision: &str) -> Result<usize> {
        self.openings
            .iter()
            .position(|opening| opening.id == id && opening.head().0 == revision)
            .ok_or_else(stale)
    }

    fn publish(
        &mut self,
        index: usize,
        output: Revision,
        projection: Projection,
        basis: Publish,
    ) -> Result<Value> {
        let opening = &mut self.openings[index];
        opening.check_live()?;
        let current = &opening.head().1;
        match basis {
            Publish::Undo => {
                opening.undo.pop_back();
            }
            Publish::Edit | Publish::Restore if output.bytes != current.bytes => {
                let prior = current.clone();
                remember(&mut opening.undo, prior, MAX_UNDO);
            }
            _ => {}
        }
        if opening.revisions.len() == MAX_EDITED_REVISIONS + 1 {
            opening.revisions.remove(1);
        }
        opening.revisions.push_back((handle(), output));
        opening.projection = projection;
        self.selections
            .retain(|record| record.opening != opening.id);
        self.previews.retain(|record| record.opening != opening.id);
        Ok(opening.model())
    }

    pub(crate) fn open(&mut self, bytes: Vec<u8>) -> Result<Value> {
        let bytes = Bytes::from(bytes);
        self.open_pair(bytes.clone(), bytes)
    }

    pub(crate) fn open_pair(&mut self, original: Bytes, current: Bytes) -> Result<Value> {
        if original.len().max(current.len()) > MAX_DOCX {
            return Err(ApiError(413, "DOCX exceeds the upload limit."));
        }
        self.sweep();
        let projection = project(&current)?;
        let mut revisions = VecDeque::from([(handle(), Revision::new(original))]);
        if current != revisions[0].1.bytes {
            revisions.push_back((handle(), Revision::new(current)));
        }
        let opening = Opening {
            id: handle(),
            expires: Instant::now() + OPEN_TTL,
            revisions,
            projection,
            undo: VecDeque::new(),
        };
        let model = opening.model();
        remember(&mut self.openings, opening, MAX_OPENINGS);
        self.sweep();
        Ok(model)
    }

    pub(crate) fn download(&mut self, opening: &str, revision: &str) -> Result<Bytes> {
        valid_handle(Some(opening))?;
        valid_handle(Some(revision))?;
        self.sweep();
        self.openings
            .iter()
            .find(|item| item.id == opening)
            .and_then(|item| item.revisions.iter().find(|(id, _)| id == revision))
            .map(|(_, result)| result.bytes.clone())
            .ok_or_else(missing_revision)
    }

    pub(crate) fn save_bytes(&mut self, payload: &Object) -> Result<(Bytes, Bytes)> {
        wire::fields(
            payload,
            &[
                "opening",
                "revision",
                "sourceSha256",
                "document",
                "base",
                "name",
                "requestId",
            ],
            &[],
        )?;
        let (opening, revision) = opening_key(payload)?;
        let digest = source_digest(payload, "sourceSha256")?;
        self.sweep();
        let state = &self.openings[self.head(opening, revision)?];
        if state.head().1.digest != digest {
            return Err(stale());
        }
        Ok((
            state.original().1.bytes.clone(),
            state.head().1.bytes.clone(),
        ))
    }

    pub(crate) fn action(&mut self, action: &str, payload: Object) -> Result<Value> {
        self.sweep();
        match action {
            "selection" => self.selection(&payload),
            "preview" => self.preview(&payload),
            "accept" => self.accept(&payload),
            "write" => self.write(&payload),
            "undo" => self.undo(&payload),
            "history" => self.history(&payload),
            "restore" => self.restore(&payload),
            "format" => self.format(&payload),
            _ => Err(ApiError(404, "Not found.")),
        }
    }

    fn selection(&mut self, payload: &Object) -> Result<Value> {
        wire::fields(
            payload,
            &[
                "opening",
                "revision",
                "sourceSha256",
                "row",
                "start",
                "end",
                "expectedOld",
            ],
            &[],
        )?;
        let (opening_id, revision) = opening_key(payload)?;
        let row_id = key(payload, "row")?;
        let digest = source_digest(payload, "sourceSha256")?;
        let before = passage(&payload["expectedOld"])?;
        let (start, end) = offsets(payload)
            .filter(|(start, end)| start < end)
            .ok_or(ApiError(422, "Expected a nonempty original scalar range."))?;
        let opening = &self.openings[self.head(opening_id, revision)?];
        let source = &opening.head().1;
        let row = opening.row(row_id)?;
        if source.digest != digest {
            return Err(stale());
        }
        if !row.editable || scalar_range(&row.text, start, end) != Some(before) {
            return Err(ApiError(
                422,
                "Selection is read-only or does not match the original range.",
            ));
        }
        let doc = native_open(&source.bytes)?;
        stage_range(&doc, paragraph(&doc, row.index)?, start, end, before)?;
        opening.check_live()?;
        let id = handle();
        let reply = json!({"selection": id});
        let selected = Selection {
            id,
            opening: opening_id.to_owned(),
            revision: revision.to_owned(),
            expires: Instant::now() + SELECTION_TTL,
            slot: row.index,
            start,
            end,
            before: before.to_owned(),
        };
        remember(&mut self.selections, selected, MAX_SELECTIONS);
        Ok(reply)
    }

    fn preview(&mut self, payload: &Object) -> Result<Value> {
        wire::fields(payload, &["selection", "replacement"], &["trackedAuthor"])?;
        let selection = key(payload, "selection")?;
        let after = passage(&payload["replacement"])?;
        let author = payload
            .get("trackedAuthor")
            .map(|value| {
                value
                    .as_str()
                    .filter(|author| {
                        !author.trim().is_empty()
                            && author.chars().count() <= 256
                            && !invalid_single_line(author)
                    })
                    .ok_or(ApiError(
                        422,
                        "Tracked edits require a bounded, single-line author name.",
                    ))
            })
            .transpose()?;
        let selected = self
            .selections
            .iter()
            .find(|record| record.id == selection)
            .ok_or_else(stale)?;
        let opening = &self.openings[self.head(&selected.opening, &selected.revision)?];
        let source = &opening.head().1;
        let doc = native_open(&source.bytes)?;
        let target = paragraph(&doc, selected.slot)?;
        let (output, rows) = if let Some(author) = author {
            changed(
                source,
                stage_tracked(&doc, target, selected, after, author)?,
            )?
        } else {
            let staged = stage_range(&doc, target, selected.start, selected.end, after)?;
            if after == selected.before {
                (source.clone(), None)
            } else {
                changed(
                    source,
                    staged
                        .to_docx()
                        .map_err(|_| ApiError(422, "rocx could not encode the reviewed edit."))?,
                )?
            }
        };
        opening.check_live()?;
        let now = Instant::now();
        if selected.expires <= now {
            return Err(stale());
        }
        let id = handle();
        let reply = json!({"preview": id, "outputSha256": output.digest, "before": selected.before, "after": after});
        let preview = Preview {
            id,
            opening: selected.opening.clone(),
            revision: selected.revision.clone(),
            expires: now + PREVIEW_TTL,
            output,
            rows,
        };
        remember(&mut self.previews, preview, MAX_PREVIEWS);
        Ok(reply)
    }

    fn accept(&mut self, payload: &Object) -> Result<Value> {
        wire::fields(
            payload,
            &["opening", "revision", "preview", "outputSha256"],
            &[],
        )?;
        let (opening, revision) = opening_key(payload)?;
        let id = key(payload, "preview")?;
        let digest = source_digest(payload, "outputSha256")?;
        let index = self.head(opening, revision)?;
        let position = self
            .previews
            .iter()
            .position(|preview| {
                preview.id == id
                    && preview.opening == opening
                    && preview.revision == revision
                    && preview.output.digest == digest
            })
            .ok_or_else(stale)?;
        let preview = self.previews.remove(position).expect("position found");
        match preview.rows {
            Some(rows) => self.publish(index, preview.output, rows, Publish::Edit),
            None => Ok(self.openings[index].model()),
        }
    }

    fn write(&mut self, payload: &Object) -> Result<Value> {
        wire::fields(
            payload,
            &[
                "opening",
                "revision",
                "sourceSha256",
                "row",
                "expectedOld",
                "text",
            ],
            &[],
        )?;
        let (opening_id, revision) = opening_key(payload)?;
        let row_id = key(payload, "row")?;
        let digest = source_digest(payload, "sourceSha256")?;
        let bounded = |name| {
            string(payload, name)
                .filter(|text| text.chars().count() <= MAX_ROW_TEXT)
                .ok_or(ApiError(422, "Expected bounded paragraph text."))
        };
        let (before, after) = (bounded("expectedOld")?, bounded("text")?);
        let index = self.head(opening_id, revision)?;
        let opening = &self.openings[index];
        let source = &opening.head().1;
        let row = opening.row(row_id)?;
        if source.digest != digest || row.text != before {
            return Err(stale());
        }
        let read_only = || ApiError(422, "This row is read-only for direct writing.");
        if row.scalar_len.is_none() {
            return Err(read_only());
        }
        let doc = native_open(&source.bytes)?;
        let target = paragraph(&doc, row.index)?;
        if target.text != before {
            return Err(stale());
        }
        if before.contains(line_break)
            || target
                .inline_items
                .iter()
                .any(|item| matches!(item, ImportedInline::Break(_)))
        {
            return Err(ApiError(
                422,
                "Paragraphs with embedded breaks are read-only for direct writing.",
            ));
        }
        if !row.editable || title_style(target) {
            return Err(read_only());
        }
        if after.contains(line_break) {
            return Err(ApiError(
                422,
                "Splitting DOCX paragraphs is not supported; use single-line text.",
            ));
        }
        if invalid_single_line(before) || invalid_single_line(after) {
            return Err(ApiError(
                422,
                "Direct writing requires single-line XML text without tabs.",
            ));
        }
        let (output, rows) = if let Some(bytes) = stage_write(&doc, target, before, after)? {
            changed(source, bytes)?
        } else {
            (source.clone(), None)
        };
        opening.check_live()?;
        match rows {
            Some(rows) => self.publish(index, output, rows, Publish::Edit),
            None => Ok(opening.model()),
        }
    }

    fn format(&mut self, payload: &Object) -> Result<Value> {
        wire::fields(
            payload,
            &[
                "opening",
                "revision",
                "sourceSha256",
                "row",
                "start",
                "end",
                "kind",
                "value",
            ],
            &[],
        )?;
        let (opening, revision) = opening_key(payload)?;
        let row_id = key(payload, "row")?;
        let digest = source_digest(payload, "sourceSha256")?;
        let kind = string(payload, "kind").ok_or(ApiError(422, "Unsupported format kind."))?;
        formatting::validate(kind, &payload["value"])?;
        let (start, end) = offsets(payload)
            .filter(|(start, end)| start <= end)
            .ok_or(ApiError(422, "Expected an ordered scalar range."))?;
        if matches!(kind, "bold" | "italic") && start == end {
            return Err(ApiError(422, "Expected a nonempty scalar range."));
        }
        let index = self.head(opening, revision)?;
        let opening = &self.openings[index];
        let source = &opening.head().1;
        let row = opening.row(row_id)?;
        if source.digest != digest {
            return Err(stale());
        }
        if !(row.editable
            || kind == "objectTools"
            || matches!(
                kind,
                "textTools" | "listTools" | "insertTools" | "reviewTools"
            ) && row.scalar_len.is_some())
            || end > row.scalar_len.unwrap_or_default()
            || matches!(kind, "bold" | "italic" | "style")
                && row.formatting.get("formatCandidate") != Some(&Value::Bool(true))
        {
            return Err(ApiError(
                422,
                "Formatting target is read-only or the range is invalid.",
            ));
        }
        if kind == "textTools" && !row.formatting.contains_key("textTools") {
            return Err(formatting::unsupported());
        }
        let doc = native_open(&source.bytes)?;
        let target = formatting::Target {
            slot: row.index,
            start,
            end,
            kind,
            value: &payload["value"],
        };
        let output = match kind {
            "objectTools" => object_tools::apply(&doc, row.index, start, end, target.value)?,
            "reviewTools" => review_tools::apply(&doc, row.index, target.value)?,
            "listTools" => {
                Lists::read(&doc).apply(paragraph(&doc, row.index)?, row.index, target.value)?
            }
            "insertTools" => Inserts::read(&doc).apply(paragraph(&doc, row.index)?, target)?,
            _ => formatting::apply(&doc, &source.bytes, paragraph(&doc, row.index)?, target)?,
        };
        opening.check_live()?;
        if let Some(data) = output {
            if same_package_payloads(&source.bytes, &data).unwrap_or(false) {
                return Ok(opening.model());
            }
            let (output, projection) = changed(source, data)?;
            if let Some(projection) = projection {
                return self.publish(index, output, projection, Publish::Edit);
            }
        }
        Ok(opening.model())
    }

    fn undo(&mut self, payload: &Object) -> Result<Value> {
        wire::fields(payload, &["opening", "revision"], &[])?;
        let (opening, revision) = opening_key(payload)?;
        let index = self.head(opening, revision)?;
        let state = &self.openings[index];
        let Some(output) = state.undo.back().cloned() else {
            return Ok(state.model());
        };
        let rows = project(&output.bytes)?;
        self.publish(index, output, rows, Publish::Undo)
    }

    fn history(&self, payload: &Object) -> Result<Value> {
        wire::fields(payload, &["opening", "revision"], &[])?;
        let (id, revision) = opening_key(payload)?;
        let opening = &self.openings[self.head(id, revision)?];
        let entries = opening
            .revisions
            .iter()
            .rev()
            .map(|(id, saved)| {
                json!({
                    "revision": id, "sourceSha256": saved.digest, "current": id == revision,
                    "original": id == &opening.original().0,
                })
            })
            .collect::<Vec<_>>();
        Ok(json!({"entries": entries}))
    }

    fn restore(&mut self, payload: &Object) -> Result<Value> {
        wire::fields(payload, &["opening", "revision", "target"], &[])?;
        let (opening, revision) = opening_key(payload)?;
        let target = key(payload, "target")?;
        let index = self.head(opening, revision)?;
        let state = &self.openings[index];
        let (_, output) = state
            .revisions
            .iter()
            .find(|(id, _)| id == target)
            .ok_or_else(missing_revision)?;
        let rows = project(&output.bytes)?;
        self.publish(index, output.clone(), rows, Publish::Restore)
    }
}

fn project(bytes: &[u8]) -> Result<Projection> {
    let leading_title = preserving_leading_title(bytes).map_err(|_| {
        ApiError(
            422,
            "Unsupported DOCX package; no preserving edit available.",
        )
    })?;
    let doc = native_open(bytes)?;
    if doc.body().len() > MAX_ROWS {
        return Err(ApiError(413, "DOCX has too many body blocks."));
    }
    let mut total = 0;
    let mut rows = Vec::new();
    let mut probes = Vec::new();
    for (index, block) in doc.body().iter().enumerate() {
        let (text, scalar_len, editable) = match block {
            BodyBlock::Paragraph(paragraph) => {
                let text = &paragraph.text;
                let editable = !(paragraph.has_opaque_content || index == 0 && leading_title);
                if !paragraph.has_opaque_content && !invalid_single_line(text) {
                    probes.push((index, insertion(paragraph, 0, "x")));
                }
                (text.as_str(), Some(text.chars().count()), editable)
            }
            BodyBlock::Table(_) => ("[Table — read-only]", None, false),
            _ => ("[Unsupported body block — read-only]", None, false),
        };
        total += scalar_len.unwrap_or_else(|| text.chars().count());
        if total > MAX_ROW_TEXT {
            return Err(ApiError(413, "DOCX projection exceeds the text limit."));
        }
        rows.push(Row {
            id: handle(),
            text: text.to_owned(),
            index,
            scalar_len,
            editable,
            writable: false,
            formatting: Object::new(),
        });
    }
    // Approve ordinary documents with one native pass. Isolate rejected
    // targets only if a batch contains an unsupported or protected paragraph.
    let mut groups = vec![probes.as_slice()];
    while let Some(group) = groups.pop() {
        if group.is_empty() {
            continue;
        }
        let edits = group
            .iter()
            .map(|(_, probe)| probe.clone())
            .collect::<Vec<_>>();
        if doc
            .preview_edits(EditBatch {
                text_insertions: &edits,
                ..Default::default()
            })
            .is_ok()
        {
            for (index, _) in group {
                rows[*index].writable = true;
            }
        } else if group.len() > 1 {
            let (left, right) = group.split_at(group.len() / 2);
            groups.extend([left, right]);
        }
    }
    let styles = formatting::Styles::read(&doc, bytes);
    let format_profile = formatting::source_profile(bytes)
        .filter(|profile| profile.len() == rows.len())
        .unwrap_or_default();
    let lists = Lists::read(&doc);
    let inserts = Inserts::read(&doc);
    let mut object_budget = object_tools::PROBE_LIMIT;
    for (row, block) in rows.iter_mut().zip(doc.body()) {
        if let BodyBlock::Paragraph(paragraph) = block {
            row.formatting = styles.row(
                paragraph,
                row.editable,
                row.writable && format_profile.get(row.index) == Some(&true),
            );
            row.formatting
                .insert("listTools".into(), lists.row(paragraph, row.index));
            if let Some(model) = inserts.row(paragraph, row.index) {
                row.formatting.insert("insertTools".into(), model);
            }
            row.formatting.insert(
                "reviewTools".into(),
                review_tools::row(paragraph, row.index),
            );
            row.writable &= row.editable && !title_style(paragraph);
        }
        if let Some(model) = object_tools::row(&doc, block, &mut object_budget) {
            row.formatting.insert("objectTools".into(), model);
        }
    }
    let mut catalog = styles.catalog();
    catalog["listTools"] = lists.catalog();
    catalog["insertTools"] = inserts.catalog();
    catalog["reviewTools"] = review_tools::catalog(&doc);
    Ok(Projection { rows, catalog })
}

pub(crate) fn native_open(bytes: &[u8]) -> Result<ImportedDocument> {
    ImportedDocument::open_with_limits(
        bytes,
        ReadLimits {
            max_parts: MAX_PARTS,
            max_part_bytes: MAX_EXPANDED,
            max_expanded_bytes: MAX_EXPANDED,
        },
    )
    .map_err(|_| ApiError(422, "rocx cannot open this DOCX for preserving edits."))
}

fn title_style(paragraph: &ImportedParagraph) -> bool {
    matches!(paragraph.layout.get(&LayoutField::StyleId), Some(LayoutValue::Token(style)) if style == "Title")
}

fn paragraph(doc: &ImportedDocument, slot: usize) -> Result<&ImportedParagraph> {
    match doc.body().get(slot) {
        Some(BodyBlock::Paragraph(paragraph)) => Ok(paragraph),
        _ => Err(stale()),
    }
}

fn insertion(paragraph: &ImportedParagraph, position: usize, text: &str) -> TextInsertion {
    TextInsertion {
        target: paragraph.anchor.clone(),
        position,
        text: text.to_owned(),
    }
}

fn range(paragraph: &ImportedParagraph, start: usize, end: usize, text: &str) -> TextRangeEdit {
    TextRangeEdit {
        target: paragraph.anchor.clone(),
        start,
        end,
        text: text.to_owned(),
    }
}

fn stage_range(
    doc: &ImportedDocument,
    paragraph: &ImportedParagraph,
    start: usize,
    end: usize,
    text: &str,
) -> Result<EditPreview> {
    doc.preview_edits(EditBatch {
        ranges: &[range(paragraph, start, end, text)],
        ..Default::default()
    })
    .map_err(|_| ApiError(422, "rocx does not support editing this range."))
}

fn stage_write(
    doc: &ImportedDocument,
    target: &ImportedParagraph,
    before: &str,
    after: &str,
) -> Result<Option<Vec<u8>>> {
    let error = |_| {
        ApiError(
            422,
            if before.is_empty() {
                "This empty paragraph has unsupported markup or is in a protected range."
            } else {
                "Direct writing requires a plain, unprotected body paragraph."
            },
        )
    };
    let unchanged = before == after;
    let (start, end, inserted) = if unchanged {
        if before.is_empty() {
            (0, 0, "x")
        } else {
            (0, before.chars().count(), before)
        }
    } else {
        let start = before
            .chars()
            .zip(after.chars())
            .take_while(|(a, b)| a == b)
            .count();
        let (old_len, new_len) = (before.chars().count(), after.chars().count());
        let suffix = before
            .chars()
            .rev()
            .zip(after.chars().rev())
            .take(old_len.min(new_len) - start)
            .take_while(|(a, b)| a == b)
            .count();
        (
            start,
            old_len - suffix,
            scalar_range(after, start, new_len - suffix).expect("bounded splice"),
        )
    };
    let staged = if start == end {
        doc.preview_edits(EditBatch {
            text_insertions: &[insertion(target, start, inserted)],
            ..Default::default()
        })
    } else {
        doc.preview_edits(EditBatch {
            ranges: &[range(target, start, end, inserted)],
            ..Default::default()
        })
    }
    .map_err(error)?;
    if unchanged {
        Ok(None)
    } else {
        staged.to_docx().map(Some).map_err(error)
    }
}

fn stage_tracked(
    doc: &ImportedDocument,
    target: &ImportedParagraph,
    selected: &Selection,
    after: &str,
    author: &str,
) -> Result<Vec<u8>> {
    let unsupported = || ApiError(422, "rocx does not support tracking this replacement.");
    if after.is_empty()
        || after == selected.before
        || target.has_opaque_content
        || target.mark_revision.is_some()
    {
        return Err(unsupported());
    }
    let mut offset = 0;
    let mut candidate = None;
    for node in &target.inline_structure {
        let ImportedInlineNode::Run(run) = node else {
            return Err(unsupported());
        };
        if run.property_revision.is_some() {
            return Err(unsupported());
        }
        let start = offset;
        for item in &run.items {
            let ImportedInline::Text(text) = item else {
                return Err(unsupported());
            };
            offset += text.chars().count();
        }
        if selected.start == start && selected.end == offset && run.items.len() == 1 {
            candidate = Some(&run.anchor);
        }
    }
    if scalar_range(&target.text, selected.start, selected.end) != Some(selected.before.as_str()) {
        return Err(unsupported());
    }
    doc.preview_tracked_text(
        candidate.ok_or_else(unsupported)?,
        TrackedText::Replace(after.into()),
        author,
        None,
    )
    .and_then(|staged| staged.to_docx())
    .map_err(|_| unsupported())
}

fn changed(source: &Revision, bytes: Vec<u8>) -> Result<(Revision, Option<Projection>)> {
    if bytes.as_slice() == source.bytes.as_ref() {
        return Ok((source.clone(), None));
    }
    if bytes.len() > MAX_DOCX {
        return Err(ApiError(413, "Edited DOCX exceeds the output limit."));
    }
    let rows = project(&bytes)?;
    Ok((Revision::new(bytes.into()), Some(rows)))
}

fn remember<T>(records: &mut VecDeque<T>, record: T, limit: usize) {
    if records.len() == limit {
        records.pop_front();
    }
    records.push_back(record);
}

fn handle() -> String {
    let mut bytes = [0; 24];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn valid_handle(handle: Option<&str>) -> Result<&str> {
    handle
        .filter(|value| !value.is_empty() && value.chars().count() <= 64)
        .ok_or(ApiError(400, "Invalid handle."))
}

fn string<'a>(payload: &'a Object, name: &str) -> Option<&'a str> {
    payload.get(name).and_then(Value::as_str)
}

fn key<'a>(payload: &'a Object, name: &str) -> Result<&'a str> {
    valid_handle(string(payload, name))
}

fn opening_key(payload: &Object) -> Result<(&str, &str)> {
    Ok((key(payload, "opening")?, key(payload, "revision")?))
}

fn source_digest<'a>(payload: &'a Object, name: &str) -> Result<&'a str> {
    string(payload, name)
        .filter(|value| {
            value.len() == 64
                && value
                    .bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        })
        .ok_or(ApiError(400, "Invalid SHA-256 digest."))
}

fn offsets(payload: &Object) -> Option<(usize, usize)> {
    Some((
        payload.get("start")?.as_u64()?.try_into().ok()?,
        payload.get("end")?.as_u64()?.try_into().ok()?,
    ))
}

pub(crate) fn scalar_range(text: &str, start: usize, end: usize) -> Option<&str> {
    let position = |index| {
        text.char_indices()
            .map(|(i, _)| i)
            .chain([text.len()])
            .nth(index)
    };
    text.get(position(start)?..position(end)?)
}

fn passage(value: &Value) -> Result<&str> {
    value
        .as_str()
        .filter(|text| text.chars().count() <= MAX_PASSAGE && !invalid_single_line(text))
        .ok_or(ApiError(
            422,
            "Passage must be bounded, single-line XML text.",
        ))
}

fn line_break(c: char) -> bool {
    matches!(c, '\r' | '\n' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

pub(crate) fn invalid_single_line(text: &str) -> bool {
    text.contains(|c| matches!(c, '\0'..='\u{1f}' | '\u{fffe}' | '\u{ffff}') || line_break(c))
}

fn stale() -> ApiError {
    ApiError(409, "Opening, revision, or review is no longer current.")
}

fn missing_revision() -> ApiError {
    ApiError(404, "Committed revision is unavailable.")
}
