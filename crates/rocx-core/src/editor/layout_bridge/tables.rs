//! Narrow fixed-grid table discovery for the workspace layout engine.
use std::collections::BTreeSet;

use super::{
    Children, ImportedDocument, Node, Profile, ResolvedParagraphSizes, attrs, bookmarks, content,
    font_sizes::SizeResolver,
    hyperlinks, inline_images, inline_page_breaks, missing_body,
    numbering::{self, DirectListSpec, ListLabelFormat, ListLabelTemplate},
    paragraph, sectioned, size_resolver, stories, unique_properties, verify_document_markup,
};
use crate::{
    Diagnostic, Result, Rule, TableAlignment, editor::resource_fields::unsigned_decimal,
    ooxml::WordParts,
};

/// Effective table-wide cell insets in source twips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableMarginsTwips {
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
    pub left: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableRowSplit {
    /// Direct `w:cantSplit` is true.
    Keep,
    /// Direct `w:cantSplit` is false.
    Explicit,
    /// No row properties and no effective table style supplying a split rule.
    /// Layout must prove that the shared line bands preserve cell geometry.
    Default,
}

impl TableRowSplit {
    pub fn permits_split(self) -> bool {
        self != Self::Keep
    }
}

/// The geometry of a guarded table, keyed to the original body slot.
#[derive(Debug, PartialEq, Eq)]
pub struct FixedGridTable {
    pub body_index: usize,
    pub columns_twips: Vec<u32>,
    /// Direct physical table alignment; absent retains the left-edge default.
    pub alignment: Option<TableAlignment>,
    pub margins: TableMarginsTwips,
    pub row_count: usize,
    pub header_rows: usize,
    /// Direct minimum heights, with zero for rows without a minimum.
    pub row_minimum_twips: Vec<u32>,
    /// Direct exact heights in physical row order.
    pub row_exact_twips: Vec<Option<u32>>,
    /// Split policy in physical row order.
    pub row_split: Vec<TableRowSplit>,
}

/// Size cascade for a guarded table, in physical row and cell order.
#[derive(Debug)]
pub struct ResolvedFixedGridTable {
    pub geometry: FixedGridTable,
    pub rows: Vec<Vec<ResolvedParagraphSizes>>,
    /// In physical cell order: zero for a continuation, one for an ordinary
    /// cell, or the full number of rows covered by a restart.
    pub row_spans: Vec<Vec<usize>>,
    /// Direct cell list specs in source row and cell order.
    pub numbering: Vec<Vec<Option<DirectListSpec>>>,
}

/// Body paragraph sizes (including image paragraphs), plus non-text items keyed by body slot.
#[derive(Debug)]
pub struct ResolvedSectionedFlow {
    pub paragraphs: Vec<ResolvedParagraphSizes>,
    /// Effective spacing for body paragraphs using the inherited spacing profile.
    pub paragraph_spacing: Vec<Option<super::ResolvedParagraphSpacing>>,
    /// Guarded hyperlinks in physical inline order, one vector per paragraph.
    pub hyperlinks: Vec<Vec<hyperlinks::ResolvedBodyHyperlink>>,
    /// Guarded bookmark pairs in physical body and inline order.
    pub bookmarks: Vec<super::ResolvedBodyBookmark>,
    /// Direct range anchors and relationship-selected comment stories.
    pub comments: Vec<super::ResolvedCommentRange>,
    /// Guarded cached field and control text in physical inline order.
    pub stored_inlines: Vec<Vec<super::ResolvedStoredInline>>,
    pub tables: Vec<ResolvedFixedGridTable>,
    pub images: Vec<inline_images::ResolvedBodyImage>,
    pub ellipses: Vec<inline_images::ResolvedBodyEllipse>,
    pub charts: Vec<inline_images::ResolvedBodyChart>,
    pub labeled_shapes: Vec<inline_images::ResolvedLabeledShape>,
    pub text_boxes: Vec<inline_images::ResolvedTextBox>,
    /// Guarded standalone stacked fractions, in physical body order.
    pub fractions: Vec<super::ResolvedBodyFraction>,
    pub footnotes: Vec<super::ResolvedFootnote>,
    /// Direct, paintable borders in section order, including an implicit final section.
    pub page_borders: Vec<Option<crate::PageBorders>>,
    /// Body indices of empty paragraphs whose only property closes a section.
    pub section_markers: Vec<usize>,
    /// Guarded standalone page-break runs in body order: original body block
    /// and final raw inline index (excluding pPr). Their run sizes are retained.
    pub trailing_page_breaks: Vec<(usize, usize)>,
    /// Whether the relationship-selected settings enable even-page stories.
    pub even_page_stories: bool,
    /// An explicitly authored fallback pitch, in twips, when direct tabs need it.
    pub default_tab_interval: Option<i32>,
}

