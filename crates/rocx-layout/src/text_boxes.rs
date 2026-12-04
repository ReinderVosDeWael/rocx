use rocx::editor::layout_bridge::ResolvedTextBox;
use rustybuzz::ttf_parser::Face;
use serde::Serialize;

use crate::{
    ObjectLabel, column_charts,
    inline_images::{DrawingPaint, ImageInput},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TextBoxLabel {
    pub label: ObjectLabel,
    pub rgb: [u8; 3],
}

/// A read-only DrawingML text box in 1/64 pt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TextBoxPlacement {
    pub body_index: usize,
    pub x: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub floating: bool,
    pub lines: Vec<TextBoxLabel>,
}

pub(crate) fn prepare(input: ResolvedTextBox, font: &[u8]) -> Result<ImageInput, String> {
    let ResolvedTextBox {
        body_index,
        width,
        height,
        lines,
        position,
    } = input;
    if !(1..=1024 * 64).contains(&width) || !(1..=1024 * 64).contains(&height) {
        return Err("text box extent is outside the 1024 pt per-axis limit".into());
    }
    let face = Face::parse(font, 0).map_err(|_| "invalid text box face")?;
    if face.is_variable() || face.tables().glyf.is_none() {
        return Err("text boxes require a static TrueType face".into());
    }
    // DrawingML's default left/right and top/bottom insets, in 1/64 pt.
    const X_INSET: i32 = 461;
    const Y_INSET: i32 = 230;
    let units = i32::from(face.units_per_em());
    let mut stack = 0;
    let mut measured = Vec::with_capacity(lines.len());
    for line in lines {
        let scale_up = |v: i32| -(-v * line.font_size).div_euclid(units);
        let label = column_charts::measure(&face, font, line.text, line.font_size)?;
        if label.width() > width - 2 * X_INSET {
            return Err("text box paragraph does not fit its width".into());
        }
        let above = scale_up(i32::from(face.ascender()))
            .max(label.above_baseline())
            .max(0);
        let below = scale_up(-i32::from(face.descender()))
            .max(label.below_baseline())
            .max(0);
        let ink_top = stack + above - label.above_baseline();
        stack += above + below;
        measured.push((label, ink_top, line.rgb));
    }
    if stack > height - 2 * Y_INSET {
        return Err("text box paragraphs do not fit its height".into());
    }
    let top = (height - stack) / 2;
    let lines = measured
        .into_iter()
        .map(|(label, ink_top, rgb)| TextBoxLabel {
            label: label.place(X_INSET, top + ink_top),
            rgb,
        })
        .collect();
    let [x, top] = position.unwrap_or([0, 0]);
    Ok(ImageInput {
        body_index,
        width,
        height,
        paint: DrawingPaint::TextBox(TextBoxPlacement {
            body_index,
            x,
            top,
            width,
            height,
            floating: position.is_some(),
            lines,
        }),
    })
}
