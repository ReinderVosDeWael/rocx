use rocx_layout::{LayoutSession, PageBorderSide::*, PageBorderStyle::*};

const FONT: &[u8] = include_bytes!("fonts/DejaVuSans-subset.ttf");
const BORDERED: &[u8] = include_bytes!("fixtures/physical-page-borders.docx");
const PLAIN: &[u8] = include_bytes!("fixtures/physical-page-borders-plain.docx");
const ART: &[u8] = include_bytes!("fixtures/physical-page-borders-art.docx");
const HEADER: &[u8] = include_bytes!("fixtures/physical-page-borders-header.docx");

#[test]
fn section_page_borders_paint_without_changing_flow_or_hits() {
    let new = || LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let mut session = new();
    let plain = session.open_sized_section_pages(PLAIN).unwrap();
    let warm = session.open_sized_section_pages(BORDERED).unwrap();
    let cold = new().open_sized_section_pages(BORDERED).unwrap();
    let (plain, warm, cold) = (plain.geometry(), warm.geometry(), cold.geometry());
    assert_eq!(warm.rows.len(), 6);
    assert_eq!(warm.rows, plain.rows);
    assert_eq!(warm.layout.paragraphs, plain.layout.paragraphs);
    assert_eq!(warm.layout.reuse.page_hits, 5); // the parity sheet isn't cached
    for page in 0..6 {
        assert_eq!(warm.page_borders(page), cold.page_borders(page));
        assert_eq!(plain.page_borders(page), Some([].as_slice()));
    }
    assert_eq!(warm.is_parity_blank(3), Some(true));
    for page in 1..=4 {
        assert!(warm.page_borders(page).unwrap().is_empty(), "page {page}");
    }
    let paint = |page| {
        warm.page_borders(page)
            .unwrap()
            .iter()
            .map(|edge| {
                (
                    edge.side,
                    edge.style,
                    edge.rgb,
                    edge.behind,
                    [edge.left, edge.top, edge.right, edge.bottom],
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        paint(0),
        [
            (Left, Dashed, [96; 3], true, [256, 384, 320, 6016]),
            (Right, Dashed, [96; 3], true, [11200, 384, 11264, 6016]),
            (Top, Single, [32, 48, 96], true, [256, 384, 11264, 480]),
            (Bottom, Single, [32, 48, 96], true, [256, 5920, 11264, 6016]),
        ],
    );
    assert_eq!(
        paint(5),
        [
            (Left, Dashed, [0, 68, 136], false, [1152, 1056, 1216, 5184]),
            (Top, Single, [136, 68, 34], false, [1152, 1056, 10560, 1088]),
        ],
    );
    assert!(warm.page_borders(6).is_none());
    assert_eq!(warm.hit_test(0, 270, 400), None);
    let first = &warm.rows[0][0];
    assert_eq!(warm.hit_test(0, first.x, first.top), Some((0, 0)));
}

#[test]
fn unsupported_art_fails_without_geometry() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    let message = session.open_sized_section_pages(ART).err().unwrap();
    assert!(
        message.contains("w:pgBorders w:top requires single or dashed"),
        "{message}"
    );
    assert!(session.open_sized_section_pages(BORDERED).is_ok());
}

#[test]
fn text_relative_border_rejects_an_inherited_header() {
    let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
    assert_eq!(
        session.open_sized_section_pages(HEADER).err().as_deref(),
        Some("section 1: text-relative page borders with header/footer stories are unsupported")
    );
}
