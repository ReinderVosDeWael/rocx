import {
  editorDemo, openDocx, resolveComponent,
  type AlignmentChange, type EditBatch, type EditPreview, type HeaderImageChange,
  type HeaderImageEdit, type HeaderImagePreview, type ImportedDocument, type ImportedParagraph,
  type ResolvedImage, type ResolvedTable, type TableCellDeclaration, type TableDeclaration,
  type TableInsertionChange, type TableStructureEdit, type TableAnchor,
} from "rocx-docx";

export const editorSources = [
  "base", "unsafe", "ambiguous", "drawing", "relocated", "range-source", "control-source", "layout-source",
  "styles-source", "styles-edge", "styles-missing", "styles-invalid", "table-layout", "physical-table-source",
  "control-choice-source", "paired-source", "format-owners-source", "rich-control-source", "field-batch-source",
  "physical-resources-source", "text-copy-source", "guarded-format-source",
  "numbering-linked", "numbering-dangling", "numbering-opaque", "linked-mixed-source",
] as const;
export type Fixtures = Record<typeof editorSources[number] | "image", Uint8Array>;

function check(value: unknown, message: string): asserts value {
  if (!value) throw new Error(message);
}

function same(actual: unknown, expected: unknown, message: string) {
  const sorted = (value: unknown): unknown => {
    if (Array.isArray(value)) return value.map(sorted);
    if (value && typeof value === "object") {
      return Object.fromEntries(Object.entries(value).sort(([a], [b]) => a.localeCompare(b))
        .map(([key, item]) => [key, sorted(item)]));
    }
    return value;
  };
  const a = JSON.stringify(sorted(actual));
  const b = JSON.stringify(sorted(expected));
  check(a === b, `${message}: ${a} != ${b}`);
}

function bytesEqual(a: Uint8Array, b: Uint8Array, message: string) {
  check(a.length === b.length && a.every((byte, i) => byte === b[i]), message);
}

function rejects(action: () => unknown, message: RegExp, path?: string) {
  try {
    action();
  } catch (error) {
    check(error instanceof Error && message.test(error.message), `expected ${message}, got ${error}`);
    same(Reflect.get(error, "rule"), path ? undefined : "unsupported_edit", "error rule");
    if (path) same(Reflect.get(error, "path"), path, "adapter path");
    return;
  }
  throw new Error(`expected ${message}`);
}

function paragraph(doc: ImportedDocument, index: number): ImportedParagraph {
  const block = doc.body()[index];
  check(block?.kind === "paragraph", `body[${index}] is not a paragraph`);
  return block;
}

async function rejectedTextCopy(action: () => Promise<unknown>, message: RegExp) {
  try {
    await action();
  } catch (error) {
    check(error instanceof Error && message.test(error.message), `expected ${message}, got ${error}`);
    return;
  }
  throw new Error(`expected ${message}`);
}

async function guardedFormatFixtures(source: Uint8Array) {
  const doc = await openDocx(source);
  const target = paragraph(doc, 0).anchor;
  const thick = paragraph(doc, 1).anchor;
  const proof = doc.guardedFormatting(target);
  check(proof?.styleId === "GuardedHeading", "guarded paragraph style");
  same(proof.runs.map((r) => [r.bold, r.italic]), [[false, false], [false, true]], "inherited toggles");
  same(doc.guardedFormatting(thick)?.runs[0].underlineToken, "thick", "legacy underline token");
  for (const slot of [2, 3]) {
    const anchor = paragraph(doc, slot).anchor;
    same(doc.guardedFormatting(anchor), null, "unsupported shapes must not be candidates");
    rejects(() => doc.previewGuardedFormatting({ target: anchor, start: 0, end: 1, kind: "bold", value: true }),
      /unsupported guarded paragraph formatting shape/);
  }
  rejects(() => doc.previewGuardedFormatting({ target: thick, start: 6, end: 7, kind: "bold", value: true }),
    /underline cannot be authored/);
  const other = await openDocx(source);
  rejects(() => other.guardedFormatting(target), /different document snapshot/);
  same(doc.previewGuardedFormatting({ target, start: 0, end: 7, kind: "bold", value: false }), null,
    "effective no-op does not manufacture a revision");
  const guardedFormat = doc.previewGuardedFormatting({ target, start: 1, end: 5, kind: "bold", value: true });
  const guardedWhole = doc.previewGuardedFormatting({ target: thick, start: 0, end: 13, kind: "bold", value: true });
  check(guardedFormat && guardedWhole, "both supported formatting edits must stage bytes");
  return { guardedFormat, guardedWhole };
}

export async function textCopyFixture(source: Uint8Array) {
  const expected = {
    title: "Text-copy witness 🌱",
    paragraphs: ["  Before café & <seeds>\tnotes\nnew line  ", "Cell 1", "Nested",
      "", "Cell 2", "", "After"],
  };
  const sample = await editorDemo.sample();
  check(sample.title === "A Seed Library for Maple Branch" && sample.paragraphs.length === 4,
    "sample content differs");
  const carrier = new Uint8Array(source.length + 2).fill(0x77);
  carrier.set(source, 1);
  const model = await editorDemo.openDocx(carrier.subarray(1, 1 + source.length));
  same(model, expected, "source text order and whitespace");
  const output = await editorDemo.exportDocx(model);
  check(await editorDemo.preservingLeadingTitle(source), "missing source Title");
  check(await editorDemo.preservingLeadingTitle(output), "missing output Title");
  check(await editorDemo.samePackagePayloads(source, source), "identical source comparison failed");
  check(!(await editorDemo.samePackagePayloads(source, output)), "a fresh copy is not a preserving revision");
  await rejectedTextCopy(() => editorDemo.openDocx(new Uint8Array([42])), /Invalid DOCX package/);
  await rejectedTextCopy(() => editorDemo.openDocx(new Uint8Array(2 * 1024 * 1024 + 1)), /ZIP exceeds limits/);
  await rejectedTextCopy(() => editorDemo.exportDocx({ title: "\uD800", paragraphs: [] }), /unpaired surrogate/);
  const original = await openDocx(source);
  const rebuilt = await openDocx(output);
  check(original.body().some((block) => block.kind === "table"), "source table missing");
  check(rebuilt.body().every((block) => block.kind === "paragraph"), "copy contains non-paragraph content");
  rejects(() => rebuilt.preview({
    alignments: [{ target: paragraph(original, 1).anchor, alignment: "center" }],
  }), /different document snapshot/);
  return output;
}

const cell = (children: TableCellDeclaration["children"], gridSpan?: number) => ({
  kind: "tableCell" as const, children, ...(gridSpan === undefined ? {} : { properties: { gridSpan } }),
});
const text = (value: string) => ({ kind: "paragraph" as const, text: value });
const table = (...cells: TableCellDeclaration[]): TableDeclaration =>
  ({ kind: "table", rows: [{ kind: "tableRow", children: cells }] });

async function payloads(png: Uint8Array) {
  const rich: ResolvedTable | undefined = await resolveComponent({
    ...table(cell([{
      kind: "paragraph",
      runs: [
        { kind: "text", text: "bold", format: { bold: true } },
        { kind: "fraction", numerator: "1", denominator: "2" },
        { kind: "hyperlink", target: { kind: "external", url: "https://example.invalid/inserted" },
          children: [{ kind: "text", text: "linked" }] },
      ],
    }, table(cell([text("nested A")]), cell([text("nested B")]))], 2), cell([text("tail")])),
    properties: { columnWidths: [1200, 2400, 3600] },
  });
  const auto = await resolveComponent(table(cell([text("next A")]), cell([text("next B")])));
  const unsupported = await resolveComponent({
    kind: "table",
    rows: [{
      kind: "tableRow", children: [cell([text("guarded")])],
      properties: { contentControl: { text: { kind: "rich" } } },
    }],
  });
  const inline = await resolveComponent({ kind: "image", data: png });
  const floatingRun = await resolveComponent({
    kind: "image", data: png,
    transformation: { anchor: { horizontalReference: "page", verticalReference: "page", wrap: "none" } },
  });
  const image: ResolvedImage | undefined = inline?.view.image;
  const floating = floatingRun?.view.image;
  check(rich && auto && unsupported && image && floating && inline, "editor payloads resolved");
  return { rich, auto, unsupported, image, floating, inline };
}

type Payloads = Awaited<ReturnType<typeof payloads>>;

