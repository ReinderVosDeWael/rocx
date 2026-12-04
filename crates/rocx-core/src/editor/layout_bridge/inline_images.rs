//! Guard standalone body drawings before reserving layout and exposing paint.

mod bmp;
mod ellipse;
mod floating_box;
mod gif;
mod labeled_shape;
mod tiff;
pub use labeled_shape::{ResolvedLabeledShape, ResolvedTextBox, ShapeOutlinePaint};

use std::{
    collections::{BTreeMap, BTreeSet},
    io::Cursor,
    sync::Arc,
};

use jpeg_decoder::{CodingProcess, Decoder, PixelFormat};

use super::{Children, ImportedDocument, PARAGRAPH_IDS, RUN_IDS, attrs, content};
use crate::{
    Diagnostic, Result, Rule, RunFormat,
    editor::{BodyBlock, ImportedInline, ImportedInlineNode},
    xml::Node,
};

const PICTURE: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
const CHART: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const CHART_REF: &str = "{http://schemas.openxmlformats.org/drawingml/2006/chart}chart";
const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_IMAGE_DIMENSION: u32 = 4096;
// Bound validation work even for distinct, highly compressed media parts.
const MAX_JPEG_PIXELS: usize = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Gif,
    Bmp,
    Tiff,
}

impl ImageFormat {
    pub fn mime_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Bmp => "image/bmp",
            Self::Tiff => "image/tiff",
        }
    }
}

/// A direct body image backed by the physical main part's embedded relationship.
#[derive(Debug)]
pub struct ResolvedBodyImage {
    pub body_index: usize,
    /// Declared extent in 1/64 point.
    pub width: i32,
    pub height: i32,
    pub part_name: Arc<str>,
    pub format: ImageFormat,
    pub bytes: Arc<[u8]>,
    /// Browser-compatible paint for the original TIFF part, if needed.
    pub paint_bmp: Option<Arc<[u8]>>,
    /// Insets in [left, top, right, bottom] order, in 1/1000 percent.
    pub crop: Option<[i32; 4]>,
    pub flip_horizontal: Option<bool>,
    pub flip_vertical: Option<bool>,
    /// Direct clockwise rotation in degrees, limited to right angles.
    pub rotation_degrees: Option<u16>,
}

/// A standalone solid ellipse, measured in 1/64 point.
#[derive(Debug)]
pub struct ResolvedBodyEllipse {
    pub body_index: usize,
    pub width: i32,
    pub height: i32,
    pub rgb: [u8; 3],
}

/// A direct workbook-free column chart with a validated own-part relationship.
#[derive(Debug)]
pub struct ResolvedBodyChart {
    pub body_index: usize,
    pub width: i32,
    pub height: i32,
    pub part_name: String,
    /// Ordered category labels and signed values in hundredths.
    pub series: Vec<(String, i32)>,
}

#[derive(Default)]
pub(super) struct ResolvedDrawings {
    pub(super) images: Vec<ResolvedBodyImage>,
    pub(super) ellipses: Vec<ResolvedBodyEllipse>,
    pub(super) charts: Vec<ResolvedBodyChart>,
    pub(super) labeled_shapes: Vec<ResolvedLabeledShape>,
    pub(super) text_boxes: Vec<ResolvedTextBox>,
}

enum DrawingSource<'a> {
    Picture {
        id: &'a str,
        crop: Option<[i32; 4]>,
        flips: [Option<bool>; 2],
        rotation: Option<i32>,
    },
    Ellipse(ellipse::MeasuredEllipse),
    Chart(&'a str),
    LabeledShape(labeled_shape::LabeledShapePaint),
    TextBox {
        lines: Vec<labeled_shape::TextBoxLine>,
        text: String,
        position: Option<[i32; 2]>,
    },
}

pub(super) struct GuardedDrawing<'a> {
    body_index: usize,
    width_emu: i64,
    height_emu: i64,
    doc_properties: &'a Node,
    hyperlink: Option<&'a Node>,
    source: DrawingSource<'a>,
}

type Check<T> = std::result::Result<T, String>;

pub(super) fn has_direct_drawing(paragraph: &Node) -> bool {
    fn drawing_run(node: &Node) -> bool {
        node.name == "w:r" && node.child("w:drawing").is_some()
    }
    paragraph.elements().any(|node| {
        drawing_run(node) || (node.name == "w:hyperlink" && node.elements().any(drawing_run))
    })
}

fn shape(node: &Node, name: &str, allowed: &[&str], children: Children) -> Check<()> {
    if node.name != name {
        return Err(format!("expected {name}, found {}", node.name));
    }
    attrs(node, allowed)?;
    content(node, children)
}

fn leaf(node: &Node, name: &str, allowed: &[&str]) -> Check<()> {
    shape(node, name, allowed, Children::Empty)
}

fn exact<const N: usize>(node: &Node) -> Check<[&Node; N]> {
    let mut children = node.elements();
    let mut items = [node; N];
    let error = || format!("expected exactly {N} children in {}", node.name);
    for item in &mut items {
        *item = children.next().ok_or_else(error)?;
    }
    if children.next().is_some() {
        return Err(error());
    }
    Ok(items)
}

