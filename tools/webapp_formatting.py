"""Guard and project a narrow DOCX formatting slice; only rocx writes edits."""

import asyncio
from dataclasses import dataclass
from io import BytesIO
import re
from xml.etree import ElementTree as ET
from zipfile import BadZipFile, ZipFile
from zlib import error as ZlibError


_W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
_MC = "{http://schemas.openxmlformats.org/markup-compatibility/2006}"
_MATH = "{http://schemas.openxmlformats.org/officeDocument/2006/math}"
_REL = "{http://schemas.openxmlformats.org/package/2006/relationships}"
_REL_TYPE = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/"
_SPACE = "{http://www.w3.org/XML/1998/namespace}space"
_VAL = _W + "val"
_MAIN = "word/document.xml"
_STYLE_IDS = ("Normal", "Heading1", "Heading2", "Heading3")
_TOGGLES = {
    "b": "bold", "i": "italic", "bCs": "bold_complex_script",
    "iCs": "italic_complex_script", "strike": "strike",
    "caps": "all_caps", "smallCaps": "small_caps",
}
_BOOL = {"0": False, "1": True, "false": False, "true": True, "off": False, "on": True}
_UNDERLINES = frozenset(
    "none single words double thick dotted dottedHeavy dash dashedHeavy dashLong "
    "dashLongHeavy dotDash dashDotHeavy dotDotDash dashDotDotHeavy wave wavyHeavy wavyDouble".split()
)
_P_LAYOUT = frozenset(
    "keepNext keepLines pageBreakBefore widowControl suppressLineNumbers spacing ind "
    "contextualSpacing jc outlineLvl snapToGrid".split()
)
_STYLE_METADATA = frozenset(
    "name aliases next link autoRedefine hidden uiPriority semiHidden "
    "unhideWhenUsed qFormat locked personal personalCompose personalReply rsid".split()
)
_NEUTRAL_RUN = frozenset(
    "rFonts caps smallCaps strike dstrike outline shadow emboss imprint noProof snapToGrid "
    "vanish webHidden color spacing w kern position sz szCs highlight u effect bdr shd "
    "fitText vertAlign lang eastAsianLayout specVanish oMath em".split()
)
_RANGE = frozenset(
    "bookmark commentRange perm moveFromRange moveToRange customXmlInsRange "
    "customXmlDelRange customXmlMoveFromRange customXmlMoveToRange".split()
)
_BOUNDARY_SKIPS = {_W + name for name in ("pPr", "rPr", "txbxContent")}
_UNSUPPORTED_TEXT = re.compile(r"[\x00-\x1f\x85\u2028\u2029]")
_PACKAGE_ERRORS = (BadZipFile, ET.ParseError, EOFError, LookupError, OSError, RuntimeError, ZlibError)


def _require(condition):
    if not condition:
        raise ValueError("Unsupported DOCX formatting shape.")


class _XML(ET.TreeBuilder):
    def doctype(self, name, pubid, system):
        raise ValueError("DTD is not allowed.")


def _xml(package, path):
    parser = ET.XMLParser(target=_XML(insert_comments=True, insert_pis=True))
    return ET.fromstring(package.read(path), parser=parser)


def _relationship(root, kind):
    _require(root.tag == _REL + "Relationships")
    matches = [node for node in root if node.get("Type") == _REL_TYPE + kind]
    _require(len(matches) <= 1)
    if not matches:
        return None
    rel = matches[0]
    _require(rel.tag == _REL + "Relationship" and rel.get("TargetMode", "Internal") == "Internal")
    return rel.get("Target", "")


def _group(node):
    """Read one simple, duplicate-free property group, ignoring indentation."""
    _require(not node.attrib and not (node.text or "").strip())
    children = {}
    for child in node:
        _require(isinstance(child.tag, str) and child.tag.startswith(_W)
                 and not (child.tail or "").strip())
        name = child.tag.removeprefix(_W)
        _require(name not in children)
        children[name] = child
    return children


def _leaf(node, allowed=()):
    _require(not len(node) and not (node.text or "").strip() and node.attrib.keys() <= set(allowed))


def _value(node):
    _leaf(node, (_VAL,))
    value = node.get(_VAL)
    _require(bool(value))
    return value


def _toggle(node):
    _leaf(node, (_VAL,))
    value = node.get(_VAL, "true")
    _require(value in _BOOL)
    return _BOOL[value]


