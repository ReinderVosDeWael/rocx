<script module>
  function validRow(row) {
    if (typeof row?.text !== 'string' || typeof row.candidate !== 'boolean' ||
        (row.formatCandidate != null && typeof row.formatCandidate !== 'boolean') ||
        (row.writeCandidate != null && typeof row.writeCandidate !== 'boolean') ||
        ((row.id != null || row.candidate || row.formatCandidate || row.writeCandidate) && typeof row.id !== 'string') ||
        (row.style != null && typeof row.style !== 'string')) return false;
    if (row.spans == null) return true;
    if (!Array.isArray(row.spans)) return false;
    if (!row.spans.length) return true;
    let previousEnd = 0;
    const length = Array.from(row.text).length;
    return row.spans.every(span => {
      if (!Number.isInteger(span?.start) || !Number.isInteger(span.end) ||
          span.start < previousEnd || span.start >= span.end || span.end > length ||
          typeof span.bold !== 'boolean' || typeof span.italic !== 'boolean') return false;
      previousEnd = span.end;
      return true;
    });
  }

  export function validateSnapshot(model) {
    if (typeof model?.opening !== 'string' || typeof model.revision !== 'string' ||
        (model.originalRevision != null && typeof model.originalRevision !== 'string') ||
        !/^[a-f0-9]{64}$/u.test(model.sourceSha256) || !Array.isArray(model.rows) ||
        !model.rows.every(validRow) || (model.canUndo != null && typeof model.canUndo !== 'boolean')) {
      throw new Error('The core returned an invalid document projection.');
    }
    return model;
  }
</script>

