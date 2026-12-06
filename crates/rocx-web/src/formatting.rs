//! Wire adapter for guarded run and paragraph formatting.

use crate::{
    ApiError, Result,
    json::Object,
    session::{invalid_single_line, scalar_range},
};
use rocx::{
    Color, ParagraphStyleDefinition, ResolvedInline, RunFormat, Underline,
    editor::{
        BodyBlock, EditBatch, ImportedDocument, ImportedInline, ImportedInlineNode,
        ImportedParagraph, ImportedRun, InlineAction, InlineEdit, LayoutEdit, LayoutField as Field,
        LayoutValue as Layout, RunFormatField, RunTextEdit, StyleEdit, StyleKind, TextRangeEdit,
    },
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Cursor, Read},
};
use zip::ZipArchive;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const XML: &str = "http://www.w3.org/XML/1998/namespace";
const W14: &str = "http://schemas.microsoft.com/office/word/2010/wordml";
const ORDINARY: [&str; 4] = ["Normal", "Heading1", "Heading2", "Heading3"];
type Toggles = (bool, bool);

pub(crate) fn supported(kind: &str) -> bool {
    matches!(
        kind,
        "style"
            | "bold"
            | "italic"
            | "paragraphStyle"
            | "createStyle"
            | "spacing"
            | "textTools"
            | "listTools"
            | "insertTools"
            | "reviewTools"
            | "objectTools"
    )
}

pub(crate) fn validate(kind: &str, value: &Value) -> Result<()> {
    match kind {
        "style" if !value.as_str().is_some_and(|id| ORDINARY.contains(&id)) => {
            Err(ApiError(422, "Unsupported paragraph style."))
        }
        "bold" | "italic" if !value.is_boolean() => {
            Err(ApiError(422, "Expected a boolean format value."))
        }
        _ if !supported(kind) => Err(ApiError(422, "Unsupported format kind.")),
        _ => Ok(()),
    }
}

pub(crate) struct Styles {
    catalog: Vec<(String, String)>,
    toggles: Option<ToggleCatalog>,
}

impl Styles {
    pub(crate) fn read(doc: &ImportedDocument, bytes: &[u8]) -> Self {
        let (catalog, toggles) = match doc.styles() {
            Ok(Some(part)) => {
                let mut counts = BTreeMap::new();
                for style in &part.styles {
                    if let Some(id) = &style.id {
                        *counts.entry(id).or_insert(0) += 1;
                    }
                }
                let catalog = part
                    .styles
                    .iter()
                    .filter_map(|style| {
                        let id = style.id.as_ref()?;
                        (style.kind == StyleKind::Paragraph && !id.is_empty() && counts[id] == 1)
                            .then(|| {
                                (
                                    id.clone(),
                                    style
                                        .name
                                        .clone()
                                        .filter(|name| !name.is_empty())
                                        .unwrap_or_else(|| id.clone()),
                                )
                            })
                    })
                    .collect();
                let toggles = read_toggle_catalog(bytes, &part.part_name);
                (catalog, toggles)
            }
            Ok(None) => (Vec::new(), Some(ToggleCatalog::default())),
            Err(_) => (Vec::new(), None),
        };
        Self { catalog, toggles }
    }

    fn has_paragraph_style(&self, name: &str) -> bool {
        self.catalog.iter().any(|(id, _)| id == name)
    }

    pub(crate) fn catalog(&self) -> Value {
        let styles = self
            .catalog
            .iter()
            .map(|(id, name)| json!({"id": id, "name": name}))
            .collect::<Vec<_>>();
        json!({"paragraphStyles": styles, "canCreateStyle": !styles.is_empty()})
    }

