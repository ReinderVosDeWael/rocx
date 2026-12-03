use std::sync::Arc;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use rocx_layout::{Affinity, LayoutSession, PageSpec, StoryKind, TextPoint};
use rocx_render::{PagePainter, RenderError};
use roxmltree::{Document, Node};

const FONT: &[u8] = include_bytes!("../../rocx-layout/tests/fonts/DejaVuSans-subset.ttf");
const ALT: &[u8] = include_bytes!("../../rocx-layout/tests/fonts/NotoSans-subset.ttf");

macro_rules! fixture {
    ($name:literal) => {
        include_bytes!(concat!("../../rocx-layout/tests/fixtures/", $name, ".docx"))
    };
}

fn session() -> LayoutSession {
    LayoutSession::new(FONT.to_vec(), 768).unwrap()
}

fn spec() -> PageSpec {
    PageSpec {
        width: 6401,
        height: 4800,
        left: 640,
        right: 640,
        top: 640,
        bottom: 640,
        space_before: 0,
        space_after: 0,
    }
}

fn elements<'a, 'input: 'a>(
    doc: &'a Document<'input>,
    name: &'a str,
) -> impl Iterator<Item = Node<'a, 'input>> {
    doc.descendants().filter(move |n| n.has_tag_name(name))
}

#[test]
fn inherited_complex_size_does_not_change_named_body_or_story_ink() {
    let mut layout = LayoutSession::with_direct_fonts(
        "Layout Primary".into(),
        FONT.to_vec(),
        "Layout Alternate".into(),
        ALT.to_vec(),
        768,
    )
    .unwrap();
    let control = layout
        .open_direct_font_section_pages(fixture!("physical-named-script-size-control"))
        .unwrap();
    let mut painter = PagePainter::default();
    for input in [
        fixture!("physical-named-script-size-defaults").as_slice(),
        fixture!("physical-named-script-size-style").as_slice(),
    ] {
        let opened = layout.open_direct_font_section_pages(input).unwrap();
        for page in 0..4 {
            let svg = painter
                .paint_page_svg(&layout, opened.geometry(), page)
                .unwrap();
            assert_eq!(
                svg,
                painter
                    .paint_page_svg(&layout, control.geometry(), page)
                    .unwrap()
            );
            let parsed = Document::parse(&svg).unwrap();
            let groups: Vec<_> = elements(&parsed, "g").collect();
            assert_eq!(groups.len(), 3);
            for g in groups {
                assert!(g.children().any(|child| child.has_tag_name("use")));
            }
        }
    }
}

#[test]
fn line_numbers_paint_primary_face_outlines_separately_from_body() {
    let mut layout = session();
    let control = layout
        .open_sized_section_pages(fixture!("physical-line-numbering-control"))
        .unwrap();
    let numbered = layout
        .open_sized_section_pages(fixture!("physical-line-numbering-newSection-17"))
        .unwrap();
    let mut painter = PagePainter::default();
    let geometry = numbered.geometry();
    let page = 2;
    let plain_svg = painter
        .paint_page_svg(&layout, control.geometry(), page)
        .unwrap();
    let svg = painter.paint_page_svg(&layout, geometry, page).unwrap();
    let plain = Document::parse(&plain_svg).unwrap();
    let doc = Document::parse(&svg).unwrap();
    let plain_body = elements(&plain, "g").next().unwrap();
    let body = elements(&doc, "g").next().unwrap();
    assert_eq!(svg[body.range()], plain_svg[plain_body.range()]);
    let groups: Vec<_> = elements(&doc, "g")
        .filter_map(|g| Some((g, g.attribute("data-line-number")?)))
        .collect();
    assert_eq!(
        groups.iter().map(|(_, n)| *n).collect::<Vec<_>>(),
        ["18", "20"]
    );
    for ((group, _), label) in groups
        .into_iter()
        .zip(geometry.page_line_numbers(page).unwrap())
    {
        for (node, glyph) in group.children().filter(Node::is_element).zip(&label.glyphs) {
            let id = format!("f0g{}", glyph.id);
            assert_eq!(node.attribute("href"), Some(format!("#{id}").as_str()));
            assert!(node.attribute("transform").unwrap().starts_with(&format!(
                "translate({} {})",
                label.x + glyph.x,
                label.baseline + glyph.y,
            )));
            assert!(elements(&doc, "path").any(|path| path.attribute("id") == Some(id.as_str())));
        }
        assert_eq!(
            group.children().filter(Node::is_element).count(),
            label.glyphs.len()
        );
        assert_eq!(geometry.hit_test(page, label.x, label.baseline), None);
    }
}

#[test]
fn visible_outline_and_point_units_are_deterministic() {
    let mut layout = session();
    let mut painter = PagePainter::default();
    let snapshot = layout.layout_pages(&["A A".into()], spec()).unwrap();
    let svg = painter.paint_page_svg(&layout, &snapshot, 0).unwrap();
    let doc = Document::parse(&svg).unwrap();
    let root = doc.root_element();
    assert_eq!(
        root.tag_name().namespace(),
        Some("http://www.w3.org/2000/svg")
    );
    assert_eq!(root.attribute("viewBox"), Some("0 0 6401 4800"));
    assert_eq!(root.attribute("width"), Some("100.015625pt"));
    assert_eq!(root.attribute("height"), Some("75pt"));
    assert_eq!(elements(&doc, "text").count(), 0);
    assert_eq!(
        elements(&doc, "rect").next().unwrap().attribute("fill"),
        Some("white")
    );
    assert_eq!(
        elements(&doc, "g").next().unwrap().attribute("fill"),
        Some("black")
    );
    let paths: Vec<_> = elements(&doc, "path").collect();
    let uses: Vec<_> = elements(&doc, "use").collect();
    // One real DejaVu A outline (outer contour and counter), shared by
    // two placements. The shaped space has an advance but no ink.
    assert_eq!(paths.len(), 1);
    let a = paths[0];
    assert_eq!(
        a.attribute("d"),
        Some(
            "M700 1294L426 551L975 551L700 1294ZM586 1493L815 1493L1384 0L1174 0L1038 383L365 383L229 0L16 0L586 1493Z"
        )
    );
    assert_eq!(uses.len(), 2);
    for (placed, glyph) in uses
        .into_iter()
        .zip(snapshot.layout.paragraphs[0][0].glyphs.iter().step_by(2))
    {
        let row = &snapshot.rows[0][0];
        assert_eq!(
            placed.attribute("href").unwrap().strip_prefix('#'),
            a.attribute("id")
        );
        assert_eq!(
            placed.attribute("transform"),
            Some(
                format!(
                    "translate({} {}) scale(0.375 -0.375)",
                    row.x + glyph.x,
                    row.baseline + glyph.y
                )
                .as_str()
            )
        );
    }

    // A different page may have warmed more definitions; unused ones never
    // leak into a later SVG. Clearing both caches is byte-preserving, too.
    let other = layout.layout_pages(&["XY".into()], spec()).unwrap();
    assert_ne!(painter.paint_page_svg(&layout, &other, 0).unwrap(), svg);
    assert_eq!(painter.paint_page_svg(&layout, &snapshot, 0).unwrap(), svg);
    painter.clear_cache();
    layout.clear_caches();
    let cold = layout.layout_pages(&["A A".into()], spec()).unwrap();
    assert_eq!(painter.paint_page_svg(&layout, &cold, 0).unwrap(), svg);
}

