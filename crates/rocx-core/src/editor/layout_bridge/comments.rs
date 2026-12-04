//! Read-only comment stories and guarded direct body anchors.

use std::collections::{BTreeMap, BTreeSet};

use super::{Children, ImportedDocument, Node, RUN_IDS, attrs, content};
use crate::{
    Diagnostic, Result, Rule, editor::resource_fields::unsigned_decimal, ooxml::WordParts,
    xml::Content,
};

#[derive(Debug)]
pub struct ResolvedCommentRange {
    pub body_index: usize,
    pub start_inline: usize,
    pub end_inline: usize,
    pub reference_inline: usize,
    pub id: u32,
    pub part_name: String,
    pub author: Option<String>,
    pub initials: Option<String>,
    pub date: Option<String>,
    pub paragraphs: Vec<Vec<ResolvedCommentRun>>,
}

#[derive(Debug)]
pub struct ResolvedCommentRun {
    pub text: String,
    pub bold: bool,
}

pub(super) fn marker(node: &Node) -> std::result::Result<u32, String> {
    attrs(node, &["w:id"])?;
    content(node, Children::Empty)?;
    node.get("w:id")
        .and_then(unsigned_decimal)
        .ok_or_else(|| "comment marker requires a nonnegative decimal ID".into())
}

fn reference_leaf<'a>(run: &'a Node, tag: &str) -> std::result::Result<&'a Node, String> {
    attrs(run, RUN_IDS)?;
    content(run, Children::Elements)?;
    let mut children = run.elements().peekable();
    if children.peek().is_some_and(|p| p.name == "w:rPr") {
        style(children.next().unwrap(), "w:rStyle", "CommentReference")?;
    }
    match (children.next(), children.next()) {
        (Some(leaf), None) if leaf.name == tag => Ok(leaf),
        _ => Err(format!("expected a separate {tag} run")),
    }
}

pub(super) fn reference(run: &Node) -> std::result::Result<u32, String> {
    marker(reference_leaf(run, "w:commentReference")?)
}

fn style(props: &Node, tag: &str, expected: &str) -> std::result::Result<(), String> {
    attrs(props, &[])?;
    content(props, Children::Elements)?;
    let mut children = props.elements();
    match (children.next(), children.next()) {
        (Some(style), None) if style.name == tag && style.get("w:val") == Some(expected) => {
            attrs(style, &["w:val"])?;
            content(style, Children::Empty)
        }
        _ => Err(format!("expected only the {expected} comment style")),
    }
}

fn starts_or_ends(node: &Node) -> bool {
    matches!(
        node.name.as_str(),
        "w:commentRangeStart" | "w:commentRangeEnd"
    )
}

fn is_reference(node: &Node) -> bool {
    node.name == "w:r" && node.child("w:commentReference").is_some()
}

fn plain_run(node: &Node) -> bool {
    node.name == "w:r"
        && node
            .elements()
            .all(|n| matches!(n.name.as_str(), "w:rPr" | "w:t"))
}

struct Anchor {
    body: usize,
    start: usize,
    end: usize,
    id: u32,
}

fn anchors(body: &Node) -> Result<Vec<Anchor>> {
    let mut found = Vec::new();
    let mut seen = BTreeSet::new();
    for (body_index, para) in body.elements().enumerate().filter(|(_, n)| n.name == "w:p") {
        let inlines = || para.elements().filter(|n| n.name != "w:pPr");
        if !inlines().any(|n| starts_or_ends(n) || is_reference(n)) {
            continue;
        }
        let mut open = BTreeMap::new();
        let mut iter = inlines().enumerate();
        while let Some((index, node)) = iter.next() {
            let error = |message: &str| {
                Diagnostic::new(Rule::UnsupportedProfile, message)
                    .at(format!("body block {body_index} inline {index}"))
            };
            match node.name.as_str() {
                "w:commentRangeStart" => {
                    let id = marker(node).map_err(|e| error(&e))?;
                    if seen.len() == 256 {
                        return Err(error("too many guarded comment anchors").into());
                    }
                    if !seen.insert(id) {
                        return Err(error("duplicate comment range ID").into());
                    }
                    open.insert(id, index);
                }
                "w:commentRangeEnd" => {
                    let id = marker(node).map_err(|e| error(&e))?;
                    let start = open.remove(&id).ok_or_else(|| {
                        error("comment end requires a matching start in the same paragraph")
                    })?;
                    let (_, next) = iter.next().ok_or_else(|| {
                        error("comment end requires an adjacent matching reference")
                    })?;
                    if reference(next).ok() != Some(id) {
                        return Err(
                            error("comment end requires an adjacent matching reference").into()
                        );
                    }
                    found.push(Anchor {
                        body: body_index,
                        start,
                        end: index,
                        id,
                    });
                }
                _ if plain_run(node) => {}
                _ => {
                    return Err(
                        error("comment paragraphs require direct text and paired anchors").into(),
                    );
                }
            }
        }
        if !open.is_empty() {
            return Err(Diagnostic::new(
                Rule::UnsupportedProfile,
                "comment start requires a matching end in the same paragraph",
            )
            .at(format!("body block {body_index}"))
            .into());
        }
    }
    found.sort_unstable_by_key(|anchor| (anchor.body, anchor.start));
    Ok(found)
}