fn without_empty_properties<'a>(node: &'a Node, properties: &str) -> Check<&'a Node> {
    match node.elements().next() {
        Some(props) if props.name == properties => {
            leaf(props, properties, &[])?;
            let [_, child] = exact(node)?;
            Ok(child)
        }
        _ => {
            let [child] = exact(node)?;
            Ok(child)
        }
    }
}

fn metadata(node: &Node, name: &str) -> Check<()> {
    leaf(node, name, &["id", "name", "descr", "title"])?;
    if node.get("id").and_then(|s| s.parse::<u32>().ok()).is_none() || node.get("name").is_none() {
        return Err(format!("{name} requires a numeric id and a name"));
    }
    Ok(())
}

fn extent(node: &Node, name: &str) -> Check<(i64, i64)> {
    leaf(node, name, &["cx", "cy"])?;
    let dimension = |attribute| {
        node.get(attribute)
            .and_then(|s| s.parse::<i64>().ok())
            .filter(|&emu| emu > 0)
            .ok_or_else(|| format!("{name} requires positive integer cx and cy"))
    };
    Ok((dimension("cx")?, dimension("cy")?))
}

struct InlineData<'a> {
    extent: (i64, i64),
    doc_properties: &'a Node,
    graphic_data: &'a Node,
    hyperlink: Option<&'a Node>,
    floating_position: Option<[i32; 2]>,
}

fn inline_data(paragraph: &Node) -> Check<InlineData<'_>> {
    shape(paragraph, "w:p", PARAGRAPH_IDS, Children::Elements)?;
    let child = without_empty_properties(paragraph, "w:pPr")?;
    let (run, hyperlink) = if child.name == "w:hyperlink" {
        super::hyperlinks::verify_target_shape(child)?;
        if child.get("r:id").is_none() {
            return Err("picture hyperlinks require an external target".into());
        }
        let [run] =
            exact(child).map_err(|_| "picture hyperlinks require exactly one drawing run")?;
        (run, Some(child))
    } else {
        (child, None)
    };
    shape(run, "w:r", RUN_IDS, Children::Elements)?;
    let drawing = without_empty_properties(run, "w:rPr")?;
    shape(drawing, "w:drawing", &[], Children::Elements)?;
    let [inline] = exact(drawing)?;
    let mut children = inline.elements();
    let text_box_anchor = inline.name == "wp:anchor"
        && inline
            .child("a:graphic")
            .and_then(|g| g.child("a:graphicData"))
            .filter(|data| data.get("uri") == Some(ellipse::CANVAS))
            .and_then(|data| data.elements().next())
            .is_some_and(|canvas| canvas.child("a:txSp").is_some());
    let floating_position = if text_box_anchor {
        if hyperlink.is_some() {
            return Err("linked floating text boxes are unsupported".into());
        }
        let simple = children.next().ok_or("missing wp:simplePos")?;
        let h = children.next().ok_or("missing wp:positionH")?;
        let v = children.next().ok_or("missing wp:positionV")?;
        Some(floating_box::position(inline, simple, h, v)?)
    } else {
        shape(inline, "wp:inline", &[], Children::Elements)?;
        None
    };
    let declared_extent = children.next().ok_or("missing wp:extent")?;
    let (width_emu, height_emu) = extent(declared_extent, "wp:extent")?;
    if floating_position.is_some() {
        leaf(
            children.next().ok_or("missing wp:wrapNone")?,
            "wp:wrapNone",
            &[],
        )?;
    }
    let doc_properties = children.next().ok_or("missing wp:docPr")?;
    metadata(doc_properties, "wp:docPr")?;
    let mut graphic = children.next().ok_or("missing a:graphic")?;
    if graphic.name == "wp:cNvGraphicFramePr" {
        shape(graphic, "wp:cNvGraphicFramePr", &[], Children::Elements)?;
        if graphic.elements().next().is_some() {
            let [lock] = exact(graphic)?;
            leaf(lock, "a:graphicFrameLocks", &["noChangeAspect"])?;
            if !matches!(
                lock.get("noChangeAspect"),
                None | Some("0" | "1" | "true" | "false")
            ) {
                return Err("invalid noChangeAspect".into());
            }
        }
        graphic = children.next().ok_or("missing a:graphic")?;
    }
    if children.next().is_some() {
        return Err("unsupported children in wp:inline".into());
    }
    shape(graphic, "a:graphic", &[], Children::Elements)?;
    let [data] = exact(graphic)?;
    shape(data, "a:graphicData", &["uri"], Children::Elements)?;
    Ok(InlineData {
        extent: (width_emu, height_emu),
        doc_properties,
        graphic_data: data,
        hyperlink,
        floating_position,
    })
}

