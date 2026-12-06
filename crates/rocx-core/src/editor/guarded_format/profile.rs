use super::*;
use crate::{Color, Underline};
use std::cell::RefCell;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const W14: &str = "http://schemas.microsoft.com/office/word/2010/wordml";
const M: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const REL_PREFIX: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const XML: &str = "http://www.w3.org/XML/1998/namespace";
type Toggle = (bool, bool);
type Nodes<'a, 'i> = Vec<Xml<'a, 'i>>;

#[derive(Default)]
pub(super) struct Catalog {
    styles: BTreeMap<String, Option<Style>>,
    defaults: BTreeMap<String, String>,
    initial: Toggle,
    cache: RefCell<BTreeMap<String, Toggle>>,
}

struct Style {
    kind: String,
    base: Option<String>,
    toggles: Toggle,
}

fn part<T>(
    doc: &ImportedDocument,
    name: &str,
    f: impl FnOnce(Xml<'_, '_>) -> Option<T>,
) -> Option<T> {
    let bytes = doc.package.parts.get(name)?;
    let text = crate::xml::decode(bytes).ok()?;
    let tree = crate::xml::parse_with_read_budget(&text).ok()?;
    f(tree.root_element())
}

fn relationship(root: Xml<'_, '_>, kind: &str) -> Option<Option<String>> {
    if !root.has_tag_name((REL, "Relationships")) {
        return None;
    }
    let typ = format!("{REL_PREFIX}{kind}");
    let mut matches = root
        .children()
        .filter(|n| n.attribute("Type") == Some(typ.as_str()));
    let Some(rel) = matches.next() else {
        return Some(None);
    };
    if matches.next().is_some()
        || !rel.has_tag_name((REL, "Relationship"))
        || rel.attribute("TargetMode").unwrap_or("Internal") != "Internal"
    {
        return None;
    }
    Some(Some(rel.attribute("Target")?.to_owned()))
}

impl Catalog {
    pub(super) fn read(doc: &ImportedDocument) -> Option<Self> {
        if doc.main != "word/document.xml"
            || doc.package.parts.len() > 2048
            || doc.package.parts.values().map(|p| p.len()).sum::<usize>() > 4 * 1024 * 1024
        {
            return None;
        }
        let main = part(doc, "_rels/.rels", |n| relationship(n, "officeDocument"))??;
        if !matches!(main.as_str(), "word/document.xml" | "/word/document.xml") {
            return None;
        }
        let rels = "word/_rels/document.xml.rels";
        let target = if doc.package.parts.contains_key(rels) {
            part(doc, rels, |n| relationship(n, "styles"))?
        } else {
            None
        };
        match target.as_deref() {
            None => Some(Self::default()),
            Some("styles.xml" | "/word/styles.xml") => part(doc, "word/styles.xml", Self::from_xml),
            _ => None,
        }
    }

    fn from_xml(root: Xml<'_, '_>) -> Option<Self> {
        if !root.has_tag_name((W, "styles")) || !attrs(root, &[(MC, "Ignorable")]) {
            return None;
        }
        let mut catalog = Self::default();
        let mut defaults_seen = false;
        for node in root.children().filter(Xml::is_element) {
            if node.has_tag_name((W, "latentStyles")) {
                continue;
            }
            if node.has_tag_name((W, "docDefaults")) {
                if defaults_seen {
                    return None;
                }
                defaults_seen = true;
                for wrapper in group(node)? {
                    let (name, run) = match wrapper.tag_name().name() {
                        "rPrDefault" => ("rPr", true),
                        "pPrDefault" => ("pPr", false),
                        _ => return None,
                    };
                    for member in group(wrapper)? {
                        if !member.has_tag_name((W, name)) {
                            return None;
                        }
                        if run {
                            catalog.initial = style_toggles(member)?;
                        } else {
                            layout(member, false)?;
                        }
                    }
                }
                continue;
            }
            if !node.has_tag_name((W, "style")) {
                return None;
            }
            let kind = node.attribute((W, "type")).unwrap_or_default();
            let id = node.attribute((W, "styleId")).filter(|id| !id.is_empty());
            if on_off(node.attribute((W, "default")).or(Some("0")))?
                && catalog.defaults.insert(kind.into(), id?.into()).is_some()
            {
                return None;
            }
            if let Some(id) = id {
                catalog
                    .styles
                    .entry(id.into())
                    .and_modify(|slot| *slot = None)
                    .or_insert_with(|| checked_style(node));
            }
        }
        Some(catalog)
    }