    pub(crate) fn row(&self, paragraph: &ImportedParagraph, editable: bool, safe: bool) -> Object {
        let mut row = Object::new();
        if editable {
            let line = integer(paragraph, Field::LineHeight, 240.);
            row.insert(
                "paragraphStyleId".into(),
                json!(token(paragraph, Field::StyleId)),
            );
            row.insert("spacing".into(), json!({
                "beforePt": integer(paragraph, Field::SpaceBefore, 20.),
                "afterPt": integer(paragraph, Field::SpaceAfter, 20.),
                "lineMultiple": line.filter(|_| token(paragraph, Field::LineRule) == Some("auto")),
            }));
        }
        let formats = safe.then(|| self.formats(paragraph)).flatten();
        if editable {
            row.insert("formatCandidate".into(), json!(formats.is_some()));
            row.insert(
                "style".into(),
                json!(formats.as_ref().and_then(|(style, _)| *style)),
            );
            row.insert(
                "spans".into(),
                json!(
                    formats
                        .as_ref()
                        .map(|(_, runs)| effective_spans(runs))
                        .unwrap_or_default()
                ),
            );
        }
        if let Some((_, runs)) = formats {
            row.insert("textTools".into(), json!({"spans": direct_spans(&runs)}));
        }
        row
    }