export async function alignmentAndTablePreviewAndPreservation(input: Fixtures, { rich, auto }: Payloads) {
  const doc = await openDocx(input.base);
  const styles = doc.styles();
  check(styles?.partName === "word/styles.xml", "relationship-selected styles part");
  const normal = styles.styles.find((style) => style.id === "Normal");
  check(normal?.kind === "paragraph" && normal.kindXml === "paragraph"
    && normal.name === "Normal", "typed Normal style metadata");
  const edge = (await openDocx(input["styles-edge"])).styles();
  same(edge?.styles, [{ id: "X", kind: "unsupported", kindXml: "future", propertyXml: [] },
    { kind: "missing", propertyXml: [] }], "unknown and missing style kinds");
  const missingStyles = await openDocx(input["styles-missing"]);
  check(missingStyles.styles() === undefined, "missing styles relationship");
  const newDefaults = await openDocx(missingStyles.preview({
    resources: [{kind: "documentDefault", field: "bold", value: false}],
  }).toDocx());
  check(newDefaults.documentDefaults().bold === false && missingStyles.styles() === undefined,
    "creating a direct run default must allocate a styles part only in the preview");
  const invalidStyles = await openDocx(input["styles-invalid"]);
  rejects(() => invalidStyles.styles(), /invalid styles root/);
  const start = paragraph(doc, 0).anchor;
  const insertedParagraph = await resolveComponent(text("inserted paragraph"));
  check(insertedParagraph, "paragraph payload resolved");
  const paragraphEdit = { target: start, paragraph: insertedParagraph };
  const paragraphPreview = doc.preview({
    alignments: [{ target: start, alignment: "center" }],
    paragraphInsertions: [paragraphEdit],
  });
  same(paragraphPreview.paragraphInsertions(), [0], "paragraph insertion report");
  const paragraphOutput = await openDocx(paragraphPreview.toDocx());
  same(paragraph(paragraphOutput, 1).text, "inserted paragraph", "inserted paragraph readback");
  rejects(() => doc.preview({ paragraphInsertions: [paragraphEdit, paragraphEdit] }), /multiple paragraph/);
  const foreign = await openDocx(input.base);
  rejects(() => foreign.preview({ paragraphInsertions: [paragraphEdit] }), /different document snapshot/);
  const protectedSource = await openDocx(input.unsafe);
  rejects(() => protectedSource.preview({ paragraphInsertions: [
    { ...paragraphEdit, target: paragraph(protectedSource, 0).anchor },
  ] }), /range/);
  const firstRun = paragraph(doc, 0).inlineStructure[0];
  check(firstRun?.kind === "run", "first body inline is a run");
  const firstAnchor = firstRun.anchor;
  check(paragraph(doc, 0).inlineStructure[0]?.kind === "run", "repeated inspection");
  const repeated = paragraph(doc, 0).inlineStructure[0];
  check(repeated.kind === "run" && repeated.anchor === firstAnchor, "same inline has same handle");
  const otherRun = paragraph(doc, 1).inlineStructure[0];
  check(otherRun?.kind === "run" && otherRun.anchor !== firstAnchor, "different runs have different handles");
  const unset = paragraph(doc, 1).anchor;
  const sectionEnd = paragraph(doc, 3).anchor;
  const align = { target: start, alignment: "center" } as const;
  const insert = { target: start, table: rich };
  const preview: EditPreview = doc.preview({
    alignments: [{ target: unset, alignment: "right" }, align],
    tableInsertions: [{ target: sectionEnd, table: auto }, insert],
  });
  const changes: readonly AlignmentChange[] = preview.changes();
  const insertions: readonly TableInsertionChange[] = preview.insertions();
  same(changes, [{ bodyIndex: 0, before: "start", after: "center" },
    { bodyIndex: 1, after: "right" }], "raw and unset before values in source order");
  check(!Object.hasOwn(changes[1], "before"), "unset before is absent");
  check(Object.isFrozen(changes) && Object.isFrozen(changes[0]), "report is immutable");
  same(insertions, [{ afterBodyIndex: 0, rows: 1, columns: 3 },
    { afterBodyIndex: 3, rows: 1, columns: 2 }], "insertion dimensions and original indices");
  same(preview.headerChanges(), [], "no header changes");
  const bytes = preview.toDocx();
  const reopened = await openDocx(bytes);
  rejects(() => reopened.inlineAt(firstAnchor), /different document snapshot/);
  check(doc.inlineAt(firstAnchor).kind === "run", "preview and reopen leave original anchor valid");
  const fresh = paragraph(reopened, 0).inlineStructure[0];
  check(fresh?.kind === "run" && fresh.anchor !== firstAnchor, "reopen issues fresh handles");
  same(reopened.body().map((block) => block.kind), [
    "paragraph", "table", "paragraph", "paragraph", "paragraph", "table", "paragraph", "paragraph", "paragraph",
  ], "table placement including immediately after section terminator");
  same(paragraph(reopened, 0).alignment, "center", "reopened first alignment");
  same(paragraph(reopened, 2).alignment, "right", "reopened second alignment");
  const insertedTable = reopened.body()[5];
  check(insertedTable?.kind === "table", "inserted table is inspectable");
  const cellEdit = { target: insertedTable.anchor, rowIndex: 0, cellIndex: 0, alignment: "center" } as const;
  const cellPreview = reopened.preview({ cellAlignments: [cellEdit] });
  same(cellPreview.cellAlignmentChanges(), [{ bodyIndex: 5, rowIndex: 0, cellIndex: 0, after: "center" }],
    "physical cell patch report");
  rejects(() => reopened.preview({ cellAlignments: [cellEdit, cellEdit] }), /duplicate cell/);
  rejects(() => reopened.preview({ cellAlignments: [{ ...cellEdit, rowIndex: 8 }] }), /not found/);
  rejects(() => doc.preview({ cellAlignments: [cellEdit] }), /different document snapshot/);
  const cellAfter = await openDocx(cellPreview.toDocx());
  const patchedTable = cellAfter.body()[5];
  check(patchedTable?.kind === "table", "patched table remains inspectable");
  same(cellAfter.preview({ cellAlignments: [{ ...cellEdit, target: patchedTable.anchor }] }).cellAlignmentChanges(),
    [], "unchanged cell alignment omitted");
  const removed = paragraph(reopened, 2).inlineStructure[0];
  check(removed?.kind === "run", "expected a removable run after the insertion point");
  const combined = {
    paragraphInsertions: [{ target: paragraph(reopened, 0).anchor, paragraph: insertedParagraph }],
    cellAlignments: [cellEdit], runRemovals: [removed.anchor],
  };
  const mixed = reopened.preview(combined);
  same(mixed.paragraphInsertions(), [0], "original paragraph insertion site");
  same(mixed.cellAlignmentChanges(), cellPreview.cellAlignmentChanges(), "original table index");
  same(mixed.runRemovals(), [{ bodyIndex: 2, inlineIndex: 0, before: "unset alignment" }], "original run indices");
  const mixedBytes = mixed.toDocx();
  const combinedResult = await openDocx(mixedBytes);
  same(paragraph(combinedResult, 1).text, "inserted paragraph", "mixed paragraph insertion");
  same(paragraph(combinedResult, 3).text, "", "run removed from shifted paragraph");
  const shiftedTable = combinedResult.body()[6];
  check(shiftedTable?.kind === "table", "mixed table moved one slot");
  same(combinedResult.preview({ cellAlignments: [{ ...cellEdit, target: shiftedTable.anchor }] }).cellAlignmentChanges(),
    [], "shifted table cell already has the requested alignment");
  rejects(() => reopened.preview({ ...combined, runText: [{ target: removed.anchor, text: "conflict" }] }),
    /duplicate|conflicting/);
  bytesEqual(reopened.preview(combined).toDocx(), mixedBytes, "retry after conflict");
  same(paragraph(reopened, 2).text, "unset alignment", "failed batch leaves original run intact");
  same(paragraph(doc, 0).alignmentXml, "start", "original alignment is unchanged");
  const noop = doc.preview({ alignments: [{ target: paragraph(doc, 4).anchor, alignment: "right" }] });
  same(noop.changes(), [], "unchanged alignment omitted");
  bytesEqual(noop.toDocx(), doc.preview({}).toDocx(), "unchanged and empty batches encode identically");

  const other = await openDocx(input.base);
  rejects(() => other.inlineAt(firstAnchor), /different document snapshot/);
  rejects(() => doc.preview({ alignments: [{ ...align, target: paragraph(other, 0).anchor }] }), /different document snapshot/);
  rejects(() => doc.preview({ alignments: [align, align] }), /multiple alignment/);
  rejects(() => doc.preview({ tableInsertions: [insert, insert] }), /multiple table/);
  rejects(() => doc.preview({ tableInsertions: [{ ...insert, target: paragraph(other, 0).anchor }] }),
    /different document snapshot/);
  const unsafe = await openDocx(input.unsafe);
  rejects(() => unsafe.preview({ tableInsertions: [{ ...insert, target: paragraph(unsafe, 0).anchor }] }), /range/);
  const ambiguous = await openDocx(input.ambiguous);
  rejects(() => ambiguous.preview({ alignments: [{ ...align, target: paragraph(ambiguous, 0).anchor }] }), /ambiguous/);
  const blocks = doc.preview({ blockEdits: [
    { kind: "keepWithNext", target: start, value: false },
    { kind: "replace", target: unset, paragraph: insertedParagraph },
    { kind: "replaceSection", target: paragraph(doc, 4).anchor, blocks: [insertedParagraph, insertedParagraph, auto] },
  ] });
  same(blocks.blockChanges(), [0, 1, 4], "block edit report");
  const intermediate = await openDocx(blocks.toDocx());
  const remove = { kind: "remove", target: paragraph(intermediate, 5).anchor } as const;
  rejects(() => doc.preview({ blockEdits: [remove] }), /different document snapshot/);
  rejects(() => intermediate.preview({ blockEdits: [remove, remove] }), /conflicting/);
  const final = intermediate.preview({ blockEdits: [remove] });
  same(final.blockChanges(), [5], "retry after rejected batch");
  let tableStructure = bytes;
  const steps: ((target: TableAnchor) => TableStructureEdit)[] = [
    target => ({target, kind: "layout", value: null}), target => ({target, kind: "layout", value: "autofit"}),
    target => ({target, kind: "insertRow", index: 1}), target => ({target, kind: "removeRow", index: 1}),
    target => ({target, kind: "insertColumn", index: 1}), target => ({target, kind: "removeColumn", index: 1}),
    target => ({target, kind: "insertCell", row: 0, cell: 1}), target => ({target, kind: "removeCell", row: 0, cell: 1}),
    target => ({target, kind: "replaceCell", row: 0, cell: 1, blocks: [insertedParagraph, auto]}),
  ];
  for (const step of steps) {
    const source = await openDocx(tableStructure);
    const table = source.body()[5]; check(table?.kind === "table", "structure target");
    const edit = step(table.anchor);
    rejects(() => reopened.preview({tableStructure: [edit]}), /different document snapshot/);
    rejects(() => source.preview({tableStructure: [edit, edit]}), /exclusive|duplicate/);
    tableStructure = source.preview({tableStructure: [edit]}).toDocx();
    if (edit.kind === "layout") {
      const adjusted = (await openDocx(tableStructure)).body()[5];
      check(adjusted.kind === "table" && adjusted.layout === (edit.value ?? undefined), "direct layout");
      same(adjusted.gridWidths, table.gridWidths, "preserved widths");
    }
  }
  return { tableStructure, body: bytes, noop: noop.toDocx(), cell: cellPreview.toDocx(), mixedBody: mixedBytes, blocks: final.toDocx() };
}

