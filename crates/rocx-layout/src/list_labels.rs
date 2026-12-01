//! Direct list labels, deliberately outside the editable body text.
use std::collections::BTreeMap;

use rocx::editor::{
    ImportedDocument,
    layout_bridge::{ListLabelFormat, direct_list_specs},
};
use serde::Serialize;

use crate::{FlowAlign, FlowStyle, Glyph, LayoutSession, ParagraphSize, PhysicalSnapshot, Widths};

/// A generated label on the first physical row of a numbered paragraph.
/// Its glyph positions are relative to `x`/`baseline`; glyph clusters in
/// the label are unrelated to the source paragraph's scalar offsets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ListLabel {
    pub paragraph: usize,
    pub text: String,
    pub x: i32,
    pub baseline: i32,
    pub glyphs: Vec<Glyph>,
}

pub(crate) struct PreparedLabel {
    text: String,
    hanging: i32,
    glyphs: Vec<Glyph>,
}

impl LayoutSession {
    pub(crate) fn prepare_list_labels(
        &mut self,
        doc: &ImportedDocument,
        styles: &mut [FlowStyle],
        sizes: &[ParagraphSize],
    ) -> Result<Vec<Option<PreparedLabel>>, String> {
        let specs = direct_list_specs(doc).map_err(|error| error.to_string())?;
        if specs.len() != styles.len() || specs.len() != sizes.len() {
            return Err("numbering and body projections differ".into());
        }
        let mut counts = BTreeMap::<u32, u32>::new();
        specs
            .into_iter()
            .zip(styles.iter_mut().zip(sizes))
            .enumerate()
            .map(|(index, (spec, (style, size)))| {
                let Some(spec) = spec else { return Ok(None) };
                let context = |error| format!("body block {index}: {error}");
                if style.align != FlowAlign::Left
                    || style.left != 0
                    || style.right != 0
                    || style.first_line != 0
                {
                    return Err(context(
                        "unsupported direct list item alignment or indent".into(),
                    ));
                }
                let number = match counts.get(&spec.num_id) {
                    Some(count) => count
                        .checked_add(1)
                        .ok_or_else(|| context("list counter overflow".into()))?,
                    None => spec.start,
                };
                counts.insert(spec.num_id, number);
                let left = crate::import::layout_measure(spec.left_twips, "list indent")
                    .map_err(context)?;
                let origin = crate::import::layout_measure(
                    spec.left_twips - spec.hanging_twips,
                    "list label indent",
                )
                .map_err(context)?;
                let hanging = left - origin;
                let text = label_text(number, spec.format).map_err(context)?;
                let (shaped, _) = self
                    .paragraph_geometry_sized(
                        std::slice::from_ref(&text),
                        |_| {
                            Ok(Widths {
                                first: i32::MAX,
                                rest: i32::MAX,
                            })
                        },
                        &[ParagraphSize {
                            default: size.default,
                            spans: Vec::new(),
                        }],
                    )
                    .map_err(context)?;
                let [line] = shaped[0].as_slice() else {
                    return Err(context("list label exceeds its gutter".into()));
                };
                if line.width >= hanging || !label_fits(&self.font, &line.glyphs, origin, hanging) {
                    return Err(context(
                        "list label does not fit before its tab stop".into(),
                    ));
                }
                style.left = left;
                style.first_line_min_size = size.default;
                Ok(Some(PreparedLabel {
                    text,
                    hanging,
                    glyphs: line.glyphs.clone(),
                }))
            })
            .collect()
    }
}

fn label_text(mut value: u32, format: ListLabelFormat) -> Result<String, String> {
    if format == ListLabelFormat::Decimal {
        return Ok(format!("{value}."));
    }
    if !(1..=3999).contains(&value) {
        return Err("Roman list counters must be in 1–3999".into());
    }
    let mut text = String::new();
    for (unit, glyphs) in [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while value >= unit {
            value -= unit;
            text.push_str(glyphs);
        }
    }
    if format == ListLabelFormat::LowerRoman {
        text.make_ascii_lowercase();
    }
    text.push('.');
    Ok(text)
}

#[cfg(test)]
#[test]
fn roman_label_uses_subtractive_pairs_and_rejects_out_of_range_values() {
    use ListLabelFormat::{LowerRoman, UpperRoman};
    assert_eq!(label_text(944, UpperRoman).unwrap(), "CMXLIV.");
    assert_eq!(label_text(3999, LowerRoman).unwrap(), "mmmcmxcix.");
    assert!(label_text(4000, UpperRoman).is_err());
    assert!(label_text(0, LowerRoman).is_err());
}

fn label_fits(font: &[u8], glyphs: &[Glyph], origin: i32, hanging: i32) -> bool {
    let face = rustybuzz::Face::from_slice(font, 0).expect("validated session font");
    let em = i64::from(face.units_per_em());
    glyphs.iter().all(|glyph| {
        glyph.id != 0
            && face
                .glyph_bounding_box(rustybuzz::ttf_parser::GlyphId(glyph.id as u16))
                .is_some_and(|bounds| {
                    let x = i64::from(glyph.x) * em;
                    let size = i64::from(glyph.font_size);
                    x + i64::from(bounds.x_min) * size >= -i64::from(origin) * em
                        && x + i64::from(bounds.x_max) * size <= i64::from(hanging) * em
                })
    })
}

impl PhysicalSnapshot {
    /// Read-only generated labels on an existing physical page.
    pub fn page_list_labels(&self, page: usize) -> Option<&[ListLabel]> {
        self.rows.get(page)?;
        Some(self.list_labels.get(page).map_or(&[], Vec::as_slice))
    }

    pub(crate) fn place_list_labels(&mut self, inputs: &[Option<PreparedLabel>]) {
        if !inputs.iter().any(Option::is_some) {
            return;
        }
        self.list_labels = self
            .rows
            .iter()
            .map(|rows| {
                rows.iter()
                    .filter(|row| row.line == 0)
                    .filter_map(|row| {
                        let label = inputs[row.paragraph].as_ref()?;
                        Some(ListLabel {
                            paragraph: row.paragraph,
                            text: label.text.clone(),
                            x: row.x - label.hanging,
                            baseline: row.baseline,
                            glyphs: label.glyphs.clone(),
                        })
                    })
                    .collect()
            })
            .collect();
    }
}