    fn formats<'a>(
        &'a self,
        paragraph: &'a ImportedParagraph,
    ) -> Option<(Option<&'a str>, Vec<StyledRun<'a>>)> {
        let styles = self.toggles.as_ref()?;
        let style = token(paragraph, Field::StyleId)
            .or(styles.defaults.get("paragraph").map(String::as_str));
        let runs = plain_runs(paragraph)?
            .into_iter()
            .map(|(run, text)| {
                let (bold, italic) = styles.effective(style, &run.format)?;
                Some(StyledRun {
                    run,
                    text,
                    bold,
                    italic,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some((style, runs))
    }
}

struct StyledRun<'a> {
    run: &'a ImportedRun,
    text: &'a str,
    bold: bool,
    italic: bool,
}

#[derive(Default)]
struct ToggleCatalog {
    styles: BTreeMap<String, Option<StyleToggle>>,
    defaults: BTreeMap<String, String>,
    initial: Toggles,
}

struct StyleToggle {
    kind: String,
    base: Option<String>,
    toggles: Option<Toggles>,
}

impl ToggleCatalog {
    fn inherited<'a>(&'a self, kind: &str, mut id: Option<&'a str>) -> Option<Toggles> {
        let (mut bold, mut italic) = (false, false);
        let mut visited = BTreeSet::new();
        while let Some(key) = id {
            let style = self.styles.get(key)?.as_ref()?;
            if style.kind != kind || visited.len() == 128 || !visited.insert(key) {
                return None;
            }
            let (b, i) = style.toggles?;
            bold ^= b;
            italic ^= i;
            id = style.base.as_deref();
        }
        Some((bold, italic))
    }

    fn effective(&self, style: Option<&str>, direct: &RunFormat) -> Option<Toggles> {
        let (base_b, base_i) = self.initial;
        let (para_b, para_i) = self.inherited("paragraph", style)?;
        let character = direct.style.as_deref();
        let (char_b, char_i) = self.inherited(
            "character",
            character.or(self.defaults.get("character").map(String::as_str)),
        )?;
        if character.is_none() && (char_b || char_i) {
            return None;
        }
        Some((
            direct.bold.unwrap_or(base_b ^ para_b ^ char_b),
            direct.italic.unwrap_or(base_i ^ para_i ^ char_i),
        ))
    }
}

fn read_toggle_catalog(bytes: &[u8], path: &str) -> Option<ToggleCatalog> {
    if path != "word/styles.xml" {
        return None;
    }
    let xml = read_format_part(bytes, path)?;
    let doc = roxmltree::Document::parse(&xml).ok()?;
    let root = doc.root_element();
    if !root.has_tag_name((W, "styles"))
        || root
            .attributes()
            .any(|attr| (attr.namespace(), attr.name()) != (Some(MC), "Ignorable"))
    {
        return None;
    }
    let mut catalog = ToggleCatalog::default();
    let mut defaults_seen = false;
    for node in root.children().filter(|node| node.is_element()) {
        if node.has_tag_name((W, "latentStyles")) {
            continue;
        }
        if node.has_tag_name((W, "docDefaults")) {
            if defaults_seen {
                return None;
            }
            defaults_seen = true;
            for (name, wrapper) in property_group(node)? {
                let name = match name {
                    "rPrDefault" => "rPr",
                    "pPrDefault" => "pPr",
                    _ => return None,
                };
                for (key, props) in property_group(wrapper)? {
                    if key != name {
                        return None;
                    }
                    if key == "rPr" {
                        catalog.initial = style_toggles(props)?;
                    } else if !layout_style(props) {
                        return None;
                    }
                }
            }
            continue;
        }
        if !node.has_tag_name((W, "style")) {
            return None;
        }
        let kind = node.attribute((W, "type")).unwrap_or_default();
        let id = node.attribute((W, "styleId"));
        if toggle(node.attribute((W, "default")).or(Some("false")))?
            && catalog
                .defaults
                .insert(kind.to_owned(), id?.to_owned())
                .is_some()
        {
            return None;
        }
        if let Some(id) = id {
            let checked = checked_style(node);
            catalog
                .styles
                .entry(id.to_owned())
                .and_modify(|entry| *entry = None)
                .or_insert(checked);
        }
    }
    Some(catalog)
}

type Node<'a, 'input> = roxmltree::Node<'a, 'input>;

fn checked_style(node: Node<'_, '_>) -> Option<StyleToggle> {
    if node.attributes().any(|attr| {
        attr.namespace() != Some(W)
            || !matches!(attr.name(), "styleId" | "type" | "default" | "customStyle")
    }) {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut base = None;
    let mut toggles = Some((false, false));
    let kind = node.attribute((W, "type"))?;
    for property in node.children().filter(|node| !node.is_text()) {
        let name = property.tag_name().name();
        if !property.is_element()
            || property.tag_name().namespace() != Some(W)
            || !seen.insert(name)
        {
            return None;
        }
        match name {
            "basedOn" => {
                if !leaf(property) || property.attributes().len() != 1 {
                    return None;
                }
                base = Some(
                    property
                        .attribute((W, "val"))
                        .filter(|v| !v.is_empty())?
                        .to_owned(),
                );
            }
            "rPr" => toggles = style_toggles(property),
            "pPr" if kind == "paragraph" && layout_style(property) => {}
            "name" | "aliases" | "next" | "link" | "autoRedefine" | "hidden" | "uiPriority"
            | "semiHidden" | "unhideWhenUsed" | "qFormat" | "locked" | "personal"
            | "personalCompose" | "personalReply" | "rsid" => {}
            _ => return None,
        }
    }
    Some(StyleToggle {
        kind: kind.to_owned(),
        base,
        toggles,
    })
}

fn leaf(node: Node<'_, '_>) -> bool {
    node.children()
        .all(|node| node.is_text() && node.text().is_none_or(|text| text.trim().is_empty()))
}

fn property_group<'a, 'i>(node: Node<'a, 'i>) -> Option<BTreeMap<&'i str, Node<'a, 'i>>> {
    if node.attributes().len() != 0 {
        return None;
    }
    let mut properties = BTreeMap::new();
    for child in node.children() {
        if child.is_text() && child.text().is_none_or(|text| text.trim().is_empty()) {
            continue;
        }
        if !child.is_element()
            || child.tag_name().namespace() != Some(W)
            || properties.insert(child.tag_name().name(), child).is_some()
        {
            return None;
        }
    }
    Some(properties)
}

fn group<'a, 'i>(node: Node<'a, 'i>) -> Option<BTreeMap<&'i str, Node<'a, 'i>>> {
    let properties = property_group(node)?;
    properties
        .values()
        .all(|child| leaf(*child) && child.attributes().all(|attr| attr.namespace() == Some(W)))
        .then_some(properties)
}

fn layout_style(node: Node<'_, '_>) -> bool {
    group(node).is_some_and(|props| props.keys().all(|name| layout_property(name)))
}

fn layout_property(name: &str) -> bool {
    matches!(
        name,
        "keepNext"
            | "keepLines"
            | "pageBreakBefore"
            | "widowControl"
            | "suppressLineNumbers"
            | "spacing"
            | "ind"
            | "contextualSpacing"
            | "jc"
            | "outlineLvl"
            | "snapToGrid"
    )
}

