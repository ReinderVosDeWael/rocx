//! Relationship-selected, direct footnotes in the first reservation profile.
use super::{Children, ImportedDocument, Node, Profile, RUN_IDS, attrs, content, run};
use crate::{Diagnostic, Result, Rule, editor::EntryKind, ooxml::WordParts, xml::Content};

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

pub(super) fn resolve(doc: &ImportedDocument, body: &Node) -> Result<Option<ResolvedFootnote>> {
    let unsupported = |message: &str| Diagnostic::new(Rule::UnsupportedProfile, message);
    let mut found = None;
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
            if found.is_some() || inline_index == 0 || inlines.peek().is_some() {
                return Err(unsupported(
                    "expected one trailing footnote reference in a nonempty body paragraph",
                )
                .into());
            }
            found = Some((body_index, inline_index, source_id));
        }
    }
    let Some((body_index, inline_index, source_id)) = found else {
        return Ok(None);
    };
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
        .filter(|entry| entry.id == source_id)
        .ok_or_else(|| unsupported("missing relationship-selected footnote entry"))?;
    if entries.next().is_some() {
        return Err(unsupported("expected a single ordinary footnote entry").into());
    }
    let root = doc.package.word(&entry.part_name)?;
    let text = note_text(&root, source_id).map_err(|error| unsupported(&error))?;
    Ok(Some(ResolvedFootnote {
        body_index,
        inline_index,
        source_id: source_id.into(),
        part_name: entry.part_name.clone(),
        text,
    }))
}

fn note_text(root: &Node, id: &str) -> std::result::Result<String, String> {
    attrs(root, &[])?;
    content(root, Children::Elements)?;
    let only = |node: &Node| node.elements().count() == 1;
    let note = root
        .child("w:footnote")
        .filter(|node| {
            only(root)
                && node.get("w:id") == Some(id)
                && matches!(node.get("w:type"), None | Some("normal"))
        })
        .ok_or("expected a single ordinary footnote entry")?;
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
