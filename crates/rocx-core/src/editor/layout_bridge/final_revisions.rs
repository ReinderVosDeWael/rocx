//! Guard direct text-only revisions for the final-text display policy.
use super::{
    Check, Children, Node, Profile, RUN_IDS, attrs, content, locked_weight_control::literal_run,
    run, sectioned,
};
use crate::RunFormat;
use crate::editor::{ImportedInline, ImportedRun, run_format};

/// Read current direct weight without interpreting the stored prior state.
/// The typed editor intentionally treats a changed property block as opaque;
/// it independently supplies the revision metadata and source text.
pub(super) fn direct_weight(
    raw: &Node,
    typed: &ImportedRun,
) -> Result<(String, Option<bool>, bool), String> {
    let stripped = if let Some(props) = raw.child("w:rPr")
        && let Some(change) = props.child("w:rPrChange")
    {
        attrs(change, &["w:id", "w:author", "w:date"])?;
        content(change, Children::Elements)?;
        let mut entries = props.elements();
        let (Some(weight), Some(last), None) = (entries.next(), entries.next(), entries.next())
        else {
            return Err("expected current w:b followed by one w:rPrChange".into());
        };
        if weight.name != "w:b" || last.name != "w:rPrChange" {
            return Err("expected current w:b followed by one w:rPrChange".into());
        }
        let prior = change
            .child("w:rPr")
            .ok_or("missing previous run properties")?;
        attrs(prior, &[])?;
        content(prior, Children::Elements)?;
        let mut entries = prior.elements();
        let (Some(previous), None) = (entries.next(), entries.next()) else {
            return Err("expected one previous w:b".into());
        };
        if change.elements().count() != 1 || previous.name != "w:b" {
            return Err("expected one previous w:b".into());
        }
        let previous = sectioned::on_off_switch(previous, "previous weight")?;
        let current_weight = sectioned::on_off_switch(weight, "current weight")?;
        if previous == current_weight {
            return Err("tracked direct weight does not change".into());
        }
        let valid_id = change
            .get("w:id")
            .and_then(crate::ooxml::decimal_id)
            .is_some();
        if !valid_id || change.get("w:author").is_none_or(str::is_empty) {
            return Err("expected a format revision with an ID and author".into());
        }
        if !matches!(typed.property_revision.as_ref(), Some(meta)
            if meta.kind == "runProperties"
                && meta.id.as_deref() == change.get("w:id")
                && meta.author.as_deref() == change.get("w:author")
                && meta.date.as_deref() == change.get("w:date"))
        {
            return Err("raw and typed format revision metadata differ".into());
        }
        if !typed.has_opaque_formatting || typed.format != RunFormat::default() {
            return Err("expected an opaque typed format revision".into());
        }
        let mut current = raw.clone();
        current.child_mut("w:rPr").unwrap().remove("w:rPrChange");
        Some(current)
    } else {
        None
    };
    let tracked = stripped.is_some();
    let current = stripped.as_ref().unwrap_or(raw);
    let (text, bold) = literal_run(current, Some("current weight"))?;
    let expected = RunFormat {
        bold,
        ..RunFormat::default()
    };
    let (inspected, hidden, opaque) = run_format::inspect(current);
    if inspected != expected
        || hidden.is_some()
        || opaque
        || typed.hidden.is_some()
        || (!tracked
            && (typed.has_opaque_formatting
                || typed.property_revision.is_some()
                || typed.format != expected))
        || !matches!(&typed.items[..], [ImportedInline::Text(stored)] if stored == &text)
    {
        return Err("raw and typed direct-weight runs differ".into());
    }
    Ok((text, bold, tracked))
}

pub(super) fn verify_shape(revision: &Node) -> Check {
    attrs(revision, &["w:id", "w:author", "w:date"])?;
    content(revision, Children::Elements)?;
    if revision
        .get("w:id")
        .and_then(crate::ooxml::decimal_id)
        .is_none()
        || revision.get("w:author").is_none_or(str::is_empty)
        || revision.elements().next().is_none()
    {
        return Err("expected a direct text revision with an ID, author and result runs".into());
    }
    let deleted = revision.name == "w:del";
    for child in revision.elements() {
        if child.name != "w:r" || child.elements().next().is_none() {
            return Err("tracked revision requires ordinary text-only runs".into());
        }
        if deleted {
            attrs(child, RUN_IDS)?;
            content(child, Children::Elements)?;
            for text in child.elements() {
                if text.name != "w:delText" {
                    return Err("tracked deletion requires direct w:delText".into());
                }
                attrs(text, &["xml:space"])?;
                content(text, Children::Text)?;
                if !matches!(text.get("xml:space"), None | Some("default" | "preserve")) {
                    return Err("unsupported w:delText xml:space value".into());
                }
            }
        } else {
            if !child.elements().all(|node| node.name == "w:t") {
                return Err("tracked insertion requires direct unformatted w:t".into());
            }
            run(child, Profile::Plain)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuse_nested_or_structural_content_in_text_revisions() {
        let checked = |kind, children| {
            let xml = format!(
                "<w:{kind} xmlns:w='{}' w:id='1' w:author='A'>{children}</w:{kind}>",
                crate::xml::W
            );
            verify_shape(&Node::parse(xml.as_bytes()).unwrap())
        };
        assert!(checked("ins", "<w:r><w:t>inserted</w:t></w:r>").is_ok());
        assert!(checked("del", "<w:r><w:delText>deleted</w:delText></w:r>").is_ok());
        for (kind, value) in [
            ("ins", "<w:r><w:br/></w:r>"),
            ("ins", "<w:r><w:rPr><w:b/></w:rPr><w:t>text</w:t></w:r>"),
            (
                "ins",
                "<w:del w:id='2' w:author='A'><w:r><w:delText>x</w:delText></w:r></w:del>",
            ),
            ("del", "<w:r><w:t>text</w:t></w:r>"),
            ("del", "<w:r><w:drawing/></w:r>"),
        ] {
            assert!(checked(kind, value).is_err(), "{kind}: {value}");
        }
    }
}
