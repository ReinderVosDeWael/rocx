import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { test } from "node:test";

const [glue, fontPath, fixturePath] = process.argv.slice(2);
const glueUrl = pathToFileURL(resolve(glue));
const wasm = await import(glueUrl);
const font = await readFile(fontPath);
const fixture = JSON.parse(await readFile(fixturePath, "utf8"));
await wasm.default({ module_or_path: await readFile(new URL("./rocx_bg.wasm", glueUrl)) });

test("line numbers match native geometry, SVG, previews and rejection diagnostics", async () => {
  for (const native of fixture.lineNumbers) {
    const bytes = await readFile(new URL(
      `../../crates/rocx-layout/tests/fixtures/physical-line-numbering-${native.name}.docx`, import.meta.url));
    const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
    const opened = session.openSizedSectionPages(bytes);
    const geometry = opened.geometry();
    try {
      checkPhysical(geometry, native.snapshot, 1);
      for (const [page, labels] of native.labels.entries()) {
        assert.deepEqual(geometry.pageLineNumbers(page), labels);
        const svg = session.paintPageSvg(geometry, page);
        assert.equal(svg, native.svg[page]);
        assert.deepEqual([...svg.matchAll(/<g data-line-number="(\d+)" fill="black">\n<use /g)]
          .map(([, number]) => Number(number)), labels.map(label => label.number));
        for (const label of labels) {
          assert.equal(geometry.hitTest(page, label.x, label.baseline), undefined);
          assert.equal(label.x + label.advance, geometry.pageMetrics(page).spec.left - 768);
        }
      }
      assert.equal(geometry.pageLineNumbers(geometry.pageCount), undefined);
      const caret = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
      assert.deepEqual([...opened.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      for (const [text, message] of native.unsupported ?? []) {
        const preview = opened.previewReplace({ paragraph: 2, offset: 0 }, { paragraph: 2, offset: 2 }, text);
        assert.throws(() => session.openSizedSectionPages(preview), { message });
      }
    } finally {
      geometry.free();
      opened.free();
      session.free();
    }
  }
});

test("native parity for physical page border paint, guards and bound preview bytes", async () => {
  const input = (suffix) => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-page-borders${suffix}.docx`, import.meta.url));
  const bytes = await input("");
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const native = fixture.borders;
  try {
    for (const [suffix, message] of native.rejected) {
      const rejected = await input(suffix);
      assert.throws(() => session.openSizedSectionPages(rejected), { message });
    }
    const opened = session.openSizedSectionPages(bytes);
    const geometry = opened.geometry();
    try {
      checkPhysical(geometry, native.snapshot, 1);
      assert.deepEqual(native.paint.map((_, page) => geometry.pageBorders(page)), native.paint);
      assert.equal(geometry.pageBorders(geometry.pageCount), undefined);
      assert.equal(geometry.hitTest(0, 270, 400), undefined);
      const caret = geometry.caretBox({ paragraph: 4, offset: 2 }, "downstream");
      assert.deepEqual([...opened.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
    } finally {
      geometry.free();
      opened.free();
    }
  } finally {
    session.free();
  }
});

test("pinned locked control matches native geometry, switches and preview bytes", async () => {
  const fixtures = "../../crates/rocx-layout/tests/fixtures/";
  const book = await readFile(new URL("../../crates/rocx-layout/tests/fonts/DejaVuSans-subset.ttf", import.meta.url));
  const bold = await readFile(new URL("../../crates/rocx-layout/tests/fonts/DejaVuSans-Bold-subset.ttf", import.meta.url));
  const read = name => readFile(new URL(`${fixtures}physical-${name}.docx`, import.meta.url));
  const expected = fixture.lockedWeight;
  assert.throws(() => wasm.ExperimentalLayoutSession.withWeightPair(bold, book), { message: expected.badPair });
  const session = wasm.ExperimentalLayoutSession.withWeightPair(book, bold);
  try {
    for (const [i, name] of [
      "regular", "off", "bold", "narrow", "terminal", "final-text", "tracked-text", "moved-text",
      "spaced-text", "metadata-text", "english-text", "theme-text",
    ].entries()) {
      const ref = expected.cases[i];
      const source = session.openWeightPairSectionPages(await read(`locked-weight-${name}`));
      const g = source.geometry();
      try {
        assert.equal(g.paragraphFontSlot(0), ref.slot ?? undefined);
        assert.equal(g.pageCount, ref.rows.length);
        assert.deepEqual(g.reuse, {
          shapedHits: ref.reuse.shaped_hits, lineHits: ref.reuse.line_hits, pageHits: ref.reuse.page_hits,
        });
        for (const [page, rows] of ref.rows.entries()) {
          const packed = g.page(page);
          assert.deepEqual([...packed.rows], rows.flatMap(([r]) =>
            [r.paragraph, r.line, r.x, r.top, r.baseline, r.bottom]));
          assert.deepEqual(unpack(packed), rows.map(([r, geometry]) =>
            ({ paragraph: r.paragraph, line: r.line, geometry })));
        }
        const p = offset => ({ paragraph: 0, offset });
        for (const [offset, affinity, caret, hit] of ref.probes) {
          assert.deepEqual(g.caretBox(p(offset), affinity), caret);
          const { paragraph, offset: actual } = g.hitTest(caret.page, caret.x, caret.top);
          assert.deepEqual([paragraph, actual], hit);
        }
        const end = p(ref.controlEnd);
        assert.deepEqual(g.selectionRects(end, p(2)), ref.regions);
        assert.throws(() => source.previewReplace(p(2), end, "!"), { message: ref.readOnly });
        if (ref.revision !== null) {
          const r = g.caretBox({ paragraph: 1, offset: 6 }, "downstream");
          assert.deepEqual(r, ref.revision.caret);
          const { paragraph, offset } = g.hitTest(r.page, r.x, r.top);
          assert.deepEqual([paragraph, offset], ref.revision.hit);
          assert.throws(() => source.previewInsert(r.page, r.x, r.top, "!"), { message: ref.revision.error });
        }
        const c = g.caretBox({ paragraph: ref.editParagraph, offset: 2 }, "downstream");
        assert.deepEqual([...source.previewInsert(c.page, c.x, c.top, "!")], ref.preview);
      } finally {
        g.free();
        source.free();
      }
    }
    const missing = await read("inline-locked-text-control-bold");
    assert.throws(() => session.openWeightPairSectionPages(missing), { message: expected.missingFamily });
    const wrong = await read("locked-weight-theme-wrong-face");
    assert.throws(() => session.openWeightPairSectionPages(wrong), { message: expected.wrongTheme });
  } finally {
    session.free();
  }
});

test("direct format revisions match native current weight, hits and edit protection", async () => {
  const read = path => readFile(new URL(`../../crates/rocx-layout/tests/${path}`, import.meta.url));
  const book = await read("fonts/DejaVuSans-subset.ttf");
  const bold = await read("fonts/DejaVuSans-Bold-subset.ttf");
  const session = wasm.ExperimentalLayoutSession.withWeightPair(book, bold);
  const plain = new wasm.ExperimentalLayoutSession(book, 768);
  const p = offset => ({ paragraph: 1, offset });
  try {
    for (const [i, weight] of ["regular", "bold"].entries()) {
      const docx = await read(`fixtures/physical-format-revision-${weight}-tracked.docx`);
      const ref = fixture.formatRevision.cases[i];
      assert.throws(() => plain.openWeightPairFormatRevisionPages(docx),
        { message: fixture.formatRevision.plainError });
      const opened = session.openWeightPairFormatRevisionPages(docx);
      const g = opened.geometry();
      try {
        assert.equal(g.pageCount, ref.rows.length);
        for (const [page, rows] of ref.rows.entries()) {
          const packed = g.page(page);
          assert.deepEqual([...packed.rows], rows.flatMap(([r]) =>
            [r.paragraph, r.line, r.x, r.top, r.baseline, r.bottom]));
          assert.deepEqual(unpack(packed), rows.map(([r, geometry]) =>
            ({ paragraph: r.paragraph, line: r.line, geometry })));
        }
        const caret = g.caretBox(p(6), "downstream");
        assert.deepEqual(caret, ref.caret);
        const hit = g.hitTest(caret.page, caret.x, caret.top);
        assert.deepEqual([hit.paragraph, hit.offset], ref.hit);
        assert.deepEqual(g.selectionRects(p(4), p(15)), ref.selection);
        assert.throws(() => opened.previewReplace(p(4), p(15), "!"), { message: ref.readOnly });
        const neighbor = g.caretBox({ paragraph: 2, offset: 2 }, "downstream");
        assert.deepEqual([...opened.previewInsert(neighbor.page, neighbor.x, neighbor.top, "!")], ref.preview);
      } finally {
        g.free();
        opened.free();
      }
    }
  } finally {
    session.free();
    plain.free();
  }
});

test("pinned weighted table matches native cell geometry, body hits and preview bytes", async () => {
  const read = path => readFile(new URL(`../../crates/rocx-layout/tests/${path}`, import.meta.url));
  const book = await read("fonts/DejaVuSans-subset.ttf");
  const bold = await read("fonts/DejaVuSans-Bold-subset.ttf");
  const open = name => read(`fixtures/physical-weight-cell-${name}.docx`);
  const expected = fixture.weightedTable;
  const session = wasm.ExperimentalLayoutSession.withWeightPair(book, bold);
  const plain = new wasm.ExperimentalLayoutSession(book, 768);
  try {
    for (const [i, name] of ["regular", "off", "bold", "centered", "look", "direct-margins", "inherited-margins",
      "kept-rows", "omitted-rows", "next-page", "stories", "spaced-kept", "english", "theme",
      "header-spacing-plain", "header-spacing-spaced"].entries()) {
      const bytes = await open(name);
      const ref = expected.cases[i];
      const source = session.openWeightPairTablePages(bytes);
      const g = source.geometry();
      try {
        assert.equal(g.pageCount, ref.tables.length);
        assert.deepEqual(ref.tables.map((_, page) => g.pageTableRows(page)), ref.tables);
        assert.deepEqual(g.reuse, {
          shapedHits: ref.reuse.shaped_hits, lineHits: ref.reuse.line_hits, pageHits: ref.reuse.page_hits,
        });
        assert.equal(g.hitTest(...ref.cellProbe), undefined);
        assert.deepEqual(ref.pages.map((_, page) => g.pageMetrics(page).spec.width), ref.pages);
        for (const [page, pair] of ref.stories.entries()) {
          for (const [index, kind] of ["header", "footer"].entries()) {
            const wanted = pair[index];
            const story = g.pageStory(page, kind);
            if (wanted === null) assert.equal(story, undefined);
            else {
              assert.equal(story.partName, wanted.partName);
              assert.equal(story.inherited, wanted.inherited);
              assert.deepEqual([...story.geometry.rows], wanted.rows.flatMap(r =>
                [r.paragraph, r.line, r.x, r.top, r.baseline, r.bottom]));
              assert.equal(g.hitTest(page, ...wanted.probe), undefined);
            }
          }
        }
        const caret = g.caretBox({ paragraph: ref.neighborParagraph, offset: 2 }, "downstream");
        assert.deepEqual(caret, ref.neighbor);
        const first = g.caretBox({ paragraph: 0, offset: 2 }, "downstream");
        assert.deepEqual(first, ref.first);
        assert.deepEqual(g.hitPosition(first.page, first.x, first.top)?.point, { paragraph: 0, offset: 2 });
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], ref.preview);
      } finally {
        g.free();
        source.free();
      }
    }
    const bytes = await open("bold");
    assert.throws(() => plain.openWeightPairTablePages(bytes), { message: expected.plainError });
    assert.throws(() => session.openSizedSectionPages(bytes), { message: expected.legacyError });
    const wrongFace = await open("stories-wrong-face");
    assert.throws(() => session.openWeightPairTablePages(wrongFace), { message: expected.storyFaceError });
    const splitSpacing = await open("spaced-omitted");
    assert.throws(() => session.openWeightPairTablePages(splitSpacing), { message: expected.splitSpacingError });
    const wrongTheme = await open("theme-wrong-face");
    assert.throws(() => session.openWeightPairTablePages(wrongTheme), { message: expected.themeError });
    for (const [index, mode] of ["narrow", "footer"].entries()) {
      const invalid = await open(`header-spacing-${mode}`);
      assert.throws(() => session.openWeightPairTablePages(invalid), { message: expected.headerSpacingErrors[index] });
    }
  } finally {
    session.free();
    plain.free();
  }
});

function unpack(page) {
  assert.ok(page.lines instanceof Uint32Array);
  assert.ok(page.glyphs instanceof Uint32Array);
  assert.ok(page.glyphSizes instanceof Int32Array);
  assert.ok(page.glyphSlots instanceof Uint8Array);
  assert.ok(page.lineSizes instanceof Int32Array);
  assert.ok(page.carets instanceof Uint32Array);
  let expectedGlyph = 0;
  let expectedCaret = 0;
  const rows = [];
  for (let i = 0; i < page.lines.length; i += 9) {
    const [paragraph, line, start, end, width, glyphStart, glyphCount, caretStart, caretCount] =
      page.lines.subarray(i, i + 9);
    assert.equal(glyphStart, expectedGlyph);
    assert.equal(caretStart, expectedCaret);
    expectedGlyph += glyphCount;
    expectedCaret += caretCount;
    const glyphs = [];
    for (let index = glyphStart; index < expectedGlyph; index++) {
      const [id, x, y, advance, cluster] = page.glyphs.subarray(index * 5, index * 5 + 5);
      glyphs.push({
        id, x: x | 0, y: y | 0, advance: advance | 0, cluster,
        font_size: page.glyphSizes[index], font_slot: page.glyphSlots[index],
      });
    }
    const carets = [];
    for (let index = caretStart; index < expectedCaret; index++) {
      const [offset, x] = page.carets.subarray(index * 2, index * 2 + 2);
      carets.push({ offset, x: x | 0 });
    }
    rows.push({
      paragraph, line,
      geometry: { start, end, width: width | 0, glyphs, carets, font_size: page.lineSizes[i / 9] },
    });
  }
  assert.equal(page.glyphs.length, expectedGlyph * 5);
  assert.equal(page.glyphSizes.length, expectedGlyph);
  assert.equal(page.glyphSlots.length, expectedGlyph);
  assert.equal(page.lineSizes.length, rows.length);
  assert.equal(page.carets.length, expectedCaret * 2);
  return rows;
}

test("native parity for pages, scalar hits, and reuse across revisions", () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const snapshots = fixture.revisions.map(({ input }) =>
    session.layout(input, fixture.width, fixture.linesPerPage));
  session.free(); // Snapshots need neither the live session nor its cache.
  try {
    for (const [i, snapshot] of snapshots.entries()) {
      const { snapshot: native, hits } = fixture.revisions[i];
      const revision = i + 1;
      assert.equal(snapshot.revision, revision);
      assert.equal(snapshot.pageCount, native.pages.length);
      assert.ok(snapshot.pageCount > 1);
      assert.deepEqual(snapshot.reuse, {
        shapedHits: native.reuse.shaped_hits,
        lineHits: native.reuse.line_hits,
        pageHits: native.reuse.page_hits,
      });
      for (const [pageIndex, expected] of native.pages.entries()) {
        const page = snapshot.page(pageIndex);
        assert.equal(page.revision, revision);
        assert.equal(page.index, pageIndex);
        assert.equal("rows" in page, false);
        assert.deepEqual(unpack(page), expected.lines.map(({ paragraph, line }) =>
          ({ paragraph, line, geometry: native.paragraphs[paragraph][line] })));
      }
      for (const [page, row, x, expected] of hits) {
        assert.deepEqual(snapshot.hitRow(page, row, x), expected === null
          ? undefined : { revision, paragraph: expected[0], offset: expected[1] });
      }
    }
    assert.ok(snapshots[1].reuse.lineHits > 0);
    assert.ok(snapshots[1].reuse.pageHits > 0);
  } finally {
    for (const snapshot of snapshots) snapshot.free();
  }
});

function checkPhysical(snapshot, native, revision) {
  assert.equal(snapshot.revision, revision);
  assert.equal(snapshot.pageCount, native.rows.length);
  assert.deepEqual(snapshot.reuse, {
    shapedHits: native.layout.reuse.shaped_hits,
    lineHits: native.layout.reuse.line_hits,
    pageHits: native.layout.reuse.page_hits,
  });
  for (const [index, rows] of native.rows.entries()) {
    const page = snapshot.page(index);
    assert.equal(page.revision, revision);
    assert.equal(page.index, index);
    assert.ok(page.rows instanceof Int32Array);
    assert.deepEqual([...page.rows], rows.flatMap(({ paragraph, line, x, top, baseline, bottom }) =>
      [paragraph, line, x, top, baseline, bottom]));
    assert.deepEqual(unpack(page), rows.map(({ paragraph, line }) =>
      ({ paragraph, line, geometry: native.layout.paragraphs[paragraph][line] })));
  }
  for (const [page, x, y, expected] of native.hits) {
    assert.deepEqual(snapshot.hitTest(page, x, y), expected === null
      ? undefined : { revision, paragraph: expected[0], offset: expected[1] });
  }
  for (const [point, affinity, expected] of native.carets) {
    assert.deepEqual(snapshot.caretBox(point, affinity), expected ?? undefined);
  }
  for (const [anchor, focus, expected] of native.selections) {
    assert.deepEqual(snapshot.selectionRects(anchor, focus), expected ?? undefined);
  }
}

function checkNavigation(snapshot, native) {
  let position = snapshot.hitPosition(...native.at);
  const id = position.snapshotId;
  assert.ok(Number.isInteger(id) && id > 0);
  const check = (actual, expected) => assert.deepEqual(actual, expected === null
    ? undefined : { ...expected, revision: snapshot.revision, snapshotId: id });
  check(position, native.initial);
  const positions = [position];
  for (const [direction, expected] of native.moves) {
    position = snapshot.moveCaret(position, direction);
    check(position, expected);
    positions.push(position);
  }
  return positions;
}

test("physical exact fit and one-unit margin reflow match native geometry, hits, selections, and reuse", () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const snapshots = fixture.physical.map(({ input, spec }) => session.layoutPages(input, spec));
  session.free();
  try {
    for (const [i, snapshot] of snapshots.entries()) {
      checkPhysical(snapshot, fixture.physical[i].snapshot, i + 1);
    }

    const [exact, exactWarm, tight, tightWarm] = snapshots;
    const [exactSpec, tightSpec] = [fixture.physical[0].spec, fixture.physical[2].spec];
    assert.deepEqual(tightSpec, { ...exactSpec, bottom: exactSpec.bottom + 1 });
    const exactRows = exact.page(0).rows;
    assert.equal(exactRows.length, 12); // Two six-word rows fit exactly.
    assert.equal(exactRows.at(-1), exactSpec.height - exactSpec.bottom);
    assert.equal(tight.page(0).rows.length, 6);
    assert.deepEqual([...tight.page(1).rows.slice(0, 2)], [...exactRows.slice(6, 8)]);
    assert.equal(exact.reuse.pageHits, 0);
    assert.equal(exactWarm.reuse.pageHits, exact.pageCount);
    assert.equal(tight.reuse.lineHits, fixture.physical[2].input.length);
    assert.equal(tight.reuse.pageHits, 0);
    assert.equal(tightWarm.reuse.pageHits, tight.pageCount);

    // A wrap boundary can select different rows (and pages) by affinity.
    const point = { paragraph: exactRows[0], offset: exact.page(0).lines[3] };
    const upstream = tight.caretBox(point, "upstream");
    const downstream = tight.caretBox(point, "downstream");
    assert.equal(upstream.page, 0);
    assert.equal(downstream.page, 1);
    const hit = tight.hitTest(upstream.page, upstream.x, upstream.top);
    assert.deepEqual(hit, { ...point, revision: tight.revision });
    const tail = fixture.physical[2].input.length - 1;
    const end = { paragraph: tail, offset: 2 };
    const selection = tight.selectionRects(point, end);
    assert.ok(selection.some((rect) => rect.page > 0));
    assert.deepEqual(tight.selectionRects(end, point), selection);
    assert.deepEqual(tight.selectionRects(end, end), []);
  } finally {
    for (const snapshot of snapshots) snapshot.free();
  }
});

test("plain DOCX section projects to the same input and physical layout as native", async () => {
  const docx = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/split-runs.docx", import.meta.url));
  const section = wasm.plainSection(docx);
  const { snapshot: native, ...expected } = fixture.imported;
  assert.deepEqual(section, expected);
  assert.deepEqual(section.paragraphs, ["hello", "hello"]);
  assert.throws(() => wasm.plainSection(new Uint8Array()), Error);

  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const snapshot = session.layoutPages(section.paragraphs, section.spec);
  try {
    checkPhysical(snapshot, native, 1);
  } finally {
    snapshot.free();
    session.free();
  }
});

test("opened DOCX previews match native bytes and stay bound to the original revision", async () => {
  const docx = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/physical-plain.docx", import.meta.url));
  const native = fixture.opened;
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const handles = new Set([session]);
  const dispose = (handle) => {
    handle.free();
    handles.delete(handle);
  };
  const open = (bytes) => {
    const handle = session.openPages(bytes);
    handles.add(handle);
    return handle;
  };
  const geometry = (handle) => {
    const snapshot = handle.geometry();
    handles.add(snapshot);
    return snapshot;
  };
  try {
    assert.throws(() => open([]), /bytes must be a Uint8Array/);
    assert.throws(() => open(new Uint8Array()), Error);
    const input = Uint8Array.from(docx);
    const original = open(input);
    input.fill(0); // The opened source is not a live view of caller bytes.
    const initial = geometry(original);
    const alias = geometry(original);
    assert.equal(original.revision, 1);
    assert.deepEqual(original.spec, native.spec);
    checkPhysical(initial, native.snapshot, 1);
    const warm = open(docx);
    const warmGeometry = geometry(warm);
    assert.equal(warm.revision, 2);
    assert.equal(warmGeometry.revision, 2);
    assert.deepEqual(warmGeometry.page(0).rows, initial.page(0).rows);

    const { page, x, top } = native.insert.at;
    const oldCaret = initial.hitPosition(page, x, top);
    assert.deepEqual(alias.moveCaret(oldCaret, "left"), initial.moveCaret(oldCaret, "left"));
    assert.throws(() => warmGeometry.moveCaret(oldCaret, "left"), /stale caret position revision/);
    const { anchor, focus } = native.replace;
    const insert = () => original.previewInsert(page, x, top, native.insert.text);
    assert.throws(() => original.previewInsert(page, x, top, "\uD800"), /unpaired surrogate/);
    assert.throws(() => original.previewReplace(anchor, focus, "\uDC00"), /unpaired surrogate/);
    assert.throws(() => original.previewReplace(anchor, focus, 0), /text must be a string/);
    assert.throws(() => original.previewInsert(page, x + 0.5, top, "!"), /x must be an integer/);
    assert.throws(() => original.previewInsert(initial.pageCount, x, top, "!"), /no text at page point/);
    assert.throws(() => original.previewReplace(anchor, anchor, "!"), /nonempty selection/);
    assert.throws(() => original.previewReplace(anchor, { paragraph: 0, offset: 0 }, "!"),
      /one paragraph/);
    assert.throws(() => original.previewReplace(anchor, { ...focus, offset: 99 }, "!"),
      /not a caret stop/);
    const hard = native.refused.at;
    assert.throws(() => original.previewInsert(hard.page, hard.x, hard.top, "!"),
      { message: native.refused.insertError });
    assert.throws(() => original.previewReplace({ paragraph: 2, offset: 4 }, { paragraph: 2, offset: 5 }, "!"),
      { message: native.refused.replaceError });

    const inserted = insert();
    assert.deepEqual(inserted, Uint8Array.from(native.insert.bytes));
    assert.deepEqual(original.previewReplace(anchor, focus, native.replace.text),
      Uint8Array.from(native.replace.bytes));
    assert.deepEqual(original.previewReplace(anchor, focus, ""), Uint8Array.from(native.delete));
    assert.deepEqual(wasm.plainSection(inserted).paragraphs, ["hello", "", "one\ntwo", "a😀a hello 😀"]);

    const edited = open(inserted);
    assert.equal(edited.revision, 3);
    assert.notDeepEqual(geometry(edited).page(1).lines, initial.page(1).lines);
    dispose(session);
    assert.deepEqual(insert(), inserted); // Later openings never retarget the original.
    dispose(original);
    assert.deepEqual(initial.hitTest(page, x, top), { revision: 1, paragraph: 3, offset: 3 });
  } finally {
    for (const handle of handles) handle.free();
  }
});

test("working DOCX edits match native snapshots and export without rebasing", async () => {
  const docx = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/working-text.docx", import.meta.url));
  const native = fixture.working;
  const session = wasm.ExperimentalLayoutSession.withCacheBudget(font, fixture.fontSize, 0);
  const other = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const handles = [session, other];
  const keep = (handle) => {
    handles.push(handle);
    return handle;
  };
  const position = (geometry, { page, x, top }) => geometry.hitPosition(page, x, top);
  try {
    assert.throws(() => session.openWorkingPages([], 0), /bytes must be a Uint8Array/);
    assert.throws(() => session.openWorkingPages(docx, 0.5), /paragraph must be an integer/);
    for (const paragraph of [3, 4, 5]) {
      assert.throws(() => session.openWorkingPages(docx, paragraph), Error);
    }
    const input = Uint8Array.from(docx);
    const draft = keep(session.openWorkingPages(input, 0));
    input.fill(0);
    assert.equal(draft.paragraph, 0);
    assert.deepEqual(draft.spec, native.spec);
    let current = keep(draft.geometry());
    const initial = current;
    const alias = keep(draft.geometry());
    checkPhysical(initial, native.initial, 1);
    assert.deepEqual(draft.exportDocx(alias), Uint8Array.from(docx));
    assert.deepEqual(draft.sourceParagraphs(alias), native.sourceParagraphs);

    const at = native.steps[0].anchor;
    const start = position(alias, at);
    const foreignDraft = keep(other.openWorkingPages(docx, 0));
    const foreign = keep(foreignDraft.geometry());
    const foreignPosition = position(foreign, at);
    assert.equal(foreignPosition.revision, start.revision);
    assert.throws(() => draft.apply(session, foreignPosition, start, "!"), /another snapshot/);
    assert.throws(() => draft.apply(other, start, start, "!"), /another layout session/);
    assert.throws(() => draft.cancel(other, alias), /another layout session/);
    assert.throws(() => draft.cancel(session, foreign), /stale or foreign draft geometry/);
    assert.throws(() => draft.exportDocx(foreign), /stale or foreign draft geometry/);
    assert.throws(() => draft.sourceParagraphs(foreign), /stale or foreign draft geometry/);
    for (const text of ["\uD800", "\uDC00"]) {
      assert.throws(() => draft.apply(session, start, start, text), /unpaired surrogate/);
    }
    assert.throws(() => draft.apply(session, start, start, 0), /text must be a string/);
    assert.throws(() => draft.apply(session, start, start, "\n"), Error);
    const split = { ...start, point: { paragraph: 0, offset: 2 } };
    assert.throws(() => draft.apply(session, start, split, "!"), /caret stop/);
    const outside = { ...start, point: { paragraph: 1, offset: 0 } };
    assert.throws(() => draft.apply(session, start, outside, "!"), /draft paragraph/);
    assert.equal(draft.apply(session, start, start, ""), undefined);
    const noOp = keep(draft.geometry());
    assert.deepEqual(position(noOp, at), start);
    assert.deepEqual(draft.exportDocx(alias), Uint8Array.from(docx));
    assert.deepEqual(draft.sourceParagraphs(alias), native.sourceParagraphs);

    for (const [i, step] of native.steps.entries()) {
      const anchor = position(current, step.anchor);
      const focus = position(current, step.focus);
      const caret = draft.apply(session, anchor, focus, step.text);
      const previous = current;
      current = keep(draft.geometry());
      checkPhysical(current, step.snapshot, i + 2);
      assert.equal(current.reuse.shapedHits, 0);
      assert.equal(current.reuse.lineHits, 4); // Unchanged wraps from the live draft.
      assert.notEqual(caret.snapshotId, anchor.snapshotId);
      assert.deepEqual(caret, {
        ...step.caret, revision: current.revision,
        snapshotId: position(current, current.caretBox(caret.point, caret.affinity)).snapshotId,
      });
      assert.throws(() => draft.apply(session, anchor, focus, ""), /stale caret position revision/);
      assert.throws(() => draft.cancel(session, previous), /stale or foreign draft geometry/);
      assert.throws(() => draft.exportDocx(previous), /stale or foreign draft geometry/);
      assert.throws(() => draft.sourceParagraphs(previous), /stale or foreign draft geometry/);
      assert.deepEqual(draft.sourceParagraphs(current), step.sourceParagraphs);
      if (i === 2) {
        assert.deepEqual(draft.exportDocx(current), Uint8Array.from(native.traceExport));
        assert.deepEqual(draft.exportDocx(current), Uint8Array.from(native.traceExport));
      }
    }

    draft.cancel(session, keep(draft.geometry())); // A different handle for the same geometry works.
    const cancelled = keep(draft.geometry());
    checkPhysical(cancelled, native.cancelled, native.steps.length + 2);
    assert.equal(cancelled.reuse.shapedHits, 0);
    assert.equal(cancelled.reuse.lineHits, 4);
    assert.notEqual(position(cancelled, at).snapshotId, start.snapshotId);
    assert.throws(() => draft.exportDocx(current), /stale or foreign draft geometry/);
    assert.deepEqual(draft.exportDocx(cancelled), Uint8Array.from(docx));
    assert.deepEqual(draft.sourceParagraphs(cancelled), native.sourceParagraphs);
    assert.deepEqual(position(initial, at), start); // Old geometry remains readable.

    draft.cancel(session, cancelled); // Cancel still publishes when already at the original text.
    const unchanged = keep(draft.geometry());
    assert.equal(unchanged.revision, cancelled.revision + 1);
    assert.notEqual(position(unchanged, at).snapshotId, position(cancelled, at).snapshotId);
    assert.deepEqual(draft.exportDocx(unchanged), Uint8Array.from(docx));
  } finally {
    for (const handle of handles.reverse()) handle.free();
  }
});

test("visual hits distinguish wrap affinity and moves match native across short rows", () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const other = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const { input, spec, navigation } = fixture.physical[2];
  const wrapped = session.layoutPages(input, spec);
  const foreign = other.layoutPages(input, spec);
  const vertical = session.layoutPages(fixture.navigation.input, fixture.navigation.spec);
  try {
    const [upstream, downstream, back] = checkNavigation(wrapped, navigation);
    assert.equal(upstream.affinity, "upstream");
    assert.equal(downstream.affinity, "downstream");
    assert.deepEqual(upstream.point, downstream.point);
    assert.deepEqual(back, upstream);
    const landed = wrapped.caretBox(downstream.point, downstream.affinity);
    assert.equal(landed.page, 1);
    assert.deepEqual(wrapped.hitPosition(landed.page, landed.x, landed.top), downstream);
    assert.equal(wrapped.hitPosition(wrapped.pageCount, 0, 0), undefined);
    assert.throws(() => wrapped.hitPosition(0, 0, 0.25), /y must be an integer/);

    const [begin, short, recovered, , , rowStart, , rowEnd, past] =
      checkNavigation(vertical, fixture.navigation.path);
    assert.equal(short.point.offset, 1);
    assert.equal(recovered.point.offset, begin.point.offset);
    assert.equal(short.preferredX, fixture.navigation.path.at[1]);
    assert.equal(recovered.preferredX, short.preferredX);
    assert.equal(rowStart.point.offset, 0);
    assert.equal(rowStart.preferredX, undefined);
    assert.equal(rowEnd.point.offset, begin.point.offset);
    assert.equal(past, undefined);

    assert.throws(() => wrapped.moveCaret(upstream, "line-start"), /invalid caret move direction/);
    assert.throws(() => vertical.moveCaret(upstream, "right"), /stale caret position revision/);
    assert.equal(foreign.revision, upstream.revision);
    assert.throws(() => foreign.moveCaret(upstream, "right"), /another snapshot/);
    assert.throws(() => wrapped.moveCaret({ ...upstream, preferredX: 0.5 }, "right"), /preferredX/);
    assert.equal(wrapped.moveCaret({ ...upstream, point: { paragraph: 0, offset: 999 } }, "right"),
      undefined);
  } finally {
    vertical.free();
    foreign.free();
    wrapped.free();
    other.free();
    session.free();
  }
});

test("opened formatted DOCX rows and glyphs match native", async () => {
  const docx = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/physical-formatted.docx", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const opened = session.openPages(docx);
  const geometry = opened.geometry();
  try {
    assert.deepEqual(opened.spec, fixture.formatted.spec);
    checkPhysical(geometry, fixture.formatted.snapshot, 1);
    const rows = geometry.page(0).rows;
    const [center, centerWrap, right, left] = [rows[2], rows[8], rows[14], rows[20]];
    assert.equal(left, opened.spec.left);
    assert.ok(center > left && centerWrap > center && right > left);
    assert.ok(rows[3] > opened.spec.top);
  } finally {
    geometry.free();
    opened.free();
    session.free();
  }
});

test("sized opening and draft export match native run sizes and geometry", async () => {
  const docx = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/physical-font-sizes.docx", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const opened = session.openSizedPages(docx);
  const draft = session.openSizedWorkingPages(docx, 2);
  const before = opened.geometry();
  const working = draft.geometry();
  try {
    checkPhysical(before, fixture.sized.snapshot, 1);
    const box = working.caretBox({ paragraph: 2, offset: 13 }, "downstream");
    const position = working.hitPosition(box.page, box.x, box.top);
    const caret = draft.apply(session, position, position, " well");
    assert.equal(caret.point.offset, 18);
    const edited = draft.geometry();
    try {
      checkPhysical(edited, fixture.sized.edited, 3);
      assert.deepEqual([...draft.exportDocx(edited)], fixture.sized.export);
      assert.deepEqual(draft.sourceParagraphs(edited), fixture.sized.sourceParagraphs);
    } finally {
      edited.free();
    }
  } finally {
    before.free();
    working.free();
    opened.free();
    draft.free();
    session.free();
  }
});

test("logical page numbers and edits match native without changing physical indices", async () => {
  const read = (kind) => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-page-numbering-${kind}.docx`, import.meta.url));
  const docx = await read("restart");
  const overflow = await read("overflow");
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const fresh = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const opened = session.openSizedSectionPages(docx);
  const snapshot = opened.geometry();
  const labels = (value) => Array.from({ length: value.pageCount }, (_, page) => value.pageNumberLabel(page));
  try {
    checkPhysical(snapshot, fixture.pageNumbers.snapshot, 1);
    assert.deepEqual(labels(snapshot), fixture.pageNumbers.labels);
    assert.deepEqual(labels(snapshot).map(({ text }) => text), ["1", "2", "vii", "viii", "9"]);
    assert.equal(snapshot.pageNumberLabel(snapshot.pageCount), undefined);
    const caret = snapshot.caretBox({ paragraph: 3, offset: 3 }, "downstream");
    assert.equal(caret.page, 2);
    const exported = opened.previewInsert(caret.page, caret.x, caret.top, "!");
    assert.deepEqual([...exported], fixture.pageNumbers.export);
    const warm = session.openSizedSectionPages(exported);
    const cold = fresh.openSizedSectionPages(exported);
    const warmGeometry = warm.geometry();
    const coldGeometry = cold.geometry();
    try {
      assert.deepEqual(labels(warmGeometry), labels(coldGeometry));
      assert.deepEqual(labels(warmGeometry), labels(snapshot));
    } finally {
      coldGeometry.free();
      warmGeometry.free();
      cold.free();
      warm.free();
    }
    assert.throws(() => session.openSizedSectionPages(overflow), /lowerRoman page number outside 1\.\.=3999/);
  } finally {
    snapshot.free();
    opened.free();
    fresh.free();
    session.free();
  }
});