/// Check sectioned markup with fixed-grid tables, direct RGB body runs, and
/// ordinary text hyperlinks to external HTTP(S) targets or guarded body
/// bookmarks, and image-only paragraphs with one embedded PNG or JPEG in
/// the body. A standalone trailing inline page break may separate two
/// ordinary text paragraphs in the same section.
///
/// Allows default, first- and even-page header and footer references.
/// Callers still check the typed section, story and numbering projections.
/// For the tables, each resolved size list must match the typed cell runs.
pub fn resolve_sectioned_table_flow(
    doc: &ImportedDocument,
    baseline: i32,
) -> Result<ResolvedSectionedFlow> {
    let root = doc.package.word(&doc.main)?;
    let mut tables = Vec::new();
    let mut images = Vec::new();
    let body = verify_document_markup(
        &root,
        Profile::SectionedTableFlow,
        Some(&mut tables),
        Some(&mut images),
    )?;
    let bookmarks = bookmarks::collect(body)?;
    let comments = super::comments::resolve(doc, body)?;
    let trailing_page_breaks = inline_page_breaks::collect(body)?;
    let page_borders = super::page_borders::resolve(body)?;
    let section_markers = body
        .elements()
        .enumerate()
        .filter_map(|(index, block)| {
            (block.name == "w:p"
                && block
                    .elements()
                    .map(|node| node.name.as_str())
                    .eq(["w:pPr"])
                && block
                    .child("w:pPr")?
                    .elements()
                    .map(|node| node.name.as_str())
                    .eq(["w:sectPr"]))
            .then_some(index)
        })
        .collect();
    let even_page_stories = sectioned::verify_settings(
        doc,
        Profile::SectionedTableFlow,
        !tables.is_empty(),
        !trailing_page_breaks.is_empty(),
        body.elements().any(sectioned::has_decimal_tab),
    )?;
    let default_tab_interval = sectioned::default_tab_interval(doc, body)?;
    stories::verify_references(doc, body)?;
    let styles = doc.style_part()?;
    let styles = styles.as_ref().map(|(_, root)| root);
    let mut resolver = size_resolver(doc, styles, baseline, Profile::SectionedTableFlow)?;
    if !images.is_empty() {
        resolver.verify_image_defaults(styles)?;
    }
    // Direct w:tblStyle and the settings override are rejected above. A
    // validated w:tblLook can only select conditions of the effective table
    // style, and this guard excludes both conditional formatting and bases.
    let default_margins = if !tables.is_empty()
        && let Some(style) = resolver.default_table_style()?
    {
        let margins = verify_inert_table_style(style)
            .map_err(|error| Diagnostic::new(Rule::UnsupportedProfile, error).at("styles"))?;
        margins.filter(|_| style.get("w:styleId") == Some("TableNormal"))
    } else {
        None
    };
    let tables = tables
        .into_iter()
        .map(|table| {
            let index = table.body_index;
            table.with_margins(default_margins).map_err(|error| {
                Diagnostic::new(Rule::UnsupportedProfile, error).at(format!("body block {index}"))
            })
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut paragraphs = Vec::new();
    let mut paragraph_spacing = Vec::new();
    let mut fractions = Vec::new();
    for (index, block) in body
        .elements()
        .enumerate()
        .filter(|(_, block)| block.name == "w:p")
    {
        let (sizes, spacing) =
            resolver.sectioned_body_paragraph(block, &format!("body block {index}"))?;
        if super::math_fractions::has_direct_math(block) {
            if fractions.len() == 64 {
                return Err(Diagnostic::new(
                    Rule::UnsupportedProfile,
                    "too many standalone fractions",
                )
                .at("body")
                .into());
            }
            fractions.push(super::math_fractions::resolve(
                doc,
                block,
                index,
                sizes.default_size,
            )?);
        }
        paragraphs.push(sizes);
        paragraph_spacing.push(spacing);
    }
    if !fractions.is_empty() {
        super::math_fractions::verify_settings(doc)?;
        resolver.verify_default_character_style(styles)?;
    }
    let hyperlinks = hyperlinks::resolve(doc, body, &bookmarks)?;
    let footnotes = super::footnotes::resolve(doc, body)?;
    let stored_inlines = super::stored_fields::collect(body);
    let inline_images::ResolvedDrawings {
        images,
        ellipses,
        charts,
        labeled_shapes,
        text_boxes,
    } = inline_images::resolve(doc, images)?;
    let mut used_num_ids = BTreeSet::new();
    for (index, block) in body.elements().enumerate().filter(|(_, block)| {
        block.name == "w:p"
            && block
                .child("w:pPr")
                .and_then(|p| p.child("w:numPr"))
                .is_some()
    }) {
        let reference = numbering::direct_reference(block).map_err(|message| {
            Diagnostic::new(Rule::UnsupportedProfile, message).at(format!("body block {index}"))
        })?;
        used_num_ids.insert(reference.id);
    }
    let tables = tables
        .into_iter()
        .map(|table| table.resolve(&mut resolver, doc, &mut used_num_ids))
        .collect::<Result<_>>()?;
    Ok(ResolvedSectionedFlow {
        paragraphs,
        paragraph_spacing,
        hyperlinks,
        bookmarks,
        comments,
        stored_inlines,
        tables,
        images,
        ellipses,
        charts,
        labeled_shapes,
        text_boxes,
        fractions,
        footnotes,
        page_borders,
        section_markers,
        trailing_page_breaks,
        even_page_stories,
        default_tab_interval,
    })
}

#[derive(Debug)]
pub(super) struct GuardedTable<'a> {
    body_index: usize,
    columns_twips: Vec<u32>,
    alignment: Option<TableAlignment>,
    direct_margins: Option<TableMarginsTwips>,
    header_rows: usize,
    row_minimum_twips: Vec<u32>,
    row_exact_twips: Vec<Option<u32>>,
    row_split: Vec<TableRowSplit>,
    paragraphs: Vec<Vec<&'a Node>>,
    row_spans: Vec<Vec<usize>>,
}

impl<'a> GuardedTable<'a> {
    pub(super) fn with_resolved_margins(
        self,
        default_margins: Option<TableMarginsTwips>,
    ) -> Check<(FixedGridTable, Vec<Vec<&'a Node>>)> {
        let table = self.with_margins(default_margins)?;
        Ok((table.geometry, table.paragraphs))
    }

    fn with_margins(self, default_margins: Option<TableMarginsTwips>) -> Check<CheckedTable<'a>> {
        let margins = match self.direct_margins {
            Some(margins) => margins,
            None => {
                let margins = default_margins.ok_or(
                    "expected direct w:tblCellMar or four explicit cell margins in default TableNormal",
                )?;
                // Preserve the direct split profile. Only omitted properties
                // can use inherited insets subject to layout's band proof.
                if self.row_split.contains(&TableRowSplit::Explicit) {
                    return Err("default table cell margins require unsplittable rows".into());
                }
                for &width in &self.columns_twips {
                    check_cell_text_width(width, margins)?;
                }
                margins
            }
        };
        Ok(CheckedTable {
            geometry: FixedGridTable {
                body_index: self.body_index,
                columns_twips: self.columns_twips,
                alignment: self.alignment,
                margins,
                row_count: self.paragraphs.len(),
                header_rows: self.header_rows,
                row_minimum_twips: self.row_minimum_twips,
                row_exact_twips: self.row_exact_twips,
                row_split: self.row_split,
            },
            paragraphs: self.paragraphs,
            row_spans: self.row_spans,
        })
    }
}

#[derive(Debug)]
struct CheckedTable<'a> {
    geometry: FixedGridTable,
    paragraphs: Vec<Vec<&'a Node>>,
    row_spans: Vec<Vec<usize>>,
}

impl<'a> CheckedTable<'a> {
    fn resolve(
        self,
        resolver: &mut SizeResolver<'a>,
        doc: &ImportedDocument,
        used_num_ids: &mut BTreeSet<u32>,
    ) -> Result<ResolvedFixedGridTable> {
        let index = self.geometry.body_index;
        let numbering = self.numbered_cells(doc, used_num_ids)?;
        let rows = self
            .paragraphs
            .into_iter()
            .enumerate()
            .map(|(row, cells)| {
                cells
                    .into_iter()
                    .enumerate()
                    .map(|(cell, paragraph)| {
                        resolver.paragraph(
                            paragraph,
                            &format!("body block {index} table row {row} cell {cell}"),
                        )
                    })
                    .collect()
            })
            .collect::<Result<_>>()?;
        Ok(ResolvedFixedGridTable {
            geometry: self.geometry,
            rows,
            row_spans: self.row_spans,
            numbering,
        })
    }

    fn numbered_cells(
        &self,
        doc: &ImportedDocument,
        used_num_ids: &mut BTreeSet<u32>,
    ) -> Result<Vec<Vec<Option<DirectListSpec>>>> {
        let index = self.geometry.body_index;
        let has_direct_ref = |paragraph: &Node| {
            paragraph
                .child("w:pPr")
                .and_then(|p| p.child("w:numPr"))
                .is_some()
        };
        if !self.paragraphs.iter().flatten().any(|p| has_direct_ref(p)) {
            return Ok(self
                .paragraphs
                .iter()
                .map(|cells| vec![None; cells.len()])
                .collect());
        }
        let table_error = |message| {
            Diagnostic::new(Rule::UnsupportedProfile, message).at(format!("body block {index}"))
        };
        if self.geometry.header_rows != 0
            || self
                .geometry
                .row_split
                .iter()
                .any(|policy| *policy != TableRowSplit::Keep)
            || self.geometry.row_exact_twips.iter().any(Option::is_some)
            || self.row_spans.iter().flatten().any(|&span| span != 1)
        {
            return Err(table_error("numbered cells require ordinary unsplittable rows").into());
        }
        let mut cell_ids = BTreeSet::new();
        let mut requests = Vec::new();
        for (row, cells) in self.paragraphs.iter().enumerate() {
            for (cell, &paragraph) in cells.iter().enumerate() {
                let location = format!("body block {index} table row {row} cell {cell}");
                let reference = if has_direct_ref(paragraph) {
                    let reference = numbering::direct_reference(paragraph).map_err(|message| {
                        Diagnostic::new(Rule::UnsupportedProfile, message).at(&location)
                    })?;
                    if used_num_ids.contains(&reference.id) {
                        return Err(table_error("numbered cells cannot share numId with body paragraphs or another table").into());
                    }
                    cell_ids.insert(reference.id);
                    Some(reference)
                } else {
                    None
                };
                requests.push((paragraph, reference, location));
            }
        }
        let mut specs = numbering::resolve_list_specs(doc, requests)?.into_iter();
        let result = self.paragraphs.iter().map(|row| {
            row.iter().map(|_| {
                let spec = specs.next().expect("one numbering slot per cell");
                if spec.is_some_and(|spec| spec.level != 0
                    || spec.format != ListLabelFormat::Decimal
                    || spec.template != ListLabelTemplate::CurrentDot
                    || spec.first_row_gutter
                    || spec.left_twips != spec.hanging_twips)
                {
                    return Err(table_error("expected level-0 decimal cell numbers with one explicit hanging tab").into());
                }
                Ok(spec)
            }).collect::<Result<Vec<_>>>()
        }).collect::<Result<Vec<_>>>()?;
        used_num_ids.extend(cell_ids);
        Ok(result)
    }
}

/// Discover guarded tables in the relationship-selected main story.
///
/// This inspects only direct markup, not inherited formatting (including
/// whether table look switches have any effect), cell sizes or wrapping.
/// Use [`resolve_sectioned_table_flow`] for guarded sized import.
pub fn fixed_grid_tables(doc: &ImportedDocument) -> Result<Vec<FixedGridTable>> {
    let root = doc.package.word(&doc.main)?;
    let body = root.child("w:body").ok_or_else(missing_body)?;
    body.elements()
        .filter(|block| block.name != "w:sectPr")
        .enumerate()
        .filter(|(_, block)| block.name == "w:tbl")
        .map(|(index, block)| {
            table(block, index)
                .map(|table| table.geometry)
                .map_err(|error| {
                    Diagnostic::new(Rule::UnsupportedProfile, error)
                        .at(format!("body block {index}"))
                        .into()
                })
        })
        .collect()
}

