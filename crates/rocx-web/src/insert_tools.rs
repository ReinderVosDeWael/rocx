//! Insert and page-layout wire commands; never follow an authored hyperlink.

use crate::{
    Result,
    formatting::{self, Target, unsupported},
    json::{Object, fields},
    session::invalid_single_line,
};
use rocx::{
    BookmarkName, BreakType, Component, HeaderFooterType, HyperlinkTarget, Paragraph,
    ResolvedBlock, ResolvedHyperlink, ResolvedInline, RunFormat, Underline,
    editor::{
        BlockEdit, BodyRangeMarker, EditBatch, EntryKind, ImportedDocument, ImportedInline,
        ImportedInlineNode, ImportedParagraph, ImportedRun, ImportedSection, ImportedStory,
        InlineAction, InlineEdit, LayoutEdit, LayoutField as F, LayoutValue as L,
        NoteReferenceEdit, SectionStoryKind, StoryReferenceEdit, TextInsertion,
    },
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

type Layout = BTreeMap<F, L>;
type Edits = Vec<(F, Option<L>)>;

const SIDES: [F; 4] = [F::MarginLeft, F::MarginRight, F::MarginTop, F::MarginBottom];
const RULES: [(&str, F); 4] = [
    ("keepWithNext", F::KeepWithNext),
    ("keepTogether", F::KeepTogether),
    ("widowControl", F::WidowControl),
    ("pageBreakBefore", F::PageBreakBefore),
];

pub(crate) struct Inserts<'a> {
    doc: &'a ImportedDocument,
    sections: Vec<ImportedSection>,
    stories: Option<Vec<ImportedStory>>,
    markers: Vec<BodyRangeMarker>,
    bookmarks: Vec<String>,
}

impl<'a> Inserts<'a> {
    pub(crate) fn read(doc: &'a ImportedDocument) -> Self {
        let markers = doc.body_range_markers().unwrap_or_default();
        let bookmarks = bookmarks(&markers);
        let sections = doc.sections().unwrap_or_default();
        let stories = doc.stories().ok();
        Self {
            doc,
            sections,
            stories,
            markers,
            bookmarks,
        }
    }

    pub(crate) fn catalog(&self) -> Value {
        json!({"bookmarks": self.bookmarks})
    }

    fn section(&self, slot: usize) -> Option<(usize, &ImportedSection)> {
        let mut previous_end = 0;
        let mut owner = None;
        for (index, section) in self.sections.iter().enumerate() {
            if previous_end > section.body_start || section.body_start > section.body_end {
                return None;
            }
            if (section.body_start..section.body_end).contains(&slot) {
                owner = Some((index, section));
            }
            previous_end = section.body_end;
        }
        owner
    }

    fn can_create_story(&self, index: usize, kind: SectionStoryKind) -> bool {
        index + 1 == self.sections.len()
            && self.stories.as_ref().is_some_and(|stories| {
                !stories.iter().any(|story| {
                    story.section_index == index
                        && story.kind == kind
                        && story.variant == HeaderFooterType::Default
                })
            })
    }

    pub(crate) fn row(&self, p: &ImportedParagraph, slot: usize) -> Option<Value> {
        if p.has_opaque_content || p.mark_revision.is_some() || self.stories.is_none() {
            return None;
        }
        let runs = plain_runs(p);
        let rules = RULES
            .iter()
            .map(|(key, field)| {
                let value = match p.layout.get(field) {
                    Some(L::Boolean(value)) => Some(*value),
                    _ => None,
                };
                ((*key).into(), json!(value))
            })
            .collect::<Object>();
        let mut row = json!({
            "inline": runs.as_ref().is_some_and(|runs| !runs.is_empty()),
            "symbol": runs.is_some(), "rules": rules,
        });
        if let Some((index, section)) = self.section(slot) {
            let l = &section.layout;
            row["section"] = json!({
                "number": index + 1, "width": amount(l, F::PageWidth), "height": amount(l, F::PageHeight),
                "orientation": token(l, F::Orientation), "margins": SIDES.map(|field| amount(l, field)),
                "columns": amount(l, F::ColumnCount), "pageStart": amount(l, F::PageStart),
                "pageFormat": token(l, F::PageFormat), "canPageSetup": complete_geometry(l),
                "canUseMultipleColumns": column_room(l, 2), "canUseThreeColumns": column_room(l, 3),
                "canSplit": can_split(section, slot),
                "canCreateHeader": self.can_create_story(index, SectionStoryKind::Header),
                "canCreateFooter": self.can_create_story(index, SectionStoryKind::Footer),
            });
        }
        Some(row)
    }

