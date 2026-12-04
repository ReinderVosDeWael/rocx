use rocx::editor::layout_bridge::{ResolvedLabeledShape, ShapeOutlinePaint};
use rustybuzz::ttf_parser::Face;
use serde::Serialize;

use crate::{
    ObjectLabel, column_charts,
    inline_images::{DrawingPaint, ImageInput},
};

/// Page-local box with a centered, shape-local label in 1/64 pt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LabeledShapePlacement {
    pub body_index: usize,
    pub geometry: &'static str,
    pub x: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub fill: [u8; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline: Option<ShapeOutlinePaint>,
    pub label: ObjectLabel,
    pub text_rgb: [u8; 3],
}

pub(crate) fn prepare(shape: ResolvedLabeledShape, font: &[u8]) -> Result<ImageInput, String> {
    let ResolvedLabeledShape {
        body_index,
        width,
        height,
        paint,
    } = shape;
    if !(1..=1024 * 64).contains(&width) || !(1..=1024 * 64).contains(&height) {
        return Err("labeled shape extent is outside the 1024 pt per-axis limit".into());
    }
    let face = Face::parse(font, 0).map_err(|_| "invalid shape label face")?;
    if face.is_variable() || face.tables().glyf.is_none() {
        return Err("labeled shapes require a static TrueType face".into());
    }
    let label = column_charts::measure(&face, font, paint.text, paint.font_size)?;
    let stroke = paint.outline.map_or(0, |outline| outline.width);
    let available = |extent: i32| {
        let interior = extent - 2 * stroke;
        if paint.geometry == "ellipse" {
            // Conservatively inscribe a centered rectangle in the inner oval.
            interior * 7 / 10 - 4 * 64
        } else {
            interior - 4 * 64
        }
    };
    if label.width() > available(width) || label.height() > available(height) {
        return Err("labeled shape text does not fit inside its shape".into());
    }
    let left = (width - label.width()) / 2;
    let top = (height - label.height()) / 2;
    Ok(ImageInput {
        body_index,
        width,
        height,
        paint: DrawingPaint::LabeledShape(LabeledShapePlacement {
            body_index,
            geometry: paint.geometry,
            x: 0,
            top: 0,
            width,
            height,
            fill: paint.fill,
            outline: paint.outline,
            label: label.place(left, top),
            text_rgb: paint.text_rgb,
        }),
    })
}
