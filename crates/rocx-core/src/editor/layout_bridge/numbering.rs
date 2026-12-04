//! Guarded direct list labels for the sectioned profile, not effective numbering.
use std::{
    cell::OnceCell,
    collections::{BTreeMap, BTreeSet},
};

use super::{
    Children, IGNORABLE, ImportedDocument, Node, Profile, attrs, content, exact, leaf,
    missing_body, paragraph_properties, shape, unique_properties,
};
use crate::{
    Diagnostic, NumberingAlignment, NumberingReference, NumberingSuffix, Result, Rule,
    editor::{
        BodyBlock, ImportedNumberingLevel,
        resource_fields::{Part, id, unsigned_decimal},
    },
    ooxml::WordParts,
};

/// Value format for a guarded numbering level. Literal bullets are single-level only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListLabelFormat {
    Decimal,
    UpperRoman,
    LowerRoman,
    UpperLetter,
    LowerLetter,
    Bullet,
}

/// Bounded punctuation and placeholder patterns for generated list labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListLabelTemplate {
    Bullet,
    CurrentDot,
    CumulativeDots,
    CurrentClosingParen,
    CurrentParenthesized,
}

/// Counter reset policy, separate from the active ancestor path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListRestart {
    Default,
    Never,
    AfterAncestor(u8),
}

/// Generated label face selection, independent of body runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListLabelFace {
    Regular,
    Bold,
    Oblique,
}

/// The concrete sequence and geometry of a supported direct list item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirectListSpec {
    pub format: ListLabelFormat,
    pub face: ListLabelFace,
    pub num_id: u32,
    /// Explicit zero-based level (0–8).
    pub level: u32,
    /// Starting value of this item's level.
    pub start: u32,
    pub template: ListLabelTemplate,
    /// Render every numeric placeholder in decimal, regardless of its level format.
    pub legal: bool,
    pub restart: ListRestart,
    /// Default label spacing affects only the first body row.
    pub first_row_gutter: bool,
    /// Non-source separator before the first body glyph.
    pub suffix: NumberingSuffix,
    pub alignment: NumberingAlignment,
    pub left_twips: i32,
    pub hanging_twips: i32,
    pub default_tab_twips: i32,
}

type Check<T> = std::result::Result<T, String>;
const LIST_LEVELS: usize = 9;

fn supported_reference(reference: Option<NumberingReference>) -> Check<NumberingReference> {
    match reference {
        Some(reference) if reference.id > 0 && usize::from(reference.level) < LIST_LEVELS => {
            Ok(reference)
        }
        _ => Err("direct numbering requires an explicit level in 0–8 and a positive numId".into()),
    }
}

pub(super) fn direct_reference(paragraph: &Node) -> Check<NumberingReference> {
    supported_reference(
        super::super::numbering::paragraph_reference(paragraph).map_err(|e| e.to_string())?,
    )
}

/// Read one slot per original direct body block (excluding terminal section
/// properties). Non-paragraph blocks and unnumbered paragraphs yield `None`;
/// nested paragraphs and other stories are not inspected. This validates
/// definitions and selects levels without assigning counter values. Pair with
/// [`super::resolve_sectioned_font_sizes`] for the complete raw body and style guard.
pub fn direct_list_specs(doc: &ImportedDocument) -> Result<Vec<Option<DirectListSpec>>> {
    let mut references = Vec::with_capacity(doc.body().len());
    for (index, block) in doc.body().iter().enumerate() {
        let reference = if let BodyBlock::Paragraph(paragraph) = block {
            doc.paragraph_numbering(&paragraph.anchor)?
                .map(|r| supported_reference(Some(r)))
                .transpose()
                .map_err(|message| body_error(index, message))?
        } else {
            None
        };
        references.push(reference);
    }
    if references.iter().all(Option::is_none) {
        return Ok(vec![None; references.len()]);
    }

    let root = doc.package.word(&doc.main)?;
    let body = root.child("w:body").ok_or_else(missing_body)?;
    resolve_list_specs(
        doc,
        references
            .into_iter()
            .zip(body.elements().filter(|n| n.name != "w:sectPr"))
            .enumerate()
            .map(|(index, (reference, paragraph))| {
                (paragraph, reference, format!("body block {index}"))
            }),
    )
}

