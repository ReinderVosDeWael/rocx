//! Atomic drawing paragraphs. Media bytes and shape fill are not placement keys.
use std::{collections::BTreeMap, sync::Arc};

use rocx::editor::layout_bridge::ImageFormat;
use serde::Serialize;

use crate::math_fractions::{FractionInk, FractionPlacement};
use crate::{ChartPlacement, LabeledShapePlacement, TextBoxPlacement};
use crate::{PhysicalSnapshot, SectionPages};

pub(crate) struct ImageInput {
    pub(crate) body_index: usize,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) paint: DrawingPaint,
}

pub(crate) enum DrawingPaint {
    Picture {
        part_name: Arc<str>,
        format: ImageFormat,
        bytes: Arc<[u8]>,
        paint_bmp: Option<Arc<[u8]>>,
        crop: Option<[i32; 4]>,
        flips: [Option<bool>; 2],
        rotation_degrees: Option<u16>,
        link_target: Option<Arc<str>>,
    },
    Ellipse {
        rgb: [u8; 3],
    },
    Fraction(FractionInk),
    Chart(ChartPlacement),
    LabeledShape(LabeledShapePlacement),
    TextBox(TextBoxPlacement),
}

impl ImageInput {
    pub(crate) fn floating_box(&self) -> Option<&TextBoxPlacement> {
        match &self.paint {
            DrawingPaint::TextBox(box_) if box_.floating => Some(box_),
            _ => None,
        }
    }
}

pub(crate) type PreparedImages<'a> = BTreeMap<usize, &'a ImageInput>;

pub(crate) fn prepare<'a>(
    input: &'a [ImageInput],
    sections: &[SectionPages],
) -> Result<PreparedImages<'a>, String> {
    let mut images = BTreeMap::new();
    let mut assets = BTreeMap::new();
    let mut bytes = 0;
    if input.len() > 256 {
        return Err("too many inline images for this layout profile".into());
    }
    for image in input {
        let block = image.body_index;
        let section = sections.partition_point(|section| section.end <= block);
        let page = sections
            .get(section)
            .ok_or("image has no owning section")?
            .spec;
        let width = i64::from(page.width) - i64::from(page.left) - i64::from(page.right);
        let height = i64::from(page.height) - i64::from(page.top) - i64::from(page.bottom);
        if let Some(box_) = image.floating_box() {
            if input.len() != 1 {
                return Err(format!(
                    "body block {block}: floating text box must be the only drawing"
                ));
            }
            if i64::from(box_.x) + i64::from(box_.width) > i64::from(page.width)
                || i64::from(box_.top) + i64::from(box_.height) > i64::from(page.height)
            {
                return Err(format!(
                    "body block {block}: floating text box is outside the page"
                ));
            }
        } else if image.width <= 0
            || image.height <= 0
            || i64::from(image.width) > width
            || i64::from(image.height) > height
        {
            return Err(format!(
                "body block {block}: image extent does not fit on a fresh sheet"
            ));
        }
        if images.insert(block, image).is_some() {
            return Err(format!("body block {block}: more than one atomic image"));
        }
        let DrawingPaint::Picture {
            part_name,
            format,
            bytes: payload,
            paint_bmp,
            ..
        } = &image.paint
        else {
            continue;
        };
        match assets.entry(part_name) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                bytes += payload.len();
                if bytes > 16 * 1024 * 1024 {
                    return Err("inline image media exceeds 16 MiB for this layout profile".into());
                }
                entry.insert((*format, payload.as_ref(), paint_bmp.as_deref()));
            }
            std::collections::btree_map::Entry::Occupied(entry)
                if *entry.get() != (*format, payload.as_ref(), paint_bmp.as_deref()) =>
            {
                return Err(format!(
                    "body block {block}: conflicting embedded image identity"
                ));
            }
            _ => {}
        }
    }
    Ok(images)
}

/// An atomic embedded image placed at its declared page-local extent, in 1/64 pt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImagePlacement {
    pub body_index: usize,
    pub part_name: Arc<str>,
    /// Canonical package media type after validation.
    pub mime_type: &'static str,
    /// Insets in [left, top, right, bottom] order, in 1/1000 percent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crop: Option<[i32; 4]>,
    /// Authored mirror switch; absence and explicit false are distinct.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flip_horizontal: Option<bool>,
    /// Authored mirror switch; absence and explicit false are distinct.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flip_vertical: Option<bool>,
    /// Authored clockwise angle; absence and explicit zero are distinct.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation_degrees: Option<u16>,
    /// Validated external destination of a picture-only link. Not a body text range.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_target: Option<Arc<str>>,
    pub x: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