fn elements<'a, 'i>(node: Node<'a, 'i>) -> Option<Vec<Node<'a, 'i>>> {
    let children = node.children().filter(|child| {
        !child.is_text() || child.text().is_some_and(|text| !text.trim().is_empty())
    });
    children
        .map(|child| child.is_element().then_some(child))
        .collect()
}

fn simple_value<'a, 'i>(node: Node<'a, 'i>) -> Option<&'a str> {
    if node.attributes().len() != 1 {
        return None;
    }
    node.attribute((W, "val")).filter(|value| !value.is_empty())
}

fn run_properties(node: Node<'_, '_>) -> bool {
    group(node).is_some_and(|props| {
        props.into_iter().all(|(name, child)| match name {
            "b" | "i" | "bCs" | "iCs" | "strike" | "caps" | "smallCaps" => {
                child.attributes().all(|attr| attr.name() == "val")
                    && toggle(child.attribute((W, "val"))).is_some()
            }
            "rFonts" => {
                child.attributes().len() == 2
                    && child.attribute((W, "ascii")).is_some_and(|font| {
                        !font.is_empty() && child.attribute((W, "hAnsi")) == Some(font)
                    })
            }
            "sz" | "szCs" => simple_value(child).is_some_and(|value| {
                value.len() <= 4
                    && !value.starts_with('0')
                    && value.bytes().all(|byte| byte.is_ascii_digit())
            }),
            "color" => simple_value(child).is_some_and(|value| {
                value.len() == 6 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
            }),
            "rStyle" | "u" | "vertAlign" => simple_value(child).is_some(),
            _ => false,
        })
    })
}

fn run_shape(run: Node<'_, '_>) -> bool {
    if !run.has_tag_name((W, "r")) || run.attributes().len() != 0 {
        return false;
    }
    let Some(children) = elements(run) else {
        return false;
    };
    let text = match children.as_slice() {
        [text] => *text,
        [props, text] if props.has_tag_name((W, "rPr")) && run_properties(*props) => *text,
        _ => return false,
    };
    let space = text.attribute((XML, "space"));
    text.has_tag_name((W, "t"))
        && text.children().all(|child| child.is_text())
        && text
            .attributes()
            .all(|attr| (attr.namespace(), attr.name()) == (Some(XML), "space"))
        && space.is_none_or(|value| value == "preserve")
        && text.text().is_some_and(|value| {
            !value.is_empty()
                && !invalid_single_line(value)
                && (space.is_some() || !(value.starts_with(' ') || value.ends_with(' ')))
        })
}

fn paragraph_shape(node: Node<'_, '_>) -> bool {
    if !node.has_tag_name((W, "p"))
        || node.attributes().any(|attr| {
            !matches!(
                (attr.namespace(), attr.name()),
                (
                    Some(W),
                    "rsidR" | "rsidRPr" | "rsidRDefault" | "rsidP" | "rsidDel"
                ) | (Some(W14), "paraId" | "textId")
            )
        })
    {
        return false;
    }
    let Some(children) = elements(node) else {
        return false;
    };
    let runs = match children.split_first() {
        Some((props, runs)) if props.has_tag_name((W, "pPr")) => {
            let style_first = props
                .children()
                .find(|child| child.is_element())
                .is_some_and(|child| child.has_tag_name((W, "pStyle")));
            if !group(*props).is_some_and(|properties| {
                properties.into_iter().all(|(key, child)| {
                    layout_property(key)
                        || key == "pStyle" && style_first && simple_value(child).is_some()
                })
            }) {
                return false;
            }
            runs
        }
        _ => &children,
    };
    !runs.is_empty() && runs.iter().copied().all(run_shape)
}

