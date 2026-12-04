//! Guarded size, opt-in Latin face, and limited spacing cascade.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    LatinLanguage, Profile, ResolvedParagraphSizes, ResolvedParagraphSpacing, direct_faces,
};
use crate::{
    Diagnostic, Result, Rule,
    xml::{Content, Node},
};

pub(super) struct SizeResolver<'a> {
    catalog: Catalog<'a>,
    document_defaults: StyleDefaults<'a>,
    pub(super) suppresses_auto_hyphens: bool,
}

impl<'a> SizeResolver<'a> {
    pub(super) fn new(styles: Option<&'a Node>, baseline: i32, profile: Profile) -> Result<Self> {
        if baseline <= 0 {
            return Err(unsupported("font size baseline", "expected a positive size").into());
        }
        let (catalog, document_defaults, suppresses_auto_hyphens) =
            Catalog::read(styles, baseline, profile)
                .map_err(|message| unsupported("styles", message))?;
        Ok(Self {
            catalog,
            document_defaults,
            suppresses_auto_hyphens,
        })
    }

    pub(super) fn body(&mut self, body: &'a Node) -> Result<Vec<ResolvedParagraphSizes>> {
        self.body_with_links(body, false)
    }

    pub(super) fn body_with_links(
        &mut self,
        body: &'a Node,
        include_links: bool,
    ) -> Result<Vec<ResolvedParagraphSizes>> {
        body.elements()
            .enumerate()
            .filter(|(_, node)| node.name == "w:p")
            .map(|(index, paragraph)| {
                self.paragraph_with_links(paragraph, &format!("body block {index}"), include_links)
                    .map(|(sizes, _)| sizes)
            })
            .collect()
    }

    pub(super) fn require_document_face(&self, family: &str) -> Result<()> {
        if self.document_defaults.font.latin != Some(family) {
            return Err(unsupported(
                "styles",
                format!("expected literal w:ascii and w:hAnsi document defaults for {family}"),
            )
            .into());
        }
        Ok(())
    }

    pub(super) fn require_locked_document_face(
        &self,
        family: &str,
        theme: &super::theme::MinorLatin<'_>,
    ) -> Result<()> {
        let defaults = self.document_defaults.font;
        if defaults.minor_theme_latin {
            defaults
                .require_locked_theme_face(family, theme)
                .map_err(|message| unsupported("styles", message))?;
            Ok(())
        } else {
            self.require_document_face(family)
        }
    }

    pub(super) fn sectioned_body_paragraph(
        &mut self,
        paragraph: &'a Node,
        location: &str,
    ) -> Result<(ResolvedParagraphSizes, Option<ResolvedParagraphSpacing>)> {
        let (sizes, defaults) = self.paragraph_with_links(paragraph, location, true)?;
        let spacing = defaults
            .spacing
            .for_body(paragraph, false)
            .map_err(|message| unsupported(location, message))?;
        Ok((sizes, spacing))
    }