pub(super) fn resolve_list_specs<'a>(
    doc: &ImportedDocument,
    requests: impl IntoIterator<Item = (&'a Node, Option<NumberingReference>, String)>,
) -> Result<Vec<Option<DirectListSpec>>> {
    let (_, numbering) = Part::Numbers
        .load(&doc.package, &doc.main)?
        .ok_or_else(|| unsupported("numbering", "missing relationship-selected numbering part"))?;
    let catalog = doc.numbering_catalog()?;
    let raw = RawCatalog::read(&numbering).map_err(|message| unsupported("numbering", message))?;
    let instances: BTreeMap<_, _> = catalog.instances.iter().map(|i| (i.num_id, i)).collect();
    let abstracts: BTreeMap<_, _> = catalog
        .abstracts
        .iter()
        .map(|a| (a.abstract_id, a))
        .collect();
    let styles = OnceCell::new();
    let selected_styles = || -> Check<&Node> {
        styles
            .get_or_init(|| doc.style_part())
            .as_ref()
            .map_err(|error| error.to_string())?
            .as_ref()
            .map(|(_, root)| root)
            .ok_or_else(|| {
                "missing relationship-selected styles part for numbering style links".into()
            })
    };
    let check_level_association = |level: &ImportedNumberingLevel| -> Check<()> {
        if let Some(style) = level.paragraph_style.as_deref() {
            verify_paragraph_style_association(selected_styles()?, style)?;
        }
        Ok(())
    };
    let default_tab = OnceCell::new();
    let resolve = |num_id| {
        let instance = instances.get(&num_id).ok_or("missing numbering instance")?;
        let selected = abstracts
            .get(&instance.abstract_id)
            .ok_or("missing abstract numbering definition")?;
        if !instance.style_ids.is_empty() && selected.style_link.is_none() {
            return Err("direct lists cannot use a style-owned numbering instance".into());
        }
        let style = selected.num_style_link.as_deref();
        let terminal_style = selected.style_link.as_deref();
        let overrides = raw.verify_instance(num_id)?;
        let raw_starts = overrides
            .iter()
            .enumerate()
            .filter_map(|(index, o)| o.and_then(|o| o.start).map(|start| (index, start)));
        let mut typed_starts: Vec<_> = instance
            .start_overrides
            .iter()
            .map(|o| (usize::from(o.level), o.start))
            .collect();
        typed_starts.sort_unstable();
        if !raw_starts.eq(typed_starts) {
            return Err("raw and typed numbering start overrides disagree".into());
        }
        let linked = style.or(terminal_style);
        let (abstract_num, direct_owner) = if let Some(linked_style) = linked {
            if style.is_some() {
                if terminal_style.is_some() || !selected.levels.is_empty() {
                    return Err(
                        "numbering style links require a separate alias without levels".into(),
                    );
                }
                raw.verify_alias(instance.abstract_id, linked_style)?;
            }
            let owner_id = resolve_numbering_style(selected_styles()?, linked_style)?;
            if !instance.style_ids.is_empty() && owner_id != num_id {
                return Err("a second numbering style cannot bind this concrete instance".into());
            }
            let owner = instances
                .get(&owner_id)
                .ok_or("missing style-owned numbering instance")?;
            let direct_owner = terminal_style.is_some() && owner_id == num_id;
            if owner.style_ids.as_slice() != [linked_style]
                || (!direct_owner
                    && (!owner.level_overrides.is_empty()
                        || !owner.start_overrides.is_empty()
                        || raw.verify_instance(owner_id)?.iter().any(Option::is_some)))
            {
                return Err(
                    "style-owned numbering instance must have one owner and no overrides".into(),
                );
            }
            let concrete = abstracts
                .get(&owner.abstract_id)
                .ok_or("missing style-owned numbering definition")?;
            if concrete.style_link.as_deref() != Some(linked_style)
                || concrete.num_style_link.is_some()
                || (terminal_style.is_some() && concrete.abstract_id != selected.abstract_id)
            {
                return Err(
                    "numbering style links require a reciprocal terminal definition".into(),
                );
            }
            (concrete, direct_owner)
        } else {
            (selected, false)
        };
        // A paragraph selects one validated level, not a partially checked list.
        let raw_levels = raw.levels(abstract_num.abstract_id, linked)?;
        let multilevel = raw_levels.len() > 1;
        if abstract_num.levels.len() != raw_levels.len() {
            return Err("raw and typed numbering levels disagree".into());
        }
        let mut specs = [None; LIST_LEVELS];
        for level in &abstract_num.levels {
            let index = usize::from(level.level);
            let raw_level = raw_levels
                .get(index)
                .copied()
                .ok_or("raw and typed numbering levels disagree")?;
            check_level_association(level)?;
            let mut spec = read_spec(num_id, level, raw_level, multilevel)?;
            if terminal_style.is_some() && !spec.first_row_gutter {
                return Err(
                    "direct style-owned numbering requires the unformatted default-tab profile"
                        .into(),
                );
            }
            if spec.first_row_gutter && spec.suffix == NumberingSuffix::Tab {
                spec.default_tab_twips = default_tab
                    .get_or_init(|| super::sectioned::declared_default_tab_interval(doc))
                    .as_ref()
                    .map_err(|e| e.to_string())?
                    .unwrap_or(720);
            }
            specs[index] = Some(spec);
        }
        let mut replacements = 0;
        for (index, item) in overrides.into_iter().enumerate() {
            let Some(item) = item else { continue };
            let target = specs[index]
                .as_mut()
                .ok_or("concrete override selects a missing numbering level")?;
            if let Some(node) = item.replacement {
                let typed = instance
                    .level_overrides
                    .iter()
                    .find(|typed| usize::from(typed.level) == index)
                    .ok_or("raw and typed numbering replacements disagree")?;
                check_level_association(typed)?;
                if linked.is_some() && !direct_owner {
                    return Err("numbering replacement requires the direct instance".into());
                }
                let mut paint = read_spec(num_id, typed, node, multilevel)?;
                let nested_default_pair = multilevel
                    && linked.is_none()
                    && paint.first_row_gutter
                    && target.first_row_gutter;
                if paint.first_row_gutter && paint.suffix == NumberingSuffix::Tab {
                    paint.default_tab_twips = default_tab
                        .get_or_init(|| super::sectioned::declared_default_tab_interval(doc))
                        .as_ref()
                        .map_err(|e| e.to_string())?
                        .unwrap_or(720);
                }
                if !nested_default_pair
                    && (paint.first_row_gutter != target.first_row_gutter
                        || paint.suffix != target.suffix
                        || (paint.left_twips, paint.hanging_twips)
                            != (target.left_twips, target.hanging_twips))
                {
                    return Err(
                        "numbering replacement must preserve the original indent and tab".into(),
                    );
                }
                *target = paint;
                replacements += 1;
            }
            if let Some(start) = item.start {
                if start == 0
                    && !(multilevel
                        && linked.is_none()
                        && target.format == ListLabelFormat::Decimal)
                {
                    return Err(
                        "zero start override requires an unlinked multilevel decimal counter"
                            .into(),
                    );
                }
                let inert_bullet = target.first_row_gutter
                    && target.format == ListLabelFormat::Bullet
                    && item.replacement.is_none();
                if !inert_bullet {
                    if (item.replacement.is_none() && target.format != ListLabelFormat::Decimal)
                        || target.format == ListLabelFormat::Bullet
                    {
                        return Err(
                            "start override requires a decimal list or a numeric replacement"
                                .into(),
                        );
                    }
                    target.start = start;
                }
            }
        }
        if replacements != instance.level_overrides.len() {
            return Err("raw and typed numbering replacements disagree".into());
        }
        Ok(specs)
    };

    let mut specs = BTreeMap::new();
    requests
        .into_iter()
        .map(|(paragraph, reference, location)| {
            let Some(reference) = reference else {
                return Ok(None);
            };
            let error = |message| unsupported(&location, message);
            let levels = match specs.entry(reference.id) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(resolve(reference.id).map_err(error)?)
                }
            };
            let spec = levels[usize::from(reference.level)].ok_or_else(|| {
                error(format!(
                    "level {} requires an explicit multilevel definition containing that level",
                    reference.level
                ))
            })?;
            verify_body_properties(paragraph, reference, spec).map_err(error)?;
            Ok(Some(spec))
        })
        .collect()
}

fn verify_paragraph_style_association(styles: &Node, style: &str) -> Check<()> {
    // A level's pStyle association is not a paragraph's effective style.
    // Body formatting and inherited numPr are checked by the body gate.
    let mut candidates = styles
        .elements()
        .filter(|node| node.name == "w:style" && node.get("w:styleId") == Some(style));
    if !matches!(candidates.next(), Some(node) if node.get("w:type") == Some("paragraph"))
        || candidates.next().is_some()
    {
        return Err(
            "numbering level must associate with an existing unique paragraph style".into(),
        );
    }
    Ok(())
}

fn unsupported(location: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(Rule::UnsupportedProfile, message).at(location)
}

fn body_error(index: usize, message: String) -> Diagnostic {
    unsupported(&format!("body block {index}"), message)
}

