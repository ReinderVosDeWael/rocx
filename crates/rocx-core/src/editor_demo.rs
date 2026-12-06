//! Bounded DOCX text-copy workflow for the local editor.
//!
//! A [`TextModel`] is deliberately lossy: it cannot address a source range or
//! preserve an uploaded package. Use [`crate::editor::ImportedDocument`] for
//! exact-preserving edits and keep the original upload separately.

use crate::{
    Document, Error, PageMargins, PageSize, Paragraph, ParagraphFormat, ParagraphStyleDefinition,
    Result, Section, SectionProperties, xml,
};
use futures_util::FutureExt;
use roxmltree::Node;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io::{Cursor, Read},
};
use zip::{CompressionMethod, ZipArchive};

/// Maximum UTF-8 JSON size of a text-copy model.
pub const MAX_JSON: usize = 256 * 1024;
/// Maximum size of an uploaded DOCX.
pub const MAX_DOCX: usize = 2 * 1024 * 1024;
/// Maximum total expanded archive size.
pub const MAX_EXPANDED: u64 = 4 * 1024 * 1024;
/// Maximum number of body paragraphs, excluding the separate title.
pub const MAX_PARAGRAPHS: usize = 2000;
/// Maximum archive members allowed for the preserving editor.
pub const MAX_PARTS: usize = 2048;
const MAIN: &str = "word/document.xml";
const ROOT_RELS: &str = "_rels/.rels";
const OFFICE_DOCUMENT: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
const REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const ZIP_LIMIT: &str = "DOCX ZIP exceeds limits or uses unsupported ZIP features.";
const INVALID_PACKAGE: &str = "Invalid DOCX package.";
const MISSING_BODY: &str = "No supported Word document body was found.";
const TEXT_LIMIT: &str = "DOCX text exceeds the editor size limit.";

/// The editable title and ordered body paragraphs of a text copy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextModel {
    pub title: String,
    pub paragraphs: Vec<String>,
}

/// Return the editor's built-in sample proposal, not an uploaded document.
pub fn sample() -> TextModel {
    TextModel {
        title: "A Seed Library for Maple Branch".into(),
        paragraphs: [
            "We propose a free seed library at Maple Branch, starting with a six-week \
             spring pilot. Visitors can take up to three packets without a library card.",
            "The garden club will donate 120 packets of beans, lettuce, and native flowers. \
             Library volunteers will label each packet with sowing dates and instructions.",
            "We request $180 for a countertop organizer, packet envelopes, and large-print \
             planting cards. The display will sit beside the checkout desk.",
            "At the end of the pilot, staff will count packets taken and collect brief \
             visitor feedback before deciding whether to run a fall session.",
        ]
        .map(String::from)
        .into(),
    }
}

fn invalid(message: &str) -> Error {
    Error::Validation(message.into())
}

fn check_count(count: usize) -> Result<()> {
    if count > MAX_PARAGRAPHS {
        return Err(invalid("At most 2000 paragraphs are supported."));
    }
    Ok(())
}

fn checked_model(model: &TextModel) -> Result<TextModel> {
    check_count(model.paragraphs.len())?;
    let mut remaining = MAX_JSON;
    let mut normalize = |text: &str| {
        remaining = remaining
            .checked_sub(text.len())
            .ok_or_else(|| invalid(TEXT_LIMIT))?;
        xml::validate_text(text)
            .map_err(|_| invalid("Title and paragraphs must contain only valid DOCX text."))?;
        Ok(text.replace("\r\n", "\n").replace('\r', "\n"))
    };
    let model = TextModel {
        title: normalize(&model.title)?,
        paragraphs: model
            .paragraphs
            .iter()
            .map(|text| normalize(text))
            .collect::<Result<_>>()?,
    };
    if serde_json::to_vec(&model).map_err(Error::producer)?.len() > MAX_JSON {
        return Err(invalid(TEXT_LIMIT));
    }
    Ok(model)
}