pub(super) fn resolve(doc: &ImportedDocument, body: &Node) -> Result<Vec<ResolvedCommentRange>> {
    let found = anchors(body)?;
    if found.is_empty() {
        return Ok(Vec::new());
    }
    let unsupported = |message: &str| Diagnostic::new(Rule::UnsupportedProfile, message);
    let links = doc.package.relationships(&doc.main, "comments")?;
    if links.len() != 1 {
        return Err(unsupported("expected one relationship-selected comments part").into());
    }
    let (_, path) = doc
        .package
        .related(&doc.main, "comments")?
        .ok_or_else(|| unsupported("expected an internal comments part"))?;
    if doc.package.content_type_for(&path)?.as_deref()
        != Some("application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml")
    {
        return Err(unsupported("invalid comments content type").into());
    }
    let root = doc.package.word(&path)?;
    let error = |message: &str| unsupported(message).at(path.clone());
    let mut definitions = definitions(&root).map_err(|e| error(&e))?;
    let mut result = Vec::with_capacity(found.len());
    for anchor in found {
        let node = definitions
            .remove(&anchor.id)
            .ok_or_else(|| error("comment anchor has no matching definition"))?;
        let attribute = |name| node.get(name).map(str::to_owned);
        result.push(ResolvedCommentRange {
            body_index: anchor.body,
            start_inline: anchor.start,
            end_inline: anchor.end,
            reference_inline: anchor.end + 1,
            id: anchor.id,
            part_name: path.clone(),
            author: attribute("w:author"),
            initials: attribute("w:initials"),
            date: attribute("w:date"),
            paragraphs: story(node).map_err(|e| error(&e))?,
        });
    }
    if !definitions.is_empty() {
        return Err(error("unreferenced comment definitions are unsupported").into());
    }
    Ok(result)
}

fn definitions(root: &Node) -> std::result::Result<BTreeMap<u32, &Node>, String> {
    if root.name != "w:comments" {
        return Err("invalid comments root".into());
    }
    attrs(root, &[])?;
    content(root, Children::Elements)?;
    let mut entries = BTreeMap::new();
    for node in root.elements() {
        if node.name != "w:comment" || entries.len() == 256 {
            return Err("expected at most 256 direct comment definitions".into());
        }
        attrs(node, &["w:id", "w:author", "w:initials", "w:date"])?;
        content(node, Children::Elements)?;
        let id = node
            .get("w:id")
            .and_then(unsigned_decimal)
            .ok_or("invalid comment definition ID")?;
        if entries.insert(id, node).is_some() {
            return Err("duplicate comment definition ID".into());
        }
    }
    Ok(entries)
}

fn story(node: &Node) -> std::result::Result<Vec<Vec<ResolvedCommentRun>>, String> {
    let mut paragraphs = Vec::new();
    let mut chars = 0;
    for paragraph in node.elements() {
        if paragraph.name != "w:p" || paragraphs.len() == 8 {
            return Err("expected at most eight direct paragraphs in a comment".into());
        }
        attrs(paragraph, &[])?;
        content(paragraph, Children::Elements)?;
        let mut runs = paragraph.elements().peekable();
        if runs.peek().is_some_and(|p| p.name == "w:pPr") {
            style(runs.next().unwrap(), "w:pStyle", "CommentText")?;
        }
        if paragraphs.is_empty()
            && runs
                .peek()
                .is_some_and(|r| r.child("w:annotationRef").is_some())
        {
            let mark = reference_leaf(runs.next().unwrap(), "w:annotationRef")?;
            attrs(mark, &[])?;
            content(mark, Children::Empty)?;
        }
        let mut projected = Vec::new();
        for run in runs {
            if run.name != "w:r" || projected.len() == 128 {
                return Err("expected at most 128 direct runs per comment paragraph".into());
            }
            attrs(run, RUN_IDS)?;
            content(run, Children::Elements)?;
            let mut children = run.elements().peekable();
            let mut bold = false;
            if children.peek().is_some_and(|p| p.name == "w:rPr") {
                let props = children.next().unwrap();
                attrs(props, &[])?;
                content(props, Children::Elements)?;
                let mut properties = props.elements();
                let (Some(weight), None) = (properties.next(), properties.next()) else {
                    return Err("only direct bold is supported in comment runs".into());
                };
                if weight.name != "w:b" {
                    return Err("only direct bold is supported in comment runs".into());
                }
                attrs(weight, &["w:val"])?;
                content(weight, Children::Empty)?;
                bold = match weight.get("w:val") {
                    None | Some("1" | "true" | "on") => true,
                    Some("0" | "false" | "off") => false,
                    _ => return Err("invalid direct bold switch in comment run".into()),
                };
            }
            let mut text = String::new();
            for child in children {
                match child.name.as_str() {
                    "w:t" => {
                        attrs(child, &["xml:space"])?;
                        content(child, Children::Text)?;
                        for part in &child.children {
                            if let Content::Text(value) = part {
                                if value.chars().any(char::is_control) {
                                    return Err("expected ordinary text in comment run".into());
                                }
                                text.push_str(value);
                            }
                        }
                    }
                    "w:br" | "w:cr" => {
                        attrs(child, &[])?;
                        content(child, Children::Empty)?;
                        text.push('\n');
                    }
                    _ => return Err(format!("unsupported {} in comment run", child.name)),
                }
            }
            chars += text.len();
            if chars > 16_384 {
                return Err("comment story exceeds text budget".into());
            }
            if !text.is_empty() {
                projected.push(ResolvedCommentRun { text, bold });
            }
        }
        paragraphs.push(projected);
    }
    if paragraphs.is_empty() {
        return Err("expected at least one comment paragraph".into());
    }
    Ok(paragraphs)
}