export async function headerImageScopesAndEffects(input: Fixtures, { image, floating }: Payloads) {
  const doc = await openDocx(input.base);
  const headers = doc.defaultHeaders();
  const [first, inherited, later, distinct] = headers.map((header) => header.view);
  const firstInline = headers[0].inlineStructure(0)?.[0];
  const inheritedInline = headers[1].inlineStructure(0)?.[0];
  check(firstInline?.kind === "run" && inheritedInline?.kind === "run", "header runs");
  check(firstInline.anchor === inheritedInline.anchor, "header aliases share inline handle");
  const story = doc.stories().find((s) => s.view.partName === first.partName);
  const storyInline = story?.inlineStructure(0)?.[0];
  check(storyInline?.kind === "run" && storyInline.anchor === firstInline.anchor,
    "header and story views share inline handle");
  const distinctInline = headers[3].inlineStructure(0)?.[0];
  check(distinctInline?.kind === "run" && distinctInline.anchor !== firstInline.anchor,
    "distinct physical headers have distinct handles");
  check(first.anchor !== inherited.anchor && first.partName === inherited.partName, "aliases have section-scoped targets");
  const sharedEdit: HeaderImageEdit = { target: inherited.anchor, mode: "shared", image };
  const shared: HeaderImagePreview = doc.previewHeaderImage(sharedEdit);
  const change: HeaderImageChange = shared.change();
  same(change, { sourcePart: first.partName, outputPart: first.partName,
    affectedSections: [0, 1, 2, 3], mode: "shared" }, "default and first/even consumers");
  check(Object.isFrozen(change.affectedSections), "header report array is immutable");
  const sharedBatch = doc.preview({ headerImages: [sharedEdit] });
  same(sharedBatch.headerChanges(), [change], "batch header report matches dedicated report");
  bytesEqual(sharedBatch.toDocx(), shared.toDocx(), "batch and dedicated shared bytes");
  const sharedAfter = (await openDocx(shared.toDocx())).defaultHeaders().map((header) => header.view);
  same(sharedAfter.map((h) => h.partName), [first.partName, first.partName, first.partName, distinct.partName],
    "shared edit does not change defaults");
  same(sharedAfter.map((h) => h.blocks.length), [2, 2, 2, 1], "only the shared part gained a paragraph");

  const localEdit = { ...sharedEdit, mode: "sectionLocal" } as const;
  const local = doc.previewHeaderImage(localEdit);
  same(local.change(), { sourcePart: first.partName, outputPart: local.change().outputPart,
    affectedSections: [1], restoredSection: 2, mode: "sectionLocal" }, "local scope and redirected inheritor");
  check(local.change().outputPart !== first.partName, "local fork gets its own part");
  const localAfter = (await openDocx(local.toDocx())).defaultHeaders().map((header) => header.view);
  same(localAfter.map((h) => [h.partName, h.inherited, h.blocks.length]), [
    [first.partName, false, 1], [local.change().outputPart, false, 2],
    [later.partName, false, 1], [distinct.partName, false, 1],
  ], "only selected default is forked; later explicit restoration");
  const localBatch = doc.preview({ headerImages: [localEdit] });
  same(localBatch.headerChanges(), [local.change()], "batch local report");
  bytesEqual(localBatch.toDocx(), local.toDocx(), "batch and dedicated local bytes");

  const relocated = await openDocx(input.relocated);
  const relocatedTarget = relocated.defaultHeaders()[1].view.anchor;
  same(relocated.previewHeaderImage({ ...sharedEdit, target: relocatedTarget }).change().affectedSections,
    [0, 1, 2, 3], "even-only alias is counted despite a distinct default");
  const relocatedPreview = relocated.previewHeaderImage({
    ...localEdit, target: relocatedTarget,
  });
  same(relocatedPreview.change().sourcePart, "content/headers/source.xml", "relocated source part");
  check(relocatedPreview.change().outputPart.startsWith("content/headers/"), "local fork beside relocated source");
  const drawing = await openDocx(input.drawing);
  rejects(() => drawing.previewHeaderImage({ ...localEdit, target: drawing.defaultHeaders()[1].view.anchor }),
    /cannot be safely copied/);
  rejects(() => doc.previewHeaderImage({ ...sharedEdit, image: floating }), /requires an inline image/);
  rejects(() => relocated.previewHeaderImage(sharedEdit), /different document snapshot/);
  const firstPage = doc.stories().find(({ view }) => view.sectionIndex === 3 && view.kind === "header" && view.variant === "first")?.view;
  check(firstPage?.anchor, "first-page header exposes an edit anchor");
  const firstShared = doc.previewHeaderImage({target: firstPage.anchor, mode: "shared", image});
  const firstLocal = doc.previewHeaderImage({target: firstPage.anchor, mode: "sectionLocal", image});
  same(firstShared.change().affectedSections, [0, 1, 2, 3], "first-page shared aliases");
  same(firstLocal.change().affectedSections, [3], "first-page local scope");
  rejects(() => relocated.previewHeaderImage({target: firstPage.anchor!, mode: "shared", image}), /different document snapshot/);
  const reopenedFirst = (await openDocx(firstLocal.toDocx())).stories().find(
    ({view}) => view.sectionIndex === 3 && view.kind === "header" && view.variant === "first")?.view;
  same(reopenedFirst?.partName, firstLocal.change().outputPart, "first-page fork reopened");
  return {
    shared: shared.toDocx(), local: local.toDocx(), relocated: relocatedPreview.toDocx(),
    firstShared: firstShared.toDocx(), firstLocal: firstLocal.toDocx(),
    reports: { shared: change, local: local.change(), relocated: relocatedPreview.change() },
  };
}

export async function mixedTransactionAtomicityAndRepeatPreview(
  input: Fixtures, { rich, auto, unsupported, image, floating, inline }: Payloads,
) {
  // Return only previews and expected bytes: no source, inspection DTO or anchor is retained here.
  const retained = async () => {
    const doc = await openDocx(input.base);
    const [h0, h1, h2] = doc.defaultHeaders().map((h) => h.view);
    const p0 = paragraph(doc, 0).anchor;
    const alignments = [{ target: p0, alignment: "center" },
      { target: paragraph(doc, 1).anchor, alignment: "right" }] as const;
    const tableInsertions = [{ target: p0, table: rich }, { target: paragraph(doc, 3).anchor, table: auto }];
    const first = { target: h0.anchor, mode: "sectionLocal", image } as const;
    const second = { ...first, target: h1.anchor };
    const shared = { ...first, target: h2.anchor, mode: "shared" } as const;
    const batch: EditBatch = { alignments, tableInsertions, headerImages: [first, second] };
    const a = doc.preview(batch);
    const b = doc.preview({ alignments: [...alignments].reverse(), tableInsertions: [...tableInsertions].reverse(),
      headerImages: [second, first] });
    const expected = a.toDocx();
    bytesEqual(b.toDocx(), expected, "shuffling all inputs produces exact bytes");
    const headers = a.headerChanges();
    same(headers, b.headerChanges(), "shuffling preserves report order");
    same(headers.map((h) => [h.sourcePart, h.affectedSections, h.restoredSection]),
      [[h0.partName, [0], undefined], [h0.partName, [1], 2]], "adjacent locals use original part; last restores");
    check(!Object.hasOwn(headers[0], "restoredSection"), "absent restoration is omitted");
    const reopened = await openDocx(expected);
    same(reopened.defaultHeaders().map((h) => h.view.partName),
      [headers[0].outputPart, headers[1].outputPart, h0.partName, doc.defaultHeaders()[3].view.partName],
      "local forks preserve the original section slots despite table insertion");
    same([paragraph(reopened, 0).alignment, paragraph(reopened, 2).alignment], ["center", "right"], "mixed body edits");
    same([reopened.body()[1].kind, reopened.body()[5].kind], ["table", "table"], "mixed table locations");
    const c = doc.preview({ ...batch, headerImages: [shared] });
    check(c.headerChanges()[0].mode === "shared", "independent shared mixed preview");
    const cExpected = c.toDocx();
    const noEdits = doc.preview({}).toDocx();
    rejects(() => doc.preview({ ...batch, headerImages: [first, shared] }), /shared.+(conflict|excludes|cannot)/i);
    rejects(() => doc.preview({ ...batch, headerImages: [shared, { ...shared, target: h1.anchor }] }),
      /shared.+(conflict|excludes|cannot)/i);
    const relocated = await openDocx(input.relocated);
    const [relocatedFirst, , relocatedExplicit] = relocated.defaultHeaders().map((h) => h.view);
    check(!relocatedExplicit.inherited && relocatedFirst.partName === relocatedExplicit.partName,
      "same physical header has two explicit references");
    rejects(() => relocated.preview({
      headerImages: [{ ...shared, target: relocatedFirst.anchor }, { ...second, target: relocatedExplicit.anchor }],
    }), /same physical part/);
    rejects(() => doc.preview({ ...batch, headerImages: [first, first] }), /multiple header/);
    rejects(() => doc.preview({ ...batch, headerImages: [first, { ...second, image: floating }] }), /requires an inline image/);
    // The Rust transaction stages both headers before it discovers unsupported table content.
    rejects(() => doc.preview({ ...batch, tableInsertions: [{ target: p0, table: unsupported }] }), /row content controls/);
    const foreign = await openDocx(input.base);
    rejects(() => doc.preview({ ...batch, headerImages: [first, { ...second, target: foreign.defaultHeaders()[1].view.anchor }] }),
      /different document snapshot/);
    for (const forged of [{ ...p0 }, structuredClone(p0), Object.create(p0), h1.anchor,
      paragraph(doc, 0).inlineStructure[0]]) {
      rejects(() => doc.preview({ ...batch, alignments: [{ ...alignments[0], target: forged }] } as EditBatch),
        /right type/, "batch.alignments[0].target");
    }
    rejects(() => doc.preview({ tableInsertions: [{ target: p0, table: rich.view }] } as unknown as EditBatch),
      /right type/, "batch.tableInsertions[0].table");
    rejects(() => doc.previewHeaderImage({ ...first, image: inline } as unknown as HeaderImageEdit),
      /right type/, "edit.image");
    rejects(() => doc.previewHeaderImage({ ...first, mode: "local" } as unknown as HeaderImageEdit),
      /unknown HeaderEditMode/, "edit.mode");
    rejects(() => doc.preview({ alignments: [{ target: p0, alignment: "both" }] } as unknown as EditBatch),
      /unknown Alignment/, "batch.alignments[0].alignment");
    rejects(() => doc.preview({ headerImages: null } as unknown as EditBatch), /expected an array/, "batch.headerImages");
    bytesEqual(doc.preview({}).toDocx(), noEdits, "failed transactions expose no staged output");
    bytesEqual(doc.preview(batch).toDocx(), expected, "valid preview works after failures");
    return { a, b, c, expected, cExpected };
  };
  const { a, b, c, expected, cExpected } = await retained();
  a.toDocx().fill(0);
  c.toDocx().fill(255);
  bytesEqual(a.toDocx(), expected, "retained preview re-encodes after output mutation");
  bytesEqual(b.toDocx(), expected, "other retained preview unaffected");
  bytesEqual(c.toDocx(), cExpected, "shared retained preview independently re-encodes");
  check(expected.some((byte, i) => byte !== cExpected[i]), "mixed local and shared previews differ");
  return { mixed: expected, mixedShared: cExpected, mixedReports: [...a.headerChanges()] };
}