type Check<T> = std::result::Result<T, String>;

#[derive(Clone, Copy)]
enum VerticalMerge {
    Ordinary,
    Restart,
    Continue,
}

struct GuardedCell<'a> {
    paragraph: &'a Node,
    columns: std::ops::Range<usize>,
    merge: VerticalMerge,
}

struct GuardedRow<'a> {
    cells: Vec<GuardedCell<'a>>,
    header: bool,
    minimum: u32,
    exact: Option<u32>,
    split: TableRowSplit,
}

#[derive(Clone, Copy)]
struct MergeOrigin {
    end_column: usize,
    row: usize,
    cell: usize,
}

fn exact_elements<const N: usize>(node: &Node) -> Option<[&Node; N]> {
    let mut children = node.elements();
    let mut result = [node; N];
    for child in &mut result {
        *child = children.next()?;
    }
    children.next().is_none().then_some(result)
}

fn table(node: &Node, body_index: usize) -> Check<CheckedTable<'_>> {
    discover_table(node, body_index, true)?.with_margins(None)
}

pub(super) fn discover_table(
    node: &Node,
    body_index: usize,
    direct_only: bool,
) -> Check<GuardedTable<'_>> {
    discover_table_with_cells(node, body_index, direct_only, false)
}

pub(super) fn discover_weighted_table(node: &Node, body_index: usize) -> Check<GuardedTable<'_>> {
    discover_table_with_cells(node, body_index, true, true)
}

fn discover_table_with_cells(
    node: &Node,
    body_index: usize,
    direct_only: bool,
    weighted: bool,
) -> Check<GuardedTable<'_>> {
    attrs(node, &[])?;
    content(node, Children::Elements)?;
    let mut parts = node.elements();
    let props = parts
        .next()
        .filter(|p| p.name == "w:tblPr")
        .ok_or("expected w:tblPr")?;
    let grid = parts
        .next()
        .filter(|p| p.name == "w:tblGrid")
        .ok_or("expected w:tblGrid")?;
    attrs(props, &[])?;
    content(props, Children::Elements)?;
    let mut properties = props.elements().peekable();
    let width = properties
        .next()
        .ok_or("expected an explicit table width")?;
    let width = twips(width, "w:tblW")?;
    let alignment = properties
        .next_if(|property| property.name == "w:jc")
        .map(table_alignment)
        .transpose()?;
    let layout = properties.next().ok_or("expected fixed table layout")?;
    attrs(layout, &["w:type"])?;
    content(layout, Children::Empty)?;
    if layout.name != "w:tblLayout" || layout.get("w:type") != Some("fixed") {
        return Err("expected fixed table layout".into());
    }
    let margins = properties
        .next_if(|property| property.name == "w:tblCellMar")
        .map(cell_margins)
        .transpose()?;
    if let Some(look) = properties.next_if(|property| property.name == "w:tblLook") {
        verify_table_look(look)?;
    }
    if let Some(property) = properties.next() {
        return Err(format!(
            "unsupported or misplaced table property {}",
            property.name
        ));
    }
    if direct_only && !weighted && margins.is_none() {
        return Err("expected explicit table-wide cell margins (w:tblCellMar)".into());
    }
    attrs(grid, &[])?;
    content(grid, Children::Elements)?;
    let mut columns_twips = Vec::new();
    for col in grid.elements() {
        attrs(col, &["w:w"])?;
        content(col, Children::Empty)?;
        if col.name != "w:gridCol" || columns_twips.len() == 32 {
            return Err("expected at most 32 fixed grid columns".into());
        }
        let size = col
            .get("w:w")
            .and_then(unsigned_decimal)
            .ok_or("unknown grid column width")?;
        if let Some(margins) = margins {
            check_cell_text_width(size, margins)?;
        }
        columns_twips.push(size);
    }
    if columns_twips.is_empty()
        || columns_twips.iter().map(|&n| u64::from(n)).sum::<u64>() != u64::from(width)
    {
        return Err("table width must match the sum of its explicit grid widths".into());
    }
    let mut paragraphs = Vec::new();
    // Unresolved restart cells stay None until at least one continuation.
    let mut row_spans: Vec<Vec<Option<usize>>> = Vec::new();
    let mut active = vec![None::<MergeOrigin>; columns_twips.len()];
    let mut header_rows = 0;
    let mut row_minimum_twips = Vec::new();
    let mut row_exact_twips = Vec::new();
    let mut row_split = Vec::new();
    for (index, row) in parts.enumerate() {
        if index == 256 {
            return Err("too many rows in fixed-grid table".into());
        }
        let GuardedRow {
            cells,
            header,
            minimum,
            exact,
            split,
        } = table_row(
            row,
            &columns_twips,
            !direct_only || weighted,
            weighted,
            !direct_only,
        )
        .map_err(|error| format!("table row {index}: {error}"))?;
        if weighted
            && (alignment.is_some()
                || header
                || minimum != 0
                || exact.is_some()
                || split == TableRowSplit::Explicit
                || cells.len() != columns_twips.len()
                || cells
                    .iter()
                    .any(|cell| !matches!(cell.merge, VerticalMerge::Ordinary)))
        {
            return Err(format!(
                "table row {index}: weighted cells require unmerged, content-sized rows with omitted row properties or explicit w:cantSplit, and default table alignment"
            ));
        }
        if alignment.is_some()
            && (header
                || minimum != 0
                || exact.is_some()
                || split.permits_split()
                || cells.len() != columns_twips.len()
                || cells
                    .iter()
                    .any(|cell| !matches!(cell.merge, VerticalMerge::Ordinary)))
        {
            return Err(format!(
                "table row {index}: explicit table alignment requires whole rectangular rows without headers or explicit heights"
            ));
        }
        if header {
            if header_rows != index {
                return Err("expected table headers in one leading run".into());
            }
            header_rows += 1;
        }
        let mut next = vec![None; columns_twips.len()];
        let mut spans = Vec::with_capacity(cells.len());
        let mut row_paragraphs = Vec::with_capacity(cells.len());
        for (cell_index, cell) in cells.into_iter().enumerate() {
            let start = cell.columns.start;
            let end = cell.columns.end;
            let span = match cell.merge {
                VerticalMerge::Ordinary => Some(1),
                VerticalMerge::Restart => {
                    next[start] = Some(MergeOrigin {
                        end_column: end,
                        row: index,
                        cell: cell_index,
                    });
                    None
                }
                VerticalMerge::Continue => {
                    let context = |error| format!("table row {index}: cell {cell_index}: {error}");
                    let origin = active[start]
                        .filter(|origin| origin.end_column == end)
                        .ok_or_else(|| {
                            context(
                                "w:vMerge continuation has no matching previous-row grid interval",
                            )
                        })?;
                    if !header && origin.row < header_rows {
                        return Err(context("w:vMerge may not cross the header/data boundary"));
                    }
                    next[start] = Some(origin);
                    row_spans[origin.row][origin.cell] = Some(index - origin.row + 1);
                    Some(0)
                }
            };
            spans.push(span);
            row_paragraphs.push(cell.paragraph);
        }
        active = next;
        row_spans.push(spans);
        row_minimum_twips.push(minimum);
        row_exact_twips.push(exact);
        row_split.push(split);
        paragraphs.push(row_paragraphs);
    }
    if paragraphs.is_empty() {
        return Err("expected at least one fixed-grid table row".into());
    }
    if header_rows == paragraphs.len() {
        return Err("table headers require at least one following data row".into());
    }
    let row_spans: Vec<_> = row_spans
        .into_iter()
        .enumerate()
        .map(|(row, spans)| {
            spans
                .into_iter()
                .enumerate()
                .map(|(cell, span)| {
                    span.ok_or_else(|| {
                        format!(
                            "table row {row}: cell {cell}: w:vMerge restart has no continuation"
                        )
                    })
                })
                .collect::<Check<Vec<_>>>()
        })
        .collect::<Check<_>>()?;
    let permits_split = row_split.iter().copied().any(TableRowSplit::permits_split);
    if permits_split {
        if header_rows > 0 {
            return Err("splittable table rows cannot be combined with repeated headers".into());
        }
        if row_spans.iter().flatten().any(|&span| span != 1) {
            return Err("splittable table rows cannot be combined with vertical merges".into());
        }
        if row_minimum_twips.iter().any(|&minimum| minimum > 0) {
            return Err("splittable table rows cannot be combined with minimum row heights".into());
        }
    }
    if row_exact_twips.iter().any(Option::is_some)
        && (permits_split || header_rows > 0 || row_spans.iter().flatten().any(|&span| span != 1))
    {
        return Err(
            "exact table row heights cannot be combined with splittable rows, repeated headers, or vertical merges"
                .into(),
        );
    }
    Ok(GuardedTable {
        body_index,
        columns_twips,
        alignment,
        direct_margins: margins,
        header_rows,
        row_minimum_twips,
        row_exact_twips,
        row_split,
        paragraphs,
        row_spans,
    })
}

