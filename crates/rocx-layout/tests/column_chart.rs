use rocx::editor::{BodyBlock, ImportedDocument, ImportedInlineNode};
use rocx_layout::{Affinity, LayoutSession, TextPoint};

const POSITIVE: &[u8] = include_bytes!("fixtures/physical-column-chart-positive.docx");
const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");

#[test]
fn standalone_charts_keep_extents_and_neighbors_while_plot_data_changes() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let mut rows = None;
    for (bytes, width, west) in [
        (POSITIVE, 180, 300),
        (
            include_bytes!("fixtures/physical-column-chart-negative.docx").as_slice(),
            180,
            -300,
        ),
        (
            include_bytes!("fixtures/physical-column-chart-fractional.docx").as_slice(),
            180,
            325,
        ),
        (
            include_bytes!("fixtures/physical-column-chart-zero.docx").as_slice(),
            180,
            0,
        ),
        (
            include_bytes!("fixtures/physical-column-chart-wider.docx").as_slice(),
            240,
            300,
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
        assert_eq!(values, [4., f64::from(west) / 100., 8.]);
        let opened = session.open_sized_section_pages(bytes).unwrap();
        let g = opened.geometry();
        let [chart] = g.page_charts(0).unwrap() else {
            panic!("expected one chart box")
        };
        assert!(g.page_charts(g.rows.len()).is_none());
        assert_eq!(chart.body_index, 1);
        assert_eq!(chart.part_name, "word/data/quarterly.xml");
        assert_eq!((chart.width, chart.height), (width * 64, 96 * 64));
        assert_eq!(
            chart
                .columns
                .iter()
                .map(|c| c.label.text.as_str())
                .collect::<Vec<_>>(),
            labels
        );
        assert_eq!(chart.columns[1].value_hundredths, west);
        let west_bar = chart.columns[1].bar;
        let bar = if west == 0 {
            assert!(west_bar.is_none());
            chart.columns[0].bar.unwrap()
        } else {
            west_bar.unwrap()
        };
        if west < 0 {
            assert_eq!(bar.top, chart.zero_y);
            assert!(bar.bottom > chart.zero_y);
            assert!(chart.zero_y < chart.plot.bottom);
        } else {
            assert_eq!(bar.bottom, chart.zero_y);
            assert_eq!(chart.zero_y, chart.plot.bottom);
        }
        for pair in chart.ticks.windows(2) {
            assert!(pair[0].value_hundredths < pair[1].value_hundredths && pair[0].y > pair[1].y);
        }
        let x = chart.x + bar.left;
        let y = chart.top + bar.top;
        assert!(g.hit_test(0, x, y).is_none());
        assert!(opened.preview_insert(0, x, y, "!").is_err());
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
        if let Some(old) = &rows {
            assert_eq!(*old, g.rows);
            if width == 180 {
                assert_eq!(g.layout.reuse.page_hits, g.rows.len())
            }
        } else {
            rows = Some(g.rows.clone());
        }
    }
}

#[test]
fn neighboring_edits_preserve_charts_and_unqualified_geometry_rejects() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert!(session.open_sized_pages(POSITIVE).is_err());
    let opened = session.open_sized_section_pages(POSITIVE).unwrap();
    let g = opened.geometry();
    let caret = g
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let edited = opened
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let reopened = session.open_sized_section_pages(&edited).unwrap();
    assert_eq!(reopened.geometry().page_charts(0), g.page_charts(0));
    for (bytes, message) in [
        (
            include_bytes!("fixtures/physical-column-chart-precision.docx").as_slice(),
            "values in hundredths",
        ),
        (
            include_bytes!("fixtures/physical-column-chart-axis-mismatch.docx").as_slice(),
            "plain clustered column series",
        ),
        (
            include_bytes!("fixtures/physical-column-chart-tiny.docx").as_slice(),
            "too small for the plot",
        ),
    ] {
        let error = session.open_sized_section_pages(bytes).err().unwrap();
        assert!(error.contains(message), "{error}");
    }
}