async function editControls(fixtures: Fixtures) {
  const controlled = await openDocx(fixtures["control-source"]);
  const controls = controlled.controls();
  same(controls.map(c => c.context), ["block", "inline", "row", "cell", "block", "block"], "contexts");
  check(controls.every(c => c.tag === "repeat" && c.id === undefined) && controls[4].bound, "source metadata");
  const [block, inline, row, cell, bound, unsafe] = controls.map(c => c.anchor);
  const edits = [{target: block, text: " block "}, {target: inline, alias: "caption"},
    {target: row, text: "new row"}, {target: cell, tag: "cell", text: "new cell"}];
  rejects(() => controlled.preview({ controls: [edits[0], {target: inline, text: "no"}] }), /locked/);
  rejects(() => controlled.preview({ controls: [{target: block, tag: "no"}] }), /locked/);
  rejects(() => controlled.preview({ controls: [edits[0], {target: bound, alias: "no"}] }), /XML-bound/);
  rejects(() => controlled.preview({ controls: [edits[0], {target: unsafe, text: "no"}] }), /structure/);
  rejects(() => controlled.preview({ controls: [edits[0], edits[0]] }), /duplicate/);
  const stale = await openDocx(fixtures["control-source"]);
  rejects(() => stale.preview({ controls: edits }), /snapshot/);
  const source = await openDocx(fixtures["control-choice-source"]);
  const [choice] = source.controls();
  const items = [{displayText:"First",value:"1"},{displayText:"Second",value:"2"}];
  same([choice.kind, choice.selected, choice.choices], ["dropDownList","1",items], "drop-down inspection");
  rejects(() => source.previewControlChoice({target:choice.anchor,selected:"absent"}), /unknown/);
  rejects(() => source.previewControlChoice({target:choice.anchor,selected:"1",choices:[items[0],items[0]]}), /unique/);
  rejects(() => controlled.previewControlChoice({target:choice.anchor,selected:"2"}), /snapshot/);
  rejects(() => controlled.previewUnwrapControl(block), /locked/);
  rejects(() => controlled.previewUnwrapControl(bound), /bound/);
  rejects(() => controlled.previewUnwrapControl(inline), /opaque/);
  const selected = await openDocx(source.previewControlChoice({target:choice.anchor,selected:"2"}).toDocx());
  const [second] = selected.controls();
  same([second.selected,second.choices],["2",items],"retain choices");
  let data = selected.previewControlChoice({target:second.anchor, selected:"R",choices:[{displayText:" Revised ",value:"R"}]}).toDocx();
  const contexts = ["block","inline","row","cell"];
  for (const ctx of contexts) {
    const target = await openDocx(data);
    const site = target.controlSites().find(s => s.context === ctx && s.text === ctx)!;
    rejects(() => source.previewWrapControl({target:site.anchor, tag:"bad"}), /snapshot/);
    data = target.previewWrapControl({target:site.anchor, tag:ctx}).toDocx();
  }
  const beforeReplace = await openDocx(data);
  const props = {tag:"inline", text:{kind:"plain",multiLine:false}, id:42} as const;
  rejects(() => beforeReplace.previewReplaceControl({target:beforeReplace.controls().find(c => c.tag === "row")!.anchor,properties:props}), /rich text/);
  data = beforeReplace.previewReplaceControl({target:beforeReplace.controls().find(c => c.tag === "inline")!.anchor,properties:props}).toDocx();
  const replaced = await openDocx(data);
  const plain = replaced.controls().find(c => c.tag === "inline")!;
  same([plain.kind,plain.multiLine,plain.id], ["text","0","42"], "replacement");
  rejects(() => replaced.previewReplaceControl({target:replaced.controls().find(c => c.tag === "row")!.anchor,properties:{id:42}}), /duplicate/);
  const controlWrapped = data;
  for (const ctx of contexts) {
    const target = await openDocx(data);
    const wrap = target.controls().find(s => s.context === ctx && s.tag === ctx)!;
    data = target.previewUnwrapControl(wrap.anchor).toDocx();
  }
  const run = (d: ImportedDocument, p:number, i:number) => {
    const r=paragraph(d,p).inlineStructure[i]; check(r.kind==="run","expected run"); return r;
  };
  const anchor=run(source,0,0).anchor;
  const marked=await openDocx(source.setPairedRange({id:90,bookmark:"Guard",endpoints:[anchor,anchor]}));
  check(!marked.controlSites().some(s=>s.text==="block"),"control site inside bookmark");
  rejects(()=>marked.previewTrackedBold({target:run(marked,0,1).anchor,bold:false,author:"Reviewer"}),/protected/);
  const unmarked=await openDocx(marked.setPairedRange({id:90,bookmark:"Guard"}));
  const proposal=await openDocx(unmarked.previewTrackedBold({target:run(unmarked,0,0).anchor,bold:false,author:"Reviewer"}).toDocx());
  const revised=run(proposal,0,0), other=run(proposal,1,0).anchor;
  check(!proposal.controlSites().some(s=>s.text==="block"),"control site over pending revision");
  rejects(()=>proposal.setPairedRange({id:Number(revised.propertyRevision!.id),bookmark:"Other",endpoints:[other,other]}),/collides/);
  const accepted=await openDocx(proposal.previewRevision({target:revised.anchor,action:"accept"}).toDocx());
  const reviewedSite=accepted.controlSites().find(s=>s.context==="block" && s.text==="block")!;
  const guardedWorkflow=accepted.previewWrapControl({target:reviewedSite.anchor,tag:"reviewed"}).toDocx();
  const rich = await openDocx(fixtures["rich-control-source"]);
  const stories = rich.storyControls();
  same(stories.map(c => c.ownerPart).sort(), ["word/comments.xml","word/endnotes.xml","word/footer1.xml","word/footnotes.xml","word/header1.xml"],"physical story controls");
  same(stories.filter(c => c.entryIndex !== undefined).map(c => c.entryId).sort(),["0","1","1"],"entry identities");
  rejects(() => rich.previewUnwrapControl(stories[0].anchor),/read-only/);
  const site = (ctx:string,label:string) => rich.controlSites().find(s => s.context===ctx && s.text===label)!.anchor;
  const wrap = (ctx:string,first:string,last:string,tag:string) => ({kind:"wrap" as const,target:site(ctx,first),last:site(ctx,last),tag});
  const [targetBlock,targetInline,locked]=rich.controls();
  const [a,b,adjacent] = await Promise.all(["A","B","adjacent"].map(s => resolveComponent(text(s))));
  const picture = await resolveComponent({kind:"image",data:fixtures.image});
  const caption = await resolveComponent({kind:"text",text:"picture:"});
  check(a && b && adjacent && picture && caption,"rich payloads");
  const first = wrap("block","range start","range end","group");
  const wrappers = [first,wrap("inline","one","two","runs"),
    {kind:"replaceBlocks" as const,target:targetBlock.anchor,blocks:[a,b]},
    {kind:"replaceInlines" as const,target:targetInline.anchor,inlines:[caption,picture]}];
  const fieldIndex = rich.body().findIndex(p=>p.kind==="paragraph" && p.text.startsWith("mixed-field left"));
  const fieldPara = paragraph(rich,fieldIndex);
  const fields = [{target:fieldPara.anchor,inlineIndex:1,op:"patch",property:"dirty",value:true}] as const;
  const pairedRanges = [{id:91,bookmark:"MixedControl",endpoints:[run(rich,fieldIndex,0).anchor,run(rich,fieldIndex,2).anchor]}] as const;
  rejects(()=>rich.preview({wrappers:[first,{kind:"replaceBlocks",target:locked.anchor,blocks:[a]}]}),/locked/);
  rejects(()=>rich.preview({wrappers,alignments:[{target:paragraph(rich,1).anchor,alignment:"center"}]}),/conflicting/);
  rejects(()=>rich.preview({wrappers,pairedRanges:[{id:92,bookmark:"Crossed",endpoints:[run(rich,1,0).anchor,run(rich,3,0).anchor]}]}),/conflicting/);
  const mixed = rich.preview({wrappers,fields,pairedRanges,paragraphInsertions:[{target:paragraph(rich,0).anchor,paragraph:adjacent}],
    inlineEdits:[{kind:"insertAfter",target:run(rich,0,0).anchor,inline:picture},
      {kind:"patchFormat",target:run(rich,fieldIndex,0).anchor,format:{size:13.5}}],
    headerImages:[{target:rich.defaultHeaders()[0].view.anchor,mode:"shared",image:picture.view.image}]}).toDocx();
  const promoted = await openDocx(mixed);
  const protectedIndex = promoted.body().findIndex(p=>p.kind==="paragraph" && p.text.startsWith("mixed-field left"));
  rejects(()=>promoted.previewTrackedBold({target:run(promoted,protectedIndex,1).anchor,bold:false,author:"Reviewer"}),/protected/);
  const richUnwrapped = promoted.preview({wrappers:promoted.controls().filter(c=>["group","runs"].includes(c.tag??""))
    .map(c=>({kind:"unwrap",target:c.anchor}))}).toDocx();
  return {guardedWorkflow, richControls:mixed, richUnwrapped, controlWrapped, controlUnwrapped:data, controlEdits:controlled.preview({ controls: edits }).toDocx()};
}

async function fieldsAndRanges(bytes:Uint8Array) {
  let d=await openDocx(bytes);
  const field=await resolveComponent({kind:"field",instruction:{kind:"page"},children:[{kind:"text",text:"new cache"}],properties:{form:"complex"}});
  check(field,"field resolved");
  const old=paragraph(d,0).anchor;
  d=await openDocx(d.replaceField({target:old,inlineIndex:0,field}));
  rejects(()=>d.patchField({target:old,inlineIndex:0,property:"dirty",value:true}),/snapshot/);
  d=await openDocx(d.patchField({target:paragraph(d,0).anchor,inlineIndex:0,property:"instruction",value:" NUMPAGES "}));
  same(d.fieldAt({target:paragraph(d,0).anchor,inlineIndex:0}),{complex:true,inlineCount:5,instruction:" NUMPAGES "},"inspected complex field");
  const at=(p:number,i:number)=>{
    const n=paragraph(d,p).inlineStructure[i];
    check(n.kind==="run" || n.kind==="hyperlink","range endpoint");return n.anchor;
  };
  d=await openDocx(d.preview({inlineEdits:[{kind:"hyperlinkTooltip",target:at(2,0),value:"hover"}]}).toDocx());
  const inspected=paragraph(d,2).inlineStructure[0];
  check(inspected.kind==="hyperlink" && inspected.tooltip==="hover","inspected tooltip");
  rejects(()=>d.setPairedRange({id:0,endpoints:[at(3,0),at(2,0)]}),/reversed/);
  d=await openDocx(d.setPairedRange({id:0,endpoints:[at(2,0),at(3,0)]}));
  same(d.bodyRangeMarkers().map(m=>[m.kind,m.bodyIndex,m.inlineIndex,m.id]),[["commentRangeStart",2,0,"0"],["commentRangeEnd",3,1,"0"],["commentReference",3,2,"0"]],"physical comment markers");
  const removed=await openDocx(d.setPairedRange({id:0}));
  check(paragraph(removed,2).inlineStructure.length===1 && paragraph(removed,3).inlineStructure.length===1 && removed.entryStories().length===1,"paired removal preserves comment definition");
  return d.setPairedRange({id:7,bookmark:"Crossing",endpoints:[at(1,0),at(2,1)]});
}
async function mixedFields(bytes: Uint8Array) {
  const d = await openDocx(bytes);
  const at = (p: number, i: number) => {
    const n = paragraph(d,p).inlineStructure[i];
    check(n.kind === "run" || n.kind === "hyperlink", "original inline target");
    return n.anchor;
  };
  const payload = await resolveComponent({kind:"paragraph", runs:[
    {kind:"hyperlink", target:{kind:"external",url:"https://example.invalid/cache"}, children:[{kind:"text",text:"remote"}]},
    {kind:"hyperlink", target:{kind:"bookmark",name:"BatchMark"}, children:[{kind:"text",text:"jump"}]},
  ]});
  check(payload, "cache payload");
  const target = paragraph(d,0).anchor, crossing = paragraph(d,4).anchor;
  const info = d.fieldAt({target:crossing, inlineIndex:1});
  same([info.inlineCount,info.instruction,info.lockedXml],[6," PAGE ","1"],"cross-paragraph field metadata");
  const fields: NonNullable<EditBatch["fields"]> = [
    {target:crossing,inlineIndex:1,op:"cache",children:payload.view.runs},
    {target:crossing,inlineIndex:1,op:"patch",property:"dirty",value:false},
    {target,inlineIndex:0,op:"patch",property:"dirty",value:true},
    {target,inlineIndex:0,op:"patch",property:"instruction",value:" NUMPAGES "},
  ];
  const batch: EditBatch = {fields,
    pairedRanges:[
      {id:0,endpoints:[at(2,0),at(3,0)]},
      {id:7,bookmark:"BatchMark",endpoints:[at(1,1),at(2,0)]},
    ],
    inlineEdits:[{kind:"hyperlinkHistory",target:at(2,0),value:false},{kind:"hyperlinkTooltip",target:at(2,0),value:"Batch tooltip"}],
  };
  const stale = await openDocx(bytes);
  rejects(() => stale.preview(batch), /snapshot/);
  rejects(() => d.preview({...batch, fields:[...fields,fields[1]]}), /duplicate field property/);
  rejects(() => d.preview({...batch, inlineEdits:[...batch.inlineEdits!,batch.inlineEdits![0]]}), /duplicate/);
  rejects(() => d.preview({...batch, runRemovals:[at(5,0)]}), /conflicting/);
  const out = d.preview(batch).toDocx();
  bytesEqual(d.preview({...batch, fields:[...fields].reverse(),pairedRanges:[...batch.pairedRanges!].reverse()}).toDocx(),out,"mixed batch order");
  return out;
}