for (const [suffix, native] of [["", fixture.equalColumns], ["-separator", fixture.columnSeparator]]) {
test(`equal columns${suffix ? " with a rule" : ""} preserve source-order hits, native reflow and export`, async () => {
  const bytes = await readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-equal-columns${suffix}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const fresh = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const opened = session.openSizedSectionPages(bytes);
  const before = opened.geometry();
  try {
    checkPhysical(before, native.snapshot, 1);
    for (let page = 0; page < before.pageCount; page++) {
      assert.deepEqual(before.pageColumnSeparator(page), native.initialRules[page] ?? undefined);
    }
    assert.equal(before.pageColumnSeparator(before.pageCount), undefined);
    assert.deepEqual(before.hitPosition(0, 2752, 480).point, { paragraph: 2, offset: 0 });
    assert.equal(before.hitPosition(0, 2560, 480), undefined);
    assert.equal(before.hitPosition(1, 2752, 480), undefined);
    assert.deepEqual(before.selectionRects({ paragraph: 1, offset: 0 }, { paragraph: 2, offset: 1 })
      .map(({ page, row }) => [page, row]), [[0, 1], [0, 2]]);
    const caret = before.caretBox({ paragraph: 0, offset: 1 }, "downstream");
    const exported = opened.previewInsert(caret.page, caret.x, caret.top, " A A");
    assert.deepEqual([...exported], native.export);
    const warm = session.openSizedSectionPages(exported);
    const cold = fresh.openSizedSectionPages(exported);
    const edited = warm.geometry();
    const oracle = cold.geometry();
    try {
      checkPhysical(edited, native.edited, 2);
      for (let page = 0; page < edited.pageCount; page++) {
        assert.deepEqual({ ...edited.page(page), revision: 0 }, { ...oracle.page(page), revision: 0 });
        assert.deepEqual(edited.pageColumnSeparator(page), native.editedRules[page] ?? undefined);
        assert.deepEqual(edited.pageColumnSeparator(page), oracle.pageColumnSeparator(page));
      }
    } finally {
      oracle.free();
      edited.free();
      cold.free();
      warm.free();
    }
    assert.throws(() => session.openSizedPages(bytes), /unsupported columnCount/);
  } finally {
    before.free();
    opened.free();
    fresh.free();
    session.free();
  }
});
}

test("multiple notes stack and spill while warm paint matches native bytes", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [i, suffix] of ["", "-repaint", "-spill"].entries()) {
      const data = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/physical-multiple-footnotes${suffix}.docx`, import.meta.url));
      const source = session.openSizedSectionPages(data);
      const geometry = source.geometry();
      try {
        const native = fixture.stackedNotes[i];
        checkPhysical(geometry, native.snapshot, i + 1);
        const all = native.all.map((_, page) => JSON.parse(geometry.pageFootnotesJson(page)));
        assert.deepEqual(all, native.all);
        const ids = all.map((page) => page.map((note) => [note.source_id, note.number]));
        assert.deepEqual(ids, i < 2 ? [[["9", 1], ["2", 2]], []] : [[["9", 1]], [["2", 2]]]);
        assert.deepEqual(JSON.parse(geometry.pageFootnoteJson(0)), all[0][0]);
        assert.equal(geometry.pageFootnotesJson(geometry.pageCount), undefined);
        if (i === 1) assert.equal(geometry.reuse.pageHits, geometry.pageCount);
        const caret = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        source.free();
      }
    }
  } finally {
    session.free();
  }
});

test("authored note starts and formats match native geometry, errors and preview bytes", async () => {
  const read = (suffix) => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-footnote-numbering-${suffix}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [i, name] of ["decimal", "lower-roman", "upper-roman"].entries()) {
      const source = session.openSizedSectionPages(await read(name));
      const geometry = source.geometry();
      try {
        const native = fixture.noteNumbering.revisions[i];
        checkPhysical(geometry, native.snapshot, i + 1);
        const notes = native.all.map((_, page) => JSON.parse(geometry.pageFootnotesJson(page)));
        assert.deepEqual(notes, native.all);
        assert.deepEqual(notes.map(page => page.map(note => note.number)), i === 0 ? [[7, 8], []] : [[7], [8]]);
        if (i === 2) assert.equal(geometry.reuse.pageHits, geometry.pageCount);
        const marker = notes[0][0];
        const body = geometry.caretBox({ paragraph: 0, offset: 3 }, "upstream");
        assert.equal(geometry.hitPosition(0, marker.marker_x, body.top), undefined);
        assert.throws(() => source.previewInsert(0, body.x, body.top, "!"), /read-only/);
        const caret = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
        if (i === 2) {
          for (const [index, invalid] of ["overflow", "roman-range", "wide-marker", "restart"].entries()) {
            const data = await read(invalid);
            assert.throws(() => session.openSizedSectionPages(data),
              (error) => error.message === fixture.noteNumbering.errors[index]);
          }
          assert.deepEqual(JSON.parse(geometry.pageFootnotesJson(0)), notes[0]);
        }
      } finally {
        geometry.free();
        source.free();
      }
    }
  } finally {
    session.free();
  }
});

test("note height reflows body while note and marker paint match native", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [i, [name, page, paragraphs]] of [
      ["direct-footnote", 0, [0]], ["direct-footnote-long", 1, [0, 0]],
      ["footnote-paragraphs", 1, [0, 1]],
      ["footnote-hard-break", 1, [0, 0]],
    ].entries()) {
      const data = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/physical-${name}.docx`, import.meta.url));
      const source = session.openSizedSectionPages(data);
      const geometry = source.geometry();
      try {
        const native = fixture.notes[i];
        checkPhysical(geometry, native.snapshot, i + 1);
        assert.deepEqual(native.notes.map((_, page) => JSON.parse(geometry.pageFootnoteJson(page) ?? "null")), native.notes);
        assert.equal(geometry.pageCount, page + 2);
        const note = native.notes[page];
        assert.deepEqual(note.story.rows.map(row => row.paragraph), paragraphs);
        for (const row of note.story.rows) {
          assert.equal(geometry.hitPosition(page, row.x, row.top), undefined);
        }
        assert.equal(geometry.caretBox({ paragraph: 1, offset: 4 }, "upstream"), undefined);
        const caret = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        source.free();
      }
    }
  } finally {
    session.free();
  }
});

test("locked REF fields display saved results without following the bookmark", async () => {
  const file = name => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-locked-ref-${name}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [index, name] of ["simple", "complex", "unresolved"].entries()) {
      const opened = session.openSizedSectionPages(await file(name));
      const g = opened.geometry();
      try {
        const ref = fixture.lockedRefs.revisions[index];
        checkPhysical(g, ref.snapshot, index + 1);
        const a = { paragraph: 1, offset: 4 }, b = { paragraph: 1, offset: 16 };
        assert.deepEqual(g.selectionRects(a, b), ref.regions);
        assert.deepEqual(g.bookmarkLinks(), []);
        assert.throws(() => opened.previewReplace(a, b, "!"), /field paragraphs are read-only/);
        const caret = g.caretBox({ paragraph: 2, offset: 2 }, "downstream");
        assert.deepEqual([...opened.previewInsert(caret.page, caret.x, caret.top, "!")], ref.export);
      } finally {
        g.free();
        opened.free();
      }
    }
    for (const [index, name] of ["unlocked", "dirty", "switch"].entries()) {
      const invalid = await file(name);
      assert.throws(() => session.openSizedSectionPages(invalid), { message: fixture.lockedRefs.rejected[index] });
    }
  } finally {
    session.free();
  }
});