    pub(crate) fn apply(
        &self,
        p: &ImportedParagraph,
        target: Target<'_>,
    ) -> Result<Option<Vec<u8>>> {
        if p.has_opaque_content || p.mark_revision.is_some() {
            return Err(unsupported());
        }
        let options = target.value.as_object().ok_or_else(unsupported)?;
        let command = options
            .get("command")
            .and_then(Value::as_str)
            .ok_or_else(unsupported)?;
        let keys =
            |required, optional| fields(options, required, optional).map_err(|_| unsupported());
        let (start, end) = (target.start, target.end);
        let preview = match command {
            "link" | "bookmarkLink" => {
                keys(&["command", "target"][..], &["label"][..])?;
                self.link(p, start, end, options, command == "bookmarkLink")?
            }
            "bookmark" => {
                keys(&["command", "name"], &[])?;
                self.bookmark(
                    p,
                    start,
                    end,
                    options["name"].as_str().ok_or_else(unsupported)?,
                )?
            }
            "symbol" => {
                keys(&["command", "text"], &[])?;
                let symbol = options["text"]
                    .as_str()
                    .filter(|s| ["©", "®", "™", "°", "±", "×", "—", "§", "✓", "•"].contains(s))
                    .ok_or_else(unsupported)?;
                if start != end {
                    return Err(unsupported());
                }
                let text = TextInsertion {
                    target: p.anchor.clone(),
                    position: start,
                    text: symbol.into(),
                };
                self.doc
                    .preview_edits(EditBatch {
                        text_insertions: &[text],
                        ..Default::default()
                    })
                    .and_then(|preview| preview.to_docx())
                    .map_err(|_| unsupported())?
            }
            "lineBreak" | "pageBreak" | "columnBreak" => {
                keys(&["command"], &[])?;
                let runs = plain_runs(p).ok_or_else(unsupported)?;
                let run = after_run(&runs, start, end).ok_or_else(unsupported)?;
                let kind = match command {
                    "lineBreak" => BreakType::Line,
                    "pageBreak" => BreakType::Page,
                    _ => BreakType::Column,
                };
                self.inline(
                    run,
                    InlineAction::InsertAfter(ResolvedInline::Break {
                        kind,
                        format: RunFormat::default(),
                        comment: None,
                    }),
                )?
            }
            "footnote" | "endnote" => {
                keys(&["command", "text"], &[])?;
                self.note(
                    p,
                    start,
                    end,
                    command,
                    bounded_text(&options["text"], 512).ok_or_else(unsupported)?,
                )?
            }
            "keepRules" => {
                if options.len() == 1 {
                    return Err(unsupported());
                }
                let edits = options
                    .iter()
                    .filter(|(key, _)| *key != "command")
                    .map(|(key, value)| {
                        let field = RULES
                            .iter()
                            .find_map(|(name, field)| (*name == key).then_some(*field))
                            .ok_or_else(unsupported)?;
                        let value = if value.is_null() {
                            None
                        } else {
                            Some(L::Boolean(value.as_bool().ok_or_else(unsupported)?))
                        };
                        Ok((field, value))
                    })
                    .collect::<Result<Vec<_>>>()?;
                return formatting::apply_layout(self.doc, p, &edits);
            }
            "sectionBreak" | "header" | "footer" | "columns" | "pageNumbering" | "pageSetup" => {
                self.section_edit(p, &target, command, options)?
            }
            _ => return Err(unsupported()),
        };
        Ok(Some(preview))
    }