    fn inherited<'a>(&'a self, kind: &str, mut id: Option<&'a str>) -> Option<Toggle> {
        let mut path = Vec::new();
        let mut visited = BTreeSet::new();
        let mut result = (false, false);
        while let Some(key) = id {
            let style = self.styles.get(key)?.as_ref()?;
            if style.kind != kind || !visited.insert(key) {
                return None;
            }
            if let Some(cached) = self.cache.borrow().get(key) {
                result = *cached;
                break;
            }
            path.push((key, style.toggles));
            id = style.base.as_deref();
        }
        if !path.is_empty() {
            let mut cache = self.cache.borrow_mut();
            for (key, (b, i)) in path.into_iter().rev() {
                result = (result.0 ^ b, result.1 ^ i);
                cache.insert(key.into(), result);
            }
        }
        Some(result)
    }

    pub(super) fn effective(&self, style: Option<&str>, direct: &RunFormat) -> Option<Toggle> {
        let (pb, pi) = self.inherited("paragraph", style)?;
        let character = direct.style.as_deref();
        let (cb, ci) = self.inherited(
            "character",
            character.or(self.defaults.get("character").map(String::as_str)),
        )?;
        if character.is_none() && (cb || ci) {
            return None;
        }
        Some((
            direct.bold.unwrap_or(self.initial.0 ^ pb ^ cb),
            direct.italic.unwrap_or(self.initial.1 ^ pi ^ ci),
        ))
    }
}

fn checked_style(node: Xml<'_, '_>) -> Option<Style> {
    if !attrs(
        node,
        &[
            (W, "styleId"),
            (W, "type"),
            (W, "default"),
            (W, "customStyle"),
        ],
    ) {
        return None;
    }
    let kind = node.attribute((W, "type"))?;
    let mut style = Style {
        kind: kind.into(),
        base: None,
        toggles: (false, false),
    };
    let mut seen = BTreeSet::new();
    for child in node.children().filter(|n| !n.is_text()) {
        let name = child.tag_name().name();
        if child.tag_name().namespace() != Some(W) || !seen.insert(name) {
            return None;
        }
        match name {
            "pPr" if kind == "paragraph" => {
                layout(child, false)?;
            }
            "rPr" => style.toggles = style_toggles(child)?,
            "basedOn" => style.base = Some(value(child)?.into()),
            "name" | "aliases" | "next" | "link" | "autoRedefine" | "hidden" | "uiPriority"
            | "semiHidden" | "unhideWhenUsed" | "qFormat" | "locked" | "personal"
            | "personalCompose" | "personalReply" | "rsid" => (),
            _ => return None,
        }
    }
    Some(style)
}

fn group<'a, 'i>(node: Xml<'a, 'i>) -> Option<Nodes<'a, 'i>> {
    if node.attributes().len() != 0 {
        return None;
    }
    let children = elements(node)?;
    let mut seen = BTreeSet::new();
    children
        .iter()
        .all(|n| n.tag_name().namespace() == Some(W) && seen.insert(n.tag_name().name()))
        .then_some(children)
}

fn elements<'a, 'i>(node: Xml<'a, 'i>) -> Option<Nodes<'a, 'i>> {
    let mut elements = Vec::new();
    for child in node.children() {
        if child.is_element() {
            elements.push(child);
        } else if !child.is_text() || !child.text()?.trim().is_empty() {
            return None;
        }
    }
    Some(elements)
}

fn attrs(node: Xml<'_, '_>, allowed: &[(&str, &str)]) -> bool {
    node.attributes().all(|a| {
        a.namespace()
            .is_some_and(|ns| allowed.contains(&(ns, a.name())))
    })
}