<script>
  import { onMount, tick } from 'svelte';
  import WriterTabs from './WriterTabs.svelte';
  import WriterGroup from './WriterGroup.svelte';
  import ParagraphOptions from './ParagraphOptions.svelte';
  import TextTools from './TextTools.svelte';
  import ListTools from './ListTools.svelte';
  import InsertTools from './InsertTools.svelte';
  import ObjectTools from './ObjectTools.svelte';
  import ReviewTools from './ReviewTools.svelte';
  import Proofread from './Proofread.svelte';
  import RevisionHistory from './RevisionHistory.svelte';
  import { isSavedDocument, libraryPost } from './SavedDocuments.svelte';

  let { file = null, model = null, saved = null, onclose, onsaved, downloadBlob, view, onwriterchange } = $props();
  let heading, workspace, documentSurface;
  let rowsElement = $state(), replacementField = $state(), replacementGroup = $state(), proofreadingPanel = $state();
  let fileDialog, returnToFile;
  let fileClose;
  let fileAction = $state(null);
  let historyRestoreError = $state('');
  let snapshot = $state.raw(null), committed = $state(false), stale = $state(false);
  let selection = $state.raw(null), selectionId = $state(null), preview = $state.raw(null);
  let sourceRange = $state.raw(null);
  let sourceProblem = $state('');
  let paragraphEdit = $state.raw(null), draftText = $state(''), draftError = $state('');
  let draftField = $state(), composing = $state(false);
  let instruction = $state(''), replacement = $state(''), mode = $state(null);
  let trackReplacement = $state(false), trackedAuthor = $state('');
  let stage = $state(null), status = $state('Opening original with rocx…');
  let operation;
  let original, saveRequest;
  let savedVersion = $state.raw(null), saveAttempt = $state.raw(null);
  let libraryName = $state(''), libraryError = $state('');
  let saving = $state(false), conflict = $state(false);
  let pending = $derived(saving ? 'save' : stage);
  let editBlocked = $derived(!!saveAttempt || !!paragraphEdit);
  let canDownload = $derived(!!snapshot && (committed || !!saved) && !pending && !stale);
  let libraryDirty = $derived(!!snapshot &&
    (savedVersion?.sha256 !== snapshot.sourceSha256 || savedVersion?.name !== libraryName.trim()));
  const forbiddenText = /[\u0000-\u001f\u0085\u2028\u2029\ufffe\uffff]/u;
  const styles = {Normal: 'Normal', Heading1: 'Heading 1', Heading2: 'Heading 2', Heading3: 'Heading 3'};
  const headingTags = {Heading1: 'h1', Heading2: 'h2', Heading3: 'h3'};
  let mutating = $derived(['accept', 'format', 'undo', 'restore', 'save', 'write'].includes(pending));
  let formatRange = $derived(sourceRange?.row.formatCandidate ? sourceRange : null);
  let activeRow = $derived(sourceRange?.row ?? null);
  let bold = $derived(pressed(formatRange, 'bold'));
  let italic = $derived(pressed(formatRange, 'italic'));
  let paragraphStyle = $derived(Object.hasOwn(styles, styleId(formatRange?.row)) ? styleId(formatRange.row) : '');
  let authorMissing = $derived(trackReplacement && !trackedAuthor.trim());
  let waitReason = $derived(stale ? 'Reopen the DOCX to edit a current revision.' :
    paragraphEdit ? 'Apply or cancel the open paragraph draft first.' :
    saveAttempt && !saving ? 'Retry the unconfirmed save before making more edits.' :
    pending ? 'Wait for the current DOCX operation to finish.' : '');
  let rowReason = $derived(waitReason || (!activeRow?.id &&
    (sourceProblem || 'Focus a supported paragraph or object in the document.')) || '');
  let inlineReason = $derived(formatReason('bold', sourceRange, waitReason, sourceProblem));
  let styleReason = $derived(formatReason('style', sourceRange, waitReason, sourceProblem));
  let draftReason = $derived(rowReason || (!writable(activeRow) && 'This paragraph does not support direct text editing.') || '');
  let undoReason = $derived(waitReason || (!snapshot?.canUndo && 'There is no document edit to undo.') || '');
  let saveReason = $derived(stale ? 'Reopen the DOCX to save a current revision.' :
    paragraphEdit ? 'Apply or cancel the open paragraph draft before saving.' :
    conflict ? 'Download your work before reopening the conflicting saved document.' :
    pending ? 'Wait for the current DOCX operation to finish.' : !snapshot ? 'Wait for the DOCX to open.' :
    !saveAttempt && !libraryName.trim() ? 'Enter a saved document name in File.' :
    !saveAttempt && !libraryDirty ? 'The current revision and name are already saved.' : '');
  let saveState = $derived(saving ? 'Saving…' : libraryError || (!snapshot ? 'Opening DOCX…' :
    !savedVersion ? 'Not saved to the library.' :
    libraryDirty ? 'Current revision or name not saved. The previous save is still in the library.' :
    'Saved to the document library.'));
  let downloadReason = $derived(canDownload ? '' : stale ? 'Reopen the DOCX to download a current revision.' :
    pending ? 'Wait for the current DOCX operation to finish.' :
    'Download the original until the DOCX has a working revision.');

  $effect(() => {
    onwriterchange?.({
      name: savedVersion?.name ?? file?.name ?? libraryName, blocked: mutating,
      canSave: !saveReason, saveReason, saveState, saveLabel: saveAttempt && !saving ? 'Retry save' : 'Save revision',
      canUndo: !undoReason, undoReason, canDownload, downloadReason,
      canDownloadOriginal: !!file || (!!snapshot && !pending),
      savedDocument: savedVersion?.document, canOpenFileOptions: !!snapshot && !mutating,
      save: saveRevision, undo, download, openSaveOptions, openSessionHistory,
    });
  });

  function boundedMessage(error, fallback) {
    return typeof error === 'string' && error.trim() ? error.trim().slice(0, 400) : fallback;
  }

  async function checked(response) {
    if (response.ok) return response;
    const result = await response.json().catch(() => null);
    const error = new Error(boundedMessage(result?.error, `Request failed (${response.status}).`));
    error.status = response.status;
    throw error;
  }

  async function post(path, body, signal) {
    const response = await fetch(path, {method: 'POST', signal, cache: 'no-store',
      headers: {'Content-Type': 'application/json'}, body: JSON.stringify(body)});
    return (await checked(response)).json();
  }

  function stopOperation() {
    operation?.abort();
    operation = null;
    stage = null;
  }

  function resetReview() {
    selection = null;
    selectionId = null;
    preview = null;
    instruction = '';
    replacement = '';
    trackReplacement = false;
    trackedAuthor = '';
  }

  function clearSelection(message) {
    stopOperation();
    resetReview();
    status = message;
  }

  async function run(nextStage, message, work, {restoreFocus = true} = {}) {
    stopOperation();
    const commandFocus = restoreFocus ? focusedCommand() : null;
    const controller = new AbortController();
    operation = controller;
    stage = nextStage;
    status = message;
    const current = () => operation === controller;
    try {
      return await work(controller.signal, current);
    } catch (error) {
      if (!current()) return;
      const message = boundedMessage(error.message, 'Request could not be completed.');
      if (error.status === 409) {
        stale = true;
        clearSelection(`${message} Close this review and reopen the original to try again.`);
      } else if (nextStage !== 'write') {
        status = message;
      } else {
        status = 'Paragraph edit not confirmed.';
      }
      if (nextStage === 'write') {
        draftError = stale
          ? `${message} Copy your draft before reopening the DOCX. It was not reapplied to a newer revision.`
          : message;
      }
    } finally {
      if (current()) {
        stopOperation();
        await returnCommandFocus(commandFocus);
      }
    }
  }

  onMount(() => {
    heading.focus();
    savedVersion = saved;
    libraryName = saved?.name ?? (file?.name.replace(/\.docx$/iu, '') || 'Untitled');
    run('open', 'Opening original with rocx…', async (signal, current) => {
      let projection = model;
      if (file) {
        const response = await fetch('/api/core/open', {method: 'POST', body: file, signal, cache: 'no-store',
          headers: {'Content-Type': 'application/vnd.openxmlformats-officedocument.wordprocessingml.document'}});
        projection = await (await checked(response)).json();
      }
      const opened = validateSnapshot(projection);
      if (!current()) return;
      original = {opening: opened.opening, revision: opened.originalRevision ?? opened.revision};
      snapshot = opened;
      status = opened.rows.length ? '' : 'This DOCX has no body text to edit here.';
    });
    const modeRequest = new AbortController();
    fetch('/api/rewrite/status', {signal: modeRequest.signal, cache: 'no-store'})
      .then(checked).then(response => response.json())
      .then(result => {
        if (!modeRequest.signal.aborted && (result.mode === 'provider' || result.mode === 'example')) mode = result.mode;
      }).catch(() => {}); // Manual replacement does not require the rewrite service.
    return () => {
      modeRequest.abort();
      saveRequest?.abort();
      stopOperation();
    };
  });

  function liveRange() {
    const selected = document.getSelection();
    return selected?.rangeCount === 1 ? selected.getRangeAt(0) : null;
  }

  function touchesRows(range) {
    return !!(range && rowsElement && range.intersectsNode(rowsElement));
  }

  function rowElement(node) {
    const element = (node.nodeType === Node.ELEMENT_NODE ? node : node.parentElement)
      ?.closest('[data-core-row]');
    return element?.parentElement?.parentElement === rowsElement ? element : null;
  }

  function readSourceRange(range) {
    if (!range) return null;
    const element = rowElement(range.startContainer);
    if (!element || element !== rowElement(range.endContainer)) return null;
    const index = Number(element.dataset.coreIndex);
    const row = snapshot?.rows[index];
    if (!row || element.textContent !== row.text || !row.text.isWellFormed()) return null;

    // Range offsets count UTF-16 units in text nodes and children in elements.
    // Measure both boundaries from the row start before converting to scalars.
    const prefix = new Range();
    prefix.setStart(element, 0);
    prefix.setEnd(range.startContainer, range.startOffset);
    const before = prefix.toString();
    prefix.setEnd(range.endContainer, range.endOffset);
    const through = prefix.toString();
    if (!before.isWellFormed() || !through.isWellFormed()) return null;
    const selected = document.getSelection();
    const backward = !range.collapsed && selected.anchorNode === range.endContainer &&
      selected.anchorOffset === range.endOffset;
    return {index, row, start: Array.from(before).length, end: Array.from(through).length, backward};
  }

  function sameRange(a, b) {
    return !!a && !!b && a.row === b.row && a.start === b.start && a.end === b.end;
  }

  function visible() {
    return !!workspace?.getClientRects().length;
  }

  function focusedCommand() {
    const element = document.activeElement;
    return element?.matches('button, select, summary') &&
      (workspace?.contains(element) || element.closest('.file-actions')) ? element : null;
  }

  async function returnCommandFocus(element) {
    if (!element) return;
    await tick();
    if (!visible() || document.activeElement !== document.body) return;
    if (element.isConnected && !element.matches(':disabled') && element.getClientRects().length) {
      element.focus({preventScroll: true});
    } else if (fileDialog.open) {
      fileClose.focus({preventScroll: true});
    } else if (sourceRange) {
      focusParagraph(sourceRange.index);
    } else {
      heading.focus({preventScroll: true});
    }
  }

  function selectionChanged() {
    if (!visible() || mutating || paragraphEdit) return;
    const range = liveRange();
    if (!touchesRows(range)) return;
    sourceRange = readSourceRange(range);
    sourceProblem = sourceRange ? '' : 'Focus or select text within one document row.';
    if (selection && !sameRange(sourceRange, selection.source)) {
      clearSelection('Selection changed. Validate the new selection to continue.');
    }
  }

  function currentSourceRange() {
    const range = liveRange();
    return touchesRows(range) ? readSourceRange(range) : sourceRange;
  }

  function textPoint(element, offset) {
    const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
    let node;
    while ((node = walker.nextNode())) {
      const scalars = Array.from(node.data);
      if (offset <= scalars.length) return [node, scalars.slice(0, offset).join('').length];
      offset -= scalars.length;
    }
    return [element, element.childNodes.length];
  }

  function restoreSourceRange(bookmark, base, model, remapText) {
    if (!bookmark || base.rows.length !== model.rows.length) return;
    const {index, backward} = bookmark;
    const row = model.rows[index];
    const element = rowsElement?.children[index]?.querySelector('[data-core-row]');
    if (!element || element.textContent !== row.text) return;
    const text = Array.from(row.text);
    let {start, end} = bookmark;
    if (remapText && bookmark.row.text !== row.text) {
      const old = Array.from(bookmark.row.text);
      // Undo can shorten or lengthen a replacement. Keep offsets in the
      // unchanged prefix/suffix; preserve the selected extent over the edit.
      let prefix = 0, suffix = 0;
      while (prefix < old.length && prefix < text.length && old[prefix] === text[prefix]) prefix++;
      while (suffix < old.length - prefix && suffix < text.length - prefix &&
          old[old.length - suffix - 1] === text[text.length - suffix - 1]) suffix++;
      const oldEnd = old.length - suffix, newEnd = text.length - suffix;
      const map = (offset, affinity) => {
        if (offset <= prefix) return offset;
        if (offset >= oldEnd) return offset + newEnd - oldEnd;
        if (affinity === 'caret') return Math.min(offset, newEnd);
        return affinity === 'start' ? prefix : newEnd;
      };
      const collapsed = start === end;
      start = map(start, collapsed ? 'caret' : 'start');
      end = map(end, collapsed ? 'caret' : 'end');
    }
    start = Math.min(start, text.length);
    end = Math.min(end, text.length);
    const from = textPoint(element, start);
    const to = textPoint(element, end);
    sourceRange = {index, row, start, end, backward};
    sourceProblem = '';
    if (visible()) document.getSelection().setBaseAndExtent(...(backward ? to : from), ...(backward ? from : to));
  }

  function focusRow(event, index) {
    if (mutating || paragraphEdit) return;
    // A browser can already have a valid DOM range when focus lands on the
    // row. Keep it, but sync the toolbar even if no selectionchange arrives.
    if (readSourceRange(liveRange())?.index !== index) {
      document.getSelection().collapse(event.currentTarget, 0);
    }
    selectionChanged();
  }

  function writable(row) {
    return (row?.writeCandidate ?? row?.candidate) === true &&
      row.text.isWellFormed() && !forbiddenText.test(row.text);
  }

  async function startParagraphEdit(index) {
    const row = snapshot?.rows[index];
    if (!writable(row) || stale || pending || editBlocked) return;
    const range = currentSourceRange();
    const bookmark = range?.index === index ? range : {row, index, start: 0, end: 0, backward: false};
    if (selection && !sameRange(bookmark, selection.source)) {
      clearSelection('Selection changed. Validate the new selection to continue.');
    }
    const edit = {base: snapshot, bookmark};
    paragraphEdit = edit;
    sourceRange = bookmark;
    draftText = row.text;
    draftError = '';
    composing = false;
    await tick();
    if (paragraphEdit !== edit || !visible()) return;
    const scalars = Array.from(row.text);
    draftField.focus();
    draftField.setSelectionRange(scalars.slice(0, bookmark.start).join('').length,
      scalars.slice(0, bookmark.end).join('').length, bookmark.backward ? 'backward' : 'forward');
  }

  async function cancelParagraphEdit() {
    if (!paragraphEdit || pending === 'write') return;
    const {base, bookmark} = paragraphEdit;
    paragraphEdit = null;
    await tick();
    if (!visible() || snapshot !== base) return;
    restoreSourceRange(bookmark, base, base);
    focusParagraph(bookmark.index);
  }

  function focusParagraph(index, preventScroll = true) {
    rowsElement?.children[index]?.querySelector('[data-core-row]')?.focus({preventScroll});
  }

  async function applyParagraphEdit() {
    if (!paragraphEdit || pending || stale || composing) return;
    const edit = paragraphEdit;
    const {base, bookmark: {row, index}} = edit;
    const text = draftText;
    if (text === row.text) return;
    if (!text.isWellFormed() || forbiddenText.test(text)) {
      draftError = 'Use single-line text without tabs, paragraph breaks, or invalid characters.';
      draftField.focus();
      return;
    }
    if (snapshot !== base) {
      draftError = 'The document revision changed. Copy your draft before reopening the DOCX.';
      stale = true;
      return;
    }
    const {opening, revision, sourceSha256} = base;
    const start = Array.from(text.slice(0, draftField.selectionStart)).length;
    const end = Array.from(text.slice(0, draftField.selectionEnd)).length;
    const bookmark = {row, index, start, end, backward: draftField.selectionDirection === 'backward'};
    draftError = '';
    await run('write', 'Applying paragraph edit…', async (signal, current) => {
      const result = await post('/api/core/write', {opening, revision, sourceSha256, row: row.id,
        expectedOld: row.text, text}, signal);
      if (!current()) return;
      const model = validateSnapshot(result);
      if (model.opening !== opening || model.revision === revision || model.sourceSha256 === sourceSha256 ||
          model.rows.length !== base.rows.length || model.rows[index].text !== text) {
        stale = true;
        throw new Error('The core did not confirm the requested paragraph edit.');
      }
      paragraphEdit = null;
      await installModel(base, model, bookmark, 'Paragraph edit applied.');
      if (visible() && document.activeElement === document.body) focusParagraph(index);
    });
    if (paragraphEdit === edit && visible() &&
        (document.activeElement === document.body || document.activeElement?.id === 'paragraph-apply')) {
      draftField.focus({preventScroll: true});
    }
  }

  function selectionCurrent(candidate) {
    if (!candidate || selection !== candidate || snapshot !== candidate.base || stale) return false;
    return sameRange(currentSourceRange(), candidate.source);
  }

  function selectionResultCurrent(candidate, current) {
    if (!current()) return false;
    if (selectionCurrent(candidate)) return true;
    clearSelection('Selection changed. Validate the new selection to continue.');
    return false;
  }

  async function stageSelection(fromProofreading = false) {
    if (!snapshot || stale || mutating || paragraphEdit || pending === 'download') return;
    const source = currentSourceRange();
    clearSelection('Select complete characters within one candidate paragraph. Read-only rows cannot be rewritten.');
    if (!source?.row.candidate || source.start === source.end) return;
    const {row, start, end} = source;
    sourceRange = source;
    const expectedOld = Array.from(row.text).slice(start, end).join('');
    const base = snapshot;
    const candidate = {base, source, expectedOld};
    const keyboardFocus = document.activeElement?.id === 'core-stage';
    selection = candidate;
    return run('selection', 'Validating the original selection…', async (signal, current) => {
      const {opening, revision, sourceSha256} = base;
      const result = await post('/api/core/selection', {opening, revision, sourceSha256, row: row.id,
        start, end, expectedOld}, signal);
      if (!selectionResultCurrent(candidate, current)) return;
      if (typeof result.selection !== 'string') throw new Error('The core did not validate the selection.');
      selectionId = result.selection;
      replacement = expectedOld;
      status = 'Selection validated. Generate a suggestion or preview a manual replacement.';
      if (fromProofreading) return true; // Hand off only after the correction preview is ready.
      await tick();
      if (!current()) return false;
      replacementGroup?.reveal();
      await tick();
      if (current() && keyboardFocus &&
          (document.activeElement === document.body || document.activeElement?.id === 'core-stage')) {
        replacementField.focus({preventScroll: true});
      }
      return current();
    }, {restoreFocus: !fromProofreading});
  }

  function proofreadReplacement(base, row) {
    return async ({offset, length, original, replacement: suggested}) => {
      if (!visible() || stale || pending || paragraphEdit || snapshot !== base ||
          currentSourceRange()?.row !== row) return false;
      const {text} = row;
      const endOffset = offset + length;
      if (!Number.isSafeInteger(offset) || !Number.isSafeInteger(length) || offset < 0 ||
          length < 0 || endOffset > text.length || text.slice(offset, endOffset) !== original ||
          !text.slice(0, offset).isWellFormed() || !text.slice(0, endOffset).isWellFormed() ||
          typeof suggested !== 'string' || !suggested.isWellFormed() || forbiddenText.test(suggested)) {
        status = 'This proofreading suggestion does not match a supported text replacement.';
        return false;
      }
      let start = Array.from(text.slice(0, offset)).length;
      let end = Array.from(text.slice(0, endOffset)).length;
      let proposed = suggested;
      if (start === end) {
        // The review endpoint requires nonempty source text. Keep one scalar
        // unchanged in the proposal so insertion still has a verified anchor.
        const scalars = Array.from(text);
        if (end < scalars.length) proposed += scalars[end++];
        else proposed = scalars[--start] + proposed;
      }
      const source = {index: base.rows.indexOf(row), row, backward: false, start, end};
      const panel = proofreadingPanel;
      const summary = panel?.querySelector('summary');
      // Move off the suggestion before Svelte disables it. ESR can otherwise
      // move focus to the active source row, dismissing the open disclosure.
      if (summary?.getClientRects().length &&
          (document.activeElement === document.body || panel.contains(document.activeElement))) {
        summary.focus({preventScroll: true});
      }
      restoreSourceRange(source, base, base);
      try {
        if (!await stageSelection(true) || snapshot !== base || !sameRange(selection?.source, source)) return false;
        const candidate = selection;
        replacement = proposed;
        const prepared = await preparePreview(false, true);
        if (!prepared || preview !== prepared || !selectionCurrent(candidate)) return false;

        // In ESR, disabling the suggestion can leave focus on the body.
        // Keep the proofing flyout alive until both requests succeed, then
        // move directly into Replacement rather than via the document row.
        const origin = document.activeElement;
        if (panel?.querySelector('[data-proofread-results]')?.getClientRects().length &&
            (origin === document.body || panel.contains(origin))) {
          replacementGroup?.reveal();
          await tick();
          if (preview === prepared && selectionCurrent(candidate) &&
              (document.activeElement === document.body || document.activeElement === origin)) {
            const heading = workspace.querySelector('#core-preview-heading');
            if (heading?.getClientRects().length) heading.focus();
          }
        }
        return preview === prepared && selectionCurrent(candidate);
      } finally {
        // If there was no handoff, recover only within the still-visible
        // proofing disclosure. Don't reopen it or steal focus after navigation.
        if (document.activeElement === document.body && summary?.getClientRects().length) {
          summary.focus({preventScroll: true});
        }
      }
    };
  }

  async function preparePreview(useRewrite, fromProofreading = false) {
    if (!selectionId || pending || paragraphEdit || authorMissing || (useRewrite && (!mode || !instruction.trim()))) return;
    const candidate = selection;
    if (!selectionCurrent(candidate)) {
      clearSelection('Selection changed. Validate the new selection to continue.');
      return;
    }
    const id = selectionId;
    const prompt = instruction.trim();
    const author = trackReplacement ? trackedAuthor.trim() : null;
    preview = null;
    return run('preview', useRewrite ? 'Generating a suggestion…' : 'Preparing a core preview…', async (signal, current) => {
      let proposed = replacement, suggestionMode = null;
      if (useRewrite) {
        let result;
        try {
          result = await post('/api/rewrite', {text: candidate.expectedOld, instruction: prompt}, signal);
        } catch (error) {
          if (!current()) return;
          throw new Error(`${error.message} Try a manual replacement instead.`);
        }
        if (!selectionResultCurrent(candidate, current)) return;
        if (result.mode !== 'provider' && result.mode !== 'example') throw new Error('Rewrite mode was invalid.');
        proposed = result.replacement;
        suggestionMode = result.mode;
      }
      if (typeof proposed !== 'string' || !proposed.isWellFormed() || forbiddenText.test(proposed)) {
        throw new Error('Use single-line text without tabs, paragraph breaks, or invalid characters.');
      }
      if (author && (!proposed || proposed === candidate.expectedOld)) {
        throw new Error('Tracking requires a changed, nonempty text replacement.');
      }
      status = 'Preparing a core preview…';
      const result = await post('/api/core/preview', {
        selection: id, replacement: proposed, ...(author ? {trackedAuthor: author} : {}),
      }, signal);
      if (!selectionResultCurrent(candidate, current)) return;
      if (typeof result.preview !== 'string' || !/^[a-f0-9]{64}$/u.test(result.outputSha256) ||
          result.before !== candidate.expectedOld || result.after !== proposed) {
        throw new Error('The core returned a preview that does not match the requested replacement.');
      }
      preview = {...result, mode: suggestionMode, trackedAuthor: author};
      status = result.before === result.after ? 'No changes to accept.' : 'Preview ready. Review before accepting.';
      return preview;
    }, {restoreFocus: !fromProofreading});
  }

  async function accept() {
    if (!preview || pending || editBlocked || preview.before === preview.after) return;
    if (!selectionCurrent(selection)) {
      clearSelection('Selection changed. Validate the new selection to continue.');
      return;
    }
    const base = snapshot;
    const {opening, revision} = base;
    const {preview: id, outputSha256, after} = preview;
    const bookmark = {...selection.source, end: selection.source.start + Array.from(after).length};
    const focus = document.activeElement;
    await run('accept', 'Accepting the reviewed bytes…', async (signal, current) => {
      const model = validateSnapshot(await post('/api/core/accept',
        {opening, revision, preview: id, outputSha256}, signal));
      if (!current()) return;
      if (model.opening !== opening || model.revision === revision || model.sourceSha256 !== outputSha256) {
        stale = true;
        clearSelection('Acceptance did not confirm the reviewed bytes. Close this review and reopen the original.');
        return;
      }
      await installModel(base, model, bookmark,
        'Accepted. Download the reviewed DOCX; the original upload and text copy are unchanged.', false, focus);
    });
  }

  async function installModel(base, model, bookmark, message, remapText = false, commandOrigin = null) {
    const focusInRows = rowsElement.contains(document.activeElement);
    snapshot = model;
    committed = true;
    sourceRange = null;
    sourceProblem = '';
    resetReview();
    status = message;
    await tick();
    if (visible() && ((focusInRows && document.activeElement === document.body) ||
        (commandOrigin && (document.activeElement === commandOrigin || document.activeElement === document.body)))) {
      const row = base.rows.length === model.rows.length
        ? rowsElement?.children[bookmark?.index]?.querySelector('[tabindex="0"]') : null;
      (row ?? heading).focus({preventScroll: true});
    }
    restoreSourceRange(bookmark, base, model, remapText);
  }

  function pressed(range, kind) {
    if (!range || range.start === range.end) return false;
    const {row, start, end} = range;
    let covered = 0;
    for (const span of row.spans ?? []) {
      if (span[kind]) covered += Math.max(0, Math.min(end, span.end) - Math.max(start, span.start));
    }
    return covered === end - start ? true : covered > 0 ? 'mixed' : false;
  }

  function textSegments(row) {
    const styled = row.spans?.filter(span => span.bold || span.italic) ?? [];
    if (!styled.length) return [{text: row.text}];
    const text = Array.from(row.text), segments = [];
    let offset = 0;
    for (const span of styled) {
      if (offset < span.start) segments.push({text: text.slice(offset, span.start).join('')});
      segments.push({...span, text: text.slice(span.start, span.end).join('')});
      offset = span.end;
    }
    if (offset < text.length) segments.push({text: text.slice(offset).join('')});
    return segments;
  }

  function styleId(row) {
    return row?.paragraphStyleId ?? row?.style;
  }

  function headingTag(row) {
    const id = styleId(row);
    return Object.hasOwn(headingTags, id) ? headingTags[id] : null;
  }

  function canFocusRow(row) {
    return !!row?.id;
  }

  function points(value) {
    return Number.isFinite(value) && value >= 0 ? `${value}pt` : undefined;
  }

  function formatReason(kind, bookmark, blocked, problem = '') {
    if (blocked) return blocked;
    if (!bookmark?.row.id) return problem || 'Focus a supported paragraph or object in the document.';
    const {row, start, end} = bookmark;
    switch (kind) {
      case 'bold':
      case 'italic':
      case 'textTools':
        if (!row.formatCandidate || (kind === 'textTools' && !row.textTools)) {
          return 'This paragraph does not support guarded font formatting.';
        }
        return start === end ? 'Select text within one paragraph. Formatting at a caret is not supported.' : '';
      case 'style':
        return row.formatCandidate ? '' : 'This paragraph does not support the common style shortcuts.';
      case 'paragraphStyle':
      case 'createStyle':
      case 'spacing':
        return row.spacing ? '' : 'This row does not support paragraph style or spacing edits.';
      case 'listTools':
        return row.listTools ? '' : 'This row does not support paragraph layout or lists.';
      case 'insertTools':
        return row.insertTools ? '' : 'This row is not a supported insertion or layout target.';
      case 'reviewTools':
        return row.reviewTools ? '' : 'Focus a supported body paragraph to review tracked changes.';
      case 'objectTools':
        return row.objectTools?.length ? '' : 'This row has no supported object commands.';
      default:
        return 'This document command is not supported.';
    }
  }

  async function changeFormatting(kind, requestedValue) {
    if (!snapshot) return false;
    const bookmark = currentSourceRange();
    const reason = formatReason(kind, bookmark, waitReason, sourceProblem);
    if (reason) {
      status = reason;
      return false;
    }
    const inline = kind === 'bold' || kind === 'italic';
    const quickFormat = inline || kind === 'style';
    const {row, start, end} = bookmark;
    if (kind === 'style' && !Object.hasOwn(styles, requestedValue)) return false;
    const value = inline ? pressed(bookmark, kind) !== true : requestedValue;
    if (kind === 'style' && value === styleId(row)) return true;
    const base = snapshot;
    const focus = document.activeElement;
    const {opening, revision, sourceSha256} = base;
    // Object commands target the row, never a range in its display placeholder.
    const target = kind === 'objectTools' ? {start: 0, end: 0} : {start, end};
    return (await run('format', 'Applying document edit…', async (signal, current) => {
      const model = validateSnapshot(await post('/api/core/format',
        {opening, revision, sourceSha256, row: row.id, ...target, kind, value}, signal));
      if (!current()) return;
      if (model.opening !== opening || (model.revision === revision && model.sourceSha256 !== sourceSha256)) {
        stale = true;
        clearSelection('Formatting did not confirm the document revision. Close this review and reopen the original.');
        return false;
      }
      if (model.revision === revision) status = 'Document is unchanged.';
      else await installModel(base, model, bookmark, quickFormat ? 'Formatting applied.' : 'Document edit applied.', true, focus);
      return true;
    })) === true;
  }

  function changeStyle(event) {
    const value = event.currentTarget.value;
    // Keep the displayed style tied to the confirmed revision, even on failure.
    event.currentTarget.value = paragraphStyle;
    changeFormatting('style', value);
  }

  async function undo() {
    if (!snapshot?.canUndo || stale || pending || editBlocked) return;
    const base = snapshot, bookmark = currentSourceRange();
    const focus = document.activeElement;
    const {opening, revision} = base;
    await run('undo', 'Undoing the last edit…', async (signal, current) => {
      const model = validateSnapshot(await post('/api/core/undo', {opening, revision}, signal));
      if (!current()) return;
      if (model.opening !== opening || model.revision === revision) {
        stale = true;
        clearSelection('Undo did not confirm a new document revision. Close this review and reopen the original.');
        return;
      }
      await installModel(base, model, bookmark, 'Last edit undone.', true, focus);
    });
  }

  async function restoreRevision(target, expectedDigest) {
    const base = snapshot;
    if (!base || stale || editBlocked || pending) return;
    const {opening, revision} = base;
    const bookmark = sourceRange;
    historyRestoreError = '';
    const restored = await run('restore', 'Restoring a document revision…', async (signal, current) => {
      const model = validateSnapshot(await post('/api/core/restore', {opening, revision, target}, signal));
      if (!current()) return;
      if (model.opening !== opening || model.revision === revision || model.sourceSha256 !== expectedDigest) {
        stale = true;
        clearSelection('Restore did not confirm a new document revision. Close this review and reopen the original.');
        return;
      }
      await installModel(base, model, null, 'Document revision restored.');
      return model;
    });
    if (!visible() || fileAction !== 'history' || !fileDialog.open) return;
    if (!restored) {
      historyRestoreError = status;
      if (!fileDialog.contains(document.activeElement)) fileClose.focus({preventScroll: true});
      return;
    }

    // Unlike cancel, a confirmed working restore continues in the editor.
    returnToFile = null;
    fileDialog.close();
    const index = Math.min(bookmark?.index ?? 0, restored.rows.length - 1);
    // Matching text at the bookmarked index in the same-sized projection
    // can reuse the offsets. A changed shape gets a fresh caret, never a guess.
    const unchanged = bookmark && base.rows.length === restored.rows.length &&
      restored.rows[index]?.text === bookmark.row.text;
    if (!unchanged) document.getSelection().removeAllRanges();
    if (index >= 0) {
      focusParagraph(index, false);
      if (unchanged) restoreSourceRange(bookmark, base, restored);
    } else {
      documentSurface.focus({preventScroll: true});
    }
  }

  function shortcuts(event) {
    if (event.defaultPrevented || event.isComposing || event.shiftKey || event.altKey ||
        !(event.ctrlKey || event.metaKey) || !visible()) return;
    const key = event.key.toLowerCase();
    if (key === 's') {
      event.preventDefault();
      if (!event.repeat) {
        if (saveReason) status = saveReason;
        else saveRevision();
      }
      return;
    }
    if (event.repeat || event.target.closest?.('input, textarea, select, [contenteditable]')) return;
    if (!workspace.contains(event.target) && !event.target.closest?.('.file-actions') &&
        !(event.target === document.body && touchesRows(liveRange()))) return;
    if (key === 'b' || key === 'i') {
      event.preventDefault();
      changeFormatting(key === 'b' ? 'bold' : 'italic');
    } else if (key === 'z') {
      event.preventDefault();
      if (undoReason) status = undoReason;
      else undo();
    }
  }

  async function download() {
    if (!canDownload) return;
    const {opening, revision} = snapshot;
    await run('download', 'Downloading reviewed DOCX…', async (signal, current) => {
      const response = await fetch(`/api/core/download?${new URLSearchParams({opening, revision})}`,
        {signal, cache: 'no-store'});
      const bytes = await (await checked(response)).blob();
      if (!current()) return;
      downloadBlob(bytes, `${downloadName()}-reviewed.docx`);
      status = 'Downloaded the current DOCX revision.';
    });
  }

  function downloadName() {
    return (savedVersion?.name ?? file?.name ?? 'Untitled').replace(/\.docx$/iu, '')
      .replace(/[\\/:*?"<>|]/gu, '_') || 'Untitled';
  }

  async function openFileDialog(action, restoreFocus) {
    if (!snapshot || mutating || !visible()) return;
    returnToFile = restoreFocus;
    fileAction = action;
    await tick();
    if (visible() && fileAction === action && !fileDialog.open) {
      // Make native dialog dismissal restore to the editor first. Cancel
      // explicitly returns to File; a successful restore does not.
      if (action === 'history') documentSurface.focus({preventScroll: true});
      fileDialog.showModal();
    }
  }

  function openSaveOptions(restoreFocus) {
    return openFileDialog('save', restoreFocus);
  }

  function openSessionHistory(restoreFocus) {
    return openFileDialog('history', restoreFocus);
  }

  function closeFileDialog() {
    fileAction = null;
    historyRestoreError = '';
    const focus = returnToFile;
    returnToFile = null;
    if (visible()) focus?.();
  }

  export async function downloadOriginal() {
    if (file) {
      downloadBlob(file, file.name);
    } else if (original && !pending) {
      await run('download', 'Downloading the preserved original…', async (signal, current) => {
        const response = await fetch(`/api/core/download?${new URLSearchParams(original)}`, {signal, cache: 'no-store'});
        const bytes = await (await checked(response)).blob();
        if (!current()) return;
        downloadBlob(bytes, `${downloadName()}-original.docx`);
        status = 'Downloaded the preserved original DOCX.';
      });
    }
  }

  export function confirmReplace() {
    if (mutating) throw new Error('Wait for the current DOCX operation to finish.');
    const hasDraft = preview || (selectionId && replacement !== selection?.expectedOld) ||
      (paragraphEdit && draftText !== paragraphEdit.bookmark.row.text);
    if (!saveAttempt && !hasDraft && !((committed || savedVersion) && libraryDirty)) return true;
    return confirm('Replace this formatting workspace? Unsaved DOCX edits will be lost.');
  }

  async function saveRevision() {
    if (saveReason) return;
    const commandFocus = focusedCommand();
    const {opening, revision, sourceSha256} = snapshot;
    // Keep the native head and name unchanged until an ambiguous save can be
    // retried with the identical payload. Only acknowledgement advances base.
    const attempt = saveAttempt ?? {
      opening, revision, sourceSha256, document: savedVersion?.document ?? null,
      base: savedVersion?.revision ?? null, name: libraryName.trim(), requestId: crypto.randomUUID(),
    };
    saveAttempt = attempt;
    const request = new AbortController();
    saveRequest = request;
    saving = true;
    libraryError = '';
    try {
      const result = await libraryPost('save', attempt, request.signal);
      if (request.signal.aborted) return;
      if (!isSavedDocument(result) || result.sha256 !== attempt.sourceSha256 ||
          (attempt.document !== null && attempt.document !== result.document)) {
        throw new Error('The library did not acknowledge the requested revision.');
      }
      savedVersion = result;
      saveAttempt = null;
      if (libraryName.trim() === attempt.name) libraryName = result.name;
      onsaved?.();
    } catch (error) {
      if (request.signal.aborted) return;
      const message = boundedMessage(error.message, 'Request could not be completed.');
      if (error.status === 409) {
        conflict = true;
        saveAttempt = null;
        libraryError = `Save conflict. ${message} Your DOCX is unchanged here. Download it before reopening the saved document.`;
      } else if (error.status >= 400 && error.status < 500 && ![408, 429].includes(error.status)) {
        saveAttempt = null;
        libraryError = `Could not save. ${message}`;
      } else {
        libraryError = `Save not confirmed. ${message} Retry this save before applying more DOCX edits.`;
      }
    } finally {
      if (saveRequest === request) {
        saveRequest = null;
        saving = false;
        await returnCommandFocus(commandFocus);
      }
    }
  }

  function reject() {
    clearSelection(preview ? 'Preview rejected. The DOCX is unchanged.' : 'Review canceled. The DOCX is unchanged.');
    document.getElementById('core-stage')?.focus();
  }

  function invalidatePreview() {
    if (!preview) return;
    preview = null;
    status = 'Input changed. Prepare a new preview before accepting.';
  }

  function trackingChanged() {
    if (pending === 'preview') stopOperation();
    preview = null;
    status = 'Tracking options changed. Prepare a new preview before accepting.';
  }
</script>

<svelte:document onselectionchange={selectionChanged} onkeydown={shortcuts} />

<div class="core-review" bind:this={workspace}>
  <h1 id="core-heading" class="visually-hidden" bind:this={heading} tabindex="-1">Preserving DOCX workspace</h1>
  <div class="writer-quick">
    <div class="actions">
      <button id="core-close" disabled={mutating} onclick={onclose}>Back to text copy</button>
    </div>
  </div>
  <dialog id="native-file-dialog" aria-labelledby="native-file-heading" bind:this={fileDialog} onclose={closeFileDialog}
    oncancel={(event) => { if (pending === 'restore') event.preventDefault(); }}>
    <div class="actions">
      <h2 id="native-file-heading">{fileAction === 'history' ? 'Session history' : 'Save options'}</h2>
      <button id="close-native-file" type="button" bind:this={fileClose} disabled={pending === 'restore'}
        onclick={() => fileDialog.close()}>Close</button>
    </div>
    {#if fileAction === 'save'}
      <form id="library-save-form" class="actions" onsubmit={(event) => { event.preventDefault(); saveRevision(); }}>
        <label for="library-name">Saved document name</label>
        <input id="library-name" type="text" bind:value={libraryName} readonly={saving || !!saveAttempt} />
        <button id="library-save-options" type="submit" disabled={!!saveReason} title={saveReason || undefined}>
          {saveAttempt && !saving ? 'Retry save' : 'Save revision'}
        </button>
      </form>
      <p class="writer-hint" role="status">{saveState}</p>
      <p class="writer-hint">Save stores the current DOCX revision on this server, not text-copy edits, paragraph drafts, or pending previews.</p>
    {:else if fileAction === 'history'}
      <p id="history-restore-status" class="writer-hint" role="status">
        {pending === 'restore' ? 'Restoring a document revision…' : historyRestoreError}
      </p>
      <RevisionHistory model={snapshot} disabled={stale || !!pending || editBlocked} onrestore={restoreRevision} />
    {/if}
  </dialog>
  {#if snapshot}
    {@const paragraphReason = formatReason('spacing', sourceRange, waitReason, sourceProblem)}
    {@const listReason = formatReason('listTools', sourceRange, waitReason, sourceProblem)}
    {@const insertReason = formatReason('insertTools', sourceRange, waitReason, sourceProblem)}
    {@const reviewReason = formatReason('reviewTools', sourceRange, waitReason, sourceProblem)}
    {@const validateReason = waitReason || (!activeRow?.candidate || sourceRange.start === sourceRange.end ?
      (sourceProblem || 'Select text within one candidate paragraph to validate it.') : '')}
    {#snippet home()}
      <WriterGroup label="Styles">
        <div class="actions core-format">
          <label class="core-style" for="fmt-style">Paragraph style
            <select id="fmt-style" value={paragraphStyle} disabled={!!styleReason}
              title={styleReason || undefined} onchange={changeStyle}>
              <option value="" disabled>—</option>
              {#each Object.entries(styles) as [value, label]}
                <option {value}>{label}</option>
              {/each}
            </select>
          </label>
        </div>
        {#if Array.isArray(snapshot.catalog?.paragraphStyles)}
          <details><summary>Manage paragraph styles</summary>
            <ParagraphOptions part="styles" catalog={snapshot.catalog} row={activeRow}
              reason={paragraphReason} onformat={changeFormatting} />
          </details>
        {/if}
      </WriterGroup>
      <WriterGroup label="Font">
        <div class="actions core-format">
          <button id="fmt-bold" aria-pressed={bold} aria-keyshortcuts="Control+B Meta+B"
            disabled={!!inlineReason} title={inlineReason || undefined} aria-describedby="core-font-help"
            onmousedown={(event) => event.preventDefault()} onclick={() => changeFormatting('bold')}>Bold</button>
          <button id="fmt-italic" aria-pressed={italic} aria-keyshortcuts="Control+I Meta+I"
            disabled={!!inlineReason} title={inlineReason || undefined} aria-describedby="core-font-help"
            onmousedown={(event) => event.preventDefault()} onclick={() => changeFormatting('italic')}>Italic</button>
        </div>
        <p class="writer-hint" id="core-font-help">{inlineReason ||
          (bold === 'mixed' || italic === 'mixed' ? 'Mixed formatting in the selection.' : '')}</p>
        <details><summary>More font tools</summary>
          <TextTools row={activeRow} reason={formatReason('textTools', sourceRange, waitReason, sourceProblem)}
            onformat={changeFormatting} />
        </details>
      </WriterGroup>
      <WriterGroup label="Paragraph">
        <div class="actions">
          <button id="paragraph-edit" disabled={!!draftReason} title={draftReason || undefined}
            onmousedown={(event) => event.preventDefault()}
            onclick={() => startParagraphEdit(currentSourceRange()?.index)}>Edit paragraph</button>
        </div>
        <details><summary>Line spacing</summary>
          <ParagraphOptions part="line" row={activeRow} reason={paragraphReason} onformat={changeFormatting} />
        </details>
        <details><summary>Alignment &amp; lists</summary>
          <ListTools catalog={snapshot.catalog} row={activeRow} reason={listReason} onformat={changeFormatting} />
        </details>
      </WriterGroup>
    {/snippet}
    {#snippet insert()}
      <WriterGroup label="Insert content">
        <InsertTools panel="insert" catalog={snapshot.catalog} row={activeRow} range={sourceRange}
          reason={insertReason} onformat={changeFormatting} />
      </WriterGroup>
      <WriterGroup label="Selected objects">
        {#if activeRow?.objectTools?.length}
          <details><summary>Object commands</summary>
            <ObjectTools row={activeRow} disabled={!!waitReason} onformat={changeFormatting} />
          </details>
        {:else}
          <p class="writer-hint">{waitReason || 'Focus a supported table, inline picture, or hyperlink.'}</p>
        {/if}
      </WriterGroup>
    {/snippet}
    {#snippet layout()}
      <WriterGroup label="Paragraph layout">
        <details><summary>Indents &amp; paragraph spacing</summary>
          <ListTools part="indents" row={activeRow} reason={listReason} onformat={changeFormatting} />
          <ParagraphOptions part="spacing" row={activeRow} reason={paragraphReason} onformat={changeFormatting} />
        </details>
      </WriterGroup>
      <WriterGroup label="Pagination &amp; page setup">
        <InsertTools panel="layout" catalog={snapshot.catalog} row={activeRow} range={sourceRange}
          reason={insertReason} onformat={changeFormatting} />
      </WriterGroup>
    {/snippet}
    {#snippet viewPanel()}
      {#if view}{@render view()}{/if}
    {/snippet}
    {#snippet review()}
      <WriterGroup label="Replacement" flyout={!!selectionId} bind:this={replacementGroup}>
        <p class="writer-hint" id="core-validate-help">{validateReason ||
          'Validate the selected text to preview or track a replacement in Word.'}</p>
        <div class="actions">
          <button id="core-stage" disabled={!!validateReason} aria-describedby="core-validate-help"
            onmousedown={(event) => event.preventDefault()} onclick={() => stageSelection()}>Validate selection</button>
        </div>
        {@render replacementPanel()}
      </WriterGroup>
      <WriterGroup label="Proofing">
        {#if activeRow?.candidate && !stale}
          {#key `${snapshot.revision}:${activeRow.id}`}
            <div bind:this={proofreadingPanel} inert={!!paragraphEdit}>
              <Proofread text={activeRow.text} onreplace={proofreadReplacement(snapshot, activeRow)} />
            </div>
          {/key}
        {:else}
          <p class="writer-hint">{waitReason || 'Focus a candidate paragraph to check spelling and grammar.'}</p>
        {/if}
      </WriterGroup>
      <WriterGroup label="Comments &amp; changes">
        <details><summary>Comments and tracked changes</summary>
          <ReviewTools catalog={snapshot.catalog} row={activeRow} reason={reviewReason} onformat={changeFormatting} />
        </details>
      </WriterGroup>
    {/snippet}
    <WriterTabs id="docx" tabs={[
      {id: 'home', label: 'Home', content: home},
      ...(snapshot.catalog?.insertTools ? [
        {id: 'insert', label: 'Insert', content: insert},
        {id: 'layout', label: 'Layout', content: layout},
      ] : []),
      {id: 'review', label: 'Review', content: review},
      {id: 'view', label: 'View', content: viewPanel},
    ]} />
  {/if}
  <main class="workspace" aria-labelledby="core-heading" bind:this={documentSurface} tabindex="-1">
    <p id="core-status" class="writer-hint" role="status">{status}</p>
    {#if snapshot}
      <section class="rewrite-panel source-sheet sheet" aria-labelledby="core-body-heading">
        <h2 id="core-body-heading" class="visually-hidden">Document text</h2>
        <p id="core-selection-help" class="visually-hidden">Focus a supported paragraph, then choose Edit paragraph on Home or double-click the text.
          Changes here do not overwrite the upload or update the separate text copy.</p>
      {#key snapshot.revision}
        <div id="core-rows" bind:this={rowsElement} aria-describedby="core-selection-help">
          {#each snapshot.rows as row, index}
            <div class="core-row" class:core-row-active={row === activeRow} style:--core-before={points(row.spacing?.beforePt)}
              style:--core-after={points(row.spacing?.afterPt)}
              style:--core-line={row.spacing?.lineMultiple > 0 ? row.spacing.lineMultiple : undefined}>
              <span class="core-row-label">{row.candidate ? 'Candidate' : writable(row) ? 'Editable paragraph' : 'Read-only text'}</span>
              {#if !headingTag(row) && !row.spans?.some(span => span.bold || span.italic)}
                <!-- svelte-ignore a11y_no_noninteractive_tabindex (Focus selects the paragraph for keyboard formatting.) -->
                <p data-core-row={row.id ?? ''} data-core-index={index} data-candidate={row.candidate}
                  data-write-candidate={writable(row)}
                   data-format-candidate={row.formatCandidate === true} tabindex={canFocusRow(row) ? 0 : -1}
                  onfocus={(event) => focusRow(event, index)} ondblclick={() => startParagraphEdit(index)}>{row.text}</p>
              {:else}
                <!-- svelte-ignore a11y_no_static_element_interactions (Edit paragraph provides the equivalent keyboard action.) -->
                <svelte:element this={headingTag(row) ?? 'p'}
                  data-core-row={row.id ?? ''} data-core-index={index} data-candidate={row.candidate}
                  data-write-candidate={writable(row)}
                   data-format-candidate={row.formatCandidate === true} tabindex={canFocusRow(row) ? 0 : -1}
                  onfocus={(event) => focusRow(event, index)} ondblclick={() => startParagraphEdit(index)}>{#each textSegments(row) as segment}
                    {#if segment.bold && segment.italic}<strong><em>{segment.text}</em></strong>
                    {:else if segment.bold}<strong>{segment.text}</strong>
                    {:else if segment.italic}<em>{segment.text}</em>
                    {:else}{segment.text}{/if}
                  {/each}</svelte:element>
              {/if}
              {#if paragraphEdit?.bookmark.index === index}
                <form class="paragraph-editor" aria-label="Edit paragraph" onsubmit={(event) => {
                  event.preventDefault();
                  applyParagraphEdit();
                }}>
                  <label for="paragraph-draft">Paragraph draft</label>
                  <p id="paragraph-draft-help">Single paragraph only. Apply to update the DOCX, or cancel to discard this draft.</p>
                  <textarea id="paragraph-draft" rows="3" bind:this={draftField} bind:value={draftText}
                    aria-describedby="paragraph-draft-help paragraph-draft-error" readonly={pending === 'write'}
                    oncompositionstart={() => { composing = true; }} oncompositionend={() => { composing = false; }}
                    oninput={() => { if (!stale) draftError = ''; }}></textarea>
                  <p id="paragraph-draft-error" class="rewrite-status" role="status">{draftError}</p>
                  <div class="actions">
                    <button id="paragraph-apply" class="primary" type="submit"
                      disabled={stale || !!pending || composing || draftText === row.text}>Apply paragraph edit</button>
                    <button id="paragraph-cancel" type="button" disabled={pending === 'write'}
                      onclick={cancelParagraphEdit}>Cancel paragraph edit</button>
                  </div>
                </form>
              {/if}
            </div>
          {/each}
        </div>
      {/key}
      </section>
    {/if}
  </main>
</div>
{#snippet replacementPanel()}
  {#if selectionId}
    <section class="rewrite-panel" aria-labelledby="core-preview-heading" inert={!!paragraphEdit}>
      <h2 id="core-preview-heading" tabindex="-1">Prepare a replacement</h2>
      <dl class="rewrite-comparison">
        <div><dt>Validated passage</dt><dd id="core-selection">{selection.expectedOld}</dd></div>
      </dl>
      <label for="core-replacement">Manual replacement</label>
      <textarea id="core-replacement" rows="2" bind:this={replacementField} bind:value={replacement}
        readonly={!!pending} oninput={invalidatePreview}></textarea>
      <div class="core-tracking">
        <label for="core-track">
          <input id="core-track" type="checkbox" bind:checked={trackReplacement}
            disabled={mutating} onchange={trackingChanged} aria-describedby="core-track-help" />
          Track text replacement in Word
        </label>
        <p id="core-track-help">Works for a changed, nonempty replacement of one complete Word text run.
          Does not track formatting.</p>
        {#if trackReplacement}
          <label for="core-author">Track changes author</label>
          <input id="core-author" type="text" bind:value={trackedAuthor} required
            readonly={mutating} oninput={trackingChanged} />
        {/if}
      </div>
      <div class="actions">
        <button id="core-preview" disabled={!!pending || authorMissing} onclick={() => preparePreview(false)}>Preview replacement</button>
      </div>
      {#if mode}
        <form onsubmit={(event) => { event.preventDefault(); preparePreview(true); }}>
          <label for="core-instruction">Rewrite instruction (optional)</label>
          <p id="core-provider-note">
            Only Generate sends the selected text and instruction to the configured provider, if enabled.
            {mode === 'example' ? ' Offline example: the local demo server does not call a provider.' : ' Provider mode is enabled.'}
          </p>
          <textarea id="core-instruction" rows="2" bind:value={instruction} readonly={!!pending}
            aria-describedby="core-provider-note" oninput={invalidatePreview}></textarea>
          <div class="actions">
            <button id="core-generate" type="submit" disabled={!!pending || authorMissing || !instruction.trim()}>Generate</button>
          </div>
        </form>
      {:else}
        <p>Manual preview works without a rewrite provider.</p>
      {/if}
      {#if preview}
        {#if preview.mode === 'example'}<p>Offline example · core-validated preview</p>{/if}
        {#if preview.trackedAuthor}<p>Word will track this text replacement under the author {preview.trackedAuthor}.</p>{/if}
        <dl class="rewrite-comparison">
          <div><dt>Before</dt><dd id="core-before">{preview.before}</dd></div>
          <div><dt>After</dt><dd id="core-after">{preview.after}</dd></div>
        </dl>
        <p class="core-digest">Preview SHA-256: <code id="core-output-sha256">{preview.outputSha256}</code></p>
      {/if}
      <div class="actions">
        {#if preview}
          <button class="primary" id="core-accept" disabled={!!pending || editBlocked || preview.before === preview.after}
            onclick={accept}>Accept</button>
        {/if}
        <button id="core-reject" disabled={mutating} onclick={reject}>{preview ? 'Reject' : 'Cancel review'}</button>
      </div>
    </section>
  {/if}
{/snippet}
