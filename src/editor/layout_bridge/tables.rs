//! Narrow fixed-grid table discovery for the workspace layout engine.
use super::{Children, ImportedDocument, Node, Profile, attrs, content, missing_body, paragraph};
use crate::{
    Diagnostic, Result, Rule, editor::resource_fields::unsigned_decimal, ooxml::WordParts,
};

/// Explicit table-wide cell insets in source twips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableMarginsTwips {
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
    pub left: u32,
}

/// The geometry of a guarded table, keyed to the original body slot.
#[derive(Debug, PartialEq, Eq)]
pub struct FixedGridTable {
    pub body_index: usize,
    pub columns_twips: Vec<u32>,
    pub margins: TableMarginsTwips,
    pub row_count: usize,
}

/// Discover guarded tables in the relationship-selected main story.
///
/// This does not enable tables in existing layout profiles, resolve cell
/// sizes, or inspect wrapping and positioning. The consumer must also
/// validate sections, surrounding body markup and cell text/style resolution.
pub fn fixed_grid_tables(doc: &ImportedDocument) -> Result<Vec<FixedGridTable>> {
    let root = doc.package.word(&doc.main)?;
    let body = root.child("w:body").ok_or_else(missing_body)?;
    body.elements()
        .filter(|block| block.name != "w:sectPr")
        .enumerate()
        .filter(|(_, block)| block.name == "w:tbl")
        .map(|(index, block)| {
            table(block, index).map_err(|error| {
                Diagnostic::new(Rule::UnsupportedProfile, error)
                    .at(format!("body block {index}"))
                    .into()
            })
        })
        .collect()
}

type Check<T> = std::result::Result<T, String>;

fn exact_elements<const N: usize>(node: &Node) -> Option<[&Node; N]> {
    let mut children = node.elements();
    let mut result = [node; N];
    for child in &mut result {
        *child = children.next()?;
    }
    children.next().is_none().then_some(result)
}

fn table(node: &Node, body_index: usize) -> Check<FixedGridTable> {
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
    let Some([width, layout, margins]) = exact_elements(props) else {
        return Err("expected only table width, fixed layout, and explicit cell margins".into());
    };
    let width = twips(width, "w:tblW")?;
    attrs(layout, &["w:type"])?;
    content(layout, Children::Empty)?;
    if layout.name != "w:tblLayout" || layout.get("w:type") != Some("fixed") {
        return Err("expected fixed table layout".into());
    }
    let margins = cell_margins(margins)?;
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
        if u64::from(size) <= u64::from(margins.left) + u64::from(margins.right) {
            return Err("cell margins leave no text width".into());
        }
        columns_twips.push(size);
    }
    if columns_twips.is_empty()
        || columns_twips.iter().map(|&n| u64::from(n)).sum::<u64>() != u64::from(width)
    {
        return Err("table width must match the sum of its explicit grid widths".into());
    }
    let mut row_count = 0;
    for row in parts {
        row_count += 1;
        if row_count > 256 {
            return Err("too many rows in fixed-grid table".into());
        }
        table_row(row, &columns_twips)
            .map_err(|error| format!("table row {}: {error}", row_count - 1))?;
    }
    if row_count == 0 {
        return Err("expected at least one fixed-grid table row".into());
    }
    Ok(FixedGridTable {
        body_index,
        columns_twips,
        margins,
        row_count,
    })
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

fn table_row(node: &Node, widths: &[u32]) -> Check<()> {
    if node.name != "w:tr" {
        return Err("expected only direct table rows".into());
    }
    attrs(node, &[])?;
    content(node, Children::Elements)?;
    let mut elements = node.elements();
    let props = elements
        .next()
        .filter(|p| p.name == "w:trPr")
        .ok_or("expected explicit row properties")?;
    attrs(props, &[])?;
    content(props, Children::Elements)?;
    let Some([keep]) = exact_elements(props) else {
        return Err("expected only w:cantSplit in w:trPr".into());
    };
    attrs(keep, &["w:val"])?;
    content(keep, Children::Empty)?;
    if keep.name != "w:cantSplit" || !matches!(keep.get("w:val"), None | Some("true" | "1" | "on"))
    {
        return Err("expected active w:cantSplit".into());
    }
    for (index, &width) in widths.iter().enumerate() {
        let cell = elements
            .next()
            .filter(|cell| cell.name == "w:tc")
            .ok_or_else(|| format!("missing cell {index}"))?;
        table_cell(cell, width).map_err(|error| format!("cell {index}: {error}"))?;
    }
    if elements.next().is_some() {
        return Err("row has more cells than grid columns".into());
    }
    Ok(())
}

fn table_cell(node: &Node, width: u32) -> Check<()> {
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
    let Some([cell_width]) = exact_elements(props) else {
        return Err("expected only w:tcW in w:tcPr".into());
    };
    if twips(cell_width, "w:tcW")? != width {
        return Err("cell width differs from its grid column".into());
    }
    paragraph(text, Profile::StoryFontSizes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const INPUT: &[u8] =
        include_bytes!("../../../crates/rocx-layout/tests/fixtures/physical-fixed-grid-table.docx");

    #[test]
    fn fixed_grid_uses_original_body_index_and_keeps_existing_openings_strict() {
        let doc = ImportedDocument::open(INPUT).unwrap();
        assert_eq!(
            fixed_grid_tables(&doc).unwrap(),
            [FixedGridTable {
                body_index: 1,
                columns_twips: vec![800, 800],
                margins: TableMarginsTwips {
                    top: 40,
                    right: 40,
                    bottom: 40,
                    left: 40
                },
                row_count: 2,
            }]
        );
        assert!(super::super::resolve_sectioned_font_sizes(&doc, 768).is_err());
    }

    #[test]
    fn fixed_grid_refuses_autofit_splittable_rows_and_merged_cells() {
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

        let mut splittable = table_node.clone();
        splittable
            .child_mut("w:tr")
            .unwrap()
            .child_mut("w:trPr")
            .unwrap()
            .child_mut("w:cantSplit")
            .unwrap()
            .set("w:val", "0");
        assert!(
            table(&splittable, 1)
                .unwrap_err()
                .contains("active w:cantSplit")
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
        assert!(table(&merged, 1).unwrap_err().contains("only w:tcW"));
    }
}