#[test]
fn whitespace_rows_keep_the_sheet_without_emitting_ink() {
    let mut layout = session();
    let snapshot = layout.layout_pages(&["   ".into()], spec()).unwrap();
    assert!(!snapshot.rows[0].is_empty());
    assert_eq!(snapshot.is_parity_blank(0), Some(false));

    let svg = PagePainter::default()
        .paint_page_svg(&layout, &snapshot, 0)
        .unwrap();
    let doc = Document::parse(&svg).unwrap();
    assert_eq!(
        doc.root_element().attribute("viewBox"),
        Some("0 0 6401 4800")
    );
    assert_eq!(elements(&doc, "rect").count(), 1);
    assert_eq!(elements(&doc, "path").count(), 0);
    assert_eq!(elements(&doc, "use").count(), 0);
}

#[test]
fn mixed_run_sizes_use_each_glyphs_scale_and_positions() {
    let mut layout = session();
    let opened = layout
        .open_sized_pages(fixture!("physical-font-sizes"))
        .unwrap();
    let snapshot = opened.geometry();
    let svg = PagePainter::default()
        .paint_page_svg(&layout, snapshot, 0)
        .unwrap();
    let doc = Document::parse(&svg).unwrap();
    let mut actual = elements(&doc, "use");
    let mut sizes = Vec::new();
    let font = ttf_parser::Face::parse(FONT, 0).unwrap();
    for row in snapshot.rows[0].iter().filter(|row| row.paragraph == 0) {
        let line = &snapshot.layout.paragraphs[row.paragraph][row.line];
        for glyph in &line.glyphs {
            if font
                .glyph_bounding_box(ttf_parser::GlyphId(glyph.id as u16))
                .is_none()
            {
                continue;
            }
            let scale = match glyph.font_size {
                672 => "0.328125",
                1248 => "0.609375",
                size => panic!("unexpected fixture size {size}"),
            };
            sizes.push(glyph.font_size);
            let placed = actual.next().unwrap();
            assert_eq!(
                placed.attribute("transform"),
                Some(
                    format!(
                        "translate({} {}) scale({scale} -{scale})",
                        row.x + glyph.x,
                        row.baseline + glyph.y
                    )
                    .as_str()
                )
            );
        }
    }
    assert!(sizes.contains(&672) && sizes.contains(&1248));
}

#[test]
fn both_sheets_keep_mixed_sizes_on_their_own_baselines() {
    let mut layout = session();
    let opened = layout
        .open_sized_section_pages(fixture!("physical-renderer-mixed-sections"))
        .unwrap();
    let snapshot = opened.geometry();
    assert_eq!(snapshot.rows.len(), 2);
    let font = ttf_parser::Face::parse(FONT, 0).unwrap();
    let mut painter = PagePainter::default();
    for (page, paragraph, view_box) in [(0, 0, "0 0 5120 5760"), (1, 3, "0 0 7936 7040")] {
        let svg = painter.paint_page_svg(&layout, snapshot, page).unwrap();
        let doc = Document::parse(&svg).unwrap();
        assert_eq!(doc.root_element().attribute("viewBox"), Some(view_box));
        let row = snapshot.rows[page]
            .iter()
            .find(|row| row.paragraph == paragraph)
            .unwrap();
        let glyphs = &snapshot.layout.paragraphs[paragraph][row.line].glyphs;
        assert_eq!(glyphs.len(), 2);
        for (glyph, ch, size, scale) in [
            (&glyphs[0], 'A', 768, "0.375"),
            (&glyphs[1], 'X', 1248, "0.609375"),
        ] {
            assert_eq!(glyph.font_size, size);
            assert_eq!(glyph.y, 0);
            let id = font.glyph_index(ch).unwrap().0;
            let href = format!("#f0g{id}");
            let transform = format!(
                "translate({} {}) scale({scale} -{scale})",
                row.x + glyph.x,
                row.baseline,
            );
            assert!(elements(&doc, "use").any(|node| {
                node.attribute("href") == Some(href.as_str())
                    && node.attribute("transform") == Some(transform.as_str())
            }));
        }
    }
}

#[test]
fn face_ids_are_local_to_a_session_and_glyph_ids_can_collide() {
    let fixture = fixture!("physical-direct-faces");
    let catalog = |a: &[u8], b: &[u8]| {
        LayoutSession::with_direct_fonts(
            "Layout Primary".into(),
            a.to_vec(),
            "Layout Alternate".into(),
            b.to_vec(),
            768,
        )
        .unwrap()
    };
    let mut layout = catalog(FONT, ALT);
    let opened = layout.open_direct_font_pages(fixture).unwrap();
    let snapshot = opened.geometry();
    let mut painter = PagePainter::default();
    let mut outlines = [None, None];
    // Both faces shape the fixture's 'S' to the same numeric glyph ID.
    let glyph_id = |bytes| {
        ttf_parser::Face::parse(bytes, 0)
            .unwrap()
            .glyph_index('S')
            .unwrap()
            .0
    };
    let id = glyph_id(FONT);
    assert_eq!(id, glyph_id(ALT));
    for page in 0..snapshot.rows.len() {
        let svg = painter.paint_page_svg(&layout, snapshot, page).unwrap();
        let doc = Document::parse(&svg).unwrap();
        for (slot, expected_scale) in ["0.375", "0.768"].into_iter().enumerate() {
            let id = format!("f{slot}g{id}");
            if let Some(path) = elements(&doc, "path").find(|p| p.attribute("id") == Some(&id)) {
                outlines[slot] = Some(path.attribute("d").unwrap().to_owned());
                assert!(elements(&doc, "use").any(|u| {
                    u.attribute("href") == Some(&format!("#{id}"))
                        && u.attribute("transform")
                            .unwrap()
                            .ends_with(&format!("scale({expected_scale} -{expected_scale})"))
                }));
            }
        }
    }
    assert_ne!(outlines[0].as_ref().unwrap(), outlines[1].as_ref().unwrap());
    let mut swapped = catalog(ALT, FONT);
    let swapped_opened = swapped.open_direct_font_pages(fixture).unwrap();
    assert_eq!(
        painter.paint_page_svg(&swapped, snapshot, 0),
        Err(RenderError::ForeignSnapshot)
    );
    let svg = painter
        .paint_page_svg(&swapped, swapped_opened.geometry(), 0)
        .unwrap();
    assert_eq!(
        svg,
        PagePainter::default()
            .paint_page_svg(&swapped, swapped_opened.geometry(), 0)
            .unwrap()
    );
    assert_ne!(svg, painter.paint_page_svg(&layout, snapshot, 0).unwrap());
}

