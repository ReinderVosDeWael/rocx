//! Snapshot-scoped review metadata and privately staged dispositions.

use crate::{ApiError, Result, formatting::unsupported, json::fields, session::native_open};
use rocx::{
    TextRevisionAction,
    editor::{
        BodyBlock, EntryKind, ImportedDocument, ImportedInline, ImportedInlineNode,
        ImportedParagraph, ImportedStoryBlock, InlineAnchor, ParagraphAnchor,
    },
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const MAX_BATCH: usize = 64;
const MAX_COMMENTS: usize = 128;
const EXCERPT: usize = 256;

#[derive(Clone, Copy)]
enum Target<'a> {
    Paragraph(&'a ParagraphAnchor),
    Inline(&'a InlineAnchor),
}

struct Site<'a> {
    target: Option<Target<'a>>,
    kind: &'static str,
    id: Option<&'a str>,
    author: Option<&'a str>,
    date: Option<&'a str>,
    nodes: &'a [ImportedInlineNode],
}

impl Site<'_> {
    fn model(&self, slot: usize, index: usize) -> Value {
        let target = format!("{slot}:{index}");
        let kind = if matches!(self.target, Some(Target::Paragraph(_))) {
            format!("paragraph {}", self.kind)
        } else {
            self.kind.to_owned()
        };
        let mut text = Excerpt::default();
        for node in self.nodes {
            if let ImportedInlineNode::Run(run) = node {
                text.items(&run.items);
            }
        }
        json!({
            "target": target, "kind": kind, "id": self.id, "author": self.author,
            "date": self.date, "text": text.finish(), "reviewable": self.target.is_some(),
        })
    }
}

fn sites(paragraph: &ImportedParagraph) -> Vec<Site<'_>> {
    let nodes = paragraph.inline_structure.as_slice();
    if let Some(mark) = &paragraph.mark_revision {
        let nodes = if let [ImportedInlineNode::Revision(wrapper)] = nodes {
            &wrapper.children
        } else {
            nodes
        };
        return vec![Site {
            target: Some(Target::Paragraph(&paragraph.anchor)),
            kind: mark.kind,
            id: mark.id.as_deref(),
            author: mark.author.as_deref(),
            date: mark.date.as_deref(),
            nodes,
        }];
    }
    nodes
        .iter()
        .filter_map(|node| match node {
            ImportedInlineNode::Revision(wrapper) => Some(Site {
                target: matches!(wrapper.kind, "insertion" | "deletion")
                    .then_some(Target::Inline(&wrapper.anchor)),
                kind: wrapper.kind,
                id: wrapper.id.as_deref(),
                author: wrapper.author.as_deref(),
                date: wrapper.date.as_deref(),
                nodes: &wrapper.children,
            }),
            ImportedInlineNode::Run(run) => run.property_revision.as_ref().map(|mark| Site {
                target: Some(Target::Inline(&run.anchor)),
                kind: mark.kind,
                id: mark.id.as_deref(),
                author: mark.author.as_deref(),
                date: mark.date.as_deref(),
                nodes: std::slice::from_ref(node),
            }),
            _ => None,
        })
        .collect()
}

pub(crate) fn row(paragraph: &ImportedParagraph, slot: usize) -> Value {
    let revisions = sites(paragraph)
        .iter()
        .enumerate()
        .map(|(index, site)| site.model(slot, index))
        .collect::<Vec<_>>();
    json!({"revisions": revisions})
}

fn all_sites(doc: &ImportedDocument) -> impl Iterator<Item = Site<'_>> {
    doc.body()
        .iter()
        .filter_map(|block| match block {
            BodyBlock::Paragraph(paragraph) => Some(sites(paragraph)),
            _ => None,
        })
        .flatten()
}

pub(crate) fn catalog(doc: &ImportedDocument) -> Value {
    let (mut count, mut unsupported) = (0usize, 0usize);
    for site in all_sites(doc) {
        if site.target.is_some() {
            count += 1;
        } else {
            unsupported += 1;
        }
    }
    let (comments, total) = comments(doc).unwrap_or_default();
    json!({
        "reviewableCount": count, "unsupportedCount": unsupported, "bulkLimit": MAX_BATCH,
        "comments": comments, "commentCount": total,
    })
}