    fn inline(&self, run: &ImportedRun, action: InlineAction) -> Result<Vec<u8>> {
        self.doc
            .preview_edits(EditBatch {
                inline_edits: &[InlineEdit {
                    target: run.anchor.clone(),
                    action,
                }],
                ..Default::default()
            })
            .and_then(|preview| preview.to_docx())
            .map_err(|_| unsupported())
    }

    fn link(
        &self,
        p: &ImportedParagraph,
        start: usize,
        end: usize,
        options: &Object,
        internal: bool,
    ) -> Result<Vec<u8>> {
        let target = options["target"].as_str().ok_or_else(unsupported)?;
        let target = if internal {
            if !self.bookmarks.iter().any(|bookmark| bookmark == target) {
                return Err(unsupported());
            }
            HyperlinkTarget::bookmark(BookmarkName::new(target).map_err(|_| unsupported())?)
        } else {
            external_url(target).ok_or_else(unsupported)?
        };
        let runs = plain_runs(p).ok_or_else(unsupported)?;
        let (run, label) = if start == end {
            (
                after_run(&runs, start, end).ok_or_else(unsupported)?,
                options
                    .get("label")
                    .and_then(|v| bounded_text(v, 256))
                    .ok_or_else(unsupported)?,
            )
        } else {
            let run = runs
                .iter()
                .find(|run| run.start == start && run.end == end)
                .ok_or_else(unsupported)?;
            if options.contains_key("label")
                || run.run.format != RunFormat::default()
                || run.run.has_opaque_formatting
                || run.run.hidden.is_some()
                || !valid_text(run.text, 2048)
            {
                return Err(unsupported());
            }
            (run.run, run.text)
        };
        let link = ResolvedHyperlink::new(
            target,
            vec![ResolvedInline::Text {
                text: label.into(),
                format: RunFormat {
                    underline: Some(Underline::Single),
                    ..Default::default()
                },
                comment: None,
                revision: None,
            }],
            Default::default(),
        )
        .map_err(|_| unsupported())?;
        let inline = ResolvedInline::Hyperlink(link);
        self.inline(
            run,
            if start == end {
                InlineAction::InsertAfter(inline)
            } else {
                InlineAction::Replace(inline)
            },
        )
    }

    fn bookmark(
        &self,
        p: &ImportedParagraph,
        start: usize,
        end: usize,
        name: &str,
    ) -> Result<Vec<u8>> {
        if start == end
            || !bookmark_name(name)
            || self.markers.iter().any(|mark| {
                mark.kind == "bookmarkStart"
                    && mark
                        .name
                        .as_ref()
                        .is_some_and(|old| old.eq_ignore_ascii_case(name))
            })
        {
            return Err(unsupported());
        }
        let runs = plain_runs(p).ok_or_else(unsupported)?;
        let first = runs
            .iter()
            .find(|run| run.start == start)
            .ok_or_else(unsupported)?;
        let last = runs
            .iter()
            .find(|run| run.end == end)
            .ok_or_else(unsupported)?;
        let id = free_id(self.markers.iter().filter_map(|m| m.id.as_deref()));
        self.doc
            .set_paired_range(id, Some(name), Some((&first.run.anchor, &last.run.anchor)))
            .map_err(|_| unsupported())
    }

    fn note(
        &self,
        p: &ImportedParagraph,
        start: usize,
        end: usize,
        name: &str,
        text: &str,
    ) -> Result<Vec<u8>> {
        let runs = plain_runs(p).ok_or_else(unsupported)?;
        let run = after_run(&runs, start, end).ok_or_else(unsupported)?;
        let kind = if name == "footnote" {
            EntryKind::Footnote
        } else {
            EntryKind::Endnote
        };
        let entries = self
            .doc
            .entry_stories()
            .map_err(|_| unsupported())?
            .iter()
            .filter(|e| e.kind == kind)
            .collect::<Vec<_>>();
        let owners = entries
            .iter()
            .map(|e| e.part_name.as_str())
            .collect::<BTreeSet<_>>();
        if owners.len() > 1 {
            return Err(unsupported());
        }
        let default = if kind == EntryKind::Footnote {
            "word/footnotes.xml"
        } else {
            "word/endnotes.xml"
        };
        let owner = owners.first().copied().unwrap_or(default);
        let id = free_id(entries.iter().map(|e| e.id.as_str()));
        self.doc
            .edit_note_reference(
                owner,
                &run.anchor,
                NoteReferenceEdit::Create {
                    id,
                    text: text.into(),
                },
            )
            .map_err(|_| unsupported())
    }