#[test]
fn a_row_can_paint_colliding_glyph_ids_from_two_weight_slots() {
    const BOLD: &[u8] = include_bytes!("../../rocx-layout/tests/fonts/DejaVuSans-Bold-subset.ttf");
    let scene = |alternate: &[u8]| {
        let mut layout = LayoutSession::with_direct_fonts(
            "Primary".into(),
            FONT.to_vec(),
            "Alternate".into(),
            alternate.to_vec(),
            768,
        )
        .unwrap();
        let mut snapshot = layout.layout_pages(&["A A".into()], spec()).unwrap();
        // Inject the shaped slot at the painter boundary. DOCX openers
        // still admit only homogeneous faces; the layout tests exercise
        // real mixed shaping and advances separately.
        let line = &mut Arc::make_mut(&mut snapshot.layout.paragraphs[0])[0];
        assert_eq!((line.glyphs[0].id, line.glyphs[2].id), (34, 34));
        line.glyphs[2].font_slot = 1;
        assert_eq!(snapshot.paragraph_font_slot(0), Some(0));
        (layout, snapshot)
    };
    let mut painter = PagePainter::default();
    let (previous, previous_snapshot) = scene(ALT);
    let previous_svg = painter
        .paint_page_svg(&previous, &previous_snapshot, 0)
        .unwrap();
    let (layout, snapshot) = scene(BOLD);
    assert_eq!(
        painter.paint_page_svg(&previous, &snapshot, 0),
        Err(RenderError::ForeignSnapshot),
    );
    let svg = painter.paint_page_svg(&layout, &snapshot, 0).unwrap();
    assert_eq!(
        svg,
        PagePainter::default()
            .paint_page_svg(&layout, &snapshot, 0)
            .unwrap()
    );
    assert_ne!(svg, previous_svg);
    let doc = Document::parse(&svg).unwrap();
    for (slot, bytes) in [FONT, BOLD].into_iter().enumerate() {
        let face = ttf_parser::Face::parse(bytes, 0).unwrap();
        let id = format!("f{slot}g34");
        let path = elements(&doc, "path")
            .find(|p| p.attribute("id") == Some(&id))
            .unwrap();
        let expected = rocx_layout::outline::svg_path(&face, 34).unwrap();
        assert_eq!(path.attribute("d"), Some(expected.as_str()));
        let glyph = &snapshot.layout.paragraphs[0][0].glyphs[slot * 2];
        let row = &snapshot.rows[0][0];
        let transform = format!(
            "translate({} {}) scale(0.375 -0.375)",
            row.x + glyph.x,
            row.baseline + glyph.y
        );
        assert!(elements(&doc, "use").any(|node| {
            node.attribute("href") == Some(&format!("#{id}"))
                && node.attribute("transform") == Some(&transform)
        }));
    }
    let mut malformed = snapshot.clone();
    Arc::make_mut(&mut malformed.layout.paragraphs[0])[0].glyphs[2].font_slot = 2;
    assert_eq!(
        painter.paint_page_svg(&layout, &malformed, 0),
        Err(RenderError::MissingFace { slot: 2 }),
    );
}

#[test]
fn uses_actual_sheet_dimensions_and_supports_a_real_parity_blank() {
    let mut layout = session();
    let opened = layout
        .open_sized_section_pages(fixture!("physical-next-page-sections"))
        .unwrap();
    let mut painter = PagePainter::default();
    for (page, view_box, w, h) in [
        (0, "0 0 5120 5760", "80pt", "90pt"),
        (1, "0 0 7936 7040", "124pt", "110pt"),
    ] {
        let svg = painter
            .paint_page_svg(&layout, opened.geometry(), page)
            .unwrap();
        let doc = Document::parse(&svg).unwrap();
        let root = doc.root_element();
        assert_eq!(root.attribute("viewBox"), Some(view_box));
        assert_eq!(root.attribute("width"), Some(w));
        assert_eq!(root.attribute("height"), Some(h));
        assert!(elements(&doc, "use").next().is_some());
    }
    let odd = layout
        .open_sized_section_pages(fixture!("physical-odd-page-section"))
        .unwrap();
    let blank = (0..odd.geometry().rows.len())
        .find(|&i| odd.geometry().is_parity_blank(i) == Some(true))
        .unwrap();
    let svg = painter
        .paint_page_svg(&layout, odd.geometry(), blank)
        .unwrap();
    let doc = Document::parse(&svg).unwrap();
    assert_eq!(elements(&doc, "rect").count(), 1);
    assert_eq!(elements(&doc, "use").count(), 0);
}

