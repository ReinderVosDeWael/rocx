//! Relationship-selected, direct footnotes in the guarded reservation profile.
use super::{
    Children, ImportedDocument, Node, Profile, RUN_IDS, attrs, content, run, unique_properties,
};
use crate::{
    Diagnostic, NoteNumberFormat, Result, Rule, editor::EntryKind, ooxml::WordParts, xml::Content,
};
use std::collections::BTreeMap;

/// One trailing body reference and its unformatted note paragraphs.
#[derive(Debug)]
pub struct ResolvedFootnote {
    pub body_index: usize,
    pub inline_index: usize,
    pub source_id: String,
    pub part_name: String,
    pub paragraphs: Vec<String>,
    pub number: u32,
    pub format: NoteNumberFormat,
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
    let settings = super::super::resource_fields::Part::Settings.load(&doc.package, &doc.main)?;
    let (start, format) = numbering(settings.as_ref().map(|(_, settings)| settings))
        .map_err(|error| unsupported(&error))?;
    let last = start
        .checked_add((found.len() - 1) as u32)
        .ok_or_else(|| unsupported("footnote numbering exceeds the u32 range"))?;
    if format != NoteNumberFormat::Decimal && (start == 0 || last > 3999) {
        return Err(unsupported("Roman footnote counters must be in 1–3999").into());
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
    for (index, (body_index, inline_index, source_id)) in found.into_iter().enumerate() {
        let note = notes
            .remove(&source_id.parse::<u32>().expect("checked ID"))
            .filter(|note| note.get("w:id") == Some(source_id))
            .ok_or_else(|| unsupported("missing or repeated guarded footnote reference"))?;
        let paragraphs = note_paragraphs(note).map_err(|error| unsupported(&error))?;
        resolved.push(ResolvedFootnote {
            body_index,
            inline_index,
            source_id: source_id.into(),
            part_name: entry.part_name.clone(),
            paragraphs,
            number: start + index as u32,
            format,
        });
    }
    if !notes.is_empty() {
        return Err(unsupported("unreferenced footnote entries are unsupported").into());
    }
    Ok(resolved)
}

fn numbering(settings: Option<&Node>) -> std::result::Result<(u32, NoteNumberFormat), String> {
    let mut start = 1;
    let mut format = NoteNumberFormat::Decimal;
    let Some(settings) = settings else {
        return Ok((start, format));
    };
    let mut properties = settings
        .elements()
        .filter(|node| node.name == "w:footnotePr");
    let Some(props) = properties.next() else {
        return Ok((start, format));
    };
    if properties.next().is_some() {
        return Err("duplicate w:footnotePr in settings".into());
    }
    attrs(props, &[])?;
    content(props, Children::Elements)?;
    unique_properties(props)?;
    for child in props.elements() {
        attrs(child, &["w:val"])?;
        content(child, Children::Empty)?;
        let value = child.get("w:val");
        match child.name.as_str() {
            "w:numStart" => {
                start = value
                    .filter(|raw| raw.bytes().all(|b| b.is_ascii_digit()))
                    .and_then(|raw| raw.parse().ok())
                    .ok_or("expected a nonnegative u32 decimal footnote start")?;
            }
            "w:numFmt" => {
                format = match value {
                    Some("decimal") => NoteNumberFormat::Decimal,
                    Some("lowerRoman") => NoteNumberFormat::LowerRoman,
                    Some("upperRoman") => NoteNumberFormat::UpperRoman,
                    _ => return Err("unsupported footnote number format".into()),
                };
            }
            "w:numRestart" if value == Some("continuous") => {}
            "w:numRestart" => return Err("only continuous footnote numbering is supported".into()),
            _ => return Err(format!("unsupported {} in footnote settings", child.name)),
        }
    }
    Ok((start, format))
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

fn note_paragraphs(note: &Node) -> std::result::Result<Vec<String>, String> {
    attrs(note, &["w:id", "w:type"])?;
    content(note, Children::Elements)?;
    let mut paragraphs = Vec::new();
    for paragraph in note.elements() {
        if paragraph.name != "w:p" {
            return Err("expected only direct paragraphs in a footnote".into());
        }
        if paragraphs.len() == 8 {
            return Err("at most eight paragraphs per footnote are supported".into());
        }
        paragraphs.push(note_paragraph_text(paragraph, paragraphs.is_empty())?);
    }
    if paragraphs.is_empty() {
        return Err("expected at least one footnote paragraph".into());
    }
    Ok(paragraphs)
}

fn note_paragraph_text(paragraph: &Node, first: bool) -> std::result::Result<String, String> {
    attrs(paragraph, &[])?;
    content(paragraph, Children::Elements)?;
    let mut runs = paragraph.elements();
    if first {
        let mark = runs
            .next()
            .filter(|node| node.name == "w:r" && node.elements().count() == 1)
            .ok_or("missing leading footnote mark")?;
        attrs(mark, RUN_IDS)?;
        content(mark, Children::Elements)?;
        let mark = mark
            .child("w:footnoteRef")
            .ok_or("missing leading footnote mark")?;
        attrs(mark, &[])?;
        content(mark, Children::Empty)?;
    }
    let mut text = String::new();
    for child in runs {
        if child.name != "w:r"
            || !child
                .elements()
                .all(|leaf| matches!(leaf.name.as_str(), "w:t" | "w:br" | "w:cr"))
        {
            return Err("footnote result must be unformatted text".into());
        }
        run(child, Profile::Plain)?;
        for leaf in child.elements() {
            if leaf.name == "w:t" {
                for part in &leaf.children {
                    if let Content::Text(value) = part {
                        if value.chars().any(char::is_control) {
                            return Err("expected nonempty ordinary footnote text".into());
                        }
                        text.push_str(value);
                    }
                }
            } else {
                // The common run guard checks the break attributes and
                // rejects active clear, but permits page breaks in some paths.
                if leaf.name == "w:br" && !matches!(leaf.get("w:type"), None | Some("textWrapping"))
                {
                    return Err("only ordinary line breaks are supported in footnotes".into());
                }
                text.push('\n');
            }
        }
    }
    if text.split('\n').any(|row| row.trim().is_empty()) {
        return Err("expected nonempty ordinary footnote text between breaks".into());
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbering_accepts_only_guarded_document_wide_properties() {
        fn parse(props: &str) -> Node {
            Node::parse(
                format!(
                    "<w:settings xmlns:w='{}'>{props}</w:settings>",
                    crate::xml::W
                )
                .as_bytes(),
            )
            .unwrap()
        }
        assert_eq!(numbering(None).unwrap(), (1, NoteNumberFormat::Decimal));
        assert_eq!(
            numbering(Some(&parse(
                "<w:footnotePr><w:numStart w:val='0'/></w:footnotePr>"
            )))
            .unwrap(),
            (0, NoteNumberFormat::Decimal)
        );
        for props in [
            "<w:footnotePr/><w:footnotePr/>",
            "<w:footnotePr w:val='1'/>",
        ] {
            assert!(numbering(Some(&parse(props))).is_err(), "{props}");
        }
        for prop in [
            "<w:numFmt w:val='upperLetter'/>",
            "<w:numFmt w:val='upperRoman' w:format='custom'/>",
            "<w:numFmt w:val='decimal'/><w:numFmt w:val='decimal'/>",
            "<w:numStart w:val='4294967296'/>",
            "<w:numStart w:val='-1'/>",
            "<w:numStart/>",
            "<w:numStart w:val='1'><w:unknown/></w:numStart>",
            "<w:numRestart w:val='eachSect'/>",
            "<w:pos w:val='beneathText'/>",
            "<w:footnote w:id='0'/>",
        ] {
            let settings = parse(format!("<w:footnotePr>{prop}</w:footnotePr>").as_str());
            assert!(numbering(Some(&settings)).is_err(), "{prop}");
        }
    }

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
    fn footnote_paragraphs_allow_only_plain_text_after_the_initial_mark() {
        let parse = |body: &str| {
            Node::parse(
                format!(
                    "<w:footnote xmlns:w='{}' w:id='1'>{body}</w:footnote>",
                    crate::xml::W
                )
                .as_bytes(),
            )
            .unwrap()
        };
        let first = "<w:p><w:r><w:footnoteRef/></w:r><w:r><w:t>A</w:t></w:r></w:p>";
        let second = "<w:p><w:r><w:t>B</w:t></w:r><w:r><w:t>C</w:t></w:r></w:p>";
        assert_eq!(
            note_paragraphs(&parse(&format!("{first}{second}"))).unwrap(),
            ["A", "BC"]
        );
        assert!(note_paragraphs(&parse(second)).is_err());
        for invalid in [
            first,
            "<w:p/>",
            "<w:p><w:pPr/><w:r><w:t>B</w:t></w:r></w:p>",
            "<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>B</w:t></w:r></w:p>",
            "<w:p><w:r><w:drawing/></w:r></w:p>",
            "<w:tbl/>",
        ] {
            assert!(
                note_paragraphs(&parse(&format!("{first}{invalid}"))).is_err(),
                "{invalid}"
            );
        }
        assert_eq!(
            note_paragraphs(&parse(&format!("{first}{}", second.repeat(7))))
                .unwrap()
                .len(),
            8
        );
        assert!(
            note_paragraphs(&parse(&format!("{first}{}", second.repeat(8))))
                .unwrap_err()
                .contains("at most eight")
        );
    }

    #[test]
    fn accepts_ordinary_note_breaks_without_ignoring_active_or_empty_rows() {
        let verify = |text: &str| {
            let paragraph = Node::parse(
                format!("<w:p xmlns:w='{}'><w:r>{text}</w:r></w:p>", crate::xml::W).as_bytes(),
            )
            .unwrap();
            note_paragraph_text(&paragraph, false)
        };
        for ordinary in [
            "<w:br/>",
            "<w:br w:type='textWrapping' w:clear='none'/>",
            "<w:cr/>",
        ] {
            assert_eq!(
                verify(&format!("<w:t>A</w:t>{ordinary}<w:t>B</w:t>")),
                Ok("A\nB".into())
            );
        }
        for invalid in [
            "<w:t>A</w:t><w:br w:type='page'/><w:t>B</w:t>",
            "<w:t>A</w:t><w:br w:type='column'/><w:t>B</w:t>",
            "<w:t>A</w:t><w:br w:clear='all'/><w:t>B</w:t>",
            "<w:t>A&#xA;B</w:t>",
            "<w:br/><w:t>A</w:t>",
            "<w:t>A</w:t><w:br/>",
            "<w:t>A</w:t><w:br/><w:br/><w:t>B</w:t>",
        ] {
            assert!(verify(invalid).is_err(), "{invalid}");
        }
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