/// Export a new Letter-sized DOCX with Title and Normal styles.
///
/// CRLF and lone CR become line breaks. Tabs, whitespace and blank paragraphs
/// are retained. No original package or original formatting is used.
pub fn export_docx(model: &TextModel) -> Result<Vec<u8>> {
    let model = checked_model(model)?;
    let mut blocks = Vec::with_capacity(model.paragraphs.len() + 1);
    blocks.push(
        Paragraph::new(model.title)
            .with_format(ParagraphFormat::default().with_style("Title"))
            .into(),
    );
    blocks.extend(
        model
            .paragraphs
            .into_iter()
            .map(|text| Paragraph::new(text).into()),
    );
    // Unlike the stored w:pgSz/w:pgMar attributes, the public authoring
    // dimensions are in EMUs.
    const INCH: i64 = 914_400;
    let document = Document::new(vec![
        Section::new(blocks)
            .with_properties(Some(SectionProperties {
                page_size: Some(PageSize {
                    width: Some(17 * INCH / 2),
                    height: Some(11 * INCH),
                }),
                page_margins: Some(PageMargins {
                    top: Some(9 * INCH / 10),
                    bottom: Some(9 * INCH / 10),
                    left: Some(INCH),
                    right: Some(INCH),
                    header: Some(INCH / 2),
                    footer: Some(INCH / 2),
                }),
                ..Default::default()
            }))
            .into(),
    ])
    .with_styles(vec![
        ParagraphStyleDefinition::default()
            .with_name("Normal")
            .with_font("Calibri")
            .with_font_size(12.)
            .with_line_spacing(1.18)
            .with_spacing_after(9.)
            .into(),
        ParagraphStyleDefinition::default()
            .with_name("Title")
            .with_font("Calibri")
            .with_font_size(28.)
            .with_color([0x24, 0x46, 0x49])
            .with_spacing_after(20.)
            .with_keep_with_next(true)
            .into(),
    ])
    // A text copy is a fresh package, not a revision receipt. Its bytes depend
    // only on the submitted model, not on the host clock.
    .with_timestamp(Some("2000-01-01T00:00:00Z".into()));
    // The declaration contains only ready values. Don't enter a nested
    // executor if the caller is already running on one.
    let resolved = document
        .resolve()
        .now_or_never()
        .ok_or_else(|| invalid("The text-copy document was not immediately ready."))??;
    resolved.to_docx()
}

type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;

fn archive(bytes: &[u8], preserving: bool) -> Result<Archive<'_>> {
    if bytes.len() > MAX_DOCX {
        return Err(invalid(ZIP_LIMIT));
    }
    let zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| invalid(INVALID_PACKAGE))?;
    if zip.has_duplicate_names() || (preserving && zip.len() > MAX_PARTS) {
        return Err(invalid(ZIP_LIMIT));
    }
    let mut names = HashSet::new();
    let mut remaining = MAX_EXPANDED;
    for i in 0..zip.len() {
        let file = zip.by_index_data(i).map_err(|_| invalid(INVALID_PACKAGE))?;
        let name = file.name().map_err(|_| invalid(INVALID_PACKAGE))?;
        if !names.insert(if preserving {
            name.to_lowercase()
        } else {
            name.into_owned()
        }) || file.encrypted()
            || !matches!(
                file.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
            || (!preserving && file.size() > MAX_DOCX as u64)
        {
            return Err(invalid(ZIP_LIMIT));
        }
        remaining = remaining
            .checked_sub(file.size())
            .ok_or_else(|| invalid(ZIP_LIMIT))?;
    }
    Ok(zip)
}

fn read_part(zip: &mut Archive<'_>, name: &str) -> Result<Vec<u8>> {
    let file = zip.by_name(name).map_err(|_| invalid(INVALID_PACKAGE))?;
    let size = file.size();
    let mut bytes = Vec::new();
    file.take(size + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid(INVALID_PACKAGE))?;
    if bytes.len() as u64 != size {
        return Err(invalid(INVALID_PACKAGE));
    }
    Ok(bytes)
}

fn decode_part(bytes: &[u8]) -> Result<std::borrow::Cow<'_, str>> {
    xml::decode(bytes).map_err(|_| invalid(INVALID_PACKAGE))
}

fn parse_part(text: &str) -> Result<roxmltree::Document<'_>> {
    // Parser diagnostics can contain unusually long caller-provided names.
    // Do not echo those through the public web-editor import error.
    xml::parse_with_read_budget(text).map_err(|_| invalid(INVALID_PACKAGE))
}

fn main_part(zip: &mut Archive<'_>, preserving: bool) -> Result<Vec<u8>> {
    let rels = read_part(zip, ROOT_RELS)?;
    let text = decode_part(&rels)?;
    let doc = parse_part(&text)?;
    let rels = doc.root_element();
    if !rels.has_tag_name((REL, "Relationships")) {
        return Err(invalid(MISSING_BODY));
    }
    let mut main = rels.children().filter(|node| {
        node.has_tag_name((REL, "Relationship"))
            && node.attribute("Type") == Some(OFFICE_DOCUMENT)
            && (preserving || node.attribute("TargetMode").unwrap_or("Internal") == "Internal")
    });
    let rel = main.next().ok_or_else(|| invalid(MISSING_BODY))?;
    if main.next().is_some() || rel.attribute("TargetMode").unwrap_or("Internal") != "Internal" {
        return Err(invalid(MISSING_BODY));
    }
    let path = rel
        .attribute("Target")
        .ok_or_else(|| invalid(MISSING_BODY))?;
    if preserving {
        if path.strip_prefix('/').unwrap_or(path) != MAIN {
            return Err(invalid(MISSING_BODY));
        }
        return read_part(zip, MAIN);
    }
    // Resolve the internal target within the ZIP, never against the filesystem.
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => (),
            ".." => {
                parts.pop().ok_or_else(|| invalid(MISSING_BODY))?;
            }
            part => parts.push(part),
        }
    }
    read_part(zip, &parts.join("/"))
}