fn leaf(node: Xml<'_, '_>) -> bool {
    node.children()
        .all(|n| n.is_text() && n.text().is_some_and(|t| t.trim().is_empty()))
}

fn value<'a>(node: Xml<'a, '_>) -> Option<&'a str> {
    if !leaf(node) || !attrs(node, &[(W, "val")]) {
        return None;
    }
    node.attribute((W, "val")).filter(|v| !v.is_empty())
}

fn on_off(v: Option<&str>) -> Option<bool> {
    match v {
        None | Some("1" | "true" | "on") => Some(true),
        Some("0" | "false" | "off") => Some(false),
        _ => None,
    }
}

fn toggle_leaf(n: Xml<'_, '_>) -> Option<bool> {
    (leaf(n) && attrs(n, &[(W, "val")])).then_some(())?;
    on_off(n.attribute((W, "val")))
}

fn layout<'a>(node: Xml<'a, '_>, direct: bool) -> Option<Option<&'a str>> {
    let mut style = None;
    for (index, child) in group(node)?.into_iter().enumerate() {
        match child.tag_name().name() {
            "pStyle" if direct && index == 0 => style = Some(value(child)?),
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
                if leaf(child) && child.attributes().all(|a| a.namespace() == Some(W)) => {}
            _ => return None,
        }
    }
    Some(style)
}

fn style_toggles(node: Xml<'_, '_>) -> Option<Toggle> {
    let mut flags = (false, false);
    for child in group(node)? {
        match child.tag_name().name() {
            "b" => flags.0 = toggle_leaf(child)?,
            "i" => flags.1 = toggle_leaf(child)?,
            "bCs" | "iCs" | "strike" | "caps" | "smallCaps" => {
                toggle_leaf(child)?;
            }
            "rFonts" | "dstrike" | "outline" | "shadow" | "emboss" | "imprint" | "noProof"
            | "snapToGrid" | "vanish" | "webHidden" | "color" | "spacing" | "w" | "kern"
            | "position" | "sz" | "szCs" | "highlight" | "u" | "effect" | "bdr" | "shd"
            | "fitText" | "vertAlign" | "lang" | "eastAsianLayout" | "specVanish" | "oMath"
            | "em"
                if leaf(child) && child.attributes().all(|a| a.namespace() == Some(W)) => {}
            _ => return None,
        }
    }
    Some(flags)
}

fn direct_run(node: Xml<'_, '_>) -> Option<(RunFormat, Option<String>)> {
    let mut direct = RunFormat::default();
    let mut underline = None;
    for child in group(node)? {
        match child.tag_name().name() {
            "b" => direct.bold = Some(toggle_leaf(child)?),
            "i" => direct.italic = Some(toggle_leaf(child)?),
            "bCs" => direct.bold_complex_script = Some(toggle_leaf(child)?),
            "iCs" => direct.italic_complex_script = Some(toggle_leaf(child)?),
            "strike" => direct.strike = Some(toggle_leaf(child)?),
            "caps" => direct.all_caps = Some(toggle_leaf(child)?),
            "smallCaps" => direct.small_caps = Some(toggle_leaf(child)?),
            "rFonts" if leaf(child) && attrs(child, &[(W, "ascii"), (W, "hAnsi")]) => {
                let font = child.attribute((W, "ascii")).filter(|f| !f.is_empty())?;
                if child.attribute((W, "hAnsi")) != Some(font) {
                    return None;
                }
                direct.font = Some(font.into());
            }
            "rStyle" => direct.style = Some(value(child)?.into()),
            "color" => {
                let text = value(child)?;
                if text.len() != 6 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return None;
                }
                direct.color = Some(Color::Rgb(
                    [0, 2, 4].map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()),
                ));
            }
            "sz" | "szCs" => {
                let s = value(child)?;
                if s.len() > 4 || s.starts_with('0') || !s.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                let size = Some(f64::from(s.parse::<u16>().ok()?) / 2.);
                if child.has_tag_name((W, "sz")) {
                    direct.size = size;
                } else {
                    direct.size_complex_script = size;
                }
            }
            "u" => {
                let token = value(child)?;
                direct.underline = match token {
                    "none" => Some(Underline::None),
                    "single" => Some(Underline::Single),
                    "double" => Some(Underline::Double),
                    "dotted" => Some(Underline::Dotted),
                    "dash" => Some(Underline::Dash),
                    "wave" => Some(Underline::Wave),
                    "words" => Some(Underline::Words),
                    "thick" | "dottedHeavy" | "dashedHeavy" | "dashLong" | "dashLongHeavy"
                    | "dotDash" | "dashDotHeavy" | "dotDotDash" | "dashDotDotHeavy"
                    | "wavyHeavy" | "wavyDouble" => None,
                    _ => return None,
                };
                underline = Some(token.into());
            }
            "vertAlign" => match value(child)? {
                "baseline" => {
                    direct.superscript = Some(false);
                    direct.subscript = Some(false);
                }
                "superscript" => direct.superscript = Some(true),
                "subscript" => direct.subscript = Some(true),
                _ => return None,
            },
            _ => return None,
        }
    }
    Some((direct, underline))
}

