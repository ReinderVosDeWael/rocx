use rocx::editor::{BodyBlock, ImportedDocument, ImportedInlineNode};
use rocx_layout::LayoutSession;

#[test]
fn independently_authored_shapes_are_inspected_but_still_guarded_in_layout() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    for (bytes, geometry, text, diagnostic) in [
        (
            include_bytes!("fixtures/physical-labeled-shape-rectangle.docx").as_slice(),
            "rect",
            "Rect",
            "expected exactly 2 children in a:sp",
        ),
        (
            include_bytes!("fixtures/physical-labeled-shape-ellipse.docx").as_slice(),
            "ellipse",
            "Oval",
            "expected exactly 2 children in a:sp",
        ),
        (
            include_bytes!("fixtures/physical-labeled-shape-textbox.docx").as_slice(),
            "textBox",
            "First line\nSecond line",
            "expected a:sp, found a:txSp",
        ),
        (
            include_bytes!("fixtures/physical-labeled-shape-floating.docx").as_slice(),
            "textBox",
            "First line\nSecond line",
            "expected wp:inline, found wp:anchor",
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
        let error = session.open_sized_section_pages(bytes).err().unwrap();
        assert_eq!(error, format!("body block 1: {diagnostic}"));
    }
}