fn body<'a, 'input>(
    doc: &'a roxmltree::Document<'input>,
    preserving: bool,
) -> Result<Node<'a, 'input>> {
    let root = doc.root_element();
    if !root.has_tag_name((W, "document")) {
        return Err(invalid(MISSING_BODY));
    }
    let mut bodies = root
        .children()
        .filter(|node| node.has_tag_name((W, "body")));
    let body = bodies.next().ok_or_else(|| invalid(MISSING_BODY))?;
    if preserving && bodies.next().is_some() {
        return Err(invalid(MISSING_BODY));
    }
    Ok(body)
}

fn title(paragraph: Node<'_, '_>) -> bool {
    paragraph.has_tag_name((W, "p"))
        && paragraph
            .children()
            .filter(|node| node.has_tag_name((W, "pPr")))
            .any(|props| {
                props.children().any(|node| {
                    node.has_tag_name((W, "pStyle")) && node.attribute((W, "val")) == Some("Title")
                })
            })
}

/// Validate the preserving editor's upload envelope and detect a direct leading Title.
///
/// This metadata check is not an editing authorization. The preserving editor
/// must still open the exact source with [`crate::editor::ImportedDocument`].
pub fn preserving_leading_title(bytes: &[u8]) -> Result<bool> {
    let main = main_part(&mut archive(bytes, true)?, true)?;
    let text = decode_part(&main)?;
    let doc = parse_part(&text)?;
    Ok(body(&doc, true)?
        .children()
        .find(|node| node.is_element() && !node.has_tag_name((W, "sectPr")))
        .is_some_and(title))
}

/// Compare exact member names and uncompressed bytes under the preserving
/// editor's package limits. ZIP order and container metadata are immaterial.
pub fn same_package_payloads(left: &[u8], right: &[u8]) -> Result<bool> {
    let mut left = archive(left, true)?;
    let mut right = archive(right, true)?;
    let names: Vec<_> = left
        .file_names()
        .map(|name| name.map(std::borrow::Cow::into_owned))
        .collect::<std::result::Result<_, _>>()?;
    let others: HashSet<_> = right.file_names().collect::<std::result::Result<_, _>>()?;
    if names.len() != others.len() || names.iter().any(|name| !others.contains(name.as_str())) {
        return Ok(false);
    }
    for name in names {
        if read_part(&mut left, &name)? != read_part(&mut right, &name)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn paragraph_text(node: Node<'_, '_>, text: &mut String, remaining: &mut usize) -> Result<()> {
    for node in node.children().filter(Node::is_element) {
        let tag = node.tag_name();
        if tag.namespace() == Some(W) {
            let part = match tag.name() {
                "del" | "drawing" | "pict" => continue,
                "t" => node.text().unwrap_or(""),
                "tab" => "\t",
                "br" | "cr" => "\n",
                _ => "",
            };
            *remaining = remaining
                .checked_sub(part.len())
                .ok_or_else(|| invalid(TEXT_LIMIT))?;
            text.push_str(part);
        }
        paragraph_text(node, text, remaining)?;
    }
    Ok(())
}

fn flatten(
    node: Node<'_, '_>,
    model: &mut TextModel,
    first: &mut bool,
    remaining: &mut usize,
    opaque: bool,
) -> Result<()> {
    for node in node.children().filter(Node::is_element) {
        if node.has_tag_name((W, "del")) {
            continue;
        }
        if node.has_tag_name((W, "p")) {
            let mut text = String::new();
            if !opaque {
                paragraph_text(node, &mut text, remaining)?;
            }
            if *first && title(node) {
                model.title = text;
            } else {
                check_count(model.paragraphs.len() + 1)?;
                model.paragraphs.push(text);
            }
            *first = false;
        } else {
            let opaque =
                opaque || node.has_tag_name((W, "drawing")) || node.has_tag_name((W, "pict"));
            flatten(node, model, first, remaining, opaque)?;
        }
    }
    Ok(())
}

/// Import a lossy copy of the main story's text and table-cell paragraphs in XML order.
///
/// Only the first paragraph can become the title, and only with an explicit
/// `Title` style. Deleted text, drawing text, other stories, styling, and
/// source anchors are not included. The source bytes are not modified.
pub fn open_docx(bytes: &[u8]) -> Result<TextModel> {
    let main = main_part(&mut archive(bytes, false)?, false)?;
    let text = decode_part(&main)?;
    let doc = parse_part(&text)?;
    let mut model = TextModel {
        title: String::new(),
        paragraphs: Vec::new(),
    };
    let mut first = true;
    let mut remaining = MAX_JSON;
    flatten(
        body(&doc, false)?,
        &mut model,
        &mut first,
        &mut remaining,
        false,
    )?;
    checked_model(&model)
}