    pub(super) fn default_table_style(&self) -> Result<Option<&'a Node>> {
        let result: Check<_> = (|| {
            let mut active = None;
            for &style in &self.catalog.default_table_candidates {
                if !style_default(style)? {
                    continue;
                }
                if active.replace(style).is_some() {
                    return Err("duplicate default table styles".into());
                }
                let id = required_id(style, "w:styleId")?;
                if !matches!(self.catalog.by_id.get(id), Some(Some(_))) {
                    return Err(format!("duplicate active style ID {id:?}"));
                }
            }
            Ok(active)
        })();
        result.map_err(|message| unsupported("styles", message).into())
    }

    pub(super) fn verify_image_defaults(&mut self, styles: Option<&Node>) -> Result<()> {
        let check: Check<()> = (|| {
            if let Some(id) = self.catalog.default_paragraph()? {
                if id != "Normal" {
                    return Err(
                        "image paragraphs require the default Normal style or no default".into(),
                    );
                }
                if self
                    .catalog
                    .by_id
                    .get(id)
                    .and_then(|style| *style)
                    .is_some_and(|style| style.child("w:basedOn").is_some())
                {
                    return Err("image paragraphs do not support a base style for Normal".into());
                }
            }
            Ok(())
        })();
        check.map_err(|message| unsupported("styles", message))?;
        self.verify_default_character_style(styles)
    }

    /// A default character style must not supply formatting (including a face)
    /// outside the supported paragraph-style and document-default cascade.
    pub(super) fn verify_default_character_style(&self, styles: Option<&Node>) -> Result<()> {
        let check: Check<()> =
            (|| {
                let mut active = false;
                for style in styles.into_iter().flat_map(Node::elements).filter(|style| {
                    style.name == "w:style" && style.get("w:type") == Some("character")
                }) {
                    if !style_default(style)? {
                        continue;
                    }
                    if active {
                        return Err("duplicate default character styles".into());
                    }
                    active = true;
                    let id = required_id(style, "w:styleId")?;
                    if !matches!(self.catalog.by_id.get(id), Some(Some(_))) {
                        return Err(format!("duplicate active style ID {id:?}"));
                    }
                    shape(
                        style,
                        &["w:type", "w:styleId", "w:default", "w:customStyle"],
                        true,
                    )?;
                    super::unique_properties(style)?;
                    for child in style.elements() {
                        match child.name.as_str() {
                            "w:name" | "w:aliases" | "w:uiPriority" | "w:semiHidden"
                            | "w:unhideWhenUsed" | "w:qFormat" | "w:rsid" => {
                                shape(child, &["w:val"], false)?
                            }
                            "w:rPr" => shape(child, &[], false)?,
                            _ => {
                                return Err(format!(
                                    "unsupported {} in default character style",
                                    child.name
                                ));
                            }
                        }
                    }
                }
                Ok(())
            })();
        check.map_err(|message| unsupported("styles", message).into())
    }

    pub(super) fn paragraph(
        &mut self,
        paragraph: &'a Node,
        location: &str,
    ) -> Result<ResolvedParagraphSizes> {
        self.paragraph_with_inherited_face(paragraph, location)
            .map(|(sizes, _)| sizes)
    }

    pub(super) fn paragraph_with_inherited_face(
        &mut self,
        paragraph: &'a Node,
        location: &str,
    ) -> Result<(ResolvedParagraphSizes, InheritedFont<'a>)> {
        let (sizes, defaults) = self.paragraph_with_links(paragraph, location, false)?;
        if defaults.spacing != ResolvedParagraphSpacing::default() {
            return Err(
                unsupported(location, "inherited spacing is only supported in body flow").into(),
            );
        }
        Ok((sizes, defaults.font))
    }

    pub(super) fn sectioned_named_body_paragraph(
        &mut self,
        paragraph: &'a Node,
        location: &str,
    ) -> Result<(
        ResolvedParagraphSizes,
        InheritedFont<'a>,
        Option<ResolvedParagraphSpacing>,
    )> {
        let (sizes, defaults) = self.paragraph_with_links(paragraph, location, false)?;
        let spacing = defaults
            .spacing
            .for_body(paragraph, true)
            .map_err(|message| unsupported(location, message))?;
        Ok((sizes, defaults.font, spacing))
    }

    pub(super) fn locked_body_paragraph(
        &mut self,
        paragraph: &'a Node,
        location: &str,
    ) -> Result<(
        ResolvedParagraphSizes,
        InheritedFont<'a>,
        ResolvedParagraphSpacing,
    )> {
        // The locked-control markup guard forbids direct paragraph properties
        // and validates each admitted text wrapper separately. Only inherited
        // spacing participates; never infer spacing from the stored cache.
        let (sizes, defaults) = self.paragraph_with_links(paragraph, location, false)?;
        Ok((sizes, defaults.font, defaults.spacing))
    }

    fn paragraph_with_links(
        &mut self,
        paragraph: &'a Node,
        location: &str,
        allow_links: bool,
    ) -> Result<(ResolvedParagraphSizes, StyleDefaults<'a>)> {
        let explicit =
            paragraph_style(paragraph).map_err(|message| unsupported(location, message))?;
        let style = match explicit {
            Some(id) => Some(id),
            None => self
                .catalog
                .default_paragraph()
                .map_err(|message| unsupported("styles", message))?,
        };
        let defaults = match style {
            Some(id) => self
                .catalog
                .resolve(id, self.document_defaults)
                .map_err(|message| unsupported(location, message))?,
            None => self.document_defaults,
        };
        let mut run_sizes = Vec::new();
        let runs = paragraph.elements().flat_map(|node| {
            let direct = (node.name == "w:r"
                && !(allow_links
                    && (node.child("w:footnoteReference").is_some()
                        || node.child("w:commentReference").is_some())))
            .then_some(node);
            let linked = (allow_links && matches!(node.name.as_str(), "w:hyperlink" | "w:ins"))
                .then(|| node.elements());
            direct.into_iter().chain(linked.into_iter().flatten())
        });
        for run in runs {
            let size = one(run, "w:rPr")
                .and_then(|props| props.map_or(Ok(None), run_size))
                .map_err(|message| {
                    unsupported(&format!("{location} run {}", run_sizes.len()), message)
                })?;
            run_sizes.push(size.unwrap_or(defaults.size));
        }
        Ok((
            ResolvedParagraphSizes {
                default_size: defaults.size,
                run_sizes,
                language: defaults.font.language,
            },
            defaults,
        ))
    }
}