pub(super) fn verify_shape(paragraph: &Node, body_index: usize) -> Check<GuardedDrawing<'_>> {
    let InlineData {
        extent: (width_emu, height_emu),
        doc_properties,
        graphic_data: data,
        hyperlink,
        floating_position,
    } = inline_data(paragraph)?;
    if data.get("uri") == Some(ellipse::CANVAS) {
        if hyperlink.is_some() {
            return Err("linked inline shapes are unsupported".into());
        }
        let outer = (width_emu, height_emu);
        let node = ellipse::canvas_shape(data, outer)?;
        let source = if node.name == "a:txSp" {
            let lines = labeled_shape::measure_box(node, outer)?;
            let text = lines
                .iter()
                .map(|line| line.text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            DrawingSource::TextBox {
                lines,
                text,
                position: floating_position,
            }
        } else if node.child("a:txSp").is_some() {
            DrawingSource::LabeledShape(labeled_shape::measure(node, outer)?)
        } else {
            DrawingSource::Ellipse(ellipse::measure(data, outer)?)
        };
        return Ok(GuardedDrawing {
            body_index,
            width_emu,
            height_emu,
            doc_properties,
            hyperlink,
            source,
        });
    }
    if data.get("uri") == Some(CHART) {
        if hyperlink.is_some() {
            return Err("linked inline charts are unsupported".into());
        }
        let [chart] = exact(data)?;
        leaf(chart, CHART_REF, &["r:id"])?;
        let id = chart
            .get("r:id")
            .filter(|id| !id.is_empty())
            .ok_or("inline chart requires an internal relationship")?;
        return Ok(GuardedDrawing {
            body_index,
            width_emu,
            height_emu,
            doc_properties,
            hyperlink,
            source: DrawingSource::Chart(id),
        });
    }
    if data.get("uri") != Some(PICTURE) {
        return Err("expected DrawingML picture data".into());
    }
    let [picture] = exact(data)?;
    shape(picture, "pic:pic", &[], Children::Elements)?;

    let [nonvisual, fill, props] = exact(picture)?;
    shape(nonvisual, "pic:nvPicPr", &[], Children::Elements)?;
    let [properties, picture_properties] = exact(nonvisual)?;
    metadata(properties, "pic:cNvPr")?;
    leaf(picture_properties, "pic:cNvPicPr", &[])?;

    shape(fill, "pic:blipFill", &[], Children::Elements)?;
    let mut children = fill.elements();
    let Some(blip) = children.next() else {
        return Err("expected a:blip followed by optional a:srcRect and a:stretch".into());
    };
    let next = children.next();
    let (crop, stretch) = if let Some(source) = next.filter(|node| node.name == "a:srcRect") {
        leaf(source, "a:srcRect", &["l", "t", "r", "b"])?;
        let edge = |name| {
            source
                .get(name)
                .unwrap_or("0")
                .parse::<i32>()
                .ok()
                .filter(|value| (0..100_000).contains(value))
                .ok_or("picture crop requires nonnegative integer insets below 100 percent")
        };
        let crop = [edge("l")?, edge("t")?, edge("r")?, edge("b")?];
        if crop[0] + crop[2] >= 100_000 || crop[1] + crop[3] >= 100_000 {
            return Err("picture crop requires a nonempty source rectangle".into());
        }
        (Some(crop), children.next())
    } else {
        (None, next)
    };
    let (Some(stretch), None) = (stretch, children.next()) else {
        return Err("expected a:blip followed by optional a:srcRect and a:stretch".into());
    };
    leaf(blip, "a:blip", &["r:embed"])?;
    let relationship_id = blip
        .get("r:embed")
        .filter(|id| !id.is_empty())
        .ok_or("a:blip requires a nonempty r:embed")?;
    shape(stretch, "a:stretch", &[], Children::Elements)?;
    let [fill_rect] = exact(stretch)?;
    leaf(fill_rect, "a:fillRect", &[])?;

    shape(props, "pic:spPr", &[], Children::Elements)?;
    let [transform, geometry] = exact(props)?;
    shape(
        transform,
        "a:xfrm",
        &["flipH", "flipV", "rot"],
        Children::Elements,
    )?;
    let flag = |name| -> Check<Option<bool>> {
        match transform.get(name) {
            None => Ok(None),
            Some("1" | "true") => Ok(Some(true)),
            Some("0" | "false") => Ok(Some(false)),
            _ => Err(format!("picture {name} requires a boolean value")),
        }
    };
    let flips = [flag("flipH")?, flag("flipV")?];
    if crop.is_some() && flips.contains(&Some(true)) {
        return Err("combined picture crop and flip are unsupported".into());
    }
    let rotation = transform
        .get("rot")
        .map(|angle| {
            angle
                .parse::<i32>()
                .ok()
                .filter(|angle| matches!(angle, 0 | 5_400_000 | 10_800_000 | 16_200_000))
                .ok_or("picture rotation requires a direct right angle from 0 to 270 degrees")
        })
        .transpose()?;
    if rotation.is_some_and(|angle| angle != 0) {
        if width_emu != height_emu {
            return Err("picture rotation requires a square extent".into());
        }
        if crop.is_some() || flips.contains(&Some(true)) {
            return Err("combined picture rotation and crop or flip are unsupported".into());
        }
    }
    let [offset, intrinsic_extent] = exact(transform)?;
    leaf(offset, "a:off", &["x", "y"])?;
    let origin = |key| offset.get(key).and_then(|s| s.parse::<i64>().ok()) == Some(0);
    if !origin("x") || !origin("y") || extent(intrinsic_extent, "a:ext")? != (width_emu, height_emu)
    {
        return Err("picture transform must be at the origin and match wp:extent".into());
    }
    shape(geometry, "a:prstGeom", &["prst"], Children::Elements)?;
    if geometry.get("prst") != Some("rect") {
        return Err("picture geometry must be rectangular".into());
    }
    if geometry.elements().next().is_some() {
        let [adjustments] = exact(geometry)?;
        leaf(adjustments, "a:avLst", &[])?;
    }

    Ok(GuardedDrawing {
        body_index,
        width_emu,
        height_emu,
        doc_properties,
        hyperlink,
        source: DrawingSource::Picture {
            id: relationship_id,
            crop,
            flips,
            rotation,
        },
    })
}

