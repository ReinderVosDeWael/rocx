//! Guarded mixed-weight text in read-only, fixed-grid table cells.

use std::ops::Range;

use super::{
    Children, FixedGridTable, ImportedDocument, LatinLanguage, Node, Profile,
    ResolvedParagraphSpacing, SizeResolver, TableRowSplit, attrs, content, exact, leaf,
    locked_weight_control, sectioned, size_resolver, tables, verify_document_markup,
};
use crate::{
    Diagnostic, Result, Rule, RunFormat, TableLayout,
    editor::{
        BodyBlock, ImportedCellBlock, ImportedInline, ImportedInlineNode, ImportedRowChild,
        ImportedTableChild,
    },
    ooxml::WordParts,
};

const SIZE: i32 = 12 * 64;
const FAMILY: &str = super::LOCKED_CONTROL_FAMILY;

#[derive(Debug)]
pub struct ResolvedWeightedCell {
    pub text: String,
    pub bold_ranges: Vec<Range<u32>>,
    pub spacing: ResolvedParagraphSpacing,
    pub language: Option<LatinLanguage>,
}

#[derive(Debug)]
pub struct ResolvedWeightedTableFlow {
    /// Includes one empty placeholder at the original table body slot.
    pub text: Vec<String>,
    /// Direct centered body paragraphs; table slots are always false.
    pub centered: Vec<bool>,
    pub spacing: Vec<ResolvedParagraphSpacing>,
    pub languages: Vec<Option<LatinLanguage>>,
    pub table: FixedGridTable,
    pub cells: Vec<Vec<ResolvedWeightedCell>>,
    pub even_page_stories: bool,
}

pub(super) fn verify_text_runs(paragraph: &Node, cell: bool) -> super::Check {
    if !cell {
        centered_body(paragraph)?;
    }
    for (index, child) in paragraph
        .elements()
        .skip(usize::from(!cell && paragraph.child("w:pPr").is_some()))
        .enumerate()
    {
        if child.name != "w:r" {
            return Err(format!("unsupported {} in weighted table text", child.name));
        }
        locked_weight_control::literal_run(child, cell.then_some("cell weight"))
            .map_err(|e| format!("run {index}: {e}"))?;
    }
    Ok(())
}

fn centered_body(paragraph: &Node) -> std::result::Result<bool, String> {
    let Some(props) = paragraph.child("w:pPr") else {
        return Ok(false);
    };
    if paragraph
        .elements()
        .next()
        .is_none_or(|node| node.name != "w:pPr")
    {
        return Err("weighted body alignment must precede its text".into());
    }
    attrs(props, &[])?;
    content(props, Children::Elements)?;
    let [alignment] = exact(props)?;
    if alignment.name == "w:sectPr" {
        super::section(alignment, Profile::WeightedTable)?;
        return Ok(false);
    }
    leaf(alignment, "w:jc", &["w:val"])?;
    if alignment.get("w:val") != Some("center") {
        return Err("weighted body paragraphs support only direct center alignment".into());
    }
    Ok(true)
}

