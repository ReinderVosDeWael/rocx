use rocx::editor::{BodyBlock, ImportedDocument, ImportedInlineNode};
use rocx_layout::LayoutSession;

#[test]
fn standalone_literal_column_charts_stay_guarded_until_plot_geometry_is_qualified() {
    let mut session =
        LayoutSession::new(include_bytes!("fonts/DejaVuSans-subset.ttf").to_vec(), 768).unwrap();
    for (bytes, west) in [
        (
            include_bytes!("fixtures/physical-column-chart-positive.docx").as_slice(),
            3.,
        ),
        (
            include_bytes!("fixtures/physical-column-chart-negative.docx").as_slice(),
            -3.,
        ),
        (
            include_bytes!("fixtures/physical-column-chart-wider.docx").as_slice(),
            3.,
        ),
    ] {
        let doc = ImportedDocument::open(bytes).unwrap();
        let BodyBlock::Paragraph(p) = &doc.body()[1] else {
            panic!("expected a chart paragraph")
        };
        let [ImportedInlineNode::Run(run)] = p.inline_structure.as_slice() else {
            panic!("expected one direct chart run");
        };
        let (labels, values) = doc.chart_series(&run.anchor).unwrap();
        assert_eq!(labels, ["East", "West", "North"]);
        assert_eq!(values, [4., west, 8.]);
        assert_eq!(
            session.open_sized_section_pages(bytes).err().as_deref(),
            Some("body block 1: expected DrawingML picture data"),
        );
    }
}
