//! Atomic workbook-free column charts with deterministic axes and pinned labels.

use rocx::editor::layout_bridge::ResolvedBodyChart;
use rustybuzz::ttf_parser::{Face, GlyphId};
use serde::Serialize;

use crate::{
    Glyph, Widths,
    inline_images::{DrawingPaint, ImageInput},
    text,
};

const LABEL_SIZE: i32 = 9 * 64;
const PAD: i32 = 4 * 64;
const GAP: i32 = 2 * 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ChartRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ObjectLabel {
    pub text: String,
    pub x: i32,
    pub baseline: i32,
    pub glyphs: Vec<Glyph>,
}

pub type ChartLabel = ObjectLabel;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChartTick {
    pub value_hundredths: i32,
    pub y: i32,
    pub label: ChartLabel,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChartColumn {
    pub value_hundredths: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bar: Option<ChartRect>,
    pub label: ChartLabel,
}

/// A page-local chart box. All nested positions are relative to the box,
/// in 1/64 point, and glyph clusters are relative to their label.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChartPlacement {
    pub body_index: usize,
    pub part_name: String,
    pub x: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub plot: ChartRect,
    pub zero_y: i32,
    pub ticks: Vec<ChartTick>,
    pub columns: Vec<ChartColumn>,
}

pub(crate) struct Measured {
    text: String,
    glyphs: Vec<Glyph>,
    bounds: ChartRect,
}

impl Measured {
    pub(crate) fn width(&self) -> i32 {
        self.bounds.right - self.bounds.left
    }

    pub(crate) fn height(&self) -> i32 {
        self.bounds.bottom - self.bounds.top
    }

    pub(crate) fn place(self, ink_left: i32, ink_top: i32) -> ObjectLabel {
        ObjectLabel {
            text: self.text,
            x: ink_left - self.bounds.left,
            baseline: ink_top - self.bounds.top,
            glyphs: self.glyphs,
        }
    }

    pub(crate) fn above_baseline(&self) -> i32 {
        -self.bounds.top
    }

    pub(crate) fn below_baseline(&self) -> i32 {
        self.bounds.bottom
    }
}

pub(crate) fn measure(
    face: &Face<'_>,
    font: &[u8],
    label: String,
    size: i32,
) -> Result<Measured, String> {
    let shaped = text::shape_sized(&label, font, size, &[])?;
    let widths = Widths {
        first: 1024 * 64,
        rest: 1024 * 64,
    };
    let [line]: [_; 1] = text::wrap_widths(&shaped, widths)?
        .try_into()
        .map_err(|_| "object label requires one line")?;
    let mut bounds = ChartRect {
        left: 0,
        top: i32::MAX,
        right: line.width,
        bottom: i32::MIN,
    };
    let units = i32::from(face.units_per_em());
    let floor = |v: i16| (i32::from(v) * size).div_euclid(units);
    let ceil = |v: i16| -(-i32::from(v) * size).div_euclid(units);
    for glyph in &line.glyphs {
        let id = u16::try_from(glyph.id)
            .ok()
            .filter(|&id| id != 0)
            .ok_or("object label has an unmapped glyph")?;
        // Ordinary space may have an advance without an outline.
        if let Some(ink) = face.glyph_bounding_box(GlyphId(id)) {
            bounds.left = bounds.left.min(glyph.x + floor(ink.x_min));
            bounds.right = bounds.right.max(glyph.x + ceil(ink.x_max));
            bounds.top = bounds.top.min(glyph.y - ceil(ink.y_max));
            bounds.bottom = bounds.bottom.max(glyph.y - floor(ink.y_min));
        }
    }
    if bounds.top >= bounds.bottom || bounds.right <= bounds.left {
        return Err("object label has no visible ink".into());
    }
    Ok(Measured {
        text: label,
        glyphs: line.glyphs,
        bounds,
    })
}

fn domain(series: &[(String, i32)]) -> (i32, i32, i32) {
    let low = series.iter().map(|(_, value)| *value).min().unwrap().min(0);
    let high = series.iter().map(|(_, value)| *value).max().unwrap().max(0);
    let step = [
        1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000, 50000,
    ]
    .into_iter()
    .find(|&step| 5 * step >= high - low)
    .unwrap();
    let minimum = if low < 0 {
        (low.div_euclid(step) - i32::from(low.rem_euclid(step) == 0)) * step
    } else {
        0
    };
    // An extreme at an exact major tick leaves one interval of headroom.
    let maximum = if high > 0 {
        (high.div_euclid(step) + 1) * step
    } else {
        0
    };
    (minimum, maximum, step)
}

