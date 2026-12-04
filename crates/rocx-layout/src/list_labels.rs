//! Direct list labels, deliberately outside the editable body text.
use std::collections::BTreeMap;

use rocx::editor::{
    ImportedDocument,
    layout_bridge::{
        DirectListSpec, ListLabelFace, ListLabelFormat, ListLabelTemplate, ListRestart,
        direct_list_specs,
    },
};
use rocx::{NumberingAlignment, NumberingSuffix};
use serde::Serialize;

use crate::{
    FacePlan, FlowAlign, FlowStyle, Glyph, LayoutSession, ParagraphInput, ParagraphSize,
    PhysicalSnapshot, Widths, Wrap,
};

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
    slot: u8,
    glyphs: Vec<Glyph>,
}

#[derive(Clone, Copy)]
struct Counter {
    value: u32,
    format: ListLabelFormat,
    restart: ListRestart,
}

const LEVELS: usize = 9;

#[derive(Default)]
pub(crate) struct ListCounters {
    counters: [Option<Counter>; LEVELS],
    // A retained counter does not keep a skipped ancestor active.
    active_depth: usize,
}

pub(crate) fn next_label(
    lists: &mut BTreeMap<u32, ListCounters>,
    spec: DirectListSpec,
) -> Result<String, String> {
    let level = spec.level as usize;
    if level >= LEVELS || (level > 0 && spec.format == ListLabelFormat::Bullet) {
        return Err(format!("unsupported direct list level {level}"));
    }
    // A literal bullet neither needs nor mutates counter state.
    if spec.format == ListLabelFormat::Bullet {
        return label_text(spec.start, spec.format);
    }
    let list = lists.entry(spec.num_id).or_default();
    if level > list.active_depth {
        let parent = list.active_depth;
        return Err(format!(
            "list level {level} requires a preceding level {parent} item for numId {}",
            spec.num_id
        ));
    }
    let value = next_count(
        list.counters[level].map(|counter| counter.value),
        spec.start,
    )?;
    let render = |counter: Counter| {
        label_text(
            counter.value,
            if spec.legal {
                ListLabelFormat::Decimal
            } else {
                counter.format
            },
        )
    };
    let mut text = String::new();
    if spec.template == ListLabelTemplate::CumulativeDots {
        for parent in list.counters[..level].iter().copied().flatten() {
            text.push_str(&render(parent)?);
        }
    }
    let counter = Counter {
        value,
        format: spec.format,
        restart: spec.restart,
    };
    let current = render(counter)?;
    match spec.template {
        ListLabelTemplate::CurrentClosingParen | ListLabelTemplate::CurrentParenthesized => {
            if spec.template == ListLabelTemplate::CurrentParenthesized {
                text.push('(');
            }
            text.push_str(
                current
                    .strip_suffix('.')
                    .ok_or("invalid numeric list counter")?,
            );
            text.push(')');
        }
        _ => text.push_str(&current),
    }
    list.counters[level] = Some(counter);
    list.active_depth = level + 1;
    for descendant in &mut list.counters[level + 1..] {
        if descendant.is_some_and(|counter| match counter.restart {
            ListRestart::Default => true,
            ListRestart::Never => false,
            ListRestart::AfterAncestor(trigger) => usize::from(trigger) == level,
        }) {
            *descendant = None;
        }
    }
    Ok(text)
}

fn next_count(current: Option<u32>, start: u32) -> Result<u32, String> {
    match current {
        Some(value) => value
            .checked_add(1)
            .ok_or_else(|| "list counter overflow".into()),
        None => Ok(start),
    }
}

impl LayoutSession {
    pub(crate) fn prepare_list_labels(
        &mut self,
        doc: &ImportedDocument,
        styles: &mut [FlowStyle],
        sizes: &[ParagraphSize],
    ) -> Result<Vec<Option<PreparedLabel>>, String> {
        let specs = direct_list_specs(doc).map_err(|error| error.to_string())?;
        self.prepare_resolved_labels(&specs, styles, sizes, "body")
    }