type Check<T> = std::result::Result<T, String>;
const IGNORABLE: &str = "{http://schemas.openxmlformats.org/markup-compatibility/2006}Ignorable";

fn unsupported(location: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(Rule::UnsupportedProfile, message).at(location)
}

#[derive(Clone, Copy)]
struct StyleDefaults<'a> {
    size: i32,
    font: InheritedFont<'a>,
    spacing: ResolvedParagraphSpacing,
}

#[derive(Default)]
struct RunOverrides<'a> {
    size: Option<i32>,
    font: InheritedFont<'a>,
}

#[derive(Default)]
struct StyleOverrides<'a> {
    run: RunOverrides<'a>,
    spacing: ResolvedParagraphSpacing,
}

#[derive(Clone, Copy, Default)]
pub(super) struct InheritedFont<'a> {
    pub(super) latin: Option<&'a str>,
    pub(super) minor_theme_latin: bool,
    pub(super) has_inactive_slots: bool,
    pub(super) has_complex_size: bool,
    language: Option<LatinLanguage>,
}

impl InheritedFont<'_> {
    pub(super) fn require_locked_theme_face(
        self,
        family: &str,
        theme: &super::theme::MinorLatin<'_>,
    ) -> Check<()> {
        if self.latin.is_some() {
            return Err("unsupported mixed inherited theme and literal font declarations".into());
        }
        let selected = theme.face()?;
        if selected != family {
            return Err(format!(
                "theme requests {selected}; locked control requires the pinned {family} pair"
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Default)]
enum InheritedFaces {
    #[default]
    Disallowed,
    LatinOnly,
    LiteralAscii,
    WithInactiveSlots,
}

impl<'a> StyleOverrides<'a> {
    fn apply(self, base: StyleDefaults<'a>) -> StyleDefaults<'a> {
        StyleDefaults {
            size: self.run.size.unwrap_or(base.size),
            font: InheritedFont {
                latin: self.run.font.latin.or(base.font.latin),
                // Keep both kinds of declaration visible so the caller can
                // reject a mixed theme/literal cascade, not guess precedence.
                minor_theme_latin: self.run.font.minor_theme_latin || base.font.minor_theme_latin,
                // Overriding the Latin pair does not clear an ancestor's
                // declarations for the other slots.
                has_inactive_slots: self.run.font.has_inactive_slots
                    || base.font.has_inactive_slots,
                // A Latin size override cannot clear a complex-script size.
                has_complex_size: self.run.font.has_complex_size || base.font.has_complex_size,
                language: self.run.font.language.or(base.font.language),
            },
            spacing: self.spacing.over(base.spacing),
        }
    }
}

#[derive(Default)]
struct Catalog<'a> {
    // None marks a duplicate ID. A collision matters only if the ID is selected.
    by_id: BTreeMap<&'a str, Option<&'a Node>>,
    default_candidates: Vec<&'a Node>,
    default_table_candidates: Vec<&'a Node>,
    default_id: Option<Option<&'a str>>,
    resolved: BTreeMap<&'a str, StyleDefaults<'a>>,
    inherited_faces: InheritedFaces,
    allow_spacing: bool,
}

impl<'a> Catalog<'a> {
    fn read(
        root: Option<&'a Node>,
        baseline: i32,
        profile: Profile,
    ) -> Check<(Self, StyleDefaults<'a>, bool)> {
        let inherited_faces = match profile {
            Profile::DirectFontFaces | Profile::FormatWeight | Profile::WeightedTable => {
                InheritedFaces::LatinOnly
            }
            Profile::LockedWeightControl => InheritedFaces::LiteralAscii,
            Profile::SectionedDirectFontFaces => InheritedFaces::WithInactiveSlots,
            _ => InheritedFaces::Disallowed,
        };
        let mut catalog = Self {
            inherited_faces,
            allow_spacing: matches!(
                profile,
                Profile::SectionedTableFlow
                    | Profile::SectionedDirectFontFaces
                    | Profile::LockedWeightControl
            ),
            ..Self::default()
        };
        let baseline = StyleDefaults {
            size: baseline,
            font: InheritedFont::default(),
            spacing: ResolvedParagraphSpacing::default(),
        };
        let Some(root) = root else {
            return Ok((catalog, baseline, false));
        };
        if root.name != "w:styles" {
            return Err(format!("expected w:styles, found {}", root.name));
        }
        // Ignorable does not permit skipping unknown root children; those could
        // wrap another active style or another set of defaults.
        shape(root, &[IGNORABLE], true)?;
        let defaults = one(root, "w:docDefaults")?;
        for child in root.elements() {
            match child.name.as_str() {
                "w:docDefaults" | "w:latentStyles" => (),
                "w:style" => {
                    if let Some(id) = child.get("w:styleId") {
                        catalog
                            .by_id
                            .entry(id)
                            .and_modify(|old| *old = None)
                            .or_insert(Some(child));
                    }
                    if child.get("w:default").is_some() {
                        if paragraph_kind(child) {
                            catalog.default_candidates.push(child);
                        } else if child.get("w:type") == Some("table") {
                            catalog.default_table_candidates.push(child);
                        }
                    }
                }
                _ => return Err(format!("unsupported {} in w:styles", child.name)),
            }
        }
        let (overrides, suppresses_auto_hyphens) = defaults
            .map(|node| {
                document_default_properties(
                    node,
                    inherited_faces,
                    profile.allows_sections(),
                    catalog.allow_spacing,
                )
            })
            .transpose()?
            .unwrap_or_default();
        Ok((catalog, overrides.apply(baseline), suppresses_auto_hyphens))
    }

    fn default_paragraph(&mut self) -> Check<Option<&'a str>> {
        if let Some(id) = self.default_id {
            return Ok(id);
        }
        let mut id = None;
        for node in &self.default_candidates {
            if style_default(node)? {
                if id.is_some() {
                    return Err("duplicate default paragraph styles".into());
                }
                id = Some(required_id(node, "w:styleId")?);
            }
        }
        self.default_id = Some(id);
        Ok(id)
    }

    fn resolve(&mut self, id: &'a str, document: StyleDefaults<'a>) -> Check<StyleDefaults<'a>> {
        // Walk towards the base iteratively (no input-dependent call stack).
        // Even a base whose size or face is overridden must have supported markup.
        let mut pending = Vec::new();
        let mut visited = BTreeSet::new();
        let mut current = Some(id);
        let mut defaults = document;
        while let Some(id) = current {
            if let Some(&cached) = self.resolved.get(id) {
                defaults = cached;
                break;
            }
            if !visited.insert(id) {
                return Err(format!("cyclic paragraph style basedOn chain at {id:?}"));
            }
            let style = match self.by_id.get(id) {
                Some(Some(style)) => *style,
                Some(None) => return Err(format!("duplicate active style ID {id:?}")),
                None => return Err(format!("missing paragraph style {id:?}")),
            };
            let (base, own) = paragraph_style_data(style, self.inherited_faces, self.allow_spacing)
                .map_err(|message| format!("paragraph style {id:?}: {message}"))?;
            pending.push((id, own));
            current = base;
        }
        for (id, own) in pending.into_iter().rev() {
            defaults = own.apply(defaults);
            self.resolved.insert(id, defaults);
        }
        Ok(defaults)
    }
}

