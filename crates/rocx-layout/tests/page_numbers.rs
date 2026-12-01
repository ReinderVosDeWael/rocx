use rocx_layout::{Affinity, LayoutSession, PhysicalSnapshot, TextPoint};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const CONTINUE: &[u8] = include_bytes!("fixtures/physical-page-numbering-continue.docx");
const RESTART: &[u8] = include_bytes!("fixtures/physical-page-numbering-restart.docx");
const OVERFLOW: &[u8] = include_bytes!("fixtures/physical-page-numbering-overflow.docx");

fn labels(snapshot: &PhysicalSnapshot) -> Vec<(u32, String)> {
    (0..snapshot.rows.len())
        .map(|page| {
            let label = snapshot.page_number_label(page).unwrap();
            (label.number, label.text)
        })
        .collect()
}

#[test]
fn page_numbers_restart_and_continue_independently_of_physical_geometry() {
    let new = || LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let mut session = new();
    let continuing = session.open_sized_section_pages(CONTINUE).unwrap();
    let restarted = session.open_sized_section_pages(RESTART).unwrap();
    let geometry = restarted.geometry();
    assert_eq!(continuing.geometry().rows, geometry.rows);
    for (snapshot, numbers) in [
        (
            continuing.geometry(),
            [(1, "1"), (2, "2"), (3, "iii"), (4, "iv"), (5, "5")],
        ),
        (
            geometry,
            [(1, "1"), (2, "2"), (7, "vii"), (8, "viii"), (9, "9")],
        ),
    ] {
        assert_eq!(
            labels(snapshot),
            numbers.map(|(number, text)| (number, text.into()))
        );
        assert_eq!(snapshot.page_number_label(5), None);
        assert_eq!(snapshot.page_metrics(2).unwrap().section, 1);
    }
    let caret = geometry
        .caret_box(
            TextPoint {
                paragraph: 3,
                offset: 3,
            },
            Affinity::Downstream,
        )
        .unwrap();
    assert_eq!(caret.page, 2);
    assert_eq!(
        geometry.hit_test(caret.page, caret.x, caret.top),
        Some((3, 3))
    );
    let edited = restarted
        .preview_insert(caret.page, caret.x, caret.top, "!")
        .unwrap();
    let warm = session.open_sized_section_pages(&edited).unwrap();
    let cold = new().open_sized_section_pages(&edited).unwrap();
    assert_eq!(labels(warm.geometry()), labels(geometry));
    assert_eq!(labels(warm.geometry()), labels(cold.geometry()));
    assert_eq!(warm.geometry().rows, cold.geometry().rows);
}

#[test]
fn page_numbering_rejects_a_roman_sequence_that_exceeds_the_guarded_range() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert_eq!(
        session.open_sized_section_pages(OVERFLOW).err().as_deref(),
        Some("section 1: lowerRoman page number outside 1..=3999"),
    );
}
