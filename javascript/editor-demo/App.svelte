<script>
  import { onMount, tick } from 'svelte';
  import PreserveReview, { validateSnapshot } from './PreserveReview.svelte';
  import SavedDocuments, { isSavedDocument, libraryPost } from './SavedDocuments.svelte';
  import WorkspaceTools from './WorkspaceTools.svelte';
  import TextEditingTools from './TextEditingTools.svelte';
  import Proofread from './Proofread.svelte';
  import WriterTabs from './WriterTabs.svelte';
  let page = $state(), picker;
  let instructionField = $state();
  let openedOriginal = $state.raw(null);
  let nativeWorkspace = $state.raw(null);
  let preserveReview = $state(), library;
  let preserving = $state(false), preserveStart = $state();
  let textTab = $state('home');
  let viewQuery = $state(''), viewZoom = $state(100), viewFit = $state(false), viewMarks = $state(false);
  let title = $state(''), text = $state(''), ready = $state(false);
  let opening = $state(0);
  let busy = $state(false), dirty = $state(false), status = $state('Opening sample…');
  let savedTitle = '', savedText = '';
  const words = $derived(text.trim() ? text.trim().split(/\s+/u).length : 0);
  let editorSelection;
  let target = $state.raw(null), proposal = $state.raw(null);
  let instruction = $state(''), rewriteMode = $state(null), rewriteStatus = $state('');
  let generating = $state(false), request;
  const paragraphBreak = /[\r\n\u2028\u2029]/u;

  function clearRewrite(message = '') {
    request?.abort();
    request = null;
    target = null;
    proposal = null;
    generating = false;
    rewriteStatus = message;
  }

  function liveRange() {
    const selection = document.getSelection();
    return selection?.rangeCount === 1 ? selection.getRangeAt(0) : null;
  }

  function inEditor(range) {
    return range && page?.contains(range.startContainer) && page.contains(range.endContainer);
  }

  function sameRange(a, b) {
    return a.startContainer === b.startContainer && a.startOffset === b.startOffset &&
      a.endContainer === b.endContainer && a.endOffset === b.endOffset;
  }

  function selectionChanged() {
    const range = liveRange();
    const selected = inEditor(range) && !range.collapsed;
    // Focusing a control can collapse the browser selection without changing
    // the draft. Only a new editor selection or caret supersedes the target.
    if (selected || document.activeElement === page) {
      editorSelection = selected ? range.cloneRange() : null;
      if (target && (!selected || !sameRange(range, target.range))) {
        clearRewrite('Selection changed. Start another rewrite to use it.');
      }
    }
  }

  function paragraphOf(node) {
    const element = node.nodeType === Node.ELEMENT_NODE ? node : node.parentElement;
    return element.closest('div, p') || page;
  }

  function currentTarget(candidate) {
    if (target !== candidate || !inEditor(candidate.range) || page.innerText !== candidate.body ||
        candidate.range.toString() !== candidate.text) return false;
    const range = liveRange();
    if (inEditor(range) && !range.collapsed) return sameRange(range, candidate.range);
    return document.activeElement !== page;
  }

  async function startRewrite() {
    const live = liveRange();
    const range = live && !live.collapsed ? live : editorSelection;
    clearRewrite();
    if (!inEditor(range) || range.collapsed || !range.toString().trim() ||
        paragraphBreak.test(range.toString()) ||
        paragraphOf(range.startContainer) !== paragraphOf(range.endContainer) ||
        range.cloneContents().querySelector('br, div, p')) {
      rewriteStatus = 'Select text within one paragraph, then choose Rewrite selection.';
      return;
    }
    const candidate = {range: range.cloneRange(), text: range.toString(), body: page.innerText};
    target = candidate;
    instruction = '';
    rewriteMode = null;
    rewriteStatus = 'Checking rewrite mode…';
    await tick();
    if (target !== candidate) return;
    instructionField.focus();
    try {
      const response = await fetch('/api/rewrite/status', {cache: 'no-store'});
      if (!response.ok) throw new Error();
      const {mode} = await response.json();
      if (mode !== 'provider' && mode !== 'example') throw new Error();
      if (target !== candidate) return;
      rewriteMode = mode;
      rewriteStatus = '';
    } catch {
      if (target === candidate) rewriteStatus = 'Rewrite mode unavailable. Choose Rewrite selection to retry.';
    }
  }

  async function generateRewrite() {
    const candidate = target;
    const prompt = instruction.trim();
    if (!candidate || !prompt || !rewriteMode || generating || busy) return;
    if (!currentTarget(candidate)) {
      clearRewrite('The passage changed. Select it again to rewrite.');
      return;
    }
    const controller = new AbortController();
    request = controller;
    generating = true;
    proposal = null;
    rewriteStatus = 'Generating a proposal…';
    try {
      const response = await fetch('/api/rewrite', {method: 'POST', signal: controller.signal,
        headers: {'Content-Type': 'application/json'},
        body: JSON.stringify({text: candidate.text, instruction: prompt})});
      if (!response.ok) throw new Error();
      const {replacement, mode} = await response.json();
      if (request !== controller) return;
      if (!currentTarget(candidate)) {
        clearRewrite('The passage changed. Select it again to rewrite.');
        return;
      }
      if (typeof replacement !== 'string' || !replacement.trim() || paragraphBreak.test(replacement) ||
          (mode !== 'provider' && mode !== 'example')) throw new Error();
      proposal = {replacement, mode};
      rewriteStatus = 'Proposal ready. Review before accepting.';
    } catch {
      if (request === controller) rewriteStatus = 'Could not generate a single-paragraph rewrite. Try again.';
    } finally {
      if (request === controller) {
        request = null;
        generating = false;
      }
    }
  }

  function acceptRewrite() {
    const candidate = target;
    if (!candidate || !proposal || busy) return;
    if (!currentTarget(candidate)) {
      clearRewrite('The passage changed. Select it again to rewrite.');
      return;
    }
    const {replacement} = proposal;
    clearRewrite();
    page.focus();
    const selection = document.getSelection();
    selection.removeAllRanges();
    selection.addRange(candidate.range);
    // The same native edit history handles typing, this replacement, and undo.
    if (replacement === candidate.text) {
      rewriteStatus = 'No changes to apply.';
    } else if (document.execCommand('insertText', false, replacement)) {
      text = page.innerText;
      changed();
      rewriteStatus = 'Rewrite accepted. Undo restores the original passage.';
    } else {
      rewriteStatus = 'This browser could not apply the rewrite.';
    }
  }

  function rejectRewrite() {
    clearRewrite(proposal ? 'Rewrite rejected. Document unchanged.' : 'Rewrite canceled.');
    page.focus();
  }

  function changed() {
    dirty = title !== savedTitle || text !== savedText;
    status = dirty ? 'Edited · download a text copy to save' : 'Ready to edit';
  }
  function draftChanged() {
    editorSelection = null;
    if (target) clearRewrite('Document changed. Start another rewrite to continue.');
  }
  function input() { draftChanged(); text = page.innerText; changed(); }
  async function display(model) {
    editorSelection = null;
    clearRewrite();
    // Gecko can retain native undo even when an editable element is replaced.
    // End the editing session before mounting fresh controls for this opening.
    ready = false;
    textTab = 'home';
    await tick();
    title = model.title;
    text = model.paragraphs.join('\n');
    opening += 1;
    await tick();
    page.textContent = text;
    ready = true;
    savedTitle = title;
    savedText = text;
    dirty = false;
    status = 'Ready to edit';
  }
  async function checked(response) {
    if (!response.ok) {
      const error = await response.json().catch(() => ({}));
      throw new Error(error.error || `Request failed (${response.status})`);
    }
    return response;
  }
  onMount(async () => {
    busy = true;
    try { await display(await (await checked(await fetch('/api/sample'))).json()); }
    catch (e) { status = e.message; }
    finally { busy = false; }
  });
  async function openFile() {
    const file = picker.files[0]; picker.value = '';
    if (!file || busy) return;
    draftChanged();
    busy = true;
    try {
      const model = await (await checked(await fetch('/api/open', {method:'POST', body:file,
        headers:{'Content-Type':'application/vnd.openxmlformats-officedocument.wordprocessingml.document'}}))).json();
      if (dirty && !confirm('Replace the current unsaved edits?')) return;
      if (preserveReview && !preserveReview.confirmReplace()) return;
      preserving = false;
      nativeWorkspace = null;
      await display({...model, title: model.title || file.name.replace(/\.docx$/i, '')});
      openedOriginal = file;
      status = 'Opened as text · original available separately';
    } catch (e) { status = e.message; }
    finally { busy = false; }
  }
  function downloadBlob(blob, name) {
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = name;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 10000);
  }
  function downloadOriginal() {
    if (preserving) preserveReview?.downloadOriginal();
    else if (openedOriginal) downloadBlob(openedOriginal, openedOriginal.name);
  }
  async function openSavedDocument(document) {
    if (busy) return false;
    busy = true;
    try {
      const {model, saved} = await libraryPost('open', {document});
      if (!isSavedDocument(saved) || saved.document !== document ||
          saved.sha256 !== model?.sourceSha256 || !model.originalRevision) {
        throw new Error('The library returned an invalid saved document.');
      }
      validateSnapshot(model);
      if (preserveReview && !preserveReview.confirmReplace()) return false;
      // The hidden text-copy workspace (including unsaved edits) stays intact.
      editorSelection = null;
      nativeWorkspace = {model, saved};
      preserving = true;
      return true;
    } finally {
      busy = false;
    }
  }
  async function newDocument() {
    if (busy || (dirty && !confirm('Start a new document and discard the unsaved text-copy edits?'))) return;
    if (preserveReview && !preserveReview.confirmReplace()) return;
    preserving = false;
    nativeWorkspace = null;
    openedOriginal = null;
    await display({title: 'Untitled document', paragraphs: ['']});
    await tick();
    page.focus();
  }
  async function startPreserveReview() {
    if (!ready || busy) return;
    editorSelection = null;
    clearRewrite();
    busy = true;
    try {
      if (!nativeWorkspace) {
        if (openedOriginal) nativeWorkspace = {file: openedOriginal};
        else {
          // Materialize the starter document once. Returning to the formatting
          // workspace resumes its native revision, not a new flattened copy.
          const name = title.trim() || 'Untitled';
          const response = await checked(await fetch('/api/export', {method:'POST',
            headers:{'Content-Type':'application/json'},
            body:JSON.stringify({title:name, paragraphs:page.innerText.split('\n')})}));
          nativeWorkspace = {file: new File([await response.blob()], `${name}.docx`)};
        }
      }
      preserving = true;
    } catch (e) { status = e.message; }
    finally { busy = false; }
  }
  async function closePreserveReview() {
    preserving = false;
    await tick();
    preserveStart?.focus();
  }
  async function download() {
    const currentTitle = title, currentText = page.innerText, name = title.trim() || 'Untitled';
    busy = true;
    try {
      const res = await checked(await fetch('/api/export', {method:'POST',
        headers:{'Content-Type':'application/json'},
        body:JSON.stringify({title:name, paragraphs:currentText.split('\n')})}));
      downloadBlob(await res.blob(), name.replace(/[\\/:*?"<>|]/g,'_') + '.docx');
      savedTitle = currentTitle; savedText = currentText;
      changed();
      if (!dirty) status = 'Downloaded DOCX text copy';
    } catch (e) { status = e.message; }
    finally { busy = false; }
  }
  function history(command) { page.focus(); document.execCommand(command); }
</script>

<svelte:document onselectionchange={selectionChanged} />

{#snippet viewTools()}
  <WorkspaceTools {preserving} {title}
    bind:query={viewQuery} bind:zoom={viewZoom} bind:fit={viewFit} bind:showMarks={viewMarks} />
{/snippet}

<header class="app-bar"><div class="app-bar-inner">
  <div class="brand"><span class="brand-icon" aria-hidden="true">▤</span> rocx <span class="brand-secondary">Writer</span></div>
  <div class="document-name">
    {#if preserving}
      <span class="file-kind">Preserving DOCX</span>
      <strong class="file-name">{nativeWorkspace.saved?.name ?? nativeWorkspace.file.name}</strong>
    {:else}
      <label for="title">Document name · text copy</label>
      {#key opening}
        <input id="title" value={title} oninput={(e) => { draftChanged(); title = e.currentTarget.value; changed(); }} disabled={!ready} />
      {/key}
      <span id="status" role="status" data-state={dirty ? 'dirty' : 'ready'}>{status}</span>
    {/if}
  </div>
  <div class="actions file-actions">
    {#if !preserving}
      <button id="text-new" type="button" disabled={!ready || busy} onclick={newDocument}>New document</button>
    {/if}
    <button disabled={busy} onclick={() => picker.click()}>Open DOCX</button>
    <input hidden type="file" accept=".docx" bind:this={picker} onchange={openFile} />
    {#if preserving || openedOriginal}
      <button id="download-original" disabled={busy || (preserving && !preserveReview)}
        onclick={downloadOriginal}>Download original</button>
    {/if}
    {#if !preserving}
      <button class="primary" id="download" disabled={!ready || busy} onclick={download}>Download text copy</button>
    {/if}
  </div>
  <SavedDocuments bind:this={library} disabled={busy} onopen={openSavedDocument} />
</div></header>
{#if nativeWorkspace}
  <div hidden={!preserving}>
    {#key nativeWorkspace}
      <PreserveReview {...nativeWorkspace} bind:this={preserveReview} onclose={closePreserveReview}
        onsaved={() => library.refresh()} {downloadBlob} view={preserving ? viewTools : undefined} />
    {/key}
  </div>
{/if}
<div class="text-workspace" hidden={preserving}>
  <div class="writer-quick">
    <div class="actions" role="group" aria-label="Text copy actions">
      <button disabled={!ready} onmousedown={(e) => e.preventDefault()} onclick={() => history('undo')}>↶ Undo</button>
      <button disabled={!ready} onmousedown={(e) => e.preventDefault()} onclick={() => history('redo')}>↷ Redo</button>
      <button id="core-open" bind:this={preserveStart} disabled={!ready || busy}
        onclick={startPreserveReview}>{nativeWorkspace ? 'Resume DOCX formatting' : 'Format & review DOCX'}</button>
    </div>
  </div>
  {#snippet home()}
    <p class="writer-hint">Text copy · DOCX formatting and objects are not included.</p>
    <TextEditingTools {page} {ready} {busy} {title} />
  {/snippet}
  {#snippet review()}
    <div class="actions"><button id="rewrite-start" disabled={!ready || busy} onmousedown={(e) => e.preventDefault()}
      onclick={startRewrite}>Rewrite selection</button></div>
    <Proofread {text} {page} />
    {@render rewritePanel()}
  {/snippet}
  {#snippet view()}
    {#if !preserving}{@render viewTools()}{/if}
  {/snippet}
  <WriterTabs id="text" bind:active={textTab} tabs={[
    {id: 'home', label: 'Home', content: home},
    {id: 'review', label: 'Review', content: review},
    {id: 'view', label: 'View', content: view},
  ]} />
  <main class="workspace">
    <article class="sheet">
      <h1>{title || 'Untitled document'}</h1>
      {#key opening}
        <div id="page" role="textbox" tabindex="0" aria-label="Document text" aria-multiline="true"
          contenteditable={ready ? 'plaintext-only' : 'false'} bind:this={page}
          oncompositionstart={draftChanged} oninput={input}></div>
      {/key}
    </article>
  </main>
  <footer class="status-bar"><div class="status-inner">
    <span id="word-count">{words} {words === 1 ? 'word' : 'words'}</span>
  </div></footer>
</div>

{#snippet rewritePanel()}
  {#if target}
    <section class="rewrite-panel" aria-labelledby="rewrite-heading">
      <h2 id="rewrite-heading">Review a rewrite</h2>
      <p>Only when you choose Generate, the selected text and instruction are sent to the configured provider, if enabled.</p>
      {#if rewriteMode === 'example'}
        <p><strong>Offline example:</strong> Uses the local demo server, not an AI provider.</p>
      {:else if rewriteMode === 'provider'}
        <p><strong>Provider mode:</strong> Generate sends your selection and instruction to the provider.</p>
      {/if}
      <dl class="rewrite-comparison">
        <div><dt>Before · selected text</dt><dd id="rewrite-before">{target.text}</dd></div>
        {#if proposal}
          <div><dt>After · {proposal.mode === 'example' ? 'offline example' : 'provider proposal'}</dt>
            <dd id="rewrite-after">{proposal.replacement}</dd></div>
        {/if}
      </dl>
      <form onsubmit={(event) => { event.preventDefault(); generateRewrite(); }}>
        <label for="rewrite-instruction">Rewrite instruction</label>
        <textarea id="rewrite-instruction" bind:this={instructionField} bind:value={instruction}
          readonly={generating} rows="2" placeholder="For example: Make this more concise."></textarea>
        <div class="actions">
          <button class="primary" id="rewrite-generate" type="submit"
            disabled={!instruction.trim() || !rewriteMode || busy} aria-disabled={generating}>Generate</button>
          {#if proposal}
            <button id="rewrite-accept" type="button" disabled={busy} onclick={acceptRewrite}>Accept</button>
          {/if}
          <button id="rewrite-reject" type="button" onclick={rejectRewrite}>{proposal ? 'Reject' : 'Cancel rewrite'}</button>
        </div>
      </form>
    </section>
  {/if}
  <p class="rewrite-status" role="status">{rewriteStatus}</p>
{/snippet}

<style>
  .sheet h1 { padding: clamp(1.6rem, 7vw, 4rem) clamp(1.3rem, 9vw, 5.75rem) 0; font-family:Georgia,serif; color:#244649 }
  #page { padding-top:1.6rem }
</style>