async function editLinkedNumbering(fixtures: Fixtures) {
  const source = await openDocx(fixtures["numbering-linked"]);
  const catalog = source.numberingCatalog();
  const owner = catalog.abstracts.find(a => a.abstractId === 710)!;
  const alias = catalog.abstracts.find(a => a.abstractId === 711)!;
  const concrete = catalog.instances.find(n => n.numId === 712)!;
  same(alias, {abstractId:711, numStyleLink:"FixtureList", levels:[]}, "physical inherited abstract");
  same(concrete.styleIds, ["FixtureList"], "direct instance ownership");
  const level = owner.levels[0];
  same(level, concrete.levelOverrides[0], "direct abstract and concrete level fields");
  check(!level.hasOpaqueContent && level.start === 1 && level.restart === 0 && level.suffix === "nothing" &&
    level.isLegal === false && level.paragraphStyle === "Heading1" && level.labelFormat?.size === 12.5,
  "typed original numbering level");
  same(level.paragraphFormat?.lineHeight, {kind:"exact",value:10}, "typed original line height");
  const replace = {kind:"replaceAbstract", abstractId:710, levels:[{
    level:0, start:5, format:"ordinal", text:"%1)", restart:0, isLegal:false,
    suffix:"space", alignment:"start", paragraphStyle:"Heading 2",
    labelFormat:{bold:false, size:12.5, underline:"double", color:{kind:"theme", name:"accent2", tint:16}},
    paragraphFormat:{alignment:"center", firstLineIndent:-9, lineHeight:{kind:"exact",value:11},
      tabStops:[{position:12,alignment:"right",leader:"dot"}]},
  }]} as const;
  const resources = (doc: ImportedDocument): NonNullable<EditBatch["resources"]> => [
    replace, {kind:"paragraphNumbering", target:paragraph(doc,0).anchor, value:{id:713,level:0}},
    {kind:"documentDefault", field:"trackRevisions",value:false},
    {kind:"metadata", field:"comments", value:"Numbering fixture review"},
  ];
  const output = source.preview({resources:resources(source)}).toDocx();
  const result = await openDocx(output);
  same(result.numberingCatalog().instances.find(i => i.numId === 712), concrete, "ownership and overrides preserved");
  same(result.numberingCatalog().abstracts.find(a => a.abstractId === 711), alias, "alias preserved");
  bytesEqual(result.preview({resources:resources(result)}).toDocx(),result.preview({}).toDocx(),"repeat edit");
  rejects(() => result.preview({resources:resources(source)}), /snapshot/);
  rejects(() => result.preview({resources:[{kind:"relinkInstance",numId:712,abstractId:0}]}), /owning instance/);
  rejects(() => result.preview({resources:[{kind:"removeInstance",numId:712}]}), /references/);
  rejects(() => result.preview({resources:[replace,replace]}), /conflicting/);
  const dangling = await openDocx(fixtures["numbering-dangling"]);
  rejects(() => dangling.preview({resources:[replace]}), /nonreciprocal/);
  const opaque = await openDocx(fixtures["numbering-opaque"]);
  check(opaque.numberingCatalog().abstracts.find(a => a.abstractId === 710)?.levels[0].hasOpaqueContent, "opaque label");
  rejects(() => opaque.preview({resources:[replace]}), /unmodeled/);
  const mixed = await openDocx(fixtures["linked-mixed-source"]);
  const [, removed, retained] = mixed.body();
  check(removed.kind === "table" && retained.kind === "table", "linked mixed fixture tables");
  const site = {target:retained.anchor, rowIndex:0, cellIndex:0, blockIndex:0};
  const value = {id:713, level:0};
  const mixedResources = [...resources(mixed),
    {kind:"storyParagraphNumbering", target:mixed.cellParagraphAnchor(site), value} as const];
  const target = paragraph(mixed,0).inlineStructure[0];
  check(target.kind === "run", "linked mixed fixture run");
  const batch: EditBatch = {
    resources:mixedResources,
    inlineEdits:[{kind:"patchFormat", target:target.anchor, format:{bold:true}}],
    tableStructure:[{target:removed.anchor, kind:"removeTable"}],
  };
  rejects(() => mixed.preview({...batch, tableStructure:[{target:retained.anchor, kind:"removeTable"}]}), /conflicting cell paragraph/);
  rejects(() => mixed.preview({...batch, resources:[...mixedResources,{kind:"removeInstance",numId:712}]}), /references/);
  const linkedMixed = mixed.preview(batch).toDocx();
  bytesEqual(mixed.preview({...batch,resources:[...mixedResources].reverse()}).toDocx(), linkedMixed, "mixed resources order");
  const reopened = await openDocx(linkedMixed);
  rejects(() => reopened.preview(batch), /snapshot/);
  const table = reopened.body()[1];
  check(table.kind === "table" && reopened.body().length === 2, "original table removed");
  same(reopened.storyParagraphNumbering(reopened.cellParagraphAnchor({...site,target:table.anchor})), value, "retained cell numbering");
  return {linkedNumbering: output, linkedMixed};
}

async function editPhysicalResources(source: Uint8Array) {
  const owner = "word/footer1.xml";
  const original = await openDocx(source);
  const site = {ownerPart: owner, blockIndex: 0};
  const sourceNumber = original.storyParagraphAnchor(site);
  const staged = original.preview({
    styleEdits: [
      {op:"add", definition:{kind:"table", name:"Owner Table Style"}},
      {op:"add", definition:{kind:"numbering", name:"Owner Numbering Style", numberingId:773}},
    ],
    resources: [
      {kind:"addAbstract", abstractId:772, levels:[{level:0, start:1, format:"decimal", text:"%1."}]},
      {kind:"addInstance", numId:773, abstractId:772},
      {kind:"storyParagraphNumbering", target:sourceNumber, value:{id:773, level:0}},
    ],
  }).toDocx();
  const numbered = await openDocx(staged);
  const table = numbered.partTables(owner)[0];
  const donor = await resolveComponent({kind:"table", properties:{style:"Owner Table Style"}, rows:[
    {kind:"tableRow", children:[{kind:"tableCell", children:[{kind:"paragraph",text:"Donor text must not move"}]}]},
  ]});
  check(donor, "resolved physical style donor");
  const properties = [{target:table.anchor, kind:"patchProperty", field:"style", source:donor}] as const;
  rejects(() => numbered.editPartTables({ownerPart:"word/document.xml", tableStructure:properties}), /owner mismatch/);
  rejects(() => numbered.storyParagraphNumbering(sourceNumber), /snapshot/);
  const tablesEdited = numbered.editPartTables({ownerPart:owner, tableStructure:properties});
  const preLayout = await openDocx(tablesEdited);
  const section = preLayout.sections()[0].anchor;
  rejects(() => preLayout.previewLayout([{target:section, field:"borderRight", value:null}]), /opaque/);
  const result = preLayout.previewLayout([
    {target:section, field:"marginLeft", value:1440},
    {target:section, field:"borderTop", value:{size:12,color:"123456"}},
  ]).toDocx();
  const reopened = await openDocx(result);
  same(reopened.storyParagraphNumbering(reopened.storyParagraphAnchor(site)), {id:773,level:0}, "numbering survives physical table and layout edits");
  same(reopened.partTables(owner)[0].properties.style?.val, "OwnerTableStyle", "owned table style");
  rejects(() => reopened.preview({resources:[{kind:"removeInstance",numId:773}]}), /references/);
  rejects(() => reopened.preview({styleEdits:[{op:"remove",target:reopened.styleAnchor("OwnerTableStyle")}]}), /used|referenc/);
  return result;
}

