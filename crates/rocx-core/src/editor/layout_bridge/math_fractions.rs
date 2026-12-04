//! An atomic, unformatted two-operand Office Math fraction.

use super::{Children, ImportedDocument, Node, PARAGRAPH_IDS, attrs, content};
use crate::{
    Diagnostic, Result, Rule,
    editor::{BodyBlock, ImportedInlineNode, objects, resource_fields::Part},
};

/// Source identity and text operands, not a string inserted in the body flow.
#[derive(Debug)]
pub struct ResolvedBodyFraction {
    pub body_index: usize,
    pub numerator: String,
    pub denominator: String,
    pub default_size: i32,
}

const MATH: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";
const VALUE: &str = "{http://schemas.openxmlformats.org/officeDocument/2006/math}val";

pub(super) fn verify_settings(doc: &ImportedDocument) -> Result<()> {
    let Some((path, root)) = Part::Settings.load(&doc.package, &doc.main)? else {
        return Ok(());
    };
    let check = || -> super::Check {
        let mut settings = root
            .elements()
            .filter(|node| node.name.namespace() == Some(MATH) && node.name.local() == "mathPr");
        let Some(props) = settings.next() else {
            return Ok(());
        };
        if settings.next().is_some() {
            return Err("duplicate Office Math properties".into());
        }
        attrs(props, &[])?;
        content(props, Children::Elements)?;
        super::unique_properties(props)?;
        for prop in props.elements() {
            if prop.name.namespace() != Some(MATH) {
                return Err("unsupported Office Math property".into());
            }
            match prop.name.local() {
                // No operators, display equations or line breaking occur in this profile.
                // mathFont is overridden by the explicitly supplied session face.
                "mathFont" | "brkBin" | "brkBinSub" | "dispDef" | "lMargin" | "rMargin"
                | "defJc" | "wrapIndent" | "wrapRight" | "intLim" | "naryLim" => {}
                "smallFrac" if matches!(prop.get(VALUE), Some("0" | "false" | "off")) => {}
                _ => return Err(format!("unsupported Office Math property {}", prop.name)),
            }
            attrs(prop, &[VALUE])?;
            content(prop, Children::Empty)?;
        }
        Ok(())
    };
    check().map_err(|e| Diagnostic::new(Rule::UnsupportedProfile, e).at(path).into())
}

pub(super) fn has_direct_math(paragraph: &Node) -> bool {
    paragraph
        .elements()
        .any(|node| node.name.namespace() == Some(MATH))
}

pub(super) fn operands(paragraph: &Node) -> std::result::Result<(String, String), String> {
    attrs(paragraph, PARAGRAPH_IDS)?;
    content(paragraph, Children::Elements)?;
    let mut items = paragraph.elements().peekable();
    if items.peek().is_some_and(|node| node.name == "w:pPr") {
        let props = items.next().unwrap();
        attrs(props, &[])?;
        content(props, Children::Empty)?;
    }
    let (Some(math), None) = (items.next(), items.next()) else {
        return Err("fraction requires a standalone Office Math paragraph".into());
    };
    let (numerator, denominator) =
        objects::fraction(math).ok_or("expected an unformatted stacked Office Math fraction")?;
    if [&numerator, &denominator]
        .into_iter()
        .any(|text| text.is_empty() || text.len() > 16 || !text.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err("stacked fraction operands require 1 to 16 ASCII digits".into());
    }
    Ok((numerator, denominator))
}

pub(super) fn resolve(
    doc: &ImportedDocument,
    paragraph: &Node,
    body_index: usize,
    default_size: i32,
) -> Result<ResolvedBodyFraction> {
    let error = |message| {
        Diagnostic::new(Rule::UnsupportedProfile, message).at(format!("body block {body_index}"))
    };
    let (numerator, denominator) = operands(paragraph).map_err(error)?;
    let mismatch = || error("raw and typed Office Math projections differ".into());
    let Some(BodyBlock::Paragraph(typed)) = doc.body().get(body_index) else {
        return Err(mismatch().into());
    };
    if !typed.text.is_empty()
        || !typed.layout.is_empty()
        || typed.mark_revision.is_some()
        || !typed.flags.is_empty()
        || !matches!(
            typed.inline_structure.as_slice(),
            [ImportedInlineNode::Fraction { numerator: top, denominator: bottom, .. }]
                if top == &numerator && bottom == &denominator
        )
    {
        return Err(mismatch().into());
    }
    Ok(ResolvedBodyFraction {
        body_index,
        numerator,
        denominator,
        default_size,
    })
}