def _layout(node, *, direct=False):
    props = _group(node)
    style = None
    for name, child in props.items():
        if name == "pStyle" and direct:
            _require(next(iter(props)) == name)
            style = _value(child)
        else:
            # Layout properties are never reconstructed. Admit only simple,
            # non-run-affecting ones and leave their actual values in place.
            _require(name in _P_LAYOUT and all(key.startswith(_W) for key in child.attrib))
            _leaf(child, child.attrib)
    return style


def _style_toggles(node):
    props = _group(node)
    for name, child in props.items():
        if name in _TOGGLES:
            _toggle(child)
        else:
            _require(name in _NEUTRAL_RUN and all(key.startswith(_W) for key in child.attrib))
            _leaf(child, child.attrib)
    return tuple(_toggle(props[name]) if name in props else False for name in ("b", "i"))


class _Styles:
    def __init__(self, root):
        self.ids = {}
        self.defaults = {}
        self.initial = (False, False)
        self.cache = {}
        if root is None:
            return
        _require(root.tag == _W + "styles" and root.attrib.keys() <= {_MC + "Ignorable"})
        defaults_seen = False
        for node in root:
            if not isinstance(node.tag, str) or node.tag == _W + "latentStyles":
                continue
            if node.tag == _W + "docDefaults":
                _require(not defaults_seen)
                defaults_seen = True
                for kind, wrapper in _group(node).items():
                    _require(kind in ("rPrDefault", "pPrDefault"))
                    props = _group(wrapper)
                    _require(props.keys() <= {kind.removesuffix("Default")})
                    if "rPr" in props:
                        self.initial = _style_toggles(props["rPr"])
                    if "pPr" in props:
                        _layout(props["pPr"])
                continue
            _require(node.tag == _W + "style")
            key, kind = node.get(_W + "styleId"), node.get(_W + "type")
            if key:
                self.ids[key] = None if key in self.ids else node
            default = node.get(_W + "default", "0")
            _require(default in _BOOL)
            if _BOOL[default]:
                _require(kind not in self.defaults and bool(key))
                self.defaults[kind] = key

    def inherited(self, kind, key):
        """Return XOR parity of true style toggles; style-level false is a no-op."""
        if key is None:
            return False, False
        path = {}
        while (kind, key) not in self.cache and key is not None:
            _require(key not in path)
            node = self.ids.get(key)
            _require(node is not None and node.get(_W + "type") == kind)
            _require(node.attrib.keys() <= {_W + name for name in ("styleId", "type", "default", "customStyle")})
            # A style declaration has attributes, unlike its property groups.
            props = {}
            for child in node:
                _require(isinstance(child.tag, str) and child.tag.startswith(_W))
                name = child.tag.removeprefix(_W)
                _require(name not in props)
                props[name] = child
            _require(props.keys() <= _STYLE_METADATA | {"basedOn", "pPr", "rPr"})
            if "pPr" in props:
                _require(kind == "paragraph")
                _layout(props["pPr"])
            path[key] = _style_toggles(props["rPr"]) if "rPr" in props else (False, False)
            key = _value(props["basedOn"]) if "basedOn" in props else None
        bold, italic = self.cache.get((kind, key), (False, False))
        for style_id, (b, i) in reversed(path.items()):
            bold, italic = bold ^ b, italic ^ i
            self.cache[kind, style_id] = bold, italic
        return bold, italic

    def effective(self, style, direct):
        base_b, base_i = self.initial
        para_b, para_i = self.inherited("paragraph", style)
        char_style = direct.get("style")
        char_b, char_i = self.inherited("character", char_style or self.defaults.get("character"))
        # Default Paragraph Font is normally neutral. Don't assert an implicit
        # character overlay when a template customizes that default's toggles.
        _require(char_style is not None or not (char_b or char_i))
        return (direct.get("bold", base_b ^ para_b ^ char_b),
                direct.get("italic", base_i ^ para_i ^ char_i))