impl GuardedDrawing<'_> {
    fn verify_typed(&self, doc: &ImportedDocument) -> Check<()> {
        let (kind, relationship, geometry, crop, flips, rotation, diagnostic) = match &self.source {
            DrawingSource::Picture {
                id,
                crop,
                flips,
                rotation,
            } => (
                "image",
                Some(*id),
                None,
                *crop,
                *flips,
                *rotation,
                "raw and typed inline image projections differ",
            ),
            DrawingSource::Ellipse(_) => (
                "shape",
                None,
                Some("ellipse"),
                None,
                [None, None],
                None,
                "raw and typed inline ellipse projections differ",
            ),
            DrawingSource::Chart(id) => (
                "chart",
                Some(*id),
                None,
                None,
                [None, None],
                None,
                "raw and typed inline chart projections differ",
            ),
            DrawingSource::LabeledShape(paint) => (
                "shape",
                None,
                Some(paint.geometry),
                None,
                [None, None],
                None,
                "raw and typed labeled shape projections differ",
            ),
            DrawingSource::TextBox { .. } => (
                "shape",
                None,
                Some("textBox"),
                None,
                [None, None],
                None,
                "raw and typed text box projections differ",
            ),
        };
        let mismatch = || diagnostic.to_owned();
        let Some(BodyBlock::Paragraph(paragraph)) = doc.body().get(self.body_index) else {
            return Err(mismatch());
        };
        let run = match (paragraph.inline_structure.as_slice(), self.hyperlink) {
            ([ImportedInlineNode::Run(run)], None) => run,
            ([ImportedInlineNode::Hyperlink(link)], Some(raw))
                if link.relationship_id.as_deref() == raw.get("r:id")
                    && link.history_xml.as_deref() == raw.get("w:history")
                    && link.bookmark.is_none()
                    && link.tooltip.is_none() =>
            {
                let [ImportedInlineNode::Run(run)] = link.children.as_slice() else {
                    return Err(mismatch());
                };
                run
            }
            _ => return Err(mismatch()),
        };
        let drawing = run.drawing.as_deref().ok_or_else(mismatch)?;
        let is_drawing = |items: &[ImportedInline]| matches!(items, [ImportedInline::Opaque(name)] if name == "w:drawing");
        let shape_text = match &self.source {
            DrawingSource::LabeledShape(paint) => Some(paint.text.as_str()),
            DrawingSource::TextBox { text, .. } => Some(text.as_str()),
            _ => None,
        };
        let placement = if matches!(
            &self.source,
            DrawingSource::TextBox {
                position: Some(_),
                ..
            }
        ) {
            "floating"
        } else {
            "inline"
        };
        if !paragraph.text.is_empty()
            || !is_drawing(&paragraph.inline_items)
            || !paragraph.layout.is_empty()
            || paragraph.mark_revision.is_some()
            || !paragraph.flags.is_empty()
            || !is_drawing(&run.items)
            || run.has_opaque_formatting
            || run.property_revision.is_some()
            || run.format != RunFormat::default()
            || drawing.kind != kind
            || drawing.placement != placement
            || drawing.relationship_id.as_deref() != relationship
            || drawing.width_emu != Some(self.width_emu)
            || drawing.height_emu != Some(self.height_emu)
            || drawing.name.as_deref() != self.doc_properties.get("name")
            || drawing.title.as_deref() != self.doc_properties.get("title")
            || drawing.description.as_deref() != self.doc_properties.get("descr")
            || drawing.geometry.as_deref() != geometry
            || drawing.shape_text.as_deref() != shape_text
            || drawing.crop != crop
            || drawing.rotation != rotation
            || [drawing.flip_horizontal, drawing.flip_vertical] != flips
        {
            return Err(mismatch());
        }
        Ok(())
    }
}

fn layout_extent(emu: i64, drawing: &str) -> Check<i32> {
    emu.checked_mul(64)
        .and_then(|scaled| scaled.checked_add(6350))
        .and_then(|rounded| i32::try_from(rounded / 12700).ok())
        .filter(|&value| value > 0)
        .ok_or_else(|| format!("{drawing} extent is outside the positive layout range"))
}

fn verify_png(bytes: &[u8]) -> Check<()> {
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err("PNG exceeds the image byte limit".into());
    }
    // Read only the mandatory first chunk. Rendering/decoding is separate.
    if bytes.len() < 33 || !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        return Err("expected a PNG signature and IHDR chunk".into());
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    if !(1..=MAX_IMAGE_DIMENSION).contains(&width) || !(1..=MAX_IMAGE_DIMENSION).contains(&height) {
        return Err("PNG dimensions exceed the supported pixel range".into());
    }
    Ok(())
}