/// A solid ellipse in its page-local bounding rectangle, in 1/64 point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct EllipsePlacement {
    pub body_index: usize,
    pub rgb: [u8; 3],
    pub x: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct PlacedImage {
    pub(crate) body_index: usize,
    pub(crate) x: i32,
    pub(crate) top: i32,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PageImages {
    pages: Vec<Vec<ImagePlacement>>,
    ellipses: Vec<Vec<EllipsePlacement>>,
    fractions: Vec<Vec<FractionPlacement>>,
    charts: Vec<Vec<ChartPlacement>>,
    labeled_shapes: Vec<Vec<LabeledShapePlacement>>,
    text_boxes: Vec<Vec<TextBoxPlacement>>,
    pub(crate) floating_box_anchor: Option<usize>,
    assets: BTreeMap<Arc<str>, Media>,
}

#[derive(Clone, Debug)]
struct Media {
    format: ImageFormat,
    bytes: Arc<[u8]>,
    paint_bmp: Option<Arc<[u8]>>,
}

impl PageImages {
    pub(crate) fn push_floating_box(&mut self, box_: &TextBoxPlacement) {
        self.floating_box_anchor = Some(box_.body_index);
        self.text_boxes.last_mut().unwrap().push(box_.clone());
    }

    pub(crate) fn push_page(&mut self, positioned: &[PlacedImage], images: &PreparedImages<'_>) {
        let mut pictures = Vec::new();
        let mut ellipses = Vec::new();
        let mut fractions = Vec::new();
        let mut charts = Vec::new();
        let mut labeled_shapes = Vec::new();
        let mut text_boxes = Vec::new();
        for &PlacedImage { body_index, x, top } in positioned {
            let ImageInput {
                width,
                height,
                paint,
                ..
            } = images[&body_index];
            let (width, height) = (*width, *height);
            match paint {
                DrawingPaint::Picture {
                    part_name,
                    format,
                    bytes,
                    paint_bmp,
                    crop,
                    flips: [flip_horizontal, flip_vertical],
                    rotation_degrees,
                    link_target,
                } => {
                    if !self.assets.contains_key(part_name) {
                        self.assets.insert(
                            Arc::clone(part_name),
                            Media {
                                format: *format,
                                bytes: Arc::clone(bytes),
                                paint_bmp: paint_bmp.clone(),
                            },
                        );
                    }
                    pictures.push(ImagePlacement {
                        body_index,
                        part_name: Arc::clone(part_name),
                        mime_type: format.mime_type(),
                        crop: *crop,
                        flip_horizontal: *flip_horizontal,
                        flip_vertical: *flip_vertical,
                        rotation_degrees: *rotation_degrees,
                        link_target: link_target.clone(),
                        x,
                        top,
                        width,
                        height,
                    });
                }
                DrawingPaint::Ellipse { rgb } => {
                    ellipses.push(EllipsePlacement {
                        body_index,
                        rgb: *rgb,
                        x,
                        top,
                        width,
                        height,
                    });
                }
                DrawingPaint::Fraction(ink) => fractions.push(FractionPlacement {
                    body_index,
                    x,
                    top,
                    width,
                    height,
                    numerator: ink.numerator.clone(),
                    denominator: ink.denominator.clone(),
                    rule_top: ink.rule_top,
                    rule_thickness: ink.rule_thickness,
                }),
                DrawingPaint::Chart(chart) => {
                    let mut placed = chart.clone();
                    placed.x = x;
                    placed.top = top;
                    charts.push(placed);
                }
                DrawingPaint::LabeledShape(shape) => {
                    let mut placed = shape.clone();
                    placed.x = x;
                    placed.top = top;
                    labeled_shapes.push(placed);
                }
                DrawingPaint::TextBox(box_) => {
                    let mut placed = box_.clone();
                    placed.x = x;
                    placed.top = top;
                    text_boxes.push(placed);
                }
            }
        }
        self.pages.push(pictures);
        self.ellipses.push(ellipses);
        self.fractions.push(fractions);
        self.charts.push(charts);
        self.labeled_shapes.push(labeled_shapes);
        self.text_boxes.push(text_boxes);
    }
}

impl PhysicalSnapshot {
    /// Atomic images on this sheet. These are never body text rows.
    pub fn page_images(&self, index: usize) -> Option<&[ImagePlacement]> {
        self.rows.get(index)?;
        Some(self.images.pages.get(index).map_or(&[], Vec::as_slice))
    }

    /// Atomic ellipses on this sheet. These are never body text rows.
    pub fn page_ellipses(&self, index: usize) -> Option<&[EllipsePlacement]> {
        self.rows.get(index)?;
        Some(self.images.ellipses.get(index).map_or(&[], Vec::as_slice))
    }

    /// Standalone fractions on this sheet, separate from body hits.
    pub fn page_fractions(&self, index: usize) -> Option<&[FractionPlacement]> {
        self.rows.get(index)?;
        Some(self.images.fractions.get(index).map_or(&[], Vec::as_slice))
    }

    /// Standalone charts on this sheet, separate from body hits.
    pub fn page_charts(&self, index: usize) -> Option<&[ChartPlacement]> {
        self.rows.get(index)?;
        Some(self.images.charts.get(index).map_or(&[], Vec::as_slice))
    }

    /// Standalone labeled rectangles and ellipses, separate from body hits.
    pub fn page_labeled_shapes(&self, index: usize) -> Option<&[LabeledShapePlacement]> {
        self.rows.get(index)?;
        Some(
            self.images
                .labeled_shapes
                .get(index)
                .map_or(&[], Vec::as_slice),
        )
    }

    /// Standalone DrawingML text boxes, separate from body hits.
    pub fn page_text_boxes(&self, index: usize) -> Option<&[TextBoxPlacement]> {
        self.rows.get(index)?;
        Some(self.images.text_boxes.get(index).map_or(&[], Vec::as_slice))
    }

    /// Borrow the original bytes of a supported image behind a reported part name.
    pub fn image_bytes(&self, part_name: &str) -> Option<&[u8]> {
        self.images
            .assets
            .get(part_name)
            .map(|asset| asset.bytes.as_ref())
    }

    /// Borrow the paint MIME type and bytes. Supported TIFF uses a separate
    /// BMP payload; browser-native formats keep their original bytes.
    pub fn image_paint(&self, part_name: &str) -> Option<(&'static str, &[u8])> {
        let asset = self.images.assets.get(part_name)?;
        Some(match asset.paint_bmp.as_deref() {
            Some(bmp) => ("image/bmp", bmp),
            None => (asset.format.mime_type(), asset.bytes.as_ref()),
        })
    }

    /// Borrow the original bytes only if the reported part is a PNG.
    pub fn image_png(&self, part_name: &str) -> Option<&[u8]> {
        self.images
            .assets
            .get(part_name)
            .and_then(|asset| (asset.format == ImageFormat::Png).then_some(asset.bytes.as_ref()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FlowStyle, LayoutSession, PageSpec, ParagraphSize, physical::SectionAssets};

    #[test]
    fn changing_image_extent_revalidates_the_preceding_sheet_only_when_required() {
        let mut engine = LayoutSession::new(
            include_bytes!("../tests/fonts/DejaVuSans-subset.ttf").to_vec(),
            768,
        )
        .unwrap();
        let sections = [SectionPages::next(
            3,
            PageSpec {
                width: 5120,
                height: 4000,
                left: 640,
                right: 640,
                top: 640,
                bottom: 640,
                space_before: 0,
                space_after: 0,
            },
        )];
        let text = ["Before", "", "After"].map(str::to_string);
        let styles = [FlowStyle::default(); 3];
        let sizes = [0; 3].map(|_| ParagraphSize::uniform(768));
        let mut images = [ImageInput {
            body_index: 1,
            width: 2560,
            height: 2176,
            paint: DrawingPaint::Picture {
                part_name: Arc::from("word/media/image.png"),
                format: ImageFormat::Png,
                bytes: Arc::from([1]),
                paint_bmp: None,
                crop: None,
                flips: [None, None],
                rotation_degrees: None,
                link_target: None,
            },
        }];
        let layout = |engine: &mut LayoutSession, images: &[ImageInput]| {
            engine.layout_sectioned_asset_pages(
                &text,
                &sections,
                &styles,
                &sizes,
                SectionAssets {
                    footnotes: &[],
                    tab_stops: &[],
                    tables: &[],
                    images,
                    paint: Default::default(),
                },
            )
        };
        let before = layout(&mut engine, &images).unwrap();
        assert_eq!(before.rows.len(), 3);
        images[0].height = 3000;
        assert!(
            layout(&mut engine, &images)
                .unwrap_err()
                .contains("does not fit")
        );
        images[0].height = 1300;
        let after = layout(&mut engine, &images).unwrap();
        assert_eq!(after.rows.len(), 2);
        assert!(Arc::ptr_eq(&before.rows[2], &after.rows[1]));
        assert_eq!(after.layout.reuse.page_hits, 1);
        assert_eq!(after.page_images(0).unwrap()[0].top, 640 + 894);
    }

    #[test]
    fn old_opening_media_expires_when_its_snapshot_is_released() {
        let mut session = crate::LayoutSession::new(
            include_bytes!("../tests/fonts/DejaVuSans-subset.ttf").to_vec(),
            768,
        )
        .unwrap();
        let former = session
            .open_sized_section_pages(include_bytes!(
                "../tests/fixtures/physical-inline-tiff.docx"
            ))
            .unwrap();
        let media = former.geometry().images.assets.values().next().unwrap();
        let package = Arc::downgrade(&media.bytes);
        let derivative = Arc::downgrade(media.paint_bmp.as_ref().unwrap());
        let replacement = session
            .open_sized_section_pages(include_bytes!("../tests/fixtures/physical-inline-bmp.docx"))
            .unwrap();
        let replacement = replacement.geometry();
        assert_eq!(replacement.layout.reuse.page_hits, replacement.rows.len());
        assert!(package.upgrade().is_some() && derivative.upgrade().is_some());

        drop(former);
        assert!(package.upgrade().is_none());
        assert!(derivative.upgrade().is_none());
        let [image] = replacement.page_images(1).unwrap() else {
            panic!("replacement should retain its own bitmap placement");
        };
        assert!(
            replacement
                .image_bytes(&image.part_name)
                .unwrap()
                .starts_with(b"BM")
        );
    }
}