fn paragraph_kind(style: &Node) -> bool {
    // OOXML defaults an omitted style kind to paragraph.
    matches!(style.get("w:type"), None | Some("paragraph"))
}

fn style_default(style: &Node) -> Check<bool> {
    match style.get("w:default") {
        None | Some("0" | "false" | "off") => Ok(false),
        Some("1" | "true" | "on") => Ok(true),
        Some(_) if style.get("w:type") == Some("table") => {
            Err("invalid w:default on table style".into())
        }
        Some(_) => Err("invalid w:default on paragraph style".into()),
    }
}

fn paragraph_style_data(
    style: &Node,
    inherited_faces: InheritedFaces,
    allow_spacing: bool,
) -> Check<(Option<&str>, StyleOverrides<'_>)> {
    if !paragraph_kind(style) {
        return Err("expected a paragraph style".into());
    }
    shape(
        style,
        &["w:type", "w:styleId", "w:default", "w:customStyle"],
        true,
    )?;
    style_default(style)?;
    let base = one(style, "w:basedOn")?.map(reference).transpose()?;
    let run = inherited_run_properties(one(style, "w:rPr")?, inherited_faces)?;
    for child in style.elements() {
        match child.name.as_str() {
            "w:basedOn" | "w:rPr" => (),
            "w:pPr" => (),
            // UI metadata, revision-session ID, and link/next declarations do
            // not apply any formatting to an already selected paragraph.
            "w:name" | "w:aliases" | "w:next" | "w:link" | "w:autoRedefine" | "w:hidden"
            | "w:uiPriority" | "w:semiHidden" | "w:unhideWhenUsed" | "w:qFormat" | "w:locked"
            | "w:personal" | "w:personalCompose" | "w:personalReply" | "w:rsid" => {
                shape(child, &["w:val"], false)?
            }
            _ => return Err(format!("unsupported {} in w:style", child.name)),
        }
    }
    let (spacing, _) = inherited_paragraph_properties(one(style, "w:pPr")?, allow_spacing, false)?;
    Ok((base, StyleOverrides { run, spacing }))
}