    pub(crate) fn prepare_resolved_labels(
        &mut self,
        specs: &[Option<DirectListSpec>],
        styles: &mut [FlowStyle],
        sizes: &[ParagraphSize],
        location: &str,
    ) -> Result<Vec<Option<PreparedLabel>>, String> {
        if specs.len() != styles.len() || specs.len() != sizes.len() {
            return Err(format!("numbering and {location} projections differ"));
        }
        let mut lists = BTreeMap::new();
        specs
            .iter()
            .copied()
            .zip(styles.iter_mut().zip(sizes))
            .enumerate()
            .map(|(index, (spec, (style, size)))| {
                let Some(spec) = spec else { return Ok(None) };
                let context = |error| format!("{location} block {index}: {error}");
                if style.align != FlowAlign::Left
                    || style.left != 0
                    || style.right != 0
                    || style.first_line != 0
                {
                    return Err(context(
                        "unsupported direct list item alignment or indent".into(),
                    ));
                }
                let text = next_label(&mut lists, spec).map_err(context)?;
                let slot = match spec.face {
                    ListLabelFace::Regular => 0,
                    ListLabelFace::Bold if self.weight_pair_bold.is_some() => 1,
                    ListLabelFace::Oblique if self.numbering_oblique.is_some() => 1,
                    ListLabelFace::Bold => {
                        return Err(context(
                            "bold numbering requires the pinned Book/Bold pair".into(),
                        ));
                    }
                    ListLabelFace::Oblique => {
                        return Err(context(
                            "italic numbering requires the pinned Book/Oblique pair".into(),
                        ));
                    }
                };
                let left = crate::import::layout_measure(spec.left_twips, "list indent")
                    .map_err(context)?;
                let origin = crate::import::layout_measure(
                    spec.left_twips - spec.hanging_twips,
                    "list label indent",
                )
                .map_err(context)?;
                let mut measure = |input: &String| {
                    self.paragraph_geometry_filtered(
                        std::slice::from_ref(input),
                        |_| {
                            Ok(Wrap {
                                widths: Widths {
                                    first: i32::MAX,
                                    rest: i32::MAX,
                                },
                                justify: false,
                            })
                        },
                        &[ParagraphSize::uniform(size.default)],
                        &[],
                        &[FacePlan {
                            default: slot,
                            ..FacePlan::default()
                        }],
                        |_| ParagraphInput::Text,
                    )
                    .map_err(context)
                };
                let (shaped, _) = measure(&text)?;
                let [line] = shaped[0].as_slice() else {
                    return Err(context("list label exceeds its gutter".into()));
                };
                let (hanging, first_line, fit_origin) = if spec.first_row_gutter {
                    let align = match spec.alignment {
                        NumberingAlignment::Left | NumberingAlignment::Start => 0,
                        NumberingAlignment::Center => -(line.width / 2),
                        NumberingAlignment::Right | NumberingAlignment::End => -line.width,
                    };
                    let label_origin = origin + align;
                    let label_end = label_origin
                        .checked_add(line.width)
                        .ok_or_else(|| context("numbering label advance overflows".into()))?;
                    let first_line = match spec.suffix {
                        NumberingSuffix::Tab => {
                            let threshold = if left == 0 { 0 } else { label_end.max(origin) };
                            i32::try_from(crate::text::next_periodic_tab(
                                spec.default_tab_twips,
                                i128::from(threshold),
                                1,
                            ))
                            .map_err(|_| context("default label tab overflows".into()))?
                        }
                        NumberingSuffix::Space => {
                            let (spaces, _) = measure(&" ".to_owned())?;
                            let [space] = spaces[0].as_slice() else {
                                return Err(context("invalid numbering space advance".into()));
                            };
                            if space.width <= 0 {
                                return Err(context("invalid numbering space advance".into()));
                            }
                            label_end.checked_add(space.width).ok_or_else(|| {
                                context("numbering suffix advance overflows".into())
                            })?
                        }
                        NumberingSuffix::Nothing => label_end,
                    };
                    let hanging = first_line
                        .checked_sub(label_origin)
                        .ok_or_else(|| context("numbering label offset overflows".into()))?;
                    // Aligned labels may extend left of the body margin.
                    // The final page placement checks the physical bound.
                    (hanging, first_line - left, None)
                } else {
                    (left - origin, 0, Some(-origin))
                };
                let too_wide = if spec.suffix == NumberingSuffix::Nothing {
                    line.width > hanging
                } else {
                    line.width >= hanging
                };
                let font = self.font_for_slot(slot).expect("checked numbering face");
                if too_wide || !label_fits(font, &line.glyphs, fit_origin, hanging) {
                    let message = if spec.suffix == NumberingSuffix::Tab {
                        "list label does not fit before its tab stop"
                    } else {
                        "list label does not fit before its first body row"
                    };
                    return Err(context(message.into()));
                }
                style.left = left;
                if spec.first_row_gutter {
                    style.first_line = first_line;
                }
                style.first_line_min_size = size.default;
                Ok(Some(PreparedLabel {
                    text,
                    hanging,
                    slot,
                    glyphs: line.glyphs.clone(),
                }))
            })
            .collect()
    }
}

