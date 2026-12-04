//! Experimental page-ink painter. Consumes physical layout; never lays out text.

use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    fmt::{self, Write as _},
    sync::Arc,
};

use base64::{display::Base64Display, engine::general_purpose::STANDARD};
use rocx_layout::{
    Glyph, GlyphColorSpan, ImagePlacement, LayoutSession, Line, PageBorderPaint, PageBorderSide,
    PageBorderStyle, PhysicalSnapshot, Row, StoryGeometry, StoryKind, TableRow, outline,
};
use ttf_parser::{Face, Tag, head::IndexToLocationFormat};

/// A page feature outside the body-ink profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Header,
    Footer,
    ListLabels,
    Tables,
    Images,
    Footnotes,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenderError {
    PageOutOfRange { page: usize },
    InvalidPageGeometry { page: usize },
    ForeignSnapshot,
    UnsupportedLayer { page: usize, layer: Layer },
    MissingFace { slot: u8 },
    UnsupportedFace { slot: u8 },
    InvalidGlyph { slot: u8, glyph: u32 },
    MissingImage { page: usize, body_index: usize },
}

impl RenderError {
    /// Machine-readable category, also exposed as the Wasm error's name.
    pub fn code(&self) -> &'static str {
        match self {
            Self::PageOutOfRange { .. } => "PageOutOfRange",
            Self::InvalidPageGeometry { .. } => "InvalidPageGeometry",
            Self::ForeignSnapshot => "ForeignSnapshot",
            Self::UnsupportedLayer { .. } => "UnsupportedLayer",
            Self::MissingFace { .. } => "MissingFace",
            Self::UnsupportedFace { .. } => "UnsupportedFace",
            Self::InvalidGlyph { .. } => "InvalidGlyph",
            Self::MissingImage { .. } => "MissingImage",
        }
    }
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PageOutOfRange { page } => write!(f, "physical page {page} is out of range"),
            Self::InvalidPageGeometry { page } => write!(f, "invalid geometry for page {page}"),
            Self::ForeignSnapshot => write!(f, "snapshot belongs to another layout session"),
            Self::UnsupportedLayer { page, layer } => {
                write!(f, "unsupported {layer:?} on page {page}")
            }
            Self::MissingFace { slot } => write!(f, "missing font face in slot {slot}"),
            Self::UnsupportedFace { slot } => write!(f, "unsupported font face in slot {slot}"),
            Self::InvalidGlyph { slot, glyph } => {
                write!(f, "invalid glyph {glyph} in face slot {slot}")
            }
            Self::MissingImage { page, body_index } => {
                write!(
                    f,
                    "missing embedded image at body block {body_index} on page {page}"
                )
            }
        }
    }
}

impl std::error::Error for RenderError {}

#[derive(Default)]
struct FaceCache {
    bytes: Option<Arc<[u8]>>,
    // Unscaled paths; size and position are deliberately not part of the key.
    outlines: BTreeMap<u16, Option<String>>,
}

/// Reusable painter for zero-based physical pages. Only the currently bound
/// face identities and their visited glyphs are retained. Moving a painter to
/// another session cannot reuse the old face's outlines.
#[derive(Default)]
pub struct PagePainter {
    faces: [FaceCache; 2],
}

impl PagePainter {
    /// Discard outlines and retained face references under host memory pressure.
    pub fn clear_cache(&mut self) {
        *self = Self::default();
    }

