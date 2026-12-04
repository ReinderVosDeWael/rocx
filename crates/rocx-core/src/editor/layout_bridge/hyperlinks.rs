//! Guarded direct body hyperlinks. Targets are data, never package part names.

use std::{
    collections::{BTreeMap, BTreeSet},
    net::Ipv6Addr,
    sync::Arc,
};

use super::{Check, Children, Profile, ResolvedBodyBookmark, attrs, content, run};
use crate::{
    BookmarkName, Diagnostic, Result, Rule,
    editor::ImportedDocument,
    xml::{Content, Node},
};

const HYPERLINK_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";

/// Matched physical inline and target for typed body projection.
#[derive(Debug, PartialEq, Eq)]
pub struct ResolvedBodyHyperlink {
    pub inline_index: usize,
    pub run_count: usize,
    pub has_tab: bool,
    pub target: ResolvedHyperlinkTarget,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ResolvedHyperlinkTarget {
    External {
        relationship_id: String,
        url: Arc<str>,
    },
    Bookmark(String),
}

pub(super) fn verify_target_shape(link: &Node) -> Check {
    attrs(link, &["r:id", "w:anchor", "w:history"])?;
    content(link, Children::Elements)?;
    match (link.get("r:id"), link.get("w:anchor")) {
        (Some(id), None) if !id.is_empty() => {
            if !matches!(
                link.get("w:history"),
                None | Some("true" | "false" | "1" | "0" | "on" | "off")
            ) {
                return Err("invalid w:hyperlink w:history".into());
            }
        }
        (None, Some(name)) => {
            BookmarkName::new(name).map_err(|e| format!("w:hyperlink w:anchor: {e}"))?;
            if link.get("w:history").is_some() {
                return Err("bookmark hyperlinks do not support w:history".into());
            }
        }
        _ => return Err("w:hyperlink requires exactly one nonempty r:id or w:anchor".into()),
    }
    Ok(())
}

pub(super) fn verify_shape(link: &Node) -> Check {
    verify_text_shape(link, Profile::SectionedTableFlow)
}

pub(super) fn verify_story_shape(link: &Node) -> Check {
    verify_text_shape(link, Profile::StoryPaint)
}

fn verify_text_shape(link: &Node, profile: Profile) -> Check {
    verify_target_shape(link)?;
    let story = matches!(profile, Profile::StoryPaint);
    if story && link.get("r:id").is_none() {
        return Err("story hyperlinks require an external target".into());
    }
    if link.elements().next().is_none() {
        return Err("w:hyperlink requires at least one text run".into());
    }
    let mut saw_separator = false;
    let mut visible = false;
    for child in link.elements() {
        let mut leaves = child.elements();
        if child.name == "w:r"
            && let (Some(line), None) = (leaves.next(), leaves.next())
            && matches!(line.name.as_str(), "w:br" | "w:tab")
        {
            let line_break = line.name == "w:br";
            if story
                || link.get("r:id").is_none()
                || saw_separator
                || !visible
                || (line_break && !matches!(line.get("w:type"), None | Some("textWrapping")))
            {
                return Err(if line_break {
                    "external hyperlink permits one standalone ordinary line break between text runs"
                } else {
                    "external hyperlink permits one standalone tab between text runs"
                }.into());
            }
            run(child, profile)?;
            saw_separator = true;
            visible = false;
            continue;
        }
        if child.name != "w:r"
            || !child
                .elements()
                .all(|node| matches!(node.name.as_str(), "w:rPr" | "w:t"))
        {
            return Err("w:hyperlink only supports direct text runs".into());
        }
        run(child, profile)?;
        visible |= child
            .elements()
            .filter(|node| node.name == "w:t")
            .any(|text| {
                text.children
                    .iter()
                    .any(|child| matches!(child, Content::Text(value) if !value.trim().is_empty()))
            });
    }
    if saw_separator && !visible {
        return Err("external hyperlink separator requires following text".into());
    }
    Ok(())
}

pub(super) fn resolve(
    doc: &ImportedDocument,
    body: &Node,
    bookmarks: &[ResolvedBodyBookmark],
) -> Result<Vec<Vec<ResolvedBodyHyperlink>>> {
    resolve_in_owner(doc, &doc.main, "body", body, bookmarks)
}

pub(super) fn resolve_story(
    doc: &ImportedDocument,
    part: &str,
    root: &Node,
) -> Result<Vec<Vec<ResolvedBodyHyperlink>>> {
    resolve_in_owner(doc, part, part, root, &[])
}

fn resolve_in_owner(
    doc: &ImportedDocument,
    owner: &str,
    location: &str,
    body: &Node,
    bookmarks: &[ResolvedBodyBookmark],
) -> Result<Vec<Vec<ResolvedBodyHyperlink>>> {
    let mut relationships = None;
    let mut resolved = BTreeMap::<&str, Arc<str>>::new();
    let names: BTreeSet<_> = bookmarks.iter().map(|range| range.name.as_str()).collect();
    let mut count = 0;
    body.elements()
        .enumerate()
        .filter(|(_, block)| block.name == "w:p")
        .map(|(body_index, paragraph)| {
            paragraph
                .elements()
                .filter(|child| child.name != "w:pPr")
                .enumerate()
                .filter(|(_, child)| child.name == "w:hyperlink")
                .map(|(inline_index, link)| {
                    let location = format!("{location} block {body_index} inline {inline_index}");
                    let error = |message| {
                        Diagnostic::new(Rule::UnsupportedProfile, message).at(&location)
                    };
                    count += 1;
                    if count > 4096 {
                        return Err(error("too many hyperlinks for this layout profile".into()).into());
                    }
                    if let Some(name) = link.get("w:anchor") {
                        if !names.contains(name) {
                            return Err(error(format!(
                                "bookmark hyperlink w:anchor {name:?} has no exact guarded body destination"
                            )).into());
                        }
                        return Ok(ResolvedBodyHyperlink {
                            inline_index,
                            run_count: link.elements().count(),
                            has_tab: false,
                            target: ResolvedHyperlinkTarget::Bookmark(name.into()),
                        });
                    }
                    let id = link.get("r:id").expect("guarded by verify_shape");
                    let has_tab = link.elements().any(|run| run.child("w:tab").is_some());
                    if has_tab {
                        let has_left_stop = paragraph
                            .child("w:pPr")
                            .and_then(|props| props.child("w:tabs"))
                            .is_some_and(|tabs| {
                                let mut stops = tabs.elements();
                                matches!((stops.next(), stops.next()), (Some(stop), None)
                                    if stop.get("w:val") == Some("left"))
                            });
                        if !has_left_stop {
                            return Err(error("linked tab requires one explicit left stop".into()).into());
                        }
                    }
                    let target = if let Some(target) = resolved.get(id) {
                        target.clone()
                    } else {
                        let by_id = match &relationships {
                            Some(by_id) => by_id,
                            None => relationships.insert(owner_relationships(doc, owner)?),
                        };
                        // Package import rejects duplicate relationship IDs.
                        let (kind, mode, target) = by_id
                            .get(id)
                            .ok_or_else(|| error(format!("missing hyperlink relationship {id:?}")))?;
                        if kind != HYPERLINK_TYPE
                            || mode != "External"
                            || !valid_http_target(target)
                        {
                            return Err(error(format!(
                                "relationship {id:?} must be an external hyperlink with an absolute HTTP(S) target"
                            )).into());
                        }
                        let target: Arc<str> = Arc::from(target.as_str());
                        resolved.insert(id, target.clone());
                        target
                    };
                    Ok(ResolvedBodyHyperlink {
                        inline_index,
                        run_count: link.elements().count(),
                        has_tab,
                        target: ResolvedHyperlinkTarget::External {
                            relationship_id: id.into(),
                            url: target,
                        },
                    })
                })
                .collect()
        })
        .collect()
}

type Relationships = BTreeMap<String, (String, String, String)>;

fn owner_relationships(doc: &ImportedDocument, owner: &str) -> Result<Relationships> {
    let (dir, name) = owner.rsplit_once('/').unwrap_or(("", owner));
    let prefix = if dir.is_empty() { "" } else { "/" };
    let path = format!("{dir}{prefix}_rels/{name}.rels");
    if !doc
        .package
        .parts
        .keys()
        .any(|p| p.eq_ignore_ascii_case(&path))
    {
        return Ok(BTreeMap::new());
    }
    let root = doc.package.xml(&path)?;
    Ok(root
        .elements()
        .map(|rel| {
            let id = rel.get("Id").expect("validated package relationship ID");
            let value = |key| rel.get(key).unwrap_or_default().to_owned();
            (
                id.to_owned(),
                (value("Type"), value("TargetMode"), value("Target")),
            )
        })
        .collect())
}

// Conservative URI subset: absolute HTTP(S), conventional DNS/IP authority,
// optional numeric port, no user info, no whitespace or browser fixups. Keep
// the exact decoded XML attribute (including percent escapes) for projection.
fn valid_http_target(target: &str) -> bool {
    let Some((scheme, rest)) = target.split_once("://") else {
        return false;
    };
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")) {
        return false;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, resource) = rest.split_at(end);
    let valid_port = |port: &str| {
        !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok()
    };
    let valid_authority = if let Some(ip) = authority.strip_prefix('[') {
        ip.split_once(']').is_some_and(|(address, tail)| {
            address.parse::<Ipv6Addr>().is_ok()
                && (tail.is_empty() || tail.strip_prefix(':').is_some_and(valid_port))
        })
    } else {
        let (host, port) = authority
            .split_once(':')
            .map_or((authority, None), |(host, port)| (host, Some(port)));
        let host = host.strip_suffix('.').unwrap_or(host);
        port.is_none_or(valid_port)
            && host.len() <= 253
            && host.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && label.starts_with(|c: char| c.is_ascii_alphanumeric())
                    && label.ends_with(|c: char| c.is_ascii_alphanumeric())
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
    };
    if !valid_authority {
        return false;
    }
    let mut bytes = resource.bytes();
    let mut fragment_seen = false;
    while let Some(byte) = bytes.next() {
        match byte {
            b'%' if bytes.next().is_some_and(|b| b.is_ascii_hexdigit())
                && bytes.next().is_some_and(|b| b.is_ascii_hexdigit()) => {}
            b'#' if !fragment_seen => fragment_seen = true,
            b if b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/?".contains(&b) => (),
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{editor::layout_bridge, ooxml::WordParts, opc::PackagePlan, xml};

    fn paragraph(markup: &str) -> Node {
        Node::parse(
            format!(
                "<w:p xmlns:w='{}' xmlns:r='{}'>{markup}</w:p>",
                xml::W,
                xml::R
            )
            .as_bytes(),
        )
        .unwrap()
    }

    #[test]
    fn only_sectioned_body_accepts_direct_text_links() {
        let text = "<w:r><w:t>text</w:t></w:r>";
        let valid = paragraph(&format!(
            "<w:hyperlink r:id='rIdLink' w:history='1'>{text}</w:hyperlink>"
        ));
        super::super::paragraph(&valid, Profile::SectionedTableFlow).unwrap();
        let internal = paragraph(&format!(
            "<w:hyperlink w:anchor='Destination'>{text}</w:hyperlink>"
        ));
        super::super::paragraph(&internal, Profile::SectionedTableFlow).unwrap();
        for profile in [
            Profile::Plain,
            Profile::Direct,
            Profile::FontSizes,
            Profile::SectionedFontSizes,
            Profile::StoryFontSizes,
            Profile::CellFontSizes,
        ] {
            assert!(super::super::paragraph(&valid, profile).is_err());
            assert!(super::super::paragraph(&internal, profile).is_err());
        }
        for extra in [
            "w:anchor='bookmark'",
            "w:tooltip='tip'",
            "w:docLocation='part'",
            "w:tgtFrame='_blank'",
            "w:history='unreadable'",
        ] {
            let p = paragraph(&format!(
                "<w:hyperlink r:id='rIdLink' {extra}>{text}</w:hyperlink>"
            ));
            assert!(
                super::super::paragraph(&p, Profile::SectionedTableFlow).is_err(),
                "{extra}"
            );
        }
        for children in [
            "",
            "<w:bookmarkStart w:id='1' w:name='bookmark'/>",
            "<w:hyperlink r:id='rIdOther'><w:r><w:t>nested</w:t></w:r></w:hyperlink>",
            "<w:r><w:br/></w:r>",
            "<w:r><w:rPr><w:rStyle w:val='Hyperlink'/></w:rPr><w:t>text</w:t></w:r>",
        ] {
            let p = paragraph(&format!(
                "<w:hyperlink r:id='rIdLink'>{children}</w:hyperlink>"
            ));
            assert!(
                super::super::paragraph(&p, Profile::SectionedTableFlow).is_err(),
                "{children}"
            );
        }
        let p = paragraph(&format!("<w:hyperlink>{text}</w:hyperlink>"));
        assert!(super::super::paragraph(&p, Profile::SectionedTableFlow).is_err());
        for attrs in [
            "w:anchor=''",
            "w:anchor='bad name'",
            "w:anchor='Destination' w:history='1'",
            "w:anchor='Destination' w:docLocation='part'",
        ] {
            let p = paragraph(&format!("<w:hyperlink {attrs}>{text}</w:hyperlink>"));
            assert!(
                super::super::paragraph(&p, Profile::SectionedTableFlow).is_err(),
                "{attrs}"
            );
        }
    }

    #[test]
    fn targets_require_absolute_http_scheme_and_valid_authority_and_resource() {
        for target in [
            "http://localhost",
            "HTTPS://example.test:443/path%20with%20spaces?x=1&y=2#fragment",
            "http://[2001:db8::1]:80",
        ] {
            assert!(valid_http_target(target), "{target}");
        }
        for target in [
            "",
            "/relative",
            "//example.test",
            "javascript:alert(1)",
            "ftp://example.test",
            "https:example.test",
            "https:///example.test",
            "https://?example.test",
            "https://example.test:65536",
            "https://[bad]",
            "https://user@example.test",
            "https://example.test\\path",
            "https://example.test/a\nb",
            "https://example.test/a b",
            "https://example.test/%zz",
            "https://example.test/#has#extra",
        ] {
            assert!(!valid_http_target(target), "{target:?}");
        }
    }

    #[test]
    fn resolves_only_the_relationship_selected_main_owner() {
        let bytes = include_bytes!("../../../assets/default.docx");
        let mut package = ImportedDocument::open(bytes).unwrap().package;
        let styles = Node::parse(format!("<w:styles xmlns:w='{}'/>", xml::W).as_bytes()).unwrap();
        package.put("word/styles.xml", styles).unwrap();
        let mut document = package.word("word/document.xml").unwrap();
        let body = document.child_mut("w:body").unwrap();
        body.children.insert(
            0,
            crate::xml::Content::Element(paragraph(
                "<w:r><w:t>A</w:t></w:r><w:hyperlink r:id='rIdLink'>\
                 <w:r><w:rPr><w:sz w:val='30'/></w:rPr><w:t>B</w:t></w:r>\
                 <w:r><w:t>C</w:t></w:r></w:hyperlink><w:r><w:t>D</w:t></w:r>",
            )),
        );
        package.put("word/relocated.xml", document).unwrap();
        let mime = package
            .content_type_for("word/document.xml")
            .unwrap()
            .unwrap();
        package.content_type("word/relocated.xml", &mime).unwrap();
        let mut root_rels = package.xml("_rels/.rels").unwrap();
        root_rels
            .elements_mut()
            .find(|rel| rel.get("Target") == Some("word/document.xml"))
            .unwrap()
            .set("Target", "word/relocated.xml");
        package.put("_rels/.rels", root_rels).unwrap();

        let conventional = "word/_rels/document.xml.rels";
        let selected = "word/_rels/relocated.xml.rels";
        let rels = package.xml(conventional).unwrap();
        let relationship = |kind: &str, mode: &str, target: &str| {
            Node::parse(format!(
                "<Relationship xmlns='http://schemas.openxmlformats.org/package/2006/relationships' \
                 Id='rIdLink' Type='{kind}' TargetMode='{mode}' Target='{target}'/>",
            ).as_bytes()).unwrap()
        };
        let mut old_rels = rels.clone();
        old_rels.push(relationship(
            HYPERLINK_TYPE,
            "External",
            "https://ignored.test/",
        ));
        package.put(conventional, old_rels).unwrap();
        let reopen = |package| {
            let bytes = PackagePlan::new(package).unwrap().to_bytes().unwrap();
            ImportedDocument::open(&bytes).unwrap()
        };
        let target = "https://selected.test/p?x=1&amp;y=2";
        let mut valid = rels.clone();
        valid.push(relationship(HYPERLINK_TYPE, "External", target));
        package.put(selected, valid).unwrap();
        let doc = reopen(package.clone());
        let flow = layout_bridge::resolve_sectioned_table_flow(&doc, 640).unwrap();
        let [link] = flow.hyperlinks[0].as_slice() else {
            panic!("expected one guarded link");
        };
        assert_eq!(link.inline_index, 1);
        assert_eq!(link.run_count, 2);
        let ResolvedHyperlinkTarget::External {
            relationship_id,
            url,
        } = &link.target
        else {
            panic!("expected an external link");
        };
        assert_eq!(relationship_id, "rIdLink");
        assert_eq!(url.as_ref(), "https://selected.test/p?x=1&y=2");
        assert_eq!(flow.paragraphs[0].run_sizes.len(), 4);
        assert_eq!(flow.paragraphs[0].run_sizes[1], 960);

        for bad in [
            None,
            Some(relationship(HYPERLINK_TYPE, "Internal", "document.xml")),
            Some(relationship(
                "https://example.test/not-a-hyperlink",
                "External",
                target,
            )),
            Some(relationship(
                HYPERLINK_TYPE,
                "External",
                "mailto:a@example.test",
            )),
        ] {
            let mut selected_rels = rels.clone();
            if let Some(bad) = bad {
                selected_rels.push(bad);
            }
            package.put(selected, selected_rels).unwrap();
            let err = layout_bridge::resolve_sectioned_table_flow(&reopen(package.clone()), 640)
                .unwrap_err()
                .to_string();
            assert!(
                err.contains("body block 0 inline 1") && err.contains("rIdLink"),
                "{err}"
            );
        }
    }
    #[test]
    fn external_link_only_accepts_one_ordinary_standalone_break_between_text_runs() {
        let text = "<w:r><w:t>Leaf</w:t></w:r>";
        let br = "<w:r><w:br/></w:r>";
        let link = |target: &str, runs: &str| {
            paragraph(&format!("<w:hyperlink {target}>{runs}</w:hyperlink>"))
        };
        let good = format!("{text}{br}{text}");
        let verify = |node: &Node| super::super::paragraph(node, Profile::SectionedTableFlow);
        assert!(verify(&link("r:id='rIdLink'", &good)).is_ok());
        for runs in [
            format!("{br}{text}"),
            format!("{text}{br}"),
            format!("{text}{br}{text}{br}{text}"),
            format!("{text}<w:r><w:br w:type='page'/></w:r>{text}"),
            format!("{text}<w:r><w:br w:clear='all'/></w:r>{text}"),
            "<w:r><w:t>Before</w:t><w:br/><w:t>After</w:t></w:r>".into(),
        ] {
            assert!(verify(&link("r:id='rIdLink'", &runs)).is_err(), "{runs}");
        }
        assert!(verify(&link("w:anchor='Destination'", &good)).is_err());
    }
}