pub(super) fn paragraph(
    node: Xml<'_, '_>,
    styles: &Catalog,
    native: &ImportedParagraph,
) -> Option<GuardedFormatParagraph> {
    if !node.has_tag_name((W, "p"))
        || native.has_opaque_content
        || !attrs(
            node,
            &[
                (W, "rsidR"),
                (W, "rsidRPr"),
                (W, "rsidRDefault"),
                (W, "rsidP"),
                (W, "rsidDel"),
                (W14, "paraId"),
                (W14, "textId"),
            ],
        )
    {
        return None;
    }
    let mut children = elements(node)?.into_iter().peekable();
    let mut style = styles.defaults.get("paragraph").map(String::as_str);
    if let Some(props) = children.next_if(|n| n.has_tag_name((W, "pPr"))) {
        style = layout(props, true)?.or(style);
    }
    styles.inherited("paragraph", style)?;
    if children.len() != native.inline_structure.len() || children.len() == 0 {
        return None;
    }
    let mut remaining = native.text.as_str();
    let mut runs = Vec::new();
    for (run, binding) in children.zip(&native.inline_structure) {
        if !run.has_tag_name((W, "r")) || run.attributes().len() != 0 {
            return None;
        }
        let mut leaves = elements(run)?.into_iter().peekable();
        let (direct, underline_token) = leaves
            .next_if(|n| n.has_tag_name((W, "rPr")))
            .map_or(Some((RunFormat::default(), None)), direct_run)?;
        let t = leaves.next()?;
        if leaves.next().is_some()
            || !t.has_tag_name((W, "t"))
            || !attrs(t, &[(XML, "space")])
            || t.children().any(|c| !c.is_text())
        {
            return None;
        }
        let space = t.attribute((XML, "space"));
        let text = t.text()?;
        if text.is_empty()
            || !matches!(space, None | Some("preserve"))
            || (space.is_none() && (text.starts_with(' ') || text.ends_with(' ')))
            || text.contains(|c| matches!(c, '\x00'..='\x1f' | '\u{85}' | '\u{2028}' | '\u{2029}'))
        {
            return None;
        }
        let ImportedInlineNode::Run(binding) = binding else {
            return None;
        };
        if !matches!(binding.items.as_slice(), [ImportedInline::Text(stored)] if stored == text) {
            return None;
        }
        remaining = remaining.strip_prefix(text)?;
        let (bold, italic) = styles.effective(style, &direct)?;
        runs.push(GuardedFormatRun {
            text: text.into(),
            direct,
            underline_token,
            bold,
            italic,
        });
    }
    remaining.is_empty().then(|| GuardedFormatParagraph {
        style_id: style.map(str::to_owned),
        runs,
    })
}