#[test]
fn direct_run_colors_repaint_the_same_positions_and_outlines() {
    let mut layout = session();
    let mut painter = PagePainter::default();
    let original = layout
        .open_sized_section_pages(fixture!("physical-direct-run-colors"))
        .unwrap();
    let alternate = layout
        .open_sized_section_pages(fixture!("physical-direct-run-colors-alternate"))
        .unwrap();
    assert_eq!(original.geometry().rows, alternate.geometry().rows);
    let mut colored_glyphs = [0; 2];
    let mut default_glyphs = 0;
    for page in 0..original.geometry().rows.len() {
        let before = painter
            .paint_page_svg(&layout, original.geometry(), page)
            .unwrap();
        let after = painter
            .paint_page_svg(&layout, alternate.geometry(), page)
            .unwrap();
        let doc = Document::parse(&before).unwrap();
        for placed in elements(&doc, "use") {
            match placed.attribute("fill") {
                Some("#c02030") => colored_glyphs[0] += 1,
                Some("#2050b0") => colored_glyphs[1] += 1,
                None => default_glyphs += 1,
                fill => panic!("unexpected fill: {fill:?}"),
            }
        }
        assert_eq!(
            before
                .replace(r##"fill="#c02030""##, r##"fill="#a03050""##)
                .replace(r##"fill="#2050b0""##, r##"fill="#3070c0""##),
            after
        );
    }
    assert_eq!(colored_glyphs, [5, 5]);
    assert!(default_glyphs > 0);
}

#[test]
fn direct_underlines_paint_after_glyphs_without_moving_them() {
    let mut layout = session();
    let mut painter = PagePainter::default();
    let underline = layout
        .open_sized_section_pages(fixture!("physical-direct-underlines"))
        .unwrap();
    let plain = layout
        .open_sized_section_pages(fixture!("physical-direct-underlines-plain"))
        .unwrap();
    let geometry = underline.geometry();
    assert_eq!(geometry.rows, plain.geometry().rows);
    let mut fills = Vec::new();
    for page in 0..geometry.rows.len() {
        let text = painter.paint_page_svg(&layout, geometry, page).unwrap();
        let plain_text = painter
            .paint_page_svg(&layout, plain.geometry(), page)
            .unwrap();
        let doc = Document::parse(&text).unwrap();
        let plain_doc = Document::parse(&plain_text).unwrap();
        let decorated = elements(&doc, "g").next().unwrap();
        let mut children = decorated.children().filter(|node| node.is_element());
        for glyph in elements(&plain_doc, "use") {
            let actual = children.next().unwrap();
            assert!(actual.has_tag_name("use"));
            for name in ["href", "transform", "fill"] {
                assert_eq!(actual.attribute(name), glyph.attribute(name));
            }
        }
        let rects: Vec<_> = children.collect();
        let segments = geometry.page_underlines(page).unwrap();
        assert_eq!(rects.len(), segments.len());
        for (rect, segment) in rects.into_iter().zip(segments) {
            assert!(rect.has_tag_name("rect"));
            for (name, value) in [
                ("x", i64::from(segment.left)),
                ("y", segment.top),
                ("width", i64::from(segment.right) - i64::from(segment.left)),
                ("height", segment.thickness),
            ] {
                assert_eq!(rect.attribute(name).unwrap().parse::<i64>().unwrap(), value);
            }
            fills.push(rect.attribute("fill").map(str::to_owned));
        }
    }
    assert_eq!(
        fills,
        [None, Some("#253c99".into()), Some("#253c99".into())]
    );
}

#[test]
fn section_borders_preserve_the_body_and_paint_on_the_declared_side() {
    let mut layout = session();
    let mut painter = PagePainter::default();
    let plain = layout
        .open_sized_section_pages(fixture!("physical-page-borders-plain"))
        .unwrap();
    let bordered = layout
        .open_sized_section_pages(fixture!("physical-page-borders"))
        .unwrap();
    for (page, count) in [4, 0, 0, 0, 0, 2].into_iter().enumerate() {
        let svg = painter
            .paint_page_svg(&layout, bordered.geometry(), page)
            .unwrap();
        let unchanged = painter
            .paint_page_svg(&layout, plain.geometry(), page)
            .unwrap();
        let doc = Document::parse(&svg).unwrap();
        let children: Vec<_> = doc
            .root_element()
            .children()
            .filter(|node| node.is_element())
            .collect();
        let body = children
            .iter()
            .position(|node| node.has_tag_name("g"))
            .unwrap();
        assert_eq!(children.len(), 3 + count);
        assert_eq!(body, if page == 0 { 6 } else { 2 });
        let main_only = svg
            .split_inclusive('\n')
            .filter(|line| !line.starts_with("<line x1=") && !line.starts_with("<rect x="))
            .collect::<String>();
        assert_eq!(main_only, unchanged);
        if count == 0 {
            continue;
        }
        let edge = if page == 0 { children[2] } else { children[3] };
        let solid = children[4];
        assert!(edge.has_tag_name("line") && solid.has_tag_name("rect"));
        assert_eq!(edge.attribute("stroke-dasharray"), Some("192 128"));
        assert_eq!(edge.attribute("stroke-linecap"), Some("butt"));
        let (x, top, bottom, dash_color, fill, height) = if page == 0 {
            ("288", "384", "6016", "#606060", "#203060", "96")
        } else {
            ("1184", "1056", "5184", "#004488", "#884422", "32")
        };
        assert_eq!(edge.attribute("x1"), Some(x));
        assert_eq!(edge.attribute("x2"), Some(x));
        assert_eq!(edge.attribute("y1"), Some(top));
        assert_eq!(edge.attribute("y2"), Some(bottom));
        assert_eq!(edge.attribute("stroke"), Some(dash_color));
        assert_eq!(solid.attribute("fill"), Some(fill));
        assert_eq!(solid.attribute("height"), Some(height));
    }
}

#[test]
fn image_only_sheets_embed_the_original_media_at_its_declared_extent() {
    let mut layout = session();
    let mut painter = PagePainter::default();
    for (bytes, mime, name) in [
        (
            fixture!("physical-inline-png").as_slice(),
            "image/png",
            "word/media/image1.png",
        ),
        (
            fixture!("physical-inline-jpeg").as_slice(),
            "image/jpeg",
            "word/media/image1.jpg",
        ),
        (
            fixture!("physical-inline-gif").as_slice(),
            "image/gif",
            "word/media/image1.gif",
        ),
    ] {
        let opened = layout.open_sized_section_pages(bytes).unwrap();
        let geometry = opened.geometry();
        let svg = painter.paint_page_svg(&layout, geometry, 1).unwrap();
        let doc = Document::parse(&svg).unwrap();
        let [image] = elements(&doc, "image").collect::<Vec<_>>()[..] else {
            panic!("expected one embedded image definition");
        };
        assert!(image.parent_element().unwrap().has_tag_name("defs"));
        assert_eq!(image.attribute("preserveAspectRatio"), Some("none"));
        let uri = image.attribute("href").unwrap();
        let encoded = uri.strip_prefix(&format!("data:{mime};base64,")).unwrap();
        assert_eq!(
            STANDARD.decode(encoded).unwrap(),
            geometry.image_bytes(name).unwrap()
        );
        assert_eq!(elements(&doc, "path").count(), 0);
        let [placed] = elements(&doc, "use").collect::<Vec<_>>()[..] else {
            panic!("expected one image placement");
        };
        assert_eq!(placed.attribute("href"), Some("#m0"));
        assert_eq!(
            placed.attribute("transform"),
            Some("translate(640 640) scale(2560 2176)")
        );
        assert!(geometry.hit_test(1, 640, 640).is_none());
    }
}

#[test]
fn column_separator_adds_one_vertical_rule_without_moving_text() {
    let mut layout = session();
    let plain = layout
        .open_sized_section_pages(fixture!("physical-equal-columns"))
        .unwrap();
    let ruled = layout
        .open_sized_section_pages(fixture!("physical-equal-columns-separator"))
        .unwrap();
    let mut painter = PagePainter::default();
    for (page, bottom) in [(0, 2560), (1, 1374)] {
        let base = painter
            .paint_page_svg(&layout, plain.geometry(), page)
            .unwrap();
        let paint = painter
            .paint_page_svg(&layout, ruled.geometry(), page)
            .unwrap();
        let doc = Document::parse(&paint).unwrap();
        let [line] = elements(&doc, "line").collect::<Vec<_>>()[..] else {
            panic!("expected one visible gutter rule");
        };
        let bottom = bottom.to_string();
        for (key, value) in [
            ("data-column-separator", ""),
            ("x1", "2560"),
            ("x2", "2560"),
            ("y1", "480"),
            ("y2", bottom.as_str()),
            ("stroke", "black"),
            ("stroke-width", "13"),
        ] {
            assert_eq!(line.attribute(key), Some(value));
        }
        let range = line.range();
        assert_eq!(
            [&paint[..range.start], &paint[range.end + 1..]].concat(),
            base
        );
    }
}

#[test]
fn selected_margin_stories_paint_with_exact_ink_on_each_sheet() {
    let mut layout = LayoutSession::with_direct_fonts(
        "Layout Primary".into(),
        FONT.to_vec(),
        "Layout Alternate".into(),
        ALT.to_vec(),
        768,
    )
    .unwrap();
    let mut painter = PagePainter::default();
    let face = ttf_parser::Face::parse(FONT, 0).unwrap();
    for (bytes, named) in [
        (fixture!("physical-default-page-stories").as_slice(), false),
        (fixture!("physical-variant-page-stories"), false),
        (fixture!("physical-colored-page-stories"), false),
        (fixture!("physical-odd-page-section"), false),
        (fixture!("physical-named-page-stories"), true),
    ] {
        let opened = if named {
            layout.open_direct_font_section_pages(bytes)
        } else {
            layout.open_sized_section_pages(bytes)
        }
        .unwrap();
        let geometry = opened.geometry();
        for page in 0..geometry.rows.len() {
            let svg = painter.paint_page_svg(&layout, geometry, page).unwrap();
            let doc = Document::parse(&svg).unwrap();
            if named && page == 0 {
                assert!(
                    elements(&doc, "use")
                        .any(|ink| ink.attribute("href").unwrap().starts_with("#f1g"))
                );
            }
            let placements = elements(&doc, "g")
                .filter_map(|g| Some((g.attribute("data-story")?, g)))
                .collect::<Vec<_>>();
            let mut remaining = placements.into_iter();
            for kind in [StoryKind::Header, StoryKind::Footer] {
                let Some(story) = geometry.page_story(page, kind) else {
                    continue;
                };
                let (name, group) = remaining.next().expect("selected story paints");
                assert_eq!(name, kind.as_str());
                assert_eq!(group.attribute("fill"), Some("black"));
                let mut ink = group.children().filter(|node| node.has_tag_name("use"));
                for (row_index, row) in story.rows.iter().enumerate() {
                    assert!(geometry.hit_test(page, row.x, row.top).is_none());
                    let line = &story.layout.paragraphs[row.paragraph][row.line];
                    for (glyph, g) in line.glyphs.iter().enumerate() {
                        let id = g.id.try_into().unwrap();
                        if face.glyph_bounding_box(ttf_parser::GlyphId(id)).is_none() {
                            continue;
                        }
                        let placed = ink.next().expect("visible story glyph paints");
                        let scale = f64::from(g.font_size) / f64::from(face.units_per_em());
                        let href = format!("#f0g{id}");
                        let transform = format!(
                            "translate({} {}) scale({scale} -{scale})",
                            row.x + g.x,
                            row.baseline + g.y,
                        );
                        assert_eq!(placed.attribute("href"), Some(href.as_str()));
                        assert_eq!(placed.attribute("transform"), Some(transform.as_str()));
                        let color = story.glyph_colors.iter().find_map(|span| {
                            (span.row == row_index && (span.start..span.end).contains(&glyph)).then(
                                || {
                                    let [r, g, b] = span.rgb;
                                    format!("#{r:02x}{g:02x}{b:02x}")
                                },
                            )
                        });
                        assert_eq!(placed.attribute("fill"), color.as_deref());
                    }
                }
                assert!(ink.next().is_none(), "unused story glyph painted");
            }
            assert!(remaining.next().is_none(), "unused story painted");
            if geometry.is_parity_blank(page) == Some(true) {
                assert_eq!(elements(&doc, "use").count(), 0);
            }
        }
    }
}

#[test]
fn generated_labels_paint_once_per_item_in_the_layout_gutter() {
    let mut layout = session();
    let mut painter = PagePainter::default();
    let face = ttf_parser::Face::parse(FONT, 0).unwrap();
    for bytes in [
        fixture!("physical-decimal-lists").as_slice(),
        fixture!("physical-letter-lists"),
        fixture!("physical-roman-lists"),
        fixture!("physical-two-level-lists"),
    ] {
        let opened = layout.open_sized_section_pages(bytes).unwrap();
        let geometry = opened.geometry();
        let mut saw_labels = false;
        for (page, rows) in geometry.rows.iter().enumerate() {
            let labels = geometry.page_list_labels(page).unwrap();
            saw_labels |= !labels.is_empty();
            let svg = painter.paint_page_svg(&layout, geometry, page).unwrap();
            let doc = Document::parse(&svg).unwrap();
            let mut groups = elements(&doc, "g").filter(|g| g.has_attribute("data-list-label"));
            for label in labels {
                let group = groups.next().expect("one group per generated label");
                assert_eq!(
                    group.attribute("data-list-label"),
                    Some(label.paragraph.to_string().as_str())
                );
                assert_eq!(group.attribute("fill"), Some("black"));
                let row = rows
                    .iter()
                    .find(|row| row.paragraph == label.paragraph && row.line == 0)
                    .unwrap();
                assert!(label.x < row.x);
                assert_eq!(label.baseline, row.baseline);
                assert_eq!(geometry.hit_test(page, label.x, row.top), None);
                let ink = group
                    .children()
                    .filter(|n| n.has_tag_name("use"))
                    .collect::<Vec<_>>();
                assert_eq!(ink.len(), label.glyphs.len());
                for (node, glyph) in ink.iter().zip(&label.glyphs) {
                    let scale = f64::from(glyph.font_size) / f64::from(face.units_per_em());
                    let href = format!("#f0g{}", glyph.id);
                    let position = format!(
                        "translate({} {}) scale({scale} -{scale})",
                        label.x + glyph.x,
                        label.baseline + glyph.y
                    );
                    assert_eq!(node.attribute("href"), Some(href.as_str()));
                    assert_eq!(node.attribute("transform"), Some(position.as_str()));
                }
            }
            assert!(
                groups.next().is_none(),
                "continuations do not duplicate labels"
            );
        }
        assert!(saw_labels);
    }
}

#[test]
fn footnote_markers_and_stories_paint_without_becoming_body_hits() {
    let mut layout = session();
    let mut painter = PagePainter::default();
    let face = ttf_parser::Face::parse(FONT, 0).unwrap();
    for bytes in [
        fixture!("physical-direct-footnote-long").as_slice(),
        fixture!("physical-multiple-footnotes"),
        fixture!("physical-multiple-footnotes-spill"),
        fixture!("physical-footnote-numbering-upper-roman"),
        fixture!("physical-footnote-paragraphs"),
    ] {
        let opened = layout.open_sized_section_pages(bytes).unwrap();
        let geometry = opened.geometry();
        let mut counted = 0;
        for page in 0..geometry.rows.len() {
            let notes = geometry.page_footnotes(page).unwrap();
            let svg = painter.paint_page_svg(&layout, geometry, page).unwrap();
            let doc = Document::parse(&svg).unwrap();
            let mut groups = elements(&doc, "g").filter(|g| g.has_attribute("data-footnote"));
            for note in notes {
                let group = groups.next().expect("paint one group per placed note");
                assert_eq!(
                    group.attribute("data-footnote"),
                    Some(note.number.to_string().as_str())
                );
                assert_eq!(group.attribute("fill"), Some("black"));
                assert_eq!(
                    geometry.hit_test(page, note.marker_x, note.marker_baseline),
                    None
                );
                let mut ink = group.children().filter(|node| node.has_tag_name("use"));
                let mut check_line = |left, baseline, glyphs: &[rocx_layout::Glyph]| {
                    for glyph in glyphs {
                        let id = glyph.id.try_into().unwrap();
                        if face.glyph_bounding_box(ttf_parser::GlyphId(id)).is_none() {
                            continue;
                        }
                        let node = ink.next().expect("note glyph should have ink");
                        let scale = f64::from(glyph.font_size) / f64::from(face.units_per_em());
                        let href = format!("#f0g{id}");
                        let transform = format!(
                            "translate({} {}) scale({scale} -{scale})",
                            left + glyph.x,
                            baseline + glyph.y
                        );
                        assert_eq!(node.attribute("href"), Some(href.as_str()));
                        assert_eq!(node.attribute("transform"), Some(transform.as_str()));
                    }
                };
                check_line(note.marker_x, note.marker_baseline, &note.marker[0].glyphs);
                for row in &*note.story.rows {
                    assert_eq!(geometry.hit_test(page, row.x, row.top), None);
                    let line = &note.story.layout.paragraphs[row.paragraph][row.line];
                    check_line(row.x, row.baseline, &line.glyphs);
                }
                assert!(ink.next().is_none());
            }
            assert!(groups.next().is_none());
            counted += notes.len();
        }
        assert!(counted > 0);
    }
}

#[test]
fn tables_paint_only_placed_cell_lines_without_adding_body_offsets() {
    let mut layout = session();
    let mut painter = PagePainter::default();
    let face = ttf_parser::Face::parse(FONT, 0).unwrap();
    let fixtures: &[(&[u8], usize)] = &[
        (fixture!("physical-fixed-grid-table"), 3),
        (fixture!("physical-horizontal-table-span"), 2),
        (fixture!("physical-vertical-table-merge"), 3),
        (fixture!("physical-repeated-table-headers"), 4),
        (fixture!("physical-table-row-fragments"), 2),
    ];
    for &(bytes, pages) in fixtures {
        let opened = layout.open_sized_section_pages(bytes).unwrap();
        let geometry = opened.geometry();
        assert_eq!(geometry.rows.len(), pages);
        let point = |paragraph, offset| TextPoint { paragraph, offset };
        let selection = || geometry.selection_rects(point(0, 0), point(2, 5)).unwrap();
        let before = selection();
        assert_eq!(before.len(), 2, "select only Before and After");
        assert_eq!(
            before.iter().map(|rect| rect.page).collect::<Vec<_>>(),
            [0, pages - 1]
        );
        assert_eq!(geometry.caret_box(point(1, 0), Affinity::Downstream), None);
        for page in 0..pages {
            let svg = painter.paint_page_svg(&layout, geometry, page).unwrap();
            assert_eq!(
                painter.paint_page_svg(&layout, geometry, page).unwrap(),
                svg
            );
            let doc = Document::parse(&svg).unwrap();
            let rows = geometry.page_table_rows(page).unwrap();
            let groups = elements(&doc, "g")
                .filter(|node| node.has_attribute("data-table-row"))
                .collect::<Vec<_>>();
            assert_eq!(groups.len(), rows.len());
            assert_eq!(
                elements(&doc, "rect").count(),
                1,
                "only the paper, no grid or fills"
            );
            assert_eq!(elements(&doc, "text").count(), 0);
            if let Some(group) = groups.first() {
                let table_layer = group.parent_element().unwrap();
                let body_layer = table_layer.prev_sibling_element().unwrap();
                assert_eq!(body_layer.attribute("fill"), Some("black"));
                assert_eq!(
                    body_layer.first_element_child().is_none(),
                    geometry.rows[page].is_empty()
                );
                assert_eq!(table_layer.attribute("pointer-events"), Some("none"));
                assert_eq!(table_layer.attribute("fill"), Some("black"));
            }
            for (group, row) in groups.into_iter().zip(rows) {
                for (key, expected) in [
                    ("data-table-row", row.row),
                    ("data-body-index", row.body_index),
                    ("data-fragment-start", row.fragment_start),
                    ("data-fragment-end", row.fragment_end),
                ] {
                    assert_eq!(group.attribute(key), Some(expected.to_string().as_str()));
                }
                assert_eq!(
                    group.attribute("data-repeated-header"),
                    row.repeated_header.then_some("true")
                );
                let cells = group
                    .children()
                    .filter(Node::is_element)
                    .collect::<Vec<_>>();
                assert_eq!(cells.len(), row.cells.len());
                for (index, (node, cell)) in cells.into_iter().zip(&row.cells).enumerate() {
                    assert_eq!(
                        node.attribute("data-table-cell"),
                        Some(index.to_string().as_str())
                    );
                    let span = (cell.row_span != 1).then(|| cell.row_span.to_string());
                    assert_eq!(node.attribute("data-table-row-span"), span.as_deref());
                    let mut ink = node.children().filter(|node| node.has_tag_name("use"));
                    for placed in &cell.rows {
                        assert_eq!(geometry.hit_test(page, placed.x, placed.top), None);
                        for glyph in &cell.lines[placed.line].glyphs {
                            let id = glyph.id.try_into().unwrap();
                            if face.glyph_bounding_box(ttf_parser::GlyphId(id)).is_none() {
                                continue;
                            }
                            let glyph_ink = ink.next().expect("missing placed cell glyph");
                            let scale = f64::from(glyph.font_size) / f64::from(face.units_per_em());
                            let href = format!("#f0g{id}");
                            let transform = format!(
                                "translate({} {}) scale({scale} -{scale})",
                                placed.x + glyph.x,
                                placed.baseline + glyph.y
                            );
                            assert_eq!(glyph_ink.attribute("href"), Some(href.as_str()));
                            assert_eq!(glyph_ink.attribute("transform"), Some(transform.as_str()));
                        }
                    }
                    assert!(
                        ink.next().is_none(),
                        "must not duplicate or add unplaced glyphs"
                    );
                }
            }
        }
        assert_eq!(selection(), before);
    }
}

#[test]
fn inert_table_look_matches_control_geometry_ink_and_hits() {
    let mut layout = session();
    let mut painter = PagePainter::default();
    let control = layout
        .open_sized_section_pages(fixture!("physical-table-look-control"))
        .unwrap();
    let bytes = fixture!("physical-table-look-inert");
    let warm = layout.open_sized_section_pages(bytes).unwrap();
    let mut cold_layout = LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0).unwrap();
    let cold = cold_layout.open_sized_section_pages(bytes).unwrap();
    let snapshot = warm.geometry();
    assert_eq!(snapshot.rows, control.geometry().rows);
    assert_eq!(snapshot.rows, cold.geometry().rows);
    assert_eq!(snapshot.rows.len(), 4);
    assert_eq!(snapshot.layout.reuse.page_hits, 4);
    let [repeated, spanning] = snapshot.page_table_rows(2).unwrap() else {
        panic!("expected the repeated header above a horizontally spanned data row");
    };
    assert!(repeated.repeated_header);
    assert!(!spanning.repeated_header);
    let [merged] = spanning.cells.as_slice() else {
        panic!("expected a single spanned cell");
    };
    assert_eq!(merged.width, 5120);

    for page in 0..snapshot.rows.len() {
        let rows = snapshot.page_table_rows(page).unwrap();
        assert_eq!(Some(rows), control.geometry().page_table_rows(page));
        assert_eq!(Some(rows), cold.geometry().page_table_rows(page));
        let svg = painter.paint_page_svg(&layout, snapshot, page).unwrap();
        assert_eq!(
            svg,
            painter
                .paint_page_svg(&layout, control.geometry(), page)
                .unwrap()
        );
        for line in rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.rows) {
            assert_eq!(snapshot.hit_test(page, line.x, line.top), None);
        }
    }
    let caret = snapshot
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    assert_eq!(
        snapshot.hit_test(caret.page, caret.x, caret.top),
        Some((2, 2))
    );
    assert_eq!(
        warm.preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap(),
        cold.preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap()
    );
    assert_eq!(
        layout
            .open_sized_section_pages(fixture!("physical-table-look-conditional"))
            .err()
            .unwrap(),
        "styles: unsupported default table style property w:tblStylePr"
    );
}