fn document_default_properties(
    defaults: &Node,
    inherited_faces: InheritedFaces,
    allow_hyphenation_suppression: bool,
    allow_spacing: bool,
) -> Check<(StyleOverrides<'_>, bool)> {
    shape(defaults, &[], true)?;
    let run = one(defaults, "w:rPrDefault")?;
    let paragraph = one(defaults, "w:pPrDefault")?;
    for child in defaults.elements() {
        let name = match child.name.as_str() {
            "w:rPrDefault" => "w:rPr",
            "w:pPrDefault" => "w:pPr",
            _ => return Err(format!("unsupported {} in w:docDefaults", child.name)),
        };
        shape(child, &[], true)?;
        for property in child.elements() {
            if property.name != name {
                return Err(format!("unsupported {} in {}", property.name, child.name));
            }
        }
    }
    let (spacing, suppresses_auto_hyphens) = inherited_paragraph_properties(
        paragraph.map(|p| one(p, "w:pPr")).transpose()?.flatten(),
        allow_spacing,
        allow_hyphenation_suppression,
    )?;
    let run = inherited_run_properties(
        run.map(|r| one(r, "w:rPr")).transpose()?.flatten(),
        inherited_faces,
    )?;
    Ok((StyleOverrides { run, spacing }, suppresses_auto_hyphens))
}

fn inherited_paragraph_properties(
    props: Option<&Node>,
    allow_spacing: bool,
    allow_hyphenation_suppression: bool,
) -> Check<(ResolvedParagraphSpacing, bool)> {
    let Some(props) = props else {
        return Ok((ResolvedParagraphSpacing::default(), false));
    };
    shape(props, &[], allow_spacing || allow_hyphenation_suppression)?;
    super::unique_properties(props)?;
    let mut spacing = ResolvedParagraphSpacing::default();
    let mut suppresses_auto_hyphens = false;
    for prop in props.elements() {
        match prop.name.as_str() {
            "w:spacing" if allow_spacing => spacing = ResolvedParagraphSpacing::read(prop, false)?,
            "w:suppressAutoHyphens" if allow_hyphenation_suppression => {
                shape(prop, &["w:val"], false)?;
                if !prop.children.is_empty() {
                    return Err("unsupported content in w:suppressAutoHyphens".into());
                }
                if !matches!(prop.get("w:val"), Some("1" | "true" | "on")) {
                    return Err("w:suppressAutoHyphens requires an explicit true w:val".into());
                }
                suppresses_auto_hyphens = true;
            }
            _ => return Err(format!("unsupported {} in w:pPr", prop.name)),
        }
    }
    Ok((spacing, suppresses_auto_hyphens))
}

fn inherited_run_properties(
    props: Option<&Node>,
    inherited_faces: InheritedFaces,
) -> Check<RunOverrides<'_>> {
    let Some(props) = props else {
        return Ok(RunOverrides::default());
    };
    shape(props, &[], true)?;
    // The sectioned named-face caller separately verifies script routing
    // for each effective paragraph (body and all referenced margin stories).
    let named_section = matches!(inherited_faces, InheritedFaces::WithInactiveSlots);
    // The locked-control profile accepts only printable ASCII and rejects
    // script-forcing properties in ordinary and stored runs alike.
    let guarded_latin_metadata =
        named_section || matches!(inherited_faces, InheritedFaces::LiteralAscii);
    for child in props.elements() {
        match child.name.as_str() {
            "w:sz" => (),
            "w:szCs" | "w:lang" if guarded_latin_metadata => (),
            "w:rFonts" if !matches!(inherited_faces, InheritedFaces::Disallowed) => (),
            _ => return Err(format!("unsupported inherited run property {}", child.name)),
        }
    }
    let size = run_size(props)?;
    let language = one(props, "w:lang")?.map(latin_language).transpose()?;
    let mut font = match (one(props, "w:rFonts")?, inherited_faces) {
        (Some(fonts), InheritedFaces::WithInactiveSlots | InheritedFaces::LiteralAscii)
            if super::theme::uses_font_slots(fonts) =>
        {
            super::theme::verify_font_slots(fonts)?;
            InheritedFont {
                minor_theme_latin: true,
                ..InheritedFont::default()
            }
        }
        (Some(fonts), InheritedFaces::LatinOnly | InheritedFaces::LiteralAscii) => InheritedFont {
            latin: Some(direct_faces::declaration(fonts)?),
            ..InheritedFont::default()
        },
        (Some(fonts), InheritedFaces::WithInactiveSlots) => {
            let (latin, has_inactive_slots) = direct_faces::inherited_with_inactive_slots(fonts)?;
            InheritedFont {
                latin: Some(latin),
                has_inactive_slots,
                ..InheritedFont::default()
            }
        }
        _ => InheritedFont::default(),
    };
    font.has_complex_size = one(props, "w:szCs")?
        .map(half_point_size)
        .transpose()?
        .is_some();
    font.language = language;
    Ok(RunOverrides { size, font })
}