/// Inspection-only parity check. A typed layout or run projection alone
/// cannot prove that the legacy toolbar would admit its source XML.
pub(crate) fn source_profile(bytes: &[u8]) -> Option<Vec<bool>> {
    let xml = read_format_part(bytes, "word/document.xml")?;
    let doc = roxmltree::Document::parse(&xml).ok()?;
    let root = doc.root_element();
    if !root.has_tag_name((W, "document"))
        || root.attributes().any(|attr| {
            !matches!(
                (attr.namespace(), attr.name()),
                (Some(MC), "Ignorable") | (Some(W), "conformance")
            )
        })
    {
        return None;
    }
    let mut bodies = root
        .children()
        .filter(|node| node.has_tag_name((W, "body")));
    let body = bodies.next()?;
    if bodies.next().is_some() || body.attributes().len() != 0 {
        return None;
    }
    let mut blocks = body.children().filter(|node| node.is_element()).peekable();
    let mut profile = Vec::new();
    while let Some(node) = blocks.next() {
        if node.has_tag_name((W, "sectPr")) {
            if blocks.peek().is_some() {
                return None;
            }
        } else {
            profile.push(paragraph_shape(node));
        }
    }
    Some(profile)
}

fn read_format_part(bytes: &[u8], part: &str) -> Option<String> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut encoded = Vec::new();
    zip.by_name(part)
        .ok()?
        .take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut encoded)
        .ok()?;
    if encoded.len() > 4 * 1024 * 1024 {
        return None;
    }
    let (units, little_endian) = match encoded.as_slice() {
        [0xff, 0xfe, tail @ ..] => (tail, true),
        [0xfe, 0xff, tail @ ..] => (tail, false),
        [b'<', 0, ..] => (encoded.as_slice(), true),
        [0, b'<', ..] => (encoded.as_slice(), false),
        _ => return String::from_utf8(encoded).ok(),
    };
    let (units, tail) = units.as_chunks::<2>();
    if !tail.is_empty() {
        return None;
    }
    let decode = if little_endian {
        u16::from_le_bytes
    } else {
        u16::from_be_bytes
    };
    char::decode_utf16(units.iter().copied().map(decode))
        .collect::<std::result::Result<String, _>>()
        .ok()
}

fn style_toggles(node: Node<'_, '_>) -> Option<Toggles> {
    let mut result = (false, false);
    for (name, property) in group(node)? {
        match name {
            "b" | "i" | "bCs" | "iCs" | "strike" | "caps" | "smallCaps" => {
                if property.attributes().any(|attr| attr.name() != "val") {
                    return None;
                }
                let value = toggle(property.attribute((W, "val")))?;
                match name {
                    "b" => result.0 = value,
                    "i" => result.1 = value,
                    _ => {}
                }
            }
            "rFonts" | "dstrike" | "outline" | "shadow" | "emboss" | "imprint" | "noProof"
            | "snapToGrid" | "vanish" | "webHidden" | "color" | "spacing" | "w" | "kern"
            | "position" | "sz" | "szCs" | "highlight" | "u" | "effect" | "bdr" | "shd"
            | "fitText" | "vertAlign" | "lang" | "eastAsianLayout" | "specVanish" | "oMath"
            | "em" => {}
            _ => return None,
        }
    }
    Some(result)
}

fn toggle(value: Option<&str>) -> Option<bool> {
    match value {
        None | Some("1" | "true" | "on") => Some(true),
        Some("0" | "false" | "off") => Some(false),
        _ => None,
    }
}

fn plain_runs(paragraph: &ImportedParagraph) -> Option<Vec<(&ImportedRun, &str)>> {
    if paragraph.has_opaque_content
        || paragraph.mark_revision.is_some()
        || paragraph.inline_structure.is_empty()
    {
        return None;
    }
    let mut source = paragraph.text.as_str();
    let mut runs = Vec::new();
    for item in &paragraph.inline_structure {
        let ImportedInlineNode::Run(run) = item else {
            return None;
        };
        let [ImportedInline::Text(text)] = run.items.as_slice() else {
            return None;
        };
        if run.has_opaque_formatting
            || run.property_revision.is_some()
            || run.hidden.is_some()
            || !legacy_direct(&run.format)
            || text.is_empty()
            || invalid_single_line(text)
        {
            return None;
        }
        source = source.strip_prefix(text.as_str())?;
        runs.push((run, text.as_str()));
    }
    source.is_empty().then_some(runs)
}