pub(super) fn main_blocks<'a, 'i>(root: Xml<'a, 'i>) -> Option<Nodes<'a, 'i>> {
    if !root.has_tag_name((W, "document")) || !attrs(root, &[(MC, "Ignorable"), (W, "conformance")])
    {
        return None;
    }
    let mut bodies = root.children().filter(|n| n.has_tag_name((W, "body")));
    let body = bodies.next()?;
    if bodies.next().is_some() || body.attributes().len() != 0 {
        return None;
    }
    let mut blocks: Vec<_> = body.children().filter(Xml::is_element).collect();
    if blocks.last().is_some_and(|n| n.has_tag_name((W, "sectPr"))) {
        blocks.pop();
    }
    if blocks.iter().any(|n| n.has_tag_name((W, "sectPr"))) {
        return None;
    }
    Some(blocks)
}

pub(super) fn safe_blocks(blocks: &[Xml<'_, '_>]) -> Vec<bool> {
    let mut result = Vec::new();
    let (mut ranges, mut proof, mut fields) = (BTreeSet::new(), BTreeSet::new(), 0usize);
    for block in blocks {
        let before = ranges.is_empty() && proof.is_empty() && fields == 0;
        let mut pending = vec![*block];
        while let Some(node) = pending.pop() {
            if !node.is_element() {
                continue;
            }
            let tag = node.tag_name();
            let ns = tag.namespace();
            let name = tag.name();
            let edge = name
                .strip_suffix("Start")
                .map(|family| (family, true))
                .or_else(|| name.strip_suffix("End").map(|family| (family, false)))
                .filter(|(family, _)| !family.is_empty());
            if node.has_tag_name((MC, "AlternateContent")) {
                return result;
            }
            if !matches!(ns, Some(W | M)) {
                if edge.is_some() && name.contains("Range") {
                    return result;
                }
                continue;
            }
            if ns == Some(W) && matches!(name, "pPr" | "rPr" | "txbxContent") {
                continue;
            }
            if node.has_tag_name((W, "fldChar")) {
                match node.attribute((W, "fldCharType")) {
                    Some("begin") => fields += 1,
                    Some("end") if fields > 0 => fields -= 1,
                    Some("separate") if fields > 0 => (),
                    _ => return result,
                }
            } else if node.has_tag_name((W, "proofErr")) {
                let (key, start) = match node.attribute((W, "type")) {
                    Some("spellStart") => ("spell", true),
                    Some("spellEnd") => ("spell", false),
                    Some("gramStart") => ("gram", true),
                    Some("gramEnd") => ("gram", false),
                    _ => return result,
                };
                if !(if start {
                    proof.insert(key)
                } else {
                    proof.remove(key)
                }) {
                    return result;
                }
            } else if let Some((family, start)) = edge.filter(|(family, _)| {
                ns == Some(W)
                    && matches!(
                        *family,
                        "bookmark"
                            | "commentRange"
                            | "perm"
                            | "moveFromRange"
                            | "moveToRange"
                            | "customXmlInsRange"
                            | "customXmlDelRange"
                            | "customXmlMoveFromRange"
                            | "customXmlMoveToRange"
                    )
            }) {
                let Some(id) = node.attribute((W, "id")) else {
                    return result;
                };
                let id = if family == "perm" {
                    id.into()
                } else {
                    let Some(id) = decimal(id) else {
                        return result;
                    };
                    id
                };
                let key = (family, id);
                if !(if start {
                    ranges.insert(key)
                } else {
                    ranges.remove(&key)
                }) {
                    return result;
                }
            } else if name.ends_with("RangeStart") || name.ends_with("RangeEnd") {
                return result;
            }
            pending.extend(node.children().rev());
        }
        result.push(before && ranges.is_empty() && proof.is_empty() && fields == 0);
    }
    result
}

fn decimal(value: &str) -> Option<String> {
    let unsigned = value.strip_prefix(['-', '+']).unwrap_or(value);
    if unsigned.is_empty() || !unsigned.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let digits = unsigned.trim_start_matches('0');
    Some(if !digits.is_empty() && value.starts_with('-') {
        format!("-{digits}")
    } else {
        digits.into()
    })
}
