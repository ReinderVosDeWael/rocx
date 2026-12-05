//! Geometry for read-only, fixed-grid table cells.
use std::{collections::BTreeMap, sync::Arc};

pub(crate) use rocx::editor::layout_bridge::TableRowSplit;
use serde::Serialize;

use crate::{
    FlowAlign, FlowStyle, Glyph, LayoutSession, LayoutSnapshot, Line, PageSpec, ParagraphSize,
    PhysicalSnapshot, Row, SectionPages, Widths,
    list_labels::{label_fits, next_label},
};

/// Generated read-only numbering on the first physical row of a cell.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TableCellLabel {
    pub text: String,
    pub x: i32,
    pub baseline: i32,
    pub glyphs: Vec<Glyph>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TableCell {
    pub x: i32,
    pub width: i32,
    /// Physical rows covered by this cell, or zero for an empty continuation.
    pub row_span: usize,
    pub rows: Vec<Row>,
    pub lines: Arc<Vec<Line>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<TableCellLabel>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TableRow {
    pub body_index: usize,
    /// Logical source row, unchanged across sheets.
    pub row: usize,
    /// Inclusive first visual band of this fragment.
    pub fragment_start: usize,
    /// Exclusive last visual band; indivisible rows use `[0, 1)`.
    pub fragment_end: usize,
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
    pub(crate) align: FlowAlign,
    pub(crate) header_rows: usize,
    pub(crate) row_minimum: Vec<i32>,
    pub(crate) row_exact: Vec<Option<i32>>,
    pub(crate) row_split: Vec<TableRowSplit>,
    pub(crate) margins: [i32; 4],
    pub(crate) rows: Vec<Vec<CellInput>>,
}

pub(crate) struct CellInput {
    pub(crate) text: String,
    pub(crate) numbering: Option<rocx::editor::layout_bridge::DirectListSpec>,
    pub(crate) size: ParagraphSize,
    pub(crate) face_spans: Vec<crate::FaceSpan>,
    pub(crate) style: FlowStyle,
    // The projection drops empty runs from size spans; keep their size
    // uniformity available to the omitted-row guard.
    pub(crate) has_other_run_sizes: bool,
    pub(crate) width: i32,
    pub(crate) row_span: usize,
}

pub(crate) type PreparedTables = BTreeMap<usize, Arc<PreparedTable>>;

#[derive(Debug)]
pub(crate) struct PreparedTable {
    pub rows: Vec<TableRow>,
    pub header_rows: usize,
    header_height: i64,
    minimum: Vec<i64>,
    // Empty band lists represent indivisible rows. Otherwise the list holds
    // consecutive band boundaries, including the initial zero.
    bands: Vec<Vec<i32>>,
    // Only split tables need a cursor-to-logical-row map.
    units: Option<Vec<usize>>,
}

impl PreparedTable {
    pub fn unit_count(&self) -> usize {
        self.units
            .as_ref()
            .map_or(self.rows.len(), |units| units[self.rows.len()])
    }

    pub(crate) fn locate(&self, unit: usize) -> (usize, usize) {
        self.units.as_ref().map_or((unit, 0), |units| {
            let row = units.partition_point(|&start| start <= unit) - 1;
            (row, unit - units[row])
        })
    }

    pub fn start_height(&self, unit: usize) -> i64 {
        let (row, band) = self.locate(unit);
        if let Some(bounds) = self.bands[row].get(band..band + 2) {
            return i64::from(bounds[1] - bounds[0]);
        }
        let body = if row == 0 { self.header_rows } else { row };
        let height = self.minimum[body];
        if row == 0 {
            height + self.header_height
        } else {
            height
        }
    }

    /// Consume the maximal contiguous range of this row that fits. The
    /// caller tests `start_height` first (including any atomic row group).
    pub fn place(&self, unit: usize, x: i32, top: i32, limit: i32) -> (TableRow, usize) {
        let (row, begin) = self.locate(unit);
        let bounds = &self.bands[row];
        if bounds.is_empty() {
            return (self.rows[row].placed(x, top), unit + 1);
        }
        let max_end = i64::from(limit) - i64::from(top) + i64::from(bounds[begin]);
        let end = begin + bounds[begin + 1..].partition_point(|&b| i64::from(b) <= max_end);
        debug_assert!(end > begin);
        let mut placed = TableRow {
            body_index: self.rows[row].body_index,
            row,
            fragment_start: begin,
            fragment_end: end,
            x: self.rows[row].x + x,
            top,
            bottom: top + (bounds[end] - bounds[begin]),
            repeated_header: false,
            cells: Vec::with_capacity(self.rows[row].cells.len()),
        };
        let dy = top - bounds[begin];
        for cell in &self.rows[row].cells {
            let range = cell_range(cell, begin, end);
            let lines = if range.len() == cell.lines.len() {
                Arc::clone(&cell.lines)
            } else {
                Arc::new(cell.lines[range.clone()].to_vec())
            };
            let rows = cell.rows[range]
                .iter()
                .enumerate()
                .map(|(line, row)| Row {
                    line,
                    x: row.x + x,
                    top: row.top + dy,
                    baseline: row.baseline + dy,
                    bottom: row.bottom + dy,
                    ..*row
                })
                .collect();
            placed.cells.push(TableCell {
                x: cell.x + x,
                width: cell.width,
                row_span: cell.row_span,
                rows,
                lines,
                label: None,
            });
        }
        (placed, unit + end - begin)
    }

    pub fn matches_range(&self, old: &Self, begin: usize, end: usize) -> bool {
        if self.header_rows != old.header_rows || end > self.unit_count().min(old.unit_count()) {
            return false;
        }
        if begin > 0 && self.rows[..self.header_rows] != old.rows[..old.header_rows] {
            return false;
        }
        let mut unit = begin;
        while unit < end {
            let (row, start) = self.locate(unit);
            if (row, start) != old.locate(unit) {
                return false;
            }
            let current = &self.rows[row];
            let previous = &old.rows[row];
            let bounds = &self.bands[row];
            let old_bounds = &old.bands[row];
            if bounds.is_empty() && old_bounds.is_empty() {
                if current != previous {
                    return false;
                }
                unit += 1;
                continue;
            }
            if bounds.is_empty() || old_bounds.is_empty() {
                return false;
            }
            let available = start + (end - unit);
            let stop = available.min(bounds.len() - 1);
            if stop != available.min(old_bounds.len() - 1)
                || bounds[stop] - bounds[start] != old_bounds[stop] - old_bounds[start]
                || current.cells.len() != previous.cells.len()
                || !current
                    .cells
                    .iter()
                    .zip(&previous.cells)
                    .all(|(cell, old)| {
                        let range = cell_range(cell, start, stop);
                        let old_range = cell_range(old, start, stop);
                        cell.x == old.x
                            && cell.width == old.width
                            && range.len() == old_range.len()
                            && cell.rows[range.clone()]
                                .iter()
                                .zip(&old.rows[old_range.clone()])
                                .all(|(line, prev)| {
                                    line.x == prev.x
                                        && line.top - bounds[start] == prev.top - old_bounds[start]
                                        && line.baseline - bounds[start]
                                            == prev.baseline - old_bounds[start]
                                        && line.bottom - bounds[start]
                                            == prev.bottom - old_bounds[start]
                                })
                            && ((range == old_range && Arc::ptr_eq(&cell.lines, &old.lines))
                                || cell.lines[range] == old.lines[old_range])
                    })
            {
                return false;
            }
            unit += stop - start;
        }
        true
    }
}

fn cell_range(cell: &TableCell, begin: usize, end: usize) -> std::ops::Range<usize> {
    begin.min(cell.rows.len())..end.min(cell.rows.len())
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
        let mut fragment_cells = 0usize;
        for input in inputs {
            let block = input.body_index;
            let page = sections
                .get(sections.partition_point(|section| section.end <= block))
                .ok_or("table has no owning section")?
                .spec;
            let content_extent = |extent, before, after| {
                i32::try_from(i64::from(extent) - i64::from(before) - i64::from(after))
                    .ok()
                    .filter(|&value| value > 0 && before >= 0 && after >= 0)
                    .ok_or("expected positive page content area and nonnegative margins")
            };
            let height = content_extent(page.height, page.top, page.bottom)?;
            let width = content_extent(page.width, page.left, page.right)?;
            if input.width > width {
                return Err(format!(
                    "body block {block}: table exceeds the page body width"
                ));
            }
            if input.width <= 0 {
                return Err(format!("body block {block}: expected positive table width"));
            }
            // Store body-relative origins in the prepared rows so page matching
            // sees alignment changes while cell shaping and wrapping do not.
            let spare = width - input.width;
            let row_x = match input.align {
                FlowAlign::Left => 0,
                FlowAlign::Center => spare / 2,
                FlowAlign::Right => spare,
                FlowAlign::Justify => {
                    return Err(format!(
                        "body block {block}: table justification is unsupported"
                    ));
                }
            };
            let [top, right, bottom, left] = input.margins;
            if input.margins.iter().any(|&margin| margin < 0) {
                return Err(format!(
                    "body block {block}: expected nonnegative cell margins"
                ));
            }
            let mut rows = Vec::with_capacity(input.rows.len());
            let mut counters = BTreeMap::new();
            let mut spans = Vec::new();
            if input.rows.len() != input.row_minimum.len()
                || input.rows.len() != input.row_exact.len()
            {
                return Err(format!(
                    "body block {block}: table row height count differs from rows"
                ));
            }
            if input.rows.len() != input.row_split.len() {
                return Err(format!(
                    "body block {block}: table row split count differs from rows"
                ));
            }
            let split = input
                .row_split
                .iter()
                .copied()
                .any(TableRowSplit::permits_split);
            if split
                && (input.header_rows != 0
                    || input.row_minimum.iter().any(|&minimum| minimum != 0)
                    || input.rows.iter().flatten().any(|cell| cell.row_span != 1))
            {
                return Err(format!(
                    "body block {block}: split table rows cannot combine with repeated headers, vertical merges, or nonzero row minimums"
                ));
            }
            if input.row_exact.iter().any(Option::is_some)
                && (split
                    || input.header_rows != 0
                    || input.rows.iter().flatten().any(|cell| cell.row_span != 1))
            {
                return Err(format!(
                    "body block {block}: exact table row heights cannot be combined with splittable rows, repeated headers, or vertical merges"
                ));
            }
            let mut bands = Vec::with_capacity(input.rows.len());
            for (row, ((cell_inputs, &minimum), &policy)) in input
                .rows
                .iter()
                .zip(&input.row_minimum)
                .zip(&input.row_split)
                .enumerate()
            {
                total_cells += cell_inputs.len();
                if total_cells > 8192 {
                    return Err("too many table cells for this layout profile".into());
                }
                let total_width: i64 = cell_inputs.iter().map(|cell| i64::from(cell.width)).sum();
                if total_width != i64::from(input.width)
                    || cell_inputs.is_empty()
                    || cell_inputs.iter().any(|cell| cell.width <= 0)
                {
                    return Err(format!(
                        "body block {block}, row {row}: cells do not cover the grid"
                    ));
                }
                let splittable = policy.permits_split();
                if policy == TableRowSplit::Default {
                    if top != 0 || bottom != 0 {
                        return Err(format!(
                            "body block {block}, table row {row}: omitted row properties require zero vertical cell margins"
                        ));
                    }
                    let common_size = cell_inputs[0].size.default;
                    if cell_inputs.iter().any(|cell| {
                        cell.size.default != common_size
                            || cell.has_other_run_sizes
                            || cell.size.spans.iter().any(|span| span.size != common_size)
                    }) {
                        return Err(format!(
                            "body block {block}, table row {row}: omitted row properties require one effective cell text size"
                        ));
                    }
                }
                let mut cells = Vec::with_capacity(cell_inputs.len());
                let mut x = row_x;
                let mut deepest = minimum;
                let exact = input.row_exact[row];
                if exact.is_some_and(|exact| exact > height) {
                    return Err(format!(
                        "body block {block}, table row {row}: exact row height does not fit on a page"
                    ));
                }
                for (index, cell) in cell_inputs.iter().enumerate() {
                    let CellInput {
                        text,
                        size,
                        width,
                        row_span,
                        ..
                    } = cell;
                    let (width, row_span) = (*width, *row_span);
                    total_text += text.len();
                    if total_text > 512 * 1024 {
                        return Err("table text exceeds 512 KiB for this layout profile".into());
                    }
                    if row_span == 0 {
                        if !text.is_empty() {
                            return Err(format!(
                                "body block {block}, table row {row}, cell {index}: expected empty continuation"
                            ));
                        }
                        cells.push(TableCell {
                            x,
                            width,
                            row_span,
                            rows: Vec::new(),
                            lines: Arc::new(Vec::new()),
                            label: None,
                        });
                        x += width;
                        continue;
                    }
                    let band = PageSpec {
                        width,
                        // An exact row is itself the story band, so both
                        // complete line boxes and actual glyph ink must fit.
                        height: if splittable {
                            i32::MAX
                        } else {
                            exact.unwrap_or(height)
                        },
                        left,
                        right,
                        top: if splittable { 0 } else { top },
                        bottom: if splittable { 0 } else { bottom },
                        space_before: 0,
                        space_after: 0,
                    };
                    let context =
                        |e| format!("body block {block}, table row {row}, cell {index}: {e}");
                    let mut style = cell.style;
                    let label = if let Some(spec) = cell.numbering {
                        let text = next_label(&mut counters, spec).map_err(context)?;
                        let indent =
                            crate::import::layout_measure(spec.left_twips, "numbered cell tab")
                                .map_err(context)?;
                        let (shaped, _) = self
                            .paragraph_geometry_sized(
                                std::slice::from_ref(&text),
                                |_| {
                                    Ok(Widths {
                                        first: indent,
                                        rest: indent,
                                    })
                                },
                                &[ParagraphSize::uniform(size.default)],
                            )
                            .map_err(context)?;
                        let [line] = shaped[0].as_slice() else {
                            return Err(context("numbered cell label exceeds its gutter".into()));
                        };
                        if line.width >= indent
                            || !label_fits(&self.font, &line.glyphs, Some(0), indent)
                        {
                            return Err(context("numbered cell label exceeds its gutter".into()));
                        }
                        style.left = indent;
                        style.first_line_min_size = size.default;
                        Some((text, line.glyphs.clone()))
                    } else {
                        None
                    };
                    let occupied = |(layout, lines): (LayoutSnapshot, Arc<Vec<Row>>)| {
                        let end = lines.last().unwrap().bottom;
                        (layout, lines, end)
                    };
                    let (layout, lines, end) = if !cell.face_spans.is_empty() || cell.style != FlowStyle::default() {
                        if policy == TableRowSplit::Explicit || exact.is_some() || row_span != 1 {
                            return Err(format!(
                                "body block {block}, table row {row}, cell {index}: weighted text requires a content-sized cell with guarded row properties"
                            ));
                        }
                        self.layout_weighted_cell(text, size, band, &cell.face_spans, splittable, style)
                    } else if splittable {
                        self.layout_split_cell(text, size, band).map(occupied)
                    } else {
                        self.layout_story_band(
                            std::slice::from_ref(text),
                            &[style],
                            std::slice::from_ref(size),
                            band,
                            false,
                        ).map(occupied)
                    }
                    .map_err(|error| {
                        let context = if exact.is_some() {
                            "exact row cell does not fit without clipping: "
                        } else {
                            ""
                        };
                        format!(
                            "body block {block}, table row {row}, cell {index}: {context}{error}"
                        )
                    })?;
                    if !splittable {
                        let cell_height = end + bottom;
                        if row_span == 1 {
                            deepest = deepest.max(cell_height);
                        } else {
                            let end = row.checked_add(row_span)
                                .filter(|&end| end <= input.rows.len())
                                .ok_or_else(|| format!("body block {block}, table row {row}: vertical span crosses table end"))?;
                            if row < input.header_rows && end > input.header_rows {
                                return Err(format!(
                                    "body block {block}, table row {row}: vertical span crosses header boundary"
                                ));
                            }
                            spans.push((end, row, cell_height));
                        }
                    }
                    cells.push(TableCell {
                        x,
                        width,
                        row_span,
                        rows: lines
                            .iter()
                            .map(|line| Row {
                                x: x + line.x,
                                ..*line
                            })
                            .collect(),
                        lines: Arc::clone(&layout.paragraphs[0]),
                        label: label.map(|(text, glyphs)| TableCellLabel {
                            text,
                            x: x + left,
                            baseline: lines[0].baseline,
                            glyphs,
                        }),
                    });
                    x += width;
                }
                let bounds = if splittable {
                    let longest = cells.iter().max_by_key(|cell| cell.rows.len()).unwrap();
                    let count = longest.rows.len();
                    // The independent line layout already proved that ink
                    // fits in each line box. With zero vertical insets and
                    // identical, contiguous line boxes at every shared
                    // index, each cell is a prefix of the same sequence.
                    // Taking the maximum per band cannot shift any line or
                    // change which of those lines fit at any page cutoff.
                    if policy == TableRowSplit::Default && !uniform_bands(&cells, longest) {
                        return Err(format!(
                            "body block {block}, table row {row}: omitted row properties require uniform cell line bands"
                        ));
                    }
                    // Bound projected cell outlines even if a sheet takes
                    // only one band and many of its cells are already empty.
                    fragment_cells =
                        fragment_cells.saturating_add(count.saturating_mul(cells.len()));
                    if fragment_cells > 1_000_000 {
                        return Err("too many table fragment cells for this layout profile".into());
                    }
                    let bounds = align_bands(&mut cells, count, top, bottom, height)
                        .map_err(|error| format!("body block {block}, table row {row}: {error}"))?;
                    deepest = bounds[count];
                    bounds
                } else {
                    Vec::new()
                };
                bands.push(bounds);
                rows.push(TableRow {
                    body_index: block,
                    row,
                    fragment_start: 0,
                    fragment_end: bands[row].len().saturating_sub(1).max(1),
                    x: row_x,
                    top: 0,
                    bottom: exact.unwrap_or(deepest),
                    repeated_header: false,
                    cells,
                });
            }
            if rows.is_empty() || input.header_rows >= rows.len() {
                return Err(format!("body block {block}: expected one nonempty table"));
            }
            let minimum = resolve_spans(&mut rows, &mut spans)
                .map_err(|error| format!("body block {block}: {error}"))?;
            let (headers, body) = rows.split_at(input.header_rows);
            let header_height = headers.iter().map(|r| i64::from(r.bottom)).sum::<i64>();
            if let Some((row, _)) =
                minimum
                    .iter()
                    .enumerate()
                    .skip(input.header_rows)
                    .find(|(row, needed)| {
                        bands[*row].is_empty() && header_height + **needed > i64::from(height)
                    })
            {
                let message = if headers.is_empty() && spans.is_empty() {
                    "row does not fit on a page"
                } else if headers.is_empty() {
                    "vertical row group does not fit together"
                } else {
                    "header and row do not fit together"
                };
                return Err(format!("body block {block}, table row {row}: {message}"));
            }
            if !headers.is_empty() {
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
            let units = split.then(|| {
                let mut offsets = Vec::with_capacity(rows.len() + 1);
                offsets.push(0);
                for row in &rows {
                    offsets.push(offsets.last().unwrap() + row.fragment_end);
                }
                offsets
            });
            let prepared_table = PreparedTable {
                rows,
                header_rows: input.header_rows,
                header_height,
                minimum,
                bands,
                units,
            };
            if prepared.insert(block, Arc::new(prepared_table)).is_some() {
                return Err(format!("body block {block}: duplicate table geometry"));
            }
        }
        Ok(prepared)
    }
}

fn uniform_bands(cells: &[TableCell], longest: &TableCell) -> bool {
    // No inter-line gap can be carried across a sheet break. This avoids
    // needing a continuation rule for leading outside the line boxes.
    longest.rows.first().is_some_and(|line| line.top == 0)
        && longest
            .rows
            .windows(2)
            .all(|pair| pair[0].bottom == pair[1].top)
        && cells.iter().all(|cell| {
            cell.rows.iter().zip(&longest.rows).all(|(line, shared)| {
                (line.top, line.baseline, line.bottom)
                    == (shared.top, shared.baseline, shared.bottom)
            })
        })
}

/// A band's height is the largest cell line box, including any leading
/// immediately preceding it. Shorter cells stop contributing when exhausted.
fn align_bands(
    cells: &mut [TableCell],
    count: usize,
    top: i32,
    bottom: i32,
    page_height: i32,
) -> Result<Vec<i32>, &'static str> {
    let mut heights = vec![0; count];
    for cell in &*cells {
        let mut previous_bottom = 0;
        for (height, line) in heights.iter_mut().zip(&cell.rows) {
            *height = (*height).max(line.bottom - previous_bottom);
            previous_bottom = line.bottom;
        }
    }
    let mut bounds = Vec::with_capacity(count + 1);
    bounds.push(0);
    let mut y = 0i64;
    for (band, height) in heights.into_iter().enumerate() {
        let height = i64::from(height)
            + if band == 0 { i64::from(top) } else { 0 }
            + if band + 1 == count {
                i64::from(bottom)
            } else {
                0
            };
        if !(1..=i64::from(page_height)).contains(&height) {
            return Err("row band does not fit on a page");
        }
        y += height;
        bounds.push(i32::try_from(y).map_err(|_| "table row height exceeds layout range")?);
    }
    for cell in cells {
        let mut previous_bottom = 0;
        for (band, line) in cell.rows.iter_mut().enumerate() {
            let dy = bounds[band] - previous_bottom + if band == 0 { top } else { 0 };
            previous_bottom = line.bottom;
            line.top += dy;
            line.baseline += dy;
            line.bottom += dy;
        }
    }
    Ok(bounds)
}

