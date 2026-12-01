//! Paint-only geometry for guarded direct section borders.

use std::sync::Arc;

use rocx::{
    BorderLine, PageBorder, PageBorderDisplay, PageBorderOffset, PageBorderZOrder, PageBorders,
};
use serde::Serialize;

use crate::{PageSpec, PhysicalSnapshot, SectionPages, stories::PageStories};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PageBorderSide {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PageBorderStyle {
    Single,
    Dashed,
}

/// Paint one physical edge in page-local 1/64 pt. The rectangle is the
/// full stroke band (including gaps for dashed paint), not a hit target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PageBorderPaint {
    pub side: PageBorderSide,
    pub style: PageBorderStyle,
    pub rgb: [u8; 3],
    pub behind: bool,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

pub(crate) struct PreparedBorders {
    display: PageBorderDisplay,
    paint: Arc<[PageBorderPaint]>,
}

pub(crate) fn prepare(
    sections: &[SectionPages],
    borders: Vec<Option<PageBorders>>,
    stories: &[PageStories],
) -> Result<Vec<Option<PreparedBorders>>, String> {
    if sections.len() != borders.len() {
        return Err("raw and typed border section counts differ".into());
    }
    sections
        .iter()
        .zip(borders)
        .enumerate()
        .map(|(i, (section, border))| {
            border
                .map(|border| {
                    let margin_story = stories.get(i).is_some_and(PageStories::has_margin_story);
                    prepare_section(section.spec, border, margin_story)
                })
                .transpose()
                .map_err(|e| format!("section {i}: {e}"))
        })
        .collect()
}

fn prepare_section(
    spec: PageSpec,
    border: PageBorders,
    margin_story: bool,
) -> Result<PreparedBorders, String> {
    // A band's near edge is the part nearer the coordinate reference. In
    // page mode paint goes inward, in text mode outward from the body box.
    let text = border.offset_from == Some(PageBorderOffset::Text);
    if text
        && margin_story
        && [&border.left, &border.right, &border.top, &border.bottom]
            .into_iter()
            .any(Option::is_some)
    {
        return Err("text-relative page borders with header/footer stories are unsupported".into());
    }
    let behind = border.z_order == Some(PageBorderZOrder::Back);
    let band = |edge: &PageBorder, extent: i32, margin: i32| {
        let space = i64::from(edge.space.expect("guarded border spacing")) * 64;
        let thickness = i64::from(edge.size.expect("guarded border size")) * 8;
        let (outer, inner) = if text {
            let inner = i64::from(margin) - space;
            (inner - thickness, inner)
        } else {
            (space, space + thickness)
        };
        if outer < 0 || inner > i64::from(extent) {
            return Err("page border stroke falls outside the sheet");
        }
        Ok((outer as i32, inner as i32))
    };
    let near = |edge: Option<&PageBorder>, extent, margin| {
        edge.map(|edge| band(edge, extent, margin)).transpose()
    };
    let far = |edge, extent, margin| {
        Ok::<_, &str>(
            near(edge, extent, margin)?.map(|(outer, inner)| (extent - inner, extent - outer)),
        )
    };
    let left = near(border.left.as_ref(), spec.width, spec.left)?;
    let right = far(border.right.as_ref(), spec.width, spec.right)?;
    let top = near(border.top.as_ref(), spec.height, spec.top)?;
    let bottom = far(border.bottom.as_ref(), spec.height, spec.bottom)?;
    let fallback = |margin| if text { margin } else { 0 };
    let (x0, x1) = (
        left.map_or_else(|| fallback(spec.left), |b| b.0),
        right.map_or_else(|| spec.width - fallback(spec.right), |b| b.1),
    );
    let (y0, y1) = (
        top.map_or_else(|| fallback(spec.top), |b| b.0),
        bottom.map_or_else(|| spec.height - fallback(spec.bottom), |b| b.1),
    );
    // Reject opposing bands that meet or cross and empty spans. This is
    // decoration only: never move the text box to make a border fit.
    if ![left, right, top, bottom].iter().all(Option::is_none)
        && (left.map_or(x0, |b| b.1) >= right.map_or(x1, |b| b.0)
            || top.map_or(y0, |b| b.1) >= bottom.map_or(y1, |b| b.0))
    {
        return Err("page border strokes leave no usable interior".into());
    }
    let mut paint = Vec::new();
    let mut push = |side, edge: PageBorder, left, top, right, bottom| {
        paint.push(PageBorderPaint {
            side,
            style: match edge.style {
                BorderLine::Single => PageBorderStyle::Single,
                BorderLine::Dashed => PageBorderStyle::Dashed,
            },
            rgb: edge.color.expect("guarded border RGB"),
            behind,
            left,
            top,
            right,
            bottom,
        });
    };
    // Vertical bands paint first; horizontal bands paint over corner joins.
    if let Some((edge, (x, end))) = border.left.zip(left) {
        push(PageBorderSide::Left, edge, x, y0, end, y1);
    }
    if let Some((edge, (x, end))) = border.right.zip(right) {
        push(PageBorderSide::Right, edge, x, y0, end, y1);
    }
    if let Some((edge, (y, end))) = border.top.zip(top) {
        push(PageBorderSide::Top, edge, x0, y, x1, end);
    }
    if let Some((edge, (y, end))) = border.bottom.zip(bottom) {
        push(PageBorderSide::Bottom, edge, x0, y, x1, end);
    }
    Ok(PreparedBorders {
        display: border.display.expect("guarded border display"),
        paint: paint.into(),
    })
}

impl PhysicalSnapshot {
    /// Return the border paint on a zero-based physical page. Existing pages
    /// without paint return an empty slice; an out-of-range page returns None.
    pub fn page_borders(&self, page: usize) -> Option<&[PageBorderPaint]> {
        self.rows.get(page)?;
        Some(
            self.page_borders
                .get(page)
                .and_then(Option::as_deref)
                .unwrap_or(&[]),
        )
    }

    pub(crate) fn place_page_borders(&mut self, sections: &[Option<PreparedBorders>]) {
        if sections.iter().all(Option::is_none) {
            return;
        }
        let mut previous = None;
        self.page_borders = (0..self.rows.len())
            .map(|page| {
                if self.is_parity_blank(page)? {
                    return None;
                }
                let section = self.page_metrics(page)?.section;
                let first = previous.replace(section) != Some(section);
                let border = sections[section].as_ref()?;
                match border.display {
                    PageBorderDisplay::FirstPage if !first => None,
                    PageBorderDisplay::NotFirstPage if first => None,
                    _ => Some(Arc::clone(&border.paint)),
                }
            })
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn border_bands_must_fit_without_moving_the_body_box() {
        let spec = PageSpec {
            width: 640,
            height: 640,
            left: 128,
            right: 128,
            top: 128,
            bottom: 128,
            space_before: 0,
            space_after: 0,
        };
        let edge = |space| PageBorder {
            style: BorderLine::Single,
            size: Some(8),
            space: Some(space),
            color: Some([0; 3]),
        };
        let border = PageBorders {
            offset_from: Some(PageBorderOffset::Text),
            display: Some(PageBorderDisplay::AllPages),
            left: Some(edge(1)),
            ..Default::default()
        };
        let Ok(prepared) = prepare_section(spec, border.clone(), false) else {
            panic!("expected an exact fit against the paper edge");
        };
        let [left] = &*prepared.paint else {
            panic!("expected one side");
        };
        assert_eq!(
            [left.left, left.top, left.right, left.bottom],
            [0, 128, 64, 512]
        );
        let outside = PageBorders {
            left: Some(edge(2)),
            ..border.clone()
        };
        assert_eq!(
            prepare_section(spec, outside, false).err(),
            Some("page border stroke falls outside the sheet".into())
        );
        assert_eq!(
            prepare_section(spec, border.clone(), true).err(),
            Some("text-relative page borders with header/footer stories are unsupported".into())
        );
        assert!(
            prepare_section(
                spec,
                PageBorders {
                    offset_from: Some(PageBorderOffset::Page),
                    ..border.clone()
                },
                true
            )
            .is_ok()
        );
        let touching = PageBorders {
            offset_from: Some(PageBorderOffset::Page),
            left: Some(edge(4)),
            right: Some(edge(4)),
            ..border
        };
        assert_eq!(
            prepare_section(spec, touching, false).err(),
            Some("page border strokes leave no usable interior".into())
        );
    }
}