fn resolve_numbering_style(styles: &Node, style: &str) -> Check<u32> {
    let mut candidates = styles
        .elements()
        .filter(|node| node.name == "w:style" && node.get("w:styleId") == Some(style));
    let node = candidates.next().ok_or("missing numbering alias style")?;
    if candidates.next().is_some() || node.get("w:type") != Some("numbering") {
        return Err("numbering alias requires one numbering style".into());
    }
    attrs(node, &["w:type", "w:styleId", "w:customStyle"])?;
    content(node, Children::Elements)?;
    if !matches!(node.get("w:customStyle"), None | Some("1" | "true")) {
        return Err("unsupported w:customStyle on numbering alias style".into());
    }
    let [name, props] = exact(node)?;
    leaf(name, "w:name", &["w:val"])?;
    shape(props, "w:pPr", &[], Children::Elements)?;
    let [numbering] = exact(props)?;
    shape(numbering, "w:numPr", &[], Children::Elements)?;
    let [number] = exact(numbering)?;
    leaf(number, "w:numId", &["w:val"])?;
    number
        .get("w:val")
        .and_then(unsigned_decimal)
        .filter(|id| *id > 0)
        .ok_or_else(|| "numbering alias style requires a positive numId".into())
}

// Resolve only referenced definitions, but reject root markup that could hide
// another definition. The typed catalog checks identities and duplicates.
#[derive(Default)]
struct RawCatalog<'a> {
    instances: BTreeMap<u32, &'a Node>,
    abstracts: BTreeMap<u32, &'a Node>,
}

#[derive(Clone, Copy)]
struct ConcreteOverride<'a> {
    start: Option<u32>,
    replacement: Option<&'a Node>,
}

impl<'a> RawCatalog<'a> {
    fn read(root: &'a Node) -> Check<Self> {
        attrs(root, &[IGNORABLE])?;
        content(root, Children::Elements)?;
        let mut catalog = Self::default();
        for child in root.elements() {
            let (key, entries) = match child.name.as_str() {
                "w:num" => ("w:numId", &mut catalog.instances),
                "w:abstractNum" => ("w:abstractNumId", &mut catalog.abstracts),
                "w:numPicBullet" | "w:numIdMacAtCleanup" => continue,
                _ => return Err(format!("unsupported {} in w:numbering", child.name)),
            };
            entries.insert(id(child, key).map_err(|e| e.to_string())?, child);
        }
        Ok(catalog)
    }

    fn verify_instance(&self, num_id: u32) -> Check<[Option<ConcreteOverride<'a>>; LIST_LEVELS]> {
        let node = self.instances.get(&num_id).ok_or("missing raw w:num")?;
        attrs(node, &["w:numId"])?;
        content(node, Children::Elements)?;
        let mut children = node.elements();
        leaf(
            children.next().ok_or("missing w:abstractNumId")?,
            "w:abstractNumId",
            &["w:val"],
        )?;
        let mut overrides = [None; LIST_LEVELS];
        for node in children {
            let (index, payload) = Self::concrete_override(node)?;
            if overrides[index].replace(payload).is_some() {
                return Err("duplicate concrete numbering override level".into());
            }
        }
        Ok(overrides)
    }

    fn concrete_override(override_level: &'a Node) -> Check<(usize, ConcreteOverride<'a>)> {
        shape(
            override_level,
            "w:lvlOverride",
            &["w:ilvl"],
            Children::Elements,
        )?;
        let level = id(override_level, "w:ilvl").map_err(|e| e.to_string())? as usize;
        if level >= LIST_LEVELS {
            return Err("start override selects a level outside 0–8".into());
        }
        let mut payload = override_level.elements();
        let first = payload
            .next()
            .ok_or("expected a start-only override or replacement level")?;
        let (start, replacement) = if first.name == "w:startOverride" {
            leaf(first, "w:startOverride", &["w:val"])?;
            let start = first
                .get("w:val")
                .and_then(unsigned_decimal)
                .ok_or("expected unsigned w:startOverride")?;
            (Some(start), payload.next())
        } else {
            (None, Some(first))
        };
        if payload.next().is_some() {
            return Err("expected at most one start and replacement in w:lvlOverride".into());
        }
        if let Some(replacement) = replacement {
            shape(replacement, "w:lvl", &["w:ilvl"], Children::Elements)?;
            if id(replacement, "w:ilvl").map_err(|e| e.to_string())? as usize != level {
                return Err("numbering replacement level differs from its override slot".into());
            }
        }
        Ok((level, ConcreteOverride { start, replacement }))
    }

    fn verify_alias(&self, abstract_id: u32, style: &str) -> Check<()> {
        let node = self
            .abstracts
            .get(&abstract_id)
            .ok_or("missing raw numbering alias")?;
        attrs(node, &["w:abstractNumId"])?;
        content(node, Children::Elements)?;
        let mut children = node.elements();
        let first = children.next().ok_or("missing w:numStyleLink")?;
        let link = if first.name == "w:multiLevelType" {
            leaf(first, "w:multiLevelType", &["w:val"])?;
            if !matches!(first.get("w:val"), Some("singleLevel" | "multilevel")) {
                return Err("unsupported alias w:multiLevelType value".into());
            }
            children.next().ok_or("missing w:numStyleLink")?
        } else {
            first
        };
        leaf(link, "w:numStyleLink", &["w:val"])?;
        if link.get("w:val") != Some(style) || children.next().is_some() {
            return Err("unsupported numbering alias metadata".into());
        }
        Ok(())
    }

    fn levels(&self, abstract_id: u32, owner: Option<&str>) -> Check<Vec<&'a Node>> {
        let node = self
            .abstracts
            .get(&abstract_id)
            .ok_or("missing raw w:abstractNum")?;
        attrs(node, &["w:abstractNumId"])?;
        content(node, Children::Elements)?;
        let mut metadata = BTreeSet::new();
        let mut levels = [None; LIST_LEVELS];
        let mut multilevel = None;
        for child in node.elements() {
            if child.name != "w:lvl" && !metadata.insert(child.name.as_str()) {
                return Err(format!("duplicate {} in w:abstractNum", child.name));
            }
            match child.name.as_str() {
                "w:lvl" => {
                    let index = id(child, "w:ilvl").map_err(|e| e.to_string())?;
                    let slot = levels
                        .get_mut(index as usize)
                        .ok_or("only numbering levels 0–8 are supported")?;
                    if slot.replace(child).is_some() {
                        return Err("duplicate abstract numbering level".into());
                    }
                }
                // These properties only identify a numbering template or
                // control its presentation in a producer's list UI.
                "w:nsid" | "w:tmpl" | "w:name" => {
                    attrs(child, &["w:val"])?;
                    content(child, Children::Empty)?;
                    if child.get("w:val").is_none() {
                        return Err(format!("unsupported {} value", child.name));
                    }
                }
                "w:multiLevelType" => {
                    attrs(child, &["w:val"])?;
                    content(child, Children::Empty)?;
                    multilevel = match child.get("w:val") {
                        Some("singleLevel") => Some(false),
                        Some("multilevel") => Some(true),
                        _ => return Err("unsupported w:multiLevelType value".into()),
                    };
                }
                "w:styleLink" if owner.is_some() => {
                    leaf(child, "w:styleLink", &["w:val"])?;
                    if child.get("w:val") != owner {
                        return Err("raw and typed numbering style links disagree".into());
                    }
                }
                _ => return Err(format!("unsupported {} in w:abstractNum", child.name)),
            }
        }
        let count = levels.iter().take_while(|level| level.is_some()).count();
        if count == 0
            || multilevel.is_some_and(|kind| kind != (count > 1))
            || levels[count..].iter().any(Option::is_some)
        {
            return Err("w:multiLevelType must match level 0 or a contiguous multilevel prefix starting at 0".into());
        }
        Ok(levels.into_iter().flatten().collect())
    }
}