#[test]
fn default_table_margins_match_direct_geometry_ink_and_hits() {
    let mut layout = session();
    let mut painter = PagePainter::default();
    let direct = layout
        .open_sized_section_pages(fixture!("physical-table-margins-direct"))
        .unwrap();
    let bytes = fixture!("physical-table-margins-inherited");
    let inherited = layout.open_sized_section_pages(bytes).unwrap();
    let mut cold_layout = LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0).unwrap();
    let cold = cold_layout.open_sized_section_pages(bytes).unwrap();
    let snapshot = inherited.geometry();
    assert_eq!(snapshot.rows, direct.geometry().rows);
    assert_eq!(snapshot.rows, cold.geometry().rows);
    assert_eq!(snapshot.layout.reuse.page_hits, snapshot.rows.len());
    for page in 0..snapshot.rows.len() {
        let rows = snapshot.page_table_rows(page).unwrap();
        assert_eq!(Some(rows), direct.geometry().page_table_rows(page));
        assert_eq!(Some(rows), cold.geometry().page_table_rows(page));
        assert_eq!(
            painter.paint_page_svg(&layout, snapshot, page).unwrap(),
            painter
                .paint_page_svg(&layout, direct.geometry(), page)
                .unwrap(),
        );
        for line in rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.rows) {
            assert_eq!(snapshot.hit_test(page, line.x, line.top), None);
        }
    }
    let overridden = layout
        .open_sized_section_pages(fixture!("physical-table-margins-override"))
        .unwrap();
    for (geometry, (horizontal, vertical)) in
        [(snapshot, (346, 0)), (overridden.geometry(), (128, 128))]
    {
        let first = (0..geometry.rows.len())
            .find_map(|page| geometry.page_table_rows(page).unwrap().first())
            .unwrap();
        let cell = &first.cells[0];
        let line = &cell.rows[0];
        assert_eq!(cell.width, 2560);
        assert_eq!(
            (line.x - cell.x, line.top - first.top),
            (horizontal, vertical)
        );
    }
    let caret = snapshot
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    assert_eq!(
        snapshot.hit_test(caret.page, caret.x, caret.top),
        Some((2, 2))
    );
    assert_eq!(
        inherited
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap(),
        cold.preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap(),
    );
}