pub fn resolve_weighted_table_flow(doc: &ImportedDocument) -> Result<ResolvedWeightedTableFlow> {
    let root = doc.package.word(&doc.main)?;
    let mut tables = Vec::new();
    let profile = Profile::WeightedTable;
    let body = verify_document_markup(&root, profile, Some(&mut tables), None)?;
    if body.child("w:sectPr").is_none() {
        return Err(
            unsupported("section 0", "expected explicit terminal section properties").into(),
        );
    }
    let [table]: [_; 1] = tables.try_into().map_err(|_| {
        unsupported(
            "body",
            "expected one fixed-grid table in weighted cell profile",
        )
    })?;
    let even_page_stories = sectioned::verify_settings(doc, profile, true, false, false)?;
    super::stories::verify_references(doc, body)?;
    let styles = doc.style_part()?;
    let styles = styles.as_ref().map(|(_, root)| root);
    let mut sizes = size_resolver(doc, styles, SIZE, profile)?;
    sizes.verify_default_character_style(styles)?;
    let theme = super::theme::MinorLatin::new(doc, &doc.main);
    sizes.require_pinned_document_face(FAMILY, &theme, "weighted table")?;
    let default_margins = if let Some(style) = sizes.default_table_style()? {
        // Reuse the sectioned table authority for an inert TableNormal only.
        tables::verify_inert_table_style(style)
            .map_err(|e| unsupported("styles", e))?
            .filter(|_| style.get("w:styleId") == Some("TableNormal"))
    } else {
        None
    };
    let (table, paragraphs) = table
        .with_resolved_margins(default_margins)
        .map_err(|e| unsupported("table", e))?;

    let mut text = Vec::new();
    let mut centered = Vec::new();
    let mut spacing = Vec::new();
    let mut languages = Vec::new();
    let mut cells = Vec::new();
    for (index, block) in body
        .elements()
        .filter(|node| node.name != "w:sectPr")
        .enumerate()
    {
        let location = format!("body block {index}");
        let mismatch = || unsupported(&location, "raw and typed weighted table flow differ");
        match doc.body().get(index) {
            Some(BodyBlock::Paragraph(typed))
                if block.name == "w:p" && typed.mark_revision.is_none() =>
            {
                let center = centered_body(block).map_err(|e| unsupported(&location, e))?;
                if typed.alignment_xml.as_deref() != center.then_some("center") {
                    return Err(mismatch().into());
                }
                centered.push(center);
                let paragraph = resolve_text(
                    &mut sizes,
                    block,
                    &typed.inline_structure,
                    false,
                    &location,
                    &theme,
                )?;
                text.push(paragraph.text);
                spacing.push(paragraph.spacing);
                languages.push(paragraph.language);
            }
            Some(BodyBlock::Table(typed))
                if block.name == "w:tbl"
                    && index == table.body_index
                    && typed.layout == Some(TableLayout::Fixed)
                    && typed.grid_widths.iter().copied().eq(table
                        .columns_twips
                        .iter()
                        .copied()
                        .map(Some))
                    && typed.children.len() == paragraphs.len() =>
            {
                text.push(String::new());
                centered.push(false);
                spacing.push(ResolvedParagraphSpacing::default());
                languages.push(None);
                for (r, (raw_cells, typed_row)) in
                    paragraphs.iter().zip(&typed.children).enumerate()
                {
                    let ImportedTableChild::Row(typed_row) = typed_row else {
                        return Err(mismatch().into());
                    };
                    if raw_cells.len() != typed_row.children.len() {
                        return Err(mismatch().into());
                    }
                    let mut row = Vec::with_capacity(raw_cells.len());
                    for (c, (raw, typed_cell)) in
                        raw_cells.iter().zip(&typed_row.children).enumerate()
                    {
                        let ImportedRowChild::Cell(typed_cell) = typed_cell else {
                            return Err(mismatch().into());
                        };
                        if typed_cell.grid_span.is_some()
                            || typed_cell.vertical_merge.is_some()
                            || !matches!(
                                typed_cell.blocks.as_slice(),
                                [ImportedCellBlock::Paragraph(_)]
                            )
                        {
                            return Err(mismatch().into());
                        }
                        let resolved = resolve_text(
                            &mut sizes,
                            raw,
                            typed_cell.inline_structure(0).ok_or_else(mismatch)?,
                            true,
                            &format!("{location} table row {r} cell {c}"),
                            &theme,
                        )?;
                        if resolved.spacing != ResolvedParagraphSpacing::default()
                            && table.row_split[r] != TableRowSplit::Keep
                        {
                            return Err(unsupported(
                                &format!("{location} table row {r} cell {c}"),
                                "weighted inherited spacing requires explicit w:cantSplit",
                            )
                            .into());
                        }
                        row.push(resolved);
                    }
                    cells.push(row);
                }
            }
            _ => return Err(mismatch().into()),
        }
    }
    if cells.len() != table.row_count || text.len() != doc.body().len() {
        return Err(unsupported("body", "raw and typed weighted table flow differ").into());
    }
    Ok(ResolvedWeightedTableFlow {
        text,
        centered,
        spacing,
        languages,
        table,
        cells,
        even_page_stories,
    })
}