    fn section_edit(
        &self,
        p: &ImportedParagraph,
        target: &Target<'_>,
        command: &str,
        options: &Object,
    ) -> Result<Vec<u8>> {
        let (index, section) = self.section(target.slot).ok_or_else(unsupported)?;
        let l = &section.layout;
        let edits = match command {
            "sectionBreak" => {
                if options.len() != 1
                    || target.start != target.end
                    || target.end != p.text.chars().count()
                    || !can_split(section, target.slot)
                {
                    return Err(unsupported());
                }
                let split = BlockEdit::SplitSection(
                    section.anchor.clone(),
                    target.slot + 1 - section.body_start,
                );
                return self
                    .doc
                    .preview_edits(EditBatch {
                        blocks: &[split],
                        ..Default::default()
                    })
                    .and_then(|preview| preview.to_docx())
                    .map_err(|_| unsupported());
            }
            "header" | "footer" => {
                let kind = if command == "header" {
                    SectionStoryKind::Header
                } else {
                    SectionStoryKind::Footer
                };
                if !self.can_create_story(index, kind) {
                    return Err(unsupported());
                }
                fields(options, &["command", "text"], &[]).map_err(|_| unsupported())?;
                let text = bounded_text(&options["text"], 512).ok_or_else(unsupported)?;
                let p = futures_executor::block_on(Paragraph::new(text).resolve())
                    .map_err(|_| unsupported())?
                    .ok_or_else(unsupported)?;
                return self
                    .doc
                    .edit_story_reference(
                        index,
                        kind,
                        HeaderFooterType::Default,
                        StoryReferenceEdit::Create(vec![ResolvedBlock::Paragraph(p)]),
                    )
                    .map_err(|_| unsupported());
            }
            "columns" => {
                fields(options, &["command", "count"], &[]).map_err(|_| unsupported())?;
                let count = options["count"]
                    .as_i64()
                    .filter(|count| (1..=3).contains(count))
                    .ok_or_else(unsupported)? as i32;
                if count > 1 && !column_room(l, count) {
                    return Err(unsupported());
                }
                vec![(F::ColumnCount, Some(L::Integer(count)))]
            }
            "pageNumbering" => page_numbering(options).ok_or_else(unsupported)?,
            "pageSetup" => setup(l, options).ok_or_else(unsupported)?,
            _ => return Err(unsupported()),
        };
        let edits = edits
            .into_iter()
            .map(|(field, value)| LayoutEdit::Section(section.anchor.clone(), field, value))
            .collect::<Vec<_>>();
        self.doc
            .preview_layout(&edits)
            .and_then(|preview| preview.to_docx())
            .map_err(|_| unsupported())
    }
}

struct Run<'a> {
    start: usize,
    end: usize,
    text: &'a str,
    run: &'a ImportedRun,
}

fn plain_runs(p: &ImportedParagraph) -> Option<Vec<Run<'_>>> {
    let mut source = p.text.as_str();
    let mut start = 0;
    let mut runs = Vec::new();
    for node in &p.inline_structure {
        let ImportedInlineNode::Run(run) = node else {
            return None;
        };
        let [ImportedInline::Text(text)] = run.items.as_slice() else {
            return None;
        };
        if run.property_revision.is_some() || text.is_empty() {
            return None;
        }
        source = source.strip_prefix(text.as_str())?;
        let end = start + text.chars().count();
        runs.push(Run {
            start,
            end,
            text,
            run,
        });
        start = end;
    }
    source.is_empty().then_some(runs)
}