#[test]
fn table_layer_keeps_zero_height_continuations_and_precedes_image_ink() {
    let mut layout = session();
    let opened = layout
        .open_sized_section_pages(fixture!("physical-renderer-table-layers"))
        .unwrap();
    let geometry = opened.geometry();
    assert_eq!(geometry.rows.len(), 1);
    assert_eq!(geometry.page_images(0).unwrap().len(), 1);
    let [restart, continuation] = geometry.page_table_rows(0).unwrap() else {
        panic!("expected a restart and its covered row");
    };
    assert!(restart.bottom > restart.top);
    assert_eq!(continuation.top, continuation.bottom);
    let svg = PagePainter::default()
        .paint_page_svg(&layout, geometry, 0)
        .unwrap();
    let doc = Document::parse(&svg).unwrap();
    let layer = elements(&doc, "g")
        .find(|node| node.has_attribute("pointer-events"))
        .unwrap();
    let mut rows = layer.children().filter(Node::is_element);
    let restart = rows.next().unwrap();
    let continuation = rows.next().unwrap();
    assert!(rows.next().is_none());
    assert_eq!(
        restart
            .descendants()
            .filter(|node| node.has_tag_name("use"))
            .count(),
        8
    );
    assert_eq!(
        continuation
            .children()
            .filter(|node| node.attribute("data-table-row-span") == Some("0"))
            .count(),
        2
    );
    assert!(
        !continuation
            .descendants()
            .any(|node| node.has_tag_name("use"))
    );
    assert_eq!(
        layer.next_sibling_element().unwrap().attribute("href"),
        Some("#m0")
    );
}