fn label_text(value: u32, format: ListLabelFormat) -> Result<String, String> {
    use ListLabelFormat::*;
    match format {
        Decimal => Ok(format!("{value}.")),
        UpperRoman | LowerRoman => {
            let mut text = roman_text(value, format == LowerRoman)
                .ok_or("Roman list counters must be in 1–3999")?;
            text.push('.');
            Ok(text)
        }
        UpperLetter => letter_label(value, b'A'),
        LowerLetter => letter_label(value, b'a'),
        Bullet => Ok("•".into()),
    }
}

fn letter_label(value: u32, base: u8) -> Result<String, String> {
    // Bound the generated label before allocating or shaping, even for a wide gutter.
    const MAX_LETTERS: u32 = 32;
    if !(1..=26 * MAX_LETTERS).contains(&value) {
        return Err(format!(
            "Latin letter list counters must be in 1–{}",
            26 * MAX_LETTERS
        ));
    }
    // Word repeats one letter per cycle (Z, AA, BB), not spreadsheet columns.
    let index = value - 1;
    let letter = char::from(base + (index % 26) as u8);
    let mut text = letter.to_string().repeat((index / 26 + 1) as usize);
    text.push('.');
    Ok(text)
}

pub(crate) fn roman_text(mut value: u32, lower: bool) -> Option<String> {
    if !(1..=3999).contains(&value) {
        return None;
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
    if lower {
        text.make_ascii_lowercase();
    }
    Some(text)
}

pub(crate) fn label_fits(font: &[u8], glyphs: &[Glyph], min: Option<i32>, max: i32) -> bool {
    let face = rustybuzz::Face::from_slice(font, 0).expect("validated session font");
    let em = i64::from(face.units_per_em());
    glyphs.iter().all(|glyph| {
        glyph.id != 0
            && face
                .glyph_bounding_box(rustybuzz::ttf_parser::GlyphId(glyph.id as u16))
                .is_some_and(|bounds| {
                    let x = i64::from(glyph.x) * em;
                    let size = i64::from(glyph.font_size);
                    min.is_none_or(|min| x + i64::from(bounds.x_min) * size >= i64::from(min) * em)
                        && x + i64::from(bounds.x_max) * size <= i64::from(max) * em
                })
    })
}

impl PhysicalSnapshot {
    /// Read-only generated labels on an existing physical page.
    pub fn page_list_labels(&self, page: usize) -> Option<&[ListLabel]> {
        self.rows.get(page)?;
        Some(self.list_labels.get(page).map_or(&[], Vec::as_slice))
    }

    pub(crate) fn place_list_labels(
        &mut self,
        inputs: &[Option<PreparedLabel>],
        session: &LayoutSession,
    ) -> Result<(), String> {
        if !inputs.iter().any(Option::is_some) {
            return Ok(());
        }
        self.list_labels = self
            .rows
            .iter()
            .enumerate()
            .map(|(page, rows)| {
                let width = self
                    .page_metrics(page)
                    .ok_or("list page is missing physical metrics")?
                    .spec
                    .width;
                place_resolved_labels(rows, inputs, session, width, "body")
            })
            .collect::<Result<_, String>>()?;
        Ok(())
    }
}

pub(crate) fn place_resolved_labels(
    rows: &[crate::Row],
    inputs: &[Option<PreparedLabel>],
    session: &LayoutSession,
    width: i32,
    location: &str,
) -> Result<Vec<ListLabel>, String> {
    rows.iter()
        .filter(|row| row.line == 0)
        .filter_map(|row| {
            let label = inputs[row.paragraph].as_ref()?;
            let font = session
                .font_for_slot(label.slot)
                .expect("prepared numbering face");
            let x = row.x - label.hanging;
            if x < 0 || x >= width || !label_fits(font, &label.glyphs, Some(-x), width - x) {
                return Some(Err(format!(
                    "{location} block {}: list label extends outside the page",
                    row.paragraph,
                )));
            }
            Some(Ok(ListLabel {
                paragraph: row.paragraph,
                text: label.text.clone(),
                x,
                baseline: row.baseline,
                glyphs: label.glyphs.clone(),
            }))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decimal(num_id: u32, level: u32, start: u32) -> DirectListSpec {
        DirectListSpec {
            format: ListLabelFormat::Decimal,
            face: ListLabelFace::Regular,
            num_id,
            level,
            start,
            template: if level > 0 {
                ListLabelTemplate::CumulativeDots
            } else {
                ListLabelTemplate::CurrentDot
            },
            legal: false,
            restart: ListRestart::Default,
            first_row_gutter: false,
            suffix: NumberingSuffix::Tab,
            alignment: NumberingAlignment::Left,
            left_twips: 720,
            hanging_twips: 360,
            default_tab_twips: 0,
        }
    }

    #[test]
    fn interleaved_num_ids_count_independently_and_only_restart_their_own_children() {
        let mut lists = BTreeMap::new();
        for (spec, expected) in [
            (decimal(7, 0, 3), "3."),
            (decimal(7, 1, 5), "3.5."),
            (decimal(9, 0, 1), "1."),
            (decimal(9, 1, 1), "1.1."),
            (decimal(7, 1, 5), "3.6."),
            (decimal(7, 0, 3), "4."),
            (decimal(9, 1, 1), "1.2."),
            (decimal(7, 1, 5), "4.5."),
        ] {
            assert_eq!(next_label(&mut lists, spec).unwrap(), expected);
        }
    }

    #[test]
    fn child_requires_a_preceding_parent_for_its_num_id() {
        let mut lists = BTreeMap::new();
        next_label(&mut lists, decimal(7, 0, 1)).unwrap();
        assert_eq!(
            next_label(&mut lists, decimal(9, 1, 1)).unwrap_err(),
            "list level 1 requires a preceding level 0 item for numId 9"
        );
    }

    #[test]
    fn deep_level_rejects_skipped_or_stale_ancestors() {
        let mut lists = BTreeMap::new();
        next_label(&mut lists, decimal(7, 0, 1)).unwrap();
        assert_eq!(
            next_label(&mut lists, decimal(7, 2, 1)).unwrap_err(),
            "list level 2 requires a preceding level 1 item for numId 7"
        );
        for level in 1..9 {
            next_label(&mut lists, decimal(7, level, 1)).unwrap();
        }
        next_label(&mut lists, decimal(7, 0, 1)).unwrap();
        next_label(&mut lists, decimal(7, 1, 1)).unwrap();
        assert_eq!(
            next_label(&mut lists, decimal(7, 8, 1)).unwrap_err(),
            "list level 8 requires a preceding level 2 item for numId 7"
        );
    }

    #[test]
    fn parent_and_child_increments_reject_overflow() {
        let mut lists = BTreeMap::new();
        let parent = decimal(7, 0, u32::MAX);
        let child = decimal(7, 1, u32::MAX);
        let max = u32::MAX;
        assert_eq!(next_label(&mut lists, parent).unwrap(), format!("{max}."));
        assert_eq!(
            next_label(&mut lists, child).unwrap(),
            format!("{max}.{max}.")
        );
        for spec in [parent, child] {
            assert_eq!(
                next_label(&mut lists, spec).unwrap_err(),
                "list counter overflow"
            );
        }
    }

    #[test]
    fn bullet_does_not_advance_or_allocate_a_counter() {
        let spec = DirectListSpec {
            format: ListLabelFormat::Bullet,
            ..decimal(7, 0, u32::MAX)
        };
        let mut lists = BTreeMap::new();
        for _ in 0..2 {
            assert_eq!(next_label(&mut lists, spec).unwrap(), "•");
            assert!(lists.is_empty());
        }
    }

    #[test]
    fn roman_label_uses_subtractive_pairs_and_rejects_out_of_range_values() {
        use ListLabelFormat::{LowerRoman, UpperRoman};
        assert_eq!(label_text(944, UpperRoman).unwrap(), "CMXLIV.");
        assert_eq!(label_text(3999, LowerRoman).unwrap(), "mmmcmxcix.");
        assert!(label_text(4000, UpperRoman).is_err());
        assert!(label_text(0, LowerRoman).is_err());
    }

    #[test]
    fn letter_labels_repeat_after_z_and_bound_expansion() {
        use ListLabelFormat::{LowerLetter, UpperLetter};
        for (value, expected) in [
            (1, "A."),
            (26, "Z."),
            (27, "AA."),
            (28, "BB."),
            (53, "AAA."),
        ] {
            assert_eq!(label_text(value, UpperLetter).unwrap(), expected);
            assert_eq!(
                label_text(value, LowerLetter).unwrap(),
                expected.to_ascii_lowercase()
            );
        }
        assert_eq!(
            label_text(832, LowerLetter).unwrap(),
            format!("{}.", "z".repeat(32))
        );
        for value in [0, 833, u32::MAX] {
            assert!(label_text(value, UpperLetter).is_err());
        }

        let spec = DirectListSpec {
            format: UpperLetter,
            ..decimal(7, 0, 832)
        };
        let mut lists = BTreeMap::new();
        assert!(next_label(&mut lists, spec).is_ok());
        assert!(next_label(&mut lists, spec).is_err());
    }
}