def _direct_format(node):
    result = {}
    for name, child in _group(node).items():
        if name in _TOGGLES:
            result[_TOGGLES[name]] = _toggle(child)
            continue
        if name == "rFonts":
            _leaf(child, (_W + "ascii", _W + "hAnsi"))
            font = child.get(_W + "ascii")
            _require(bool(font) and child.get(_W + "hAnsi") == font)
            result["font"] = font
            continue
        value = _value(child)
        if name == "rStyle":
            result["style"] = value
        elif name == "color":
            _require(re.fullmatch(r"[0-9A-Fa-f]{6}", value) is not None)
            result["color"] = tuple(bytes.fromhex(value))
        elif name in ("sz", "szCs"):
            _require(re.fullmatch(r"[1-9][0-9]{0,3}", value) is not None)
            result["size" if name == "sz" else "size_complex_script"] = int(value) / 2
        elif name == "u":
            _require(value in _UNDERLINES)
            result["underline"] = value
        elif name == "vertAlign":
            _require(value in ("superscript", "subscript", "baseline"))
            if value == "baseline":
                result.update(superscript=False, subscript=False)
            else:
                result[value] = True
        else:
            raise ValueError("Unsupported direct run property.")
    return result


@dataclass(frozen=True)
class _Run:
    text: str
    direct: dict
    effective: tuple[bool, bool]


@dataclass(frozen=True)
class _Paragraph:
    style: str | None
    runs: list[_Run]

    def description(self):
        spans = []
        offset = 0
        for run in self.runs:
            bold, italic = run.effective
            end = offset + len(run.text)
            if spans and (spans[-1]["bold"], spans[-1]["italic"]) == run.effective:
                spans[-1]["end"] = end
            else:
                spans.append({"start": offset, "end": end, "bold": bold, "italic": italic})
            offset = end
        return {"style": self.style, "spans": spans, "formatCandidate": True}


def _paragraph(node, styles):
    _require(node.tag == _W + "p" and not (node.text or "").strip())
    # Native inline/layout patches keep these paragraph metadata attributes.
    _require(node.attrib.keys() <= {
        _W + name for name in ("rsidR", "rsidRPr", "rsidRDefault", "rsidP", "rsidDel")
    } | {"{http://schemas.microsoft.com/office/word/2010/wordml}paraId",
         "{http://schemas.microsoft.com/office/word/2010/wordml}textId"})
    children = list(node)
    style = styles.defaults.get("paragraph")
    if children and children[0].tag == _W + "pPr":
        props = children.pop(0)
        _require(not (props.tail or "").strip())
        style = _layout(props, direct=True) or style
    if style is not None:
        styles.inherited("paragraph", style)
    runs = []
    for run in children:
        _require(run.tag == _W + "r" and not run.attrib
                 and not (run.text or "").strip() and not (run.tail or "").strip())
        leaves = list(run)
        direct = {}
        if leaves and leaves[0].tag == _W + "rPr":
            props = leaves.pop(0)
            _require(not (props.tail or "").strip())
            direct = _direct_format(props)
        _require(len(leaves) == 1)
        leaf = leaves[0]
        _require(leaf.tag == _W + "t" and not len(leaf) and not (leaf.tail or "").strip()
                 and leaf.attrib.keys() <= {_SPACE} and leaf.get(_SPACE, "preserve") == "preserve")
        text = leaf.text
        _require(bool(text) and not _UNSUPPORTED_TEXT.search(text)
                 and (leaf.get(_SPACE) == "preserve" or not (text.startswith(" ") or text.endswith(" "))))
        runs.append(_Run(text, direct, styles.effective(style, direct)))
    _require(bool(runs))
    return _Paragraph(style, runs)


def _safe_blocks(blocks):
    """One body pass for ranges that can protect otherwise plain paragraphs."""
    ranges, proof = set(), set()
    fields = 0
    for block in blocks:
        before = not (ranges or proof or fields)
        pending = [block]
        while pending:
            node = pending.pop()
            tag = node.tag
            if not isinstance(tag, str):
                continue
            name = tag.split("}", 1)[-1]
            marker = re.fullmatch(r"(.+?)(Start|End)", name)
            if tag == _MC + "AlternateContent":
                return  # Cannot prove which branch changes story protection.
            if not tag.startswith((_W, _MATH)):
                if marker and "Range" in name:
                    return
                continue
            if tag in _BOUNDARY_SKIPS:
                continue
            if tag == _W + "fldChar":
                mode = node.get(_W + "fldCharType")
                if mode == "begin":
                    fields += 1
                elif fields and mode == "end":
                    fields -= 1
                elif not fields or mode != "separate":
                    return
            elif tag == _W + "proofErr":
                edge = node.get(_W + "type")
                if edge not in ("spellStart", "spellEnd", "gramStart", "gramEnd"):
                    return
                key, start = edge.removesuffix("Start").removesuffix("End"), edge.endswith("Start")
                if start == (key in proof):
                    return
                proof.symmetric_difference_update((key,))
            elif tag.startswith(_W) and marker and marker[1] in _RANGE:
                family, edge = marker.groups()
                ident = node.get(_W + "id")
                if ident is None:
                    return
                if family != "perm":
                    match = re.fullmatch(r"([+-]?)([0-9]+)", ident)
                    if not match:
                        return
                    digits = match[2].lstrip("0")
                    ident = ("-" if digits and match[1] == "-" else "") + digits
                key = (family, ident)
                if (edge == "Start") == (key in ranges):
                    return
                ranges.symmetric_difference_update((key,))
            elif name.endswith(("RangeStart", "RangeEnd")):
                return
            pending.extend(reversed(node))
        yield before and not (ranges or proof or fields)