#[test]
fn wrapped_link_paints_body_glyphs_without_targets_or_interaction_markup() {
    let mut layout = session();
    let mut painter = PagePainter::default();
    let opened = layout
        .open_sized_section_pages(fixture!("physical-direct-hyperlink"))
        .unwrap();
    let alternate = layout
        .open_sized_section_pages(fixture!("physical-direct-hyperlink-alternate"))
        .unwrap();
    let geometry = opened.geometry();
    let links = geometry.page_links(0).unwrap();
    let [first, second] = links else {
        panic!("expected both fragments of the wrapped link");
    };
    assert_ne!(
        first.target,
        alternate.geometry().page_links(0).unwrap()[0].target
    );
    let start = TextPoint {
        paragraph: 0,
        offset: 4,
    };
    let end = TextPoint {
        paragraph: 0,
        offset: 15,
    };
    let selection = || geometry.selection_rects(start, end).unwrap();
    let before = selection();
    assert_eq!(before, [first.rect, second.rect]);
    let face = ttf_parser::Face::parse(FONT, 0).unwrap();
    for page in 0..geometry.rows.len() {
        let svg = painter.paint_page_svg(&layout, geometry, page).unwrap();
        assert_eq!(
            svg,
            painter
                .paint_page_svg(&layout, alternate.geometry(), page)
                .unwrap()
        );
        let doc = Document::parse(&svg).unwrap();
        assert_eq!(elements(&doc, "a").count(), 0);
        assert_eq!(elements(&doc, "rect").count(), 1, "only white paper");
        assert!(!svg.contains("example.invalid"));
        let mut uses = elements(&doc, "use");
        for row in geometry.rows[page].iter() {
            let line = &geometry.layout.paragraphs[row.paragraph][row.line];
            for glyph in &line.glyphs {
                if face
                    .glyph_bounding_box(ttf_parser::GlyphId(glyph.id as u16))
                    .is_some()
                {
                    let node = uses.next().expect("missing body outline");
                    let href = format!("#f0g{}", glyph.id);
                    let transform = format!(
                        "translate({} {}) scale(0.375 -0.375)",
                        row.x + glyph.x,
                        row.baseline + glyph.y
                    );
                    assert_eq!(node.attribute("href"), Some(href.as_str()));
                    assert_eq!(node.attribute("transform"), Some(transform.as_str()));
                }
            }
        }
        assert!(uses.next().is_none());
    }
    assert_eq!(selection(), before);
    let caret = geometry.caret_box(start, Affinity::Downstream).unwrap();
    assert_eq!(
        geometry.hit_test(caret.page, caret.x, caret.top),
        Some((0, 4))
    );
}

