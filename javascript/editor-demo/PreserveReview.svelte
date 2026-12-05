<script>
  import { onMount, tick } from 'svelte';

  let { file, onclose, downloadBlob } = $props();
  let heading;
  let rowsElement = $state(), replacementField = $state();
  let snapshot = $state.raw(null), committed = $state(false), stale = $state(false);
  let selection = $state.raw(null), selectionId = $state(null), preview = $state.raw(null);
  let instruction = $state(''), replacement = $state(''), mode = $state(null);
  let pending = $state(null), status = $state('Opening original with rocx…');
  let operation, rememberedRange;
  const forbiddenText = /[\u0000-\u001f\u0085\u2028\u2029\ufffe\uffff]/u;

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
    pending = null;
  }

  function clearSelection(message) {
    stopOperation();
    selection = null;
    selectionId = null;
    preview = null;
    instruction = '';
    replacement = '';
    status = message;
  }

  async function run(stage, message, work) {
    stopOperation();
    const controller = new AbortController();
    operation = controller;
    pending = stage;
    status = message;
    const current = () => operation === controller;
    try {
      await work(controller.signal, current);
    } catch (error) {
      if (!current()) return;
      const message = boundedMessage(error.message, 'Request could not be completed.');
      if (error.status === 409) {
        stale = true;
        clearSelection(`${message} Close this review and reopen the original to try again.`);
      } else {
        status = message;
      }
    } finally {
      if (current()) stopOperation();
    }
  }

  function validateSnapshot(model) {
    if (typeof model?.opening !== 'string' || typeof model.revision !== 'string' ||
        !/^[a-f0-9]{64}$/u.test(model.sourceSha256) || !Array.isArray(model.rows) ||
        model.rows.some(row => typeof row?.text !== 'string' || typeof row.candidate !== 'boolean' ||
          (row.candidate && typeof row.id !== 'string'))) {
      throw new Error('The core returned an invalid document projection.');
    }
    return model;
  }

  onMount(() => {
    heading.focus();
    run('open', 'Opening original with rocx…', async (signal, current) => {
      const response = await fetch('/api/core/open', {method: 'POST', body: file, signal, cache: 'no-store',
        headers: {'Content-Type': 'application/vnd.openxmlformats-officedocument.wordprocessingml.document'}});
      const model = validateSnapshot(await (await checked(response)).json());
      if (!current()) return;
      snapshot = model;
      status = model.rows.some(row => row.candidate)
        ? 'Select text in one candidate paragraph, then validate the selection.'
        : 'No candidate paragraphs. Review is read-only; you can download the original or return to the text copy.';
    });
    const modeRequest = new AbortController();
    fetch('/api/rewrite/status', {signal: modeRequest.signal, cache: 'no-store'})
      .then(checked).then(response => response.json())
      .then(result => {
        if (!modeRequest.signal.aborted && (result.mode === 'provider' || result.mode === 'example')) mode = result.mode;
      }).catch(() => {}); // Manual replacement does not require the rewrite service.
    return () => {
      modeRequest.abort();
      stopOperation();
    };
  });

  function liveRange() {
    const selected = document.getSelection();
    return selected?.rangeCount === 1 ? selected.getRangeAt(0) : null;
  }

  function touchesRows(range) {
    return range && rowsElement &&
      (rowsElement.contains(range.startContainer) || rowsElement.contains(range.endContainer));
  }

  function sameRange(a, b) {
    return a.startContainer === b.startContainer && a.startOffset === b.startOffset &&
      a.endContainer === b.endContainer && a.endOffset === b.endOffset;
  }

  function selectionChanged() {
    const range = liveRange();
    if (!touchesRows(range) || pending === 'accept') return;
    rememberedRange = range.collapsed ? null : range.cloneRange();
    if (selection && !sameRange(range, selection.range)) {
      clearSelection('Selection changed. Validate the new selection to continue.');
    }
  }

  function selectionCurrent(candidate) {
    if (!candidate || selection !== candidate || snapshot !== candidate.base || stale) return false;
    const range = liveRange();
    return !touchesRows(range) || sameRange(range, candidate.range);
  }

  function selectionResultCurrent(candidate, current) {
    if (!current()) return false;
    if (selectionCurrent(candidate)) return true;
    clearSelection('Selection changed. Validate the new selection to continue.');
    return false;
  }

  async function stageSelection() {
    if (!snapshot || stale || pending === 'accept' || pending === 'download') return;
    const range = liveRange();
    const selected = touchesRows(range) || (range && !range.collapsed) ? range : rememberedRange;
    const node = selected?.startContainer;
    const element = node?.parentElement;
    const row = snapshot.rows.find(row => row.candidate && row.id === element?.dataset.coreRow);
    const invalid = 'Select nonempty text within one candidate paragraph. Read-only rows cannot be edited.';
    clearSelection(invalid);
    if (!row || !selected || selected.collapsed || node.nodeType !== Node.TEXT_NODE ||
        selected.endContainer !== node || element.parentElement?.parentElement !== rowsElement ||
        element.childNodes.length !== 1 || node.data !== row.text) return;
    const start = selected.startOffset, end = selected.endOffset;
    const text = row.text;
    if (!Number.isInteger(start) || !Number.isInteger(end) || start < 0 || start >= end || end > text.length ||
        !text.isWellFormed() || !text.slice(0, start).isWellFormed() || !text.slice(0, end).isWellFormed()) {
      status = 'Selection must use complete Unicode characters.';
      return;
    }
    const expectedOld = text.slice(start, end);
    const base = snapshot;
    const candidate = {base, range: selected.cloneRange(), expectedOld};
    selection = candidate;
    await run('selection', 'Validating the original selection…', async (signal, current) => {
      const {opening, revision, sourceSha256} = base;
      const result = await post('/api/core/selection', {opening, revision, sourceSha256, row: row.id,
        start: Array.from(text.slice(0, start)).length, end: Array.from(text.slice(0, end)).length,
        expectedOld}, signal);
      if (!selectionResultCurrent(candidate, current)) return;
      if (typeof result.selection !== 'string') throw new Error('The core did not validate the selection.');
      selectionId = result.selection;
      replacement = expectedOld;
      status = 'Selection validated. Generate a suggestion or preview a manual replacement.';
      await tick();
      if (current() && document.activeElement?.id === 'core-stage') replacementField.focus();
    });
  }

  async function preparePreview(useRewrite) {
    if (!selectionId || pending || (useRewrite && (!mode || !instruction.trim()))) return;
    const candidate = selection;
    if (!selectionCurrent(candidate)) {
      clearSelection('Selection changed. Validate the new selection to continue.');
      return;
    }
    const id = selectionId;
    const prompt = instruction.trim();
    preview = null;
    await run('preview', useRewrite ? 'Generating a suggestion…' : 'Preparing a core preview…', async (signal, current) => {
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
      status = 'Preparing a core preview…';
      const result = await post('/api/core/preview', {selection: id, replacement: proposed}, signal);
      if (!selectionResultCurrent(candidate, current)) return;
      if (typeof result.preview !== 'string' || !/^[a-f0-9]{64}$/u.test(result.outputSha256) ||
          result.before !== candidate.expectedOld || result.after !== proposed) {
        throw new Error('The core returned a preview that does not match the requested replacement.');
      }
      preview = {...result, mode: suggestionMode};
      status = result.before === result.after ? 'No changes to accept.' : 'Preview ready. Review before accepting.';
    });
  }

  async function accept() {
    if (!preview || pending || preview.before === preview.after) return;
    if (!selectionCurrent(selection)) {
      clearSelection('Selection changed. Validate the new selection to continue.');
      return;
    }
    const base = snapshot;
    const {opening, revision} = base;
    const {preview: id, outputSha256} = preview;
    await run('accept', 'Accepting the reviewed bytes…', async (signal, current) => {
      const model = validateSnapshot(await post('/api/core/accept',
        {opening, revision, preview: id, outputSha256}, signal));
      if (!current()) return;
      if (model.opening !== opening || model.revision === revision || model.sourceSha256 !== outputSha256) {
        stale = true;
        clearSelection('Acceptance did not confirm the reviewed bytes. Close this review and reopen the original.');
        return;
      }
      snapshot = model;
      committed = true;
      rememberedRange = null;
      clearSelection('Accepted. Download the reviewed DOCX; the original upload and text copy are unchanged.');
      await tick();
      document.getElementById('core-download')?.focus();
    });
  }

  async function download() {
    if (!snapshot || !committed || pending || stale) return;
    const {opening, revision} = snapshot;
    await run('download', 'Downloading reviewed DOCX…', async (signal, current) => {
      const response = await fetch(`/api/core/download?${new URLSearchParams({opening, revision})}`,
        {signal, cache: 'no-store'});
      const bytes = await (await checked(response)).blob();
      if (!current()) return;
      downloadBlob(bytes, `${file.name.replace(/\.docx$/iu, '')}-reviewed.docx`);
      status = 'Downloaded the accepted DOCX revision.';
    });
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
</script>

<svelte:document onselectionchange={selectionChanged} />

<main class="workspace core-review" aria-labelledby="core-heading">
  <div class="workspace-header">
    <div>
      <p class="eyebrow">Source-preserving review</p>
      <h1 id="core-heading" bind:this={heading} tabindex="-1">Review original DOCX</h1>
    </div>
    <div class="actions">
      <button id="core-close" disabled={pending === 'accept'} onclick={onclose}>Back to text copy</button>
      <button class="primary" id="core-download" disabled={!committed || stale || !!pending}
        onclick={download}>Download reviewed DOCX</button>
    </div>
  </div>
  <p>Opened from <strong>{file.name}</strong>, independently of any unsaved text-copy edits.
    Accepting here does not update the text copy or overwrite the upload.</p>
  <p id="core-status" role="status">{status}</p>
  {#if snapshot}
    <section class="rewrite-panel" aria-labelledby="core-body-heading">
      <h2 id="core-body-heading">Document text (read-only)</h2>
      <p id="core-selection-help">Select part of a single candidate paragraph, then validate it.
        Rows marked read-only cannot be edited by this command.</p>
      {#key snapshot.revision}
        <div id="core-rows" bind:this={rowsElement} aria-describedby="core-selection-help">
          {#each snapshot.rows as row}
            <div class="core-row">
              <span class="core-row-label">{row.candidate ? 'Candidate' : 'Read-only'}</span>
              <p data-core-row={row.id ?? ''} data-candidate={row.candidate}>{row.text}</p>
            </div>
          {/each}
        </div>
      {/key}
      <div class="actions">
        <button id="core-stage" disabled={stale || pending === 'accept' || pending === 'download' ||
            !snapshot.rows.some(row => row.candidate)}
          onmousedown={(event) => event.preventDefault()} onclick={stageSelection}>Validate selection</button>
      </div>
    </section>
  {/if}
  {#if selectionId}
    <section class="rewrite-panel" aria-labelledby="core-preview-heading">
      <h2 id="core-preview-heading">Prepare a replacement</h2>
      <dl class="rewrite-comparison">
        <div><dt>Validated passage</dt><dd id="core-selection">{selection.expectedOld}</dd></div>
      </dl>
      <label for="core-replacement">Manual replacement</label>
      <textarea id="core-replacement" rows="2" bind:this={replacementField} bind:value={replacement}
        readonly={!!pending} oninput={invalidatePreview}></textarea>
      <div class="actions">
        <button id="core-preview" disabled={!!pending} onclick={() => preparePreview(false)}>Preview replacement</button>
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
            <button id="core-generate" type="submit" disabled={!!pending || !instruction.trim()}>Generate</button>
          </div>
        </form>
      {:else}
        <p>Manual preview works without a rewrite provider.</p>
      {/if}
      {#if preview}
        {#if preview.mode === 'example'}<p>Offline example · core-validated preview</p>{/if}
        <dl class="rewrite-comparison">
          <div><dt>Before</dt><dd id="core-before">{preview.before}</dd></div>
          <div><dt>After</dt><dd id="core-after">{preview.after}</dd></div>
        </dl>
        <p class="core-digest">Preview SHA-256: <code id="core-output-sha256">{preview.outputSha256}</code></p>
      {/if}
      <div class="actions">
        {#if preview}
          <button class="primary" id="core-accept" disabled={!!pending || preview.before === preview.after}
            onclick={accept}>Accept</button>
        {/if}
        <button id="core-reject" disabled={pending === 'accept'} onclick={reject}>{preview ? 'Reject' : 'Cancel review'}</button>
      </div>
    </section>
  {/if}
</main>