fn read_spec(
    num_id: u32,
    level: &ImportedNumberingLevel,
    raw: &Node,
    multilevel: bool,
) -> Check<DirectListSpec> {
    use ListLabelTemplate::*;
    let start = level
        .start
        .filter(|&v| v > 0)
        .ok_or("expected positive w:start")?;
    let default_format = match (level.format.as_deref(), level.text.as_deref()) {
        (Some("bullet"), Some("•")) => Some((ListLabelFormat::Bullet, Bullet)),
        (Some("decimal"), Some("%1.")) => Some((ListLabelFormat::Decimal, CurrentDot)),
        (Some("lowerRoman"), Some("(%1)")) if start <= 3999 => {
            Some((ListLabelFormat::LowerRoman, CurrentParenthesized))
        }
        _ => None,
    };
    if !multilevel
        && level.level == 0
        && level.paragraph_format.is_none()
        && let Some((format, template)) = default_format
    {
        attrs(raw, &["w:ilvl"])?;
        content(raw, Children::Elements)?;
        let mut children = raw.elements();
        let start_node = children.next().ok_or("missing w:start")?;
        let format_node = children.next().ok_or("missing w:numFmt")?;
        let mut label = children.next().ok_or("missing w:lvlText")?;
        leaf(start_node, "w:start", &["w:val"])?;
        leaf(format_node, "w:numFmt", &["w:val"])?;
        if label.name == "w:suff" {
            leaf(label, "w:suff", &["w:val"])?;
            if level.suffix.is_none() {
                return Err("raw and typed numbering suffix disagree".into());
            }
            label = children.next().ok_or("missing w:lvlText")?;
        }
        leaf(label, "w:lvlText", &["w:val"])?;
        if let Some(alignment) = children.next() {
            leaf(alignment, "w:lvlJc", &["w:val"])?;
            if level.alignment.is_none() {
                return Err("raw and typed numbering alignment disagree".into());
            }
        }
        if children.next().is_some() {
            return Err("unsupported formatting in default-tab list level".into());
        }
        let alignment = level.alignment.unwrap_or(NumberingAlignment::Left);
        if matches!(
            alignment,
            NumberingAlignment::Start | NumberingAlignment::End
        ) {
            return Err("unsupported logical numbering alignment".into());
        }
        return Ok(DirectListSpec {
            format,
            face: ListLabelFace::Regular,
            num_id,
            level: 0,
            start,
            template,
            legal: false,
            first_row_gutter: true,
            suffix: level.suffix.unwrap_or(NumberingSuffix::Tab),
            alignment,
            restart: ListRestart::Default,
            left_twips: 0,
            hanging_twips: 0,
            default_tab_twips: 0,
        });
    }
    let format = match level.format.as_deref() {
        Some("decimal") => ListLabelFormat::Decimal,
        Some("upperRoman") => ListLabelFormat::UpperRoman,
        Some("lowerRoman") => ListLabelFormat::LowerRoman,
        Some("upperLetter") => ListLabelFormat::UpperLetter,
        Some("lowerLetter") => ListLabelFormat::LowerLetter,
        Some("bullet") if !multilevel => ListLabelFormat::Bullet,
        _ if multilevel => {
            return Err(
                "expected a decimal, Roman or Latin letter format at each multilevel depth".into(),
            );
        }
        _ => {
            return Err(
                "expected an explicit decimal, Roman, Latin letter, or bullet format".into(),
            );
        }
    };
    if matches!(
        format,
        ListLabelFormat::UpperRoman | ListLabelFormat::LowerRoman
    ) && start > 3999
    {
        return Err("Roman list counters must be in 1–3999".into());
    }
    let template = if format == ListLabelFormat::Bullet {
        "•".to_string()
    } else {
        (1..=level.level + 1)
            .map(|level| format!("%{level}."))
            .collect()
    };
    let slot = format!("%{}", level.level + 1);
    let pattern = match level.text.as_deref() {
        Some("•") if format == ListLabelFormat::Bullet => Some(Bullet),
        Some(text) if format != ListLabelFormat::Bullet => {
            if text.strip_suffix('.') == Some(slot.as_str()) {
                Some(CurrentDot)
            } else if text == template {
                Some(CumulativeDots)
            } else if text.strip_suffix(')') == Some(slot.as_str()) {
                Some(CurrentClosingParen)
            } else if text
                .strip_prefix('(')
                .and_then(|text| text.strip_suffix(')'))
                == Some(slot.as_str())
            {
                Some(CurrentParenthesized)
            } else {
                None
            }
        }
        _ => None,
    };
    let bad_pattern = || {
        format!(
            "expected level {} with label template {template}, left alignment, and tab suffix",
            level.level
        )
    };
    let pattern = pattern.ok_or_else(bad_pattern)?;
    let default_nested = multilevel
        && raw
            .child("w:pPr")
            .is_none_or(|props| props.child("w:tabs").is_none());
    if !default_nested
        && (level.alignment != Some(NumberingAlignment::Left)
            || level.suffix != Some(NumberingSuffix::Tab))
    {
        return Err(bad_pattern());
    }
    // The typed level omits the numbering-only "num" tab and can omit active
    // attributes on paragraph properties. Check the full selected level shape.
    attrs(raw, &["w:ilvl"])?;
    content(raw, Children::Elements)?;
    unique_properties(raw)?;
    let mut restart = ListRestart::Default;
    let mut face = ListLabelFace::Regular;
    for child in raw.elements() {
        match child.name.as_str() {
            // The typed reader already checks these required scalar leaves.
            "w:start" | "w:numFmt" | "w:lvlText" | "w:lvlJc" | "w:suff" | "w:pPr" => (),
            "w:pStyle" => {
                leaf(child, "w:pStyle", &["w:val"])?;
                if child.get("w:val") != level.paragraph_style.as_deref() {
                    return Err("raw and typed paragraph-style association disagree".into());
                }
            }
            "w:isLgl" if format != ListLabelFormat::Bullet => {
                leaf(child, "w:isLgl", &["w:val"])?;
                let legal = match child.get("w:val") {
                    None | Some("true" | "1" | "on") => true,
                    Some("false" | "0" | "off") => false,
                    _ => return Err("expected boolean w:isLgl".into()),
                };
                if level.is_legal != Some(legal) {
                    return Err("raw and typed legal numbering disagree".into());
                }
            }
            "w:lvlRestart" => {
                leaf(child, "w:lvlRestart", &["w:val"])?;
                let raw = child.get("w:val").and_then(unsigned_decimal);
                restart =
                    match (raw, level.restart) {
                        (Some(0), Some(0)) => ListRestart::Never,
                        (Some(n), Some(typed)) if n == typed && n <= u32::from(level.level) => {
                            ListRestart::AfterAncestor((n - 1) as u8)
                        }
                        _ => return Err(
                            "unsupported w:lvlRestart: expected zero or a one-based ancestor level"
                                .into(),
                        ),
                    };
            }
            "w:rPr" => {
                attrs(child, &[])?;
                if default_nested {
                    face = read_label_face(level, child)?;
                } else {
                    content(child, Children::Empty)?;
                }
            }
            _ => return Err(format!("unsupported {} in w:lvl", child.name)),
        }
    }
    if default_nested {
        let (left_twips, hanging_twips) = raw.child("w:pPr").map_or(Ok((0, 0)), |props| {
            attrs(props, &[])?;
            content(props, Children::Elements)?;
            let [ind] = exact(props)?;
            if ind.name != "w:ind" {
                return Err("expected only w:ind for an implicit numbering tab".into());
            }
            read_numbering_indent(level, ind, true)
        })?;
        return Ok(DirectListSpec {
            format,
            face,
            num_id,
            level: u32::from(level.level),
            start,
            template: pattern,
            legal: level.is_legal.unwrap_or(false),
            restart,
            first_row_gutter: true,
            suffix: level.suffix.unwrap_or(NumberingSuffix::Tab),
            alignment: level.alignment.unwrap_or(NumberingAlignment::Left),
            left_twips,
            hanging_twips,
            default_tab_twips: 0,
        });
    }
    let props = raw.child("w:pPr").ok_or("missing numbering w:pPr")?;
    attrs(props, &[])?;
    content(props, Children::Elements)?;
    unique_properties(props)?;
    for child in props.elements() {
        if !matches!(child.name.as_str(), "w:ind" | "w:tabs") {
            return Err(format!("unsupported {} in numbering w:pPr", child.name));
        }
    }
    let ind = props.child("w:ind").ok_or("missing numbering w:ind")?;
    let (left_twips, hanging_twips) = read_numbering_indent(level, ind, false)?;
    let twips = |node: &Node, key| {
        node.get(key)
            .and_then(unsigned_decimal)
            .and_then(|n| i32::try_from(n).ok())
            .ok_or_else(|| format!("expected twip integer {key} in {}", node.name))
    };
    let tabs = props
        .child("w:tabs")
        .ok_or("missing explicit numbering tab")?;
    attrs(tabs, &[])?;
    content(tabs, Children::Elements)?;
    let mut stops = tabs.elements();
    let tab = stops.next().ok_or("missing explicit numbering tab")?;
    if tab.name != "w:tab" || stops.next().is_some() {
        return Err("expected exactly one explicit numbering tab".into());
    }
    attrs(tab, &["w:val", "w:pos", "w:leader"])?;
    content(tab, Children::Empty)?;
    // The public authoring model can emit a regular left tab, not the
    // legacy numbering tab. For the literal bullet, either fixes the
    // body start at the same hanging-indent boundary.
    let tab_kind = tab.get("w:val");
    if !(tab_kind == Some("num") || (format == ListLabelFormat::Bullet && tab_kind == Some("left")))
        || twips(tab, "w:pos")? != left_twips
        || !matches!(tab.get("w:leader"), None | Some("none"))
    {
        return Err("expected a numbering tab at w:left with no leader".into());
    }
    Ok(DirectListSpec {
        format,
        face: ListLabelFace::Regular,
        num_id,
        level: u32::from(level.level),
        start,
        template: pattern,
        legal: level.is_legal.unwrap_or(false),
        restart,
        first_row_gutter: false,
        suffix: NumberingSuffix::Tab,
        alignment: NumberingAlignment::Left,
        left_twips,
        hanging_twips,
        default_tab_twips: 0,
    })
}

