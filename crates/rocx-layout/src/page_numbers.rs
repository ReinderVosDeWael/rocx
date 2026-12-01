//! Logical page numbering is computed after pagination and has no source offsets.

use serde::Serialize;

use crate::{PhysicalSnapshot, list_labels::roman_text};

#[derive(Default, Clone, Copy)]
pub(crate) struct SectionNumbering {
    pub(crate) restart: Option<u32>,
    pub(crate) lower_roman: bool,
}

impl SectionNumbering {
    pub(crate) fn is_custom(self) -> bool {
        self.restart.is_some() || self.lower_roman
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct NumberingBand {
    first_sheet: usize,
    first_number: u32,
    lower_roman: bool,
}

/// Display metadata, separate from the zero-based physical sheet index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PageNumberLabel {
    pub number: u32,
    pub text: String,
}

impl PhysicalSnapshot {
    /// Return the display number; parity blanks and missing sheets have no label.
    /// This does not evaluate fields or paint a page number.
    pub fn page_number_label(&self, page: usize) -> Option<PageNumberLabel> {
        if self.is_parity_blank(page)? {
            return None;
        }
        let (number, lower_roman) = if self.page_numbering.is_empty() {
            (u32::try_from(page).ok()?.checked_add(1)?, false)
        } else {
            let band = self.page_numbering.get(self.page_metrics(page)?.section)?;
            let offset = u32::try_from(page.checked_sub(band.first_sheet)?).ok()?;
            (band.first_number.checked_add(offset)?, band.lower_roman)
        };
        let text = if lower_roman {
            roman_text(number, true)?
        } else {
            number.to_string()
        };
        Some(PageNumberLabel { number, text })
    }

    pub(crate) fn set_page_numbering(
        &mut self,
        sections: &[SectionNumbering],
    ) -> Result<(), String> {
        if !sections.iter().copied().any(SectionNumbering::is_custom) {
            return Ok(());
        }
        let mut bands: Vec<NumberingBand> = Vec::with_capacity(sections.len());
        let mut last_number = 0_u32;
        for page in 0..self.rows.len() {
            let section = self
                .page_metrics(page)
                .ok_or("missing page metrics")?
                .section;
            let settings = sections.get(section).ok_or("missing section numbering")?;
            if section == bands.len() {
                let first_number = match settings.restart {
                    Some(restart) => restart,
                    None => last_number
                        .checked_add(1)
                        .ok_or("logical page number overflow")?,
                };
                bands.push(NumberingBand {
                    first_sheet: page,
                    first_number,
                    lower_roman: settings.lower_roman,
                });
            }
            let band = bands.get(section).ok_or("missing numbering band")?;
            let offset = u32::try_from(page - band.first_sheet)
                .map_err(|_| "logical page number overflow")?;
            last_number = band
                .first_number
                .checked_add(offset)
                .ok_or("logical page number overflow")?;
            if band.lower_roman && !(1..=3999).contains(&last_number) {
                return Err(format!(
                    "section {section}: lowerRoman page number outside 1..=3999"
                ));
            }
        }
        self.page_numbering = bands;
        Ok(())
    }
}