fn resolve_text<'a>(
    sizes: &mut SizeResolver<'a>,
    raw: &'a Node,
    typed: &[ImportedInlineNode],
    cell: bool,
    location: &str,
    theme: &super::theme::MinorLatin<'_>,
) -> Result<ResolvedWeightedCell> {
    let (effective, face, spacing) = sizes.guarded_inherited_paragraph(raw, location)?;
    if face.minor_theme_latin {
        face.require_pinned_theme_face(FAMILY, theme, "weighted table")
            .map_err(|message| unsupported(location, message))?;
    }
    if effective.default_size != SIZE || (!face.minor_theme_latin && face.latin != Some(FAMILY)) {
        return Err(unsupported(location, "expected 12 pt DejaVu Sans").into());
    }
    let mut text = String::new();
    let mut bold_ranges: Vec<Range<u32>> = Vec::new();
    let runs = raw
        .elements()
        .skip(usize::from(!cell && raw.child("w:pPr").is_some()));
    if raw.elements().count() != typed.len() + usize::from(!cell && raw.child("w:pPr").is_some()) {
        return Err(unsupported(location, "raw and typed runs differ").into());
    }
    for (index, (node, typed)) in runs.zip(typed).enumerate() {
        let at = |e| unsupported(&format!("{location} run {index}"), e);
        let (stored, bold) =
            locked_weight_control::literal_run(node, cell.then_some("cell weight")).map_err(at)?;
        if !matches!(typed, ImportedInlineNode::Run(run)
            if run.format == (RunFormat { bold, ..RunFormat::default() })
                && !run.has_opaque_formatting && run.hidden.is_none() && run.property_revision.is_none()
                && matches!(&run.items[..], [ImportedInline::Text(s)] if s == &stored))
        {
            return Err(at("raw and typed runs differ".into()).into());
        }
        let start = u32::try_from(text.len()).map_err(|_| at("too many scalars".into()))?;
        text.push_str(&stored);
        if bold == Some(true) {
            let end = u32::try_from(text.len()).map_err(|_| at("too many scalars".into()))?;
            if let Some(last) = bold_ranges.last_mut().filter(|r| r.end == start) {
                last.end = end;
            } else {
                bold_ranges.push(start..end);
            }
        }
    }
    Ok(ResolvedWeightedCell {
        text,
        bold_ranges,
        spacing,
        language: effective.language,
    })
}