fn check_cell_text_width(width: u32, margins: TableMarginsTwips) -> Check<()> {
    if u64::from(width) <= u64::from(margins.left) + u64::from(margins.right) {
        return Err("cell margins leave no text width".into());
    }
    Ok(())
}

fn table_alignment(node: &Node) -> Check<TableAlignment> {
    attrs(node, &["w:val"])?;
    content(node, Children::Empty)?;
    match node.get("w:val") {
        Some("left") => Ok(TableAlignment::Left),
        Some("center") => Ok(TableAlignment::Center),
        Some("right") => Ok(TableAlignment::Right),
        _ => Err("expected direct w:jc table alignment left, center, or right".into()),
    }
}

fn verify_table_look(node: &Node) -> Check<()> {
    const FLAGS: [(&str, u16); 6] = [
        ("w:firstRow", 0x0020),
        ("w:lastRow", 0x0040),
        ("w:firstColumn", 0x0080),
        ("w:lastColumn", 0x0100),
        ("w:noHBand", 0x0200),
        ("w:noVBand", 0x0400),
    ];
    let [
        first_row,
        last_row,
        first_col,
        last_col,
        no_h_band,
        no_v_band,
    ] = FLAGS.map(|(name, _)| name);
    attrs(
        node,
        &[
            first_row, last_row, first_col, last_col, no_h_band, no_v_band, "w:val",
        ],
    )?;
    content(node, Children::Empty)?;
    let mask = node
        .get("w:val")
        .map(|value| {
            if value.len() != 4 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("invalid w:tblLook mask");
            }
            let mask = u16::from_str_radix(value, 16).map_err(|_| "invalid w:tblLook mask")?;
            let known = FLAGS.iter().fold(0, |bits, (_, bit)| bits | bit);
            if mask & !known != 0 {
                return Err("unsupported bits in w:tblLook mask");
            }
            Ok(mask)
        })
        .transpose()?;
    // Only accept unambiguous encodings. Never project the switches as
    // geometry (in particular, firstRow does not mean tblHeader).
    for (name, bit) in FLAGS {
        let enabled = match node.get(name) {
            None => continue,
            Some("1" | "true" | "on") => true,
            Some("0" | "false" | "off") => false,
            Some(_) => return Err(format!("invalid w:tblLook attribute {name}")),
        };
        if mask.is_some_and(|mask| (mask & bit != 0) != enabled) {
            return Err(format!("w:tblLook mask disagrees with {name}"));
        }
    }
    Ok(())
}

pub(super) fn verify_inert_table_style(style: &Node) -> Check<Option<TableMarginsTwips>> {
    attrs(
        style,
        &["w:type", "w:styleId", "w:default", "w:customStyle"],
    )?;
    content(style, Children::Elements)?;
    unique_properties(style)?;
    let mut margins = None;
    for child in style.elements() {
        match child.name.as_str() {
            "w:name" | "w:aliases" | "w:uiPriority" | "w:hidden" | "w:semiHidden"
            | "w:unhideWhenUsed" | "w:qFormat" | "w:locked" | "w:rsid" => {
                attrs(child, &["w:val"])?;
                content(child, Children::Empty)?;
            }
            "w:tblPr" => {
                attrs(child, &[])?;
                content(child, Children::Elements)?;
                unique_properties(child)?;
                for prop in child.elements() {
                    match prop.name.as_str() {
                        "w:tblInd" if twips(prop, "w:tblInd")? == 0 => (),
                        "w:tblCellMar" => margins = Some(cell_margins(prop)?),
                        _ => {
                            return Err(format!(
                                "unsupported inherited table property {}",
                                prop.name
                            ));
                        }
                    }
                }
            }
            _ => {
                return Err(format!(
                    "unsupported default table style property {}",
                    child.name
                ));
            }
        }
    }
    Ok(margins)
}

fn twips(node: &Node, name: &str) -> Check<u32> {
    attrs(node, &["w:w", "w:type"])?;
    content(node, Children::Empty)?;
    if node.name != name || node.get("w:type") != Some("dxa") {
        return Err(format!("expected {name} in explicit twips"));
    }
    node.get("w:w")
        .and_then(unsigned_decimal)
        .ok_or_else(|| format!("invalid {name} measure"))
}

fn cell_margins(node: &Node) -> Check<TableMarginsTwips> {
    attrs(node, &[])?;
    content(node, Children::Elements)?;
    if node.name != "w:tblCellMar" {
        return Err("expected table-wide cell margins".into());
    }
    let mut result = [None; 4];
    for side in node.elements() {
        let index = match side.name.as_str() {
            "w:top" => 0,
            "w:right" => 1,
            "w:bottom" => 2,
            "w:left" => 3,
            _ => return Err(format!("unsupported cell margin {}", side.name)),
        };
        if result[index]
            .replace(twips(side, side.name.as_str())?)
            .is_some()
        {
            return Err(format!("duplicate cell margin {}", side.name));
        }
    }
    let [Some(top), Some(right), Some(bottom), Some(left)] = result else {
        return Err("expected four explicit cell margins".into());
    };
    Ok(TableMarginsTwips {
        top,
        right,
        bottom,
        left,
    })
}

fn table_row<'a>(
    node: &'a Node,
    widths: &[u32],
    allow_omitted_properties: bool,
    weighted: bool,
    numbered: bool,
) -> Check<GuardedRow<'a>> {
    if node.name != "w:tr" {
        return Err("expected only direct table rows".into());
    }
    attrs(node, &[])?;
    content(node, Children::Elements)?;
    let mut elements = node.elements().peekable();
    let (split, header, minimum, exact) =
        if let Some(props) = elements.next_if(|p| p.name == "w:trPr") {
            row_properties(props)?
        } else if allow_omitted_properties {
            // The sectioned resolver separately checks the effective table
            // style: a base style, conditional style, or row rule rejects.
            (TableRowSplit::Default, false, 0, None)
        } else {
            return Err("expected explicit row properties".into());
        };
    let mut cells = Vec::with_capacity(widths.len());
    let mut column = 0;
    for (index, cell) in elements.enumerate() {
        let cell = table_cell(cell, widths, column, weighted, numbered)
            .map_err(|error| format!("cell {index}: {error}"))?;
        column = cell.columns.end;
        cells.push(cell);
    }
    if column != widths.len() {
        return Err("row does not cover its fixed grid".into());
    }
    Ok(GuardedRow {
        cells,
        header,
        minimum,
        exact,
        split,
    })
}

fn row_properties(props: &Node) -> Check<(TableRowSplit, bool, u32, Option<u32>)> {
    attrs(props, &[])?;
    content(props, Children::Elements)?;
    unique_properties(props)?;
    let mut row_properties = props.elements();
    let keep = row_properties
        .next()
        .filter(|p| p.name == "w:cantSplit")
        .ok_or("expected direct w:cantSplit")?;
    attrs(keep, &["w:val"])?;
    content(keep, Children::Empty)?;
    let split = match keep.get("w:val") {
        None | Some("true" | "1" | "on") => TableRowSplit::Keep,
        Some("false" | "0" | "off") => TableRowSplit::Explicit,
        _ => return Err("invalid w:cantSplit value".into()),
    };
    let mut header = false;
    let mut minimum = 0;
    let mut exact = None;
    for prop in row_properties {
        content(prop, Children::Empty)?;
        match prop.name.as_str() {
            "w:tblHeader" => {
                attrs(prop, &["w:val"])?;
                header = match prop.get("w:val") {
                    None | Some("true" | "1" | "on") => true,
                    Some("false" | "0" | "off") => false,
                    _ => return Err("invalid w:tblHeader value".into()),
                };
            }
            "w:trHeight" => {
                attrs(prop, &["w:val", "w:hRule"])?;
                let positive = prop
                    .get("w:val")
                    .and_then(unsigned_decimal)
                    .filter(|&n| n > 0);
                match prop.get("w:hRule") {
                    Some("atLeast") => {
                        minimum = positive.ok_or("expected positive minimum row height")?;
                    }
                    Some("exact") => {
                        exact = Some(positive.ok_or("expected positive exact row height")?);
                    }
                    _ => return Err("expected explicit atLeast or exact row height".into()),
                }
            }
            _ => return Err(format!("unsupported row property {}", prop.name)),
        }
    }
    Ok((split, header, minimum, exact))
}