fn comments(doc: &ImportedDocument) -> Option<(Vec<Value>, Option<usize>)> {
    let entries = doc
        .entry_stories()
        .ok()?
        .iter()
        .filter(|entry| entry.kind == EntryKind::Comment)
        .collect::<Vec<_>>();
    let markers = doc.body_range_markers().ok()?;
    let mut by_id = BTreeMap::<_, Vec<Value>>::new();
    for mark in &markers {
        if matches!(mark.kind, "commentRangeStart" | "commentRangeEnd")
            && let Some(id) = &mark.id
        {
            by_id
                .entry(id)
                .or_default()
                .push(json!({"block": mark.body_index + 1, "kind": mark.kind}));
        }
    }
    let comments = entries
        .iter()
        .take(MAX_COMMENTS)
        .map(|entry| {
            let mut text = Excerpt::default();
            let mut paragraphs = entry.blocks().iter().filter_map(|block| match block {
                ImportedStoryBlock::Paragraph(items) => Some(items),
                _ => None,
            });
            if let Some(first) = paragraphs.next() {
                text.items(first);
                for items in paragraphs {
                    text.push("\n");
                    text.items(items);
                    if text.clipped {
                        break;
                    }
                }
            }
            json!({
                "id": entry.id, "author": entry.author, "date": entry.date, "text": text.finish(),
                "bodyMarkers": by_id.get(&entry.id).map(Vec::as_slice).unwrap_or_default(),
            })
        })
        .collect();
    Some((comments, Some(entries.len())))
}

#[derive(Default)]
struct Excerpt {
    value: String,
    total: usize,
    clipped: bool,
}

impl Excerpt {
    fn push(&mut self, chunk: &str) {
        for c in chunk.chars() {
            if self.total == EXCERPT {
                self.clipped = true;
                return;
            }
            self.value.push(c);
            self.total += 1;
        }
    }

    fn items(&mut self, items: &[ImportedInline]) {
        for item in items {
            if self.clipped {
                break;
            }
            match item {
                ImportedInline::Text(text) => self.push(text),
                ImportedInline::Tab => self.push("\t"),
                ImportedInline::Break(_) => self.push("\n"),
                _ => {}
            }
        }
    }

    fn finish(mut self) -> String {
        if self.clipped {
            self.value.push('…');
        }
        self.value
    }
}

pub(crate) fn apply(
    doc: &ImportedDocument,
    slot: usize,
    options: &Value,
) -> Result<Option<Vec<u8>>> {
    let options = options.as_object().ok_or_else(unsupported)?;
    let command = options
        .get("command")
        .and_then(Value::as_str)
        .ok_or_else(unsupported)?;
    let action = match command {
        "accept" | "acceptAll" => TextRevisionAction::Accept,
        "reject" | "rejectAll" => TextRevisionAction::Reject,
        _ => return Err(unsupported()),
    };
    if matches!(command, "acceptAll" | "rejectAll") {
        fields(options, &["command"], &[]).map_err(|_| unsupported())?;
        return bulk(doc, action);
    }
    fields(options, &["command", "target"], &[]).map_err(|_| unsupported())?;
    let target = options["target"].as_str().ok_or_else(unsupported)?;
    let Some(BodyBlock::Paragraph(paragraph)) = doc.body().get(slot) else {
        return Err(unsupported());
    };
    let target = sites(paragraph)
        .iter()
        .enumerate()
        .find_map(|(index, site)| {
            (target == format!("{slot}:{index}"))
                .then_some(site.target)
                .flatten()
        })
        .ok_or_else(unsupported)?;
    stage(doc, target, action).map(Some)
}

fn stage(
    doc: &ImportedDocument,
    target: Target<'_>,
    action: TextRevisionAction,
) -> Result<Vec<u8>> {
    let preview = match target {
        Target::Paragraph(anchor) => doc.preview_paragraph_revision(anchor, action),
        Target::Inline(anchor) => doc.preview_revision(anchor, action, None),
    };
    preview
        .and_then(|preview| preview.to_docx())
        .map_err(|_| unsupported())
}

fn bulk(doc: &ImportedDocument, action: TextRevisionAction) -> Result<Option<Vec<u8>>> {
    fn targets(doc: &ImportedDocument) -> Vec<Target<'_>> {
        all_sites(doc)
            .filter_map(|site| site.target)
            .take(MAX_BATCH + 1)
            .collect()
    }
    let initial = targets(doc);
    if initial.len() > MAX_BATCH {
        return Err(unsupported());
    }
    let Some(&last) = initial.last() else {
        return Ok(None);
    };
    let mut output = stage(doc, last, action)?;
    // All intermediate bytes stay private to the request. Resolve the next
    // anchor only after reopening, and require exactly one consumed site.
    for expected in (0..initial.len()).rev() {
        if output.len() > rocx::editor_demo::MAX_DOCX {
            return Err(ApiError(413, "Edited DOCX exceeds the output limit."));
        }
        let next = native_open(&output)?;
        let sites = targets(&next);
        if sites.len() != expected {
            return Err(unsupported());
        }
        let Some(&last) = sites.last() else {
            break;
        };
        output = stage(&next, last, action)?;
    }
    Ok(Some(output))
}