fn read_label_face(level: &ImportedNumberingLevel, props: &Node) -> Check<ListLabelFace> {
    content(props, Children::Elements)?;
    unique_properties(props)?;
    let mut bold = None;
    let mut italic = None;
    for child in props.elements() {
        let toggle = match child.name.as_str() {
            "w:b" => &mut bold,
            "w:i" => &mut italic,
            _ => {
                return Err(format!(
                    "unsupported numbering label property {}",
                    child.name
                ));
            }
        };
        *toggle = Some(super::sectioned::on_off_switch(
            child,
            "numbering label property",
        )?);
    }
    let typed = level.label_format.as_ref();
    if typed.and_then(|format| format.bold) != bold
        || typed.and_then(|format| format.italic) != italic
    {
        return Err("numbering label toggles disagree with typed run formatting".into());
    }
    match (bold == Some(true), italic == Some(true)) {
        (true, true) => Err("combined bold and italic numbering labels are unsupported".into()),
        (true, false) => Ok(ListLabelFace::Bold),
        (false, true) => Ok(ListLabelFace::Oblique),
        (false, false) => Ok(ListLabelFace::Regular),
    }
}

fn read_numbering_indent(
    level: &ImportedNumberingLevel,
    ind: &Node,
    allow_omitted_hanging: bool,
) -> Check<(i32, i32)> {
    attrs(ind, &["w:left", "w:hanging"])?;
    content(ind, Children::Empty)?;
    let twips = |key| {
        ind.get(key)
            .and_then(unsigned_decimal)
            .and_then(|n| i32::try_from(n).ok())
            .ok_or_else(|| format!("expected twip integer {key} in w:ind"))
    };
    let left = twips("w:left")?;
    let hanging = match ind.get("w:hanging") {
        None if allow_omitted_hanging => None,
        _ => Some(twips("w:hanging")?),
    };
    if left < hanging.unwrap_or(0) || (!allow_omitted_hanging && hanging == Some(0)) {
        return Err(if allow_omitted_hanging {
            "expected w:left >= w:hanging"
        } else {
            "expected w:left >= w:hanging > 0"
        }
        .into());
    }
    if !level.paragraph_format.as_ref().is_some_and(|format| {
        format.left_indent == Some(f64::from(left) / 20.)
            && format.first_line_indent == hanging.map(|n| -f64::from(n) / 20.)
    }) {
        return Err("numbering indents disagree with typed paragraph formatting".into());
    }
    Ok((left, hanging.unwrap_or(0)))
}