for (const [name, file, key, error] of [
  ["simple fields display stored results", "stored-simple-field", "fields", /simple field paragraphs are read-only/],
  ["complex fields display stored results", "stored-complex-field", "complexFields", /complex field paragraphs are read-only/],
  ["complex metadata fields display stored results", "stored-metadata-field", "metadataFields", /complex field paragraphs are read-only/],
  ["locked page fields display stored results", "locked-page-field", "lockedPageFields", /complex field paragraphs are read-only/],
  ["tracked revisions display final text", "final-text-revisions", "finalText", /tracked revision paragraphs are read-only/],
  ["plain-text controls display stored text", "inline-plain-text-control", "controls", /content control paragraphs are read-only/],
  ["drop-down controls display the stored selection", "inline-dropdown-control", "dropdowns", /content control paragraphs are read-only/],
  ["multiline controls display stored hard rows", "inline-multiline-control", "multilineControls", /content control paragraphs are read-only/],
]) test(`${name} without editing their paragraphs`, async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    if (key === "dropdowns") {
      const stale = await readFile(new URL(
        "../../crates/rocx-layout/tests/fixtures/physical-inline-dropdown-control-stale.docx", import.meta.url));
      assert.throws(() => session.openSizedSectionPages(stale),
        /drop-down cached text must match the stored selection display text/);
    }
    if (key === "multilineControls") {
      const pageBreak = await readFile(new URL(
        "../../crates/rocx-layout/tests/fixtures/physical-inline-multiline-control-page-break.docx", import.meta.url));
      assert.throws(() => session.openSizedSectionPages(pageBreak),
        /multiline control only supports unformatted text and ordinary line breaks/);
    }
    if (key === "fields") {
      const unlocked = await readFile(new URL(
        "../../crates/rocx-layout/tests/fixtures/physical-stored-simple-field-unlocked-page.docx", import.meta.url));
      assert.throws(() => session.openSizedSectionPages(unlocked),
        /simple PAGE and NUMPAGES require an explicitly locked cache/);
    }
    const suffixes = key === "fields"
      ? ["", "-alt", "-title", "-locked-page", "-locked-numpages"] : ["", "-alt"];
    for (const [index, suffix] of suffixes.entries()) {
      const data = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/physical-${file}${suffix}.docx`, import.meta.url));
      const source = session.openSizedSectionPages(data);
      const geometry = source.geometry();
      try {
        const native = fixture[key][index];
        checkPhysical(geometry, native.snapshot, index + 1);
        const point = (offset) => ({ paragraph: 0, offset });
        assert.deepEqual(geometry.selectionRects(point(4), point(15)), native.regions);
        if (index > 0) assert.equal(geometry.reuse.pageHits, 2);
        const field = geometry.caretBox(point(4), "downstream");
        assert.throws(() => source.previewInsert(field.page, field.x, field.top, "!"), error);
        assert.throws(() => source.previewReplace(point(0), point(3), "New"), error);
        if (key === "multilineControls") {
          const eol = geometry.caretBox(point(6), "downstream");
          const next = geometry.caretBox(point(7), "downstream");
          assert.notEqual(eol.row, next.row);
          assert.deepEqual(geometry.hitTest(next.page, next.x, next.top), {
            revision: index + 1, ...point(7),
          });
          assert.throws(() => source.previewReplace(point(5), point(8), "New"), error);
        }
        const caret = geometry.caretBox({ paragraph: 1, offset: 2 }, "downstream");
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        source.free();
      }
    }
  } finally {
    session.free();
  }
});

test("dirty complex fields reject without publishing layout", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    const data = await readFile(new URL(
      "../../crates/rocx-layout/tests/fixtures/physical-stored-complex-field-dirty.docx", import.meta.url));
    assert.throws(() => session.openSizedSectionPages(data), /complex field requires a clean stored result/);
  } finally {
    session.free();
  }
});

test("unlocked complex PAGE rejects without publishing layout", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    const data = await readFile(new URL(
      "../../crates/rocx-layout/tests/fixtures/physical-stored-metadata-field-page.docx", import.meta.url));
    assert.match(fixture.metadataPageError, /complex PAGE and NUMPAGES require an explicitly locked cache/);
    assert.throws(() => session.openSizedSectionPages(data),
      (error) => error.message === fixture.metadataPageError);
  } finally {
    session.free();
  }
});

test("explicit default tab intervals match native geometry, source hits and preview bytes", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const point = offset => ({ paragraph: 0, offset });
  try {
    for (const [i, pitch] of [300, 480].entries()) {
      const bytes = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/physical-default-tabs-${pitch}.docx`, import.meta.url));
      const ref = fixture.defaultTabs[i];
      const opened = session.openSizedSectionPages(bytes);
      const g = opened.geometry();
      try {
        checkPhysical(g, ref.snapshot, i + 1);
        for (const [j, offset] of [1, 3].entries()) {
          const [rect] = g.selectionRects(point(offset), point(offset + 1));
          assert.deepEqual([rect], ref.ranges[j]);
          assert.deepEqual(g.hitTest(rect.page, rect.right - 1, rect.top),
            { ...point(offset + 1), revision: i + 1 });
        }
        const neighbor = g.caretBox({ paragraph: 2, offset: 2 }, "downstream");
        assert.deepEqual([...opened.previewInsert(neighbor.page, neighbor.x, neighbor.top, "!")], ref.export);
      } finally {
        g.free();
        opened.free();
      }
    }
  } finally {
    session.free();
  }
});

test("explicit left tabs preserve native source stops and invalidate only wrapping", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [index, suffix] of ["", "-alt"].entries()) {
      const data = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/physical-direct-left-tabs${suffix}.docx`, import.meta.url));
      const source = session.openSizedSectionPages(data);
      const geometry = source.geometry();
      try {
        const native = fixture.tabs[index];
        checkPhysical(geometry, native.snapshot, index + 1);
        const point = (offset) => ({ paragraph: 0, offset });
        const ranges = [geometry.selectionRects(point(1), point(2)), geometry.selectionRects(point(5), point(6))];
        assert.deepEqual(ranges, native.ranges);
        assert.equal(ranges[0][0].right, index === 0 ? 1920 : 2240);
        if (index === 1) assert.deepEqual(geometry.reuse, { shapedHits: 2, lineHits: 1, pageHits: 0 });
        const caret = geometry.caretBox({ paragraph: 1, offset: 2 }, "downstream");
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        source.free();
      }
    }
  } finally {
    session.free();
  }
});

test("explicit center and right tabs match native geometry, scalar hits and export", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const read = (suffix) => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-aligned-tabs${suffix}.docx`, import.meta.url));
  try {
    for (const [index, suffix] of ["", "-alt"].entries()) {
      const source = session.openSizedSectionPages(await read(suffix));
      const geometry = source.geometry();
      try {
        const native = fixture.alignedTabs[index];
        checkPhysical(geometry, native.snapshot, index + 1);
        const point = (offset) => ({ paragraph: 0, offset });
        for (const [i, start] of [1, 3, 8, 10].entries()) {
          const ranges = geometry.selectionRects(point(start), point(start + 1));
          assert.deepEqual(ranges, native.ranges[i]);
          const [{ left, right, top }] = ranges;
          assert.deepEqual(geometry.hitTest(0, left + 1, top), { revision: index + 1, ...point(start) });
          assert.deepEqual(geometry.hitTest(0, right - 1, top), { revision: index + 1, ...point(start + 1) });
        }
        if (index === 1) assert.deepEqual(geometry.reuse, { shapedHits: 2, lineHits: 1, pageHits: 0 });
        const tab = geometry.caretBox(point(2), "downstream");
        assert.throws(() => source.previewInsert(tab.page, tab.x, tab.top, "!"),
          /range requires a plain direct body paragraph/);
        const caret = geometry.caretBox({ paragraph: 1, offset: 2 }, "downstream");
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        source.free();
      }
    }
    const overlap = await read("-overlap");
    assert.throws(() => session.openSizedSectionPages(overlap), /no positive selectable advance at scalar 1/);
    const source = session.openSizedSectionPages(await read("-alt"));
    const geometry = source.geometry();
    try {
      assert.deepEqual(geometry.reuse, { shapedHits: 2, lineHits: 2, pageHits: 1 });
    } finally {
      geometry.free();
      source.free();
    }
  } finally {
    session.free();
  }
});

test("guarded decimal tabs match native geometry, hits, preview bytes, and diagnostics", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const freshSession = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const read = (suffix) => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-tab-decimal-witness${suffix}.docx`, import.meta.url));
  const point = (offset) => ({ paragraph: 0, offset });
  try {
    for (const [index, suffix] of ["", "-decimal"].entries()) {
      const data = await read(suffix);
      const source = session.openSizedSectionPages(data);
      const geometry = source.geometry();
      try {
        const native = fixture.decimalTabs[index];
        checkPhysical(geometry, native.snapshot, index + 1);
        for (const [i, start] of [1, 8].entries()) {
          const ranges = geometry.selectionRects(point(start), point(start + 1));
          assert.deepEqual(ranges, native.ranges[i]);
          const [{ left, right, top }] = ranges;
          assert.deepEqual(geometry.hitTest(0, left + 1, top), { revision: index + 1, ...point(start) });
          assert.deepEqual(geometry.hitTest(0, right - 1, top), { revision: index + 1, ...point(start + 1) });
        }
        if (index === 1) {
          assert.deepEqual(geometry.reuse, { shapedHits: 2, lineHits: 1, pageHits: 0 });
          for (const start of [4, 10]) {
            const caret = geometry.caretBox(point(start), "downstream");
            assert.equal(caret.x, 3200);
            assert.deepEqual(geometry.hitTest(caret.page, caret.x, caret.top), { revision: 2, ...point(start) });
          }
          const fresh = freshSession.openSizedSectionPages(data);
          const cold = fresh.geometry();
          try {
            assert.deepEqual(cold.page(0).rows, geometry.page(0).rows);
            assert.deepEqual(unpack(cold.page(0)), unpack(geometry.page(0)));
          } finally {
            cold.free();
            fresh.free();
          }
          const tab = geometry.caretBox(point(2), "downstream");
          assert.throws(() => source.previewInsert(tab.page, tab.x, tab.top, "!"),
            /range requires a plain direct body paragraph/);
        }
        const after = geometry.caretBox({ paragraph: 1, offset: 2 }, "downstream");
        assert.deepEqual([...source.previewInsert(after.page, after.x, after.top, "!")], native.export);
      } finally {
        geometry.free();
        source.free();
      }
    }
    for (const [i, suffix] of ["-comma", "-invalid-field"].entries()) {
      const bad = await read(suffix);
      assert.throws(() => session.openSizedSectionPages(bad), { message: fixture.decimalTabErrors[i] });
    }
    const retry = session.openSizedSectionPages(await read("-decimal"));
    const geometry = retry.geometry();
    try {
      assert.deepEqual(geometry.reuse, { shapedHits: 2, lineHits: 2, pageHits: 1 });
    } finally {
      geometry.free();
      retry.free();
    }
  } finally {
    freshSession.free();
    session.free();
  }
});

test("direct underlines match native paint and do not invalidate layout", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [index, [key, suffix]] of [["plain", "-plain"], ["decorated", ""]].entries()) {
      const docx = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/physical-direct-underlines${suffix}.docx`, import.meta.url));
      const source = session.openSizedSectionPages(docx);
      const geometry = source.geometry();
      try {
        const native = fixture.underlines[key];
        checkPhysical(geometry, native.snapshot, index + 1);
        assert.deepEqual(native.pages.map((_, page) => geometry.pageUnderlines(page)), native.pages);
        assert.equal(geometry.pageUnderlines(2), undefined);
        if (key === "decorated") {
          assert.equal(geometry.reuse.pageHits, 2);
          const caret = geometry.caretBox({ paragraph: 1, offset: 2 }, "downstream");
          assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], fixture.underlines.export);
        }
      } finally {
        geometry.free();
        source.free();
      }
    }
  } finally {
    session.free();
  }
});

test("minimum line spacing reserves space but not extra caret height", async () => {
  const docx = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/physical-minimum-line-spacing.docx", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const source = session.openSizedPages(docx);
  const geometry = source.geometry();
  try {
    const native = fixture.lineSpacing;
    checkPhysical(geometry, native.snapshot, 1);
    const beta = geometry.caretBox({ paragraph: 1, offset: 6 }, "downstream");
    const after = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
    assert.equal(beta.page, 1);
    assert.equal(beta.bottom - beta.top, 894);
    assert.equal(after.top - beta.top, 1280);
    assert.equal(geometry.hitTest(1, beta.x, beta.bottom + 1), undefined);
    assert.deepEqual([...source.previewInsert(after.page, after.x, after.top, "!")], native.export);
  } finally {
    geometry.free();
    source.free();
    session.free();
  }
});

test("automatic line spacing changes physical flow, reuses wraps, and preserves preview bytes", async () => {
  const [single, multiple] = await Promise.all(["single", "multiple"].map(suffix => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-auto-line-spacing-${suffix}.docx`, import.meta.url))));
  const native = fixture.autoLineSpacing;
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [index, data] of [single, multiple, multiple].entries()) {
      const opened = session.openSizedPages(data);
      const geometry = opened.geometry();
      try {
        checkPhysical(geometry, native.snapshots[index], index + 1);
        if (index === 1) {
          const after = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
          assert.deepEqual([...opened.previewInsert(after.page, after.x, after.top, "!")], native.export);
          assert.equal(geometry.reuse.lineHits, 3);
          assert.equal(geometry.reuse.pageHits, 0);
        }
      } finally {
        geometry.free();
        opened.free();
      }
    }
    assert.throws(() => session.openSizedSectionPages(multiple), { message: native.rejected });
  } finally {
    session.free();
  }
});

test("inherited body spacing matches native geometry, scalar hits, and preview bytes", async () => {
  const [control, inherited] = await Promise.all(["control", "inherited"].map(suffix => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-inherited-spacing-${suffix}.docx`, import.meta.url))));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const native = fixture.inheritedSpacing;
  try {
    for (const [index, bytes] of [control, inherited, Uint8Array.from(native.export)].entries()) {
      const source = session.openSizedSectionPages(bytes);
      const geometry = source.geometry();
      try {
        checkPhysical(geometry, native.snapshots[index], index + 1);
        if (index === 1) {
          const caret = geometry.caretBox({ paragraph: 4, offset: 6 }, "downstream");
          assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
        }
      } finally {
        geometry.free();
        source.free();
      }
    }
  } finally {
    session.free();
  }
});

test("inline picture paint preserves source media and does not invalidate placement", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const opened = [];
  const snapshots = [];
  try {
    const imageDocx = (name) => readFile(new URL(
      `../../crates/rocx-layout/tests/fixtures/physical-inline-${name}.docx`, import.meta.url));
    const controls = { jpeg: ["wrong-mime", "truncated"], gif: ["animated", "truncated", "wrong-mime"],
      bmp: ["truncated", "wrong-mime"], tiff: ["truncated", "wrong-mime"], crop: ["empty"] };
    const images = [["first", "png"], ["second", "png-alternate"], ["jpeg", "jpeg"],
      ["gif", "gif"], ["bmp", "bmp"], ["tiff", "tiff"], ["crop", "crop"]];
    for (const [index, [key, name]] of images.entries()) {
      for (const [i, suffix] of (controls[key] ?? []).entries()) {
        const invalid = await imageDocx(`${name}-${suffix}`);
        assert.throws(() => session.openSizedSectionPages(invalid), { message: fixture.images[`${key}Errors`][i] });
      }
      const docx = await imageDocx(name);
      const source = session.openSizedSectionPages(docx);
      opened.push(source);
      const geometry = source.geometry();
      snapshots.push(geometry);
      const native = fixture.images[key];
      checkPhysical(geometry, native.snapshot, index + 1);
      assert.deepEqual(native.pages.map((_, page) => geometry.pageImages(page)), native.pages);
      const [image] = geometry.pageImages(1);
      assert.deepEqual([...geometry.imageBytes(image.part_name)], native.bytes);
      assert.equal(image.mime_type, name === "crop" ? "image/bmp" : `image/${name.split("-")[0]}`);
      const [mime, paint] = geometry.imagePaint(image.part_name);
      assert.deepEqual([mime, [...paint]], native.paint);
      assert.equal(geometry.imagePaint("word/media/absent.png"), undefined);
      if (key !== "tiff") assert.deepEqual([...paint], native.bytes);
      const png = geometry.imagePng(image.part_name);
      assert.deepEqual(png && [...png], name.startsWith("png") ? native.bytes : undefined);
      assert.equal(geometry.imagePng("word/media/absent.png"), undefined);
      assert.equal(geometry.imageBytes("word/media/absent.png"), undefined);
      assert.equal(geometry.pageImages(3), undefined);
      assert.equal(geometry.hitTest(1, image.x + 10, image.top + 10), undefined);
      assert.throws(() => source.previewInsert(1, image.x + 10, image.top + 10, "!"), /no text at page point/);
    }
    const [before, after, jpeg, gif, bmp, tiff, crop] = snapshots;
    assert.equal(after.reuse.pageHits, 3);
    assert.equal(jpeg.reuse.pageHits, 3);
    assert.equal(gif.reuse.pageHits, 3);
    assert.equal(bmp.reuse.pageHits, 3);
    assert.equal(tiff.reuse.pageHits, 3);
    assert.equal(crop.reuse.pageHits, 3);
    assert.deepEqual(crop.pageImages(1), [{ ...bmp.pageImages(1)[0], crop: [50000, 50000, 0, 0] }]);
    assert.deepEqual(after.pageImages(1), before.pageImages(1));
    const caret = before.caretBox({ paragraph: 2, offset: 2 }, "downstream");
    assert.deepEqual([...opened[0].previewInsert(caret.page, caret.x, caret.top, "!")], fixture.images.export);
    for (const [index, key] of [[2, "jpeg"], [3, "gif"], [4, "bmp"], [5, "tiff"], [6, "crop"]]) {
      const caret = snapshots[index].caretBox({ paragraph: 2, offset: 2 }, "downstream");
      assert.deepEqual([...opened[index].previewInsert(caret.page, caret.x, caret.top, "!")], fixture.images[`${key}Export`]);
    }
    for (const [geometry, key] of [[gif, "gif"], [bmp, "bmp"], [tiff, "tiff"], [crop, "crop"]]) {
      const svg = session.paintPageSvg(geometry, 1);
      assert.equal(svg, fixture.images[`${key}Svg`]);
      const [mime, bytes] = fixture.images[key].paint;
      assert.ok(svg.includes(`href="data:${mime};base64,${Buffer.from(bytes).toString("base64")}"`));
    }
    const combined = await imageDocx("flip-with-crop");
    assert.throws(() => session.openSizedSectionPages(combined), { message: fixture.images.flipErrors[0] });
    for (const [i, name] of ["diagonal", "non-square", "with-crop", "with-flip"].entries()) {
      const rejected = await imageDocx(`rotation-${name}`);
      assert.throws(() => session.openSizedSectionPages(rejected), { message: fixture.images.rotationErrors[i] });
    }
    for (const [index, name] of ["flip-horizontal", "flip-vertical", "flip-off",
      "rotation-zero", "rotation-quarter", "rotation-half", "rotation-three-quarter"].entries()) {
      const source = session.openSizedSectionPages(await imageDocx(name));
      opened.push(source);
      const g = source.geometry();
      snapshots.push(g);
      const ref = fixture.images.flipAndRotation[index];
      checkPhysical(g, ref.geometry.snapshot, index + 8);
      assert.deepEqual(g.pageImages(1), ref.geometry.pages[1]);
      if (name !== "rotation-zero") assert.equal(g.reuse.pageHits, 3);
      const [image] = g.pageImages(1);
      assert.deepEqual([...g.imageBytes(image.part_name)], ref.geometry.bytes);
      assert.equal(g.hitTest(1, image.x + 10, image.top + 10), undefined);
      assert.equal(session.paintPageSvg(g, 1), ref.svg);
      const point = g.caretBox({ paragraph: 2, offset: 2 }, "downstream");
      assert.deepEqual([...source.previewInsert(point.page, point.x, point.top, "!")], ref.export);
    }
  } finally {
    snapshots.forEach((geometry) => geometry.free());
    opened.forEach((source) => source.free());
    session.free();
  }
});

for (const role of ["header", "footer"]) test(`default ${role} links use physical part-local relationships`, async () => {
  const file = name => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-${role}-links-${name}.docx`, import.meta.url));
  for (const [i, name] of ["local", "inherited"].entries()) {
    const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
    const doc = session.openSizedSectionPages(await file(name));
    const g = doc.geometry();
    try {
      const ref = fixture.storyLinks[role].cases[i];
      checkPhysical(g, ref.snapshot, 1);
      for (const [page, recorded] of ref.pages.entries()) {
        const story = g.pageStory(page, role);
        assert.equal(story.partName, recorded[role].part_name);
        assert.equal(story.inherited, recorded[role].inherited);
        assert.deepEqual(story.links, recorded[role].links);
        assert.ok(story.links.length > 0);
        for (const { target, left, top } of story.links) {
          const owner = page === 2 && name === "local" ? "local" : "first";
          assert.equal(target, `https://example.invalid/${owner}-${role}`);
          assert.equal(g.hitTest(page, left, top), undefined);
        }
        assert.deepEqual(g.pageLinks(page), []);
        assert.equal(session.paintPageSvg(g, page), recorded.svg);
      }
      const caret = g.caretBox({ paragraph: 7, offset: 0 }, "downstream");
      assert.deepEqual([...doc.previewInsert(caret.page, caret.x, caret.top, "!")], ref.export);
      const invalid = await file("non-http");
      assert.throws(() => session.openSizedSectionPages(invalid), { message: fixture.storyLinks[role].rejected });
    } finally {
      g.free();
      doc.free();
      session.free();
    }
  }
});

