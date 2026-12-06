<script>
  import { onMount, tick } from 'svelte';
  import PreserveReview, { validateSnapshot } from './PreserveReview.svelte';
  import SavedDocuments, { isSavedDocument, libraryPost } from './SavedDocuments.svelte';
  import WorkspaceTools from './WorkspaceTools.svelte';
  import TextEditingTools from './TextEditingTools.svelte';
  import Proofread from './Proofread.svelte';
  import WriterTabs from './WriterTabs.svelte';
  import WriterGroup from './WriterGroup.svelte';
  import WriterFileMenu from './WriterFileMenu.svelte';
  import { readTextCopy } from './text-copy.mjs';
  let page = $state(), picker;
  let instructionField = $state();
  let rewriteGroup;
  let openedOriginal = $state.raw(null);
  let nativeWorkspace = $state.raw(null);
  let preserveReview = $state(), library, fileMenu;
  let nativeWriter = $state.raw(null);
  let preserving = $state(false), preserveStart = $state();
  let textTab = $state('home');
  let viewQuery = $state(''), viewZoom = $state(100), viewFit = $state(false), viewMarks = $state(false);
  let title = $state(''), text = $state(''), ready = $state(false);
  let opening = $state(0);
  let busy = $state(false), dirty = $state(false), notice = $state('');
  let exported = $state(false), baselineTitle = '', baselineText = '';
  let canUndoText = $state(false), canRedoText = $state(false);
  let textComposing = $state(false);
  const documentName = $derived((preserving
    ? nativeWriter?.name ?? nativeWorkspace?.saved?.name ?? nativeWorkspace?.file?.name
    : title) || 'Untitled document');
  const textSaveState = $derived(!ready ? (busy ? 'Opening document…' : 'No document open') :
    dirty ? 'Text copy changed · not saved to library' :
    exported ? 'Text copy downloaded · not saved to library' : 'Text copy · not saved to library');
  const fileBlocked = $derived(busy || !!nativeWriter?.blocked);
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
    if (preserving) return;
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
    if (target !== candidate || !inEditor(candidate.range) || readTextCopy(page) !== candidate.body ||
        candidate.range.toString() !== candidate.text) return false;
    const range = liveRange();
    if (inEditor(range) && !range.collapsed) return sameRange(range, candidate.range);
    return document.activeElement !== page;
  }

  async function startRewrite() {
    const live = liveRange();
    const range = live && !live.collapsed ? live : editorSelection;
    clearRewrite();
    notice = '';
    if (!inEditor(range) || range.collapsed || !range.toString().trim() ||
        paragraphBreak.test(range.toString()) ||
        paragraphOf(range.startContainer) !== paragraphOf(range.endContainer) ||
        range.cloneContents().querySelector('br, div, p')) {
      rewriteStatus = 'Select text within one paragraph, then choose Rewrite selection.';
      return;
    }
    const candidate = {range: range.cloneRange(), text: range.toString(), body: readTextCopy(page)};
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
    page.focus({preventScroll: true});
    const selection = document.getSelection();
    selection.removeAllRanges();
    selection.addRange(candidate.range);
    // The same native edit history handles typing, this replacement, and undo.
    if (replacement === candidate.text) {
      rewriteStatus = 'No changes to apply.';
    } else if (document.execCommand('insertText', false, replacement)) {
      text = readTextCopy(page);
      changed();
      rewriteStatus = 'Rewrite accepted. Undo restores the original passage.';
    } else {
      rewriteStatus = 'This browser could not apply the rewrite.';
      return;
    }
    notice = rewriteStatus;
    rewriteGroup?.dismiss();
  }

  function rejectRewrite() {
    clearRewrite(proposal ? 'Rewrite rejected. Document unchanged.' : 'Rewrite canceled.');
    notice = rewriteStatus;
    rewriteGroup?.dismiss();
    page.focus({preventScroll: true});
  }

  function changed() {
    dirty = title !== baselineTitle || text !== baselineText;
  }
  function draftChanged() {
    editorSelection = null;
    if (target) clearRewrite('Document changed. Start another rewrite to continue.');
  }
  function updateHistory() {
    canUndoText = document.queryCommandEnabled('undo');
    canRedoText = document.queryCommandEnabled('redo');
  }
  function input() {
    notice = '';
    draftChanged();
    text = readTextCopy(page);
    changed();
    updateHistory();
  }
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
    baselineTitle = title;
    baselineText = text;
    dirty = false;
    exported = false;
    textComposing = false;
    canUndoText = canRedoText = false;
    notice = '';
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
    catch (e) { notice = e.message; }
    finally { busy = false; }
  });
  async function openFile() {
    const file = picker.files[0]; picker.value = '';
    if (!file || fileBlocked) return;
    notice = '';
    busy = true;
    try {
      const model = await (await checked(await fetch('/api/open', {method:'POST', body:file,
        headers:{'Content-Type':'application/vnd.openxmlformats-officedocument.wordprocessingml.document'}}))).json();
      if (dirty && !confirm('Replace the current unsaved edits?')) return;
      if (preserveReview && !preserveReview.confirmReplace()) return;
      preserving = false;
      nativeWorkspace = null;
      nativeWriter = null;
      await display({...model, title: model.title || file.name.replace(/\.docx$/i, '')});
      openedOriginal = file;
      page.focus({preventScroll: true});
    } catch (e) { notice = e.message; }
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
    if (fileBlocked) return false;
    notice = '';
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
      nativeWriter = null;
      nativeWorkspace = {model, saved};
      preserving = true;
      return true;
    } finally {
      busy = false;
    }
  }
  async function newDocument() {
    if (fileBlocked || (dirty && !confirm('Start a new document and discard the current text-copy edits?'))) return;
    try {
      if (preserveReview && !preserveReview.confirmReplace()) return;
      busy = true;
      preserving = false;
      nativeWorkspace = null;
      nativeWriter = null;
      openedOriginal = null;
      await display({title: 'Untitled document', paragraphs: ['']});
      await tick();
      page.focus({preventScroll: true});
    } catch (e) {
      notice = e.message;
    } finally {
      busy = false;
    }
  }
  async function startPreserveReview() {
    if (!ready || busy) return;
    editorSelection = null;
    clearRewrite();
    notice = '';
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
            body:JSON.stringify({title:name, paragraphs:readTextCopy(page).split('\n')})}));
          nativeWorkspace = {file: new File([await response.blob()], `${name}.docx`)};
        }
      }
      preserving = true;
    } catch (e) { notice = e.message; }
    finally { busy = false; }
  }
  async function closePreserveReview() {
    preserving = false;
    await tick();
    preserveStart?.focus();
  }
  async function download() {
    if (!ready || busy || preserving) return;
    const currentTitle = title, currentText = readTextCopy(page), name = title.trim() || 'Untitled';
    busy = true;
    notice = '';
    try {
      const res = await checked(await fetch('/api/export', {method:'POST',
        headers:{'Content-Type':'application/json'},
        body:JSON.stringify({title:name, paragraphs:currentText.split('\n')})}));
      downloadBlob(await res.blob(), name.replace(/[\\/:*?"<>|]/g,'_') + '.docx');
      baselineTitle = currentTitle; baselineText = currentText;
      exported = true;
      changed();
    } catch (e) { notice = e.message; }
    finally { busy = false; }
  }
  function openPicker() {
    if (!fileBlocked) picker.click();
  }
  function showLibrary(document) {
    library?.show(document, focusFile);
  }
  function focusFile() {
    fileMenu?.focusTrigger();
  }
  function history(command) {
    if (!ready || busy || preserving || textComposing) return;
    page.focus({preventScroll: true});
    document.execCommand(command);
    updateHistory();
  }
  function shortcuts(event) {
    if (event.defaultPrevented || event.isComposing || event.altKey || !(event.ctrlKey || event.metaKey) ||
        event.target.closest?.('dialog[open]')) return;
    const key = event.key.toLowerCase();
    if (key === 'o' && !event.shiftKey) {
      event.preventDefault();
      if (!event.repeat) openPicker();
    } else if (!preserving && (event.target === page || event.target.closest?.('#text-undo, #text-redo')) &&
        (key === 'z' || (key === 'y' && event.ctrlKey && !event.shiftKey))) {
      // Native history owns the usual Ctrl/Cmd+Z, Shift+Z and Ctrl+Y behavior.
      // Map all supported redo spellings to that same editor history.
      event.preventDefault();
      history(key === 'y' || event.shiftKey ? 'redo' : 'undo');
    }
  }
  const fileActions = $derived([
    {id: 'text-new', label: 'New document', disabled: fileBlocked, run: newDocument},
    {id: 'file-open-docx', label: 'Open DOCX…', disabled: fileBlocked, run: openPicker,
      shortcut: 'Control+O Meta+O'},
    {id: 'library-list', label: 'Open from library…', disabled: fileBlocked,
      controls: 'library-recent', run: () => showLibrary()},
    ...(preserving ? [
      {id: 'file-save', label: nativeWriter?.saveLabel ?? 'Save revision', disabled: busy || !nativeWriter?.canSave,
        reason: nativeWriter?.saveReason, run: () => nativeWriter?.save(), shortcut: 'Control+S Meta+S'},
      {id: 'file-save-options', label: 'Save options…', disabled: busy || !nativeWriter?.canOpenFileOptions,
        controls: 'native-file-dialog', popup: 'dialog', run: () => nativeWriter?.openSaveOptions(focusFile)},
      {id: 'core-download', label: 'Download DOCX', disabled: busy || !nativeWriter?.canDownload,
        reason: nativeWriter?.downloadReason, run: () => nativeWriter?.download()},
      {id: 'file-version-history', label: 'Version history…', disabled: fileBlocked || !nativeWriter?.savedDocument,
        controls: 'library-recent', reason: !nativeWriter?.savedDocument ? 'Save a revision to the library first.' : undefined,
        run: () => showLibrary(nativeWriter.savedDocument)},
      {id: 'file-session-history', label: 'Working revision history…', disabled: busy || !nativeWriter?.canOpenFileOptions,
        controls: 'native-file-dialog', popup: 'dialog', run: () => nativeWriter?.openSessionHistory(focusFile)},
    ] : [
      {id: 'download', label: 'Download DOCX text copy', disabled: busy || !ready,
        reason: 'Exports text only. Original DOCX formatting and objects are not included.', run: download},
    ]),
    ...(preserving || openedOriginal ? [{id: 'download-original', label: 'Download original DOCX',
      disabled: busy || (preserving && !nativeWriter?.canDownloadOriginal), run: downloadOriginal}] : []),
  ]);
</script>

<svelte:head><title>{documentName} — rocx Writer</title></svelte:head>
<svelte:document onselectionchange={selectionChanged} onkeydown={shortcuts} />

{#snippet viewTools()}
  <WorkspaceTools {preserving} {title}
    bind:query={viewQuery} bind:zoom={viewZoom} bind:fit={viewFit} bind:showMarks={viewMarks} />
{/snippet}

<header class="app-bar"><div class="app-bar-inner">
  <div class="brand"><span class="brand-icon" aria-hidden="true">▤</span> rocx <span class="brand-secondary">Writer</span></div>
  <div class="document-name">
    {#if preserving}
      <span class="file-kind">Preserving DOCX</span>
      <strong class="file-name">{documentName}</strong>
      <span id="library-status" role="status">{nativeWriter?.saveState ?? 'Opening DOCX…'}</span>
    {:else}
      <label for="title">Document name · text copy</label>
      {#key opening}
        <input id="title" value={title} oninput={(e) => { draftChanged(); title = e.currentTarget.value; changed(); }} disabled={!ready} />
      {/key}
      <span id="status" role="status" data-state={busy ? 'busy' : dirty ? 'dirty' : 'ready'}>{textSaveState}</span>
    {/if}
    {#if notice}<p class="writer-hint" role="status">{notice}</p>{/if}
  </div>
  <div class="actions file-actions" role="group" aria-label="Writer quick actions">
    <WriterFileMenu bind:this={fileMenu} actions={fileActions} />
    <button id="writer-open" type="button" disabled={fileBlocked} onclick={openPicker}
      aria-label="Open DOCX" aria-keyshortcuts="Control+O Meta+O">Open</button>
    <input hidden type="file" accept=".docx" bind:this={picker} onchange={openFile} />
    {#if preserving}
      <button id="library-save" type="button" class="primary" disabled={busy || !nativeWriter?.canSave}
        title={nativeWriter?.saveReason || undefined} aria-describedby="library-status"
        aria-keyshortcuts="Control+S Meta+S" onmousedown={(event) => event.preventDefault()}
        onclick={() => nativeWriter?.save()}>{nativeWriter?.saveLabel ?? 'Save revision'}</button>
      <button id="fmt-undo" type="button" aria-label="Undo last document edit" disabled={busy || !nativeWriter?.canUndo}
        title={nativeWriter?.undoReason || undefined}
        aria-keyshortcuts="Control+Z Meta+Z" onmousedown={(event) => event.preventDefault()}
        onclick={() => nativeWriter?.undo()}>Undo</button>
    {:else}
      <button id="text-undo" type="button" disabled={!ready || busy || textComposing || !canUndoText}
        aria-keyshortcuts="Control+Z Meta+Z"
        onmousedown={(event) => event.preventDefault()} onclick={() => history('undo')}>Undo</button>
      <button id="text-redo" type="button" disabled={!ready || busy || textComposing || !canRedoText}
        aria-keyshortcuts="Control+Y Control+Shift+Z Meta+Shift+Z"
        onmousedown={(event) => event.preventDefault()} onclick={() => history('redo')}>Redo</button>
    {/if}
  </div>
  <SavedDocuments bind:this={library} disabled={busy} onopen={openSavedDocument} />
</div></header>
{#if nativeWorkspace}
  <div hidden={!preserving}>
    {#key nativeWorkspace}
      <PreserveReview {...nativeWorkspace} bind:this={preserveReview} onclose={closePreserveReview}
        onsaved={() => library?.refresh()} onwriterchange={(state) => { nativeWriter = state; }}
        {downloadBlob} view={preserving ? viewTools : undefined} />
    {/key}
  </div>
{/if}
<div class="text-workspace" hidden={preserving}>
  <div class="writer-quick">
    <div class="actions" role="group" aria-label="Text copy actions">
      <button id="core-open" bind:this={preserveStart} disabled={!ready || busy}
        onclick={startPreserveReview}>{nativeWorkspace ? 'Resume DOCX formatting' : 'Format & review DOCX'}</button>
    </div>
  </div>
  {#snippet home()}
    <WriterGroup label="Editing" flyout>
      <p class="writer-hint">Text copy · DOCX formatting and objects are not included.</p>
      <TextEditingTools {page} {ready} {busy} {title} />
    </WriterGroup>
  {/snippet}
  {#snippet review()}
    <WriterGroup label="Rewrite" flyout bind:this={rewriteGroup}>
      <div class="actions"><button id="rewrite-start" disabled={!ready || busy} onmousedown={(e) => e.preventDefault()}
        onclick={startRewrite}>Rewrite selection</button></div>
      {@render rewritePanel()}
    </WriterGroup>
    <WriterGroup label="Proofreading" flyout>
      <Proofread {text} {page} />
    </WriterGroup>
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
          onfocus={updateHistory} oncompositionstart={() => { textComposing = true; draftChanged(); }}
          oncompositionend={() => { textComposing = false; updateHistory(); }} oninput={input}></div>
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
  .app-bar { position: relative; }
  .sheet h1 { padding: clamp(1.6rem, 7vw, 4rem) clamp(1.3rem, 9vw, 5.75rem) 0; font-family:Georgia,serif; color:#244649 }
  #page { padding-top:1.6rem }
</style>
