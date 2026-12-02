//! Describe a NextPage fixture or export the later-section test insertion.
use std::io::{self, Write};

use rocx_layout::{Affinity, LayoutSession, StoryKind, TextPoint};
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let usage = concat!(
        "usage: next_page_sections FONT INPUT [--diagnostic|--bookmarks|--bookmark-links",
        "|--edit|--column-edit|--story-edit|--list-edit|--border-edit|--table-edit|--image-edit",
        "|--spacing-edit|--footnote-edit|--color-edit|--link-edit|--bookmark-edit",
        "|--bookmark-link-edit|--underline-edit|--tab-edit|--field-edit|--revision-edit",
        "|--control-edit|--inline-break-edit|--justify-edit|--keep-oversized]"
    );
    let font = std::fs::read(args.next().ok_or(usage)?)?;
    let input = std::fs::read(args.next().ok_or(usage)?)?;
    let mut insert = "!";
    let edit = match args.next() {
        None => None,
        Some(mode) if mode == "--diagnostic" && args.next().is_none() => {
            let error = LayoutSession::new(font, 768)?
                .open_sized_section_pages(&input)
                .err()
                .ok_or("expected the input to be rejected")?;
            println!("{}", serde_json::to_string(&error)?);
            return Ok(());
        }
        Some(mode) if mode == "--bookmarks" && args.next().is_none() => {
            let opened = LayoutSession::new(font, 768)?.open_sized_section_pages(&input)?;
            println!("{}", serde_json::to_string(opened.geometry().bookmarks())?);
            return Ok(());
        }
        Some(mode) if mode == "--bookmark-links" && args.next().is_none() => {
            let opened = LayoutSession::new(font, 768)?.open_sized_section_pages(&input)?;
            println!(
                "{}",
                serde_json::to_string(opened.geometry().bookmark_links())?
            );
            return Ok(());
        }
        Some(mode) if mode == "--edit" && args.next().is_none() => Some(TextPoint {
            paragraph: 3,
            offset: 3,
        }),
        Some(mode) if mode == "--column-edit" && args.next().is_none() => {
            insert = " A A";
            Some(TextPoint {
                paragraph: 0,
                offset: 1,
            })
        }
        Some(mode) if mode == "--story-edit" && args.next().is_none() => Some(TextPoint {
            paragraph: 7,
            offset: 0,
        }),
        Some(mode) if mode == "--list-edit" && args.next().is_none() => Some(TextPoint {
            paragraph: 3,
            offset: 5,
        }),
        Some(mode) if mode == "--border-edit" && args.next().is_none() => Some(TextPoint {
            paragraph: 4,
            offset: 2,
        }),
        Some(mode)
            if (mode == "--table-edit"
                || mode == "--image-edit"
                || mode == "--spacing-edit"
                || mode == "--bookmark-link-edit"
                || mode == "--footnote-edit")
                && args.next().is_none() =>
        {
            Some(TextPoint {
                paragraph: 2,
                offset: 2,
            })
        }
        Some(mode)
            if (mode == "--color-edit"
                || mode == "--link-edit"
                || mode == "--bookmark-edit"
                || mode == "--underline-edit"
                || mode == "--tab-edit"
                || mode == "--field-edit"
                || mode == "--revision-edit"
                || mode == "--control-edit"
                || mode == "--justify-edit"
                || mode == "--inline-break-edit")
                && args.next().is_none() =>
        {
            Some(TextPoint {
                paragraph: 1,
                offset: 2,
            })
        }
        Some(mode) if mode == "--keep-oversized" && args.next().is_none() => {
            let source = LayoutSession::new(font, 768)?.open_sized_section_pages(&input)?;
            io::stdout().lock().write_all(&source.preview_replace(
                TextPoint {
                    paragraph: 3,
                    offset: 0,
                },
                TextPoint {
                    paragraph: 3,
                    offset: 4,
                },
                "Alpha Delta Alpha Delta",
            )?)?;
            return Ok(());
        }
        _ => return Err(usage.into()),
    };
    let source = LayoutSession::new(font, 768)?.open_sized_section_pages(&input)?;
    let geometry = source.geometry();
    if let Some(point) = edit {
        let caret = geometry
            .caret_box(point, Affinity::Downstream)
            .ok_or("expected the fixture's later-section caret")?;
        io::stdout()
            .lock()
            .write_all(&source.preview_insert(caret.page, caret.x, caret.top, insert)?)?;
    } else {
        let pages: Vec<_> = geometry
            .rows
            .iter()
            .enumerate()
            .map(|(page, rows)| {
                let rows: Vec<_> = rows
                    .iter()
                    .map(|row| (row, &geometry.layout.paragraphs[row.paragraph][row.line]))
                    .collect();
                json!({
                    "metrics": geometry.page_metrics(page), "rows": rows,
                    "header": geometry.page_story(page, StoryKind::Header),
                    "footer": geometry.page_story(page, StoryKind::Footer),
                    "labels": geometry.page_list_labels(page),
                    "tables": geometry.page_table_rows(page),
                    "colors": geometry.page_glyph_colors(page),
                    "parityBlank": geometry.is_parity_blank(page),
                    "links": geometry.page_links(page),
                    "images": geometry.page_images(page),
                    "underlines": geometry.page_underlines(page),
                    "footnote": geometry.page_footnote(page),
                    "footnotes": geometry.page_footnotes(page),
                    "borders": geometry.page_borders(page),
                    "columnSeparator": geometry.page_column_separator(page),
                    "pageNumberLabel": geometry.page_number_label(page),
                    "lineNumbers": geometry.page_line_numbers(page),
                })
            })
            .collect();
        println!("{}", serde_json::to_string(&pages)?);
    }
    Ok(())
}