fn unsupported(location: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(Rule::UnsupportedProfile, message).at(location)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::layout_bridge::tests::hyphenation_document;

    const STYLES: &str = "<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii='DejaVu Sans' w:hAnsi='DejaVu Sans'/>\
         </w:rPr></w:rPrDefault></w:docDefaults>";
    const CELL: &str = "<w:r><w:rPr><w:b/></w:rPr><w:t>A</w:t></w:r>\
         <w:r><w:rPr><w:b w:val='true'/></w:rPr><w:t>B</w:t></w:r>\
         <w:r><w:rPr><w:b w:val='false'/></w:rPr><w:t>C</w:t></w:r>";

    fn body() -> String {
        format!(
            "<w:body><w:p><w:r><w:t>Before</w:t></w:r></w:p><w:tbl><w:tblPr>\
               <w:tblW w:w='600' w:type='dxa'/><w:tblLayout w:type='fixed'/><w:tblCellMar>\
               <w:top w:w='0' w:type='dxa'/><w:left w:w='0' w:type='dxa'/>\
               <w:bottom w:w='0' w:type='dxa'/><w:right w:w='0' w:type='dxa'/>\
               </w:tblCellMar></w:tblPr><w:tblGrid><w:gridCol w:w='600'/></w:tblGrid>\
               <w:tr><w:trPr><w:cantSplit/></w:trPr><w:tc><w:tcPr>\
               <w:tcW w:w='600' w:type='dxa'/></w:tcPr><w:p>{CELL}</w:p>\
               </w:tc></w:tr></w:tbl><w:sectPr/></w:body>"
        )
    }

    #[test]
    fn canonical_cells_keep_the_original_body_slot() {
        let doc = hyphenation_document(&body(), STYLES, "");
        let resolved = resolve_weighted_table_flow(&doc).unwrap();
        assert_eq!(resolved.text, ["Before", ""]);
        assert_eq!(resolved.table.body_index, 1);
        let cell = &resolved.cells[0][0];
        assert_eq!(cell.text, "ABC");
        assert_eq!(cell.bold_ranges.as_slice(), std::slice::from_ref(&(0..2)));
    }

    #[test]
    fn weighted_cells_do_not_invent_missing_insets() {
        let source = body();
        let start = source.find("<w:tblCellMar>").unwrap();
        let end = source.find("</w:tblCellMar>").unwrap() + "</w:tblCellMar>".len();
        let without_margins = format!("{}{}", &source[..start], &source[end..]);
        let doc = hyphenation_document(&without_margins, STYLES, "");
        let error = resolve_weighted_table_flow(&doc).unwrap_err().to_string();
        assert!(error.contains("cell margins"), "{error}");
    }

    #[test]
    fn only_the_plain_body_can_request_direct_center_alignment() {
        let accepted = body().replace(
            "<w:p><w:r><w:t>Before",
            "<w:p><w:pPr><w:jc w:val='center'/></w:pPr><w:r><w:t>Before",
        );
        let flow =
            resolve_weighted_table_flow(&hyphenation_document(&accepted, STYLES, "")).unwrap();
        assert_eq!(flow.centered, [true, false]);
        let rejected = accepted.replace("w:val='center'", "w:val='right'");
        let error = resolve_weighted_table_flow(&hyphenation_document(&rejected, STYLES, ""))
            .unwrap_err()
            .to_string();
        assert!(error.contains("only direct center alignment"), "{error}");
    }

    #[test]
    fn rejects_weight_outside_cells_and_unsupported_table_geometry() {
        for (old, new, expected) in [
            (
                "<w:t>Before</w:t>",
                "<w:rPr><w:b/></w:rPr><w:t>Before</w:t>",
                "unsupported regular run formatting",
            ),
            ("<w:b/>", "<w:bCs/>", "only one w:b"),
            ("w:val='true'", "w:val='maybe'", "unreadable cell weight"),
            ("<w:t>A</w:t>", "<w:t/>", "nonempty printable ASCII"),
            (
                "<w:t>A</w:t>",
                "<w:t>A</w:t><w:br/>",
                "exactly one ordinary w:t",
            ),
            (
                "<w:cantSplit/>",
                "<w:cantSplit w:val='0'/>",
                "explicit w:cantSplit",
            ),
            (
                "<w:cantSplit/>",
                "<w:cantSplit/><w:trHeight w:val='40' w:hRule='exact'/>",
                "content-sized",
            ),
            ("</w:tcPr>", "<w:gridSpan w:val='1'/></w:tcPr>", "grid span"),
            (
                "</w:tblPr>",
                "<w:tblLook w:firstRow='0' w:val='0020'/></w:tblPr>",
                "w:tblLook",
            ),
        ] {
            let body = body().replacen(old, new, 1);
            let doc = hyphenation_document(&body, STYLES, "");
            let actual = resolve_weighted_table_flow(&doc).unwrap_err().to_string();
            assert!(actual.contains(expected), "{actual}");
        }
        let styles = format!(
            "{STYLES}<w:style w:type='table' w:default='1' w:styleId='Active'>\
             <w:tblStylePr w:type='firstRow'><w:rPr><w:b/></w:rPr></w:tblStylePr></w:style>"
        );
        let look = body().replace(
            "</w:tblPr>",
            "<w:tblLook w:firstRow='1' w:firstColumn='1' w:noVBand='1' w:val='04A0'/></w:tblPr>",
        );
        assert!(resolve_weighted_table_flow(&hyphenation_document(&look, STYLES, "")).is_ok());
        let doc = hyphenation_document(&look, &styles, "");
        let error = resolve_weighted_table_flow(&doc).unwrap_err().to_string();
        assert!(
            error.contains("unsupported default table style property w:tblStylePr"),
            "{error}"
        );
    }
}