fn verify_jpeg(bytes: &[u8], pixels_left: &mut usize) -> Check<()> {
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err("JPEG exceeds the image byte limit".into());
    }
    let invalid = |_| "invalid JPEG data".to_owned();
    let mut source = Cursor::new(bytes);
    let mut decoder = Decoder::new(&mut source);
    decoder.read_info().map_err(invalid)?;
    let info = decoder.info().ok_or("invalid JPEG data")?;
    if !matches!(info.pixel_format, PixelFormat::L8 | PixelFormat::RGB24)
        || info.coding_process != CodingProcess::DctSequential
    {
        return Err("JPEG requires a sequential grayscale or RGB frame".into());
    }
    if [info.width, info.height]
        .into_iter()
        .any(|n| !(1..=MAX_IMAGE_DIMENSION).contains(&u32::from(n)))
    {
        return Err("JPEG dimensions exceed the supported pixel range".into());
    }
    let pixels = usize::from(info.width) * usize::from(info.height);
    *pixels_left = pixels_left
        .checked_sub(pixels)
        .ok_or("embedded JPEGs exceed the total pixel budget")?;
    decoder.set_max_decoding_buffer_size(pixels * info.pixel_format.pixel_bytes());
    // Validate the scan as well as the header. Paint uses the untouched original
    // media, not these decoded pixels.
    decoder.decode().map_err(invalid)?;
    drop(decoder);
    if source.position() != bytes.len() as u64 || !bytes.ends_with(b"\xff\xd9") {
        return Err("invalid JPEG data: expected a final EOI marker".into());
    }
    Ok(())
}

type Asset = (Arc<str>, ImageFormat, Arc<[u8]>, Option<Arc<[u8]>>);

