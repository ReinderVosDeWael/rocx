//! Geometry for read-only, fixed-grid table cells.
use std::{collections::BTreeMap, sync::Arc};

use serde::Serialize;

use crate::{
    FlowStyle, LayoutSession, Line, PageSpec, ParagraphSize, PhysicalSnapshot, Row, SectionPages,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TableCell {
    pub x: i32,
    pub width: i32,
    pub rows: Vec<Row>,
    pub lines: Arc<Vec<Line>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TableRow {
    pub body_index: usize,
    pub row: usize,
    pub x: i32,
    pub top: i32,
    pub bottom: i32,
    /// True for a painted copy on a continuation sheet.
    pub repeated_header: bool,
    pub cells: Vec<TableCell>,
}

pub(crate) struct TableInput {
    pub(crate) body_index: usize,
    pub(crate) width: i32,
    pub(crate) header_rows: usize,
    pub(crate) margins: [i32; 4],
    pub(crate) rows: Vec<Vec<CellInput>>,
}

pub(crate) struct CellInput {
    pub(crate) text: String,
    pub(crate) size: ParagraphSize,
    pub(crate) width: i32,
}

pub(crate) type PreparedTables = BTreeMap<usize, Arc<PreparedTable>>;

#[derive(Debug)]
pub(crate) struct PreparedTable {
    pub rows: Vec<TableRow>,
    pub header_rows: usize,
    header_height: i64,
}

impl PreparedTable {
    pub fn start_height(&self, row: usize) -> i64 {
        let body = if row == 0 { self.header_rows } else { row };
        let height = i64::from(self.rows[body].bottom);
        if row == 0 {
            height + self.header_height
        } else {
            height
        }
    }
}

impl LayoutSession {
    pub(crate) fn prepare_tables(
        &mut self,
        inputs: &[TableInput],
        sections: &[SectionPages],
    ) -> Result<PreparedTables, String> {
        let mut prepared = BTreeMap::new();
        let mut total_cells = 0;
        let mut total_text = 0;
        let mut repeated_glyphs = 0;
        for input in inputs {
            let block = input.body_index;
            let page = sections
                .get(sections.partition_point(|section| section.end <= block))
                .ok_or("table has no owning section")?
                .spec;
            let height = page.height - page.top - page.bottom;
            let width = page.width - page.left - page.right;
            if input.width > width {
                return Err(format!(
                    "body block {block}: table exceeds the page body width"
                ));
            }
            let [top, right, bottom, left] = input.margins;
            let mut rows = Vec::with_capacity(input.rows.len());
            for (row, cell_inputs) in input.rows.iter().enumerate() {
                total_cells += cell_inputs.len();
                if total_cells > 8192 {
                    return Err("too many table cells for this layout profile".into());
                }
                let total_width: i64 = cell_inputs.iter().map(|cell| i64::from(cell.width)).sum();
                if total_width != i64::from(input.width) || cell_inputs.is_empty() {
                    return Err(format!(
                        "body block {block}, row {row}: cells do not cover the grid"
                    ));
                }
                let mut cells = Vec::with_capacity(cell_inputs.len());
                let mut x = 0;
                let mut deepest = 0;
                for (index, CellInput { text, size, width }) in cell_inputs.iter().enumerate() {
                    let width = *width;
                    total_text += text.len();
                    if total_text > 512 * 1024 {
                        return Err("table text exceeds 512 KiB for this layout profile".into());
                    }
                    let band = PageSpec {
                        width,
                        height,
                        left,
                        right,
                        top,
                        bottom,
                        space_before: 0,
                        space_after: 0,
                    };
                    let (layout, lines) = self
                        .layout_story_band(
                            std::slice::from_ref(text),
                            &[FlowStyle::default()],
                            std::slice::from_ref(size),
                            band,
                            false,
                        )
                        .map_err(|error| {
                            format!("body block {block}, table row {row}, cell {index}: {error}")
                        })?;
                    deepest = deepest.max(lines.last().unwrap().bottom + bottom);
                    cells.push(TableCell {
                        x,
                        width,
                        rows: lines
                            .iter()
                            .map(|line| Row {
                                x: x + line.x,
                                ..*line
                            })
                            .collect(),
                        lines: Arc::clone(&layout.paragraphs[0]),
                    });
                    x += width;
                }
                rows.push(TableRow {
                    body_index: block,
                    row,
                    x: 0,
                    top: 0,
                    bottom: deepest,
                    repeated_header: false,
                    cells,
                });
            }
            if rows.is_empty() || input.header_rows >= rows.len() {
                return Err(format!("body block {block}: expected one nonempty table"));
            }
            let (headers, body) = rows.split_at(input.header_rows);
            let header_height = headers.iter().map(|r| i64::from(r.bottom)).sum::<i64>();
            if !headers.is_empty() {
                if let Some(row) = body
                    .iter()
                    .find(|row| header_height + i64::from(row.bottom) > i64::from(height))
                {
                    return Err(format!(
                        "body block {block}, table row {}: header and row do not fit together",
                        row.row
                    ));
                }
                let glyph_count = headers
                    .iter()
                    .flat_map(|r| &r.cells)
                    .flat_map(|cell| cell.lines.iter())
                    .map(|line| line.glyphs.len())
                    .sum::<usize>();
                repeated_glyphs += glyph_count * (body.len() - 1);
                if repeated_glyphs > 1_000_000 {
                    return Err(
                        "too many repeated table header glyphs for this layout profile".into(),
                    );
                }
            }
            let prepared_table = PreparedTable {
                rows,
                header_rows: input.header_rows,
                header_height,
            };
            if prepared.insert(block, Arc::new(prepared_table)).is_some() {
                return Err(format!("body block {block}: duplicate table geometry"));
            }
        }
        Ok(prepared)
    }
}

impl TableRow {
    pub(crate) fn placed(&self, x: i32, top: i32) -> Self {
        let mut row = self.clone();
        row.x = x;
        row.top = top;
        row.bottom += top;
        for cell in &mut row.cells {
            cell.x += x;
            for line in &mut cell.rows {
                line.x += x;
                line.top += top;
                line.baseline += top;
                line.bottom += top;
            }
        }
        row
    }
}

impl PhysicalSnapshot {
    /// Table rows and cell-local text layers positioned on this sheet.
    pub fn page_table_rows(&self, index: usize) -> Option<&[TableRow]> {
        self.rows.get(index)?;
        Some(
            self.table_rows
                .get(index)
                .map_or(&[], |rows| rows.as_slice()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FONT: &[u8] = include_bytes!("../tests/fonts/DejaVuSans-subset.ttf");

    #[test]
    fn repeated_header_changes_invalidate_continuations_without_reflowing_unrelated_sheets() {
        let spec = PageSpec {
            width: 7040,
            height: 4000,
            left: 640,
            right: 640,
            top: 640,
            bottom: 640,
            space_before: 0,
            space_after: 0,
        };
        let sections = [SectionPages { end: 3, spec }];
        let size = ParagraphSize {
            default: 768,
            spans: Vec::new(),
        };
        let sizes = [size.clone(), size.clone(), size.clone()];
        let styles = [FlowStyle::default(); 3];
        let text = ["Before", "", "After"].map(str::to_string);
        let mut tables = [TableInput {
            body_index: 1,
            width: 2560,
            header_rows: 1,
            margins: [128; 4],
            rows: ["Head", "First", "Last"]
                .map(|s| {
                    vec![CellInput {
                        text: s.into(),
                        size: size.clone(),
                        width: 2560,
                    }]
                })
                .into(),
        }];
        let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
        let layout = |session: &mut LayoutSession, tables: &[TableInput]| {
            session.layout_sectioned_table_pages(&text, &sections, &styles, &sizes, tables)
        };
        let initial = layout(&mut session, &tables).unwrap();
        assert_eq!(
            initial.rows.iter().map(|r| r.len()).collect::<Vec<_>>(),
            [1, 0, 0, 1]
        );
        assert!(!initial.table_rows[1][0].repeated_header);
        assert!(initial.table_rows[2][0].repeated_header);
        assert_eq!(
            initial.table_rows[2]
                .iter()
                .map(|r| r.row)
                .collect::<Vec<_>>(),
            [0, 2]
        );
        let warm = layout(&mut session, &tables).unwrap();
        assert_eq!(warm.layout.reuse.page_hits, 4);
        tables[0].rows[0][0].text = "Help".into();
        let edited = layout(&mut session, &tables).unwrap();
        assert_eq!(edited.layout.reuse.page_hits, 2);
        let cold = layout(
            &mut LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0).unwrap(),
            &tables,
        )
        .unwrap();
        assert_eq!(edited.table_rows, cold.table_rows);
        tables[0].rows[0][0].text = "Alpha Delta".into();
        assert!(
            layout(&mut session, &tables)
                .unwrap_err()
                .contains("header and row do not fit together")
        );
        tables[0].rows[0][0].text = "Help".into();
        assert_eq!(
            layout(&mut session, &tables)
                .unwrap()
                .layout
                .reuse
                .page_hits,
            4
        );
    }

    #[test]
    fn changed_cell_height_revalidates_the_previous_page_and_warm_geometry_matches_cold() {
        let page = PageSpec {
            width: 7040,
            height: 4000,
            left: 640,
            right: 640,
            top: 640,
            bottom: 640,
            space_before: 0,
            space_after: 0,
        };
        let sections = [SectionPages { end: 3, spec: page }];
        let size = ParagraphSize {
            default: 768,
            spans: Vec::new(),
        };
        let sizes = [size.clone(), size.clone(), size.clone()];
        let styles = [FlowStyle::default(); 3];
        let text = ["Before", "", "After"].map(str::to_string);
        let mut input = [TableInput {
            body_index: 1,
            width: 2560,
            header_rows: 0,
            margins: [128; 4],
            rows: vec![
                vec![CellInput {
                    text: "Alpha Delta".into(),
                    size: size.clone(),
                    width: 2560,
                }],
                vec![CellInput {
                    text: "Left".into(),
                    size,
                    width: 2560,
                }],
            ],
        }];
        let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
        let layout = |session: &mut LayoutSession, input: &[TableInput]| {
            session
                .layout_sectioned_table_pages(&text, &sections, &styles, &sizes, input)
                .unwrap()
        };
        let before = layout(&mut session, &input);
        assert_eq!(before.rows.len(), 3);
        input[0].rows[1][0].text = "End".into();
        let paint_edit = layout(&mut session, &input);
        assert_eq!(paint_edit.layout.reuse.page_hits, 2);
        assert!(Arc::ptr_eq(
            &before.table_rows[1],
            &paint_edit.table_rows[1]
        ));
        assert_ne!(before.table_rows[2], paint_edit.table_rows[2]);

        input[0].rows[0][0].text = "Alpha".into();
        let shrunk = layout(&mut session, &input);
        let cold = layout(
            &mut LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0).unwrap(),
            &input,
        );
        assert_eq!(shrunk.rows.len(), 2);
        assert_eq!(shrunk.rows, cold.rows);
        assert_eq!(shrunk.table_rows, cold.table_rows);
        assert_eq!(shrunk.page_table_rows(0).unwrap().len(), 1);
    }
}
