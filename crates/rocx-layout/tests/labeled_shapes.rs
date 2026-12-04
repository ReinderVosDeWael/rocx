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
            include_bytes!("fixtures/physical-labeled-shape-textbox.docx").as_slice(),
            "textBox",
            "First line\nSecond line",
            Some("expected a:sp, found a:txSp"),
        ),
        (
            include_bytes!("fixtures/physical-labeled-shape-floating.docx").as_slice(),
            "textBox",
            "First line\nSecond line",
            Some("expected wp:inline, found wp:anchor"),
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
