use rocx::editor::{BodyBlock, ImportedDocument, ImportedInlineNode};
use rocx_layout::{Affinity, LayoutSession, TextPoint};

#[test]
fn labeled_shapes_use_the_declared_extent_without_body_offsets() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    for (bytes, geometry, text, diagnostic) in [
        (
            include_bytes!("fixtures/physical-labeled-shape-rectangle.docx").as_slice(),
            "rect",
            "Rect",
            None,
        ),
        (
            include_bytes!("fixtures/physical-labeled-shape-ellipse.docx").as_slice(),
            "ellipse",
            "Oval",
            None,
        ),
        (
            include_bytes!("fixtures/physical-labeled-shape-floating.docx").as_slice(),
            "textBox",
            "First line\nSecond line",
            Some("text box paragraph does not fit its width"),
        ),
        (
            include_bytes!("fixtures/physical-labeled-shape-oversize.docx").as_slice(),
            "rect",
            "Quarterly results for North and East",
            Some("labeled shape text does not fit inside its shape"),
        ),
    ] {
        let doc = ImportedDocument::open(bytes).unwrap();
        let BodyBlock::Paragraph(p) = &doc.body()[1] else {
            panic!("expected a drawing paragraph")
        };
        let [ImportedInlineNode::Run(run)] = p.inline_structure.as_slice() else {
            panic!("expected a single drawing run");
        };
        let shape = run.drawing.as_ref().unwrap();
        assert_eq!(shape.geometry.as_deref(), Some(geometry));
        assert_eq!(shape.shape_text.as_deref(), Some(text));
        assert_eq!(shape.width_emu, Some(72 * 12700));
        assert_eq!(shape.height_emu, Some(44 * 12700));
        if let Some(diagnostic) = diagnostic {
            let error = session.open_sized_section_pages(bytes).err().unwrap();
            assert_eq!(error, format!("body block 1: {diagnostic}"));
            continue;
        }
        let opened = session.open_sized_section_pages(bytes).unwrap();
        let g = opened.geometry();
        let [paint] = g.page_labeled_shapes(0).unwrap() else {
            panic!("expected one shape")
        };
        assert_eq!(paint.body_index, 1);
        assert_eq!(paint.geometry, geometry);
        assert_eq!((paint.width, paint.height), (72 * 64, 44 * 64));
        assert_eq!(paint.fill, [240, 239, 224]);
        assert_eq!(paint.outline.unwrap().width, 64);
        assert_eq!(paint.outline.unwrap().rgb, [32, 32, 32]);
        assert_eq!(paint.text_rgb, [32, 80, 176]);
        assert_eq!(paint.label.text, text);
        assert!(
            paint
                .label
                .glyphs
                .iter()
                .all(|glyph| glyph.font_size == 640)
        );
        let center = (paint.x + paint.width / 2, paint.top + paint.height / 2);
        assert!(g.hit_test(0, center.0, center.1).is_none());
        assert!(
            g.caret_box(
                TextPoint {
                    paragraph: 1,
                    offset: 0
                },
                Affinity::Downstream
            )
            .is_none()
        );
        assert!(opened.preview_insert(0, center.0, center.1, "!").is_err());
        let caret = g
            .caret_box(
                TextPoint {
                    paragraph: 2,
                    offset: 2,
                },
                Affinity::Downstream,
            )
            .unwrap();
        let bytes = opened
            .preview_insert(caret.page, caret.x, caret.top, "!")
            .unwrap();
        let reopened = session.open_sized_section_pages(&bytes).unwrap();
        assert_eq!(
            g.page_labeled_shapes(0),
            reopened.geometry().page_labeled_shapes(0)
        );
    }
}

#[test]
fn inline_text_boxes_keep_two_styled_lines_and_their_exact_atomic_extent() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    let original = include_bytes!("fixtures/physical-labeled-shape-textbox-wide.docx");
    let mixed = include_bytes!("fixtures/physical-labeled-shape-textbox-mixed.docx");
    let regular = session.open_sized_section_pages(original).unwrap();
    let opened = session.open_sized_section_pages(mixed).unwrap();
    let g = opened.geometry();
    let [paint] = g.page_text_boxes(0).unwrap() else {
        panic!("expected one box")
    };
    let [first, second] = paint.lines.as_slice() else {
        panic!("expected two lines")
    };
    assert_eq!(
        (paint.body_index, paint.width, paint.height),
        (1, 84 * 64, 44 * 64)
    );
    assert_eq!(
        (&*first.label.text, &*second.label.text),
        ("First line", "Second line")
    );
    assert_eq!((first.rgb, second.rgb), ([32, 80, 176], [192, 32, 48]));
    assert_eq!((first.label.x, second.label.x), (461, 461));
    // Pinned face hhea ascent/descent 1901/483 at 2048 UPEM; round
    // each metric up for 10 and 11 pt, then center the 1567-unit stack.
    assert_eq!((first.label.baseline, second.label.baseline), (1219, 2024));
    assert!(first.label.glyphs.iter().all(|g| g.font_size == 640));
    assert!(second.label.glyphs.iter().all(|g| g.font_size == 704));
    let neighbor = TextPoint {
        paragraph: 2,
        offset: 2,
    };
    let caret = g.caret_box(neighbor, Affinity::Downstream).unwrap();
    assert_eq!(
        Some(&caret),
        regular
            .geometry()
            .caret_box(neighbor, Affinity::Downstream)
            .as_ref()
    );
    assert!(
        g.hit_test(
            0,
            paint.x + second.label.x,
            paint.top + second.label.baseline
        )
        .is_none()
    );
    assert!(
        g.caret_box(
            TextPoint {
                paragraph: 1,
                offset: 0
            },
            Affinity::Downstream
        )
        .is_none()
    );
    let bytes = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let reopened = session.open_sized_section_pages(&bytes).unwrap();
    assert_eq!(g.page_text_boxes(0), reopened.geometry().page_text_boxes(0));
    let tiny = include_bytes!("fixtures/physical-labeled-shape-textbox-tiny.docx");
    assert_eq!(
        session.open_sized_section_pages(tiny).err().unwrap(),
        "body block 1: text box paragraphs do not fit its height"
    );
    let narrow = include_bytes!("fixtures/physical-labeled-shape-textbox.docx");
    assert_eq!(
        session.open_sized_section_pages(narrow).err().unwrap(),
        "body block 1: text box paragraph does not fit its width"
    );
}