test("a picture-only link keeps its destination separate from body scalar regions", async () => {
  const file = name => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-hyperlink-picture-${name}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  let plainSvg;
  try {
    for (const [i, name] of ["plain", "linked"].entries()) {
      const doc = session.openSizedSectionPages(await file(name));
      const g = doc.geometry();
      try {
        const ref = fixture.images.linkedPictures[i];
        checkPhysical(g, ref.geometry.snapshot, i + 1);
        assert.deepEqual(g.pageImages(1), ref.geometry.pages[1]);
        const [image] = g.pageImages(1);
        assert.equal(image.link_target, i ? "https://example.invalid/picture" : undefined);
        assert.deepEqual(g.pageLinks(1), []);
        assert.equal(g.hitTest(1, image.x + 1, image.top + 1), undefined);
        assert.deepEqual([...g.imageBytes(image.part_name)], ref.geometry.bytes);
        const svg = session.paintPageSvg(g, 1);
        assert.ok(!svg.includes("example.invalid"));
        if (i) assert.equal(svg, plainSvg);
        else plainSvg = svg;
        const caret = g.caretBox({ paragraph: 2, offset: 2 }, "downstream");
        assert.deepEqual([...doc.previewInsert(caret.page, caret.x, caret.top, "!")], ref.export);
      } finally {
        g.free();
        doc.free();
      }
    }
    for (const [i, name] of ["mixed", "non-http"].entries()) {
      const bytes = await file(name);
      assert.throws(() => session.openSizedSectionPages(bytes), { message: fixture.images.linkedPictureErrors[i] });
    }
  } finally {
    session.free();
  }
});

test("an ordinary break inside a link preserves native line regions and preview bytes", async () => {
  const file = kind => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-hyperlink-break-${kind}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const opened = session.openSizedSectionPages(await file("line"));
  const g = opened.geometry();
  try {
    const ref = fixture.hyperlinks.line;
    checkPhysical(g, ref.snapshot, 1);
    assert.deepEqual(ref.pages.map((_, page) => g.pageLinks(page)), ref.pages);
    const ranges = ref.pages.flat();
    assert.deepEqual(ranges.map(({ start, end }) => [start, end]), [[4, 15], [4, 15]]);
    assert.ok(ranges[0].rect.top < ranges[1].rect.top);
    const { page, left, top } = ranges[0].rect;
    assert.throws(() => opened.previewInsert(page, left, top, "!"), /read-only/);
    const caret = g.caretBox({ paragraph: 1, offset: 2 }, "downstream");
    assert.deepEqual([...opened.previewInsert(caret.page, caret.x, caret.top, "!")], fixture.hyperlinks.lineExport);
    const invalid = await file("page");
    assert.throws(() => session.openSizedSectionPages(invalid), { message: fixture.hyperlinks.rejected });
  } finally {
    g.free();
    opened.free();
    session.free();
  }
});

test("an explicit left tab inside a link preserves the source range and preview bytes", async () => {
  const file = name => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-hyperlink-tab-${name}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const opened = session.openSizedSectionPages(await file("left"));
  const g = opened.geometry();
  try {
    const ref = fixture.hyperlinks.tab;
    checkPhysical(g, ref.snapshot, 1);
    assert.deepEqual(ref.pages.map((_, page) => g.pageLinks(page)), ref.pages);
    const [range] = ref.pages.flat();
    assert.deepEqual([range.start, range.end], [3, 6]);
    const a = g.caretBox({ paragraph: 0, offset: 4 }, "downstream");
    const b = g.caretBox({ paragraph: 0, offset: 5 }, "downstream");
    assert.ok(range.rect.left < a.x && a.x < b.x && b.x < range.rect.right);
    assert.throws(() => opened.previewInsert(a.page, a.x, a.top, "!"), /read-only/);
    const neighbor = g.caretBox({ paragraph: 1, offset: 2 }, "downstream");
    assert.deepEqual([...opened.previewInsert(neighbor.page, neighbor.x, neighbor.top, "!")], fixture.hyperlinks.tabExport);
    for (const [i, name] of ["unset", "right"].entries()) {
      const invalid = await file(name);
      assert.throws(() => session.openSizedSectionPages(invalid), { message: fixture.hyperlinks.tabErrors[i] });
    }
  } finally {
    g.free();
    opened.free();
    session.free();
  }
});

test("wrapped hyperlinks retain scalar regions across target-only revisions", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const opened = [];
  const snapshots = [];
  try {
    for (const [index, [key, suffix]] of [["first", ""], ["alternate", "-alternate"]].entries()) {
      const docx = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/physical-direct-hyperlink${suffix}.docx`, import.meta.url));
      const source = session.openSizedSectionPages(docx);
      opened.push(source);
      const geometry = source.geometry();
      snapshots.push(geometry);
      const native = fixture.hyperlinks[key];
      checkPhysical(geometry, native.snapshot, index + 1);
      assert.deepEqual(native.pages.map((_, page) => geometry.pageLinks(page)), native.pages);
      assert.deepEqual(geometry.pageLinks(1), []);
      assert.equal(geometry.pageLinks(geometry.pageCount), undefined);
    }
    const [before, after] = snapshots;
    assert.equal(after.reuse.pageHits, before.pageCount);
    const [{ rect, target }] = before.pageLinks(0);
    assert.equal(target, "https://example.invalid/original");
    assert.equal(after.pageLinks(0)[0].target, "https://example.invalid/alternate");
    assert.deepEqual(before.hitPosition(rect.page, rect.left, rect.top).point, { paragraph: 0, offset: 4 });
    assert.throws(() => opened[0].previewInsert(rect.page, rect.left, rect.top, "!"), /read-only/);
    const caret = before.caretBox({ paragraph: 1, offset: 2 }, "downstream");
    assert.deepEqual([...opened[0].previewInsert(caret.page, caret.x, caret.top, "!")], fixture.hyperlinks.export);
  } finally {
    snapshots.forEach((geometry) => geometry.free());
    opened.forEach((source) => source.free());
    session.free();
  }
});

test("direct bookmarks preserve Unicode scalar hits, selection and export bytes", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const file = (suffix = "") => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-direct-bookmark${suffix}.docx`, import.meta.url));
  const [marked, plain, unmatched] = await Promise.all([file(), file("-plain"), file("-unmatched")]);
  const opened = [];
  const snapshots = [];
  try {
    const source = session.openSizedSectionPages(marked);
    opened.push(source);
    const geometry = source.geometry();
    snapshots.push(geometry);
    const native = fixture.bookmarks;
    checkPhysical(geometry, native.snapshot, 1);
    const [{ name, paragraph, start, end }] = geometry.bookmarks();
    assert.deepEqual(geometry.bookmarks(), native.ranges);
    assert.deepEqual({ name, paragraph, start, end },
      { name: "Destination", paragraph: 0, start: 3, end: 14 });
    const anchor = { paragraph, offset: start };
    const focus = { paragraph, offset: end };
    const caret = geometry.caretBox(anchor, "downstream");
    assert.deepEqual(geometry.hitTest(caret.page, caret.x, caret.top),
      { ...anchor, revision: geometry.revision });
    const rects = geometry.selectionRects(anchor, focus);
    assert.ok(rects[0].page < rects.at(-1).page);
    assert.throws(() => source.previewReplace(anchor, focus, "X"), /bookmark paragraphs are read-only/);
    assert.throws(() => session.openSizedSectionPages(unmatched), { message: native.rejected });
    const unmarked = session.openSizedSectionPages(plain);
    opened.push(unmarked);
    const noRanges = unmarked.geometry();
    snapshots.push(noRanges);
    assert.deepEqual(noRanges.bookmarks(), []);
    assert.deepEqual(noRanges.selectionRects(anchor, focus), rects);
    assert.equal(noRanges.reuse.pageHits, geometry.pageCount);
    const after = geometry.caretBox({ paragraph: 1, offset: 2 }, "downstream");
    const exported = source.previewInsert(after.page, after.x, after.top, "!");
    assert.deepEqual([...exported], native.export);
    const reopened = session.openSizedSectionPages(exported);
    opened.push(reopened);
    const restored = reopened.geometry();
    snapshots.push(restored);
    assert.deepEqual(restored.bookmarks(), native.ranges);
  } finally {
    snapshots.forEach((geometry) => geometry.free());
    opened.forEach((source) => source.free());
    session.free();
  }
});

for (const point of [false, true]) test(`${point ? "point" : "range"} bookmark links keep body endpoints independent of hits and export exact bytes`, async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const file = (suffix = "") => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-bookmark-link${suffix}.docx`, import.meta.url));
  const [marked, plain, ...invalid] = await Promise.all([
    file(point ? "-point" : ""), file("-plain"), file("-unresolved"),
    file(point ? "-point-cluster" : "-cluster"),
  ]);
  const opened = [];
  const snapshots = [];
  const open = (bytes) => {
    const document = session.openSizedSectionPages(bytes);
    opened.push(document);
    const geometry = document.geometry();
    snapshots.push(geometry);
    return [document, geometry];
  };
  try {
    const [source, geometry] = open(marked);
    const native = point ? fixture.pointBookmarkLinks : fixture.bookmarkLinks;
    checkPhysical(geometry, native.snapshot, 1);
    const links = geometry.bookmarkLinks();
    assert.deepEqual(links, native.links);
    assert.deepEqual(links.map(({ paragraph, start, end }) => [paragraph, start, end]),
      [[0, 3, 14], [0, 15, 18]]);
    assert.deepEqual(links.map(({ target }) => target), [...geometry.bookmarks(), ...geometry.bookmarks()]);
    assert.deepEqual(geometry.bookmarks(), [{ name: "Destination", paragraph: 1, start: 2, end: point ? 2 : 8 }]);
    const [, unmarked] = open(plain);
    assert.deepEqual(unmarked.bookmarkLinks(), []);
    assert.equal(unmarked.reuse.pageHits, geometry.pageCount);
    for (let page = 0; page < geometry.pageCount; page++) assert.deepEqual(geometry.pageLinks(page), []);
    for (const { paragraph, start, end } of [links[0], links[0].target]) {
      const anchor = { paragraph, offset: start };
      const focus = { paragraph, offset: end };
      const caret = geometry.caretBox(anchor, "downstream");
      assert.deepEqual(geometry.hitTest(caret.page, caret.x, caret.top),
        { ...anchor, revision: geometry.revision });
      assert.deepEqual(geometry.selectionRects(anchor, focus), unmarked.selectionRects(anchor, focus));
      if (start === end) {
        assert.throws(() => source.previewInsert(caret.page, caret.x, caret.top, "X"), /read-only/);
      } else {
        assert.throws(() => source.previewReplace(anchor, focus, "X"), /read-only/);
      }
    }
    invalid.forEach((bytes, i) => {
      assert.throws(() => session.openSizedSectionPages(bytes), { message: native.rejected[i] });
    });
    const caret = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
    const exported = source.previewInsert(caret.page, caret.x, caret.top, "!");
    assert.deepEqual([...exported], native.export);
    const [, restored] = open(exported);
    assert.deepEqual(restored.bookmarkLinks(), links);
  } finally {
    snapshots.forEach((geometry) => geometry.free());
    opened.forEach((source) => source.free());
    session.free();
  }
});

test("overlapping and nested bookmarks preserve source ordering and link targets", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [i, name] of ["overlap", "nested"].entries()) {
      const bytes = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/physical-bookmarks-${name}.docx`, import.meta.url));
      const doc = session.openSizedSectionPages(bytes);
      const g = doc.geometry();
      try {
        const ref = fixture.overlapBookmarkLinks[i];
        checkPhysical(g, ref.snapshot, i + 1);
        assert.deepEqual(g.bookmarks(), ref.bookmarks);
        assert.deepEqual(g.bookmarkLinks(), ref.links);
        assert.deepEqual(g.bookmarkLinks().map(({ target }) => target), g.bookmarks());
        for (const { paragraph, start, end } of g.bookmarks()) {
          const a = { paragraph, offset: start }, b = { paragraph, offset: end };
          assert.ok(g.selectionRects(a, b).length > 0);
          assert.throws(() => doc.previewReplace(a, b, "!"), /read-only/);
        }
        const point = g.caretBox({ paragraph: 2, offset: 2 }, "downstream");
        assert.deepEqual([...doc.previewInsert(point.page, point.x, point.top, "!")], ref.export);
      } finally {
        g.free();
        doc.free();
      }
    }
  } finally {
    session.free();
  }
});

test("cross-paragraph bookmark destinations preserve both source endpoints", async () => {
  const file = suffix => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-cross-bookmarks${suffix}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const opened = session.openSizedSectionPages(await file(""));
  const g = opened.geometry();
  try {
    const ref = fixture.crossBookmarkLinks;
    checkPhysical(g, ref.snapshot, 1);
    assert.deepEqual(g.bookmarks(), ref.bookmarks);
    assert.deepEqual(g.bookmarkLinks(), ref.links);
    for (const [i, target] of g.bookmarks().entries()) {
      const a = { paragraph: target.paragraph, offset: target.start };
      const b = { paragraph: target.end_paragraph, offset: target.end };
      assert.deepEqual(g.selectionRects(a, b), ref.rects[i]);
      assert.deepEqual(g.selectionRects(a, b).map(r => r.page), [1, 2]);
        const start = g.caretBox(a, "downstream"), end = g.caretBox(b, "downstream");
        assert.equal(start.page, 1);
        assert.throws(() => opened.previewReplace(a, b, "!"), /selection in one paragraph/);
        for (const caret of [start, end]) {
          assert.throws(() => opened.previewInsert(caret.page, caret.x, caret.top, "!"), /read-only/);
        }
    }
    const bad = await file("-unmatched");
    assert.throws(() => session.openSizedSectionPages(bad), { message: ref.rejected });
    const neighbor = g.caretBox({ paragraph: 3, offset: 2 }, "downstream");
    assert.deepEqual([...opened.previewInsert(neighbor.page, neighbor.x, neighbor.top, "!")], ref.export);
  } finally {
    g.free();
    opened.free();
    session.free();
  }
});

test("comment ranges and rich story metadata match native without changing body geometry", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const file = name => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-comment-ranges-${name}.docx`, import.meta.url));
  try {
    for (const [index, name] of ["simple", "rich", "metadata"].entries()) {
      const opened = session.openSizedSectionPages(await file(name));
      const g = opened.geometry();
      try {
        const ref = fixture.commentRanges.samples[index];
        checkPhysical(g, ref.snapshot, index + 1);
        const ranges = g.commentRanges();
        assert.deepEqual(ranges, ref.ranges);
        assert.deepEqual(ranges.map(({ paragraph, start, end }) => [paragraph, start, end]),
          [[0, 1, 3], [0, 2, 4]]);
        for (const { paragraph, start, end } of ranges) {
          const a = { paragraph, offset: start }, b = { paragraph, offset: end };
          assert.ok(g.selectionRects(a, b).length > 0);
          assert.throws(() => opened.previewReplace(a, b, "!"), /comment paragraphs are read-only/);
        }
        const caret = g.caretBox({ paragraph: 1, offset: 2 }, "downstream");
        assert.deepEqual([...opened.previewInsert(caret.page, caret.x, caret.top, "!")], ref.export);
      } finally {
        g.free();
        opened.free();
      }
    }
    for (const [index, name] of ["bad-reference", "cluster"].entries()) {
      const bytes = await file(name);
      assert.throws(() => session.openSizedSectionPages(bytes),
        { message: fixture.commentRanges.rejected[index] });
    }
  } finally {
    session.free();
  }
});

for (const [mode, prefix, negatives] of [
  ["simple", "nested-cache", ["dirty", "unlocked", "toc", "raw", "deep"]],
  ["complex", "nested-complex-cache", ["dirty", "unlocked", "missing-inner-end"]],
]) test(`nested ${mode} field keeps saved RGB text and rejects unsupported result policy`, async () => {
  const file = kind => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-${prefix}-${kind}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    const opened = session.openSizedSectionPages(await file("nested"));
    const g = opened.geometry();
    try {
      const { result, colors, rejected } = fixture.nestedCache[mode];
      checkPhysical(g, result.snapshot, 1);
      assert.deepEqual(g.pageGlyphColors(0), colors);
      const [a, b] = [2, 6].map(offset => ({ paragraph: 0, offset }));
      assert.deepEqual(g.selectionRects(a, b), result.regions);
      assert.throws(() => opened.previewReplace(a, b, "Now"), new RegExp(`${mode} field paragraphs are read-only`));
      const edit = g.caretBox({ paragraph: 1, offset: 2 }, "downstream");
      assert.deepEqual([...opened.previewInsert(edit.page, edit.x, edit.top, "!")], result.export);
      for (const [i, kind] of negatives.entries()) {
        const input = await file(kind);
        assert.throws(() => session.openSizedSectionPages(input), { message: rejected[i] });
      }
    } finally {
      g.free();
      opened.free();
    }
  } finally {
    session.free();
  }
});

test("overlapping cross-paragraph comments preserve physical endpoints and exact previews", async () => {
  const file = kind => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-cross-comments-${kind}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    const opened = session.openSizedSectionPages(await file("linked"));
    const g = opened.geometry();
    try {
      const expected = fixture.commentRanges.cross;
      assert.deepEqual(g.commentRanges(), expected.ranges);
      for (const { paragraph, start, end_paragraph, end } of expected.ranges) {
        assert.equal(g.caretBox({ paragraph, offset: start }, "downstream").page, paragraph);
        assert.equal(g.caretBox({ paragraph: end_paragraph, offset: end }, "downstream").page, end_paragraph);
      }
      const caret = g.caretBox({ paragraph: 2, offset: 1 }, "downstream");
      assert.throws(() => opened.previewInsert(caret.page, caret.x, caret.top, "!"), /comment paragraphs are read-only/);
      const neighbor = g.caretBox({ paragraph: 5, offset: 2 }, "downstream");
      assert.deepEqual([...opened.previewInsert(neighbor.page, neighbor.x, neighbor.top, "!")], expected.export);
      const barrier = await file("section");
      assert.throws(() => session.openSizedSectionPages(barrier), { message: expected.rejected });
    } finally {
      g.free();
      opened.free();
    }
  } finally {
    session.free();
  }
});

test("a color-only revision changes paint without changing layout and byte parity", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const opened = [];
  const snapshots = [];
  try {
    for (const [index, [key, suffix]] of [["first", ""], ["second", "-alternate"]].entries()) {
      const docx = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/physical-direct-run-colors${suffix}.docx`, import.meta.url));
      const source = session.openSizedSectionPages(docx);
      opened.push(source);
      const geometry = source.geometry();
      snapshots.push(geometry);
      const native = fixture.colors[key];
      checkPhysical(geometry, native.snapshot, index + 1);
      assert.deepEqual(native.pages.map((_, page) => geometry.pageGlyphColors(page)), native.pages);
      assert.equal(geometry.pageGlyphColors(geometry.pageCount), undefined);
    }
    const [before, after] = snapshots;
    assert.equal(after.reuse.lineHits, 2);
    assert.equal(after.reuse.pageHits, before.pageCount);
    assert.deepEqual(after.page(0).glyphs, before.page(0).glyphs);
    assert.notDeepEqual(after.pageGlyphColors(0), before.pageGlyphColors(0));
    const caret = before.caretBox({ paragraph: 1, offset: 2 }, "downstream");
    assert.deepEqual([...opened[0].previewInsert(caret.page, caret.x, caret.top, "!")], fixture.colors.export);
  } finally {
    snapshots.forEach((geometry) => geometry.free());
    opened.forEach((source) => source.free());
    session.free();
  }
});