fn tick_text(value: i32) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let signed = value.abs();
    let whole = signed / 100;
    match signed % 100 {
        0 => format!("{sign}{whole}"),
        rest if rest % 10 == 0 => format!("{sign}{whole}.{}", rest / 10),
        rest => format!("{sign}{whole}.{rest:02}"),
    }
}

pub(crate) fn prepare(chart: ResolvedBodyChart, font: &[u8]) -> Result<ImageInput, String> {
    let ResolvedBodyChart {
        body_index,
        width,
        height,
        part_name,
        series,
    } = chart;
    if !(1..=1024 * 64).contains(&width) || !(1..=1024 * 64).contains(&height) {
        return Err("chart extent is outside the 1024 pt per-axis limit".into());
    }
    let face = Face::parse(font, 0).map_err(|_| "invalid chart face")?;
    if face.is_variable() || face.tables().glyf.is_none() {
        return Err("chart requires a static TrueType face".into());
    }
    let (min, max, step) = domain(&series);
    let ticks = (min..=max)
        .step_by(step as usize)
        .map(|value| Ok((value, measure(&face, font, tick_text(value), LABEL_SIZE)?)))
        .collect::<Result<Vec<_>, String>>()?;
    let columns = series
        .into_iter()
        .map(|(label, value)| Ok((value, measure(&face, font, label, LABEL_SIZE)?)))
        .collect::<Result<Vec<_>, String>>()?;
    let tick_width = ticks.iter().map(|(_, label)| label.width()).max().unwrap();
    let tick_height = ticks.iter().map(|(_, label)| label.height()).max().unwrap();
    let tick_half = tick_height.unsigned_abs().div_ceil(2) as i32;
    let column_height = columns
        .iter()
        .map(|(_, label)| label.height())
        .max()
        .unwrap();
    let plot = ChartRect {
        left: PAD + tick_width + GAP,
        top: PAD + tick_half,
        right: width - PAD,
        bottom: height - PAD - column_height - GAP - tick_half,
    };
    let plot_width = plot.right - plot.left;
    let plot_height = plot.bottom - plot.top;
    if plot_width <= 0 || plot_height <= 0 || plot_height / ((max - min) / step) < tick_height + GAP
    {
        return Err("chart box is too small for the plot and tick labels".into());
    }
    let y = |value: i32| {
        let range = i64::from(max - min);
        let advance = (range / 2 + i64::from(value - min) * i64::from(plot_height)) / range;
        plot.bottom - advance as i32
    };
    let zero_y = y(0);
    let ticks = ticks
        .into_iter()
        .map(|(value, label)| {
            let y = y(value);
            let left = plot.left - GAP - label.width();
            let top = y - label.height() / 2;
            ChartTick {
                value_hundredths: value,
                y,
                label: label.place(left, top),
            }
        })
        .collect();
    let count = i32::try_from(columns.len()).unwrap();
    let columns = columns
        .into_iter()
        .enumerate()
        .map(|(i, (value, label))| {
            let i = i as i32;
            let left = plot.left + plot_width * i / count;
            let right = plot.left + plot_width * (i + 1) / count;
            let slot = right - left;
            if label.width() + GAP > slot || slot < 5 {
                return Err("chart category label cannot fit its slot without overlap".into());
            }
            let bar_width = slot * 2 / 5;
            let bar_left = left + (slot - bar_width) / 2;
            let y = y(value);
            if value != 0 && y == zero_y {
                return Err("chart value rounds to an empty bar".into());
            }
            let bar = (value != 0).then_some(ChartRect {
                left: bar_left,
                top: zero_y.min(y),
                right: bar_left + bar_width,
                bottom: zero_y.max(y),
            });
            let label_left = left + (slot - label.width()) / 2;
            Ok(ChartColumn {
                value_hundredths: value,
                bar,
                label: label.place(label_left, plot.bottom + tick_half + GAP),
            })
        })
        .collect::<Result<_, String>>()?;
    Ok(ImageInput {
        body_index,
        width,
        height,
        paint: DrawingPaint::Chart(ChartPlacement {
            body_index,
            part_name,
            x: 0,
            top: 0,
            width,
            height,
            plot,
            zero_y,
            ticks,
            columns,
        }),
    })
}