fn latin_language(node: &Node) -> Check<LatinLanguage> {
    shape(node, &["w:val", "w:eastAsia", "w:bidi"], false)?;
    if node.get("w:val") == Some("en-US")
        && node.get("w:eastAsia") == Some("en-US")
        && node.get("w:bidi") == Some("ar-SA")
    {
        Ok(LatinLanguage::EnUs)
    } else {
        Err("inherited w:lang requires exactly w:val=en-US, w:eastAsia=en-US, w:bidi=ar-SA".into())
    }
}

fn run_size(props: &Node) -> Check<Option<i32>> {
    one(props, "w:sz")?.map(half_point_size).transpose()
}

fn half_point_size(size: &Node) -> Check<i32> {
    shape(size, &["w:val"], false)?;
    size.get("w:val")
        .and_then(|value| value.parse::<i32>().ok())
        .filter(|&value| value > 0)
        .and_then(|value| value.checked_mul(32))
        .ok_or_else(|| {
            format!(
                "{} requires a positive half-point integer representable in 1/64 point",
                size.name
            )
        })
}

fn paragraph_style(paragraph: &Node) -> Check<Option<&str>> {
    match one(paragraph, "w:pPr")? {
        Some(props) => one(props, "w:pStyle")?.map(reference).transpose(),
        None => Ok(None),
    }
}

fn reference(node: &Node) -> Check<&str> {
    shape(node, &["w:val"], false)?;
    required_id(node, "w:val")
}

fn required_id<'a>(node: &'a Node, attr: &str) -> Check<&'a str> {
    node.get(attr)
        .filter(|id| !id.trim_matches(xml_space).is_empty())
        .ok_or_else(|| format!("{} requires a nonempty {attr}", node.name))
}

fn one<'a>(node: &'a Node, name: &str) -> Check<Option<&'a Node>> {
    let mut matching = node.elements().filter(|child| child.name == name);
    let first = matching.next();
    if matching.next().is_some() {
        return Err(format!("duplicate {name} in {}", node.name));
    }
    Ok(first)
}

fn xml_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