test("table-row fragments match native paint without adding body text stops", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const all = [];
  try {
    for (const [index, suffix] of ["", "-alt"].entries()) {
      const docx = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/physical-table-row-fragments${suffix}.docx`, import.meta.url));
      const source = session.openSizedSectionPages(docx);
      const geometry = source.geometry();
      try {
        const native = fixture.fragmentedTable[index];
        checkPhysical(geometry, native.snapshot, index + 1);
        const fragments = native.pages.map((_, page) => geometry.pageTableRows(page));
        assert.deepEqual(fragments, native.pages);
        all.push(fragments);
        for (const [page, [row]] of fragments.entries()) {
          assert.deepEqual([row.body_index, row.row, row.fragment_start, row.fragment_end],
            [1, 0, 2 * page, 2 * page + 2]);
          assert.equal(geometry.hitTest(page, row.x, row.top), undefined);
        }
        assert.deepEqual(fragments[1][0].cells[1].rows, []);
        assert.equal(geometry.caretBox({ paragraph: 1, offset: 0 }, "downstream"), undefined);
        const caret = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        source.free();
      }
    }
    assert.deepEqual(all[0][0], all[1][0]);
    assert.notDeepEqual(all[0][1], all[1][1]);
  } finally {
    session.free();
  }
});

test("minimum table row height changes only physical row and following text placement", async () => {
  const docx = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/physical-minimum-table-row-height.docx", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const source = session.openSizedSectionPages(docx);
  const geometry = source.geometry();
  try {
    const native = fixture.minTableRow;
    checkPhysical(geometry, native.snapshot, 1);
    assert.deepEqual(native.pages.map((_, page) => geometry.pageTableRows(page)), native.pages);
    const [row] = geometry.pageTableRows(2);
    assert.equal(row.bottom - row.top, 2240);
    const caret = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
    assert.equal(caret.page, 3);
    assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
  } finally {
    geometry.free();
    source.free();
    session.free();
  }
});

test("exact table row height reserves an atomic row without clipping or adding text hits", async () => {
  const bytes = (suffix) => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-exact-table-row-height${suffix}.docx`, import.meta.url));
  const [fitting, clipping] = await Promise.all([bytes(""), bytes("-clip")]);
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const source = session.openSizedSectionPages(fitting);
  const geometry = source.geometry();
  try {
    const { fit: native, clipping: diagnostic } = fixture.exactTableRow;
    checkPhysical(geometry, native.snapshot, 1);
    assert.equal(geometry.pageCount, 4);
    assert.deepEqual(native.pages.map((_, page) => geometry.pageTableRows(page)), native.pages);
    const [row] = geometry.pageTableRows(2);
    assert.deepEqual([row.row, row.fragment_start, row.fragment_end, row.top, row.bottom], [1, 0, 1, 640, 2880]);
    const ink = row.cells[0].rows[0];
    assert.equal(geometry.hitTest(2, ink.x, ink.top), undefined);
    assert.throws(() => session.openSizedSectionPages(clipping),
      (error) => error.message === diagnostic);
    const caret = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
    assert.equal(caret.page, 3);
    assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
  } finally {
    geometry.free();
    source.free();
    session.free();
  }
});

test("direct fixed-grid table alignment translates table geometry across revisions", async () => {
  const bytes = (name) => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-fixed-grid-align-${name}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [index, [name, x]] of [["left", 640], ["center", 961], ["right", 1283]].entries()) {
      const docx = await bytes(name);
      const source = session.openSizedSectionPages(docx);
      const geometry = source.geometry();
      try {
        const native = fixture.alignedTable.variants[index];
        checkPhysical(geometry, native.snapshot, index + 1);
        assert.equal(geometry.reuse.pageHits, index === 0 ? 0 : 1);
        assert.deepEqual(native.pages.map((_, page) => geometry.pageTableRows(page)), native.pages);
        for (const page of [1, 2]) {
          const [row] = geometry.pageTableRows(page);
          assert.equal(row.x, x);
          assert.deepEqual(row.cells.map((cell) => cell.x), [x, x + 2560]);
          const ink = row.cells[0].rows[0];
          assert.equal(ink.x, x + 128);
          assert.equal(geometry.hitTest(page, ink.x, ink.top), undefined);
        }
        const caret = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        source.free();
      }
    }
    const unsupported = await bytes("height");
    assert.throws(() => session.openSizedSectionPages(unsupported),
      (error) => error.message === fixture.alignedTable.diagnostic);
  } finally {
    session.free();
  }
});

test("vertical continuations preserve cell identities without painting twice", async () => {
  const docx = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/physical-vertical-table-merge.docx", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const source = session.openSizedSectionPages(docx);
  const geometry = source.geometry();
  try {
    const native = fixture.verticalTable;
    checkPhysical(geometry, native.snapshot, 1);
    const pages = native.pages.map((_, page) => geometry.pageTableRows(page));
    assert.deepEqual(pages, native.pages);
    const [restart, continuation] = pages[1];
    assert.equal(restart.cells[0].row_span, 2);
    assert.equal(continuation.cells[0].row_span, 0);
    assert.deepEqual(continuation.cells[0].lines, []);
    const { x, top } = restart.cells[0].rows.at(-1);
    assert.equal(geometry.hitTest(1, x, top), undefined);
    const caret = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
    assert.equal(caret.page, 2);
    assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
  } finally {
    geometry.free();
    source.free();
    session.free();
  }
});

test("repeated table headers use the original row identity on every sheet", async () => {
  const docx = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/physical-repeated-table-headers.docx", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const source = session.openSizedSectionPages(docx);
  const geometry = source.geometry();
  try {
    const native = fixture.tableHeaders;
    checkPhysical(geometry, native.snapshot, 1);
    assert.equal(geometry.pageCount, 4);
    const pages = native.pages.map((_, index) => geometry.pageTableRows(index));
    assert.deepEqual(pages, native.pages);
    assert.equal(pages[1][0].repeated_header, false);
    assert.equal(pages[2][0].repeated_header, true);
    assert.equal(pages[2][0].row, 0);
    const [{ x, top }] = pages[2][0].cells[0].rows;
    assert.equal(geometry.hitTest(2, x, top), undefined);
    const caret = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
    assert.equal(caret.page, 3);
    assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
  } finally {
    geometry.free();
    source.free();
    session.free();
  }
});

test("inert table look preserves fixed-grid paint and export without admitting conditional styles", async () => {
  const bytes = (variant) => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-table-look-${variant}.docx`, import.meta.url));
  const [control, inert, conditional] = await Promise.all(["control", "inert", "conditional"].map(bytes));
  const native = fixture.tableLook;
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [index, docx] of [control, inert].entries()) {
      const source = session.openSizedSectionPages(docx);
      const geometry = source.geometry();
      try {
        assert.equal(geometry.pageCount, 4);
        for (const [page, rows] of native.inert.pages.entries()) {
          assert.deepEqual(geometry.pageTableRows(page), rows);
          assert.equal(session.paintPageSvg(geometry, page), native.svg[page]);
          for (const row of rows) for (const cell of row.cells) for (const line of cell.rows) {
            assert.equal(geometry.hitTest(page, line.x, line.top), undefined);
          }
        }
        if (index === 1) {
          checkPhysical(geometry, native.inert.snapshot, 2);
          assert.equal(geometry.reuse.pageHits, 4);
          const caret = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
          assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.inert.export);
        }
      } finally {
        geometry.free();
        source.free();
      }
    }
    assert.throws(() => session.openSizedSectionPages(conditional),
      (error) => error.message === native.diagnostic
        && error.message === "styles: unsupported default table style property w:tblStylePr");
  } finally {
    session.free();
  }
});

test("omitted table row properties match native split geometry, inert hits and preview bytes", async () => {
  const bytes = (variant) => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-default-row-split-${variant}.docx`, import.meta.url));
  const native = fixture.defaultRowSplit;
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [i, variant] of ["split-direct", "implicit-direct", "implicit", "inert-look"].entries()) {
      const opened = session.openSizedSectionPages(await bytes(variant));
      const geometry = opened.geometry();
      try {
        checkPhysical(geometry, native.accepted[i].snapshot, i + 1);
        if (i > 0) assert.equal(geometry.reuse.pageHits, 2);
        assert.equal(geometry.pageCount, 2);
        for (const [page, [row]] of native.accepted[0].pages.entries()) {
          assert.deepEqual(geometry.pageTableRows(page), [row]);
          assert.equal(geometry.hitTest(page, row.x, row.top), undefined);
          for (const cell of row.cells) for (const line of cell.rows) {
            assert.equal(geometry.hitTest(page, line.x, line.baseline), undefined);
          }
        }
        const caret = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
        assert.deepEqual([...opened.previewInsert(caret.page, caret.x, caret.top, "!")], native.accepted[i].export);
      } finally {
        geometry.free();
        opened.free();
      }
    }
    for (const [i, variant] of ["mixed-implicit", "conditional"].entries()) {
      const rejected = await bytes(variant);
      assert.throws(() => session.openSizedSectionPages(rejected), { message: native.rejected[i] });
    }
  } finally {
    session.free();
  }
});

test("default table margins match equivalent direct margins, native hits and preview bytes", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const variants = ["direct", "inherited", "override"];
  const [direct, inherited, override] = fixture.tableMargins;
  assert.deepEqual(inherited.pages, direct.pages);
  assert.notDeepEqual(override.pages, inherited.pages);
  try {
    for (const [i, variant] of variants.entries()) {
      const bytes = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/physical-table-margins-${variant}.docx`, import.meta.url));
      const source = session.openSizedSectionPages(bytes);
      const geometry = source.geometry();
      try {
        const native = fixture.tableMargins[i];
        checkPhysical(geometry, native.snapshot, i + 1);
        for (const [page, rows] of native.pages.entries()) {
          assert.deepEqual(geometry.pageTableRows(page), rows);
          for (const row of rows) for (const cell of row.cells) for (const line of cell.rows) {
            assert.equal(geometry.hitTest(page, line.x, line.top), undefined);
          }
        }
        if (variant === "inherited") assert.equal(geometry.reuse.pageHits, geometry.pageCount);
        const caret = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        source.free();
      }
    }
  } finally {
    session.free();
  }
});

test("horizontal spans occupy their full grid and match native paint and export", async () => {
  const docx = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/physical-horizontal-table-span.docx", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const source = session.openSizedSectionPages(docx);
  const geometry = source.geometry();
  try {
    checkPhysical(geometry, fixture.tableSpan.snapshot, 1);
    for (const [page, rows] of fixture.tableSpan.pages.entries()) {
      assert.deepEqual(geometry.pageTableRows(page), rows);
    }
    const [merged] = geometry.pageTableRows(0)[0].cells;
    assert.equal(merged.width, 5120);
    assert.equal(merged.lines.length, 1);
    const caret = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
    assert.equal(caret.page, 1);
    assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], fixture.tableSpan.export);
  } finally {
    geometry.free();
    source.free();
    session.free();
  }
});

test("table-only pages match native cell paint without body text stops", async () => {
  const docx = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/physical-fixed-grid-table.docx", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const source = session.openSizedSectionPages(docx);
  const geometry = source.geometry();
  try {
    checkPhysical(geometry, fixture.tables.snapshot, 1);
    assert.equal(geometry.page(1).rows.length, 0);
    for (const [page, rows] of fixture.tables.pages.entries()) {
      assert.deepEqual(geometry.pageTableRows(page), rows);
      for (const table of rows) {
        const [{ x, top }] = table.cells[0].rows;
        assert.equal(geometry.hitTest(page, x, top), undefined);
      }
    }
    assert.equal(geometry.pageTableRows(3), undefined);
    const caret = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
    assert.equal(caret.page, 2);
    assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], fixture.tables.export);
  } finally {
    geometry.free();
    source.free();
    session.free();
  }
});

for (const [file, expected, counters] of [
  ["decimal-lists", fixture.lists, ["1.", "2.", "1.", "3.", "2."]],
  ["decimal-start-override", fixture.decimalStartOverride, ["7.", "8.", "1.", "9.", "2."]],
]) test(`${file} labels match native paint and preserve body edit coordinates`, async () => {
  const docx = await readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-${file}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const source = session.openSizedSectionPages(docx);
  const geometry = source.geometry();
  try {
    checkPhysical(geometry, expected.snapshot, 1);
    const numbered = [];
    for (const [page, labels] of expected.labels.entries()) {
      const actual = geometry.pageListLabels(page);
      assert.deepEqual(actual, labels.map(({ glyphs, ...label }) => ({
        ...label,
        glyphs: glyphs.map(({ font_size, font_slot, ...glyph }) => ({
          ...glyph, fontSize: font_size, fontSlot: font_slot,
        })),
      })));
      for (const label of actual) {
        numbered.push([label.paragraph, label.text]);
        const caret = geometry.caretBox({ paragraph: label.paragraph, offset: 0 }, "downstream");
        assert.equal(geometry.hitTest(page, label.x, caret.top), undefined);
        assert.deepEqual(geometry.hitPosition(page, caret.x, caret.top).point,
          { paragraph: label.paragraph, offset: 0 });
      }
    }
    assert.deepEqual(numbered, [1, 3, 4, 5, 6].map((paragraph, i) => [paragraph, counters[i]]));
    assert.equal(geometry.pageListLabels(geometry.pageCount), undefined);
    const caret = geometry.caretBox({ paragraph: 3, offset: 5 }, "downstream");
    assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], expected.export);
  } finally {
    geometry.free();
    source.free();
    session.free();
  }
});

test("justified soft rows share paint and scalar geometry with native layout", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    assert.notEqual(fixture.justification[0].svg, fixture.justification[1].svg);
    for (const [i, suffix] of ["-left", "", "-left"].entries()) {
      const bytes = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/physical-justification${suffix}.docx`, import.meta.url));
      if (!suffix) {
        assert.throws(() => session.openSizedPages(bytes), /w:jc="both" requires sectioned body text/);
      }
      const source = session.openSizedSectionPages(bytes);
      const geometry = source.geometry();
      try {
        const native = fixture.justification[i];
        checkPhysical(geometry, native.snapshot, i + 1);
        assert.equal(session.paintPageSvg(geometry, 0), native.svg);
        assert.equal(geometry.page(0).lines[4], suffix ? 4629 : 5440);
        const point = (offset) => ({ paragraph: 0, offset });
        const start = geometry.caretBox(point(3), "downstream");
        const end = geometry.caretBox(point(4), "downstream");
        assert.deepEqual(geometry.hitTest(0, start.x + 1, start.top), { revision: i + 1, ...point(3) });
        assert.deepEqual(geometry.hitTest(0, end.x - 1, start.top), { revision: i + 1, ...point(4) });
        const [rect] = geometry.selectionRects(point(3), point(4));
        assert.deepEqual([rect.left, rect.right], [start.x, end.x]);
        const caret = geometry.caretBox({ paragraph: 1, offset: 2 }, "downstream");
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        source.free();
      }
    }
  } finally {
    session.free();
  }
});

test("trailing inline page breaks move the successor without adding scalar stops", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [revision, suffix] of ["-flat", "", "-flat", "-start"].entries()) {
      const bytes = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/physical-trailing-page-break${suffix}.docx`, import.meta.url));
      const source = session.openSizedSectionPages(bytes);
      const geometry = source.geometry();
      try {
        const native = fixture.inlineBreak[revision];
        checkPhysical(geometry, native.snapshot, revision + 1);
        const caret = geometry.caretBox({ paragraph: 1, offset: 2 }, "downstream");
        assert.equal(caret.page, suffix === "-flat" ? 0 : 1);
        assert.equal(geometry.caretBox({ paragraph: 0, offset: 7 }, "downstream"), undefined);
        if (suffix !== "-flat") {
          const before = geometry.caretBox({ paragraph: 0, offset: 6 }, "downstream");
          assert.throws(() => source.previewInsert(before.page, before.x, before.top, "!"), /read-only/);
        }
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        source.free();
      }
    }
  } finally {
    session.free();
  }
});

test("style-only face changes reflow inherited paragraphs and empty rows", async () => {
  const secondFont = await readFile(new URL(
    "../../crates/rocx-layout/tests/fonts/NotoSans-subset.ttf", import.meta.url));
  const session = wasm.ExperimentalLayoutSession.withDirectFonts(
    "Layout Primary", font, "Layout Alternate", secondFont, fixture.fontSize);
  try {
    for (const [i, suffix] of ["", "-alt"].entries()) {
      const bytes = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/physical-inherited-faces${suffix}.docx`, import.meta.url));
      const source = session.openDirectFontPages(bytes);
      const geometry = source.geometry();
      try {
        const native = fixture.inheritedFonts[i];
        checkPhysical(geometry, native.snapshot, i + 1);
        assert.deepEqual([0, 1, 2, 3].map((p) => geometry.paragraphFontSlot(p)), native.slots);
        assert.deepEqual(native.slots, i ? [0, 0, 1, 0] : [0, 1, 1, 1]);
        const caret = geometry.caretBox({ paragraph: 1, offset: 2 }, "downstream");
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        source.free();
      }
    }
  } finally {
    session.free();
  }
});

test("sectioned face selection preserves page metrics, body hits, and preview bytes", async () => {
  const secondFont = await readFile(new URL(
    "../../crates/rocx-layout/tests/fonts/NotoSans-subset.ttf", import.meta.url));
  const session = wasm.ExperimentalLayoutSession.withDirectFonts(
    "Layout Primary", font, "Layout Alternate", secondFont, fixture.fontSize);
  const legacy = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const wrongNames = wasm.ExperimentalLayoutSession.withDirectFonts(
    "Layout Primary", font, "Wrong Alternate", secondFont, fixture.fontSize);
  try {
    for (const [i, suffix] of ["", "-alt"].entries()) {
      const bytes = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/physical-sectioned-faces${suffix}.docx`, import.meta.url));
      assert.throws(() => legacy.openDirectFontSectionPages(bytes),
        (error) => error.message === "direct font opening requires a two-face catalog");
      const missing = i ? 3 : 2;
      assert.throws(() => wrongNames.openDirectFontSectionPages(bytes),
        (error) => error.message === `body block ${missing}: unknown direct font "Layout Alternate"`);
      assert.throws(() => session.openSizedSectionPages(bytes), /w:rFonts/);
      const source = session.openDirectFontSectionPages(bytes);
      const geometry = source.geometry();
      try {
        const native = fixture.sectionedFonts[i];
        checkPhysical(geometry, native.snapshot, i + 1);
        assert.deepEqual(native.metrics.map((_, page) => geometry.pageMetrics(page)), native.metrics);
        assert.deepEqual(native.slots.map((_, p) => geometry.paragraphFontSlot(p)), native.slots);
        const caret = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
        assert.equal(geometry.pageMetrics(caret.page).section, 1);
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
        if (!i) {
          const missingGlyph = source.previewInsert(caret.page, caret.x, caret.top, "😀");
          assert.throws(() => session.openDirectFontSectionPages(missingGlyph),
            (error) => error.message === "paragraph 2: missing font glyph at scalar offset 2");
        }
      } finally {
        geometry.free();
        source.free();
      }
    }
  } finally {
    wrongNames.free();
    legacy.free();
    session.free();
  }
});

test("direct DOCX faces share a page without sharing shape or font identity", async () => {
  const secondFont = await readFile(new URL(
    "../../crates/rocx-layout/tests/fonts/NotoSans-subset.ttf", import.meta.url));
  assert.throws(() => wasm.ExperimentalLayoutSession.withDirectFonts(
    "Duplicate", font, "Duplicate", secondFont, fixture.fontSize), /distinct nonempty/);
  const session = wasm.ExperimentalLayoutSession.withDirectFonts(
    "Layout Primary", font, "Layout Alternate", secondFont, fixture.fontSize);
  try {
    for (const [revision, suffix] of ["", "-alt"].entries()) {
      const bytes = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/physical-direct-faces${suffix}.docx`, import.meta.url));
      const opened = session.openDirectFontPages(bytes);
      const geometry = opened.geometry();
      try {
        const native = fixture.directFonts[revision];
        checkPhysical(geometry, native.snapshot, revision + 1);
        assert.deepEqual([0, 1, 2].map((p) => geometry.paragraphFontSlot(p)), native.slots);
        assert.deepEqual(native.slots, [0, revision, 1]);
        assert.equal(geometry.paragraphFontSlot(3), undefined);
        assert.throws(() => geometry.paragraphFontSlot(-1), /paragraph/);
        const caret = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
        assert.deepEqual([...opened.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        opened.free();
      }
    }
  } finally {
    session.free();
  }
});

test("application corpus fails with the native located layout diagnostic", async () => {
  const secondFont = await readFile(new URL(
    "../../crates/rocx-layout/tests/fonts/NotoSans-subset.ttf", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const named = wasm.ExperimentalLayoutSession.withDirectFonts(
    "DejaVu Sans", font, "Layout Alternate", secondFont, fixture.fontSize);
  try {
    const cases = ["writer-single-column.docx", "writer-two-columns.docx"];
    for (const [i, name] of cases.entries()) {
      const docx = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/application-corpus/${name}`, import.meta.url));
      assert.throws(() => session.openSizedSectionPages(docx),
        (error) => error.message === fixture.writerCorpus[i].sized);
      assert.throws(() => named.openDirectFontSectionPages(docx),
        (error) => error.message === fixture.writerCorpus[i].named);
    }
  } finally {
    named.free();
    session.free();
  }
});

test("Writer inherited font slots keep ASCII geometry and reject other characters", async () => {
  const secondFont = await readFile(new URL(
    "../../crates/rocx-layout/tests/fonts/NotoSans-subset.ttf", import.meta.url));
  const session = wasm.ExperimentalLayoutSession.withDirectFonts(
    "DejaVu Sans", font, "Layout Alternate", secondFont, fixture.fontSize);
  const input = (suffix) => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/application-corpus/writer-inherited-fonts${suffix}.docx`,
    import.meta.url));
  try {
    const native = fixture.writerInheritedFonts;
    const cases = [
      ["-latin-only", native.control, null],
      ["", native.snapshot, native.export],
      ["-logical-start", native.logicalStart, native.logicalStartExport],
      ["-inline-break", native.inlineBreak, native.inlineBreakExport],
    ];
    for (const [i, [suffix, expected, exported]] of cases.entries()) {
      const source = session.openDirectFontSectionPages(await input(suffix));
      const geometry = source.geometry();
      try {
        checkPhysical(geometry, expected, i + 1);
        assert.equal(geometry.pageCount, 2);
        if (!i) continue;
        assert.equal(geometry.reuse.pageHits, 2);
        assert.deepEqual([0, 1, 2].map((p) => geometry.paragraphFontSlot(p)), [0, 0, 0]);
        const paragraph = suffix === "-inline-break" ? 1 : 2;
        const caret = geometry.caretBox({ paragraph, offset: 2 }, "downstream");
        assert.deepEqual(geometry.hitTest(caret.page, caret.x, caret.top),
          { revision: i + 1, paragraph, offset: 2 });
        if (suffix === "-inline-break") {
          assert.equal(caret.page, 1);
          const end = geometry.caretBox({ paragraph: 0, offset: 31 }, "downstream");
          assert.equal(end.page, 0);
          assert.throws(() => source.previewInsert(end.page, end.x, end.top, "!"),
            /inline page-break paragraphs are read-only/);
        }
        if (!suffix) {
          for (const [index, text] of ["中", "क", "א", "é"].entries()) {
            const preview = source.previewInsert(caret.page, caret.x, caret.top, text);
            assert.throws(() => session.openDirectFontSectionPages(preview),
              (error) => error.message === native.diagnostics[index]);
          }
        }
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], exported);
      } finally {
        geometry.free();
        source.free();
      }
    }
  } finally {
    session.free();
  }
});

