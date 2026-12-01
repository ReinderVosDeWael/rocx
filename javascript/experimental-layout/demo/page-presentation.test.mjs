import assert from "node:assert/strict";
import { test } from "node:test";
import { matchesPageSnapshot, PagePresentation, viewportToPage } from "./page-presentation.mjs";

const original = { layoutId: 8, revision: 3, pageCount: 2 };
const svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><path d="M0 0H8V8Z"/></svg>';
const reply = (request, fields) => ({ ...request, type: "page-svg", svg, ...fields });

function setup(prepare = (ink) => ink) {
  const prepared = [];
  const painted = [];
  const presentation = new PagePresentation({
    prepare(ink, request) {
      prepared.push(request);
      return prepare(ink, request);
    },
    present(image, request) { painted.push({ image, request }); },
  });
  presentation.setSnapshot(original);
  return { presentation, prepared, painted };
}

test("the worker can check the exact opening, revision and page bounds", () => {
  const { presentation } = setup();
  const request = presentation.request(1);
  assert.equal(matchesPageSnapshot(original, request), true);
  for (const fields of [
    { layoutId: 7 }, { revision: 2 }, { revision: 4 }, { page: 2 }, { page: -1 },
    { page: 0.5 }, { page: "1" }, { page: undefined },
  ]) {
    assert.equal(matchesPageSnapshot(original, { ...request, ...fields }), false);
  }
  assert.equal(matchesPageSnapshot(undefined, request), false);
  assert.equal(matchesPageSnapshot({ pageCount: 1 }, { page: 0 }), false);
  assert.throws(() => presentation.setSnapshot({ pageCount: 1 }), /invalid page snapshot key/);
  assert.equal(presentation.request(2), undefined);
});

test("wrong request IDs, even on another pending page, cannot prepare or present", async () => {
  const { presentation, prepared, painted } = setup();
  const first = presentation.request(0);
  const second = presentation.request(1);
  for (const fields of [
    { page: 0 }, { layoutId: 9 }, { revision: 4 }, { id: 100 }, { type: "point" },
    { svg: undefined }, { svg: "", error: "invalid envelope" },
  ]) {
    assert.equal(await presentation.accept(reply(second, fields)), false);
  }
  assert.deepEqual(prepared, []);
  assert.equal(await presentation.accept(reply(second)), true);
  assert.equal(await presentation.accept(reply(second)), false);
  assert.equal(await presentation.accept(reply(first)), true);
  assert.deepEqual(painted, [{ image: svg, request: second }, { image: svg, request: first }]);
});

test("a reply from before an edit cannot replace newer ink in the same opening", async () => {
  const { presentation, prepared, painted } = setup();
  const old = presentation.request(1);
  presentation.setSnapshot();
  assert.equal(presentation.request(1), undefined);
  assert.equal(await presentation.accept(reply(old)), false);
  presentation.setSnapshot({ ...original, revision: 4 });
  const edited = presentation.request(1);
  assert.equal(await presentation.accept(reply(edited)), true);
  assert.equal(await presentation.accept(reply(old)), false);
  assert.deepEqual(prepared, [edited]);
  assert.deepEqual(painted.map(({ request }) => request), [edited]);
});

test("reopening rejects old replies even when revision and page numbers coincide", async () => {
  const { presentation, prepared, painted } = setup();
  const old = presentation.request(0);
  presentation.setSnapshot({ ...original, layoutId: 9 });
  const reopened = presentation.request(0);
  assert.equal(await presentation.accept(reply(old)), false);
  assert.equal(await presentation.accept(reply({ ...old, id: reopened.id })), false);
  assert.equal(await presentation.accept(reply(reopened)), true);
  assert.deepEqual(prepared, [reopened]);
  assert.deepEqual(painted.map(({ request }) => request), [reopened]);
});

