//! Relationship-selected, direct footnotes in the guarded reservation profile.
use super::{Children, ImportedDocument, Node, Profile, RUN_IDS, attrs, content, run};
use crate::{Diagnostic, Result, Rule, editor::EntryKind, ooxml::WordParts, xml::Content};
use std::collections::BTreeMap;

/// One trailing body reference and its unformatted note story.
#[derive(Debug)]
pub struct ResolvedFootnote {
    pub body_index: usize,
    pub inline_index: usize,
    pub source_id: String,
    pub part_name: String,
    pub text: String,
}

pub(super) fn reference(run: &Node) -> std::result::Result<&str, String> {
    attrs(run, RUN_IDS)?;
    content(run, Children::Elements)?;
    let mut children = run.elements();
    let (Some(mark), None) = (children.next(), children.next()) else {
        return Err("footnote reference requires a separate unformatted run".into());
    };
    if mark.name != "w:footnoteReference" {
        return Err("expected a direct footnote reference".into());
    }
    attrs(mark, &["w:id"])?;
    content(mark, Children::Empty)?;
    mark.get("w:id")
        .filter(|id| {
            id.parse::<u32>().is_ok_and(|n| n > 0) && id.bytes().all(|b| b.is_ascii_digit())
        })
        .ok_or_else(|| "footnote reference requires a positive decimal ID".into())
}

pub(super) fn resolve(doc: &ImportedDocument, body: &Node) -> Result<Vec<ResolvedFootnote>> {
    let unsupported = |message: &str| Diagnostic::new(Rule::UnsupportedProfile, message);
    let mut found = Vec::new();
    for (body_index, paragraph) in body.elements().enumerate().filter(|(_, n)| n.name == "w:p") {
        let mut inlines = paragraph
            .elements()
            .filter(|n| n.name != "w:pPr")
            .enumerate()
            .peekable();
        while let Some((inline_index, child)) = inlines.next() {
            if child.name != "w:r" || child.child("w:footnoteReference").is_none() {
                continue;
            }
            let source_id = reference(child).map_err(|error| unsupported(&error))?;
            if inline_index == 0 || inlines.peek().is_some() {
                return Err(unsupported(
                    "expected one trailing footnote reference in a nonempty body paragraph",
                )
                .into());
            }
            found.push((body_index, inline_index, source_id));
            if found.len() > 64 {
                return Err(unsupported("at most 64 direct footnotes are supported").into());
            }
        }
    }
    if found.is_empty() {
        return Ok(Vec::new());
    }
    if let Some((_, settings)) =
        super::super::resource_fields::Part::Settings.load(&doc.package, &doc.main)?
        && settings.child("w:footnotePr").is_some()
    {
        return Err(unsupported("custom footnote settings are unsupported").into());
    }
    let mut entries = doc
        .entry_stories()?
        .iter()
        .filter(|entry| entry.kind == EntryKind::Footnote);
    let entry = entries
        .next()
        .ok_or_else(|| unsupported("missing relationship-selected footnote entry"))?;
    let root = doc.package.word(&entry.part_name)?;
    let mut notes = notes_by_id(&root).map_err(|error| unsupported(&error))?;
    let mut resolved = Vec::with_capacity(found.len());
    for (body_index, inline_index, source_id) in found {
        let note = notes
            .remove(&source_id.parse::<u32>().expect("checked ID"))
            .filter(|note| note.get("w:id") == Some(source_id))
            .ok_or_else(|| unsupported("missing or repeated guarded footnote reference"))?;
        let text = note_text(note).map_err(|error| unsupported(&error))?;
        resolved.push(ResolvedFootnote {
            body_index,
            inline_index,
            source_id: source_id.into(),
            part_name: entry.part_name.clone(),
            text,
        });
    }
    if !notes.is_empty() {
        return Err(unsupported("unreferenced footnote entries are unsupported").into());
    }
    Ok(resolved)
}

fn notes_by_id(root: &Node) -> std::result::Result<BTreeMap<u32, &Node>, String> {
    attrs(root, &[])?;
    content(root, Children::Elements)?;
    let mut notes = BTreeMap::new();
    for note in root.elements() {
        if note.name != "w:footnote" || !matches!(note.get("w:type"), None | Some("normal")) {
            return Err("expected only ordinary footnote entries".into());
        }
        let id = note
            .get("w:id")
            .and_then(|id| id.parse::<u32>().ok())
            .filter(|&id| id > 0)
            .ok_or("expected a positive footnote entry ID")?;
        if notes.insert(id, note).is_some() {
            return Err("duplicate footnote entry ID".into());
        }
        if notes.len() > 64 {
            return Err("at most 64 ordinary footnote entries are supported".into());
        }
    }
    Ok(notes)
}

fn note_text(note: &Node) -> std::result::Result<String, String> {
    let only = |node: &Node| node.elements().count() == 1;
    attrs(note, &["w:id", "w:type"])?;
    content(note, Children::Elements)?;
    let paragraph = note
        .child("w:p")
        .filter(|_| only(note))
        .ok_or("expected a single footnote paragraph")?;
    attrs(paragraph, &[])?;
    content(paragraph, Children::Elements)?;
    let mut runs = paragraph.elements();
    let mark = runs
        .next()
        .filter(|node| node.name == "w:r" && only(node))
        .ok_or("missing leading footnote mark")?;
    attrs(mark, RUN_IDS)?;
    content(mark, Children::Elements)?;
    let mark = mark
        .child("w:footnoteRef")
        .ok_or("missing leading footnote mark")?;
    attrs(mark, &[])?;
    content(mark, Children::Empty)?;
    let mut text = String::new();
    for child in runs {
        if child.name != "w:r" || !child.elements().all(|leaf| leaf.name == "w:t") {
            return Err("footnote result must be unformatted text".into());
        }
        run(child, Profile::Plain)?;
        for part in child.elements().flat_map(|leaf| &leaf.children) {
            if let Content::Text(value) = part {
                text.push_str(value);
            }
        }
    }
    if text.trim().is_empty() || text.chars().any(char::is_control) {
        return Err("expected nonempty ordinary footnote text".into());
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footnote_catalog_rejects_duplicate_numeric_ids_and_special_entries() {
        let parse = |body| {
            Node::parse(
                format!(
                    "<w:footnotes xmlns:w='{}'>{body}</w:footnotes>",
                    crate::xml::W
                )
                .as_bytes(),
            )
            .unwrap()
        };
        let ordinary = parse("<w:footnote w:id='9'/><w:footnote w:id='2'/>");
        assert_eq!(notes_by_id(&ordinary).unwrap().len(), 2);
        assert!(notes_by_id(&parse("<w:footnote w:id='2'/><w:footnote w:id='02'/>")).is_err());
        assert!(notes_by_id(&parse("<w:footnote w:id='2' w:type='separator'/>")).is_err());
    }

    #[test]
    fn reference_rejects_custom_mark_or_mixed_run() {
        let parse = |body| {
            Node::parse(format!("<w:r xmlns:w='{}'>{body}</w:r>", crate::xml::W).as_bytes())
                .unwrap()
        };
        assert_eq!(
            reference(&parse("<w:footnoteReference w:id='1'/>")).unwrap(),
            "1"
        );
        for body in [
            "<w:footnoteReference w:id='0'/>",
            "<w:footnoteReference w:id='1' w:customMarkFollows='1'/>",
            "<w:t>A</w:t><w:footnoteReference w:id='1'/>",
            "<w:rPr/><w:footnoteReference w:id='1'/>",
        ] {
            assert!(reference(&parse(body)).is_err(), "{body}");
        }
    }
}