fn verify_body_properties(
    paragraph: &Node,
    reference: NumberingReference,
    spec: DirectListSpec,
) -> Check<()> {
    let props = paragraph.child("w:pPr").ok_or("missing numbering w:pPr")?;
    if paragraph
        .elements()
        .next()
        .is_none_or(|n| n.name != "w:pPr")
    {
        return Err("misplaced w:pPr".into());
    }
    paragraph_properties(props, Profile::SectionedFontSizes)?;
    if direct_reference(paragraph)? != reference {
        return Err("raw and typed paragraph numbering references disagree".into());
    }
    if matches!(
        spec.alignment,
        NumberingAlignment::Start | NumberingAlignment::End
    ) && props.child("w:bidi").is_some_and(|bidi| {
        super::sectioned::on_off_switch(bidi, "paragraph property") != Ok(false)
    }) {
        return Err("logical numbering alignment requires a left-to-right paragraph".into());
    }
    if props
        .child("w:jc")
        .is_some_and(|jc| jc.get("w:val") != Some("left"))
    {
        return Err("paragraph alignment conflicts with left-aligned numbering".into());
    }
    if spec.first_row_gutter && props.child("w:tabs").is_some() {
        return Err("paragraph tabs conflict with default label placement".into());
    }
    if let Some(ind) = props.child("w:ind") {
        if spec.first_row_gutter {
            return Err("paragraph indents conflict with default label placement".into());
        }
        let disagrees = |key, value| {
            ind.get(key)
                .is_some_and(|raw| raw.parse::<i32>().ok() != Some(value))
        };
        if ind.get("w:firstLine").is_some()
            || disagrees("w:left", spec.left_twips)
            || disagrees("w:hanging", spec.hanging_twips)
        {
            return Err("paragraph indents conflict with numbering indents".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{opc::PackagePlan, xml::W};

    const NUM_PR: &str = "<w:numPr><w:ilvl w:val='0'/><w:numId w:val='7'/></w:numPr>";
    const CHILD_PR: &str = "<w:numPr><w:ilvl w:val='1'/><w:numId w:val='7'/></w:numPr>";
    const LEVEL: &str = "<w:lvl w:ilvl='0'><w:start w:val='3'/><w:numFmt w:val='decimal'/>\
         <w:suff w:val='tab'/><w:lvlText w:val='%1.'/><w:lvlJc w:val='left'/>\
         <w:pPr><w:tabs><w:tab w:val='num' w:pos='600'/></w:tabs>\
         <w:ind w:left='600' w:hanging='300'/></w:pPr></w:lvl>";
    const CHILD_LEVEL: &str = "<w:lvl w:ilvl='1'><w:start w:val='5'/><w:numFmt w:val='decimal'/>\
         <w:suff w:val='tab'/><w:lvlText w:val='%1.%2.'/><w:lvlJc w:val='left'/>\
         <w:pPr><w:tabs><w:tab w:val='num' w:pos='960'/></w:tabs>\
         <w:ind w:left='960' w:hanging='420'/></w:pPr></w:lvl>";
    const INSTANCE: &str = "<w:num w:numId='7'><w:abstractNumId w:val='2'/></w:num>";
    const SPEC: DirectListSpec = DirectListSpec {
        format: ListLabelFormat::Decimal,
        face: ListLabelFace::Regular,
        num_id: 7,
        level: 0,
        start: 3,
        template: ListLabelTemplate::CurrentDot,
        legal: false,
        restart: ListRestart::Default,
        first_row_gutter: false,
        suffix: NumberingSuffix::Tab,
        alignment: NumberingAlignment::Left,
        left_twips: 600,
        hanging_twips: 300,
        default_tab_twips: 0,
    };

    fn parse(name: &str, children: &str) -> Node {
        Node::parse(format!("<w:{name} xmlns:w='{W}'>{children}</w:{name}>").as_bytes()).unwrap()
    }

    fn main(body: &str) -> Node {
        parse("document", &format!("<w:body>{body}</w:body>"))
    }

    fn paragraph_with(props: &str) -> String {
        format!("<w:p><w:pPr>{props}</w:pPr><w:r><w:t>body</w:t></w:r></w:p>")
    }

    fn catalog_with_type(kind: &str, levels: &str, instance: &str) -> String {
        format!(
            "<w:abstractNum w:abstractNumId='2'><w:multiLevelType w:val='{kind}'/>\
             {levels}</w:abstractNum>{instance}"
        )
    }

    fn catalog(level: &str, instance: &str) -> String {
        catalog_with_type("singleLevel", level, instance)
    }

    fn document(body: &str, numbering: Option<&str>) -> ImportedDocument {
        let mut package = ImportedDocument::open(include_bytes!("../../../assets/default.docx"))
            .unwrap()
            .package;
        package.put("word/document.xml", main(body)).unwrap();
        // The conventional part is an orphan. Reading it would fail to find
        // the instances used in these tests.
        package
            .put("word/numbering.xml", parse("numbering", ""))
            .unwrap();
        let path = "word/_rels/document.xml.rels";
        let mut relationships = package.xml(path).unwrap();
        let relationship = relationships
            .elements_mut()
            .find(|n| n.get("Target") == Some("numbering.xml"))
            .unwrap();
        if let Some(numbering) = numbering {
            relationship.set("Target", "relocated-numbering.xml");
            let relocated = "word/relocated-numbering.xml";
            package
                .put(relocated, parse("numbering", numbering))
                .unwrap();
            package
                .content_type(
                    relocated,
                    "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml",
                )
                .unwrap();
        } else {
            relationship.set(
                "Type",
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml",
            );
        }
        package.put(path, relationships).unwrap();
        let bytes = PackagePlan::new(package).unwrap().to_bytes().unwrap();
        ImportedDocument::open(&bytes).unwrap()
    }

    #[test]
    fn projects_original_body_slots_and_distinguishes_concrete_ids() {
        let other = NUM_PR.replace("val='7'", "val='8'");
        let nested = NUM_PR.replace("val='7'", "val='99'");
        let body = format!(
            "{}<w:tbl><w:tr><w:tc>{}</w:tc></w:tr></w:tbl><w:p/>{}{}<w:sectPr/>",
            paragraph_with(NUM_PR),
            paragraph_with(&nested),
            paragraph_with(&other),
            paragraph_with(&format!(
                "{NUM_PR}<w:spacing w:before='10'/><w:ind w:left='600' w:right='8' w:hanging='300'/>\
                 <w:jc w:val='left'/><w:sectPr/>"
            )),
        );
        let shared = format!("{INSTANCE}{}", INSTANCE.replace("numId='7'", "numId='8'"));
        let doc = document(&body, Some(&catalog(LEVEL, &shared)));
        assert_eq!(
            direct_list_specs(&doc).unwrap(),
            [
                Some(SPEC),
                None,
                None,
                Some(DirectListSpec { num_id: 8, ..SPEC }),
                Some(SPEC),
            ]
        );
        let nested_only = format!(
            "<w:tbl><w:tr><w:tc>{}</w:tc></w:tr></w:tbl>",
            paragraph_with(&nested)
        );
        assert_eq!(
            direct_list_specs(&document(&nested_only, None)).unwrap(),
            [None]
        );
        assert!(direct_list_specs(&document(&paragraph_with(NUM_PR), None)).is_err());
    }

    #[test]
    fn only_sectioned_body_accepts_explicit_numbering_references_through_level_eight() {
        use super::super::verify_document_profile;

        let root = main(&paragraph_with(NUM_PR));
        verify_document_profile(&root, Profile::SectionedFontSizes).unwrap();
        verify_document_profile(
            &main(&paragraph_with(&NUM_PR.replace("val='0'", "val='8'"))),
            Profile::SectionedFontSizes,
        )
        .unwrap();
        for profile in [
            Profile::Plain,
            Profile::Direct,
            Profile::FontSizes,
            Profile::StoryFontSizes,
        ] {
            let error = verify_document_profile(&root, profile)
                .unwrap_err()
                .to_string();
            assert!(error.contains("w:numPr"), "{error}");
        }
        for invalid in [
            NUM_PR.replace("val='0'", "val='9'"),
            NUM_PR.replace("val='0'", "val='bogus'"),
            NUM_PR.replace("val='7'", "val='0'"),
            NUM_PR.replace("val='7'", "val='bogus'"),
            NUM_PR.replace(" w:val='7'", " w:val='7' w:extra='1'"),
            NUM_PR.replace("<w:ilvl w:val='0'/>", ""),
            NUM_PR.replace(
                "<w:ilvl w:val='0'/>",
                "<w:ilvl w:val='0'/><w:ilvl w:val='0'/>",
            ),
            NUM_PR.replace("</w:numPr>", "<w:ins/></w:numPr>"),
            format!("{NUM_PR}{NUM_PR}"),
            "<w:numPr><w:numId w:val='7'/><w:ilvl w:val='0'/></w:numPr>".into(),
        ] {
            let root = main(&paragraph_with(&invalid));
            assert!(
                verify_document_profile(&root, Profile::SectionedFontSizes).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn projects_selected_multilevel_start_and_geometry_by_index() {
        let numbering = catalog_with_type("multilevel", &format!("{CHILD_LEVEL}{LEVEL}"), INSTANCE);
        let child = DirectListSpec {
            level: 1,
            start: 5,
            template: ListLabelTemplate::CumulativeDots,
            left_twips: 960,
            hanging_twips: 420,
            ..SPEC
        };
        let child_props = format!("{CHILD_PR}<w:ind w:left='960' w:hanging='420'/>");
        let body = format!(
            "{}{}{}",
            paragraph_with(NUM_PR),
            paragraph_with(&child_props),
            paragraph_with(NUM_PR)
        );
        assert_eq!(
            direct_list_specs(&document(&body, Some(&numbering))).unwrap(),
            [Some(SPEC), Some(child), Some(SPEC)]
        );
        assert_eq!(
            direct_list_specs(&document(&paragraph_with(CHILD_PR), Some(&numbering))).unwrap(),
            [Some(child)]
        );
        let props = format!("{CHILD_PR}<w:ind w:left='600' w:hanging='300'/>");
        let error = direct_list_specs(&document(&paragraph_with(&props), Some(&numbering)))
            .unwrap_err()
            .to_string();
        assert!(error.contains("indents conflict"), "{error}");
    }

    #[test]
    fn supports_single_level_formats_without_a_type() {
        let body = paragraph_with(NUM_PR);
        for (xml, format) in [
            ("decimal", ListLabelFormat::Decimal),
            ("upperRoman", ListLabelFormat::UpperRoman),
            ("lowerRoman", ListLabelFormat::LowerRoman),
            ("upperLetter", ListLabelFormat::UpperLetter),
            ("lowerLetter", ListLabelFormat::LowerLetter),
        ] {
            let level = LEVEL.replace("val='decimal'", &format!("val='{xml}'"));
            let numbering =
                catalog(&level, INSTANCE).replace("<w:multiLevelType w:val='singleLevel'/>", "");
            assert_eq!(
                direct_list_specs(&document(&body, Some(&numbering))).unwrap(),
                [Some(DirectListSpec { format, ..SPEC })]
            );
        }
    }

    #[test]
    fn rejects_invalid_multilevel_shapes_and_validates_unused_levels() {
        let root = paragraph_with(NUM_PR);
        let child = paragraph_with(CHILD_PR);
        let both = format!("{LEVEL}{CHILD_LEVEL}");
        let multi = |levels: &str| catalog_with_type("multilevel", levels, INSTANCE);
        let check = |body, markup: String, expected| {
            let error = direct_list_specs(&document(body, Some(&markup)))
                .unwrap_err()
                .to_string();
            assert!(error.contains(expected), "{markup}: {error}");
        };
        for invalid in [
            catalog(&both, INSTANCE),
            catalog_with_type("hybridMultilevel", &both, INSTANCE),
            multi(LEVEL),
            multi(CHILD_LEVEL),
            multi(&both).replace("w:val='multilevel'", "w:val='multilevel' w:extra='1'"),
            multi(&both).replace(
                "<w:multiLevelType w:val='multilevel'/>",
                "<w:multiLevelType/>",
            ),
        ] {
            check(&root, invalid, "w:multiLevelType");
        }
        check(&child, catalog(LEVEL, INSTANCE), "level 1 requires");
        check(
            &root,
            multi(&format!(
                "{both}{}",
                CHILD_LEVEL.replace("ilvl='1'", "ilvl='3'")
            )),
            "contiguous multilevel prefix",
        );
        check(
            &root,
            multi(&format!("{both}{CHILD_LEVEL}")),
            "duplicate abstract numbering level",
        );
        for (from, to, expected) in [
            (
                "val='decimal'",
                "val='ordinal'",
                "decimal, Roman or Latin letter",
            ),
            (
                "val='decimal'",
                "val='bullet'",
                "decimal, Roman or Latin letter",
            ),
            ("val='%1.%2.'", "val='%1.%3.'", "label template %1.%2."),
            ("<w:start w:val='5'/>", "", "positive w:start"),
            ("w:pos='960'", "w:pos='961'", "at w:left"),
            (
                "</w:lvl>",
                "<w:lvlRestart w:val='2'/></w:lvl>",
                "w:lvlRestart",
            ),
        ] {
            check(
                &root,
                multi(&format!("{LEVEL}{}", CHILD_LEVEL.replace(from, to))),
                expected,
            );
        }
        check(
            &child,
            multi(&both.replace("val='%1.'", "val='[%1]'")),
            "label template %1.",
        );
        check(
            &root,
            multi(&both).replace("</w:num>", "<w:lvlOverride w:ilvl='1'/></w:num>"),
            "start-only override or replacement level",
        );
    }

    #[test]
    fn rejects_selected_level_semantics_missing_or_hidden_in_typed_view() {
        let body = paragraph_with(NUM_PR);
        let check = |markup: &str, expected| {
            let error = direct_list_specs(&document(&body, Some(markup)))
                .unwrap_err()
                .to_string();
            assert!(error.contains(expected), "{markup}: {error}");
        };
        for (from, to, expected) in [
            ("<w:start w:val='3'/>", "", "positive w:start"),
            (
                "<w:start w:val='3'/>",
                "<w:start w:val='0'/>",
                "positive w:start",
            ),
            ("val='decimal'", "val='none'", "bullet format"),
            ("val='%1.'", "val='%2)'", "label template %1."),
            ("<w:suff w:val='tab'/>", "", "tab suffix"),
            ("val='left'", "val='right'", "left alignment"),
            (
                "<w:tabs><w:tab w:val='num' w:pos='600'/></w:tabs>",
                "",
                "explicit numbering tab",
            ),
            ("w:pos='600'", "w:pos='610'", "at w:left"),
            ("w:val='num'", "w:val='left'", "numbering tab at w:left"),
            ("w:pos='600'", "w:pos='600' w:leader='dot'", "no leader"),
            (
                "</w:tabs>",
                "<w:tab w:val='num' w:pos='600'/></w:tabs>",
                "exactly one",
            ),
            (
                "w:hanging='300'",
                "w:hanging='0'",
                "w:left >= w:hanging > 0",
            ),
            (
                "w:hanging='300'",
                "w:hanging='601'",
                "w:left >= w:hanging > 0",
            ),
            (
                "w:hanging='300'",
                "w:hanging='300' w:leftChars='120'",
                "w:leftChars",
            ),
            ("</w:pPr>", "<w:keepNext/></w:pPr>", "w:keepNext"),
            (
                "</w:lvl>",
                "<w:rPr><w:b/></w:rPr></w:lvl>",
                "content in w:rPr",
            ),
            (
                "</w:lvl>",
                "<w:lvlRestart w:val='1'/></w:lvl>",
                "w:lvlRestart",
            ),
        ] {
            check(&catalog(&LEVEL.replace(from, to), INSTANCE), expected);
        }
        let base = catalog(LEVEL, INSTANCE);
        check(
            &base.replace("singleLevel", "multilevel"),
            "w:multiLevelType",
        );
        check(
            &base.replace("<w:lvl ", "<w:numStyleLink w:val='Style'/><w:lvl "),
            "style links",
        );
        check(
            &base.replace("</w:num>", "<w:lvlOverride w:ilvl='0'/></w:num>"),
            "start-only override",
        );
        check(
            &base.replace("w:numId='7'", "w:numId='8'"),
            "missing numbering instance",
        );
    }

    #[test]
    fn decimal_start_overrides_select_only_existing_levels() {
        let body = paragraph_with(NUM_PR);
        let with_override = |level: &str, payload: &str| {
            catalog(
                level,
                &INSTANCE.replace("</w:num>", &format!("{payload}</w:num>")),
            )
        };
        const START: &str =
            "<w:lvlOverride w:ilvl='0'><w:startOverride w:val='7'/></w:lvlOverride>";
        let source = document(&body, Some(&with_override(LEVEL, START)));
        assert_eq!(direct_list_specs(&source).unwrap()[0].unwrap().start, 7);
        let multi = catalog_with_type(
            "multilevel",
            &format!("{LEVEL}{CHILD_LEVEL}"),
            &INSTANCE.replace("</w:num>", &format!("{START}</w:num>")),
        );
        assert_eq!(
            direct_list_specs(&document(&body, Some(&multi))).unwrap()[0]
                .unwrap()
                .start,
            7
        );

        for (level, payload) in [
            (LEVEL.to_owned(), START.replace("val='7'", "val='0'")),
            (LEVEL.to_owned(), START.replace("ilvl='0'", "ilvl='1'")),
            (
                LEVEL.to_owned(),
                START.replace("val='7'", "val='7' w:unexpected='x'"),
            ),
            (
                LEVEL.to_owned(),
                START.replace("val='7'/>", "val='7'>x</w:startOverride>"),
            ),
            (LEVEL.to_owned(), format!("{START}{START}")),
            (
                LEVEL.replace("val='decimal'", "val='upperRoman'"),
                START.to_owned(),
            ),
            (
                LEVEL.to_owned(),
                START.replace(
                    "</w:lvlOverride>",
                    &format!("{CHILD_LEVEL}</w:lvlOverride>"),
                ),
            ),
        ] {
            let source = document(&body, Some(&with_override(&level, &payload)));
            assert!(direct_list_specs(&source).is_err(), "{payload}");
        }
    }

    #[test]
    fn literal_bullet_uses_only_a_single_u2022_and_the_fixed_hanging_gutter() {
        let body = paragraph_with(NUM_PR);
        let bullet = LEVEL
            .replace("val='decimal'", "val='bullet'")
            .replace("val='%1.'", "val='•'");
        let specs =
            |level: &str| direct_list_specs(&document(&body, Some(&catalog(level, INSTANCE))));
        for tab in ["num", "left"] {
            assert_eq!(
                specs(&bullet.replace("val='num'", &format!("val='{tab}'"))).unwrap(),
                [Some(DirectListSpec {
                    format: ListLabelFormat::Bullet,
                    template: ListLabelTemplate::Bullet,
                    ..SPEC
                })]
            );
        }
        for (from, to, expected) in [
            ("val='•'", "val='%1.'", "label template •"),
            ("val='•'", "val='••'", "label template •"),
            ("val='•'", "val='\u{f0b7}'", "label template •"),
            ("val='num'", "val='right'", "numbering tab at w:left"),
            ("w:pos='600'", "w:pos='601'", "numbering tab at w:left"),
            ("val='tab'", "val='space'", "tab suffix"),
            (
                "</w:lvl>",
                "<w:lvlPicBulletId w:val='1'/></w:lvl>",
                "w:lvlPicBulletId",
            ),
            (
                "</w:lvl>",
                "<w:rPr><w:rFonts w:ascii='Symbol'/></w:rPr></w:lvl>",
                "content in w:rPr",
            ),
        ] {
            let error = specs(&bullet.replace(from, to)).unwrap_err().to_string();
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn rejects_conflicting_direct_paragraph_properties() {
        let catalog = catalog(LEVEL, INSTANCE);
        for (props, expected) in [
            ("<w:jc w:val='center'/>", "alignment conflicts"),
            ("<w:ind w:left='480'/>", "indents conflict"),
            ("<w:ind w:left='600' w:hanging='270'/>", "indents conflict"),
            ("<w:ind w:firstLine='0'/>", "indents conflict"),
            (
                "<w:tabs><w:tab w:val='num' w:pos='600'/></w:tabs>",
                "unsupported paragraph property w:tabs",
            ),
        ] {
            let body = paragraph_with(&format!("{NUM_PR}{props}"));
            let error = direct_list_specs(&document(&body, Some(&catalog)))
                .unwrap_err()
                .to_string();
            assert!(error.contains(expected), "{props}: {error}");
        }
    }
}