export async function run(fixtures: Fixtures) {
  const physicalResources = await editPhysicalResources(fixtures["physical-resources-source"]);
  let physicalTables:Uint8Array=fixtures["physical-table-source"];
  for (const [owner,depth] of [[undefined,1],["word/footer1.xml",1],["word/comments.xml",0]] as const) {
    const source=await openDocx(physicalTables);
    const nodes=source.partTables(owner);
    same(nodes.map(t=>t.depth),depth===1?[0,1]:[0],"physical table depths");
    const t=nodes[depth];
    check(t.anchor===source.partTables(t.partName)[depth].anchor,"stable physical table handle");
    if(depth===0) same(t.entryId,"0","comment identity");
    const op:TableStructureEdit=owner===undefined?{target:t.anchor,kind:"insertRow",index:1}:
      depth===1?{target:t.anchor,kind:"layout",value:"fixed"}:{target:t.anchor,kind:"patchProperty",column:0,field:"width",source:null};
    rejects(()=>source.preview({tableStructure:[op]}),/physical table anchor/);
    rejects(()=>source.editPartTables({ownerPart:"word/styles.xml",tableStructure:[op]}),/owner mismatch/);
    if(depth===1) rejects(()=>source.editPartTables({ownerPart:t.partName,tableStructure:[op,{target:nodes[0].anchor,kind:"insertRow",index:1}]}),/overlapping/);
    const other=await openDocx(physicalTables);
    rejects(()=>other.editPartTables({ownerPart:t.partName,tableStructure:[op]}),/different document snapshot/);
    physicalTables=source.editPartTables({ownerPart:t.partName,tableStructure:[op]});
    if(owner==="word/footer1.xml"){
      const linked=await resolveComponent({kind:"paragraph",runs:[{kind:"hyperlink",target:{kind:"external",url:"https://example.invalid/physical-cell"},children:[{kind:"text",text:"Footer link"}]}]});
      check(linked,"resolved linked cell paragraph");
      const doc=await openDocx(physicalTables), table=doc.partTables(owner)[1];
      physicalTables=doc.editPartTables({ownerPart:owner,tableStructure:[{target:table.anchor,kind:"replaceCell",row:0,cell:0,blocks:[linked]}]});
    }
  }
  const linked = await editLinkedNumbering(fixtures);
  const merged = await openDocx(fixtures["table-layout"]);
  const physical = merged.body()[0];
  check(physical.kind === "table" && physical.layout === "fixed", "merged table layout");
  same(physical.gridWidths, [2880, 2880, 2880], "explicit grid widths in twips");
  for (const [index, row] of physical.children.entries()) {
    check(row.kind === "row" && row.children.length === 2, "physical merged row");
    const [wide, plain] = row.children;
    check(wide.kind === "cell" && plain.kind === "cell", "physical cells");
    same([wide.gridSpan, wide.verticalMerge], [2, index ? "continue" : "restart"], "merged interval");
    check(plain.gridSpan === undefined && plain.verticalMerge === undefined, "unset direct properties");
  }
  const geometry = await openDocx(fixtures["layout-source"]);
  const [firstSection, finalSection] = geometry.sections();
  check(geometry.body()[firstSection.bodyStart].kind === "table" &&
    finalSection.bodyStart === finalSection.bodyEnd, "section anchor coverage");
  const par = paragraph(geometry, 1);
  const layoutChanges: import("rocx-docx").LayoutEdit[] = [
    {target:par.anchor,field:"spaceAfter",value:180},{target:par.anchor,field:"alignment",value:null},
    {target:par.anchor,field:"heading",value:2},{target:par.anchor,field:"widowControl",value:false},
    {target:par.anchor,field:"firstLineIndent",value:-240},
    {target:par.anchor,field:"tabStops",value:[{position:720,alignment:"right",leader:"dot"}]},
    {target:firstSection.anchor,field:"pageWidth",value:16000},{target:firstSection.anchor,field:"marginTop",value:-220},
    {target:firstSection.anchor,field:"columnCount",value:2},{target:firstSection.anchor,field:"borderTop",value:{color:"223344",size:8}},
    {target:finalSection.anchor,field:"gridPitch",value:360},{target:finalSection.anchor,field:"titlePage",value:false},
  ];
  rejects(() => geometry.previewLayout([...layoutChanges,layoutChanges[0]]), /duplicate/);
  const layout = geometry.previewLayout(layoutChanges).toDocx();
  const layouts = await openDocx(layout);
  rejects(() => layouts.previewLayout([{target: firstSection.anchor, field: "pageWidth", value: 16000}]), /snapshot/);
  check(layouts.sections()[0].layout.columnCount === 2 && layouts.sections()[1].layout.titlePage === false &&
    paragraph(layouts,1).layout.firstLineIndent === -240 && paragraph(layouts,1).layout.heading === 2 &&
    par.layout.firstLineIndent === 72, "layout readback");
  const splitEdit = {kind:"splitSection",target:firstSection.anchor,offset:1} as const;
  rejects(() => geometry.preview({blockEdits:[{...splitEdit,offset:99}]}), /outside section/);
  rejects(() => geometry.preview({blockEdits:[splitEdit,splitEdit]}), /conflicting edits/);
  rejects(() => geometry.preview({blockEdits:[{kind:"mergeSection",target:finalSection.anchor}]}), /final section/);
  const split = geometry.preview({blockEdits:[splitEdit]});
  same(split.blockChanges(), [1], "original split gap");
  const sectionSplit = split.toDocx();
  const divided = await openDocx(sectionSplit);
  rejects(() => divided.preview({blockEdits:[splitEdit]}), /snapshot/);
  same(divided.sections().map(s => [s.bodyStart,s.bodyEnd]), [[0,2],[2,4],[4,4]], "split section ranges");
  const sectionMerge = divided.preview({blockEdits:[
    {kind:"mergeSection",target:divided.sections()[0].anchor}]}).toDocx();
  same((await openDocx(sectionMerge)).sections().map(s => [s.bodyStart,s.bodyEnd]), [[0,3],[3,3]], "merged ranges");
  const sharedReplacement = await resolveComponent({kind:"paragraph",text:"Shared story replacement"});
  check(sharedReplacement !== undefined, "resolved story paragraph");
  const originalHeader = geometry.defaultHeaders()[1].view;
  const storyEdit = {target:originalHeader.anchor, mode:"shared", index:0, remove:1, blocks:[sharedReplacement]} as const;
  rejects(() => divided.editStoryBlocks(storyEdit), /snapshot/);
  rejects(() => geometry.editStoryBlocks({...storyEdit,index:2}), /out of bounds/);
  const storyShared = geometry.editStoryBlocks(storyEdit);
  const sharedHeaders = (await openDocx(storyShared)).defaultHeaders();
  check(sharedHeaders.length === 2 && sharedHeaders.every(s => s.view.partName === originalHeader.partName),
    "shared edit retains aliases");
  let formatOwners = fixtures["format-owners-source"];
  for (const label of ["cell","header","footer"] as const) {
    const source = await openDocx(formatOwners);
    let structure;
    let ownerPart: string | undefined;
    if (label === "cell") {
      const t = source.body()[0]; check(t.kind === "table","cell table");
      const row=t.children[0]; check(row.kind === "row","cell row");
      const cell=row.children[0]; check(cell.kind === "cell","physical cell");
      const p=cell.blocks[0]; check(p.kind === "paragraph","cell paragraph"); structure=p.inlineStructure;
    } else {
      const story=source.stories().find(s=>s.view.kind===label && s.view.sectionIndex===1 && s.view.variant==="default");
      check(story?.view.inherited,"shared inherited owner");
      ownerPart=story.view.partName; structure=story.inlineStructure(0);
    }
    const link=structure?.[0]; check(link?.kind==="hyperlink","owner link");
    const r=link.children[0]; check(r.kind==="run","hyperlink run");
    const inlineEdits=[{kind:"patchFormat",target:r.anchor,format:{size:13.5}}] as const;
    rejects(()=>source.editRunFormat({ownerPart:"word/unrelated.xml",inlineEdits}),/owner mismatch/);
    formatOwners=source.editRunFormat({ownerPart,inlineEdits});
    const reopened=await openDocx(formatOwners);
    rejects(()=>reopened.editRunFormat({ownerPart,inlineEdits}),/snapshot/);
  }
  const fieldBatch = await mixedFields(fixtures["field-batch-source"]);
  const catalog = await openDocx(fixtures["styles-source"]);
  const listTarget = paragraph(catalog, 0).anchor;
  const numberingEdits = catalog.preview({resources: [
    {kind: "addAbstract", abstractId: 90, levels: [{level: 0, start: 1, format: "decimal", text: "%1."}]},
    {kind: "addInstance", numId: 91, abstractId: 90},
    {kind: "paragraphNumbering", target: listTarget, value: {id: 91, level: 0}},
  ]}).toDocx();
  const numbers = await openDocx(numberingEdits);
  const numbered = paragraph(numbers, 0).anchor;
  const styleOwnedList = catalog.preview({styleEdits:[{op:"add",definition:{kind:"numbering",name:"Owned List",numberingId:91}}],
    resources:[{kind:"addInstance",numId:91,abstractId:90}, {kind:"addAbstract",abstractId:90,levels:[{level:0,start:1,format:"decimal",text:"%1."}]},
      {kind:"instanceStart",numId:91,level:0,value:6}]}).toDocx();
  const owned = await openDocx(styleOwnedList);
  check(!owned.paragraphNumbering(paragraph(owned,0).anchor) && owned.styles()?.styles.some(s=>s.id==="OwnedList"),"only style still owns list");
  rejects(()=>owned.preview({resources:[{kind:"removeInstance",numId:91}]}), /references/);
  rejects(() => numbers.paragraphNumbering(listTarget), /snapshot/);
  rejects(() => numbers.preview({resources: [{kind: "removeInstance", numId: 91}]}), /references/);
  same(numbers.paragraphNumbering(numbered), {id: 91, level: 0}, "direct reference");
  const decimal = {level: 0, start: 1, format: "decimal", text: "%1."};
  bytesEqual(numbers.preview({resources: [
    {kind:"replaceAbstract", abstractId:90, levels:[decimal]},
    {kind:"replaceInstance", definition:{id:91, abstractId:90}},
    {kind:"paragraphNumbering", target:numbered, value:{id:91,level:0}},
  ]}).toDocx(), numbers.preview({}).toDocx(), "equivalent modeled numbering leaves all bytes alone");
  rejects(() => numbers.preview({resources: [
    {kind:"replaceAbstract", abstractId:90, levels:[decimal]},
    {kind:"abstractLevel", abstractId:90, level:0, value:decimal},
  ]}), /conflicting/);
  rejects(() => numbers.preview({resources: [
    {kind:"abstractLevel", abstractId:2, level:0, value:decimal},
  ]}), /unmodeled|style-linked/);
  const removed = await openDocx(numbers.preview({resources: [
    {kind: "removeAbstract", abstractId: 90}, {kind: "removeInstance", numId: 91},
    {kind: "paragraphNumbering", target: numbered, value: null},
  ]}).toDocx());
  check(!removed.numberingInstances().some(n => n.numId === 91), "removed unused numbering instance");
  const active = catalog.styleAnchor("MemoActive");
  const batch: EditBatch = { styleEdits: [
    { op: "add", definition: { kind: "paragraph", name: "Memo Added", baseStyle: "Memo Active" } },
    { op: "replace", target: catalog.styleAnchor("MemoReplace"), definition: {kind: "paragraph", name: "Memo Replace", bold: true} },
    { op: "remove", target: catalog.styleAnchor("MemoDrop") },
    { op: "field", target: catalog.styleAnchor("Heading1"), field: "next", value: "MemoAdded" },
    { op: "region", target: catalog.styleAnchor("TableGrid"), region: "nwCell", format: {bold: true, background: [10,20,30]} },
    { op: "field", target: catalog.styleAnchor("LightShading"), region: "firstRow", field: "shd.fill", value: "BADACE" },
    { op: "field", target: catalog.styleAnchor("LightShading"), region: "firstRow", field: "spacing.after", value: "180" },
    { op: "add", definition: {kind: "numbering", name: "Memo List", numberingId: 1} },
    { op: "patch", target: active, italic: true },
  ] };
  rejects(() => catalog.preview({styleEdits: [...batch.styleEdits!, {op: "remove", target: active}]}), /duplicate/);
  rejects(() => catalog.preview({styleEdits: [{op: "remove", target: active}]}), /references/);
  const styleEdits = catalog.preview(batch).toDocx();
  const reopened = await openDocx(styleEdits);
  const missing = await openDocx(fixtures["styles-missing"]);
  const styleCreate = missing.preview({styleEdits:[{op:"add",definition:{kind:"paragraph",name:"First Style"}}]}).toDocx();
  check((await openDocx(styleCreate)).styles()?.styles[0].id === "FirstStyle" && !missing.styles(), "create new style catalog");
  const replacement=catalog.styleAnchor("MemoReplace");
  rejects(() => reopened.preview({styleEdits:[{op:"retarget", target:active, replacement}]}), /snapshot/);
  const styleRetarget=catalog.preview({styleEdits:[{op:"retarget", target:active, replacement}]}).toDocx();
  check(!(await openDocx(styleRetarget)).styles()?.styles.some(s=>s.id==="MemoActive"),"migrated style");
  check(reopened.styles()?.styles.find(s => s.id === "Heading1")?.nextStyle === "MemoAdded", "changed next reference");
  check(reopened.styles()?.styles.find(s => s.id === "TableGrid")?.propertyXml.some(x => x.includes("nwCell") && x.includes("0A141E")), "conditional format");
  rejects(() => catalog.preview({styleEdits: [{op:"field",target:active,field:"basedOn",value:"MemoActive"}]}), /cycle/);
  rejects(() => reopened.preview({styleEdits: [{op:"region",target:active,region:"firstRow",format:null}]}), /snapshot/);
  rejects(() => reopened.preview({styleEdits: [{op: "patch", target: active, bold: true}]}), /different document snapshot/);
  check(reopened.styles()?.styles.find(s => s.id === "MemoAdded")?.basedOn === "MemoActive", "new style inheritance");
  const resolved = await payloads(fixtures.image);
  const drop = merged.body()[1];
  check(drop.kind === "table", "second table for removal");
  const styledTable = await resolveComponent({
    kind: "table", properties: {style: "Staged Table"},
    rows: [{kind: "tableRow", children: [{kind: "tableCell", children: [{
      kind: "paragraph", runs: [{kind: "hyperlink",
        target: {kind: "external", url: "https://example.invalid/staged-table"},
        children: [{kind: "text", text: "staged link"}]}],
    }]}]}],
  });
  check(styledTable, "resolved styled table");
  const afterTables = paragraph(merged, 2).anchor;
  const stagedBatch: EditBatch = {
    tableStructure: [{target: physical.anchor, kind: "replaceNode", source: styledTable},
      {target: drop.anchor, kind: "removeTable"}],
    styleEdits: [{op: "add", definition: {kind: "table", name: "Staged Table"}}],
    resources: [
      {kind: "addAbstract", abstractId: 90, levels: [{level: 0, start: 1, format: "decimal", text: "%1."}]},
      {kind: "addInstance", numId: 91, abstractId: 90},
      {kind: "paragraphNumbering", target: afterTables, value: {id: 91, level: 0}},
      {kind: "customProperty", name: "Staged", value: true},
    ],
  };
  rejects(() => merged.preview({...stagedBatch,
    resources: [...stagedBatch.resources!, {kind: "removeInstance", numId: 1}]}), /references/);
  const structuralResources = merged.preview(stagedBatch).toDocx();
  bytesEqual(merged.preview(stagedBatch).toDocx(), structuralResources, "repeat staged transaction");
  check(merged.paragraphNumbering(afterTables) === undefined, "original numbering unchanged");
  const staged = await openDocx(structuralResources);
  check(staged.body().length === 2 && staged.customProperty("Staged") === true, "removal and custom part");
  const stagedTable = staged.body()[0];
  check(stagedTable.kind === "table" && stagedTable.properties.style.val === "StagedTable", "staged style applied");
  rejects(() => staged.paragraphNumbering(afterTables), /snapshot/);
  same(staged.paragraphNumbering(paragraph(staged, 1).anchor), {id: 91, level: 0}, "numbering after table removal");
  const single = await resolveComponent({kind: "table", properties: {alignment:"center"},
    rows: [{kind:"tableRow", properties:{repeatHeader:false}, children:[{
      kind:"tableCell", properties:{margins:{top:4.5}}, children:[text("cell")]}]}]});
  check(single, "resolved single cell");
  let tableNodes = merged.preview({
    alignments:[{target:paragraph(merged,2).anchor,alignment:"right"}],
    tableStructure:[{target:physical.anchor,kind:"replaceNode",source:resolved.auto},{target:drop.anchor,kind:"removeTable"}]
  }).toDocx();
  const steps: ((target:TableAnchor)=>TableStructureEdit[])[] = [
    target=>[{target,kind:"replaceNode",row:0,source:resolved.auto}],
    target=>[{target,kind:"replaceNode",row:0,cell:1,source:single}],
    target=>[{target,kind:"patchProperty",field:"alignment",source:single},
      {target,kind:"patchProperty",field:"repeatHeader",row:0,source:single},
      {target,kind:"patchProperty",field:"margin.top",row:0,cell:0,source:single}],
  ];
  for (const step of steps) {
    const doc = await openDocx(tableNodes), target=doc.body()[0];
    check(target.kind==="table", "reopened table");
    const ops=step(target.anchor);
    rejects(()=>merged.preview({tableStructure:ops}),/different document snapshot/);
    rejects(()=>doc.preview({tableStructure:[...ops,ops[0]]}),/duplicate|exclusive/);
    tableNodes=doc.preview({tableStructure:ops}).toDocx();
  }
  const result=(await openDocx(tableNodes)).body()[0];
  check(result.kind==="table" && result.properties.alignment.val==="center","copied alignment");
  const row=result.children[0];
  check(row.kind==="row" && row.properties.repeatHeader.val==="0","explicit false");
  const padded=row.children[0];
  check(padded.kind==="cell" && padded.properties["margin.top"].w==="90","top padding in twips");
  const doc = await openDocx(fixtures.base);
  const first = paragraph(doc, 0).inlineStructure[0];
  check(first?.kind === "run", "expected removable run");
  const removal = doc.preview({ runRemovals: [first.anchor] });
  same(removal.runRemovals(), [{ bodyIndex: 0, inlineIndex: 0, before: "Source bold" }], "removal report");
  rejects(() => doc.preview({ runRemovals: [first.anchor, first.anchor] }), /duplicate|conflicting/);
  rejects(() => doc.preview({ runRemovals: [first.anchor], runText: [{ target: first.anchor, text: "x" }] }), /duplicate|conflicting/);
  const other = await openDocx(fixtures.base);
  rejects(() => other.preview({ runRemovals: [first.anchor] }), /different document snapshot/);
  const ranged = await openDocx(fixtures["range-source"]);
  const [a, b, c] = paragraph(ranged, 1).inlineStructure;
  const heading = paragraph(ranged, 0).inlineStructure[0];
  check(a.kind === "run" && b.kind === "run" && c.kind === "run" && heading.kind === "run", "format targets");
  const runFormatting = ranged.preview({inlineEdits: [
    {kind: "setToggle", target: heading.anchor, property: "bold", value: false},
    {kind: "setToggle", target: a.anchor, property: "hidden", value: true},
    {kind: "setToggle", target: b.anchor, property: "strike", value: true},
    {kind: "setToggle", target: c.anchor, property: "italic", value: null},
    {kind: "patchFormat", target: b.anchor, format: {style:"Strong",font:"Cambria",
      fontEastAsia:"Yu Mincho",fontComplexScript:"Amiri",size:12.5,sizeComplexScript:14,
      underline:"double",color:{kind:"theme",name:"accent2",tint:150},superscript:true,allCaps:false,
      smallCaps:true,snapToGrid:false,boldComplexScript:true,italicComplexScript:false,rtl:true,
      complexScript:true,language:{latin:"fr-CA",eastAsia:"ja-JP"}}, clear:["languageBidi"]},
  ]}).toDocx();
  const [x, y, z] = paragraph(await openDocx(runFormatting), 1).inlineStructure;
  check(x.kind === "run" && x.bold && x.hidden && y.kind === "run" && y.strike &&
    y.hasOpaqueFormatting && z.kind === "run" && z.italic === undefined, "reopened direct run formatting");
  same(y.format, {style:"Strong",font:"Cambria",fontEastAsia:"Yu Mincho",fontComplexScript:"Amiri",
    size:12.5,sizeComplexScript:14,underline:"double",color:{kind:"theme",name:"accent2",tint:150},
    superscript:true,allCaps:false,smallCaps:true,snapToGrid:false,boldComplexScript:true,
    italicComplexScript:false,rtl:true,complexScript:true,language:{latin:"fr-CA",eastAsia:"ja-JP"},strike:true}, "rich direct formatting");
  rejects(() => ranged.preview({inlineEdits:[{kind:"patchFormat",target:b.anchor,format:{bold:true}},
    {kind:"setBold",target:b.anchor,bold:false}]}), /duplicate|conflicting/);
  const selection = {target: paragraph(ranged, 1).anchor, start: 1, end: 6, text: " 🐈 "};
  const point = {target: selection.target, position: 3, text: "➡"};
  rejects(() => ranged.preview({textInsertions: [point, point]}), /overlapping/);
  rejects(() => doc.preview({textInsertions: [point]}), /different document snapshot/);
  rejects(() => ranged.preview({textInsertions: [point], textRanges: [selection]}), /overlapping/);
  const points = ranged.preview({textInsertions: [point, {...point, position: 7, text: "!"},
    {target: paragraph(ranged, ranged.body().length - 1).anchor, position: 0, text: " Empty paragraph "}]});
  same(points.runTextChanges().map(c => c.after), ["➡é", "cd!", " Empty paragraph "], "point ownership");
  rejects(() => ranged.preview({textRanges: [selection, selection]}), /overlapping/);
  rejects(() => doc.preview({textRanges: [selection]}), /different document snapshot/);
  rejects(() => doc.preview({textRanges: [{...selection, target: paragraph(doc, 0).anchor}]}), /plain direct body/);
  same(ranged.preview({textRanges: [selection]}).runTextChanges().map(c => c.after), ["a 🐈 ", "", "d"], "scalar ranges retain run containers");
  const ordinary: EditBatch = {
    styleEdits: [{op:"add", definition:{kind:"numbering",name:"Batch List",numberingId:702}}],
    textRanges: [{target: paragraph(doc, 1).anchor, start: 0, end: 1, text: "X"}],
    blockEdits: [{kind: "keepWithNext", target: paragraph(doc, 4).anchor, value: true},
      {kind: "paragraphFlag", target: paragraph(doc, 4).anchor, flag: "pageBreakBefore", value: false},
      {kind: "sectionFlag", target: paragraph(doc, 4).anchor, flag: "titlePage", value: true},
      {kind: "sectionType", target: paragraph(doc, 0).anchor, value: "continuous"}],
    resources: [{kind: "documentDefault", field: "tabStops", value:[{positionTwips:720, alignment:"right", leader:"dot"}]},
      {kind: "coreTitle", value: "Combined editor"}, {kind:"metadata",field:"subject",value:"Batch resources"},
      {kind:"documentDefault",field:"bold",value:false}, {kind:"addInstance",numId:702,abstractId:701},
      {kind:"addAbstract",abstractId:701,levels:[{level:0,start:1,format:"decimal",text:"%1."}]}],
  };
  const combined = doc.preview(ordinary).toDocx();
  const combinedDoc = await openDocx(combined);
  check(combinedDoc.metadataField("subject") === "Batch resources" && combinedDoc.documentDefaults().bold === false,"mixed properties");
  rejects(() => combinedDoc.preview({resources:[{kind:"removeInstance",numId:702}]}),/references/);
  rejects(() => doc.preview({...ordinary,resources:[...ordinary.resources!,{kind:"metadata",field:"title",value:null}]}),/duplicate/);
  same((await openDocx(combined)).documentDefaults().tabStops,
    [{positionTwips:720, alignment:"right", leader:"dot"}], "direct tab stop readback");
  const changedProperties = await openDocx(combined);
  check(paragraph(changedProperties, 4).flags.pageBreakBefore === false && changedProperties.sections()[1].flags.titlePage &&
    changedProperties.sections()[0].sectionType === "continuous", "direct paragraph and section properties");
  rejects(() => changedProperties.preview({blockEdits: ordinary.blockEdits}), /different document snapshot/);
  rejects(() => doc.preview({blockEdits: [{kind: "sectionType", target: paragraph(doc, 1).anchor, value: null}]}),
    /first paragraph/);
  rejects(() => doc.preview({...ordinary, textRanges: [selection]}),
    /different document snapshot/);
  bytesEqual(doc.preview(ordinary).toDocx(), combined, "mixed retry after stale anchor");
  check(paragraph(doc, 0).text.startsWith("Source bold"), "source unchanged");
  const second = paragraph(doc, 1).inlineStructure[0];
  const fourth = paragraph(doc, 4).inlineStructure[0];
  check(second.kind === "run" && fourth.kind === "run", "inline targets");
  const payload = await resolveComponent({kind: "paragraph", runs: [
    {kind: "break", breakType: "line"}, {kind: "hyperlink", target: {kind: "external", url: "https://example.invalid/inline"}, children: [{kind: "text", text: "editable link"}]},
  ]});
  check(payload, "inline declarations resolved");
  const inlineEdits: NonNullable<EditBatch["inlineEdits"]> = [
    { kind: "insertAfter", target: fourth.anchor, inline: payload.view.runs[0] },
    { kind: "setToggle", target: first.anchor, property: "bold", value: null },
    { kind: "replace", target: second.anchor, inline: payload.view.runs[1] },
  ];
  const inline = doc.preview({inlineEdits});
  const cleared = paragraph(await openDocx(inline.toDocx()), 0).inlineStructure[0];
  check(first.kind === "run" && first.bold === true && !first.hasOpaqueFormatting &&
    cleared.kind === "run" && cleared.bold === undefined, "direct bold clear and readback");
  const italic = doc.preview({inlineEdits: [{kind: "setToggle", target: first.anchor, property: "italic", value: false}]});
  const explicit = paragraph(await openDocx(italic.toDocx()), 0).inlineStructure[0];
  check(explicit.kind === "run" && explicit.bold === true && explicit.italic === false, "explicit false and retained bold");
  same(inline.inlineChanges(), [[0,0],[1,0],[4,0]], "inline change sites");
  rejects(() => other.preview({inlineEdits}), /different document snapshot/);
  rejects(() => doc.preview({inlineEdits, runRemovals: [first.anchor]}), /conflicting/);
  bytesEqual(doc.preview({inlineEdits}).toDocx(), inline.toDocx(), "inline retry");
  const meta = {author: "A & B", date: "2024-02-29T12:34:56Z"};
  const blockRevisions: Record<string,Uint8Array> = {};
  let current = doc;
  for (const label of ["Insert","Delete"]) {
    const edit = label === "Insert" ? {kind:"insertBefore" as const, text:" proposed "} : {kind:"delete" as const};
    const tracked = current.previewTrackedParagraph({target:paragraph(current,1).anchor,...edit,...meta}).toDocx();
    blockRevisions["para"+label] = tracked;
    const reopened = await openDocx(tracked), p = paragraph(reopened,1);
    same([p.markRevision?.kind,p.markRevision?.author,p.markRevision?.date,p.text],
      [label==="Insert"?"insertion":"deletion",meta.author,meta.date,""],"paragraph mark and projection");
    rejects(()=>current.previewParagraphRevision({target:p.anchor,action:"reject"}), /different document snapshot/);
    for(const action of ["accept","reject"] as const){
      const bytes=reopened.previewParagraphRevision({target:p.anchor,action}).toDocx();
      blockRevisions["para"+label+(action==="accept"?"Accepted":"Rejected")] = bytes;
      if(action==="accept") current=await openDocx(bytes);
    }
  }
  const boldChange = doc.previewTrackedBold({target:first.anchor, bold:false, ...meta}).toDocx();
  const formatted = await openDocx(boldChange);
  const formattedRun = paragraph(formatted, 0).inlineStructure[0];
  check(formattedRun.kind === "run" && !!formattedRun.propertyRevision?.id, "run property revision");
  same([formattedRun.propertyRevision.author, formattedRun.propertyRevision.date], [meta.author, meta.date], "property revision metadata");
  rejects(() => formatted.previewTrackedBold({target:first.anchor, bold:true, ...meta}), /different document snapshot/);
  rejects(() => formatted.previewTrackedBold({target:formattedRun.anchor, bold:true, ...meta}), /supported formatting/);
  const boldAccepted = formatted.previewRevision({target:formattedRun.anchor, action:"accept"}).toDocx();
  const boldRejected = formatted.previewRevision({target:formattedRun.anchor, action:"reject"}).toDocx();
  const tracked = doc.previewTrackedText({target:first.anchor, kind:"replace", text:" Revised ", ...meta}).toDocx();
  const changed = await openDocx(tracked);
  const [deleted, added] = paragraph(changed,0).inlineStructure;
  check(deleted.kind === "revision" && deleted.revisionKind === "deletion" && added.kind === "revision" && added.revisionKind === "insertion", "tracked replacement wrappers");
  same([added.author,added.date, paragraph(changed,0).text], [meta.author,meta.date,""], "revision metadata and flat projection");
  rejects(() => doc.previewRevision({target:added.anchor, action:"reject"}), /different document snapshot/);
  const reviewed = changed.previewRevision({target:added.anchor, action:"accept"}).toDocx();
  same(paragraph(await openDocx(reviewed),0).text," Revised ","accepted insertion");
  const moved = doc.previewTrackedMove({target:first.anchor, after:second.anchor, name:"Move1", ...meta}).toDocx();
  const pair = await openDocx(moved);
  const source = paragraph(pair,0).inlineStructure[1];
  const dest = paragraph(pair,1).inlineStructure[2];
  check(source.kind === "revision" && dest.kind === "revision" && source.revisionKind === "moveSource" && dest.revisionKind === "moveDestination", "paired move anchors");
  rejects(() => pair.previewRevision({target:source.anchor,action:"accept"}), /range|both move wrappers/);
  const moveAccepted = pair.previewRevision({target:source.anchor,paired:dest.anchor,action:"accept"}).toDocx();
  return {
    tracked, reviewed, moved, moveAccepted, combined, styleEdits, styleCreate, styleRetarget,
    textCopy: await textCopyFixture(fixtures["text-copy-source"]),
    ...await guardedFormatFixtures(fixtures["guarded-format-source"]),
    runFormatting, numberingEdits, styleOwnedList, ...linked, tableNodes, physicalTables, layout,
    sectionSplit, sectionMerge, storyShared, structuralResources, physicalResources, inline: inline.toDocx(),
    boldChange, boldAccepted, boldRejected,
    ...blockRevisions,
    formatOwners,
    fieldsRanges: await fieldsAndRanges(fixtures["paired-source"]),
    fieldBatch,
    range: ranged.preview({textRanges: [selection]}).toDocx(),
    points: points.toDocx(),
    removal: removal.toDocx(),
    ...await editControls(fixtures),
    ...await alignmentAndTablePreviewAndPreservation(fixtures, resolved),
    ...await headerImageScopesAndEffects(fixtures, resolved),
    ...await mixedTransactionAtomicityAndRepeatPreview(fixtures, resolved),
  };
}