fn after_run<'a>(runs: &[Run<'a>], start: usize, end: usize) -> Option<&'a ImportedRun> {
    if start != end {
        return None;
    }
    runs.iter().find(|run| run.end == end).map(|run| run.run)
}

fn external_url(value: &str) -> Option<HyperlinkTarget> {
    if value.len() > 2048 || !value.bytes().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    let (scheme, target) = value.split_once("://")?;
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")) {
        return None;
    }
    let host_port = target.split(['/', '?', '#']).next()?;
    let host = if let Some((host, port)) = host_port.split_once(':') {
        if !port.bytes().all(|c| c.is_ascii_digit()) || port.parse::<u16>().ok()? == 0 {
            return None;
        }
        host
    } else {
        host_port
    };
    if !host.bytes().any(|c| c.is_ascii_alphanumeric())
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
    {
        return None;
    }
    HyperlinkTarget::external(value).ok()
}

fn bounded_text(value: &Value, limit: usize) -> Option<&str> {
    value.as_str().filter(|value| valid_text(value, limit))
}

fn valid_text(value: &str, limit: usize) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= limit
        && !invalid_single_line(value)
        && !value.contains(|c| matches!(c, '\u{7f}'..='\u{9f}'))
}

fn bookmark_name(name: &str) -> bool {
    BookmarkName::new(name).is_ok()
}

fn word_id(raw: &str) -> Option<String> {
    let raw = raw.trim_matches([' ', '\t', '\r', '\n']);
    let digits = raw.strip_prefix(['-', '+']).unwrap_or(raw);
    if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let digits = digits.trim_start_matches('0');
    Some(if digits.is_empty() {
        "0".into()
    } else if raw.starts_with('-') {
        format!("-{digits}")
    } else {
        digits.into()
    })
}

fn bookmarks(markers: &[BodyRangeMarker]) -> Vec<String> {
    let mut pairs = BTreeMap::new();
    let mut names = BTreeMap::new();
    for mark in markers {
        if matches!(mark.kind, "bookmarkStart" | "bookmarkEnd")
            && let Some(id) = mark.id.as_deref().and_then(word_id)
        {
            *pairs.entry((mark.kind, id)).or_insert(0) += 1;
        }
        if mark.kind == "bookmarkStart"
            && let Some(name) = &mark.name
        {
            *names.entry(name.to_ascii_lowercase()).or_insert(0) += 1;
        }
    }
    let mut names = markers
        .iter()
        .filter_map(|mark| {
            let name = mark.name.as_ref()?;
            let id = word_id(mark.id.as_deref()?)?;
            (mark.kind == "bookmarkStart"
                && bookmark_name(name)
                && names.get(&name.to_ascii_lowercase()) == Some(&1)
                && pairs.get(&("bookmarkStart", id.clone())) == Some(&1)
                && pairs.get(&("bookmarkEnd", id)) == Some(&1))
            .then(|| name.clone())
        })
        .collect::<Vec<_>>();
    names.sort();
    names
}

fn free_id<'a>(ids: impl Iterator<Item = &'a str>) -> u32 {
    let ids = ids
        .filter_map(word_id)
        .filter_map(|id| id.parse::<u32>().ok())
        .collect::<BTreeSet<_>>();
    (1..)
        .find(|id| !ids.contains(id))
        .expect("bounded part has a free ID")
}

fn can_split(section: &ImportedSection, slot: usize) -> bool {
    slot + 1 < section.body_end
        && matches!(section.section_type_xml.as_deref(), None | Some("nextPage"))
        && !section.layout.contains_key(&F::PageStart)
}

fn token(l: &Layout, field: F) -> Option<&str> {
    match l.get(&field)? {
        L::Token(token) => Some(token),
        _ => None,
    }
}

fn amount(l: &Layout, field: F) -> Option<i32> {
    match l.get(&field)? {
        L::Integer(value) => Some(*value),
        _ => None,
    }
}