def _inspect(data, slots):
    try:
        with ZipFile(BytesIO(data)) as package:
            members = package.infolist()
            _require(len(members) <= 2048 and sum(m.file_size for m in members) <= 4 * 1024 * 1024)
            _require(len({m.filename.lower() for m in members}) == len(members))
            _require(_relationship(_xml(package, "_rels/.rels"), "officeDocument") in {_MAIN, "/" + _MAIN})
            main = _xml(package, _MAIN)
            rel_path = "word/_rels/document.xml.rels"
            target = (_relationship(_xml(package, rel_path), "styles")
                      if rel_path in package.namelist() else None)
            _require(target in (None, "styles.xml", "/word/styles.xml"))
            styles = _Styles(_xml(package, "word/styles.xml") if target is not None else None)
        _require(main.tag == _W + "document" and main.attrib.keys() <= {_MC + "Ignorable", _W + "conformance"})
        bodies = main.findall(_W + "body")
        _require(len(bodies) == 1 and not bodies[0].attrib)
        blocks = [node for node in bodies[0] if isinstance(node.tag, str)]
        sections = [index for index, node in enumerate(blocks) if node.tag == _W + "sectPr"]
        if sections:
            _require(sections == [len(blocks) - 1])
            blocks.pop()
        paragraphs = {}
        for slot, safe in enumerate(_safe_blocks(blocks)):
            if safe and slot in slots:
                try:
                    paragraphs[slot] = _paragraph(blocks[slot], styles)
                except ValueError:
                    continue
        return paragraphs, styles
    except _PACKAGE_ERRORS as exc:
        raise ValueError("Unsupported DOCX package.") from exc


def describe_rows(data, slots):
    """Describe all requested native body slots after one package inspection."""
    slots = list(dict.fromkeys(slots))
    if not slots:
        return {}
    try:
        paragraphs, _ = _inspect(data, set(slots))
    except ValueError:
        paragraphs = {}
    return {
        slot: paragraphs[slot].description() if slot in paragraphs else
        {"style": None, "spans": [], "formatCandidate": False}
        for slot in slots
    }


def describe(data, slot):
    return describe_rows(data, [slot])[slot]


def _native_slot(doc, slot, texts):
    from rocx.editor import BodyParagraph, ImportedRun

    body = doc.body
    _require(0 <= slot < len(body) and isinstance(body[slot], BodyParagraph))
    paragraph = body[slot]
    runs = paragraph.inline_structure
    _require(not paragraph.has_opaque_content and paragraph.text == "".join(texts)
             and len(runs) == len(texts))
    for run, text in zip(runs, texts, strict=True):
        _require(isinstance(run, ImportedRun))
        items = run.items
        _require(len(items) == 1 and items[0].kind == "text" and items[0].value == text)
    return paragraph, runs


async def _resolve_splits(splits):
    from rocx.declarative import TextRun

    return {
        index: [await TextRun(text, **direct).resolve() for text, direct in parts]
        for index, parts in splits.items()
    }