// Compile only. Check public inputs and output types without letting invalid calls execute.
export function rejectedTypes(doc: ImportedDocument, p: ImportedParagraph, header: HeaderImageEdit, table: ResolvedTable) {
  const keep: boolean | undefined = doc.documentDefaults().keepWithNext;
  doc.preview({resources: [{kind: "documentDefault", field: "keepWithNext", value: keep ?? null}]});
  // @ts-expect-error numeric settings require a number
  doc.preview({resources: [{kind: "documentDefault", field: "footnoteStart", value: "3"}]});
  // @ts-expect-error source tags and IDs are not physical control anchors
  doc.preview({ controls: [{ target: "repeat", tag: "new" }] });
  for (const {abstractId, level} of doc.abstractStarts()) {
    doc.preview({resources: [{kind: "abstractStart", abstractId, level, value: null}]});
  }
  // @ts-expect-error omitting the value is not a request to clear a title
  doc.preview({resources: [{kind: "coreTitle"}]});
  for (const e of doc.entryStories()) {
    const id: string = e.id;
    for (const block of e.blocks) {
      if (block.kind !== "paragraph") continue;
      for (const node of block.inlineStructure) {
        if (node.kind === "run") {
          doc.inlineAt(node.anchor);
          const bytes: Uint8Array = doc.editEntryInlines({
            ownerPart: e.partName, inlineEdits: [{kind: "setBold", target: node.anchor, bold: true}],
          });
          const first = node.items[0];
          if (first?.kind === "footnoteReference" || first?.kind === "endnoteReference") {
            const lexical: string = first.id;
            doc.editEntry({ownerPart:e.partName,id:lexical,kind:"replaceParagraph",index:0,value:"Updated"});
          }
          doc.editNoteReference({ownerPart:e.partName,target:node.anchor,kind:"create",id:47,text:"Review"});
          // @ts-expect-error a note creation requires definition text
          doc.editNoteReference({ownerPart:e.partName,target:node.anchor,kind:"create",id:47});
          // @ts-expect-error decimal entry IDs are metadata, not inline anchors
          doc.editEntryInlines({ownerPart: e.partName, inlineEdits: [{kind: "setBold", target: id, bold: true}]});
        }
      }
    }
  }
  const run = p.inlineStructure[0];
  if (run?.kind === "run") {
    // @ts-expect-error tracked deletion has no insertion text
    doc.previewTrackedText({target: run.anchor, kind: "delete", author: "Ada", text: "lost"});
    // @ts-expect-error review requires an inline anchor from inspection
    doc.previewRevision({target: p.anchor, action: "reject"});
    const text: string = doc.preview({runText: [{target: run.anchor, text: "New"}]}).runTextChanges()[0].after;
    const before: string = doc.preview({runRemovals: [run.anchor]}).runRemovals()[0].before;
  }
  // @ts-expect-error text edits target runs, not whole paragraphs
  doc.preview({runText: [{target: p.anchor, text: "New"}]});
  // @ts-expect-error header anchors are not body paragraph anchors
  doc.preview({ tableInsertions: [{ target: header.target, table }] });
  // @ts-expect-error cloned records cannot stand in for header anchors
  doc.previewHeaderImage({ ...header, target: {} });
  // @ts-expect-error resolved views are not owning handles
  doc.preview({ tableInsertions: [{ target: p.anchor, table: table.view }] });
  // @ts-expect-error Word XML values are not JS alignment variants
  doc.preview({ alignments: [{ target: p.anchor, alignment: "both" }] });
  // @ts-expect-error edit report collections are readonly
  doc.preview({}).changes().push({ bodyIndex: 0, after: "left" });
  // @ts-expect-error dedicated preview is not a batch preview
  doc.previewHeaderImage(header).headerChanges();
}