pub(super) fn resolve(
    doc: &ImportedDocument,
    images: Vec<GuardedDrawing<'_>>,
) -> Result<ResolvedDrawings> {
    if images.is_empty() {
        return Ok(ResolvedDrawings::default());
    }
    let ids: BTreeSet<_> = doc
        .package
        .relationships(&doc.main, "image")?
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    let mut assets = BTreeMap::<String, Asset>::new();
    let mut jpeg_pixels_left = MAX_JPEG_PIXELS;
    let mut gif_pixels_left = gif::MAX_GIF_PIXELS;
    let mut tiff_paint_bytes_left = MAX_IMAGE_BYTES;
    let mut ellipses = Vec::new();
    let mut charts = Vec::new();
    let mut labeled_shapes = Vec::new();
    let mut text_boxes = Vec::new();
    let images = images
        .into_iter()
        .map(|image| {
            let error = |message| {
                Diagnostic::new(Rule::UnsupportedProfile, message)
                    .at(format!("body block {}", image.body_index))
            };
            image.verify_typed(doc).map_err(error)?;
            let (id, crop, [flip_horizontal, flip_vertical], rotation) = match image.source {
                DrawingSource::Picture { id, crop, flips, rotation } => (id, crop, flips, rotation),
                DrawingSource::Ellipse(measured) => {
                    let [_, r, g, b] = measured.rgb.to_be_bytes();
                    ellipses.push(ResolvedBodyEllipse {
                        body_index: image.body_index, width: measured.width, height: measured.height, rgb: [r, g, b],
                    });
                    return Ok(None);
                }
                DrawingSource::Chart(id) => {
                    if charts.len() == 32 {
                        return Err(error("too many inline charts".into()).into());
                    }
                    let width = layout_extent(image.width_emu, "chart").map_err(error)?;
                    let height = layout_extent(image.height_emu, "chart").map_err(error)?;
                    let (part_name, series) = crate::editor::objects::chart::layout_series(doc, id)
                        .map_err(|e| error(e.to_string()))?;
                    charts.push(ResolvedBodyChart { body_index: image.body_index, width, height, part_name, series });
                    return Ok(None);
                }
                DrawingSource::LabeledShape(paint) => {
                    if labeled_shapes.len() == 64 {
                        return Err(error("too many labeled shapes".into()).into());
                    }
                    let width = layout_extent(image.width_emu, "labeled shape").map_err(error)?;
                    let height = layout_extent(image.height_emu, "labeled shape").map_err(error)?;
                    labeled_shapes.push(ResolvedLabeledShape { body_index: image.body_index, width, height, paint });
                    return Ok(None);
                }
                DrawingSource::TextBox { lines, position, .. } => {
                    if text_boxes.len() == 64 {
                        return Err(error("too many text boxes".into()).into());
                    }
                    let width = layout_extent(image.width_emu, "text box").map_err(error)?;
                    let height = layout_extent(image.height_emu, "text box").map_err(error)?;
                    text_boxes.push(ResolvedTextBox { body_index: image.body_index, width, height, lines, position });
                    return Ok(None);
                }
            };
            let width = layout_extent(image.width_emu, "image").map_err(error)?;
            let height = layout_extent(image.height_emu, "image").map_err(error)?;
            if !ids.contains(id) {
                return Err(error(format!("missing image relationship {id:?}")).into());
            }
            let (_, part) = doc
                .package
                .related(&doc.main, &format!("#{id}"))
                .map_err(|_| {
                    error(format!(
                        "image relationship {id:?} must select internal media"
                    ))
                })?
                .ok_or_else(|| error(format!("missing image relationship {id:?}")))?;
            let (part_name, format, bytes, paint_bmp) = if let Some(asset) = assets.get(&part) {
                asset.clone()
            } else {
                let mime = doc.package.content_type_for(&part)?;
                let format = [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::Gif, ImageFormat::Bmp, ImageFormat::Tiff]
                    .into_iter()
                    .find(|format| {
                        mime.as_ref()
                            .is_some_and(|mime| mime.eq_ignore_ascii_case(format.mime_type()))
                    })
                    .ok_or_else(|| {
                        error("embedded image requires image/png, image/jpeg, image/gif, image/bmp or image/tiff content type".into())
                    })?;
                let bytes = doc
                    .package
                    .parts
                    .get(&part)
                    .ok_or_else(|| error(format!("missing embedded image part {part:?}")))?;
                let paint_bmp = match format {
                    ImageFormat::Png => verify_png(bytes).map(|()| None),
                    ImageFormat::Jpeg => verify_jpeg(bytes, &mut jpeg_pixels_left).map(|()| None),
                    ImageFormat::Gif => gif::verify(bytes, &mut gif_pixels_left).map(|()| None),
                    ImageFormat::Bmp => bmp::verify(bytes).map(|()| None),
                    ImageFormat::Tiff => tiff::paint(bytes, &mut tiff_paint_bytes_left)
                        .map(|bmp| Some(Arc::from(bmp)))
                        .map_err(str::to_owned),
                }
                .map_err(error)?;
                let asset = (Arc::from(part.as_str()), format, Arc::clone(bytes), paint_bmp);
                assets.insert(part, asset.clone());
                asset
            };
            Ok(Some(ResolvedBodyImage {
                body_index: image.body_index,
                width,
                height,
                part_name,
                format,
                bytes,
                paint_bmp,
                crop,
                flip_horizontal,
                flip_vertical,
                rotation_degrees: rotation.map(|angle| u16::try_from(angle / 60_000).expect("guarded angle")),
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(ResolvedDrawings {
        images: images.into_iter().flatten().collect(),
        ellipses,
        charts,
        labeled_shapes,
        text_boxes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        editor::layout_bridge::{Profile, paragraph, resolve_sectioned_table_flow},
        ooxml::WordParts,
        opc::PackagePlan,
    };

    const MAIN_RELS: &str = "word/_rels/document.xml.rels";
    const PNG: &str = "word/media/image1.png";
    const JPEG: &[u8] = include_bytes!("../../../tests/fixtures/images/sample.jpg");

    #[test]
    fn resolves_the_authored_gif_picture_at_its_explicit_extent() {
        use crate::{Document, ImageRun, ImageTransformation, Paragraph, Section};

        let media = include_bytes!("../../../tests/fixtures/images/sample.gif");
        let image = ImageRun::new(media.to_vec()).with_transformation(Some(
            ImageTransformation::default()
                .with_width(40.)
                .with_height(34.),
        ));
        let paragraph = Paragraph::from_children(vec![image.into()]);
        let document = Document::new(vec![Section::new(vec![paragraph.into()]).into()]);
        let bytes = futures::executor::block_on(document.resolve())
            .unwrap()
            .to_docx()
            .unwrap();
        let imported = ImportedDocument::open(&bytes).unwrap();
        let main = imported.package.word(&imported.main).unwrap();
        let picture = main.child("w:body").unwrap().child("w:p").unwrap();
        let images = resolve(&imported, vec![verify_shape(picture, 0).unwrap()])
            .unwrap()
            .images;
        let [image] = images.as_slice() else {
            panic!("expected one authored GIF");
        };
        assert_eq!(image.format, ImageFormat::Gif);
        assert_eq!((image.width, image.height), (2560, 2176));
        assert_eq!(image.bytes.as_ref(), media);
    }

    #[test]
    fn jpeg_checks_format_and_pixel_budgets_before_decoding() {
        let mut pixels_left = 24 * 12;
        verify_jpeg(JPEG, &mut pixels_left).unwrap();
        assert_eq!(pixels_left, 0);
        assert!(
            verify_jpeg(JPEG, &mut pixels_left)
                .unwrap_err()
                .contains("total pixel budget")
        );
        assert!(
            verify_jpeg(&vec![0; MAX_IMAGE_BYTES + 1], &mut pixels_left)
                .unwrap_err()
                .contains("byte limit")
        );
        let frame = JPEG.windows(2).position(|b| b == b"\xff\xc0").unwrap();
        let mut modified = JPEG.to_vec();
        modified[frame + 5..frame + 7].copy_from_slice(&4097_u16.to_be_bytes());
        assert!(
            verify_jpeg(&modified, &mut pixels_left)
                .unwrap_err()
                .contains("pixel range")
        );
        modified[frame + 1] = 0xc2;
        assert!(
            verify_jpeg(&modified, &mut pixels_left)
                .unwrap_err()
                .contains("sequential")
        );
        modified = JPEG.to_vec();
        modified.extend_from_slice(b"\xff\xd9");
        assert!(
            verify_jpeg(&modified, &mut (24 * 12))
                .unwrap_err()
                .contains("final EOI")
        );
    }

    fn fixture() -> ImportedDocument {
        let doc = ImportedDocument::open(include_bytes!("../../../assets/default.docx")).unwrap();
        let mut package = doc.package;
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x02\0\0\0\x02\
            \x08\x06\0\0\0\x72\xb6\x0d\x24\0\0\0\x16IDAT\x78\xda\x63\xf8\xcf\xc0\xf0\x1f\
            \x08\x1b\x18\x80\x34\x10\x30\x30\0\0\x41\xd5\x07\x7a\x73\xf4\x8b\x83\
            \0\0\0\0IEND\xae\x42\x60\x82";
        package.parts.insert(PNG.into(), Arc::from(&png[..]));
        package.content_type(PNG, "image/png").unwrap();
        let id = package
            .relation(&doc.main, "image", "media/image1.png")
            .unwrap();
        let main = format!(
            r#"<w:document xmlns:w="{}" xmlns:r="{}" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
               xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="{PICTURE}">
            <w:body><w:p/><w:p><w:r><w:drawing><wp:inline><wp:extent cx="508000" cy="431800"/>
            <wp:docPr id="1" name="Picture 1"/><wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect="1"/></wp:cNvGraphicFramePr>
            <a:graphic><a:graphicData uri="{PICTURE}"><pic:pic><pic:nvPicPr><pic:cNvPr id="0" name="image.png"/>
            <pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="{id}"/><a:stretch><a:fillRect/></a:stretch>
            </pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="508000" cy="431800"/></a:xfrm>
            <a:prstGeom prst="rect"/></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>
            <w:sectPr/></w:body></w:document>"#,
            crate::xml::W,
            crate::xml::R,
        );
        let styles = format!(
            r#"<w:styles xmlns:w="{}"><w:style w:type="paragraph" w:default="1" w:styleId="Normal">
                <w:rPr><w:sz w:val="24"/></w:rPr></w:style></w:styles>"#,
            crate::xml::W,
        );
        package
            .put(&doc.main, Node::parse(main.as_bytes()).unwrap())
            .unwrap();
        package
            .put("word/styles.xml", Node::parse(styles.as_bytes()).unwrap())
            .unwrap();
        reopen(package)
    }

    fn reopen(package: crate::opc::Package) -> ImportedDocument {
        let bytes = PackagePlan::new(package).unwrap().to_bytes().unwrap();
        ImportedDocument::open(&bytes).unwrap()
    }

    fn assert_rejected(document: &ImportedDocument, expected: &str) {
        let message = resolve_sectioned_table_flow(document, 640)
            .unwrap_err()
            .to_string();
        assert!(message.contains(expected), "{message}");
    }

    #[test]
    fn rejects_ineligible_drawing_markup_even_when_the_typed_occurrence_exists() {
        let doc = fixture();
        let root = doc.package.word(&doc.main).unwrap();
        let block = root.child("w:body").unwrap().elements().nth(1).unwrap();
        let guarded = verify_shape(block, 1).unwrap();
        guarded.verify_typed(&doc).unwrap();
        let source = std::str::from_utf8(&doc.package.parts[&doc.main]).unwrap();
        for (needle, replacement, expected) in [
            (
                "<wp:inline>",
                "<wp:inline distT=\"1\">",
                "wp:inline attribute",
            ),
            ("wp:inline", "wp:anchor", "expected wp:inline"),
            (
                "<w:drawing>",
                "<w:t>mixed</w:t><w:drawing>",
                "children in w:r",
            ),
            (
                "<w:drawing>",
                "<w:rPr><w:b/></w:rPr><w:drawing>",
                "content in w:rPr",
            ),
            (
                "<w:r><w:drawing>",
                "<w:pPr><w:jc w:val=\"right\"/></w:pPr><w:r><w:drawing>",
                "content in w:pPr",
            ),
            (
                "<a:stretch>",
                "<a:srcRect l=\"50000\" r=\"50000\"/><a:stretch>",
                "requires a nonempty source rectangle",
            ),
            ("<a:xfrm>", "<a:xfrm rot=\"1\">", "direct right angle"),
            (
                "<a:ext cx=\"508000\"",
                "<a:ext cx=\"507999\"",
                "match wp:extent",
            ),
            ("<a:off x=\"0\"", "<a:off x=\"10\"", "at the origin"),
            (
                "<a:fillRect/>",
                "<a:fillRect l=\"1\"/>",
                "a:fillRect attribute",
            ),
            (
                "<a:blip ",
                "<a:blip r:link=\"rIdOther\" ",
                "a:blip attribute",
            ),
            ("<a:blip ", "<a:blip cstate=\"none\" ", "a:blip attribute"),
            (
                "<pic:spPr>",
                "<pic:spPr><a:effectLst/>",
                "children in pic:spPr",
            ),
            (
                "<a:prstGeom prst=\"rect\"",
                "<a:prstGeom prst=\"ellipse\"",
                "rectangular",
            ),
        ] {
            assert!(source.contains(needle), "{needle}");
            let mut package = doc.package.clone();
            let modified = Node::parse(source.replace(needle, replacement).as_bytes()).unwrap();
            package.put(&doc.main, modified).unwrap();
            assert_rejected(&reopen(package), expected);
        }
        for profile in [
            Profile::Plain,
            Profile::Direct,
            Profile::FontSizes,
            Profile::SectionedFontSizes,
            Profile::CellFontSizes,
            Profile::StoryFontSizes,
        ] {
            assert!(paragraph(block, profile).is_err());
        }
        assert!(verify_shape(block, 0).unwrap().verify_typed(&doc).is_err());
    }

    #[test]
    fn selects_embedded_media_from_the_relocated_main_and_checks_type_and_bounds() {
        let doc = fixture();
        let mut package = doc.package;
        let relocated = "word/relocated.xml";
        let relocated_rels = "word/_rels/relocated.xml.rels";
        let main = package.word(&doc.main).unwrap();
        package.put(relocated, main).unwrap();
        let mime = package.content_type_for(&doc.main).unwrap().unwrap();
        package.content_type(relocated, &mime).unwrap();
        let mut root_rels = package.xml("_rels/.rels").unwrap();
        root_rels
            .elements_mut()
            .find(|rel| rel.get("Target") == Some(&doc.main))
            .unwrap()
            .set("Target", relocated);
        package.put("_rels/.rels", root_rels).unwrap();
        assert_rejected(&reopen(package.clone()), "missing image relationship");

        let mut relationships = package.xml(MAIN_RELS).unwrap();
        let alternate = "word/media/selected.png";
        let png = package.parts[PNG].clone();
        package.parts.insert(alternate.into(), png.clone());
        package.content_type(alternate, "image/png").unwrap();
        let image = |node: &Node| node.get("Target") == Some("media/image1.png");
        relationships
            .elements_mut()
            .find(|node| image(node))
            .unwrap()
            .set("Target", "media/selected.png");
        package.put(relocated_rels, relationships.clone()).unwrap();
        let flow = resolve_sectioned_table_flow(&reopen(package.clone()), 640).unwrap();
        assert_eq!(flow.images[0].part_name.as_ref(), alternate);
        assert_eq!(flow.images[0].format, ImageFormat::Png);
        assert_eq!(flow.images[0].bytes, png);

        let mut wrong_kind = relationships.clone();
        wrong_kind
            .elements_mut()
            .find(|rel| rel.get("Target") == Some("media/selected.png"))
            .unwrap()
            .set("Type", "https://example.test/not-image");
        let mut modified = package.clone();
        modified.put(relocated_rels, wrong_kind).unwrap();
        assert_rejected(&reopen(modified), "missing image relationship");

        let selected = relationships
            .elements_mut()
            .find(|rel| rel.get("Target") == Some("media/selected.png"))
            .unwrap();
        selected.set("Target", "https://example.test/external.png");
        selected.set("TargetMode", "External");
        let mut external = package.clone();
        external.put(relocated_rels, relationships).unwrap();
        assert_rejected(&reopen(external), "must select internal media");

        let mut wrong_type = package.clone();
        wrong_type.content_type(alternate, "image/webp").unwrap();
        assert_rejected(
            &reopen(wrong_type),
            "requires image/png, image/jpeg, image/gif, image/bmp or image/tiff",
        );

        let mut png_as_jpeg = package.clone();
        png_as_jpeg.content_type(alternate, "image/jpeg").unwrap();
        assert_rejected(&reopen(png_as_jpeg), "invalid JPEG data");

        // The declared content type and actual bytes, not the part suffix,
        // determine how this image is validated and painted.
        let mut jpeg_with_png_name = package.clone();
        jpeg_with_png_name
            .content_type(alternate, "image/jpeg")
            .unwrap();
        jpeg_with_png_name
            .parts
            .insert(alternate.into(), Arc::from(JPEG));
        let flow = resolve_sectioned_table_flow(&reopen(jpeg_with_png_name), 640).unwrap();
        assert_eq!(flow.images[0].format, ImageFormat::Jpeg);
        assert_eq!(flow.images[0].bytes.as_ref(), JPEG);

        let mut wrong_signature = package.clone();
        wrong_signature
            .parts
            .insert(alternate.into(), Arc::from(&b"not PNG"[..]));
        assert_rejected(&reopen(wrong_signature), "PNG signature");

        for invalid_width in [0, MAX_IMAGE_DIMENSION + 1] {
            let mut payload = png.to_vec();
            payload[16..20].copy_from_slice(&invalid_width.to_be_bytes());
            let mut oversized = package.clone();
            oversized.parts.insert(alternate.into(), payload.into());
            assert_rejected(&reopen(oversized), "supported pixel range");
        }
        assert!(
            verify_png(&vec![0; MAX_IMAGE_BYTES + 1])
                .unwrap_err()
                .contains("byte limit")
        );
    }

    #[test]
    fn refuses_active_normal_and_default_character_formatting() {
        let doc = fixture();
        let styles_path = "word/styles.xml";
        let source = std::str::from_utf8(&doc.package.parts[styles_path]).unwrap();
        for (needle, replacement, expected) in [
            ("Normal", "CustomDefault", "default Normal style"),
            ("<w:rPr>", "<w:pPr><w:keepNext/></w:pPr><w:rPr>", "w:pPr"),
            (
                "<w:rPr>",
                "<w:basedOn w:val=\"Base\"/><w:rPr>",
                "base style for Normal",
            ),
            (
                "</w:styles>",
                "<w:style w:type=\"character\" w:default=\"1\" w:styleId=\"DefaultParagraphFont\">\
                 <w:rPr><w:vanish/></w:rPr></w:style></w:styles>",
                "w:rPr",
            ),
        ] {
            assert!(source.contains(needle), "{needle}");
            let mut package = doc.package.clone();
            let styles = Node::parse(source.replace(needle, replacement).as_bytes()).unwrap();
            package.put(styles_path, styles).unwrap();
            assert_rejected(&reopen(package), expected);
        }
    }

    #[test]
    fn image_extent_rounds_and_rejects_zero_and_overflow() {
        assert_eq!(layout_extent(12700, "image").unwrap(), 64);
        assert_eq!(layout_extent(198, "image").unwrap(), 1);
        assert_eq!(layout_extent(298, "image").unwrap(), 2);
        for invalid in [0, 99, i64::MAX, 426_141_286_400] {
            assert!(layout_extent(invalid, "image").is_err(), "{invalid}");
        }
    }
}
