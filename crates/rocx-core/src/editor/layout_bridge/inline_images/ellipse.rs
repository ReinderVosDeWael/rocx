//! Raw admission and intrinsic measurement for the author's locked-canvas
//! ellipse subset. No styles, placement, or paint are resolved here.

use super::{Check, Children, Node, exact, extent, layout_extent, leaf, metadata, shape};

pub(super) const CANVAS: &str = "http://schemas.openxmlformats.org/drawingml/2006/lockedCanvas";
const LOCKED_CANVAS: &str =
    "{http://schemas.openxmlformats.org/drawingml/2006/lockedCanvas}lockedCanvas";

#[derive(Debug, PartialEq, Eq)]
pub(super) struct MeasuredEllipse {
    width: i32,
    height: i32,
    rgb: u32,
}

impl MeasuredEllipse {
    pub(super) fn unsupported_paint(&self) -> String {
        format!(
            "inline ellipse paint is not implemented ({} × {} layout units, #{:06X})",
            self.width, self.height, self.rgb
        )
    }
}

/// Accept exactly the authored shape, without text, outline, effects or
/// adjustments. Both transforms must be identity mappings of the outer
/// extent; compare EMUs before rounding to layout units.
pub(super) fn measure(data: &Node, outer: (i64, i64)) -> Check<MeasuredEllipse> {
    let [canvas] = exact(data)?;
    shape(canvas, LOCKED_CANVAS, &[], Children::Elements)?;
    let [nonvisual, group, ellipse] = exact(canvas)?;
    shape(nonvisual, "a:nvGrpSpPr", &[], Children::Elements)?;
    let [properties, kind] = exact(nonvisual)?;
    metadata(properties, "a:cNvPr")?;
    leaf(kind, "a:cNvGrpSpPr", &[])?;
    shape(group, "a:grpSpPr", &[], Children::Elements)?;
    let [group_transform] = exact(group)?;
    transform(group_transform, outer, true)?;

    shape(ellipse, "a:sp", &[], Children::Elements)?;
    let [nonvisual, props] = exact(ellipse)?;
    shape(nonvisual, "a:nvSpPr", &[], Children::Elements)?;
    let [properties, kind] = exact(nonvisual)?;
    metadata(properties, "a:cNvPr")?;
    leaf(kind, "a:cNvSpPr", &[])?;
    shape(props, "a:spPr", &[], Children::Elements)?;
    let [shape_transform, geometry, fill] = exact(props)?;
    transform(shape_transform, outer, false)?;
    shape(geometry, "a:prstGeom", &["prst"], Children::Elements)?;
    if geometry.get("prst") != Some("ellipse") {
        return Err("locked canvas requires ellipse geometry".into());
    }
    let [adjustments] = exact(geometry)?;
    leaf(adjustments, "a:avLst", &[])?;
    shape(fill, "a:solidFill", &[], Children::Elements)?;
    let [color] = exact(fill)?;
    leaf(color, "a:srgbClr", &["val"])?;
    let rgb = color
        .get("val")
        .filter(|value| value.len() == 6 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .and_then(|value| u32::from_str_radix(value, 16).ok())
        .ok_or("ellipse fill requires a six-digit RGB color")?;
    Ok(MeasuredEllipse {
        width: layout_extent(outer.0, "ellipse")?,
        height: layout_extent(outer.1, "ellipse")?,
        rgb,
    })
}

fn transform(node: &Node, outer: (i64, i64), group: bool) -> Check<()> {
    shape(node, "a:xfrm", &[], Children::Elements)?;
    let identity = |offset: &Node, size, offset_name, size_name| -> Check<()> {
        leaf(offset, offset_name, &["x", "y"])?;
        let origin = |key| offset.get(key).and_then(|s| s.parse::<i64>().ok()) == Some(0);
        if !origin("x") || !origin("y") || extent(size, size_name)? != outer {
            return Err("ellipse transform must be at the origin and match wp:extent".into());
        }
        Ok(())
    };
    if group {
        let [offset, size, child_offset, child_size] = exact(node)?;
        identity(offset, size, "a:off", "a:ext")?;
        identity(child_offset, child_size, "a:chOff", "a:chExt")
    } else {
        let [offset, size] = exact(node)?;
        identity(offset, size, "a:off", "a:ext")
    }
}

#[cfg(test)]
mod tests {
    use super::super::{inline_data, verify_shape};
    use super::*;
    use crate::{
        Document, Paragraph, Section, ShapeGeometry, ShapeProperties, ShapeRun,
        editor::ImportedDocument, ooxml::WordParts,
    };

    #[test]
    fn measures_the_catalog_shape_declaration() {
        let shape = ShapeRun::new(
            ShapeProperties::default()
                .with_width(40.)
                .with_height(24.)
                .with_geometry(ShapeGeometry::Ellipse)
                .with_fill([32, 144, 80]),
        );
        let doc = Document::new(vec![
            Section::new(vec![Paragraph::from_children(vec![shape.into()]).into()]).into(),
        ]);
        let bytes = futures::executor::block_on(doc.resolve())
            .unwrap()
            .to_docx()
            .unwrap();
        let imported = ImportedDocument::open(&bytes).unwrap();
        let root = imported.package.word(&imported.main).unwrap();
        let block = root.child("w:body").unwrap().child("w:p").unwrap();
        let data = inline_data(block).unwrap();
        assert_eq!(
            measure(data.graphic_data, data.extent).unwrap(),
            MeasuredEllipse {
                width: 2560,
                height: 1536,
                rgb: 0x209050
            }
        );
    }

    #[test]
    fn measures_one_unit_spill_and_recolor_controls_without_admitting_paint() {
        for (bytes, height, rgb) in [
            (
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../rocx-layout/tests/fixtures/physical-inline-ellipse-fit.docx"
                ))
                .as_slice(),
                1538,
                0x209050,
            ),
            (
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../rocx-layout/tests/fixtures/physical-inline-ellipse-spill.docx"
                ))
                .as_slice(),
                1539,
                0x209050,
            ),
            (
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../rocx-layout/tests/fixtures/physical-inline-ellipse-recolor.docx"
                ))
                .as_slice(),
                1538,
                0xB04070,
            ),
        ] {
            let doc = ImportedDocument::open(bytes).unwrap();
            let root = doc.package.word(&doc.main).unwrap();
            let block = root.child("w:body").unwrap().elements().nth(1).unwrap();
            let raw = inline_data(block).unwrap();
            let ellipse = measure(raw.graphic_data, raw.extent).unwrap();
            assert_eq!(
                ellipse,
                MeasuredEllipse {
                    width: 2560,
                    height,
                    rgb
                }
            );
            assert_eq!(
                verify_shape(block, 1).err().unwrap(),
                ellipse.unsupported_paint()
            );
        }
    }

    #[test]
    fn rejects_other_geometry_layout_formatting_and_unpaintable_extents() {
        let doc = ImportedDocument::open(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../rocx-layout/tests/fixtures/physical-inline-ellipse.docx"
        )))
        .unwrap();
        let source = std::str::from_utf8(&doc.package.parts[&doc.main]).unwrap();
        for (needle, replacement, expected) in [
            ("wp:inline", "wp:anchor", "expected wp:inline"),
            (
                "<w:r><w:drawing ",
                "<w:r><w:t>Mixed</w:t><w:drawing ",
                "children in w:r",
            ),
            ("a:chOff x=\"0\"", "a:chOff x=\"1\"", "match wp:extent"),
            (
                "a:chExt cx=\"508000\"",
                "a:chExt cx=\"508001\"",
                "match wp:extent",
            ),
            ("<a:xfrm>", "<a:xfrm rot=\"1\">", "a:xfrm attribute"),
            (
                "prst=\"ellipse\"",
                "prst=\"rect\"",
                "requires ellipse geometry",
            ),
            (
                "<a:avLst/>",
                "<a:avLst><a:gd name=\"adj\" fmla=\"val 1\"/></a:avLst>",
                "content in a:avLst",
            ),
            ("val=\"209050\"", "val=\"+20905\"", "six-digit RGB"),
            (
                "<a:srgbClr val=\"209050\"/>",
                "<a:srgbClr val=\"209050\"><a:alpha val=\"50000\"/></a:srgbClr>",
                "content in a:srgbClr",
            ),
            (
                "</a:spPr>",
                "<a:ln w=\"12700\"/></a:spPr>",
                "children in a:spPr",
            ),
            ("</a:sp>", "<a:txSp/></a:sp>", "children in a:sp"),
            ("cx=\"508000\"", "cx=\"99\"", "positive layout range"),
            (
                "cx=\"508000\"",
                "cx=\"426141286400\"",
                "positive layout range",
            ),
        ] {
            assert!(source.contains(needle), "{needle}");
            let root = Node::parse(source.replace(needle, replacement).as_bytes()).unwrap();
            let block = root.child("w:body").unwrap().elements().nth(1).unwrap();
            let error = verify_shape(block, 1).err().expect("ellipse must not open");
            assert!(error.contains(expected), "{needle}: {error}");
        }
    }
}