test("restoring a snapshot after failure does not revive its old request IDs", async () => {
  const { presentation, painted } = setup();
  const previous = presentation.request(0);
  presentation.setSnapshot();
  presentation.setSnapshot(original);
  const retry = presentation.request(0);
  assert.equal(await presentation.accept(reply(previous)), false);
  assert.equal(await presentation.accept(reply(retry)), true);
  assert.deepEqual(painted.map(({ request }) => request), [retry]);
});

for (const [name, transition] of [
  ["superseding a request for the same page", () => {}],
  ["editing", (presentation) => presentation.setSnapshot({ ...original, revision: 4 })],
  ["reopening", (presentation) => presentation.setSnapshot({ ...original, layoutId: 9 })],
]) {
  test(`${name} while an old image is decoding`, async () => {
    const slow = Promise.withResolvers();
    const { presentation, prepared, painted } = setup(
      (ink, request) => request.id === 1 ? slow.promise : ink,
    );
    const old = presentation.request(0);
    const decoding = presentation.accept(reply(old));
    assert.equal(await presentation.accept(reply(old)), false);
    transition(presentation);
    const latest = presentation.request(0);
    assert.equal(await presentation.accept(reply(latest)), true);
    slow.resolve("decoded stale ink");
    assert.equal(await decoding, false);
    assert.deepEqual(prepared, [old, latest]);
    assert.deepEqual(painted, [{ image: svg, request: latest }]);
  });
}

test("only failures for the current request surface", async () => {
  const slow = Promise.withResolvers();
  const { presentation, prepared, painted } = setup(() => slow.promise);
  const old = presentation.request(0);
  const decoding = presentation.accept(reply(old));
  presentation.setSnapshot({ ...original, revision: 4 });
  slow.reject(new Error("decode error"));
  assert.equal(await decoding, false);
  const failure = { svg: undefined, error: "painter error" };
  assert.equal(await presentation.accept(reply(old, failure)), false);
  const current = presentation.request(0);
  await assert.rejects(presentation.accept(reply(current, failure)), /painter error/);
  assert.equal(await presentation.accept(reply(current, failure)), false);
  const retry = presentation.request(0);
  await assert.rejects(presentation.accept(reply(retry)), /decode error/);
  assert.equal(await presentation.accept(reply(retry)), false);
  assert.deepEqual(prepared, [old, retry]);
  assert.deepEqual(painted, []);
});

test("viewport clicks at 100% and 200% map to the same point after scrolling", () => {
  const page = { width: 57600, height: 76800 };
  const normal = { left: 40, top: 80, width: 900, height: 1200 };
  const zoomed = { left: -180, top: -260, width: 1800, height: 2400 };
  assert.deepEqual(viewportToPage(265, 530, normal, page), { x: 14400, y: 28800 });
  assert.deepEqual(viewportToPage(270, 640, zoomed, page), { x: 14400, y: 28800 });
});

test("mapping uses each page's own dimensions; gaps and degenerate rectangles reject", () => {
  const first = { left: 100, top: -80, width: 100, height: 200 };
  const second = { left: 80, top: 140, width: 140, height: 80 };
  const tall = { width: 1000, height: 2000 };
  const wide = { width: 700, height: 400 };
  assert.deepEqual(viewportToPage(110.04, 80.06, first, tall), { x: 100, y: 1601 });
  assert.deepEqual(viewportToPage(150, 160, second, wide), { x: 350, y: 100 });
  assert.deepEqual(viewportToPage(80, 140, second, wide), { x: 0, y: 0 });
  for (const [x, y] of [[150, 120], [150, 139], [220, 140], [80, 220], [Infinity, 160]]) {
    assert.equal(viewportToPage(x, y, first, tall), undefined);
    assert.equal(viewportToPage(x, y, second, wide), undefined);
  }
  assert.equal(viewportToPage(100, 10, { ...first, width: 0 }, tall), undefined);
  assert.equal(viewportToPage(100, 10, first, { ...tall, height: NaN }), undefined);
});