fn legacy_direct(format: &RunFormat) -> bool {
    // Core models more run properties than this preserving toolbar exposes.
    // Do not broaden the visible edit profile merely because core could
    // encode a property: the legacy proof admits only these direct slots.
    matches!(format.color, None | Some(Color::Rgb(_)))
        && format.font_east_asia.is_none()
        && format.font_complex_script.is_none()
        && format.snap_to_grid.is_none()
        && format.language.is_none()
        && format.rtl.is_none()
        && format.complex_script.is_none()
        && [format.size, format.size_complex_script]
            .into_iter()
            .flatten()
            .all(|size| (0.5..=4999.5).contains(&size))
}

fn effective_spans(runs: &[StyledRun<'_>]) -> Vec<Value> {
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

fn direct_spans(runs: &[StyledRun<'_>]) -> Vec<Value> {
    let mut offset = 0;
    runs.iter()
        .map(|run| {
            let end = offset + run.text.chars().count();
            let mut span = json!({"start": offset, "end": end});
            offset = end;
            let props = &run.run.format;
            for (key, property) in [
                ("fontFamily", json!(props.font)),
                ("fontSize", json!(props.size)),
                ("underline", json!(props.underline.map(underline_name))),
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

fn underline_name(underline: Underline) -> &'static str {
    match underline {
        Underline::None => "none",
        Underline::Single => "single",
        Underline::Double => "double",
        Underline::Dotted => "dotted",
        Underline::Dash => "dash",
        Underline::Wave => "wave",
        Underline::Words => "words",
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
    bytes: &[u8],
    paragraph: &ImportedParagraph,
    target: Target<'_>,
) -> Result<Option<Vec<u8>>> {
    let output = match target.kind {
        "spacing" => apply_layout(
            doc,
            paragraph,
            &spacing(target.value).ok_or_else(unsupported)?,
        ),
        "paragraphStyle" => apply_style(
            doc,
            paragraph,
            target
                .value
                .as_str()
                .filter(|id| !id.is_empty())
                .ok_or_else(unsupported)?,
        ),
        "createStyle" => create_style(doc, bytes, target.value),
        "style" => {
            let styles = Styles::read(doc, bytes);
            let (style, runs) = styles.formats(paragraph).ok_or_else(unsupported)?;
            let id = target.value.as_str().ok_or_else(unsupported)?;
            let toggles = styles.toggles.as_ref().ok_or_else(unsupported)?;
            if runs
                .iter()
                .any(|run| toggles.effective(Some(id), &run.run.format).is_none())
            {
                return Err(unsupported());
            }
            if style == Some(id) {
                return Ok(None);
            }
            apply_style(doc, paragraph, id)
        }
        "bold" | "italic" | "textTools" => {
            let styles = Styles::read(doc, bytes);
            let (_, runs) = styles.formats(paragraph).ok_or_else(unsupported)?;
            let command = if target.kind == "textTools" {
                TextCommand::decode(target.value).ok_or_else(unsupported)?
            } else {
                let value = target.value.as_bool().ok_or_else(unsupported)?;
                if target.kind == "bold" {
                    TextCommand::Bold(value)
                } else {
                    TextCommand::Italic(value)
                }
            };
            if target.start >= target.end {
                return Err(unsupported());
            }
            format_selection(doc, paragraph, &runs, target, command)
        }
        _ => Err(unsupported()),
    }?;
    Ok(output)
}

fn apply_style(
    doc: &ImportedDocument,
    paragraph: &ImportedParagraph,
    id: &str,
) -> Result<Option<Vec<u8>>> {
    apply_layout(
        doc,
        paragraph,
        &[(Field::StyleId, Some(Layout::Token(id.to_owned())))],
    )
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
    // The direct view omits unrecognized stored properties. Comparing that
    // view alone would misclassify clearing one as a no-op. The session
    // compares complete package payloads after the native preview.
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

fn create_style(doc: &ImportedDocument, bytes: &[u8], value: &Value) -> Result<Option<Vec<u8>>> {
    let definition = style_definition(value).ok_or_else(unsupported)?;
    if !Styles::read(doc, bytes)
        .has_paragraph_style(definition.base_style.as_deref().unwrap_or_default())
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
    Bold(bool),
    Italic(bool),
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

    fn changed(&self, run: &StyledRun<'_>) -> Option<(RunFormat, RunFormat, Vec<RunFormatField>)> {
        let mut next = run.run.format.clone();
        let mut set = RunFormat::default();
        let mut clear = Vec::new();
        match *self {
            Self::Bold(value) if value != run.bold => {
                next.bold = Some(value);
                set.bold = Some(value);
            }
            Self::Italic(value) if value != run.italic => {
                next.italic = Some(value);
                set.italic = Some(value);
            }
            Self::Underline(value) => {
                let value = if value {
                    Underline::Single
                } else {
                    Underline::None
                };
                next.underline = Some(value);
                set.underline = Some(value);
            }
            Self::Strike(value) => {
                next.strike = Some(value);
                set.strike = Some(value);
            }
            Self::Color(value) => {
                next.color = Some(Color::Rgb(value));
                set.color = next.color;
            }
            Self::Font(font) => {
                next.font = Some(font.into());
                set.font = next.font.clone();
            }
            Self::Size(value) => {
                next.size = Some(value);
                set.size = Some(value);
            }
            Self::Script(value) => {
                (next.superscript, next.subscript) = match value {
                    "superscript" => (Some(true), None),
                    "subscript" => (None, Some(true)),
                    _ => (Some(false), Some(false)),
                };
                (set.superscript, set.subscript) = (next.superscript, next.subscript);
            }
            Self::Clear => {
                use RunFormatField as F;
                for (present, field) in [
                    (next.font.take().is_some(), F::Font),
                    (next.size.take().is_some(), F::Size),
                    (next.color.take().is_some(), F::Color),
                    (next.bold.take().is_some(), F::Bold),
                    (next.italic.take().is_some(), F::Italic),
                    (next.underline.take().is_some(), F::Underline),
                    (next.strike.take().is_some(), F::Strike),
                    (next.all_caps.take().is_some(), F::AllCaps),
                    (next.small_caps.take().is_some(), F::SmallCaps),
                    (
                        next.bold_complex_script.take().is_some(),
                        F::BoldComplexScript,
                    ),
                    (
                        next.italic_complex_script.take().is_some(),
                        F::ItalicComplexScript,
                    ),
                    (
                        next.size_complex_script.take().is_some(),
                        F::SizeComplexScript,
                    ),
                    (
                        next.superscript.take().is_some() | next.subscript.take().is_some(),
                        F::VerticalAlignment,
                    ),
                ] {
                    if present {
                        clear.push(field);
                    }
                }
            }
            _ => {}
        }
        (next != run.run.format).then_some((next, set, clear))
    }
}

fn format_selection(
    doc: &ImportedDocument,
    paragraph: &ImportedParagraph,
    runs: &[StyledRun<'_>],
    target: Target<'_>,
    command: TextCommand<'_>,
) -> Result<Option<Vec<u8>>> {
    if let TextCommand::Case(upper) = command {
        return change_case(doc, paragraph, runs, target.start, target.end, upper);
    }
    let mut offset = 0;
    let mut wanted = Vec::new();
    let mut first = Vec::new();
    let mut patches = Vec::new();
    let mut pieces = Vec::new();
    for (index, styled) in runs.iter().enumerate() {
        let size = styled.text.chars().count();
        let left = target.start.saturating_sub(offset).min(size);
        let right = target.end.saturating_sub(offset).min(size);
        offset += size;
        let change = if left < right {
            command.changed(styled)
        } else {
            None
        };
        let Some((next, set, clear)) = change else {
            wanted.push((styled.text, styled.run.format.clone()));
            continue;
        };
        let patch = InlineAction::PatchFormat {
            set: Box::new(set),
            clear,
        };
        if left == 0 && right == size {
            patches.push(InlineEdit {
                target: styled.run.anchor.clone(),
                action: patch,
            });
            wanted.push((styled.text, next));
            continue;
        }
        let parts = [
            (0, left, &styled.run.format),
            (left, right, &next),
            (right, size, &styled.run.format),
        ]
        .into_iter()
        .filter(|(start, end, _)| start < end)
        .map(|(start, end, style)| {
            (
                scalar_range(styled.text, start, end).expect("checked range"),
                style.clone(),
            )
        })
        .collect::<Vec<_>>();
        first.push(RunTextEdit {
            target: styled.run.anchor.clone(),
            text: parts[0].0.to_owned(),
        });
        if left == 0 {
            pieces.push((index, Some(patch), parts[1..].to_vec()));
        } else {
            pieces.push((index, None, parts[1..].to_vec()));
        }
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
    // Reopening is required because new run positions belong to the staged
    // snapshot. Work backwards so earlier indexes never shift.
    for (index, first_patch, parts) in pieces.into_iter().rev() {
        for (layer, (text, format)) in parts.into_iter().enumerate() {
            let current = crate::session::native_open(&output)?;
            let paragraph = imported_paragraph(&current, target.slot)?;
            let runs = plain_runs(paragraph).ok_or_else(unsupported)?;
            let anchor = &runs.get(index + layer).ok_or_else(unsupported)?.0.anchor;
            let mut encoded_format = format.clone();
            let baseline = script(&format) == Some("baseline");
            if baseline {
                encoded_format.superscript = None;
                encoded_format.subscript = None;
            }
            let insert = InlineAction::InsertAfter(ResolvedInline::Text {
                text: text.to_owned(),
                format: encoded_format,
                comment: None,
                revision: None,
            });
            output = current
                .preview_edits(EditBatch {
                    inline_edits: &[InlineEdit {
                        target: anchor.clone(),
                        action: insert,
                    }],
                    ..Default::default()
                })
                .and_then(|preview| preview.to_docx())
                .map_err(|_| unsupported())?;
            if baseline {
                let current = crate::session::native_open(&output)?;
                let runs = plain_runs(imported_paragraph(&current, target.slot)?)
                    .ok_or_else(unsupported)?;
                let anchor = &runs
                    .get(index + layer + 1)
                    .ok_or_else(unsupported)?
                    .0
                    .anchor;
                let baseline = RunFormat {
                    superscript: Some(false),
                    subscript: Some(false),
                    ..Default::default()
                };
                output = current
                    .preview_edits(EditBatch {
                        inline_edits: &[InlineEdit {
                            target: anchor.clone(),
                            action: InlineAction::PatchFormat {
                                set: Box::new(baseline),
                                clear: Vec::new(),
                            },
                        }],
                        ..Default::default()
                    })
                    .and_then(|preview| preview.to_docx())
                    .map_err(|_| unsupported())?;
            }
        }
        if let Some(action) = first_patch {
            let current = crate::session::native_open(&output)?;
            let runs =
                plain_runs(imported_paragraph(&current, target.slot)?).ok_or_else(unsupported)?;
            let anchor = &runs.get(index).ok_or_else(unsupported)?.0.anchor;
            output = current
                .preview_edits(EditBatch {
                    inline_edits: &[InlineEdit {
                        target: anchor.clone(),
                        action,
                    }],
                    ..Default::default()
                })
                .and_then(|preview| preview.to_docx())
                .map_err(|_| unsupported())?;
        }
    }
    let current = crate::session::native_open(&output)?;
    let final_p = imported_paragraph(&current, target.slot)?;
    let got = plain_runs(final_p).ok_or_else(unsupported)?;
    if got.len() != wanted.len()
        || got
            .iter()
            .zip(wanted)
            .any(|((run, text), (wanted_text, wanted_format))| {
                *text != wanted_text || run.format != wanted_format
            })
        || final_p.layout != paragraph.layout
    {
        return Err(unsupported());
    }
    Ok(Some(output))
}

fn change_case(
    doc: &ImportedDocument,
    paragraph: &ImportedParagraph,
    runs: &[StyledRun<'_>],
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
            let text = scalar_range(run.text, left, right).ok_or_else(unsupported)?;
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
