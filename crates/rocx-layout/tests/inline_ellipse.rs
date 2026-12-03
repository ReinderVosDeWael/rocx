use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const ELLIPSE: &[u8] = include_bytes!("fixtures/physical-inline-ellipse.docx");
const FIT: &[u8] = include_bytes!("fixtures/physical-inline-ellipse-fit.docx");
const SPILL: &[u8] = include_bytes!("fixtures/physical-inline-ellipse-spill.docx");
const RECOLOR: &[u8] = include_bytes!("fixtures/physical-inline-ellipse-recolor.docx");

#[test]
fn atomic_ellipse_fits_exactly_and_a_one_unit_spill_moves_it_to_the_next_sheet() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert!(session.open_sized_pages(ELLIPSE).is_err());
    let fit = session.open_sized_section_pages(FIT).unwrap();
    let g = fit.geometry();
    let [shape] = g.page_ellipses(0).unwrap() else {
        panic!("expected fit")
    };
    assert_eq!(
        (
            shape.body_index,
            shape.x,
            shape.top,
            shape.width,
            shape.height,
            shape.rgb
        ),
        (1, 640, 1534, 2560, 1538, [32, 144, 80])
    );
    assert_eq!(g.rows.len(), 2);
    assert!(g.page_images(0).unwrap().is_empty());
    assert!(g.hit_test(0, shape.x, shape.top + 100).is_none());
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
    assert!(
        fit.preview_insert(0, shape.x, shape.top + 100, "!")
            .is_err()
    );

    let recolor = session.open_sized_section_pages(RECOLOR).unwrap();
    assert_eq!(recolor.geometry().layout.reuse.page_hits, 2);
    assert_eq!(recolor.geometry().rows, g.rows);
    let mut recolored = *shape;
    recolored.rgb = [176, 64, 112];
    assert_eq!(recolor.geometry().page_ellipses(0).unwrap(), &[recolored]);

    let spill = session.open_sized_section_pages(SPILL).unwrap();
    assert_eq!(spill.geometry().rows.len(), 3);
    assert!(spill.geometry().page_ellipses(0).unwrap().is_empty());
    let shape = spill.geometry().page_ellipses(1).unwrap()[0];
    assert_eq!((shape.top, shape.height), (640, 1539));
    assert!(spill.geometry().rows[1].is_empty());
    let caret = g
        .caret_box(
            TextPoint {
                paragraph: 2,
                offset: 2,
            },
            Affinity::Downstream,
        )
        .unwrap();
    let edited = fit
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    assert_eq!(
        session
            .open_sized_section_pages(&edited)
            .unwrap()
            .geometry()
            .page_ellipses(0),
        g.page_ellipses(0)
    );
}

#[test]
fn unqualified_alternate_content_shape_still_rejects() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let writer = include_bytes!("fixtures/application-corpus/writer-inline-ellipse.docx");
    assert!(
        session
            .open_sized_section_pages(writer)
            .err()
            .unwrap()
            .contains("AlternateContent")
    );
}