test("atomic ellipses match native bounds, paint slots and preview bytes", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    const folder = "../../crates/rocx-layout/tests/fixtures/";
    for (const [i, name] of ["fit", "recolor", "spill"].entries()) {
      const bytes = await readFile(new URL(`${folder}physical-inline-ellipse-${name}.docx`, import.meta.url));
      const opened = session.openSizedSectionPages(bytes);
      const g = opened.geometry();
      try {
        const native = fixture.ellipses.cases[i];
        checkPhysical(g, native.snapshot, i + 1);
        assert.deepEqual(native.ellipses.map((_, page) => g.pageEllipses(page)), native.ellipses);
        assert.equal(g.pageEllipses(g.pageCount), undefined);
        const page = name === "spill" ? 1 : 0;
        const [shape] = g.pageEllipses(page);
        assert.equal(g.hitTest(page, shape.x + 10, shape.top + 10), undefined);
        assert.deepEqual(g.pageImages(page), []);
        if (name === "recolor") assert.equal(g.reuse.pageHits, g.pageCount);
        const caret = g.caretBox({ paragraph: 2, offset: 2 }, "downstream");
        assert.deepEqual([...opened.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        g.free();
        opened.free();
      }
    }
    const docx = await readFile(new URL(`${folder}application-corpus/writer-inline-ellipse.docx`, import.meta.url));
    assert.throws(() => session.openSizedSectionPages(docx),
      (error) => error.message === fixture.ellipses.rejected);
  } finally {
    session.free();
  }
});

test("first/even story links retain owner URLs after a body edit moves the next section", async () => {
  const input = kind => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-variant-story-links-${kind}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const native = fixture.variantLinks;
  function pages(source, expected, inspect = () => {}) {
    const g = source.geometry();
    try {
      assert.equal(g.pageCount, expected.length);
      for (const [page, record] of expected.entries()) {
        assert.equal(g.pageMetrics(page).section, record.section);
        assert.equal(session.paintPageSvg(g, page), record.svg);
        for (const role of ["header", "footer"]) {
          const story = g.pageStory(page, role);
          assert.equal(story.partName, record[role].part_name);
          assert.equal(story.inherited, record[role].inherited);
          assert.deepEqual(story.links, record[role].links);
          for (const { left, top } of story.links) assert.equal(g.hitTest(page, left, top), undefined);
        }
      }
      return inspect(g);
    } finally {
      g.free();
    }
  }
  try {
    const opened = session.openSizedSectionPages(await input("linked"));
    let preview;
    try {
      preview = pages(opened, native.initial, g => {
        const caret = g.caretBox({ paragraph: 5, offset: 5 }, "downstream");
        return opened.previewInsert(caret.page, caret.x, caret.top, " Alpha".repeat(24));
      });
    } finally {
      opened.free();
    }
    assert.deepEqual([...preview], native.export);
    const edited = session.openSizedSectionPages(preview);
    try {
      pages(edited, native.reflow, g => {
        const later = native.reflow.findIndex(({ section }) => section === 1);
        assert.ok(later > 3);
        for (const [role, owner] of [["header", 1], ["footer", 0]]) {
          const links = g.pageStory(later, role).links;
          assert.ok(links.length > 0);
          assert.ok(links.every(r => r.target === `https://example.invalid/${owner}-first-${role}`));
        }
      });
    } finally {
      edited.free();
    }
    const bad = await input("non-http");
    assert.throws(() => session.openSizedSectionPages(bad), { message: native.rejected });
  } finally {
    session.free();
  }
});

test("floating box sheet, source protection, and repagination match native", async () => {
  const input = kind => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-floating-textbox-${kind}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [i, kind] of ["normal", "short"].entries()) {
      const opened = session.openSizedSectionPages(await input(kind));
      const g = opened.geometry();
      try {
        const native = fixture.floatingBoxes.cases[i];
        assert.equal(g.pageCount, native.pages.length);
        assert.deepEqual(native.pages.map((_, p) => g.pageTextBoxes(p)), native.pages);
        const [box] = g.pageTextBoxes(i);
        assert.equal(box.floating, true);
        assert.equal(g.hitTest(i, box.x + box.lines[0].label.x, box.top + box.lines[0].label.baseline), undefined);
        const anchor = g.caretBox({ paragraph: 6, offset: 0 }, "downstream");
        assert.equal(anchor.page, i);
        assert.throws(() => opened.previewInsert(i, anchor.x, anchor.top, "!"), /floating text box anchor paragraphs are read-only/);
        const prefix = g.caretBox({ paragraph: 0, offset: 1 }, "downstream");
        const edit = opened.previewInsert(prefix.page, prefix.x, prefix.top, " Alpha".repeat(24));
        assert.deepEqual([...edit], native.export);
        const moved = session.openSizedSectionPages(edit);
        const movedGeometry = moved.geometry();
        try {
          assert.equal(movedGeometry.caretBox({ paragraph: 6, offset: 0 }, "downstream").page, native.newPage);
          assert.deepEqual(movedGeometry.pageTextBoxes(native.newPage), [box]);
          assert.deepEqual(movedGeometry.pageTextBoxes(0), []);
        } finally {
          movedGeometry.free();
          moved.free();
        }
      } finally {
        g.free();
        opened.free();
      }
    }
    for (const [i, kind] of ["behind", "square", "beyond-page"].entries()) {
      const bytes = await input(kind);
      assert.throws(() => session.openSizedSectionPages(bytes), { message: fixture.floatingBoxes.rejected[i] });
    }
  } finally {
    session.free();
  }
});

test("shape and inline text box geometry, non-body hits and neighboring previews match native", async () => {
  const input = kind => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-labeled-shape-${kind}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [i, kind] of ["rectangle", "ellipse", "textbox-wide", "textbox-mixed"].entries()) {
      const opened = session.openSizedSectionPages(await input(kind));
      const g = opened.geometry();
      try {
        const native = fixture.labeledShapes.cases[i];
        assert.equal(g.pageCount, native.pages.length);
        assert.deepEqual(native.pages.map((_, i) => ({
          shapes: g.pageLabeledShapes(i), boxes: g.pageTextBoxes(i),
        })), native.pages);
        assert.equal(g.pageLabeledShapes(g.pageCount), undefined);
        assert.equal(g.pageTextBoxes(g.pageCount), undefined);
        const [shape] = [...g.pageLabeledShapes(0), ...g.pageTextBoxes(0)];
        assert.equal(g.hitTest(0, shape.x + shape.width / 2, shape.top + shape.height / 2), undefined);
        const caret = g.caretBox({ paragraph: 2, offset: 2 }, "downstream");
        assert.deepEqual([...opened.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        g.free();
        opened.free();
      }
    }
    for (const [i, kind] of ["textbox-tiny", "textbox", "floating", "oversize"].entries()) {
      const bytes = await input(kind);
      assert.throws(() => session.openSizedSectionPages(bytes), { message: fixture.labeledShapes.rejected[i] });
    }
  } finally {
    session.free();
  }
});

test("standalone chart plots, non-body hits and neighboring previews match native", async () => {
  const input = kind => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-column-chart-${kind}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [i, kind] of ["positive", "negative", "fractional", "wider", "zero"].entries()) {
      const opened = session.openSizedSectionPages(await input(kind));
      const g = opened.geometry();
      try {
        const native = fixture.charts.cases[i];
        assert.equal(g.pageCount, native.pages.length);
        assert.deepEqual(native.pages.map((_, i) => g.pageCharts(i)), native.pages);
        assert.equal(g.pageCharts(g.pageCount), undefined);
        const [chart] = g.pageCharts(0);
        if (kind === "zero") assert.equal(chart.columns[1].bar, undefined);
        const { left, top } = chart.columns[0].bar;
        assert.equal(g.hitTest(0, chart.x + left, chart.top + top), undefined);
        const caret = g.caretBox({ paragraph: 2, offset: 2 }, "downstream");
        assert.deepEqual([...opened.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        g.free();
        opened.free();
      }
    }
    for (const [i, kind] of ["precision", "axis-mismatch", "tiny"].entries()) {
      const bytes = await input(kind);
      assert.throws(() => session.openSizedSectionPages(bytes), { message: fixture.charts.rejected[i] });
    }
  } finally {
    session.free();
  }
});