/// Allocate each merged cell's remaining height at its last row, then
/// compute connected row groups so overlapping spans cannot split.
fn resolve_spans(
    rows: &mut [TableRow],
    spans: &mut [(usize, usize, i32)],
) -> Result<Vec<i64>, String> {
    spans.sort_unstable();
    let mut ends: Vec<_> = (1..=rows.len()).collect();
    for &(end, start, required) in spans.iter() {
        let available = rows[start..end]
            .iter()
            .map(|row| i64::from(row.bottom))
            .sum::<i64>();
        let grow = (i64::from(required) - available).max(0);
        let last = &mut rows[end - 1].bottom;
        *last = i32::try_from(i64::from(*last) + grow)
            .map_err(|_| "vertical row height exceeds layout range")?;
        ends[start] = ends[start].max(end);
    }
    let mut minimum: Vec<_> = rows.iter().map(|r| i64::from(r.bottom)).collect();
    let mut start = 0;
    while start < minimum.len() {
        let mut end = ends[start];
        let mut cursor = start + 1;
        while cursor < end {
            end = end.max(ends[cursor]);
            cursor += 1;
        }
        minimum[start] = minimum[start..end].iter().sum();
        start = end;
    }
    Ok(minimum)
}

impl TableRow {
    pub(crate) fn placed(&self, x: i32, top: i32) -> Self {
        let mut row = self.clone();
        row.x += x;
        row.top = top;
        row.bottom += top;
        for cell in &mut row.cells {
            cell.x += x;
            if let Some(label) = &mut cell.label {
                label.x += x;
                label.baseline += top;
            }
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
    fn vertical_height_deficits_grow_last_rows_and_overlap_forms_one_group() {
        let mut rows = (0..4)
            .map(|row| TableRow {
                body_index: 0,
                row,
                fragment_start: 0,
                fragment_end: 1,
                x: 0,
                top: 0,
                bottom: 10,
                repeated_header: false,
                cells: Vec::new(),
            })
            .collect::<Vec<_>>();
        let mut spans = [(3, 1, 32), (2, 0, 25)];
        let minimum = resolve_spans(&mut rows, &mut spans).unwrap();
        assert_eq!(
            rows.iter().map(|r| r.bottom).collect::<Vec<_>>(),
            [10, 15, 17, 10]
        );
        assert_eq!(minimum, [42, 15, 17, 10]);
    }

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
        let sections = [SectionPages::next(3, spec)];
        let size = ParagraphSize::uniform(768);
        let sizes = [size.clone(), size.clone(), size.clone()];
        let styles = [FlowStyle::default(); 3];
        let text = ["Before", "", "After"].map(str::to_string);
        let mut tables = [TableInput {
            body_index: 1,
            width: 2560,
            align: FlowAlign::Left,
            header_rows: 1,
            row_minimum: vec![0; 3],
            row_exact: vec![None; 3],
            row_split: vec![TableRowSplit::Keep; 3],
            margins: [128; 4],
            rows: ["Head", "First", "Last"]
                .map(|s| {
                    vec![CellInput {
                        text: s.into(),
                        numbering: None,
                        size: size.clone(),
                        face_spans: Vec::new(),
                        style: FlowStyle::default(),
                        has_other_run_sizes: false,
                        width: 2560,
                        row_span: 1,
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
        tables[0].row_minimum[0] = 1200;
        let taller = layout(&mut session, &tables).unwrap();
        assert_eq!(
            taller.table_rows[1][0].bottom - taller.table_rows[1][0].top,
            1200
        );
        assert_eq!(
            taller.table_rows[2][0].bottom - taller.table_rows[2][0].top,
            1200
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
        let sections = [SectionPages::next(3, page)];
        let size = ParagraphSize::uniform(768);
        let sizes = [size.clone(), size.clone(), size.clone()];
        let styles = [FlowStyle::default(); 3];
        let text = ["Before", "", "After"].map(str::to_string);
        let mut input = [TableInput {
            body_index: 1,
            width: 2560,
            align: FlowAlign::Left,
            header_rows: 0,
            row_minimum: vec![0; 2],
            row_exact: vec![None; 2],
            row_split: vec![TableRowSplit::Keep; 2],
            margins: [128; 4],
            rows: vec![
                vec![CellInput {
                    text: "Alpha Delta".into(),
                    numbering: None,
                    size: size.clone(),
                    face_spans: Vec::new(),
                    style: FlowStyle::default(),
                    has_other_run_sizes: false,
                    width: 2560,
                    row_span: 1,
                }],
                vec![CellInput {
                    text: "Left".into(),
                    numbering: None,
                    size,
                    face_spans: Vec::new(),
                    style: FlowStyle::default(),
                    has_other_run_sizes: false,
                    width: 2560,
                    row_span: 1,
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

    #[test]
    fn one_more_exact_height_unit_moves_following_text_without_rewrapping() {
        let sections = [SectionPages::next(
            3,
            PageSpec {
                width: 8000,
                height: 4000,
                left: 640,
                right: 640,
                top: 640,
                bottom: 640,
                space_before: 0,
                space_after: 0,
            },
        )];
        let sizes = std::array::from_fn::<_, 3, _>(|_| ParagraphSize::uniform(768));
        let styles = [FlowStyle::default(); 3];
        let text = ["Before", "", "After"].map(str::to_string);
        let layout = |session: &mut LayoutSession, input: &TableInput| {
            session
                .layout_sectioned_table_pages(
                    &text,
                    &sections,
                    &styles,
                    &sizes,
                    std::slice::from_ref(input),
                )
                .unwrap()
        };
        let mut input = split_input();
        input.row_split.fill(TableRowSplit::Keep);
        // Two wrapped lines plus 64/128 units of cell margins fit exactly.
        input.row_exact[0] = Some(2 * 894 + 64 + 128);
        // One body line (894) fits after the final table row with no
        // remaining space. The first table row cannot share that sheet.
        input.row_exact[1] = Some(2720 - 894);
        let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
        let fit = layout(&mut session, &input);
        let first = &fit.page_table_rows(1).unwrap()[0];
        assert_eq!(first.cells[0].rows.len(), 2);
        assert_eq!(first.cells[0].rows[1].bottom + 128, first.bottom);
        let last = fit.page_table_rows(2).unwrap().last().unwrap();
        assert_eq!(last.bottom, fit.rows[2][0].top);
        assert_eq!(fit.rows[2][0].bottom, 3360);
        input.row_exact[1] = Some(2720 - 894 + 1);
        let spill = layout(&mut session, &input);
        let taller = spill.page_table_rows(2).unwrap().last().unwrap();
        assert_eq!(taller.bottom, last.bottom + 1);
        assert_eq!(taller.cells, last.cells);
        assert!(spill.rows[2].is_empty());
        assert_eq!(spill.rows[3][0].paragraph, 2);
        let cold = layout(
            &mut LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0).unwrap(),
            &input,
        );
        assert_eq!(spill.rows, cold.rows);
        assert_eq!(spill.table_rows, cold.table_rows);
        input.row_exact[1] = Some(2721);
        assert_eq!(
            session.prepare_tables(&[input], &sections).unwrap_err(),
            "body block 1, table row 1: exact row height does not fit on a page"
        );
    }

    fn split_input() -> TableInput {
        let cell = |text: &str| CellInput {
            text: text.into(),
            numbering: None,
            size: ParagraphSize::uniform(768),
            face_spans: Vec::new(),
            style: FlowStyle::default(),
            has_other_run_sizes: false,
            width: 3000,
            row_span: 1,
        };
        TableInput {
            body_index: 1,
            width: 6000,
            align: FlowAlign::Left,
            header_rows: 0,
            row_minimum: vec![0, 0],
            row_exact: vec![None, None],
            row_split: vec![TableRowSplit::Explicit, TableRowSplit::Keep],
            margins: [64, 64, 128, 64],
            rows: vec![
                vec![cell("AAAA BBBB"), cell("Z")],
                vec![cell("X"), cell("A")],
            ],
        }
    }

    #[test]
    fn row_fragments_fill_leftover_space_and_recheck_exact_fit_when_last_band_changes() {
        const ROW_HEIGHT: i32 = 894;
        let page = PageSpec {
            width: 8000,
            height: 2 * 640 + 3 * ROW_HEIGHT + 64,
            left: 640,
            right: 640,
            top: 640,
            bottom: 640,
            space_before: 0,
            space_after: 0,
        };
        let sections = [SectionPages::next(3, page)];
        let size = ParagraphSize::uniform(768);
        let sizes = [size.clone(), size.clone(), size];
        let styles = [FlowStyle::default(); 3];
        let text = ["Before", "", "After"].map(str::to_string);
        let layout = |session: &mut LayoutSession, input: &TableInput| {
            session
                .layout_sectioned_table_pages(
                    &text,
                    &sections,
                    &styles,
                    &sizes,
                    std::slice::from_ref(input),
                )
                .unwrap()
        };
        let fragment = |row: &TableRow| {
            (
                row.body_index,
                row.row,
                row.fragment_start,
                row.fragment_end,
            )
        };
        let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
        let mut input = split_input();
        let first = layout(&mut session, &input);
        let head = &first.table_rows[0][0];
        let tail = &first.table_rows[1][0];
        assert_eq!(first.table_rows[0].len(), 1);
        assert_eq!(fragment(head), (1, 0, 0, 1));
        assert_eq!(fragment(tail), (1, 0, 1, 2));
        assert_eq!(fragment(&first.table_rows[1][1]), (1, 1, 0, 1));
        assert_eq!(head.top, first.rows[0][0].bottom);
        assert_eq!(head.cells[0].rows[0].top, head.top + 64);
        assert_eq!(head.cells[0].rows[0].bottom, head.bottom);
        assert_eq!(
            first.hit_test(0, head.cells[0].rows[0].x, head.cells[0].rows[0].top),
            None
        );
        assert_eq!(tail.cells[0].rows[0].top, tail.top);
        assert_eq!(tail.cells[0].rows[0].bottom + 128, tail.bottom);
        assert_eq!(tail.cells[0].rows[0].line, 0);
        assert_eq!(tail.cells[0].lines.len(), 1);
        assert!(tail.cells[1].rows.is_empty() && tail.cells[1].lines.is_empty());
        assert_eq!(tail.cells[1].x, head.cells[1].x);
        assert_eq!(
            head.bottom - head.top + tail.bottom - tail.top,
            2 * ROW_HEIGHT + 192
        );
        assert!(2 * ROW_HEIGHT + 192 <= page.height - page.top - page.bottom);
        assert_eq!(
            first
                .rows
                .iter()
                .flat_map(|rows| rows.iter())
                .map(|row| row.paragraph)
                .collect::<Vec<_>>(),
            [0, 2]
        );

        input.rows[0][0].text = "AAAA CCCC".into();
        let tail_edit = layout(&mut session, &input);
        assert!(Arc::ptr_eq(&first.table_rows[0], &tail_edit.table_rows[0]));
        assert_ne!(first.table_rows[1], tail_edit.table_rows[1]);

        // Appending makes band 1 interior. Without the bottom margin it
        // now fits exactly; the cached break before it is no longer valid.
        input.rows[0][0].text.push_str(" DDDD");
        let appended = layout(&mut session, &input);
        let cold = layout(
            &mut LayoutSession::with_cache_budget(FONT.to_vec(), 768, 0).unwrap(),
            &input,
        );
        assert_eq!(appended.table_rows, cold.table_rows);
        assert_eq!(appended.rows, cold.rows);
        assert_eq!(appended.table_rows[0].len(), 1);
        let head = &appended.table_rows[0][0];
        assert_eq!(fragment(head), (1, 0, 0, 2));
        assert_eq!(head.bottom, page.height - page.bottom);
        assert_eq!(head.cells[0].lines.len(), 2);
        assert_eq!(
            head.cells[0]
                .rows
                .iter()
                .map(|row| row.line)
                .collect::<Vec<_>>(),
            [0, 1]
        );
        assert_eq!(fragment(&appended.table_rows[1][0]), (1, 0, 2, 3));
        assert_eq!(
            layout(&mut session, &input).layout.reuse.page_hits,
            appended.rows.len()
        );

        input.rows[0][0].text = "AAAA CCCC".into();
        assert_eq!(
            layout(&mut session, &input).table_rows,
            tail_edit.table_rows
        );
    }

    #[test]
    fn largest_cell_line_box_controls_each_band_and_keeps_its_leading() {
        let cell = |boxes: &[(i32, i32)]| TableCell {
            x: 0,
            width: 100,
            row_span: 1,
            rows: boxes
                .iter()
                .enumerate()
                .map(|(line, &(top, bottom))| Row {
                    paragraph: 0,
                    line,
                    x: 0,
                    top,
                    baseline: bottom - 1,
                    bottom,
                })
                .collect(),
            lines: Arc::new(Vec::new()),
            label: None,
        };
        let mut cells = [
            cell(&[(0, 6), (8, 28)]),
            cell(&[(0, 12), (17, 24), (25, 34)]),
        ];
        assert!(!uniform_bands(&cells, &cells[1]));
        assert_eq!(
            align_bands(&mut cells, 3, 2, 3, 22).unwrap(),
            [0, 14, 36, 49]
        );
        assert_eq!(
            cells.map(|cell| cell
                .rows
                .iter()
                .map(|row| (row.top, row.bottom))
                .collect::<Vec<_>>()),
            [vec![(2, 8), (16, 36)], vec![(2, 14), (19, 26), (37, 46)]]
        );
        let mut shared = [
            cell(&[(0, 12), (17, 24)]),
            cell(&[(0, 12), (17, 24), (25, 34)]),
        ];
        assert!(!uniform_bands(&shared, &shared[1]));
        shared = [
            cell(&[(0, 12), (12, 24)]),
            cell(&[(0, 12), (12, 24), (24, 34)]),
        ];
        assert!(uniform_bands(&shared, &shared[1]));
        let unchanged = shared.clone();
        assert_eq!(
            align_bands(&mut shared, 3, 0, 0, 22).unwrap(),
            [0, 12, 24, 34]
        );
        assert_eq!(shared, unchanged);
        shared[0].rows[1].baseline -= 1;
        assert!(!uniform_bands(&shared, &shared[1]));
    }

    #[test]
    fn split_table_guards_reject_combinations_and_an_oversized_band() {
        let mut input = split_input();
        let mut session = LayoutSession::new(FONT.to_vec(), 768).unwrap();
        let page = PageSpec {
            width: 8000,
            height: 3000,
            left: 640,
            right: 640,
            top: 640,
            bottom: 640,
            space_before: 0,
            space_after: 0,
        };
        let mut reject = |input: &TableInput, page| {
            session
                .prepare_tables(std::slice::from_ref(input), &[SectionPages::next(2, page)])
                .unwrap_err()
        };
        input.row_split[0] = TableRowSplit::Default;
        assert!(reject(&input, page).contains("require zero vertical cell margins"));
        input.row_split[0] = TableRowSplit::Explicit;
        input.header_rows = 1;
        assert!(reject(&input, page).contains("cannot combine"));
        input.header_rows = 0;
        input.rows[0][0].row_span = 2;
        assert!(reject(&input, page).contains("cannot combine"));
        input.rows[0][0].row_span = 1;
        input.row_minimum[1] = 1;
        assert!(reject(&input, page).contains("cannot combine"));
        input.row_minimum[1] = 0;
        assert!(
            reject(
                &input,
                PageSpec {
                    height: 2200,
                    ..page
                }
            )
            .contains("row band does not fit")
        );
        input.row_split.pop();
        assert!(reject(&input, page).contains("table row split count differs"));
    }
}
