//! The direct labeled rectangle/ellipse form of a locked canvas.

use crate::xml::Content;

use super::{Check, Children, Node, ellipse, exact, layout_extent, leaf, metadata, shape};

const INVALID_COLOR: &str = "labeled shape requires six-digit RGB paint";

#[derive(Debug)]
pub struct LabeledShapePaint {
    pub geometry: &'static str,
    pub fill: [u8; 3],
    pub outline: Option<ShapeOutlinePaint>,
    pub text: String,
    pub font_size: i32,
    pub text_rgb: [u8; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ShapeOutlinePaint {
    pub width: i32,
    pub rgb: [u8; 3],
}

#[derive(Debug)]
pub struct ResolvedLabeledShape {
    pub body_index: usize,
    pub width: i32,
    pub height: i32,
    pub paint: LabeledShapePaint,
}

fn rgb(value: u32) -> [u8; 3] {
    let [_, r, g, b] = value.to_be_bytes();
    [r, g, b]
}

pub(super) fn measure(node: &Node, outer: (i64, i64)) -> Check<LabeledShapePaint> {
    shape(node, "a:sp", &[], Children::Elements)?;
    let [nonvisual, props, text] = exact(node)?;
    shape(nonvisual, "a:nvSpPr", &[], Children::Elements)?;
    let [properties, kind] = exact(nonvisual)?;
    metadata(properties, "a:cNvPr")?;
    leaf(kind, "a:cNvSpPr", &[])?;
    shape(props, "a:spPr", &[], Children::Elements)?;
    let mut children = props.elements();
    let xfrm = children.next().ok_or("missing labeled shape transform")?;
    ellipse::transform(xfrm, outer, false)?;
    let geometry = children.next().ok_or("missing labeled shape geometry")?;
    shape(geometry, "a:prstGeom", &["prst"], Children::Elements)?;
    let kind = match geometry.get("prst") {
        Some("rect") => "rect",
        Some("ellipse") => "ellipse",
        _ => return Err("expected a labeled rectangle or ellipse".into()),
    };
    let [adjustments] = exact(geometry)?;
    leaf(adjustments, "a:avLst", &[])?;
    let fill = rgb(ellipse::solid_rgb(
        children.next().ok_or("missing labeled shape fill")?,
        INVALID_COLOR,
    )?);
    let outline = children.next().map(outline).transpose()?;
    if children.next().is_some() {
        return Err("unsupported extra labeled shape properties".into());
    }
    shape(text, "a:txSp", &[], Children::Elements)?;
    let [body, use_rect] = exact(text)?;
    leaf(use_rect, "a:useSpRect", &[])?;
    shape(body, "a:txBody", &[], Children::Elements)?;
    let [props, paragraph] = exact(body)?;
    leaf(props, "a:bodyPr", &["anchor"])?;
    if props.get("anchor") != Some("ctr") {
        return Err("labeled shape requires vertical centering".into());
    }
    let TextBoxLine {
        text,
        font_size,
        rgb: text_rgb,
    } = measure_line(paragraph, "ctr")?;
    Ok(LabeledShapePaint {
        geometry: kind,
        fill,
        outline,
        text,
        font_size,
        text_rgb,
    })
}

#[derive(Debug)]
pub struct TextBoxLine {
    pub text: String,
    pub font_size: i32,
    pub rgb: [u8; 3],
}

#[derive(Debug)]
pub struct ResolvedTextBox {
    pub body_index: usize,
    pub width: i32,
    pub height: i32,
    pub lines: Vec<TextBoxLine>,
    pub position: Option<[i32; 2]>,
}

pub(super) fn measure_box(node: &Node, outer: (i64, i64)) -> Check<Vec<TextBoxLine>> {
    shape(node, "a:txSp", &[], Children::Elements)?;
    let [body, transform] = exact(node)?;
    ellipse::transform(transform, outer, false)?;
    shape(body, "a:txBody", &[], Children::Elements)?;
    let mut children = body.elements();
    let props = children.next().ok_or("missing text box body properties")?;
    leaf(props, "a:bodyPr", &["anchor"])?;
    if props.get("anchor") != Some("ctr") {
        return Err("text box requires vertical centering".into());
    }
    let mut lines = Vec::new();
    for paragraph in children {
        if lines.len() == 4 {
            return Err("text box allows at most four paragraphs".into());
        }
        lines.push(measure_line(paragraph, "l")?);
    }
    if lines.is_empty() {
        return Err("text box requires at least one paragraph".into());
    }
    Ok(lines)
}

fn measure_line(paragraph: &Node, expected_alignment: &str) -> Check<TextBoxLine> {
    shape(paragraph, "a:p", &[], Children::Elements)?;
    let [alignment, run, end] = exact(paragraph)?;
    leaf(alignment, "a:pPr", &["algn"])?;
    if alignment.get("algn") != Some(expected_alignment) {
        return Err("unsupported drawing label paragraph alignment".into());
    }
    shape(run, "a:r", &[], Children::Elements)?;
    let [style, text] = exact(run)?;
    let (size, color) = run_style(style, "a:rPr")?;
    if run_style(end, "a:endParaRPr")? != (size, color) {
        return Err("labeled shape run and end paragraph styles differ".into());
    }
    shape(text, "a:t", &[], Children::Text)?;
    let text: String = text
        .children
        .iter()
        .filter_map(|c| match c {
            Content::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    if !(1..=64).contains(&text.len())
        || text.trim() != text
        || !text
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || b" .,:-!?".contains(&ch))
    {
        return Err("labeled shape requires one short ordinary ASCII line".into());
    }
    Ok(TextBoxLine {
        text,
        font_size: (size * 64 + 50) / 100,
        rgb: color,
    })
}

fn outline(node: &Node) -> Check<ShapeOutlinePaint> {
    shape(node, "a:ln", &["w"], Children::Elements)?;
    let [fill] = exact(node)?;
    let emu = node
        .get("w")
        .and_then(|w| w.parse().ok())
        .filter(|w| (1..=50800).contains(w))
        .ok_or("labeled outline must be between zero and four points")?;
    Ok(ShapeOutlinePaint {
        width: layout_extent(emu, "shape outline")?,
        rgb: rgb(ellipse::solid_rgb(fill, INVALID_COLOR)?),
    })
}

fn run_style(node: &Node, tag: &str) -> Check<(i32, [u8; 3])> {
    shape(node, tag, &["sz", "b", "i"], Children::Elements)?;
    if ["b", "i"]
        .iter()
        .any(|key| !matches!(node.get(key), None | Some("0" | "false")))
    {
        return Err("labeled shape requires regular upright text".into());
    }
    let size = node
        .get("sz")
        .and_then(|s| s.parse().ok())
        .filter(|s| (600..=3600).contains(s))
        .ok_or("labeled shape font size must be from 6 to 36 pt")?;
    let [fill] = exact(node)?;
    Ok((size, rgb(ellipse::solid_rgb(fill, INVALID_COLOR)?)))
}
