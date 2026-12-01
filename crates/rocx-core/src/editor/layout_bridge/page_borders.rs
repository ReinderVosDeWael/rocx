//! Read paintable direct page borders without the editor view's single-line restriction.

use super::{Children, attrs, content, direct_section_properties};
use crate::{
    BorderLine, Diagnostic, PageBorder, PageBorderDisplay, PageBorderOffset, PageBorderZOrder,
    PageBorders, Result, Rule, editor::resource_fields::unsigned_decimal, xml::Node,
};

pub(super) fn resolve(body: &Node) -> Result<Vec<Option<PageBorders>>> {
    let mut sections = direct_section_properties(body)
        .enumerate()
        .map(|(index, props)| {
            props
                .child("w:pgBorders")
                .map(parse)
                .transpose()
                .map_err(|error| {
                    Diagnostic::new(Rule::UnsupportedProfile, error)
                        .at(format!("section {index}"))
                        .into()
                })
        })
        .collect::<Result<Vec<_>>>()?;
    if body.child("w:sectPr").is_none() {
        sections.push(None);
    }
    Ok(sections)
}

pub(super) fn parse(group: &Node) -> std::result::Result<PageBorders, String> {
    attrs(group, &["w:offsetFrom", "w:display", "w:zOrder"])?;
    content(group, Children::Elements)?;
    let offset_from = match group.get("w:offsetFrom") {
        None | Some("text") => PageBorderOffset::Text,
        Some("page") => PageBorderOffset::Page,
        _ => return Err("unsupported w:pgBorders w:offsetFrom".into()),
    };
    let display = match group.get("w:display") {
        None | Some("allPages") => PageBorderDisplay::AllPages,
        Some("firstPage") => PageBorderDisplay::FirstPage,
        Some("notFirstPage") => PageBorderDisplay::NotFirstPage,
        _ => return Err("unsupported w:pgBorders w:display".into()),
    };
    let z_order = match group.get("w:zOrder") {
        None | Some("front") => PageBorderZOrder::Front,
        Some("back") => PageBorderZOrder::Back,
        _ => return Err("unsupported w:pgBorders w:zOrder".into()),
    };
    let mut borders = PageBorders {
        offset_from: Some(offset_from),
        display: Some(display),
        z_order: Some(z_order),
        ..Default::default()
    };
    for edge in group.elements() {
        let slot = match edge.name.as_str() {
            "w:top" => &mut borders.top,
            "w:left" => &mut borders.left,
            "w:bottom" => &mut borders.bottom,
            "w:right" => &mut borders.right,
            name => return Err(format!("unsupported {name} in w:pgBorders")),
        };
        if slot.is_some() {
            return Err(format!("duplicate {} in w:pgBorders", edge.name));
        }
        *slot = Some(parse_edge(edge)?);
    }
    Ok(borders)
}

fn parse_edge(edge: &Node) -> std::result::Result<PageBorder, String> {
    attrs(edge, &["w:val", "w:sz", "w:space", "w:color"])?;
    content(edge, Children::Empty)?;
    let style = match edge.get("w:val") {
        Some("single") => BorderLine::Single,
        Some("dashed") => BorderLine::Dashed,
        _ => {
            return Err(format!(
                "w:pgBorders {} requires single or dashed",
                edge.name
            ));
        }
    };
    let number = |attr, range: std::ops::RangeInclusive<u32>| {
        edge.get(attr)
            .and_then(unsigned_decimal)
            .filter(|value| range.contains(value))
            .ok_or_else(|| {
                format!(
                    "w:pgBorders {} requires explicit {attr} in {range:?}",
                    edge.name
                )
            })
    };
    let size = number("w:sz", 2..=96)?;
    let space = number("w:space", 0..=31)?;
    let color = edge
        .get("w:color")
        .filter(|value| value.len() == 6 && value.bytes().all(|b| b.is_ascii_hexdigit()))
        .and_then(|s| u32::from_str_radix(s, 16).ok())
        .map(|rgb| {
            let [_, r, g, b] = rgb.to_be_bytes();
            [r, g, b]
        })
        .ok_or_else(|| format!("w:pgBorders {} requires explicit six-digit RGB", edge.name))?;
    Ok(PageBorder {
        style,
        size: Some(size),
        space: Some(space),
        color: Some(color),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::layout_bridge::{Profile, section};

    #[test]
    fn only_sectioned_paint_profile_opens_direct_borders() {
        let props = |group, children| {
            Node::parse(
                format!("<w:sectPr xmlns:w='{}'><w:pgBorders {group}>{children}</w:pgBorders></w:sectPr>", crate::xml::W)
                    .as_bytes(),
            )
            .unwrap()
        };
        let valid = "<w:top w:val='dashed' w:sz='8' w:space='4' w:color='AbCdEf'/>";
        for (group, children) in [
            ("w:display='allPages'", valid),
            (
                "w:offsetFrom='page' w:display='firstPage' w:zOrder='back'",
                valid,
            ),
            (
                "w:offsetFrom='text' w:display='notFirstPage' w:zOrder='front'",
                valid,
            ),
            ("w:offsetFrom='page'", ""), // no visible edges
        ] {
            let props = props(group, children);
            assert!(section(&props, Profile::SectionedTableFlow).is_ok());
            assert!(section(&props, Profile::SectionedFontSizes).is_err());
            assert!(section(&props, Profile::Direct).is_err());
        }
        for (group, children) in [
            ("w:offsetFrom='paper'", valid),
            ("w:display='evenPages'", valid),
            ("w:zOrder='below'", valid),
            ("w:foo='no'", valid),
            ("", "<w:start w:val='single'/>"),
            (
                "",
                "<w:top w:val='single' w:sz='8' w:space='4' w:color='auto'/>",
            ),
            (
                "",
                "<w:top w:val='single' w:sz='8' w:space='4' w:color='000000' w:shadow='1'/>",
            ),
            (
                "",
                "<w:left w:val='single' w:sz='8' w:space='4' w:color='000000' w:themeColor='accent1'/>",
            ),
            (
                "",
                "<w:top w:val='single' w:sz='8' w:space='32' w:color='000000'/>",
            ),
            (
                "",
                "<w:top w:val='single' w:sz='1' w:space='4' w:color='000000'/>",
            ),
            ("", "<w:top w:val='single' w:space='4' w:color='000000'/>"),
            (
                "",
                "<w:top w:val='single' w:sz='8' w:space='4' w:color='000000'><w:top/></w:top>",
            ),
            ("", &format!("{valid}{valid}")),
        ] {
            assert!(
                section(&props(group, children), Profile::SectionedTableFlow).is_err(),
                "{group}: {children}"
            );
        }
    }
}
