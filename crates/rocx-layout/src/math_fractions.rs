//! Guarded numerical fractions, using the caller's static OpenType MATH face.

use rocx::editor::layout_bridge::ResolvedBodyFraction;
use rustybuzz::ttf_parser::{Face, GlyphId};
use serde::Serialize;

use crate::{
    Glyph, Widths,
    inline_images::{DrawingPaint, ImageInput},
    text,
};

/// One read-only operand. Coordinates are relative to the fraction box;
/// glyph clusters are relative to this operand, never the body.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FractionOperand {
    pub text: String,
    pub x: i32,
    pub baseline: i32,
    pub glyphs: Vec<Glyph>,
}

/// Atomic fraction paint in 1/64 point. No body caret or hit is produced.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FractionPlacement {
    pub body_index: usize,
    pub x: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub numerator: FractionOperand,
    pub denominator: FractionOperand,
    /// Relative rule top; the rule spans the full box width.
    pub rule_top: i32,
    pub rule_thickness: i32,
}

pub(crate) struct FractionInk {
    pub(crate) numerator: FractionOperand,
    pub(crate) denominator: FractionOperand,
    pub(crate) rule_top: i32,
    pub(crate) rule_thickness: i32,
}

struct ShapedOperand {
    text: String,
    glyphs: Vec<Glyph>,
    left: i32,
    right: i32,
    top: i32,
    bottom: i32,
}

impl ShapedOperand {
    fn place(self, width: i32, baseline: i32) -> FractionOperand {
        FractionOperand {
            text: self.text,
            x: (width - (self.right - self.left)) / 2 - self.left,
            baseline,
            glyphs: self.glyphs,
        }
    }
}

fn shape_operand(
    face: &Face<'_>,
    font: &[u8],
    text: String,
    size: i32,
) -> Result<ShapedOperand, String> {
    let shaped = text::shape_sized(&text, font, size, &[])?;
    let [line]: [_; 1] = text::wrap_widths(
        &shaped,
        Widths {
            first: 262_144,
            rest: 262_144,
        },
    )?
    .try_into()
    .map_err(|_| "fraction operand did not produce one line")?;
    if line.glyphs.is_empty() || line.width <= 0 {
        return Err("fraction operand has no visible digits".into());
    }
    let units = i32::from(face.units_per_em());
    let floor = |v: i16| (i32::from(v) * size).div_euclid(units);
    let ceil = |v: i16| -(-i32::from(v) * size).div_euclid(units);
    let (mut left, mut right, mut top, mut bottom) = (0, line.width, i32::MAX, i32::MIN);
    for glyph in &line.glyphs {
        let id = u16::try_from(glyph.id)
            .ok()
            .filter(|&id| id != 0)
            .ok_or("fraction digit has no glyph in the math face")?;
        let bounds = face
            .glyph_bounding_box(GlyphId(id))
            .ok_or("fraction digit has no ink bounds")?;
        left = left.min(glyph.x + floor(bounds.x_min));
        right = right.max(glyph.x + ceil(bounds.x_max));
        top = top.min(glyph.y - ceil(bounds.y_max));
        bottom = bottom.max(glyph.y - floor(bounds.y_min));
    }
    Ok(ShapedOperand {
        text,
        glyphs: line.glyphs,
        left,
        right,
        top,
        bottom,
    })
}

pub(crate) fn prepare(source: ResolvedBodyFraction, font: &[u8]) -> Result<ImageInput, String> {
    let size = source.default_size;
    if !(64..=8192).contains(&size) {
        return Err("fraction requires a base size from 1 to 128 pt".into());
    }
    let face = Face::parse(font, 0).map_err(|_| "invalid fraction font")?;
    if face.is_variable() || face.tables().glyf.is_none() {
        return Err("fraction requires a static TrueType MATH face".into());
    }
    let math = face
        .tables()
        .math
        .and_then(|table| table.constants)
        .ok_or("fraction requires an OpenType MATH table")?;
    let scripts = i32::from(math.script_percent_scale_down());
    if !(1..=100).contains(&scripts) {
        return Err("invalid fraction script scale".into());
    }
    let operand_size = (size * scripts + 50) / 100;
    let units = i32::from(face.units_per_em());
    let scale = |v: i16| {
        let value = i32::from(v) * size;
        (value + value.signum() * (units / 2)) / units
    };
    let axis = scale(math.axis_height().value);
    let thickness = scale(math.fraction_rule_thickness().value);
    let num_gap = scale(math.fraction_numerator_gap_min().value);
    let den_gap = scale(math.fraction_denominator_gap_min().value);
    let up = scale(math.fraction_numerator_shift_up().value);
    let down = scale(math.fraction_denominator_shift_down().value);
    if thickness <= 0 || [num_gap, den_gap, up, down].into_iter().any(|v| v < 0) {
        return Err("invalid MATH fraction constants".into());
    }
    let num = shape_operand(&face, font, source.numerator, operand_size)?;
    let den = shape_operand(&face, font, source.denominator, operand_size)?;
    let width = (num.right - num.left).max(den.right - den.left);
    let rule_top = -axis - thickness / 2;
    let rule_bottom = rule_top + thickness;
    let num_baseline = (-up).min(rule_top - num_gap - num.bottom);
    let den_baseline = down.max(rule_bottom + den_gap - den.top);
    let top = num_baseline + num.top;
    let bottom = den_baseline + den.bottom;
    Ok(ImageInput {
        body_index: source.body_index,
        width,
        height: bottom - top,
        paint: DrawingPaint::Fraction(FractionInk {
            numerator: num.place(width, num_baseline - top),
            denominator: den.place(width, den_baseline - top),
            rule_top: rule_top - top,
            rule_thickness: thickness,
        }),
    })
}
