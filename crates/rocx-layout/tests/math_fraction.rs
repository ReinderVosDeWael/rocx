use rocx_layout::{Affinity, LayoutSession, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const STACKED: &[u8] = include_bytes!("fixtures/physical-math-fraction-stacked.docx");

#[test]
fn stacked_fraction_is_atomic_and_survives_neighboring_preview() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert!(session.open_sized_pages(STACKED).is_err());
    let opened = session.open_sized_section_pages(STACKED).unwrap();
    let g = opened.geometry();
    let [f] = g.page_fractions(0).unwrap() else {
        panic!("expected one fraction");
    };
    assert_eq!(f.body_index, 1);
    assert_eq!((&*f.numerator.text, &*f.denominator.text), ("12", "345"));
    assert_eq!(f.numerator.glyphs.len(), 2);
    assert_eq!(f.denominator.glyphs.len(), 3);
    assert!(f.numerator.x > f.denominator.x);
    assert!(f.numerator.baseline < f.rule_top);
    assert!(f.rule_top + f.rule_thickness < f.denominator.baseline);
    assert!(f.rule_thickness > 0 && f.rule_top + f.rule_thickness < f.height);
    let hit = (f.x + f.width / 2, f.top + f.rule_top);
    assert!(g.hit_test(0, hit.0, hit.1).is_none());
    assert!(opened.preview_insert(0, hit.0, hit.1, "!").is_err());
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
    assert!(g.page_fractions(g.rows.len()).is_none());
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
    assert_eq!(
        session
            .open_sized_section_pages(&edited)
            .unwrap()
            .geometry()
            .page_fractions(0),
        Some(std::slice::from_ref(f))
    );
}

#[test]
fn linear_and_mixed_math_stay_guarded_and_literal_slash_is_text() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let literal = session
        .open_sized_section_pages(include_bytes!(
            "fixtures/physical-math-fraction-literal.docx"
        ))
        .unwrap();
    assert!(literal.geometry().page_fractions(0).unwrap().is_empty());
    for (bytes, reason) in [
        (
            include_bytes!("fixtures/physical-math-fraction-linear.docx").as_slice(),
            "expected an unformatted stacked Office Math fraction",
        ),
        (
            include_bytes!("fixtures/physical-math-fraction-mixed.docx").as_slice(),
            "fraction requires a standalone Office Math paragraph",
        ),
    ] {
        assert_eq!(
            session.open_sized_section_pages(bytes).err().unwrap(),
            format!("body block 1: {reason}")
        );
    }
    let error = session
        .open_sized_section_pages(include_bytes!("fixtures/physical-math-fraction-small.docx"))
        .err()
        .unwrap();
    assert!(
        error.starts_with("word/settings.xml: unsupported Office Math property "),
        "{error}"
    );
    assert!(error.ends_with("smallFrac"), "{error}");
}

#[test]
fn fraction_spills_as_one_box_without_a_body_row() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let opening = session
        .open_sized_section_pages(include_bytes!("fixtures/physical-math-fraction-spill.docx"))
        .unwrap();
    let g = opening.geometry();
    assert_eq!(g.rows.len(), 3);
    assert!(g.page_fractions(0).unwrap().is_empty());
    assert!(g.rows[1].is_empty());
    let [fraction] = g.page_fractions(1).unwrap() else {
        panic!("expected fraction on sheet two")
    };
    assert_eq!(fraction.top, g.page_metrics(1).unwrap().spec.top);
    assert!(g.page_fractions(2).unwrap().is_empty());
    let warm = session
        .open_sized_section_pages(include_bytes!("fixtures/physical-math-fraction-spill.docx"))
        .unwrap();
    assert_eq!(warm.geometry().layout.reuse.page_hits, 3);
    assert_eq!(warm.geometry().rows, g.rows);
    assert_eq!(warm.geometry().page_fractions(1), g.page_fractions(1));
}
