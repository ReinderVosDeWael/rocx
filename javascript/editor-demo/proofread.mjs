import { readTextCopy } from './text-copy.mjs';

export const languages = [
  ['en-US', 'English (US)'],
  ['en-GB', 'English (UK)'],
  ['de-DE', 'German (Germany)'],
];

const breakPattern = /[\r\n\u2028\u2029]/u;
const highSurrogate = /[\uD800-\uDBFF]/u;
const lowSurrogate = /[\uDC00-\uDFFF]/u;
const maxUnits = 20_000;
const shorterPassage = 'Check a shorter passage (at most 20,000 UTF-16 code units).';
export const serviceUnavailable = 'The proofreading service is unavailable. Ask the operator to check the LanguageTool service and the editor’s ROCX_LANGUAGETOOL_URL setting.';
export class LanguageCheckError extends Error {}

function utf16Boundary(text, offset) {
  return !(highSurrogate.test(text.charAt(offset - 1)) && lowSurrogate.test(text.charAt(offset)));
}

function contextBoundary(text, offset) {
  return utf16Boundary(text, offset) ? offset : offset - 1;
}

export function mapMatches(text, language, result) {
  if (result?.language !== language || !Array.isArray(result.matches)) {
    throw new Error('Unexpected language check response');
  }
  return result.matches.map((match) => {
    const {offset: start, length, message, replacements} = match ?? {};
    if (!Number.isInteger(start) || !Number.isInteger(length) || start < 0 || length < 0 ||
        typeof message !== 'string' || !Array.isArray(replacements) ||
        replacements.some((value) => typeof value !== 'string')) {
      throw new Error('Invalid language match');
    }
    const end = start + length;
    if (end > text.length || !utf16Boundary(text, start) || !utf16Boundary(text, end)) {
      throw new Error('Invalid language match range');
    }
    const original = text.slice(start, end);
    const before = contextBoundary(text, Math.max(0, start - 36));
    const after = contextBoundary(text, Math.min(text.length, end + 36));
    return {
      start, end, message, original,
      before: (before ? '…' : '') + text.slice(before, start),
      after: text.slice(end, after) + (after < text.length ? '…' : ''),
      replacements: [...new Set(replacements.filter((value) => value !== original))],
    };
  });
}

export function createLanguageChecker(send = (...args) => fetch(...args)) {
  let pending;
  function invalidate() {
    pending?.abort();
    pending = null;
  }
  return {
    invalidate,
    async check(text, language) {
      invalidate();
      if (text.length > maxUnits) throw new LanguageCheckError(shorterPassage);
      const controller = new AbortController();
      pending = controller;
      try {
        const response = await send('/api/language/check', {
          method: 'POST', mode: 'same-origin', redirect: 'error', cache: 'no-store',
          headers: {'Content-Type': 'application/json'},
          body: JSON.stringify({text, language}), signal: controller.signal,
        });
        if (response.status === 413) throw new LanguageCheckError(shorterPassage);
        if (response.status === 400) throw new LanguageCheckError('LanguageTool rejected this text. Check a different passage.');
        if (!response.ok) throw new LanguageCheckError(serviceUnavailable);
        const result = await response.json();
        return pending === controller ? mapMatches(text, language, result) : null;
      } catch (error) {
        if (pending === controller) throw error;
        return null;
      } finally {
        if (pending === controller) pending = null;
      }
    },
  };
}

function editable(page, text) {
  return page?.isConnected && page.isContentEditable && !page.closest('[hidden]') && readTextCopy(page) === text;
}

function replacementRange({page, text, start, end, original, replacement}) {
  if (!editable(page, text) || text.slice(start, end) !== original || replacement === original ||
      !Number.isInteger(start) || !Number.isInteger(end) || start < 0 || end < start || end > text.length ||
      !utf16Boundary(text, start) || !utf16Boundary(text, end) ||
      typeof replacement !== 'string' || breakPattern.test(original) || breakPattern.test(replacement)) return null;

  // Firefox can materialize newlines as BRs or blocks, not just text nodes.
  // Align every non-break text run with the text copy in document order. Never
  // search for the diagnostic's wording, which might occur elsewhere.
  const nodes = page.ownerDocument.createTreeWalker(page, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
  let cursor = 0, first, last;
  for (let node = nodes.nextNode(); node; node = nodes.nextNode()) {
    if (node.nodeType === Node.ELEMENT_NODE) {
      if (!node.matches('div, p, br') || node.hasAttribute('contenteditable')) return null;
      continue;
    }
    for (const run of node.data.matchAll(/[^\r\n\u2028\u2029]+/gu)) {
      while (cursor < text.length && breakPattern.test(text[cursor])) cursor++;
      if (!text.startsWith(run[0], cursor)) return null;
      const next = cursor + run[0].length;
      if (start >= cursor && (start < next || (start === end && start === next))) {
        first = [node, run.index + start - cursor];
      }
      if (end > cursor && end <= next) last = [node, run.index + end - cursor];
      cursor = next;
    }
  }
  if (!first || (start !== end && !last) || /[^\r\n\u2028\u2029]/u.test(text.slice(cursor))) return null;
  const range = page.ownerDocument.createRange();
  range.setStart(...first);
  range.setEnd(...(start === end ? first : last));
  return range.toString() === original ? range : null;
}

export function replaceProofreadMatch(edit, isCurrent) {
  if (!replacementRange(edit)) return false;
  const {page, replacement} = edit;
  page.focus({preventScroll: true});
  if (!isCurrent()) return false;
  const range = replacementRange(edit);
  const doc = page.ownerDocument;
  const selection = doc.getSelection();
  if (!range || !selection || doc.activeElement !== page) return false;
  selection.removeAllRanges();
  selection.addRange(range);
  if (selection.rangeCount !== 1 ||
      selection.getRangeAt(0).compareBoundaryPoints(Range.START_TO_START, range) !== 0 ||
      selection.getRangeAt(0).compareBoundaryPoints(Range.END_TO_END, range) !== 0) return false;
  try {
    // Native input event updates the app and shares the editor's undo stack.
    return replacement ? doc.execCommand('insertText', false, replacement) : doc.execCommand('delete');
  } catch {
    return false;
  }
}
