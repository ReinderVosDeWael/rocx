//! Atomic image-only paragraphs. Media bytes are not part of placement keys.
use std::{collections::BTreeMap, sync::Arc};

use rocx::editor::layout_bridge::ImageFormat;
use serde::Serialize;

use crate::{PhysicalSnapshot, SectionPages};

pub(crate) struct ImageInput {
    pub(crate) body_index: usize,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) part_name: Arc<str>,
    pub(crate) format: ImageFormat,
    pub(crate) bytes: Arc<[u8]>,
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
        if image.width <= 0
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
        match assets.entry(&image.part_name) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                bytes += image.bytes.len();
                if bytes > 16 * 1024 * 1024 {
                    return Err("inline image media exceeds 16 MiB for this layout profile".into());
                }
                entry.insert((image.format, image.bytes.as_ref()));
            }
            std::collections::btree_map::Entry::Occupied(entry)
                if *entry.get() != (image.format, image.bytes.as_ref()) =>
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
    assets: BTreeMap<Arc<str>, (ImageFormat, Arc<[u8]>)>,
}

impl PageImages {
    pub(crate) fn push_page(&mut self, positioned: &[PlacedImage], images: &PreparedImages<'_>) {
        self.pages.push(
            positioned
                .iter()
                .map(|position| {
                    let image = images[&position.body_index];
                    if !self.assets.contains_key(&image.part_name) {
                        self.assets.insert(
                            Arc::clone(&image.part_name),
                            (image.format, Arc::clone(&image.bytes)),
                        );
                    }
                    ImagePlacement {
                        body_index: image.body_index,
                        part_name: Arc::clone(&image.part_name),
                        mime_type: image.format.mime_type(),
                        x: position.x,
                        top: position.top,
                        width: image.width,
                        height: image.height,
                    }
                })
                .collect(),
        );
    }
}

impl PhysicalSnapshot {
    /// Atomic images on this sheet. These are never body text rows.
    pub fn page_images(&self, index: usize) -> Option<&[ImagePlacement]> {
        self.rows.get(index)?;
        Some(self.images.pages.get(index).map_or(&[], Vec::as_slice))
    }

    /// Borrow the original bytes of a supported image behind a reported part name.
    pub fn image_bytes(&self, part_name: &str) -> Option<&[u8]> {
        self.images
            .assets
            .get(part_name)
            .map(|(_, bytes)| bytes.as_ref())
    }

    /// Borrow the original bytes only if the reported part is a PNG.
    pub fn image_png(&self, part_name: &str) -> Option<&[u8]> {
        self.images
            .assets
            .get(part_name)
            .and_then(|(format, bytes)| (*format == ImageFormat::Png).then_some(bytes.as_ref()))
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
        let sizes = [0; 3].map(|_| ParagraphSize {
            default: 768,
            spans: Vec::new(),
        });
        let mut images = [ImageInput {
            body_index: 1,
            width: 2560,
            height: 2176,
            part_name: Arc::from("word/media/image.png"),
            format: ImageFormat::Png,
            bytes: Arc::from([1]),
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
}