def _toggle_range(data, doc, slot, runs, paragraph, start, end, kind, value):
    from rocx.editor import ImportedDocument, InlineEdit, RunTextEdit

    offset = 0
    whole, splits = {}, {}
    first_selected = set()
    toggle_index = 0 if kind == "bold" else 1
    for index, run in enumerate(paragraph.runs):
        left, right = max(0, start - offset), min(len(run.text), end - offset)
        offset += len(run.text)
        if left >= right or run.effective[toggle_index] == value:
            continue
        if left == 0 and right == len(run.text):
            whole[index] = InlineEdit.set_toggle(runs[index].anchor, kind, value)
        else:
            if left == 0:
                first_selected.add(index)
            splits[index] = [(text, direct) for text, direct in [
                (run.text[:left], run.direct),
                (run.text[left:right], {**run.direct, kind: value}),
                (run.text[right:], run.direct),
            ] if text]
    if not splits and not whole:
        return data

    # Keep the original run and all its stored properties for the first
    # fragment. Append cloned formatting on newly opened anchors.
    first = [RunTextEdit(runs[index].anchor, parts[0][0]) for index, parts in splits.items()]
    output = doc.preview([], inline_edits=list(whole.values()), run_text=first).to_docx()
    if not splits:
        return output

    resolved = asyncio.run(_resolve_splits({i: parts[1:] for i, parts in splits.items()}))
    texts = [splits[i][0][0] if i in splits else run.text for i, run in enumerate(paragraph.runs)]
    after = {index: index for index in splits}
    for fragment in range(max(map(len, resolved.values()))):
        doc = ImportedDocument.open(output)
        _, current = _native_slot(doc, slot, texts)
        edits, updated = [], []
        for index, parts in resolved.items():
            if fragment >= len(parts):
                continue
            target = after[index]
            edits.append(InlineEdit.insert_after(current[target].anchor, parts[fragment]))
            updated.append((index, target, splits[index][fragment + 1][0]))
        output = doc.preview([], inline_edits=edits).to_docx()
        for shift, (index, target, text) in enumerate(updated, 1):
            texts.insert(target + shift, text)
            after[index] = target + shift
    # Guard against dropping a direct property when a resolved TextRun is
    # encoded. Compare explicit values (including absent vs. false), not just
    # appearance, after the native package has been produced.
    expected = []
    final = {}
    for index, run in enumerate(paragraph.runs):
        if index in splits:
            if index in first_selected:
                final[len(expected)] = {kind: value}
            for fragment, (_, direct) in enumerate(splits[index][1:], 1):
                if direct.get("superscript") is False and direct.get("subscript") is False:
                    # TextRun emits no explicit baseline; the native patch
                    # API can preserve the override on appended fragments.
                    final[len(expected) + fragment] = {"superscript": False, "subscript": False}
            expected.extend(splits[index])
        else:
            expected.append((run.text, {**run.direct, kind: value} if index in whole else run.direct))
    if final:
        doc = ImportedDocument.open(output)
        _, current = _native_slot(doc, slot, texts)
        edits = [InlineEdit.patch_format(current[index].anchor, **settings) for index, settings in final.items()]
        output = doc.preview([], inline_edits=edits).to_docx()
    projected, _ = _inspect(output, {slot})
    _require(slot in projected and projected[slot].style == paragraph.style
             and [(run.text, run.direct) for run in projected[slot].runs] == expected)
    return output


def apply(data, slot, start, end, kind, value):
    """Return a native edit for a verified plain body paragraph or raise ValueError."""
    from rocx.editor import ImportedDocument, LayoutEdit

    _require(type(slot) is int and type(start) is int and type(end) is int and 0 <= start <= end)
    _require(isinstance(kind, str) and kind in ("bold", "italic", "style"))
    if kind == "style":
        _require(isinstance(value, str) and value in _STYLE_IDS)
    else:
        _require(type(value) is bool and start < end)
    try:
        paragraphs, styles = _inspect(data, {slot})
        _require(slot in paragraphs)
        target = paragraphs[slot]
        texts = [run.text for run in target.runs]
        _require(end <= sum(map(len, texts)))
        if kind == "style":
            for direct in (run.direct for run in target.runs):
                styles.effective(value, direct)
        doc = ImportedDocument.open(data)
        paragraph, runs = _native_slot(doc, slot, texts)
        if kind == "style":
            if target.style == value:
                return data
            return doc.preview_layout([LayoutEdit.paragraph(paragraph.anchor, "style_id", value)]).to_docx()
        return _toggle_range(data, doc, slot, runs, target, start, end, kind, value)
    except (OSError, KeyError, TypeError) as exc:
        raise ValueError("rocx cannot format this selection safely.") from exc
