import {deepEqual, equal, rejects, throws} from 'node:assert/strict';
import test from 'node:test';
import {createLanguageChecker, mapMatches} from './proofread.mjs';

function match(offset, length, replacements = ['correct']) {
  return {offset, length, message: '<em>Check this.</em>', replacements};
}

function response(matches, language = 'en-US') {
  return {ok: true, json: async () => ({language, matches})};
}

test('maps UTF-16 coordinates to the exact occurrence and preserves literal suggestions', () => {
  const text = 'teh 🌱 teh tail';
  const matches = [match(7, 3, ['the', '<b>literal</b>', '', 'teh', 'the'])];
  deepEqual(mapMatches(text, 'en-US', {language: 'en-US', matches}), [{
    start: 7, end: 10, message: '<em>Check this.</em>', original: 'teh',
    before: 'teh 🌱 ', after: ' tail', replacements: ['the', '<b>literal</b>', ''],
  }]);
});

test('rejects invalid boundaries and maps zero-width insertions without splitting context glyphs', () => {
  const text = `🌱${'a'.repeat(35)}!${'b'.repeat(34)}🌱`;
  for (const invalid of [match(1, 1), match(-1, 1), match(0, 1), match(text.length, 1), match(2, 2.5)]) {
    throws(() => mapMatches(text, 'de-DE', {language: 'de-DE', matches: [invalid]}), /Invalid language match/);
  }
  const matches = [match(37, 0, [','])];
  const [issue] = mapMatches(text, 'de-DE', {language: 'de-DE', matches});
  equal(issue.original, '');
  equal(issue.before, text.slice(0, 37));
  equal(issue.after, `${text.slice(37, 72)}…`);
  deepEqual(issue.replacements, [',']);
  throws(() => mapMatches(text, 'de-DE', {language: 'en-US', matches}));
});

test('checks explicitly on the same-origin endpoint and reports unavailable responses', async () => {
  const calls = [];
  const checker = createLanguageChecker(async (url, request) => {
    calls.push([url, request]);
    return {ok: false, status: 503};
  });
  equal(calls.length, 0);
  await rejects(checker.check('Definately.', 'en-GB'), /unavailable.*operator.*LanguageTool service.*ROCX_LANGUAGETOOL_URL/);
  const [[url, request]] = calls;
  equal(url, '/api/language/check');
  equal(request.mode, 'same-origin');
  equal(request.redirect, 'error');
  equal(request.method, 'POST');
  deepEqual(JSON.parse(request.body), {text: 'Definately.', language: 'en-GB'});
});

test('counts UTF-16 code units at the size limit and distinguishes oversized text from downtime', async () => {
  let requests = 0;
  const checker = createLanguageChecker(async () => {
    requests++;
    return {ok: false, status: 413};
  });
  const limit = '🌱'.repeat(10_000);
  await rejects(checker.check(`${limit}!`, 'en-US'), /Check a shorter passage/);
  equal(requests, 0);
  await rejects(checker.check(limit, 'en-US'), /Check a shorter passage/);
  equal(requests, 1);
});

test('ignores older replies and invalidates on edit even if transport ignores abort', async () => {
  const queue = [];
  const checker = createLanguageChecker((_url, request) => new Promise((resolve, reject) => {
    queue.push({resolve, reject, signal: request.signal});
  }));
  const first = checker.check('first', 'en-US');
  const second = checker.check('second', 'en-US');
  equal(queue[0].signal.aborted, true);
  queue[1].resolve(response([match(0, 6)]));
  equal((await second)[0].original, 'second');
  queue[0].resolve(response([match(0, 5)]));
  equal(await first, null);

  const edited = checker.check('same again later', 'en-US');
  checker.invalidate();
  equal(queue[2].signal.aborted, true);
  queue[2].reject(new Error('Old failed request'));
  equal(await edited, null);

  let finishBody;
  const duringParse = createLanguageChecker(async () => ({
    ok: true, json: () => new Promise((resolve) => { finishBody = resolve; }),
  }));
  const result = duringParse.check('words', 'en-US');
  await Promise.resolve();
  duringParse.invalidate();
  finishBody({language: 'en-US', matches: [match(0, 5)]});
  equal(await result, null);
});

test('invalidating one checker leaves another checker’s pending request intact', async () => {
  const queue = [];
  const send = (_url, request) => new Promise((resolve) => {
    queue.push({resolve, signal: request.signal});
  });
  const firstChecker = createLanguageChecker(send);
  const secondChecker = createLanguageChecker(send);
  const first = firstChecker.check('first', 'en-US');
  const second = secondChecker.check('second', 'en-US');

  firstChecker.invalidate();
  equal(queue[0].signal.aborted, true);
  equal(queue[1].signal.aborted, false);
  queue[0].resolve(response([match(0, 5)]));
  queue[1].resolve(response([match(0, 6)]));
  equal(await first, null);
  equal((await second)[0].original, 'second');
});