test("stacked fraction geometry, non-body hits and neighboring preview match native", async () => {
  const input = kind => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-math-fraction-${kind}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    const opened = session.openSizedSectionPages(await input("stacked"));
    const g = opened.geometry();
    try {
      const native = fixture.fraction;
      assert.equal(g.pageCount, native.pages.length);
      assert.deepEqual(native.pages.map((_, i) => g.pageFractions(i)), native.pages);
      assert.equal(g.pageFractions(g.pageCount), undefined);
      const [fraction] = g.pageFractions(0);
      assert.equal(g.hitTest(0, fraction.x + Math.floor(fraction.width / 2), fraction.top + fraction.rule_top), undefined);
      const caret = g.caretBox({ paragraph: 2, offset: 2 }, "downstream");
      assert.deepEqual([...opened.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      for (const [i, kind] of ["linear", "mixed", "small"].entries()) {
        const bytes = await input(kind);
        assert.throws(() => session.openSizedSectionPages(bytes), { message: native.rejected[i] });
      }
    } finally {
      g.free();
      opened.free();
    }
  } finally {
    session.free();
  }
});

test("two-level lists restart per parent and repaint without repaginating", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [i, suffix] of ["", "-alt"].entries()) {
      const docx = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/physical-two-level-lists${suffix}.docx`, import.meta.url));
      const source = session.openSizedSectionPages(docx);
      const geometry = source.geometry();
      try {
        const native = fixture.nestedLists[i];
        checkPhysical(geometry, native.snapshot, i + 1);
        if (i) assert.equal(geometry.reuse.pageHits, geometry.pageCount);
        const texts = native.labels.flatMap((labels, page) => {
          const actual = geometry.pageListLabels(page);
          assert.deepEqual(actual, labels.map(({ glyphs, ...label }) => ({
            ...label,
            glyphs: glyphs.map(({ font_size, font_slot, ...glyph }) => ({
              ...glyph, fontSize: font_size, fontSlot: font_slot,
            })),
          })));
          return actual.map(({ text }) => text);
        });
        const child = 3 + i;
        assert.deepEqual(texts, ["2.", `2.${child}.`, "2.", `2.${child}.`, `2.${child + 1}.`, "3.", `3.${child}.`]);
        const caret = geometry.caretBox({ paragraph: 3, offset: 5 }, "downstream");
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        source.free();
      }
    }
  } finally {
    session.free();
  }
});

test("nine-level decimal lists and a numbering style alias preserve body pages", async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    const files = ["deep-decimal", "deep-decimal-alt", "numbering-alias-direct", "numbering-alias-alias", "numbering-alias-override"];
    for (const [i, file] of files.entries()) {
      const docx = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/physical-${file}.docx`, import.meta.url));
      const source = session.openSizedSectionPages(docx);
      const geometry = source.geometry();
      try {
        const native = fixture.deepLists[i];
        checkPhysical(geometry, native.snapshot, i + 1);
        if (i) assert.equal(geometry.reuse.pageHits, geometry.pageCount);
        const texts = new Map();
        for (const [page, labels] of native.labels.entries()) {
          const actual = geometry.pageListLabels(page);
          assert.deepEqual(actual, labels.map(({ glyphs, ...label }) => ({
            ...label,
            glyphs: glyphs.map(({ font_size, font_slot, ...g }) => ({
              ...g, fontSize: font_size, fontSlot: font_slot,
            })),
          })));
          for (const label of actual) {
            texts.set(label.paragraph, label.text);
            const caret = geometry.caretBox({ paragraph: label.paragraph, offset: 0 }, "downstream");
            assert.equal(geometry.hitTest(page, label.x, caret.top), undefined);
          }
        }
        const start = i === 1 || file.endsWith("-override") ? 7 : 3;
        assert.equal(texts.get(8), `2.1.1.1.1.1.1.1.${start}.`);
        assert.equal(texts.get(14), `2.1.1.1.1.1.1.2.${start}.`);
        assert.equal(texts.get(15), "2.2.");
        assert.equal(texts.has(11), false);
        const caret = geometry.caretBox({ paragraph: 3, offset: 5 }, "downstream");
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        source.free();
      }
    }
    for (const [i, mode] of ["missing", "loop"].entries()) {
      const bytes = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/physical-numbering-alias-${mode}.docx`, import.meta.url));
      assert.throws(() => session.openSizedSectionPages(bytes), { message: fixture.deepListRejections[i] });
    }
  } finally {
    session.free();
  }
});

test("catalog bullet aliases use the first-row default tab without shifting continuations", async () => {
  const input = mode => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-catalog-numbering-${mode}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [i, mode] of ["bullets", "bullets-tab-480"].entries()) {
      const opened = session.openSizedSectionPages(await input(mode));
      const geometry = opened.geometry();
      try {
        const native = fixture.catalogBullets.cases[i];
        checkPhysical(geometry, native.snapshot, i + 1);
        const seen = [];
        for (const [page, expected] of native.labels.entries()) {
          const actual = geometry.pageListLabels(page);
          assert.deepEqual(actual, expected.map(({ glyphs, ...label }) => ({
            ...label,
            glyphs: glyphs.map(({ font_size, font_slot, ...g }) => ({
              ...g, fontSize: font_size, fontSlot: font_slot,
            })),
          })));
          for (const label of actual) {
            assert.equal(label.text, "•");
            seen.push(label.paragraph);
            const caret = geometry.caretBox({ paragraph: label.paragraph, offset: 0 }, "downstream");
            assert.deepEqual([label.x, caret.x], [640, (i === 0 ? 46 : 34) * 64]);
            assert.equal(geometry.hitTest(page, label.x, caret.top), undefined);
          }
          const { rows } = geometry.page(page);
          for (let r = 0; r < rows.length; r += 6) {
            if (rows[r + 1] > 0) assert.equal(rows[r + 2], 640);
          }
        }
        assert.deepEqual(seen, [0, 1, 2]);
        const caret = geometry.caretBox({ paragraph: 1, offset: 5 }, "downstream");
        assert.deepEqual([...opened.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        opened.free();
      }
    }
    for (const [i, mode] of ["deep", "replacement"].entries()) {
      const bytes = await input(mode);
      assert.throws(() => session.openSizedSectionPages(bytes), { message: fixture.catalogBullets.rejected[i] });
    }
    const replacement = session.openSizedSectionPages(await input("replacement-ascii"));
    const geometry = replacement.geometry();
    try {
      const native = fixture.catalogBullets.replacement;
      checkPhysical(geometry, native.snapshot, 3);
      const [label] = geometry.pageListLabels(0);
      assert.equal(label.text, "(vi)");
      const first = geometry.caretBox({ paragraph: 0, offset: 0 }, "downstream");
      assert.deepEqual([label.x, first.x], [640, 46 * 64]);
      assert.equal(geometry.hitTest(0, label.x, first.top), undefined);
      const caret = geometry.caretBox({ paragraph: 0, offset: 5 }, "downstream");
      assert.deepEqual([...replacement.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
    } finally {
      geometry.free();
      replacement.free();
    }
  } finally {
    session.free();
  }
});

test("list separators place first-row text without adding source characters", async () => {
  const input = mode => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-list-suffix-${mode}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    const starts = [];
    for (const [i, mode] of ["tab", "space", "nothing"].entries()) {
      const opened = session.openSizedSectionPages(await input(mode));
      const geometry = opened.geometry();
      try {
        const native = fixture.listSuffixes[i];
        checkPhysical(geometry, native.snapshot, i + 1);
        const first = geometry.caretBox({ paragraph: 1, offset: 0 }, "downstream");
        starts.push(first.x);
        const label = geometry.pageListLabels(first.page).find(label => label.paragraph === 1);
        assert.deepEqual([label.x, label.text], [640, "11."]);
        assert.equal(geometry.hitTest(first.page, label.x, first.top), undefined);
        assert.deepEqual(geometry.hitPosition(first.page, first.x, first.top)?.point, { paragraph: 1, offset: 0 });
        const caret = geometry.caretBox({ paragraph: 3, offset: 5 }, "downstream");
        assert.deepEqual([...opened.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        opened.free();
      }
    }
    assert.equal(starts[0], 46 * 64);
    assert.equal(starts[1] - starts[2], 244);
  } finally {
    session.free();
  }
});

test("the exact catalog numbering uses the pinned oblique face for the effective root only", async () => {
  const oblique = await readFile(new URL("../../crates/rocx-layout/tests/fonts/DejaVuSans-Oblique-subset.ttf", import.meta.url));
  const input = await readFile(new URL("../../crates/rocx-layout/tests/fixtures/physical-catalog-numbering-deep-wide.docx", import.meta.url));
  assert.throws(() => wasm.ExperimentalLayoutSession.withNumberingOblique(font, font), /pinned DejaVu Sans Book\/Oblique/);
  const session = wasm.ExperimentalLayoutSession.withNumberingOblique(font, oblique);
  const opened = session.openSizedSectionPages(input);
  const geometry = opened.geometry();
  try {
    const native = fixture.catalogOblique;
    checkPhysical(geometry, native.snapshot, 1);
    for (const [page, labels] of native.labels.entries()) {
      assert.deepEqual(geometry.pageListLabels(page), labels.map(({ glyphs, ...label }) => ({
        ...label,
        glyphs: glyphs.map(({ font_size, font_slot, ...g }) => ({ ...g, fontSize: font_size, fontSlot: font_slot })),
      })));
      for (const label of geometry.pageListLabels(page)) {
        assert(label.glyphs.every(g => g.fontSlot === Number(label.paragraph === 0)));
        const caret = geometry.caretBox({ paragraph: label.paragraph, offset: 0 }, "downstream");
        assert.equal(geometry.hitTest(page, label.x, caret.top), undefined);
      }
    }
    const edit = geometry.caretBox({ paragraph: 3, offset: 5 }, "downstream");
    assert.deepEqual([...opened.previewInsert(edit.page, edit.x, edit.top, "!")], native.export);
  } finally {
    geometry.free();
    opened.free();
    session.free();
  }
});

test("the unstyled catalog geometry paints all nine levels without making labels source text", async () => {
  const input = mode => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-catalog-numbering-deep-${mode}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    const opened = session.openSizedSectionPages(await input("wide-unstyled"));
    const geometry = opened.geometry();
    try {
      const native = fixture.catalogIndentOnly.case;
      checkPhysical(geometry, native.snapshot, 1);
      const records = [];
      for (const [page, labels] of native.labels.entries()) {
        const actual = geometry.pageListLabels(page);
        assert.deepEqual(actual.map(({ paragraph, text, x }) => [paragraph, text, x]),
          labels.map(({ paragraph, text, x }) => [paragraph, text, x]));
        records.push(...actual.map(({ paragraph, text }) => [paragraph, text]));
        for (const { paragraph, x } of actual) {
          const caret = geometry.caretBox({ paragraph, offset: 0 }, "downstream");
          assert.equal(geometry.hitTest(page, x, caret.top), undefined);
          assert.deepEqual(geometry.hitPosition(page, caret.x, caret.top)?.point, { paragraph, offset: 0 });
        }
      }
      assert.deepEqual(records.map(([, text]) => text), ["g)", "(4)", ...Array(6).fill("1."), "0."]);
      assert.equal(geometry.caretBox({ paragraph: 0, offset: 0 }, "downstream").x, 56 * 64 + 244);
      const edit = geometry.caretBox({ paragraph: 3, offset: 5 }, "downstream");
      assert.deepEqual([...opened.previewInsert(edit.page, edit.x, edit.top, "!")], native.export);
    } finally {
      geometry.free();
      opened.free();
    }
    const styled = await input("wide");
    assert.throws(() => session.openSizedSectionPages(styled), { message: fixture.catalogIndentOnly.rejection });
  } finally {
    session.free();
  }
});

test("a repeated numbered header and footer keep local labels out of body hits", async () => {
  const input = await readFile(new URL("../../crates/rocx-layout/tests/fixtures/physical-numbered-margin-story.docx", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const opened = session.openSizedSectionPages(input);
  const geometry = opened.geometry();
  try {
    const native = fixture.numberedMarginStory;
    checkPhysical(geometry, native.snapshot, 1);
    for (const [page, expected] of native.pages.entries()) {
      for (const [i, kind] of ["header", "footer"].entries()) {
        const story = geometry.pageStory(page, kind);
        assert.deepEqual([...story.geometry.rows], expected[i].rows.flatMap(
          ({ paragraph, line, x, top, baseline, bottom }) => [paragraph, line, x, top, baseline, bottom]));
        assert.deepEqual(story.listLabels, expected[i].list_labels);
        assert.equal(story.partName, expected[i].part_name);
        assert.equal(story.inherited, expected[i].inherited);
        assert.deepEqual(story.listLabels.map(label => label.text), i === 0 ? ["4.", "5."] : ["4."]);
        for (const label of story.listLabels) {
          const row = expected[i].rows.find(row => row.paragraph === label.paragraph && row.line === 0);
          assert.equal(geometry.hitTest(page, label.x, row.top), undefined);
        }
      }
    }
    const edit = geometry.caretBox({ paragraph: 7, offset: 0 }, "downstream");
    assert.deepEqual([...opened.previewInsert(edit.page, edit.x, edit.top, "!")], native.export);
  } finally {
    geometry.free();
    opened.free();
    session.free();
  }
});

test("numbered table cells paint separate counters without body hits", async () => {
  const input = mode => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-numbered-table-cells-${mode}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    const opened = session.openSizedSectionPages(await input("separate"));
    const geometry = opened.geometry();
    try {
      const native = fixture.numberedTableCells.case;
      checkPhysical(geometry, native.snapshot, 1);
      const texts = [];
      for (const [page, expected] of native.pages.entries()) {
        const tables = geometry.pageTableRows(page);
        assert.deepEqual(tables, expected);
        for (const row of tables) {
          for (const cell of row.cells) {
            const first = cell.rows[0];
            texts.push(cell.label.text);
            assert.equal(first.x - cell.label.x, 14 * 64);
            assert.equal(geometry.hitTest(page, cell.label.x, first.top), undefined);
            assert.equal(geometry.hitTest(page, first.x, first.top), undefined);
          }
        }
      }
      assert.deepEqual(texts, ["4.", "4.", "5.", "5."]);
      const edit = geometry.caretBox({ paragraph: 2, offset: 2 }, "downstream");
      assert.deepEqual([...opened.previewInsert(edit.page, edit.x, edit.top, "!")], native.export);
    } finally {
      geometry.free();
      opened.free();
    }
    const shared = await input("shared");
    assert.throws(() => session.openSizedSectionPages(shared), { message: fixture.numberedTableCells.rejection });
  } finally {
    session.free();
  }
});

test("a nested replacement can change the alignment and separator of its default gutter", async () => {
  const input = mode => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-nested-list-gutters-${mode}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    const positions = [];
    for (const [i, mode] of ["base", "replacement"].entries()) {
      const opened = session.openSizedSectionPages(await input(mode));
      const geometry = opened.geometry();
      try {
        const native = fixture.nestedListGutters[i];
        checkPhysical(geometry, native.snapshot, i + 1);
        const actual = new Map();
        for (const [page, labels] of native.labels.entries()) {
          assert.deepEqual(geometry.pageListLabels(page).map(({ paragraph, text, x }) => [paragraph, text, x]),
            labels.map(({ paragraph, text, x }) => [paragraph, text, x]));
          for (const { paragraph, text, x } of labels) {
            const caret = geometry.caretBox({ paragraph, offset: 0 }, "downstream");
            assert.equal(caret.page, page);
            assert.equal(geometry.hitTest(page, x, caret.top), undefined);
            assert.deepEqual(geometry.hitPosition(page, caret.x, caret.top)?.point, { paragraph, offset: 0 });
            actual.set(paragraph, [text, x, caret.x]);
          }
        }
        positions.push(actual);
        const edit = geometry.caretBox({ paragraph: 3, offset: 5 }, "downstream");
        assert.deepEqual([...opened.previewInsert(edit.page, edit.x, edit.top, "!")], native.export);
      } finally {
        geometry.free();
        opened.free();
      }
    }
    const [base, replacement] = positions;
    assert.equal(base.get(1)[0], "1.");
    assert.equal(base.get(1)[2], 72 * 64);
    assert.deepEqual(replacement.get(1).slice(0, 2), ["(4)", 36 * 64]);
    assert.equal(replacement.get(3)[2], 36 * 64 + 244);
    assert.equal(replacement.get(17)[0], "(4)");
    assert.deepEqual(base.get(10), replacement.get(10));
  } finally {
    session.free();
  }
});

test("bounded numbering punctuation changes generated labels, not ancestor counter formats", async () => {
  const input = mode => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-numbering-punctuation-${mode}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    const opened = session.openSizedSectionPages(await input("current"));
    const geometry = opened.geometry();
    try {
      const native = fixture.numberingPunctuation.current;
      checkPhysical(geometry, native.snapshot, 1);
      const labels = new Map();
      for (const [page, expected] of native.labels.entries()) {
        const actual = geometry.pageListLabels(page).map(({ paragraph, text }) => [paragraph, text]);
        assert.deepEqual(actual, expected.map(({ paragraph, text }) => [paragraph, text]));
        for (const [paragraph, text] of actual) labels.set(paragraph, text);
      }
      assert.deepEqual([0, 1, 2, 15].map(i => labels.get(i)), ["b)", "(4)", "b.IV.1.", "(5)"]);
      const edit = geometry.caretBox({ paragraph: 3, offset: 5 }, "downstream");
      assert.deepEqual([...opened.previewInsert(edit.page, edit.x, edit.top, "!")], native.export);
    } finally {
      geometry.free();
      opened.free();
    }
    const ancestor = await input("ancestor");
    assert.throws(() => session.openSizedSectionPages(ancestor), { message: fixture.numberingPunctuation.rejection });
  } finally {
    session.free();
  }
});

test("physical numbering alignment keeps the first-row tab and body hits fixed", async () => {
  const input = mode => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-numbering-alignment-${mode}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    const origins = [];
    for (const [i, mode] of ["left", "center", "right"].entries()) {
      const opened = session.openSizedSectionPages(await input(mode));
      const geometry = opened.geometry();
      try {
        const native = fixture.numberingAlignment.cases[i];
        checkPhysical(geometry, native.snapshot, i + 1);
        const first = geometry.caretBox({ paragraph: 1, offset: 0 }, "downstream");
        const label = geometry.pageListLabels(first.page).find(value => value.paragraph === 1);
        origins.push(label.x);
        assert.equal(label.x, native.labels[first.page].find(value => value.paragraph === 1).x);
        assert.equal(first.x, 72 * 64);
        assert.equal(geometry.hitTest(first.page, label.x, first.top), undefined);
        assert.deepEqual(geometry.hitPosition(first.page, first.x, first.top)?.point, { paragraph: 1, offset: 0 });
        const edit = geometry.caretBox({ paragraph: 3, offset: 5 }, "downstream");
        assert.deepEqual([...opened.previewInsert(edit.page, edit.x, edit.top, "!")], native.export);
      } finally {
        geometry.free();
        opened.free();
      }
    }
    assert.equal(origins[0], 36 * 64);
    assert(origins[0] > origins[1] && origins[1] > origins[2]);
    assert.equal(origins[0] - origins[1], Math.floor((origins[0] - origins[2]) / 2));
    const outside = await input("outside");
    assert.throws(() => session.openSizedSectionPages(outside), { message: fixture.numberingAlignment.rejection });
  } finally {
    session.free();
  }
});

test("implicit numbering depth and a heading association do not restyle direct paragraphs", async () => {
  const input = mode => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-numbering-heading-${mode}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [i, mode] of ["implicit", "associated"].entries()) {
      const opened = session.openSizedSectionPages(await input(mode));
      const geometry = opened.geometry();
      try {
        const native = fixture.associatedHeading.cases[i];
        checkPhysical(geometry, native.snapshot, i + 1);
        assert.deepEqual(native.labels, fixture.deepLists[0].labels);
        for (const [page, labels] of native.labels.entries()) {
          assert.deepEqual(geometry.pageListLabels(page), labels.map(({ glyphs, ...label }) => ({
            ...label,
            glyphs: glyphs.map(({ font_size, font_slot, ...g }) => ({
              ...g, fontSize: font_size, fontSlot: font_slot,
            })),
          })));
        }
        const caret = geometry.caretBox({ paragraph: 3, offset: 5 }, "downstream");
        assert.deepEqual([...opened.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        opened.free();
      }
    }
    const bytes = await input("missing");
    assert.throws(() => session.openSizedSectionPages(bytes), { message: fixture.associatedHeading.rejection });
  } finally {
    session.free();
  }
});

test("multiple concrete level overrides keep separate counters and ignore slot order", async () => {
  const input = mode => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-multilevel-overrides-${mode}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [i, mode] of ["ordered", "reordered"].entries()) {
      const opened = session.openSizedSectionPages(await input(mode));
      const geometry = opened.geometry();
      try {
        const native = fixture.multilevelOverrides.cases[i];
        checkPhysical(geometry, native.snapshot, i + 1);
        const texts = new Map();
        for (const [page, expected] of native.labels.entries()) {
          const actual = geometry.pageListLabels(page);
          assert.deepEqual(actual, expected.map(({ glyphs, ...label }) => ({
            ...label,
            glyphs: glyphs.map(({ font_size, font_slot, ...g }) => ({
              ...g, fontSize: font_size, fontSlot: font_slot,
            })),
          })));
          for (const label of actual) {
            texts.set(label.paragraph, label.text);
            const caret = geometry.caretBox({ paragraph: label.paragraph, offset: 0 }, "downstream");
            assert.equal(geometry.hitTest(page, label.x, caret.top), undefined);
          }
        }
        assert.deepEqual([0, 1, 8, 9, 15].map(p => texts.get(p)), ["7.", "iv.", "7.iv.1.1.1.1.1.1.0.", "2.", "2.2."]);
        const caret = geometry.caretBox({ paragraph: 3, offset: 5 }, "downstream");
        assert.deepEqual([...opened.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        opened.free();
      }
    }
    const bytes = await input("duplicate");
    assert.throws(() => session.openSizedSectionPages(bytes), { message: fixture.multilevelOverrides.rejected });
  } finally {
    session.free();
  }
});

test("explicit never-restart preserves nested counters without source offsets", async () => {
  const input = mode => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-numbering-restart-${mode}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const opened = session.openSizedSectionPages(await input("never"));
  const geometry = opened.geometry();
  try {
    const native = fixture.numberingRestart.list;
    checkPhysical(geometry, native.snapshot, 1);
    const texts = new Map();
    for (const [page, expected] of native.labels.entries()) {
      const actual = geometry.pageListLabels(page);
      assert.deepEqual(actual, expected.map(({ glyphs, ...label }) => ({
        ...label,
        glyphs: glyphs.map(({ font_size, font_slot, ...g }) => ({
          ...g, fontSize: font_size, fontSlot: font_slot,
        })),
      })));
      for (const label of actual) {
        texts.set(label.paragraph, label.text);
        const caret = geometry.caretBox({ paragraph: label.paragraph, offset: 0 }, "downstream");
        assert.equal(geometry.hitTest(page, label.x, caret.top), undefined);
      }
    }
    assert.equal(texts.get(14), "2.1.1.1.1.1.1.2.5.");
    assert.equal(texts.get(24), "3.1.1.1.1.1.1.1.6.");
    const caret = geometry.caretBox({ paragraph: 3, offset: 5 }, "downstream");
    assert.deepEqual([...opened.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
    const custom = session.openSizedSectionPages(await input("custom"));
    const customGeo = custom.geometry();
    try {
      const expected = fixture.numberingRestart.custom;
      checkPhysical(customGeo, expected.snapshot, 2);
      const changed = [];
      for (const [page, wanted] of expected.labels.entries()) {
        const actual = customGeo.pageListLabels(page);
        assert.deepEqual(actual.map(({ paragraph, text }) => [paragraph, text]),
          wanted.map(({ paragraph, text }) => [paragraph, text]));
        for (const { paragraph, text } of actual) {
          if (texts.get(paragraph) !== text) changed.push([paragraph, text]);
        }
      }
      assert.deepEqual(changed, [[24, "3.1.1.1.1.1.1.1.3."]]);
      const edit = customGeo.caretBox({ paragraph: 3, offset: 5 }, "downstream");
      assert.deepEqual([...custom.previewInsert(edit.page, edit.x, edit.top, "!")], expected.export);
    } finally {
      customGeo.free();
      custom.free();
    }
    for (const [i, mode] of ["invalid", "missing-parent"].entries()) {
      const bytes = await input(mode);
      assert.throws(() => session.openSizedSectionPages(bytes), { message: fixture.numberingRestart.rejected[i] });
    }
  } finally {
    geometry.free();
    opened.free();
    session.free();
  }
});

test("mixed list formats preserve counters through an explicit legal-numbering change", async () => {
  const input = mode => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-mixed-list-labels-${mode}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [i, mode] of ["mixed", "legal", "explicit-false"].entries()) {
      const opened = session.openSizedSectionPages(await input(mode));
      const geometry = opened.geometry();
      try {
        const native = fixture.mixedLists.cases[i];
        checkPhysical(geometry, native.snapshot, i + 1);
        const labels = new Map();
        for (const [page, expected] of native.labels.entries()) {
          const actual = geometry.pageListLabels(page);
          assert.deepEqual(actual, expected.map(({ glyphs, ...label }) => ({
            ...label,
            glyphs: glyphs.map(({ font_size, font_slot, ...g }) => ({
              ...g, fontSize: font_size, fontSlot: font_slot,
            })),
          })));
          for (const label of actual) {
            labels.set(label.paragraph, label.text);
            const caret = geometry.caretBox({ paragraph: label.paragraph, offset: 0 }, "downstream");
            assert.equal(geometry.hitTest(page, label.x, caret.top), undefined);
          }
        }
        assert.equal(labels.get(1), "iv.");
        assert.equal(labels.get(2), mode === "legal" ? "2.4.1." : "2.iv.1.");
        assert.equal(labels.get(8), "2.iv.1.1.1.1.1.1.3.");
        const caret = geometry.caretBox({ paragraph: 3, offset: 5 }, "downstream");
        assert.deepEqual([...opened.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        opened.free();
      }
    }
    const malformed = await input("forward-reference");
    assert.throws(() => session.openSizedSectionPages(malformed), { message: fixture.mixedLists.rejection });
  } finally {
    session.free();
  }
});

test("a concrete list-level replacement changes just its own counters", async () => {
  const input = mode => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-numbering-level-replacement-${mode}.docx`, import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    const cases = [
      ["plain", ["1.", "2.", "1.", "3.", "2."]],
      ["replacement", ["iv.", "v.", "1.", "vi.", "2."]],
      ["start", ["vi.", "vii.", "1.", "viii.", "2."]],
    ];
    for (const [i, [mode, texts]] of cases.entries()) {
      const opened = session.openSizedSectionPages(await input(mode));
      const geometry = opened.geometry();
      try {
        const native = fixture.numberingReplacements.cases[i];
        checkPhysical(geometry, native.snapshot, i + 1);
        const actual = native.labels.map((_, page) => geometry.pageListLabels(page));
        assert.deepEqual(actual.flat().map(label => label.text), texts);
        for (const [page, labels] of actual.entries()) {
          assert.deepEqual(labels, native.labels[page].map(({ glyphs, ...label }) => ({
            ...label,
            glyphs: glyphs.map(({ font_size, font_slot, ...g }) => ({
              ...g, fontSize: font_size, fontSlot: font_slot,
            })),
          })));
          for (const label of labels) {
            const caret = geometry.caretBox({ paragraph: label.paragraph, offset: 0 }, "downstream");
            assert.equal(geometry.hitTest(page, label.x, caret.top), undefined);
          }
        }
        const caret = geometry.caretBox({ paragraph: 3, offset: 5 }, "downstream");
        assert.deepEqual([...opened.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        opened.free();
      }
    }
    const malformed = await input("mismatched-level");
    assert.throws(() => session.openSizedSectionPages(malformed), { message: fixture.numberingReplacements.rejection });
  } finally {
    session.free();
  }
});

for (const [format, files, nativeRevisions, expected] of [
  ["roman", ["roman-lists", "roman-lists-lower"], fixture.romans,
    [["IV.", "V.", "IV.", "VI.", "V."], ["iv.", "v.", "iv.", "vi.", "v."]]],
  ["letter", ["letter-lists", "letter-lists-lower"], fixture.letters,
    [["Z.", "AA.", "Z.", "BB.", "AA."], ["z.", "aa.", "z.", "bb.", "aa."]]],
  ["bullet", ["decimal-lists", "bullet-lists"], fixture.bullets,
    [["1.", "2.", "1.", "3.", "2."], ["•", "•", "•", "•", "•"]]],
]) test(`${format} list formats repaint labels without changing body pages`, async () => {
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [i, file] of files.entries()) {
      const docx = await readFile(new URL(
        `../../crates/rocx-layout/tests/fixtures/physical-${file}.docx`, import.meta.url));
      const source = session.openSizedSectionPages(docx);
      const geometry = source.geometry();
      try {
        const native = nativeRevisions[i];
        checkPhysical(geometry, native.snapshot, i + 1);
        if (i) assert.equal(geometry.reuse.pageHits, geometry.pageCount);
        const texts = [];
        for (const [page, labels] of native.labels.entries()) {
          const actual = geometry.pageListLabels(page);
          assert.deepEqual(actual, labels.map(({ glyphs, ...label }) => ({
            ...label,
            glyphs: glyphs.map(({ font_size, font_slot, ...glyph }) => ({
              ...glyph, fontSize: font_size, fontSlot: font_slot,
            })),
          })));
          for (const label of actual) {
            assert.equal(geometry.hitTest(page, label.x, label.baseline), undefined);
            texts.push(label.text);
          }
        }
        assert.deepEqual(texts, expected[i]);
        const caret = geometry.caretBox({ paragraph: 3, offset: 5 }, "downstream");
        assert.deepEqual(geometry.hitTest(caret.page, caret.x, caret.top),
          { revision: i + 1, paragraph: 3, offset: 5 });
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        source.free();
      }
    }
  } finally {
    session.free();
  }
});

test("odd section start adds a real blank sheet without authoring positions", async () => {
  const docx = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/physical-odd-page-section.docx", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const source = session.openSizedSectionPages(docx);
  const geometry = source.geometry();
  try {
    const native = fixture.oddSection;
    checkPhysical(geometry, native.snapshot, 1);
    assert.deepEqual(native.pages.map((_, index) => geometry.isParityBlank(index)),
      [false, false, false, true, false]);
    assert.equal(geometry.isParityBlank(5), undefined);
    assert.deepEqual(geometry.pageMetrics(3), geometry.pageMetrics(2));
    assert.equal(geometry.pageStory(3, "header"), undefined);
    assert.equal(geometry.pageStory(3, "footer"), undefined);
    assert.equal(geometry.hitTest(3, 640, 3200), undefined);
    const caret = geometry.caretBox({ paragraph: 7, offset: 0 }, "downstream");
    assert.equal(caret.page, 4);
    assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
  } finally {
    geometry.free();
    source.free();
    session.free();
  }
});

for (const [name, native] of [
  ["variant", fixture.variants], ["colored", fixture.coloredStories], ["named", fixture.namedStories],
]) {
  test(`${name} story slots match native geometry, paint and preview bytes`, async () => {
    const docx = await readFile(new URL(
      `../../crates/rocx-layout/tests/fixtures/physical-${name}-page-stories.docx`, import.meta.url));
    const named = name === "named";
    const session = named ? wasm.ExperimentalLayoutSession.withDirectFonts(
      "Layout Primary", font, "Layout Alternate", await readFile(new URL(
        "../../crates/rocx-layout/tests/fonts/NotoSans-subset.ttf", import.meta.url)), fixture.fontSize)
      : new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
    const source = named ? session.openDirectFontSectionPages(docx) : session.openSizedSectionPages(docx);
    const geometry = source.geometry();
    try {
      checkPhysical(geometry, native.snapshot, 1);
      assert.equal(geometry.pageCount, 4);
      for (const [index, page] of native.pages.entries()) {
        const svg = session.paintPageSvg(geometry, index);
        assert.equal(svg, page.svg);
        assert.equal(/<use [^>]+ fill="#[0-9a-f]{6}"/.test(svg), name === "colored" || named && index !== 2);
        assert.deepEqual(geometry.pageGlyphColors(index), []);
        for (const kind of ["header", "footer"]) {
          const expected = page[kind];
          const story = geometry.pageStory(index, kind);
          if (expected === null) {
            assert.equal(story, undefined);
            continue;
          }
          assert.equal(story.partName, expected.part_name);
          assert.equal(story.inherited, expected.inherited);
          assert.deepEqual(story.glyphColors, expected.glyph_colors);
          assert.deepEqual(unpack(story.geometry), expected.rows.map(({ paragraph, line }) => ({
            paragraph, line, geometry: expected.layout.paragraphs[paragraph][line],
          })));
          const [, , x, top] = story.geometry.rows;
          assert.equal(geometry.hitTest(index, x, top), undefined);
        }
      }
      assert.equal(geometry.pageStory(0, "header").partName, geometry.pageStory(3, "header").partName);
      if (named) {
        assert.equal(geometry.paragraphFontSlot(0), 1);
        assert.equal(geometry.pageStory(1, "footer").partName, geometry.pageStory(3, "footer").partName);
        const dormant = await readFile(new URL(
          "../../crates/rocx-layout/tests/fixtures/physical-named-page-stories-dormant-alternate.docx",
          import.meta.url));
        assert.throws(() => session.openDirectFontSectionPages(dormant),
          /story requires primary font "Layout Primary", found "Layout Alternate"/);
      }
      const caret = geometry.caretBox(named ? { paragraph: 8, offset: 2 } : { paragraph: 7, offset: 0 },
        "downstream");
      assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
    } finally {
      geometry.free();
      source.free();
      session.free();
    }
  });
}