#[test]
fn invalid_page_and_glyph_never_produce_svg() {
    let mut layout = session();
    let mut painter = PagePainter::default();
    let mut snapshot = layout.layout_pages(&["A".into()], spec()).unwrap();
    assert_eq!(
        painter.paint_page_svg(&layout, &snapshot, 1),
        Err(RenderError::PageOutOfRange { page: 1 })
    );
    Arc::make_mut(&mut snapshot.layout.paragraphs[0])[0].glyphs[0].id = 1 << 16;
    assert_eq!(
        painter.paint_page_svg(&layout, &snapshot, 0),
        Err(RenderError::InvalidGlyph {
            slot: 0,
            glyph: 1 << 16
        })
    );
    Arc::make_mut(&mut snapshot.rows[0])[0].line = 12;
    assert_eq!(
        painter.paint_page_svg(&layout, &snapshot, 0),
        Err(RenderError::InvalidPageGeometry { page: 0 })
    );
}

#[test]
fn rejects_a_face_advertising_unsupported_svg_glyphs() {
    let mut unsupported = FONT.to_vec();
    // Change only a harmless table's tag. Layout still supplies geometry;
    // paint must reject the face rather than substitute a monochrome path.
    let count = usize::from(u16::from_be_bytes(FONT[4..6].try_into().unwrap()));
    let (records, remainder) = FONT[12..][..count * 16].as_chunks::<16>();
    assert!(remainder.is_empty());
    let mut records = records.to_vec();
    records
        .iter_mut()
        .find(|record| &record[..4] == b"MATH")
        .unwrap()[..4]
        .copy_from_slice(b"SVG ");
    records.sort_unstable();
    unsupported[12..][..count * 16].copy_from_slice(records.as_flattened());
    let mut layout = LayoutSession::new(unsupported, 768).unwrap();
    let snapshot = layout.layout_pages(&["A".into()], spec()).unwrap();
    assert_eq!(
        PagePainter::default().paint_page_svg(&layout, &snapshot, 0),
        Err(RenderError::UnsupportedFace { slot: 0 })
    );
}