    /// Serialize a self-contained, white-paper SVG from an existing snapshot.
    /// Dimensions are in points; the viewBox and positions use 1/64 point.
    /// Direct body glyph colors and solid underlines use snapshot paint data.
    /// Fixed-grid table cells are painted from page-local fragments, separately
    /// from body text.
    /// Hyperlink text uses ordinary body ink; targets and interaction regions
    /// stay in the snapshot, as do selection and caret geometry.
    /// Unsupported layers and non-static/non-TrueType resources fail closed.
    pub fn paint_page_svg(
        &mut self,
        session: &LayoutSession,
        snapshot: &PhysicalSnapshot,
        page: usize,
    ) -> Result<String, RenderError> {
        let invalid = RenderError::InvalidPageGeometry { page };
        let spec = snapshot
            .page_metrics(page)
            .ok_or(RenderError::PageOutOfRange { page })?
            .spec;
        let rows = snapshot.rows.get(page).ok_or_else(|| invalid.clone())?;
        let placements = &snapshot
            .layout
            .pages
            .get(page)
            .ok_or_else(|| invalid.clone())?
            .lines;
        if spec.width <= 0 || spec.height <= 0 || rows.len() != placements.len() {
            return Err(invalid);
        }
        let resources = session
            .physical_font_resources(snapshot)
            .ok_or(RenderError::ForeignSnapshot)?;
        for (cache, bytes) in self.faces.iter_mut().zip(&resources) {
            match (&cache.bytes, bytes) {
                (None, None) => (),
                (Some(previous), Some(current)) if Arc::ptr_eq(previous, current) => (),
                _ => {
                    cache.outlines.clear();
                    cache.bytes.clone_from(bytes);
                }
            }
        }

        let mut parsed_faces = [None, None];
        let mut used = BTreeSet::new();
        let mut write_glyphs = |ink: &mut String,
                                (left, baseline): (i32, i32),
                                glyphs: &[Glyph],
                                row_colors: &[GlyphColorSpan]|
         -> Result<(), RenderError> {
            let mut previous_end = 0;
            for span in row_colors {
                if span.start < previous_end || span.end <= span.start || span.end > glyphs.len() {
                    return Err(invalid.clone());
                }
                previous_end = span.end;
            }
            let mut row_colors = row_colors.iter().peekable();
            for (glyph_index, g) in glyphs.iter().enumerate() {
                if g.font_size <= 0 {
                    return Err(invalid.clone());
                }
                let slot = g.font_slot;
                let i = usize::from(slot);
                let parsed = parsed_faces
                    .get_mut(i)
                    .ok_or(RenderError::MissingFace { slot })?;
                if parsed.is_none() {
                    let bytes = resources[i]
                        .as_deref()
                        .ok_or(RenderError::MissingFace { slot })?;
                    *parsed = Some(parse_face(bytes).ok_or(RenderError::UnsupportedFace { slot })?);
                }
                let face = parsed.as_ref().unwrap();
                let id = u16::try_from(g.id)
                    .ok()
                    .filter(|&id| id < face.number_of_glyphs())
                    .ok_or(RenderError::InvalidGlyph { slot, glyph: g.id })?;
                let path = match self.faces[i].outlines.entry(id) {
                    Entry::Occupied(entry) => entry.into_mut(),
                    Entry::Vacant(entry) => {
                        let path = outline::svg_path(face, id);
                        if path.is_none() && !is_empty_outline(face, id) {
                            return Err(RenderError::InvalidGlyph { slot, glyph: g.id });
                        }
                        entry.insert(path)
                    }
                };
                if path.is_none() {
                    continue;
                }
                let scale = f64::from(g.font_size) / f64::from(face.units_per_em());
                // Positions already include shaping offsets in y-down coordinates.
                // Only the unscaled font outline is y-up.
                let x = i64::from(left) + i64::from(g.x);
                let y = i64::from(baseline) + i64::from(g.y);
                used.insert((slot, id));
                while row_colors
                    .peek()
                    .is_some_and(|span| span.end <= glyph_index)
                {
                    row_colors.next();
                }
                write!(
                    ink,
                    r##"<use href="#f{slot}g{id}" transform="translate({x} {y}) scale({scale} -{scale})""##
                )
                .unwrap();
                if let Some(span) = row_colors.peek().filter(|span| span.start <= glyph_index) {
                    write_fill(ink, span.rgb);
                }
                ink.push_str("/>\n");
            }
            Ok(())
        };
        let mut body = String::new();
        let mut colors = snapshot
            .page_glyph_colors(page)
            .ok_or_else(|| invalid.clone())?;
        for (row_index, (row, placement)) in rows.iter().zip(placements.iter()).enumerate() {
            if (row.paragraph, row.line) != (placement.paragraph, placement.line) {
                return Err(invalid);
            }
            let line = snapshot
                .layout
                .paragraphs
                .get(row.paragraph)
                .and_then(|lines| lines.get(row.line))
                .ok_or_else(|| invalid.clone())?;
            let (row_colors, rest) =
                colors.split_at(colors.partition_point(|span| span.row == row_index));
            colors = rest;
            write_glyphs(&mut body, (row.x, row.baseline), &line.glyphs, row_colors)?;
        }
        if !colors.is_empty() {
            return Err(invalid);
        }
        let mut line_number_ink = String::new();
        for label in snapshot
            .page_line_numbers(page)
            .ok_or_else(|| invalid.clone())?
        {
            writeln!(
                line_number_ink,
                r#"<g data-line-number="{}" fill="black">"#,
                label.number
            )
            .unwrap();
            write_glyphs(
                &mut line_number_ink,
                (label.x, label.baseline),
                &label.glyphs,
                &[],
            )?;
            line_number_ink.push_str("</g>\n");
        }
        let mut note_ink = String::new();
        for note in snapshot
            .page_footnotes(page)
            .ok_or_else(|| invalid.clone())?
        {
            let [marker] = note.marker.as_slice() else {
                return Err(invalid);
            };
            writeln!(
                note_ink,
                r#"<g data-footnote="{}" fill="black">"#,
                note.number
            )
            .unwrap();
            write_glyphs(
                &mut note_ink,
                (note.marker_x, note.marker_baseline),
                &marker.glyphs,
                &[],
            )?;
            for line in story_lines(&note.story) {
                let (row, line) = line.ok_or_else(|| invalid.clone())?;
                write_glyphs(&mut note_ink, (row.x, row.baseline), &line.glyphs, &[])?;
            }
            note_ink.push_str("</g>\n");
        }
        let mut margin_ink = String::new();
        for (kind, name) in [(StoryKind::Header, "header"), (StoryKind::Footer, "footer")] {
            let Some(story) = snapshot.page_story(page, kind) else {
                continue;
            };
            writeln!(margin_ink, r#"<g data-story="{name}" fill="black">"#).unwrap();
            let mut colors = story.glyph_colors.as_ref();
            for (row_index, line) in story_lines(story).enumerate() {
                let (row, line) = line.ok_or_else(|| invalid.clone())?;
                let (row_colors, rest) =
                    colors.split_at(colors.partition_point(|span| span.row == row_index));
                colors = rest;
                // Margin stories are laid out with the primary face, independently
                // of any body paragraph that happens to share this local index.
                write_glyphs(
                    &mut margin_ink,
                    (row.x, row.baseline),
                    &line.glyphs,
                    row_colors,
                )?;
            }
            if !colors.is_empty() {
                return Err(invalid);
            }
            let mut first_rows = story.rows.iter().filter(|row| row.line == 0);
            for label in story.list_labels.iter() {
                let row = first_rows
                    .find(|row| row.paragraph == label.paragraph)
                    .ok_or_else(|| invalid.clone())?;
                if row.baseline != label.baseline || row.x <= label.x {
                    return Err(invalid);
                }
                margin_ink.push_str("<g data-story-list-label=\"true\">\n");
                write_glyphs(
                    &mut margin_ink,
                    (label.x, label.baseline),
                    &label.glyphs,
                    &[],
                )?;
                margin_ink.push_str("</g>\n");
            }
            margin_ink.push_str("</g>\n");
        }
        let mut list_ink = String::new();
        let mut first_rows = rows.iter().filter(|row| row.line == 0);
        for label in snapshot
            .page_list_labels(page)
            .ok_or_else(|| invalid.clone())?
        {
            let row = first_rows
                .find(|row| row.paragraph == label.paragraph)
                .ok_or_else(|| invalid.clone())?;
            if row.baseline != label.baseline || row.x <= label.x {
                return Err(invalid);
            }
            writeln!(
                list_ink,
                r#"<g data-list-label="{}" fill="black">"#,
                label.paragraph
            )
            .unwrap();
            // Generated labels retain their selected face slot, with no source-run color.
            write_glyphs(&mut list_ink, (label.x, label.baseline), &label.glyphs, &[])?;
            list_ink.push_str("</g>\n");
        }
        let table_rows = snapshot
            .page_table_rows(page)
            .ok_or_else(|| invalid.clone())?;
        let table_ink = write_tables(table_rows, page, |ink, origin, glyphs| {
            // Cell glyphs retain their own face slots. No run color is projected here.
            write_glyphs(ink, origin, glyphs, &[])
        })?;
        let mut fraction_ink = String::new();
        for fraction in snapshot
            .page_fractions(page)
            .ok_or_else(|| invalid.clone())?
        {
            let (x, top, width, height) =
                (fraction.x, fraction.top, fraction.width, fraction.height);
            let (rule, thickness) = (fraction.rule_top, fraction.rule_thickness);
            if width <= 0
                || height <= 0
                || x < 0
                || top < 0
                || x.checked_add(width).is_none_or(|end| end > spec.width)
                || top.checked_add(height).is_none_or(|end| end > spec.height)
                || rule < 0
                || thickness <= 0
                || rule.checked_add(thickness).is_none_or(|end| end > height)
            {
                return Err(invalid);
            }
            writeln!(
                fraction_ink,
                r#"<g data-fraction="{}" fill="black">"#,
                fraction.body_index
            )
            .unwrap();
            for operand in [&fraction.numerator, &fraction.denominator] {
                let left = x.checked_add(operand.x).ok_or_else(|| invalid.clone())?;
                let baseline = top
                    .checked_add(operand.baseline)
                    .ok_or_else(|| invalid.clone())?;
                write_glyphs(&mut fraction_ink, (left, baseline), &operand.glyphs, &[])?;
            }
            let y = top + rule;
            writeln!(
                fraction_ink,
                r#"<rect x="{x}" y="{y}" width="{width}" height="{thickness}"/>"#
            )
            .unwrap();
            fraction_ink.push_str("</g>\n");
        }
        let mut chart_ink = String::new();
        let mut labeled_ink = String::new();
        for box_ in snapshot
            .page_text_boxes(page)
            .ok_or_else(|| invalid.clone())?
        {
            let (index, x, top, width, height) =
                (box_.body_index, box_.x, box_.top, box_.width, box_.height);
            if width <= 0
                || height <= 0
                || x < 0
                || top < 0
                || x.checked_add(width).is_none_or(|end| end > spec.width)
                || top.checked_add(height).is_none_or(|end| end > spec.height)
            {
                return Err(invalid);
            }
            let layer = if box_.floating { "floating" } else { "inline" };
            writeln!(
                labeled_ink,
                r#"<g data-{layer}-text-box="{index}" transform="translate({x} {top})">"#
            )
            .unwrap();
            writeln!(labeled_ink, r#"<clipPath id="box-{index}-clip"><rect width="{width}" height="{height}"/></clipPath>"#).unwrap();
            writeln!(labeled_ink, r#"<g clip-path="url(#box-{index}-clip)">"#).unwrap();
            for line in &box_.lines {
                labeled_ink.push_str("<g data-box-label=\"\"");
                write_fill(&mut labeled_ink, line.rgb);
                labeled_ink.push_str(">\n");
                write_glyphs(
                    &mut labeled_ink,
                    (line.label.x, line.label.baseline),
                    &line.label.glyphs,
                    &[],
                )?;
                labeled_ink.push_str("</g>\n");
            }
            labeled_ink.push_str("</g>\n</g>\n");
        }
        for shape in snapshot
            .page_labeled_shapes(page)
            .ok_or_else(|| invalid.clone())?
        {
            paint_labeled_shape(
                &mut labeled_ink,
                shape,
                spec,
                page,
                |ink, x, baseline, glyphs| write_glyphs(ink, (x, baseline), glyphs, &[]),
            )?;
        }
        for chart in snapshot.page_charts(page).ok_or_else(|| invalid.clone())? {
            paint_chart(
                &mut chart_ink,
                chart,
                spec,
                page,
                |ink, x, baseline, glyphs| write_glyphs(ink, (x, baseline), glyphs, &[]),
            )?;
        }
        // Match the reference painter: decoration goes over the body glyphs.
        for span in snapshot
            .page_underlines(page)
            .ok_or_else(|| invalid.clone())?
        {
            let width = i64::from(span.right) - i64::from(span.left);
            if width <= 0 || span.thickness <= 0 {
                return Err(invalid);
            }
            write!(
                body,
                r#"<rect x="{}" y="{}" width="{width}" height="{}""#,
                span.left, span.top, span.thickness,
            )
            .unwrap();
            if let Some(rgb) = span.rgb {
                write_fill(&mut body, rgb);
            }
            body.push_str("/>\n");
        }
        let (w, h) = (spec.width, spec.height);
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" width=\"{}pt\" height=\"{}pt\">\n<defs>\n",
            f64::from(w) / 64.,
            f64::from(h) / 64.,
        );
        for (slot, id) in used {
            let path = self.faces[usize::from(slot)].outlines[&id]
                .as_ref()
                .unwrap();
            writeln!(svg, r#"<path id="f{slot}g{id}" d="{path}"/>"#).unwrap();
        }
        let images = snapshot.page_images(page).ok_or_else(|| invalid.clone())?;
        let image_ink = write_images(&mut svg, images, |part| snapshot.image_paint(part), page)?;
        svg.push_str("</defs>\n<rect width=\"100%\" height=\"100%\" fill=\"white\"/>\n");
        let borders = snapshot.page_borders(page).ok_or_else(|| invalid.clone())?;
        write_page_borders(&mut svg, borders, true, page)?;
        if let Some(rule) = snapshot.page_column_separator(page) {
            let (x, top, bottom, width) = (rule.x, rule.top, rule.bottom, rule.thickness);
            if top >= bottom || width <= 0 || top < 0 || bottom > h || x <= 0 || x >= w {
                return Err(invalid);
            }
            writeln!(
                svg,
                r#"<line data-column-separator="" x1="{x}" x2="{x}" y1="{top}" y2="{bottom}" stroke="black" stroke-width="{width}"/>"#
            )
            .unwrap();
        }
        svg.push_str("<g fill=\"black\">\n");
        svg.push_str(&body);
        svg.push_str("</g>\n");
        svg.push_str(&line_number_ink);
        svg.push_str(&note_ink);
        svg.push_str(&margin_ink);
        svg.push_str(&list_ink);
        svg.push_str(&table_ink);
        svg.push_str(&fraction_ink);
        svg.push_str(&chart_ink);
        svg.push_str(&labeled_ink);
        svg.push_str(&image_ink);
        for ellipse in snapshot
            .page_ellipses(page)
            .ok_or_else(|| invalid.clone())?
        {
            let (x, top, width, height) = (ellipse.x, ellipse.top, ellipse.width, ellipse.height);
            if width <= 0
                || height <= 0
                || x < 0
                || top < 0
                || i64::from(x) + i64::from(width) > i64::from(w)
                || i64::from(top) + i64::from(height) > i64::from(h)
            {
                return Err(invalid);
            }
            let (rx, ry) = (f64::from(width) / 2., f64::from(height) / 2.);
            let (cx, cy) = (f64::from(x) + rx, f64::from(top) + ry);
            write!(
                svg,
                r#"<ellipse data-body-index="{}" cx="{cx}" cy="{cy}" rx="{rx}" ry="{ry}""#,
                ellipse.body_index
            )
            .unwrap();
            write_fill(&mut svg, ellipse.rgb);
            svg.push_str("/>\n");
        }
        write_page_borders(&mut svg, borders, false, page)?;
        svg.push_str("</svg>\n");
        Ok(svg)
    }
}

fn paint_labeled_shape(
    ink: &mut String,
    shape: &rocx_layout::LabeledShapePlacement,
    spec: rocx_layout::PageSpec,
    page: usize,
    mut glyphs: impl FnMut(&mut String, i32, i32, &[rocx_layout::Glyph]) -> Result<(), RenderError>,
) -> Result<(), RenderError> {
    let invalid = RenderError::InvalidPageGeometry { page };
    let (x, top, width, height) = (shape.x, shape.top, shape.width, shape.height);
    let stroke = shape.outline.map_or(0, |line| line.width);
    if width <= 0
        || height <= 0
        || x < 0
        || top < 0
        || stroke < 0
        || stroke >= width.min(height)
        || x.checked_add(width).is_none_or(|end| end > spec.width)
        || top.checked_add(height).is_none_or(|end| end > spec.height)
    {
        return Err(invalid);
    }
    let index = shape.body_index;
    writeln!(
        ink,
        r#"<g data-labeled-shape="{index}" transform="translate({x} {top})">"#
    )
    .unwrap();
    writeln!(
        ink,
        r#"<clipPath id="shape-{index}-clip"><rect width="{width}" height="{height}"/></clipPath>"#
    )
    .unwrap();
    writeln!(ink, r#"<g clip-path="url(#shape-{index}-clip)">"#).unwrap();
    let inset = f64::from(stroke) / 2.;
    let (inside_w, inside_h) = (width - stroke, height - stroke);
    match shape.geometry {
        "rect" => write!(
            ink,
            r#"<rect x="{inset}" y="{inset}" width="{inside_w}" height="{inside_h}""#
        ),
        "ellipse" => write!(
            ink,
            r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}""#,
            f64::from(width) / 2.,
            f64::from(height) / 2.,
            f64::from(inside_w) / 2.,
            f64::from(inside_h) / 2.
        ),
        _ => return Err(invalid),
    }
    .unwrap();
    write_fill(ink, shape.fill);
    if let Some(outline) = shape.outline {
        let [r, g, b] = outline.rgb;
        write!(
            ink,
            r##" stroke="#{r:02x}{g:02x}{b:02x}" stroke-width="{stroke}""##
        )
        .unwrap();
    }
    ink.push_str("/>\n<g data-shape-label=\"\"");
    write_fill(ink, shape.text_rgb);
    ink.push_str(">\n");
    glyphs(
        ink,
        shape.label.x,
        shape.label.baseline,
        &shape.label.glyphs,
    )?;
    ink.push_str("</g>\n</g>\n</g>\n");
    Ok(())
}

fn paint_chart(
    ink: &mut String,
    chart: &rocx_layout::ChartPlacement,
    spec: rocx_layout::PageSpec,
    page: usize,
    mut glyphs: impl FnMut(&mut String, i32, i32, &[rocx_layout::Glyph]) -> Result<(), RenderError>,
) -> Result<(), RenderError> {
    let invalid = RenderError::InvalidPageGeometry { page };
    let (x, top, width, height) = (chart.x, chart.top, chart.width, chart.height);
    let p = chart.plot;
    if width <= 0
        || height <= 0
        || x < 0
        || top < 0
        || x.checked_add(width).is_none_or(|end| end > spec.width)
        || top.checked_add(height).is_none_or(|end| end > spec.height)
        || p.left < 0
        || p.top < 0
        || p.right > width
        || p.bottom > height
        || p.left >= p.right
        || p.top >= p.bottom
        || !(p.top..=p.bottom).contains(&chart.zero_y)
    {
        return Err(invalid);
    }
    let index = chart.body_index;
    writeln!(
        ink,
        r#"<g data-chart="{index}" transform="translate({x} {top})">"#
    )
    .unwrap();
    writeln!(
        ink,
        r#"<clipPath id="chart-{index}-clip"><rect width="{width}" height="{height}"/></clipPath>"#
    )
    .unwrap();
    writeln!(
        ink,
        r#"<g clip-path="url(#chart-{index}-clip)" fill="black">"#
    )
    .unwrap();
    for tick in &chart.ticks {
        if !(p.top..=p.bottom).contains(&tick.y) {
            return Err(invalid);
        }
        if tick.value_hundredths != 0 {
            writeln!(
                ink,
                r##"<line x1="{}" y1="{}" x2="{}" y2="{}" stroke="#e0e0e0" stroke-width="32"/>"##,
                p.left, tick.y, p.right, tick.y
            )
            .unwrap();
        }
    }
    for column in &chart.columns {
        if let Some(r) = column.bar {
            if r.left < p.left
                || r.right > p.right
                || r.top < p.top
                || r.bottom > p.bottom
                || r.left >= r.right
                || r.top >= r.bottom
            {
                return Err(invalid);
            }
            writeln!(ink, r##"<rect data-column-value-hundredths="{}" x="{}" y="{}" width="{}" height="{}" fill="#4f81bd"/>"##,
                column.value_hundredths, r.left, r.top, r.right - r.left, r.bottom - r.top).unwrap();
        }
    }
    let zero = chart.zero_y;
    writeln!(ink, r#"<path data-chart-axes="" d="M{} {}V{}M{} {zero}H{}" fill="none" stroke="black" stroke-width="48"/>"#,
        p.left, p.top, p.bottom, p.left, p.right).unwrap();
    for label in chart
        .ticks
        .iter()
        .map(|tick| &tick.label)
        .chain(chart.columns.iter().map(|column| &column.label))
    {
        glyphs(ink, label.x, label.baseline, &label.glyphs)?;
    }
    ink.push_str("</g>\n</g>\n");
    Ok(())
}

fn story_lines(story: &StoryGeometry) -> impl Iterator<Item = Option<(&Row, &Line)>> {
    story.rows.iter().map(|row| {
        let line = story.layout.paragraphs.get(row.paragraph)?.get(row.line)?;
        Some((row, line))
    })
}

fn write_tables(
    rows: &[TableRow],
    page: usize,
    mut write_glyphs: impl FnMut(&mut String, (i32, i32), &[Glyph]) -> Result<(), RenderError>,
) -> Result<String, RenderError> {
    let mut ink = String::new();
    if rows.is_empty() {
        return Ok(ink);
    }
    let invalid = RenderError::InvalidPageGeometry { page };
    ink.push_str("<g fill=\"black\" pointer-events=\"none\">\n");
    for row in rows {
        if row.fragment_start >= row.fragment_end || row.top > row.bottom || row.cells.is_empty() {
            return Err(invalid);
        }
        write!(
            ink,
            r#"<g data-table-row="{}" data-body-index="{}" data-fragment-start="{}" data-fragment-end="{}""#,
            row.row, row.body_index, row.fragment_start, row.fragment_end
        )
        .unwrap();
        if row.repeated_header {
            ink.push_str(r#" data-repeated-header="true""#);
        }
        ink.push_str(">\n");
        for (index, cell) in row.cells.iter().enumerate() {
            if cell.width <= 0
                || cell.rows.len() != cell.lines.len()
                || (cell.row_span == 0 && !cell.rows.is_empty())
            {
                return Err(invalid);
            }
            write!(ink, r#"<g data-table-cell="{index}""#).unwrap();
            if cell.row_span != 1 {
                write!(ink, r#" data-table-row-span="{}""#, cell.row_span).unwrap();
            }
            ink.push_str(">\n");
            if let Some(label) = &cell.label {
                let first = cell.rows.first().ok_or_else(|| invalid.clone())?;
                if first.baseline != label.baseline || label.x < cell.x || label.x >= first.x {
                    return Err(invalid);
                }
                ink.push_str("<g data-cell-list-label=\"true\">\n");
                write_glyphs(&mut ink, (label.x, label.baseline), &label.glyphs)?;
                ink.push_str("</g>\n");
            }
            // Split cells index their fragment-local lines from zero.
            // A merged restart can extend below this row; only its continuation
            // is empty. Don't reapply offsets or clip it to the source row.
            for (index, (row, line)) in cell.rows.iter().zip(cell.lines.iter()).enumerate() {
                if row.line != index {
                    return Err(invalid);
                }
                write_glyphs(&mut ink, (row.x, row.baseline), &line.glyphs)?;
            }
            ink.push_str("</g>\n");
        }
        ink.push_str("</g>\n");
    }
    ink.push_str("</g>\n");
    Ok(ink)
}

fn write_images<'a>(
    defs: &mut String,
    images: &[ImagePlacement],
    image_paint: impl Fn(&str) -> Option<(&'static str, &'a [u8])>,
    page: usize,
) -> Result<String, RenderError> {
    let invalid = RenderError::InvalidPageGeometry { page };
    let mut parts = BTreeMap::new();
    let mut placed = String::new();
    for image in images {
        let (x, y, w, h) = (image.x, image.top, image.width, image.height);
        if w <= 0 || h <= 0 {
            return Err(invalid);
        }
        let next_id = parts.len();
        let id = match parts.entry(image.part_name.as_ref()) {
            Entry::Occupied(entry) => *entry.get(),
            Entry::Vacant(entry) => {
                let (mime, bytes) =
                    image_paint(image.part_name.as_ref()).ok_or(RenderError::MissingImage {
                        page,
                        body_index: image.body_index,
                    })?;
                if !matches!(mime, "image/png" | "image/jpeg" | "image/gif" | "image/bmp") {
                    return Err(RenderError::UnsupportedLayer {
                        page,
                        layer: Layer::Images,
                    });
                }
                let payload = Base64Display::new(bytes, &STANDARD);
                writeln!(
                    defs,
                    r#"<image id="m{next_id}" width="1" height="1" preserveAspectRatio="none" href="data:{mime};base64,{payload}"/>"#
                )
                .unwrap();
                *entry.insert(next_id)
            }
        };
        let flip_h = image.flip_horizontal == Some(true);
        let flip_v = image.flip_vertical == Some(true);
        if let Some(degrees) = image.rotation_degrees.filter(|angle| *angle != 0) {
            if image.crop.is_some() || flip_h || flip_v || w != h {
                return Err(invalid);
            }
            let (x, y) = (i64::from(x), i64::from(y));
            let sl = i64::from(w);
            let (x, y) = match degrees {
                90 => (x + sl, y),
                180 => (x + sl, y + sl),
                270 => (x, y + sl),
                _ => return Err(invalid),
            };
            writeln!(
                placed,
                r##"<use href="#m{id}" transform="translate({x} {y}) rotate({degrees}) scale({w} {h})"/>"##
            ).unwrap();
        } else if let Some([l, t, r, b]) = image.crop {
            if flip_h || flip_v {
                return Err(invalid);
            }
            if [l, t, r, b]
                .into_iter()
                .any(|inset| !(0..100_000).contains(&inset))
                || l + r >= 100_000
                || t + b >= 100_000
            {
                return Err(invalid);
            }
            let (cw, ch) = (100_000 - l - r, 100_000 - t - b);
            writeln!(
                placed,
                r##"<svg x="{x}" y="{y}" width="{w}" height="{h}" viewBox="{l} {t} {cw} {ch}" preserveAspectRatio="none" overflow="hidden"><use href="#m{id}" transform="scale(100000)"/></svg>"##
            ).unwrap();
        } else {
            let (x, w) = if flip_h {
                (i64::from(x) + i64::from(w), -w)
            } else {
                (i64::from(x), w)
            };
            let (y, h) = if flip_v {
                (i64::from(y) + i64::from(h), -h)
            } else {
                (i64::from(y), h)
            };
            writeln!(
                placed,
                r##"<use href="#m{id}" transform="translate({x} {y}) scale({w} {h})"/>"##
            )
            .unwrap();
        }
    }
    Ok(placed)
}

fn write_fill(svg: &mut String, [r, g, b]: [u8; 3]) {
    write!(svg, r##" fill="#{r:02x}{g:02x}{b:02x}""##).unwrap();
}

fn write_page_borders(
    svg: &mut String,
    borders: &[PageBorderPaint],
    behind: bool,
    page: usize,
) -> Result<(), RenderError> {
    for border in borders.iter().filter(|border| border.behind == behind) {
        let PageBorderPaint {
            side,
            style,
            rgb,
            left,
            top,
            right,
            bottom,
            ..
        } = *border;
        let width = i64::from(right) - i64::from(left);
        let height = i64::from(bottom) - i64::from(top);
        if width <= 0 || height <= 0 {
            return Err(RenderError::InvalidPageGeometry { page });
        }
        match style {
            PageBorderStyle::Single => {
                write!(
                    svg,
                    r#"<rect x="{left}" y="{top}" width="{width}" height="{height}""#
                )
                .unwrap();
                write_fill(svg, rgb);
                svg.push_str("/>\n");
            }
            PageBorderStyle::Dashed => {
                let vertical = matches!(side, PageBorderSide::Left | PageBorderSide::Right);
                let (thickness, x1, y1, x2, y2) = if vertical {
                    let x = (f64::from(left) + f64::from(right)) / 2.0;
                    (width, x, f64::from(top), x, f64::from(bottom))
                } else {
                    let y = (f64::from(top) + f64::from(bottom)) / 2.0;
                    (height, f64::from(left), y, f64::from(right), y)
                };
                let [r, g, b] = rgb;
                let dash = 3 * thickness;
                let gap = 2 * thickness;
                writeln!(
                    svg,
                    r##"<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke="#{r:02x}{g:02x}{b:02x}" stroke-width="{thickness}" stroke-linecap="butt" stroke-dasharray="{dash} {gap}"/>"##
                )
                .unwrap();
            }
        }
    }
    Ok(())
}

fn parse_face(bytes: &[u8]) -> Option<Face<'_>> {
    let face = Face::parse(bytes, 0).ok()?;
    face.tables().glyf?;
    // Do not silently substitute a monochrome fallback in a mixed face.
    let unsupported = [
        b"fvar", b"gvar", b"CFF ", b"CFF2", b"COLR", b"SVG ", b"sbix", b"bdat", b"bloc", b"EBDT",
        b"EBLC", b"CBDT", b"CBLC",
    ];
    if face.raw_face().table_records.into_iter().any(|record| {
        unsupported
            .iter()
            .any(|tag| record.tag == Tag::from_bytes(tag))
    }) {
        return None;
    }
    Some(face)
}

// ttf-parser returns None both for an empty outline (e.g. space) and an
// unreadable glyph. Check the original loca offsets to tell these apart.
fn is_empty_outline(face: &Face<'_>, id: u16) -> bool {
    let raw = face.raw_face();
    let (Some(loca), Some(glyf)) = (
        raw.table(Tag::from_bytes(b"loca")),
        raw.table(Tag::from_bytes(b"glyf")),
    ) else {
        return false;
    };
    let id = usize::from(id);
    let offset = |i: usize| -> Option<usize> {
        match face.tables().head.index_to_location_format {
            IndexToLocationFormat::Short => Some(
                2 * usize::from(u16::from_be_bytes(
                    loca.get(i * 2..)?.get(..2)?.try_into().ok()?,
                )),
            ),
            IndexToLocationFormat::Long => {
                Some(u32::from_be_bytes(loca.get(i * 4..)?.get(..4)?.try_into().ok()?) as usize)
            }
        }
    };
    match offset(id).zip(offset(id + 1)) {
        Some((start, end)) if start == end => end <= glyf.len(),
        // Some fonts store an explicit zero-contour glyph header.
        Some((start, end)) => glyf
            .get(start..end)
            .is_some_and(|data| data.len() >= 10 && data.starts_with(&[0, 0])),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outline_cache_drops_the_old_face_on_replacement_and_clear() {
        let open = |text: &str| {
            let mut session = LayoutSession::new(
                include_bytes!("../../rocx-layout/tests/fonts/DejaVuSans-subset.ttf").to_vec(),
                768,
            )
            .unwrap();
            let geometry = session
                .layout_pages(
                    &[text.into()],
                    rocx_layout::PageSpec {
                        width: 4096,
                        height: 4096,
                        left: 0,
                        right: 0,
                        top: 0,
                        bottom: 0,
                        space_before: 0,
                        space_after: 0,
                    },
                )
                .unwrap();
            (session, geometry)
        };
        let mut painter = PagePainter::default();
        let (first, old) = open("A");
        painter.paint_page_svg(&first, &old, 0).unwrap();
        let old_face = Arc::downgrade(painter.faces[0].bytes.as_ref().unwrap());
        let old_glyph = *painter.faces[0].outlines.keys().next().unwrap();
        drop((first, old));
        assert!(old_face.upgrade().is_some());

        let (second, new) = open("B");
        painter.paint_page_svg(&second, &new, 0).unwrap();
        assert!(old_face.upgrade().is_none());
        assert!(!painter.faces[0].outlines.contains_key(&old_glyph));
        let new_face = Arc::downgrade(painter.faces[0].bytes.as_ref().unwrap());
        drop((second, new));
        assert!(new_face.upgrade().is_some());
        painter.clear_cache();
        assert!(new_face.upgrade().is_none());
        assert!(painter.faces.iter().all(|face| face.outlines.is_empty()));
    }

    #[test]
    fn malformed_table_fragments_fail_closed() {
        let mut session = LayoutSession::new(
            include_bytes!("../../rocx-layout/tests/fonts/DejaVuSans-subset.ttf").to_vec(),
            768,
        )
        .unwrap();
        let opened = session
            .open_sized_section_pages(include_bytes!(
                "../../rocx-layout/tests/fixtures/physical-table-row-fragments.docx"
            ))
            .unwrap();
        let row = &opened.geometry().page_table_rows(1).unwrap()[0];
        let reject = |broken| {
            assert_eq!(
                write_tables(&[broken], 1, |_, _, _| Ok(())),
                Err(RenderError::InvalidPageGeometry { page: 1 })
            );
        };

        let mut broken = row.clone();
        broken.fragment_end = broken.fragment_start;
        reject(broken);
        let mut broken = row.clone();
        broken.cells[0].rows.pop();
        reject(broken);
        let mut broken = row.clone();
        broken.cells[0].rows[1].line = 0;
        reject(broken);
        let mut broken = row.clone();
        broken.cells[0].row_span = 0;
        reject(broken);
    }

    #[test]
    fn repeated_image_parts_share_one_definition() {
        let first = ImagePlacement {
            body_index: 1,
            part_name: Arc::from("word/media/image1.png"),
            mime_type: "image/png",
            crop: None,
            flip_horizontal: None,
            flip_vertical: None,
            rotation_degrees: None,
            link_target: None,
            x: 1,
            top: 2,
            width: 3,
            height: 4,
        };
        let second = ImagePlacement {
            body_index: 2,
            width: 5,
            ..first.clone()
        };
        let mut defs = String::new();
        let ink = write_images(
            &mut defs,
            &[first.clone(), second],
            |_| Some(("image/png", b"fixture")),
            0,
        )
        .unwrap();
        assert_eq!(defs.matches("<image ").count(), 1);
        assert_eq!(ink.matches(r##"href="#m0""##).count(), 2);
        assert!(ink.contains("scale(3 4)") && ink.contains("scale(5 4)"));
        assert_eq!(
            write_images(&mut defs, &[first], |_| None, 3),
            Err(RenderError::MissingImage {
                page: 3,
                body_index: 1
            }),
        );
    }
}