fn table_cell<'a>(
    node: &'a Node,
    widths: &[u32],
    column: usize,
    weighted: bool,
    numbered: bool,
) -> Check<GuardedCell<'a>> {
    if node.name != "w:tc" {
        return Err("expected a direct table cell".into());
    }
    attrs(node, &[])?;
    content(node, Children::Elements)?;
    let Some([props, text]) = exact_elements(node) else {
        return Err("expected cell properties and one direct paragraph".into());
    };
    attrs(props, &[])?;
    content(props, Children::Elements)?;
    if props.name != "w:tcPr" || text.name != "w:p" {
        return Err("expected w:tcPr followed by w:p".into());
    }
    let mut properties = props.elements().peekable();
    let cell_width = properties.next().ok_or("missing w:tcW")?;
    let span = if let Some(span) = properties.next_if(|p| p.name == "w:gridSpan") {
        if weighted {
            return Err("unsupported grid span in weighted cell profile".into());
        }
        attrs(span, &["w:val"])?;
        content(span, Children::Empty)?;
        span.get("w:val")
            .and_then(unsigned_decimal)
            .and_then(|span| usize::try_from(span).ok())
            .filter(|&span| span > 0)
            .ok_or("expected positive horizontal grid span")?
    } else {
        1
    };
    let merge = if let Some(merge) = properties.next_if(|p| p.name == "w:vMerge") {
        attrs(merge, &["w:val"])?;
        content(merge, Children::Empty)?;
        match merge.get("w:val") {
            Some("restart") => VerticalMerge::Restart,
            None | Some("continue") => VerticalMerge::Continue,
            _ => return Err("invalid w:vMerge value".into()),
        }
    } else {
        VerticalMerge::Ordinary
    };
    if let Some(property) = properties.next() {
        return Err(format!(
            "unsupported or misplaced cell property {}",
            property.name
        ));
    }
    let covered = widths
        .get(column..)
        .and_then(|remaining| remaining.get(..span))
        .ok_or("cell span exceeds the remaining grid")?;
    let expected = covered.iter().map(|&width| u64::from(width)).sum::<u64>();
    if u64::from(twips(cell_width, "w:tcW")?) != expected {
        return Err("cell width differs from its covered grid columns".into());
    }
    if weighted {
        attrs(text, super::PARAGRAPH_IDS)?;
        content(text, Children::Elements)?;
        super::weighted_table::verify_text_runs(text, true)?;
    } else {
        paragraph(
            text,
            if numbered {
                Profile::NumberedCellFontSizes
            } else {
                Profile::CellFontSizes
            },
        )?;
    }
    if matches!(merge, VerticalMerge::Continue) && content(text, Children::Empty).is_err() {
        return Err("w:vMerge continuation requires a physically empty plain paragraph".into());
    }
    Ok(GuardedCell {
        paragraph: text,
        columns: column..column + span,
        merge,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_positive_minimum_and_exact_row_heights_are_supported() {
        let input = include_bytes!(
            "../../../../rocx-layout/tests/fixtures/physical-minimum-table-row-height.docx"
        );
        let doc = ImportedDocument::open(input).unwrap();
        assert_eq!(
            fixed_grid_tables(&doc).unwrap()[0].row_minimum_twips,
            [0, 700]
        );
        assert_eq!(
            fixed_grid_tables(&doc).unwrap()[0].row_exact_twips,
            [None, None]
        );
        let root = doc.package.word(&doc.main).unwrap();
        let mut raw = root
            .child("w:body")
            .unwrap()
            .child("w:tbl")
            .unwrap()
            .clone();
        let height = raw
            .elements_mut()
            .filter(|n| n.name == "w:tr")
            .nth(1)
            .unwrap()
            .child_mut("w:trPr")
            .unwrap()
            .child_mut("w:trHeight")
            .unwrap();
        height.set("w:hRule", "exact");
        let geometry = table(&raw, 1).unwrap().geometry;
        assert_eq!(geometry.row_exact_twips, [None, Some(700)]);
        assert_eq!(geometry.row_minimum_twips, [0, 0]);
        for (rule, value, expected) in [
            (
                "auto",
                "700",
                "expected explicit atLeast or exact row height",
            ),
            ("exact", "0", "expected positive exact row height"),
            ("exact", "-1", "expected positive exact row height"),
            ("atLeast", "0", "expected positive minimum row height"),
        ] {
            let height = raw
                .elements_mut()
                .filter(|n| n.name == "w:tr")
                .nth(1)
                .unwrap()
                .child_mut("w:trPr")
                .unwrap()
                .child_mut("w:trHeight")
                .unwrap();
            height.set("w:hRule", rule);
            height.set("w:val", value);
            assert!(table(&raw, 1).unwrap_err().contains(expected));
        }
    }
    use crate::{opc::PackagePlan, xml::Content};

    const INPUT: &[u8] =
        include_bytes!("../../../../rocx-layout/tests/fixtures/physical-fixed-grid-table.docx");
    const INHERITED: &[u8] = include_bytes!(
        "../../../../rocx-layout/tests/fixtures/physical-table-margins-inherited.docx"
    );
    type Mutation = (fn(&mut Node), &'static str);

    #[test]
    fn default_cell_margins_require_one_complete_unconditional_source() {
        let mut doc = ImportedDocument::open(INHERITED).unwrap();
        assert!(fixed_grid_tables(&doc).is_err(), "direct-only discovery");
        let (path, styles) = doc.style_part().unwrap().unwrap();
        let expected = TableMarginsTwips {
            top: 0,
            left: 108,
            bottom: 0,
            right: 108,
        };
        let resolve = |doc: &ImportedDocument| {
            resolve_sectioned_table_flow(doc, 768).map(|flow| flow.tables[0].geometry.margins)
        };
        assert_eq!(resolve(&doc).unwrap(), expected);
        let style_index = styles
            .children
            .iter()
            .position(|child| {
                matches!(child, Content::Element(n) if n.get("w:styleId") == Some("TableNormal"))
            })
            .unwrap();
        let changed_style = |change: fn(&mut Node)| {
            let mut styles = styles.clone();
            let Content::Element(style) = &mut styles.children[style_index] else {
                unreachable!()
            };
            change(style);
            styles
        };
        let unsupported_source = "expected direct w:tblCellMar or four explicit cell margins";
        let mutations: &[Mutation] = &[
            (|style| style.set("w:default", "0"), unsupported_source),
            (
                |style| style.set("w:default", "invalid"),
                "invalid w:default on table style",
            ),
            (|style| style.set("w:styleId", "Other"), unsupported_source),
            (|style| style.remove("w:tblPr"), unsupported_source),
            (
                |style| default_style_margins(style).remove("w:left"),
                "expected four explicit cell margins",
            ),
            (
                |style| default_style_margins(style).push(Node::new("w:start")),
                "unsupported cell margin w:start",
            ),
            (
                |style| {
                    default_style_margins(style)
                        .child_mut("w:left")
                        .unwrap()
                        .set("w:type", "pct");
                },
                "expected w:left in explicit twips",
            ),
            (
                |style| style.push(Node::new("w:basedOn").attr("w:val", "Other")),
                "unsupported default table style property w:basedOn",
            ),
            (
                |style| style.push(Node::new("w:tblStylePr").attr("w:type", "firstCol")),
                "unsupported default table style property w:tblStylePr",
            ),
            (
                |style| style.push(Node::new("w:trPr").with(Node::new("w:cantSplit"))),
                "unsupported default table style property w:trPr",
            ),
            (
                |style| {
                    default_style_margins(style)
                        .child_mut("w:left")
                        .unwrap()
                        .set("w:w", 692);
                },
                "cell margins leave no text width",
            ),
        ];
        for &(change, diagnostic) in mutations {
            doc.package.put(&path, changed_style(change)).unwrap();
            let error = resolve(&doc).unwrap_err();
            assert_eq!(error.rule(), Some(Rule::UnsupportedProfile));
            assert!(error.to_string().contains(diagnostic), "{error}");
        }
        let mut duplicate = styles.clone();
        duplicate.push(
            Node::new("w:style")
                .attr("w:type", "table")
                .attr("w:default", "1")
                .attr("w:styleId", "Other"),
        );
        doc.package.put(&path, duplicate).unwrap();
        assert!(
            resolve(&doc)
                .unwrap_err()
                .to_string()
                .contains("duplicate default table styles")
        );

        let wider = changed_style(|style| {
            default_style_margins(style)
                .child_mut("w:left")
                .unwrap()
                .set("w:w", 109);
        });
        doc.package.put(&path, wider).unwrap();
        assert_eq!(
            resolve(&doc).unwrap(),
            TableMarginsTwips {
                left: 109,
                ..expected
            }
        );
    }

    fn default_style_margins(style: &mut Node) -> &mut Node {
        style
            .child_mut("w:tblPr")
            .unwrap()
            .child_mut("w:tblCellMar")
            .unwrap()
    }

    #[test]
    fn default_cell_margins_do_not_relax_direct_markup_guards() {
        let mut doc = ImportedDocument::open(INHERITED).unwrap();
        let main = doc.package.word(&doc.main).unwrap();
        let mutations: &[Mutation] = &[
            (
                |table| {
                    table
                        .child_mut("w:tblPr")
                        .unwrap()
                        .push(Node::new("w:tblCellMar"))
                },
                "expected four explicit cell margins",
            ),
            (
                |table| {
                    table
                        .child_mut("w:tblPr")
                        .unwrap()
                        .child_mut("w:tblW")
                        .unwrap()
                        .set("w:w", 1599)
                },
                "table width must match the sum",
            ),
            (
                |table| {
                    first_cell(table)
                        .child_mut("w:tcPr")
                        .unwrap()
                        .child_mut("w:tcW")
                        .unwrap()
                        .set("w:w", 799)
                },
                "cell width differs from its covered grid columns",
            ),
            (
                |table| {
                    table
                        .child_mut("w:tr")
                        .unwrap()
                        .child_mut("w:trPr")
                        .unwrap()
                        .child_mut("w:cantSplit")
                        .unwrap()
                        .set("w:val", "0")
                },
                "default table cell margins require unsplittable rows",
            ),
            (
                |table| {
                    first_cell(table)
                        .child_mut("w:p")
                        .unwrap()
                        .child_mut("w:r")
                        .unwrap()
                        .children
                        .insert(
                            0,
                            Content::Element(Node::new("w:rPr").with(Node::new("w:b"))),
                        )
                },
                "unsupported w:b",
            ),
        ];
        for &(change, diagnostic) in mutations {
            let mut root = main.clone();
            change(
                root.child_mut("w:body")
                    .unwrap()
                    .child_mut("w:tbl")
                    .unwrap(),
            );
            doc.package.put(&doc.main, root).unwrap();
            let error = resolve_sectioned_table_flow(&doc, 768).unwrap_err();
            assert_eq!(error.rule(), Some(Rule::UnsupportedProfile));
            assert!(error.to_string().contains(diagnostic), "{error}");
        }
    }

    fn first_cell(table: &mut Node) -> &mut Node {
        table.child_mut("w:tr").unwrap().child_mut("w:tc").unwrap()
    }

    #[test]
    fn table_look_rejects_unknown_conflicting_and_nonempty_forms() {
        let look = || Node::new("w:tblLook");
        for allowed in [
            look().attr("w:val", "04a0"),
            look().attr("w:firstColumn", "true"),
            look().attr("w:firstColumn", "off").attr("w:val", "0000"),
        ] {
            verify_table_look(&allowed).unwrap();
        }
        for (node, expected) in [
            (look().attr("w:val", "+020"), "invalid w:tblLook mask"),
            (look().attr("w:val", "002"), "invalid w:tblLook mask"),
            (look().attr("w:val", "8020"), "unsupported bits"),
            (
                look().attr("w:val", "0420").attr("w:firstColumn", "on"),
                "mask disagrees with w:firstColumn",
            ),
            (
                look().attr("w:firstColumn", "maybe"),
                "invalid w:tblLook attribute w:firstColumn",
            ),
            (
                look().attr("w:band", "1"),
                "unsupported w:tblLook attribute",
            ),
            (look().with(Node::new("w:rPr")), "unsupported content"),
        ] {
            assert!(verify_table_look(&node).unwrap_err().contains(expected));
        }
    }

    #[test]
    fn table_look_uses_only_the_effective_guarded_default() {
        let mut doc = ImportedDocument::open(include_bytes!(
            "../../../../rocx-layout/tests/fixtures/physical-table-look-conditional.docx"
        ))
        .unwrap();
        let (path, mut styles) = doc.style_part().unwrap().unwrap();
        assert!(resolve_sectioned_table_flow(&doc, 768).is_err());
        let style = styles
            .elements_mut()
            .find(|style| style.get("w:styleId") == Some("TableNormal"))
            .unwrap();
        style.set("w:default", "0");
        doc.package.put(&path, styles).unwrap();
        // The same conditional formatting is harmless once the style is unused.
        assert!(resolve_sectioned_table_flow(&doc, 768).is_ok());

        let mut main = doc.package.word(&doc.main).unwrap();
        let props = main
            .child_mut("w:body")
            .unwrap()
            .child_mut("w:tbl")
            .unwrap()
            .child_mut("w:tblPr")
            .unwrap();
        let named_style = Node::new("w:tblStyle").attr("w:val", "TableNormal");
        props.children.insert(0, Content::Element(named_style));
        doc.package.put(&doc.main, main).unwrap();
        let error = resolve_sectioned_table_flow(&doc, 768).unwrap_err();
        assert!(
            error.to_string().contains("unsupported w:tblStyle"),
            "{error}"
        );
    }

    #[test]
    fn first_row_look_does_not_create_a_repeating_header() {
        let doc = ImportedDocument::open(INPUT).unwrap();
        let mut main = doc.package.word(&doc.main).unwrap();
        let raw = main
            .child_mut("w:body")
            .unwrap()
            .child_mut("w:tbl")
            .unwrap();
        let look = Node::new("w:tblLook").attr("w:firstRow", "1");
        raw.child_mut("w:tblPr").unwrap().push(look.clone());
        assert_eq!(table(raw, 1).unwrap().geometry.header_rows, 0);
        raw.child_mut("w:tblPr").unwrap().push(look);
        assert!(
            table(raw, 1)
                .unwrap_err()
                .contains("unsupported or misplaced table property w:tblLook")
        );
    }

    #[test]
    fn table_alignment_requires_one_direct_physical_value_and_ordinary_rows() {
        let aligned = |input, properties: Vec<Node>| {
            let doc = ImportedDocument::open(input).unwrap();
            let root = doc.package.word(&doc.main).unwrap();
            let mut raw = root
                .child("w:body")
                .unwrap()
                .child("w:tbl")
                .unwrap()
                .clone();
            raw.child_mut("w:tblPr")
                .unwrap()
                .children
                .splice(1..1, properties.into_iter().map(Content::Element));
            raw
        };
        let alignment = |value| Node::new("w:jc").attr("w:val", value);
        for (value, expected) in [
            ("left", TableAlignment::Left),
            ("center", TableAlignment::Center),
            ("right", TableAlignment::Right),
        ] {
            let raw = aligned(INPUT, vec![alignment(value)]);
            assert_eq!(table(&raw, 1).unwrap().geometry.alignment, Some(expected));
        }
        for props in [
            vec![Node::new("w:jc")],
            vec![alignment("start")],
            vec![alignment("end")],
            vec![alignment("center"), alignment("right")],
            vec![alignment("center").with(Node::new("w:r"))],
            vec![alignment("center").attr("w:extra", "1")],
            vec![
                alignment("center"),
                Node::new("w:tblInd").attr("w:w", 0).attr("w:type", "dxa"),
            ],
            vec![Node::new("w:bidiVisual"), alignment("right")],
            vec![Node::new("w:tblpPr"), alignment("right")],
        ] {
            assert!(table(&aligned(INPUT, props), 1).is_err());
        }
        for input in [
            include_bytes!(
                "../../../../rocx-layout/tests/fixtures/physical-horizontal-table-span.docx"
            )
            .as_slice(),
            include_bytes!(
                "../../../../rocx-layout/tests/fixtures/physical-vertical-table-merge.docx"
            )
            .as_slice(),
            include_bytes!(
                "../../../../rocx-layout/tests/fixtures/physical-repeated-table-headers.docx"
            )
            .as_slice(),
            include_bytes!(
                "../../../../rocx-layout/tests/fixtures/physical-table-row-fragments.docx"
            )
            .as_slice(),
            include_bytes!(
                "../../../../rocx-layout/tests/fixtures/physical-exact-table-row-height.docx"
            )
            .as_slice(),
            include_bytes!(
                "../../../../rocx-layout/tests/fixtures/physical-minimum-table-row-height.docx"
            )
            .as_slice(),
        ] {
            let raw = aligned(input, vec![alignment("right")]);
            assert!(
                table(&raw, 1)
                    .unwrap_err()
                    .contains("explicit table alignment requires")
            );
        }
    }

    #[test]
    fn fixed_grid_uses_original_body_index_and_keeps_existing_openings_strict() {
        let doc = ImportedDocument::open(INPUT).unwrap();
        assert_eq!(
            fixed_grid_tables(&doc).unwrap(),
            [FixedGridTable {
                body_index: 1,
                columns_twips: vec![800, 800],
                alignment: None,
                margins: TableMarginsTwips {
                    top: 40,
                    right: 40,
                    bottom: 40,
                    left: 40
                },
                row_count: 2,
                header_rows: 0,
                row_minimum_twips: vec![0, 0],
                row_exact_twips: vec![None, None],
                row_split: vec![TableRowSplit::Keep; 2],
            }]
        );
        use super::super::{
            resolve_font_sizes, resolve_sectioned_font_sizes, verify_direct_flow, verify_plain_flow,
        };
        for error in [
            verify_plain_flow(&doc).unwrap_err(),
            verify_direct_flow(&doc).unwrap_err(),
            resolve_font_sizes(&doc, 768).unwrap_err(),
            resolve_sectioned_font_sizes(&doc, 768).unwrap_err(),
        ] {
            assert!(error.to_string().contains("unsupported w:tbl"), "{error}");
        }
        assert!(resolve_sectioned_table_flow(&doc, 768).is_ok());
    }

    #[test]
    fn cell_sizes_resolve_paragraph_styles_and_direct_runs() {
        let mut doc = ImportedDocument::open(INPUT).unwrap();
        let (styles_path, mut styles) = doc.style_part().unwrap().unwrap();
        styles.push(
            Node::new("w:style")
                .attr("w:type", "paragraph")
                .attr("w:styleId", "CellText")
                .with(Node::new("w:basedOn").attr("w:val", "Normal"))
                .with(Node::new("w:rPr").with(Node::new("w:sz").attr("w:val", 20))),
        );
        doc.package.put(&styles_path, styles).unwrap();
        let mut main = doc.package.word(&doc.main).unwrap();
        let cell = main
            .child_mut("w:body")
            .unwrap()
            .child_mut("w:tbl")
            .unwrap()
            .child_mut("w:tr")
            .unwrap()
            .child_mut("w:tc")
            .unwrap()
            .child_mut("w:p")
            .unwrap();
        cell.children.insert(
            0,
            Content::Element(
                Node::new("w:pPr").with(Node::new("w:pStyle").attr("w:val", "CellText")),
            ),
        );
        cell.push(
            Node::new("w:r")
                .with(Node::new("w:rPr").with(Node::new("w:sz").attr("w:val", 30)))
                .with(Node::new("w:t").text("Sized")),
        );
        doc.package.put(&doc.main, main).unwrap();
        let bytes = PackagePlan::new(doc.package).unwrap().to_bytes().unwrap();
        let projected =
            resolve_sectioned_table_flow(&ImportedDocument::open(&bytes).unwrap(), 640).unwrap();
        assert_eq!(projected.paragraphs.len(), 2);
        assert_eq!(projected.paragraphs[1].default_size, 768);
        assert_eq!(
            projected.tables[0].rows[0][0],
            ResolvedParagraphSizes {
                default_size: 640,
                run_sizes: vec![640, 960],
                language: None,
            },
        );
        assert_eq!(projected.tables[0].rows[0][1].run_sizes, [768]);
    }

    #[test]
    fn rejects_active_inherited_table_formatting_but_not_unused_styles() {
        for (property, expected) in [
            (
                Node::new("w:tblStylePr").attr("w:type", "wholeTable"),
                "w:tblStylePr",
            ),
            (Node::new("w:basedOn").attr("w:val", "Other"), "w:basedOn"),
            (
                Node::new("w:rPr").with(Node::new("w:sz").attr("w:val", 24)),
                "w:rPr",
            ),
            (
                Node::new("w:tblPr")
                    .with(Node::new("w:tblInd").attr("w:w", 20).attr("w:type", "dxa")),
                "w:tblInd",
            ),
            (
                Node::new("w:tblPr").with(Node::new("w:jc").attr("w:val", "right")),
                "w:jc",
            ),
        ] {
            let mut doc = ImportedDocument::open(INPUT).unwrap();
            let (path, mut styles) = doc.style_part().unwrap().unwrap();
            styles.push(
                Node::new("w:style")
                    .attr("w:type", "table")
                    .attr("w:styleId", "Unused")
                    .attr("w:default", "0")
                    .with(property.clone()),
            );
            doc.package.put(&path, styles.clone()).unwrap();
            assert!(resolve_sectioned_table_flow(&doc, 768).is_ok());
            styles
                .elements_mut()
                .find(|style| style.get("w:styleId") == Some("TableNormal"))
                .unwrap()
                .replace(property);
            doc.package.put(&path, styles).unwrap();
            let error = resolve_sectioned_table_flow(&doc, 768).unwrap_err();
            assert_eq!(error.rule(), Some(Rule::UnsupportedProfile));
            assert!(error.to_string().contains(expected), "{error}");
        }
    }

    #[test]
    fn fixed_grid_refuses_autofit_and_wrong_spanned_width() {
        let doc = ImportedDocument::open(INPUT).unwrap();
        let table_node = doc
            .package
            .word(&doc.main)
            .unwrap()
            .child("w:body")
            .unwrap()
            .child("w:tbl")
            .unwrap()
            .clone();

        let mut autofit = table_node.clone();
        autofit
            .child_mut("w:tblPr")
            .unwrap()
            .child_mut("w:tblLayout")
            .unwrap()
            .set("w:type", "autofit");
        assert!(
            table(&autofit, 1)
                .unwrap_err()
                .contains("fixed table layout")
        );

        let mut merged = table_node;
        merged
            .child_mut("w:tr")
            .unwrap()
            .child_mut("w:tc")
            .unwrap()
            .child_mut("w:tcPr")
            .unwrap()
            .push(Node::new("w:gridSpan").attr("w:val", 2));
        assert!(
            table(&merged, 1)
                .unwrap_err()
                .contains("covered grid columns")
        );
    }

    fn table_with_rows(rows: impl IntoIterator<Item = Node>) -> Node {
        let doc = ImportedDocument::open(INPUT).unwrap();
        let main = doc.package.word(&doc.main).unwrap();
        let mut table = main
            .child("w:body")
            .unwrap()
            .child("w:tbl")
            .unwrap()
            .clone();
        table.remove("w:tr");
        for row in rows {
            table.push(row);
        }
        table
    }

    fn row(header: bool, cells: impl IntoIterator<Item = Node>) -> Node {
        let mut props = Node::new("w:trPr").with(Node::new("w:cantSplit"));
        if header {
            props.push(Node::new("w:tblHeader"));
        }
        let mut row = Node::new("w:tr").with(props);
        for cell in cells {
            row.push(cell);
        }
        row
    }

    fn cell(span: usize, merge: Option<Node>) -> Node {
        let mut props = Node::new("w:tcPr").with(
            Node::new("w:tcW")
                .attr("w:w", 800 * span)
                .attr("w:type", "dxa"),
        );
        if span != 1 {
            props.push(Node::new("w:gridSpan").attr("w:val", span));
        }
        if let Some(merge) = merge {
            props.push(merge);
        }
        Node::new("w:tc").with(props).with(Node::new("w:p"))
    }

    fn restart(span: usize) -> Node {
        cell(span, Some(Node::new("w:vMerge").attr("w:val", "restart")))
    }

    fn continuation(span: usize) -> Node {
        cell(span, Some(Node::new("w:vMerge")))
    }

    fn row_with_properties(properties: impl IntoIterator<Item = Node>) -> Node {
        let mut row = row(false, [cell(2, None)]);
        let props = row.child_mut("w:trPr").unwrap();
        props.remove("w:cantSplit");
        for prop in properties {
            props.push(prop);
        }
        row
    }

    #[test]
    fn exact_height_rejects_incompatible_rows_even_elsewhere_in_the_same_table() {
        let exact = row_with_properties([
            Node::new("w:cantSplit"),
            Node::new("w:trHeight")
                .attr("w:hRule", "exact")
                .attr("w:val", 700),
        ]);
        let splittable = row_with_properties([Node::new("w:cantSplit").attr("w:val", "0")]);
        let header = row(true, [cell(2, None)]);
        for combination in [
            vec![splittable, exact.clone()],
            vec![header, exact.clone()],
            vec![
                row(false, [restart(2)]),
                row(false, [continuation(2)]),
                exact,
            ],
        ] {
            assert!(
                table(&table_with_rows(combination), 1)
                    .unwrap_err()
                    .contains("exact table row heights cannot be combined")
            );
        }
    }

    #[test]
    fn explicit_false_rows_mix_with_atomic_rows_in_source_order() {
        let values = [
            None,
            Some("off"),
            Some("1"),
            Some("0"),
            Some("true"),
            Some("false"),
            Some("on"),
        ];
        let candidate = table_with_rows(values.map(|value| {
            let mut flag = Node::new("w:cantSplit");
            if let Some(value) = value {
                flag.set("w:val", value);
            }
            row_with_properties([flag, Node::new("w:tblHeader").attr("w:val", "0")])
        }));
        let checked = table(&candidate, 1).unwrap();
        use TableRowSplit::{Explicit, Keep};
        assert_eq!(
            checked.geometry.row_split,
            [Keep, Explicit, Keep, Explicit, Keep, Explicit, Keep]
        );
        assert_eq!(checked.geometry.header_rows, 0);
        assert!(checked.row_spans.iter().all(|spans| spans == &[1]));
    }

    #[test]
    fn rejects_missing_malformed_and_unknown_raw_row_properties() {
        let flag = || Node::new("w:cantSplit").attr("w:val", "false");
        for (properties, expected) in [
            (vec![], "expected direct w:cantSplit"),
            (
                vec![Node::new("w:tblHeader"), flag()],
                "expected direct w:cantSplit",
            ),
            (
                vec![flag().attr("w:val", "False")],
                "invalid w:cantSplit value",
            ),
            (
                vec![flag().attr("w:foo", "bar")],
                "unsupported w:cantSplit attribute",
            ),
            (
                vec![flag().with(Node::new("w:tblHeader"))],
                "unsupported content in w:cantSplit",
            ),
            (vec![flag(), flag()], "duplicate w:cantSplit"),
            (
                vec![flag(), Node::new("w:hidden")],
                "unsupported row property w:hidden",
            ),
        ] {
            let candidate = table_with_rows([row_with_properties(properties)]);
            let error = table(&candidate, 1).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn rejects_splittable_rows_with_incompatible_properties_on_other_rows() {
        for omitted in [false, true] {
            let split = || {
                if omitted {
                    Node::new("w:tr").with(cell(2, None))
                } else {
                    row_with_properties([Node::new("w:cantSplit").attr("w:val", "0")])
                }
            };
            let height = |rule| {
                row_with_properties([
                    Node::new("w:cantSplit"),
                    Node::new("w:trHeight")
                        .attr("w:hRule", rule)
                        .attr("w:val", 700),
                ])
            };
            for (rows, expected) in [
                (
                    vec![row(true, [cell(2, None)]), split()],
                    "repeated headers",
                ),
                (
                    vec![
                        split(),
                        row(false, [restart(2)]),
                        row(false, [continuation(2)]),
                    ],
                    "vertical merges",
                ),
                (vec![height("atLeast"), split()], "minimum row heights"),
                (
                    vec![height("exact"), split()],
                    "exact table row heights cannot be combined with splittable rows",
                ),
            ] {
                let error = discover_table(&table_with_rows(rows), 1, !omitted).unwrap_err();
                assert!(error.contains(expected), "{error}");
            }
        }
    }

    #[test]
    fn matches_the_whole_grid_span_on_each_consecutive_header_row() {
        let explicit = cell(2, Some(Node::new("w:vMerge").attr("w:val", "continue")));
        let table_node = table_with_rows([
            row(true, [restart(2)]),
            row(true, [continuation(2)]),
            row(true, [explicit]),
            row(false, [cell(1, None), cell(1, None)]),
        ]);
        let checked = table(&table_node, 1).unwrap();
        assert_eq!(checked.geometry.row_count, 4);
        assert_eq!(checked.geometry.header_rows, 3);
        assert_eq!(checked.row_spans, [vec![3], vec![0], vec![0], vec![1, 1]]);
    }

    #[test]
    fn rejects_dangling_gapped_misaligned_and_cross_boundary_vertical_merges() {
        let ordinary = || row(false, [cell(1, None), cell(1, None)]);
        let left_restart = || row(false, [restart(1), cell(1, None)]);
        let left_continuation = || row(false, [continuation(1), cell(1, None)]);
        let no_interval = "w:vMerge continuation has no matching previous-row grid interval";
        for (rows, expected) in [
            (vec![left_continuation()], no_interval),
            (
                vec![left_restart(), ordinary(), left_continuation()],
                no_interval,
            ),
            (
                vec![left_restart(), row(false, [cell(1, None), continuation(1)])],
                no_interval,
            ),
            (
                vec![row(false, [restart(2)]), left_continuation()],
                no_interval,
            ),
            (
                vec![row(true, [restart(1), cell(1, None)]), left_continuation()],
                "w:vMerge may not cross the header/data boundary",
            ),
            (
                vec![left_restart(), ordinary()],
                "w:vMerge restart has no continuation",
            ),
        ] {
            let error = table(&table_with_rows(rows), 1).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn rejects_nonempty_continuations_and_unsupported_merge_properties() {
        for child in [
            Node::new("w:r").with(Node::new("w:t").text("Hidden")),
            Node::new("w:r"),
            Node::new("w:pPr"),
        ] {
            let mut lower = continuation(1);
            lower.child_mut("w:p").unwrap().push(child);
            let candidate = table_with_rows([
                row(false, [restart(1), cell(1, None)]),
                row(false, [lower, cell(1, None)]),
            ]);
            let error = table(&candidate, 1).unwrap_err();
            assert!(
                error.contains("table row 1: cell 0: w:vMerge continuation requires a physically empty plain paragraph"),
                "{error}"
            );
        }
        for (merge, expected) in [
            (
                Node::new("w:hMerge"),
                "unsupported or misplaced cell property w:hMerge",
            ),
            (
                Node::new("w:vMerge").attr("w:val", "invalid"),
                "invalid w:vMerge value",
            ),
        ] {
            let candidate = table_with_rows([row(false, [cell(1, Some(merge)), cell(1, None)])]);
            let error = table(&candidate, 1).unwrap_err();
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn rejects_cell_numbering_and_nested_tables() {
        let doc = ImportedDocument::open(INPUT).unwrap();
        let main = doc.package.word(&doc.main).unwrap();
        let table = main.child("w:body").unwrap().child("w:tbl").unwrap();
        for (block, expected) in [
            (Node::new("w:tbl"), "expected w:tcPr followed by w:p"),
            (
                Node::new("w:p").with(Node::new("w:pPr").with(Node::new("w:numPr"))),
                "unsupported cell paragraph property w:numPr",
            ),
        ] {
            let mut candidate = table.clone();
            let cell = candidate
                .child_mut("w:tr")
                .unwrap()
                .child_mut("w:tc")
                .unwrap();
            cell.remove("w:p");
            cell.push(block);
            let error = super::table(&candidate, 1).unwrap_err();
            assert!(
                error.contains(&format!("table row 0: cell 0: {expected}")),
                "{error}"
            );
        }
    }
}