fn complete_geometry(l: &Layout) -> bool {
    [
        F::PageWidth,
        F::PageHeight,
        F::MarginHeader,
        F::MarginFooter,
        F::MarginGutter,
    ]
    .into_iter()
    .chain(SIDES)
    .all(|field| amount(l, field).is_some())
}

fn column_room(l: &Layout, count: i32) -> bool {
    let check = || {
        let width = i64::from(amount(l, F::PageWidth)?);
        let remaining = width
            - [F::MarginLeft, F::MarginRight, F::MarginGutter]
                .into_iter()
                .map(|field| amount(l, field).map(i64::from))
                .sum::<Option<i64>>()?;
        Some(remaining > i64::from(count - 1) * i64::from(amount(l, F::ColumnSpace)?))
    };
    complete_geometry(l) && check() == Some(true)
}

fn page_numbering(options: &Object) -> Option<Edits> {
    fields(options, &["command"], &["start", "format"]).ok()?;
    let mut edits = Vec::new();
    if let Some(value) = options.get("start") {
        let first = if value.is_null() {
            None
        } else {
            Some(L::Integer(
                value.as_i64().filter(|n| (1..=9999).contains(n))? as i32,
            ))
        };
        edits.push((F::PageStart, first));
    }
    if let Some(value) = options.get("format") {
        let name = value.as_str().filter(|s| {
            [
                "decimal",
                "upperRoman",
                "lowerRoman",
                "upperLetter",
                "lowerLetter",
            ]
            .contains(s)
        })?;
        edits.push((F::PageFormat, Some(L::Token(name.into()))));
    }
    (!edits.is_empty()).then_some(edits)
}

fn setup(l: &Layout, options: &Object) -> Option<Edits> {
    fields(options, &["command"], &["size", "orientation", "margins"]).ok()?;
    if options.len() == 1 || !complete_geometry(l) {
        return None;
    }
    let (mut width, mut height) = (amount(l, F::PageWidth)?, amount(l, F::PageHeight)?);
    let mut edits = BTreeMap::new();
    if options.contains_key("size") || options.contains_key("orientation") {
        let orientation = if let Some(value) = options.get("orientation") {
            value.as_str()?
        } else {
            token(l, F::Orientation).unwrap_or("portrait")
        };
        if !matches!(orientation, "portrait" | "landscape") {
            return None;
        }
        (width, height) = if let Some(value) = options.get("size") {
            match value.as_str()? {
                "letter" => (12240, 15840),
                "a4" => (11906, 16838),
                "legal" => (12240, 20160),
                _ => return None,
            }
        } else {
            (width.min(height), width.max(height))
        };
        if orientation == "landscape" {
            (width, height) = (height, width);
        }
        edits.insert(F::PageWidth, L::Integer(width));
        edits.insert(F::PageHeight, L::Integer(height));
        if options.contains_key("orientation") {
            edits.insert(F::Orientation, L::Token(orientation.into()));
        }
    }
    if let Some(value) = options.get("margins") {
        let size = match value.as_str()? {
            "normal" => 1440,
            "narrow" => 720,
            _ => return None,
        };
        edits.extend(SIDES.into_iter().map(|field| (field, L::Integer(size))));
    }
    let mut then = l.clone();
    then.extend(edits.clone());
    let horizontal = [F::MarginLeft, F::MarginRight, F::MarginGutter]
        .into_iter()
        .map(|f| amount(&then, f).map(i64::from))
        .sum::<Option<i64>>()?;
    let vertical = [F::MarginTop, F::MarginBottom]
        .into_iter()
        .map(|f| amount(&then, f).map(|v| i64::from(v.max(0))))
        .sum::<Option<i64>>()?;
    let count = amount(l, F::ColumnCount).unwrap_or(1);
    if i64::from(width) <= horizontal
        || i64::from(height) <= vertical
        || count > 1 && !column_room(&then, count)
    {
        return None;
    }
    Some(
        edits
            .into_iter()
            .map(|(field, value)| (field, Some(value)))
            .collect(),
    )
}