test("named inherited spacing matches native geometry, story paint and preview bytes", async () => {
  const readVariant = suffix => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-named-inherited-spacing-${suffix}.docx`, import.meta.url));
  const session = wasm.ExperimentalLayoutSession.withDirectFonts(
    "Layout Primary", font, "Layout Alternate", await readFile(new URL(
      "../../crates/rocx-layout/tests/fonts/NotoSans-subset.ttf", import.meta.url)), fixture.fontSize);
  try {
    for (const [suffix, native, count] of [
      ["control", fixture.namedSpacingControl, 3], ["inherited", fixture.namedSpacing, 4],
    ]) {
      session.clearCaches(); // The native fixture snapshots each cold open.
      const revision = suffix === "control" ? 1 : 2;
      const source = session.openDirectFontSectionPages(await readVariant(suffix));
      const geometry = source.geometry();
      try {
        checkPhysical(geometry, native.snapshot, revision);
        assert.equal(geometry.pageCount, count);
        assert.deepEqual([0, 1, 2, 3, 4].map(p => geometry.paragraphFontSlot(p)), [0, 1, 0, 1, 0]);
        for (const [page, expected] of native.pages.entries()) {
          assert.equal(session.paintPageSvg(geometry, page), expected.svg);
          for (const kind of ["header", "footer"]) {
            const story = geometry.pageStory(page, kind);
            assert.equal(story.partName, expected[kind].part_name);
            const [, , x, top] = story.geometry.rows;
            assert.equal(geometry.hitTest(page, x, top), undefined);
            assert.throws(() => source.previewInsert(page, x, top, "!"), /^Error: no text at page point$/);
          }
        }
        const caret = geometry.caretBox({ paragraph: 4, offset: 2 }, "downstream");
        assert.deepEqual(geometry.hitTest(caret.page, caret.x, caret.top),
          { revision, paragraph: 4, offset: 2 });
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        source.free();
      }
    }
    for (const [suffix, kind, part] of [
      ["story-default", "header", "header1"], ["story-style", "footer", "footer2"],
    ]) {
      const bytes = await readVariant(suffix);
      assert.throws(() => session.openDirectFontSectionPages(bytes), {
        message: `section 0 ${kind} word/${part}.xml: word/${part}.xml block 0: inherited spacing is only supported in body flow`,
      });
    }
  } finally {
    session.free();
  }
});

test("unused inherited complex sizes match native geometry, hits, ink and export", async () => {
  const readVariant = suffix => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-named-script-size-${suffix}.docx`, import.meta.url));
  const session = wasm.ExperimentalLayoutSession.withDirectFonts(
    "Layout Primary", font, "Layout Alternate", await readFile(new URL(
      "../../crates/rocx-layout/tests/fonts/NotoSans-subset.ttf", import.meta.url)), fixture.fontSize);
  try {
    const control = fixture.namedScriptSizes[0];
    for (const [index, suffix] of ["control", "defaults", "style"].entries()) {
      session.clearCaches();
      const source = session.openDirectFontSectionPages(await readVariant(suffix));
      const geometry = source.geometry();
      try {
        checkPhysical(geometry, control.snapshot, index + 1);
        for (const [page, expected] of control.pages.entries()) {
          assert.equal(session.paintPageSvg(geometry, page), expected.svg);
          for (const kind of ["header", "footer"]) {
            const story = geometry.pageStory(page, kind);
            assert.equal(story.partName, expected[kind].part_name);
            for (const { x, top } of expected[kind].rows) {
              assert.equal(geometry.hitTest(page, x, top), undefined);
            }
          }
        }
        const caret = geometry.caretBox({ paragraph: 8, offset: 2 }, "downstream");
        assert.deepEqual(geometry.hitTest(caret.page, caret.x, caret.top),
          { revision: index + 1, paragraph: 8, offset: 2 });
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")],
          fixture.namedScriptSizes[index].export);
      } finally {
        geometry.free();
        source.free();
      }
    }
    for (const [suffix, message] of [
      ["non-ascii-body", "body block 0: unsupported text character U+05D0: inherited w:szCs requires printable ASCII"],
      ["non-ascii-dormant", "section 0 footer word/footer2.xml: word/footer2.xml block 0: unsupported text character U+05D0: inherited w:szCs requires printable ASCII"],
      ["forced", "section 0 header word/header3.xml: word/header3.xml block 0: run 0: unsupported w:cs"],
    ]) {
      const bytes = await readVariant(suffix);
      assert.throws(() => session.openDirectFontSectionPages(bytes), { message });
    }
  } finally {
    session.free();
  }
});

test("inherited English reaches cached shaping, body and header ink, and exact export", async () => {
  const readVariant = suffix => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-named-language-${suffix}.docx`, import.meta.url));
  const readFont = name => readFile(new URL(`../../crates/rocx-layout/tests/fonts/${name}.ttf`, import.meta.url));
  const session = wasm.ExperimentalLayoutSession.withDirectFonts(
    "Layout Primary", await readFont("EnglishWitness"),
    "Layout Alternate", await readFont("NotoSans-subset"), fixture.fontSize);
  try {
    for (const [index, suffix] of ["control", "defaults", "style", "control"].entries()) {
      const source = session.openDirectFontSectionPages(await readVariant(suffix));
      const geometry = source.geometry();
      const native = fixture.namedLanguage[index];
      try {
        checkPhysical(geometry, native.snapshot, index + 1);
        for (const [page, expected] of native.pages.entries()) {
          assert.equal(session.paintPageSvg(geometry, page), expected.svg);
          const { geometry: layer } = geometry.pageStory(page, "header");
          assert.deepEqual(unpack(layer), expected.header.rows.map(({ paragraph, line }) => ({
            paragraph, line, geometry: expected.header.layout.paragraphs[paragraph][line],
          })));
          const [, , x, top] = layer.rows;
          assert.equal(geometry.hitTest(page, x, top), undefined);
          assert.equal(geometry.pageStory(page, "footer"), undefined);
        }
        const caret = geometry.caretBox({ paragraph: 0, offset: 2 }, "downstream");
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        source.free();
      }
    }
    for (const [suffix, diagnostic] of [
      ["dormant-language", /section 0 footer word\/footer1\.xml: .*inherited w:lang requires exactly/],
      ["dormant-script", /section 0 footer word\/footer1\.xml: .*U\+05D0: inherited w:lang requires printable ASCII/],
      ["hyphenation", /unsupported active setting w:autoHyphenation/],
    ]) {
      const bytes = await readVariant(suffix);
      assert.throws(() => session.openDirectFontSectionPages(bytes), diagnostic);
    }
  } finally {
    session.free();
  }
});

test("relationship-selected Latin theme matches native geometry, ink and exact export", async () => {
  const readVariant = suffix => readFile(new URL(
    `../../crates/rocx-layout/tests/fixtures/physical-named-theme-${suffix}.docx`, import.meta.url));
  const readFont = name => readFile(new URL(`../../crates/rocx-layout/tests/fonts/${name}.ttf`, import.meta.url));
  const exact = await readFont("EnglishWitness");
  const other = await readFont("NotoSans-subset");
  const create = primary => wasm.ExperimentalLayoutSession.withDirectFonts(
    "Layout English Witness", primary, "Layout Alternate", other, fixture.fontSize);
  const session = create(exact);
  const relabeled = create(other);
  try {
    for (const [index, suffix] of ["literal", "defaults", "style", "defaults"].entries()) {
      const source = session.openDirectFontSectionPages(await readVariant(suffix));
      const geometry = source.geometry();
      const native = fixture.namedTheme.opened[index];
      try {
        checkPhysical(geometry, native.snapshot, index + 1);
        for (const [page, expected] of native.pages.entries()) {
          assert.equal(session.paintPageSvg(geometry, page), expected.svg);
          const { geometry: header } = geometry.pageStory(page, "header");
          assert.deepEqual(unpack(header), expected.header.rows.map(({ paragraph, line }) => ({
            paragraph, line, geometry: expected.header.layout.paragraphs[paragraph][line],
          })));
          const [, , x, top] = header.rows;
          assert.equal(geometry.hitTest(page, x, top), undefined);
        }
        const caret = geometry.caretBox({ paragraph: 0, offset: 2 }, "downstream");
        assert.deepEqual([...source.previewInsert(caret.page, caret.x, caret.top, "!")], native.export);
      } finally {
        geometry.free();
        source.free();
      }
    }
    for (const [suffix, message] of fixture.namedTheme.rejected) {
      const input = await readVariant(suffix);
      assert.throws(() => session.openDirectFontSectionPages(input), { message });
    }
    const input = await readVariant("dormant-only");
    assert.throws(() => relabeled.openDirectFontSectionPages(input),
      /section 0 footer .* supplied font bytes do not verify theme family "Layout English Witness"/);
  } finally {
    session.free();
    relabeled.free();
  }
});

test("a margin-story color boundary cannot cut a shaped cluster", async () => {
  const input = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/physical-story-color-cluster-cut.docx", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    assert.match(fixture.rejectedStoryColor, /story block 0: direct color at scalar 2 cuts a shaped cluster/);
    assert.throws(() => session.openSizedSectionPages(input),
      (error) => error.message === fixture.rejectedStoryColor);
  } finally {
    session.free();
  }
});

for (const [variant, native, name] of [
  ["default", fixture.stories],
  ["aligned", fixture.alignedStories],
  ["metadata", fixture.metadataStories],
  ["locked page cache", fixture.lockedStoryCache, "page-cache-stories-locked"],
]) {
  test(`${variant} page stories match native buffers without becoming body hits`, async () => {
    const docx = await readFile(new URL(
      `../../crates/rocx-layout/tests/fixtures/physical-${name ?? `${variant}-page-stories`}.docx`, import.meta.url));
    const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
    const source = session.openSizedSectionPages(docx);
    const geometry = source.geometry();
    try {
      checkPhysical(geometry, native.snapshot, 1);
      assert.equal(geometry.pageCount, 3);
      for (const [index, page] of native.pages.entries()) {
        for (const kind of ["header", "footer"]) {
          const expected = page[kind];
          const { partName, inherited, geometry: layer } = geometry.pageStory(index, kind);
          assert.equal(partName, expected.part_name);
          assert.equal(inherited, index === 2);
          assert.equal(layer.index, index);
          assert.deepEqual([...layer.rows], expected.rows.flatMap(
            ({ paragraph, line, x, top, baseline, bottom }) => [paragraph, line, x, top, baseline, bottom],
          ));
          assert.deepEqual(unpack(layer), expected.rows.map(({ paragraph, line }) => ({
            paragraph, line, geometry: expected.layout.paragraphs[paragraph][line],
          })));
          const [, , x, top] = layer.rows;
          assert.equal(geometry.hitTest(index, x, top), undefined);
        }
      }
      assert.equal(geometry.pageStory(3, "header"), undefined);
      assert.throws(() => geometry.pageStory(0, "body"), /header.*footer/);
      const caret = geometry.caretBox({ paragraph: 7, offset: 0 }, "downstream");
      const edited = source.previewInsert(caret.page, caret.x, caret.top, "!");
      assert.deepEqual([...edited], native.export);
    } finally {
      geometry.free();
      source.free();
      session.free();
    }
  });
}

test("unlocked margin page cache reports the native physical part diagnostic", async () => {
  const input = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/physical-page-cache-stories-unlocked.docx", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    assert.match(fixture.unlockedStoryCache, /section 0 header word\/header1\.xml.*explicitly locked cache/);
    assert.throws(() => session.openSizedSectionPages(input), { message: fixture.unlockedStoryCache });
  } finally {
    session.free();
  }
});

test("dirty margin field cache reports the native physical part diagnostic", async () => {
  const input = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/physical-metadata-page-stories-dirty.docx", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    assert.match(fixture.rejectedStoryMetadata, /section 0 header word\/header1\.xml.*clean stored result/);
    assert.throws(() => session.openSizedSectionPages(input), { message: fixture.rejectedStoryMetadata });
  } finally {
    session.free();
  }
});

test("unsupported footer alignment reports the native physical part diagnostic", async () => {
  const input = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/physical-justified-page-stories.docx", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    assert.match(fixture.rejectedStoryAlignment, /section 0 footer word\/footer1\.xml/);
    assert.throws(() => session.openSizedSectionPages(input),
      (error) => error.message === fixture.rejectedStoryAlignment);
  } finally {
    session.free();
  }
});

test("next-page sections retain native geometry, metrics and preview bytes", async () => {
  const docx = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/physical-next-page-sections.docx", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const opened = session.openSizedSectionPages(docx);
  const geometry = opened.geometry();
  try {
    checkPhysical(geometry, fixture.sections.snapshot, 1);
    assert.deepEqual([geometry.pageMetrics(0), geometry.pageMetrics(1)], fixture.sections.metrics);
    assert.equal(geometry.pageMetrics(2), undefined);
    const start = geometry.caretBox({ paragraph: 3, offset: 3 }, "downstream");
    const point = geometry.hitPosition(start.page, start.x, start.top);
    assert.deepEqual(point.point, { paragraph: 3, offset: 3 });
    const edited = opened.previewInsert(start.page, start.x, start.top, "!");
    assert.deepEqual([...edited], fixture.sections.export);
    const reopened = session.openSizedSectionPages(edited);
    const next = reopened.geometry();
    try {
      assert.throws(() => next.moveCaret(point, "right"));
      assert.deepEqual(next.pageMetrics(1), geometry.pageMetrics(1));
    } finally {
      next.free();
      reopened.free();
    }
  } finally {
    geometry.free();
    opened.free();
    session.free();
  }
});

test("widow control balances and reuses native paragraph splits", async () => {
  const docx = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/physical-widow-control.docx", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    for (const [index, key] of ["cold", "warm"].entries()) {
      const source = session.openSizedSectionPages(docx);
      const snapshot = source.geometry();
      try {
        checkPhysical(snapshot, fixture.widowControl[key], index + 1);
        assert.deepEqual([snapshot.page(0).rows.length, snapshot.page(1).rows.length], [12, 12]);
        assert.equal(snapshot.reuse.pageHits, index * 2);
      } finally {
        snapshot.free();
        source.free();
      }
    }
  } finally {
    session.free();
  }
});

test("keep-with-next revalidates pages before an edited tail", async () => {
  const docx = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/physical-keep-next.docx", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const opened = [];
  const geometry = [];
  function check(input, key) {
    const source = session.openSizedPages(input);
    opened.push(source);
    const snapshot = source.geometry();
    geometry.push(snapshot);
    checkPhysical(snapshot, fixture.keepNext[key], opened.length);
    return source;
  }
  try {
    const source = check(docx, "initial");
    const edited = source.previewReplace(
      { paragraph: 3, offset: 0 }, { paragraph: 3, offset: 4 }, "Alpha Delta Alpha Delta");
    assert.deepEqual([...edited], fixture.keepNext.export);
    check(edited, "oversized");
    check(docx, "shortened");
    check(docx, "warm");
    assert.equal(geometry[2].reuse.pageHits, 0);
    assert.equal(geometry[3].reuse.pageHits, 2);
    const caret = geometry[2].caretBox({ paragraph: 3, offset: 2 }, "downstream");
    assert.equal(caret.page, 1);
    assert.deepEqual(geometry[2].hitPosition(caret.page, caret.x, caret.top).point,
      { paragraph: 3, offset: 2 });
  } finally {
    geometry.forEach((snapshot) => snapshot.free());
    opened.forEach((source) => source.free());
    session.free();
  }
});

test("kept paragraphs and scalar hits match native", async () => {
  const docx = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/physical-keep-lines.docx", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const opened = session.openPages(docx);
  const geometry = opened.geometry();
  try {
    checkPhysical(geometry, fixture.keepLines, 1);
    assert.equal(geometry.pageCount, 2);
    assert.equal(geometry.page(0).rows.length / 6, 2);
    assert.equal(geometry.page(1).rows.length / 6, 3);
  } finally {
    geometry.free();
    opened.free();
    session.free();
  }
});

test("direct paragraph page breaks and scalar hits match native", async () => {
  const docx = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/physical-page-breaks.docx", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const opened = session.openPages(docx);
  const geometry = opened.geometry();
  try {
    checkPhysical(geometry, fixture.pageBreaks.snapshot, 1);
    assert.equal(geometry.pageCount, 2);
    assert.equal(geometry.page(1).rows[0], 2);
    const [, , x, top] = geometry.page(1).rows;
    assert.deepEqual([...opened.previewInsert(1, x, top, "X")], fixture.pageBreaks.export);
  } finally {
    geometry.free();
    opened.free();
    session.free();
  }
});

test("first-line and hanging indents match native glyphs, origins and hits", async () => {
  const docx = await readFile(new URL(
    "../../crates/rocx-layout/tests/fixtures/physical-indents.docx", import.meta.url));
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  const opened = session.openPages(docx);
  const geometry = opened.geometry();
  try {
    assert.deepEqual(opened.spec, fixture.indented.spec);
    checkPhysical(geometry, fixture.indented.snapshot, 1);
  } finally {
    geometry.free();
    opened.free();
    session.free();
  }
});

test("cache control preserves live geometry and resets reuse", () => {
  const session = wasm.ExperimentalLayoutSession.withCacheBudget(font, fixture.fontSize, 65536);
  const { input, spec } = fixture.physical[0];
  const snapshot = session.layoutPages(input, spec);
  try {
    assert.ok(session.cacheStats.estimatedBytes > 0 && session.cacheStats.estimatedBytes <= 65536);
    session.clearCaches();
    assert.deepEqual(session.cacheStats, { paragraphs: 0, wrapVariants: 0, estimatedBytes: 0, budgetBytes: 65536 });
    const cold = session.layoutPages(input, spec);
    try {
      assert.equal(cold.reuse.pageHits, 0);
      assert.deepEqual(cold.page(0).rows, snapshot.page(0).rows);
    } finally {
      cold.free();
    }
  } finally {
    snapshot.free();
    session.free();
  }
});

test("physical inputs are checked and transferred pages outlive their handles", () => {
  const { input, spec } = fixture.physical[0];
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  let transferred;
  try {
    assert.throws(() => session.layoutPages(input, null), /page spec must be an object/);
    assert.throws(() => session.layoutPages(input, { ...spec, width: 2 ** 32 + 1 }), /width/);
    assert.throws(() => session.layoutPages(input, { ...spec, spaceAfter: 0.5 }), /spaceAfter/);
    assert.throws(() => session.layoutPages(input, { ...spec, left: spec.width }), /content area/);
    assert.throws(() => session.layoutPages(["\uD800"], spec), /unpaired surrogate/);
    const grid = session.layout(input, fixture.width, fixture.linesPerPage);
    const snapshot = session.layoutPages(input, spec);
    try {
      assert.equal(grid.revision, 1);
      assert.equal(snapshot.revision, 2);
      assert.equal(snapshot.page(snapshot.pageCount), undefined);
      assert.equal(snapshot.hitTest(snapshot.pageCount, 0, 0), undefined);
      assert.equal(snapshot.hitTest(0, 0, 0), undefined);
      assert.throws(() => snapshot.hitTest(0, 0, 0.1), /y must be an integer/);
      assert.throws(() => snapshot.caretBox({ paragraph: 0, offset: -1 }, "upstream"), /offset/);
      assert.throws(() => snapshot.caretBox({ paragraph: 0, offset: 0 }, "left"), /affinity/);
      assert.throws(() => snapshot.selectionRects({ paragraph: 0, offset: 0 }, 0), /focus/);
      assert.equal(snapshot.caretBox({ paragraph: 0, offset: 2 ** 32 - 1 }, "upstream"), undefined);
      const page = snapshot.page(0);
      transferred = structuredClone(page, {
        transfer: [
          page.rows.buffer, page.lines.buffer, page.glyphs.buffer, page.carets.buffer,
          page.glyphSizes.buffer, page.glyphSlots.buffer, page.lineSizes.buffer,
        ],
      });
      assert.equal(page.rows.byteLength, 0);
      assert.equal(page.glyphSlots.byteLength, 0);
      assert.deepEqual(transferred, snapshot.page(0));
    } finally {
      snapshot.free();
      grid.free();
    }
  } finally {
    session.free();
  }
  assert.equal(transferred.rows.length, 12);
  assert.ok(transferred.glyphs.length > 0);
});

test("layout checks input and owns page copies independently of handles", () => {
  assert.throws(() => new wasm.ExperimentalLayoutSession(font, 1.1), /fontSize/);
  assert.throws(() => new wasm.ExperimentalLayoutSession(new Uint8Array(), 768), /font face/);
  const session = new wasm.ExperimentalLayoutSession(font, fixture.fontSize);
  try {
    assert.throws(() => session.layout(["A"], 2 ** 32 + 1, 2), /width/);
    assert.throws(() => session.layout(["A"], 2000, 0), /linesPerPage/);
    assert.throws(() => session.layout("A", 2000, 2), /array of strings/);
    assert.throws(() => session.layout(["A", 1], 2000, 2), /paragraph 1 must be a string/);
    assert.throws(() => session.layout(["\uD800"], 2000, 2), /unpaired surrogate/);
    assert.throws(() => session.layout(["\t"], 2000, 2), /paragraph 0:/);

    const snapshot = session.layout(["A"], 2000, 2);
    let page;
    try {
      assert.equal(snapshot.revision, 1);
      assert.equal(snapshot.page(1), undefined);
      assert.equal(snapshot.hitRow(0, 1, 0), undefined);
      assert.throws(() => snapshot.page(-1), /page/);
      assert.throws(() => snapshot.hitRow(0, 0, 0.5), /x must be an integer/);
      page = snapshot.page(0);
      page.lines.fill(0);
      assert.notDeepEqual(page.lines, snapshot.page(0).lines);
    } finally {
      snapshot.free();
    }
    assert.equal(page.carets.length, 4);
    assert.deepEqual([...page.carets.subarray(0, 2)], [0, 0]);
  } finally {
    session.free();
  }
});