fn shape(node: &Node, allowed_attrs: &[&str], elements: bool) -> Check<()> {
    for (name, _) in &node.attrs {
        if name.declaration().is_none() && !allowed_attrs.contains(&name.as_str()) {
            return Err(format!("unsupported {} attribute {name}", node.name));
        }
    }
    for child in &node.children {
        match child {
            Content::Element(_) if elements => (),
            Content::Element(child) => {
                return Err(format!("unsupported {} in {}", child.name, node.name));
            }
            Content::Text(text) if text.chars().all(xml_space) => (),
            Content::Raw(raw) if raw.starts_with("<!--") => (),
            _ => return Err(format!("unsupported content in {}", node.name)),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::ResolvedParagraphSizes as ParagraphSizes;
    use super::*;
    use crate::xml::W;

    fn resolve_sizes(
        styles: Option<&Node>,
        body: &Node,
        baseline: i32,
    ) -> Result<Vec<ParagraphSizes>> {
        SizeResolver::new(styles, baseline, Profile::FontSizes)?.body(body)
    }

    fn parse(root: &str, contents: &str) -> Node {
        Node::parse(format!(r#"<w:{root} xmlns:w="{W}">{contents}</w:{root}>"#).as_bytes()).unwrap()
    }

    fn resolve(styles: &str, body: &str) -> Result<Vec<ParagraphSizes>> {
        resolve_sizes(Some(&parse("styles", styles)), &parse("body", body), 641)
    }

    fn expect_rejection(styles: &str, body: &str, message: &str) {
        let error = resolve(styles, body).unwrap_err();
        assert_eq!(error.rule(), Some(Rule::UnsupportedProfile));
        assert!(error.to_string().contains(message), "{error}");
    }

    #[test]
    fn cascade_and_run_cardinality() {
        let sizes = resolve(
            r#"
            <w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val="21"/></w:rPr></w:rPrDefault></w:docDefaults>
            <w:style w:type="paragraph" w:default="on" w:styleId="Normal">
                <w:name w:val="Normal"/><w:qFormat/><w:rPr><w:sz w:val="22"/></w:rPr>
            </w:style>
            <w:style w:type="paragraph" w:styleId="Base"><w:rPr><w:sz w:val="25"/></w:rPr></w:style>
            <w:style w:type="paragraph" w:styleId="Middle"><w:basedOn w:val="Base"/></w:style>
            <w:style w:styleId="Leaf"><w:basedOn w:val="Middle"/><w:rPr><w:sz w:val="26"/></w:rPr></w:style>
            <w:style w:type="paragraph" w:styleId="Unrelated"/>
            "#,
            r#"
            <w:p/>
            <w:tbl><w:p><w:pPr><w:pStyle w:val="ignored"/></w:pPr></w:p></w:tbl>
            <w:p><w:pPr><w:pStyle w:val="Leaf"/><w:jc w:val="center"/></w:pPr>
                <w:r><w:t>a</w:t><w:t>b</w:t></w:r>
                <w:r><w:rPr><w:sz w:val="+33"/></w:rPr><w:br/></w:r>
                <w:r><w:rPr><w:sz w:val="40"/></w:rPr></w:r>
                <w:r/>
            </w:p>
            <w:p><w:pPr><w:pStyle w:val="Middle"/></w:pPr><w:r/></w:p>
            <w:p><w:pPr><w:pStyle w:val="Unrelated"/></w:pPr><w:r/></w:p>
            "#,
        )
        .unwrap();
        assert_eq!(
            sizes,
            [
                ParagraphSizes {
                    default_size: 704,
                    run_sizes: vec![],
                    language: None,
                },
                ParagraphSizes {
                    default_size: 832,
                    run_sizes: vec![832, 1056, 1280, 832],
                    language: None,
                },
                ParagraphSizes {
                    default_size: 800,
                    run_sizes: vec![800],
                    language: None,
                },
                ParagraphSizes {
                    default_size: 672,
                    run_sizes: vec![672],
                    language: None,
                },
            ]
        );
    }

    #[test]
    fn absent_styles_use_baseline_but_cannot_supply_a_reference() {
        let body = parse("body", "<w:p><w:r/></w:p>");
        let sizes = resolve_sizes(None, &body, 641).unwrap();
        assert_eq!(sizes[0].default_size, 641);
        assert_eq!(sizes[0].run_sizes, [641]);
        assert!(resolve_sizes(None, &body, 0).is_err());
        let body = parse(
            "body",
            r#"<w:p><w:pPr><w:pStyle w:val="Normal"/></w:pPr></w:p>"#,
        );
        assert!(
            resolve_sizes(None, &body, 641)
                .unwrap_err()
                .to_string()
                .contains("missing paragraph style")
        );
    }

    #[test]
    fn padded_sizes_are_rejected_consistently_in_both_sources() {
        expect_rejection(
            "",
            r#"<w:p><w:r><w:rPr><w:sz w:val=" +33 "/></w:rPr><w:t>A</w:t></w:r></w:p>"#,
            "positive half-point",
        );
        expect_rejection(
            r#"<w:style w:type="paragraph" w:default="on" w:styleId="Normal"><w:rPr><w:sz w:val=" +33 "/></w:rPr></w:style>"#,
            r#"<w:p><w:r><w:t>A</w:t></w:r></w:p>"#,
            "positive half-point",
        );
    }

    #[test]
    fn only_selected_styles_participate() {
        let styles = r#"
            <w:style w:type="paragraph" w:default="true" w:styleId="Ambiguous"><w:pPr><w:spacing/></w:pPr></w:style>
            <w:style w:type="paragraph" w:default="1" w:styleId="Duplicate"/>
            <w:style w:type="character" w:default="1" w:styleId="Duplicate"/>
            <w:style w:type="paragraph" w:styleId="Selected"><w:link w:val="MissingChar"/></w:style>
        "#;
        let body = r#"<w:p><w:pPr><w:pStyle w:val="Selected"/></w:pPr></w:p>"#;
        assert_eq!(resolve(styles, body).unwrap()[0].default_size, 641);
        expect_rejection(styles, "<w:p/>", "duplicate default paragraph styles");
        expect_rejection(
            styles,
            r#"<w:p><w:pPr><w:pStyle w:val="Duplicate"/></w:pPr></w:p>"#,
            "duplicate active style ID",
        );
    }

    #[test]
    fn active_chain_is_validated_even_when_overridden() {
        let body = r#"<w:p><w:pPr><w:pStyle w:val="Leaf"/></w:pPr></w:p>"#;
        let leaf = r#"<w:style w:type="paragraph" w:styleId="Leaf">
            <w:basedOn w:val="Base"/><w:rPr><w:sz w:val="22"/></w:rPr></w:style>"#;
        for (base, message) in [
            ("", "missing paragraph style"),
            (
                r#"<w:style w:type="character" w:styleId="Base"/>"#,
                "expected a paragraph style",
            ),
            (
                r#"<w:style w:styleId="Base"><w:basedOn w:val="Leaf"/></w:style>"#,
                "cyclic",
            ),
            (
                r#"<w:style w:styleId="Base"><w:basedOn w:val="Base"/></w:style>"#,
                "cyclic",
            ),
            (
                r#"<w:style w:styleId="Base"><w:basedOn/><w:basedOn/></w:style>"#,
                "duplicate w:basedOn",
            ),
            (
                r#"<w:style w:styleId="Base"><w:pPr><w:numPr/></w:pPr></w:style>"#,
                "unsupported w:numPr",
            ),
            (
                r#"<w:style w:styleId="Base"><w:rPr><w:vanish/></w:rPr></w:style>"#,
                "unsupported inherited run property w:vanish",
            ),
            (
                r#"<w:style w:styleId="Base"><w:rPr><w:sz w:val="0"/></w:rPr></w:style>"#,
                "positive half-point",
            ),
        ] {
            expect_rejection(&format!("{leaf}{base}"), body, message);
        }
    }

    #[test]
    fn unmodeled_document_defaults_are_rejected_not_approximated() {
        for (defaults, message) in [
            (
                "<w:docDefaults/><w:docDefaults/>",
                "duplicate w:docDefaults",
            ),
            (
                "<w:docDefaults><w:rPrDefault/><w:rPrDefault/></w:docDefaults>",
                "duplicate w:rPrDefault",
            ),
            (
                "<w:docDefaults><w:rPrDefault><w:rPr/><w:rPr/></w:rPrDefault></w:docDefaults>",
                "duplicate w:rPr",
            ),
            (
                r#"<w:docDefaults><w:pPrDefault><w:pPr><w:spacing w:after="200" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults>"#,
                "unsupported w:spacing",
            ),
        ] {
            expect_rejection(defaults, "<w:p/>", message);
        }
        for (markup, property) in [
            (
                r#"<w:rFonts w:asciiTheme="minorHAnsi" w:eastAsiaTheme="minorEastAsia" w:hAnsiTheme="minorHAnsi" w:cstheme="minorBidi"/>"#,
                "w:rFonts",
            ),
            (r#"<w:szCs w:val="22"/>"#, "w:szCs"),
            (
                r#"<w:lang w:val="en-US" w:eastAsia="en-US" w:bidi="ar-SA"/>"#,
                "w:lang",
            ),
        ] {
            let defaults = format!(
                "<w:docDefaults><w:rPrDefault><w:rPr>{markup}</w:rPr></w:rPrDefault></w:docDefaults>"
            );
            expect_rejection(
                &defaults,
                "<w:p/>",
                &format!("unsupported inherited run property {property}"),
            );
        }
    }

    #[test]
    fn malformed_or_marked_size_and_style_selectors_are_rejected() {
        for (markup, message) in [
            ("<w:sz/>", "positive half-point"),
            (r#"<w:sz w:val="-1"/>"#, "positive half-point"),
            (r#"<w:sz w:val="10pt"/>"#, "positive half-point"),
            (r#"<w:sz w:val="67108864"/>"#, "positive half-point"),
            (r#"<w:sz w:val="22"/><w:sz w:val="22"/>"#, "duplicate w:sz"),
            (
                r#"<w:sz w:val="22" w:other="0"/>"#,
                "unsupported w:sz attribute",
            ),
            (
                r#"<w:sz w:val="22"><w:other/></w:sz>"#,
                "unsupported w:other",
            ),
        ] {
            expect_rejection(
                "",
                &format!("<w:p><w:r><w:rPr>{markup}</w:rPr></w:r></w:p>"),
                message,
            );
        }
        expect_rejection(
            "",
            r#"<w:p><w:pPr><w:pStyle w:val="A"/><w:pStyle w:val="B"/></w:pPr></w:p>"#,
            "duplicate w:pStyle",
        );
        expect_rejection(
            "",
            r#"<w:p><w:pPr><w:pStyle w:val="A" w:other="0"/></w:pPr></w:p>"#,
            "unsupported w:pStyle attribute",
        );
    }
}
