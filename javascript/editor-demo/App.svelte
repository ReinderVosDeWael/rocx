<script>
  import { onMount } from 'svelte';
  let page, picker;
  let title = $state(''), text = $state(''), ready = $state(false);
  let busy = $state(false), dirty = $state(false), status = $state('Opening sample…');
  let savedTitle = '', savedText = '';
  const words = $derived(text.trim() ? text.trim().split(/\s+/u).length : 0);

  function changed() {
    dirty = title !== savedTitle || text !== savedText;
    status = dirty ? 'Edited · download to save' : 'Ready to edit';
  }
  function input() { text = page.innerText; changed(); }
  function display(model) {
    title = model.title;
    text = model.paragraphs.join('\n');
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
    try { display(await (await checked(await fetch('/api/sample'))).json()); }
    catch (e) { status = e.message; }
    finally { busy = false; }
  });
  async function openFile() {
    const file = picker.files[0]; picker.value = '';
    if (!file) return;
    busy = true;
    try {
      const model = await (await checked(await fetch('/api/open', {method:'POST', body:file,
        headers:{'Content-Type':'application/vnd.openxmlformats-officedocument.wordprocessingml.document'}}))).json();
      if (dirty && !confirm('Replace the current unsaved edits?')) return;
      display({...model, title: model.title || file.name.replace(/\.docx$/i, '')});
      status = 'Opened as text · downloads are new DOCX copies';
    } catch (e) { status = e.message; }
    finally { busy = false; }
  }
  async function download() {
    const currentTitle = title, currentText = page.innerText, name = title.trim() || 'Untitled';
    busy = true;
    try {
      const res = await checked(await fetch('/api/export', {method:'POST',
        headers:{'Content-Type':'application/json'},
        body:JSON.stringify({title:name, paragraphs:currentText.split('\n')})}));
      const url = URL.createObjectURL(await res.blob());
      const a = document.createElement('a'); a.href = url;
      a.download = name.replace(/[\\/:*?"<>|]/g,'_') + '.docx'; a.click();
      setTimeout(() => URL.revokeObjectURL(url), 10000);
      savedTitle = currentTitle; savedText = currentText;
      changed();
      if (!dirty) status = 'Downloaded DOCX';
    } catch (e) { status = e.message; }
    finally { busy = false; }
  }
  function history(command) { page.focus(); document.execCommand(command); }
</script>

<header class="app-bar"><div class="app-bar-inner">
  <div class="brand"><span class="brand-icon">▤</span> rocx <span class="brand-secondary">Writer</span></div>
  <div class="document-name"><label for="title">Document name</label>
    <input id="title" value={title} oninput={(e) => { title = e.currentTarget.value; changed(); }} disabled={!ready} />
  </div>
  <div class="actions">
    <button disabled={busy} onclick={() => picker.click()}>Open DOCX</button>
    <input hidden type="file" accept=".docx" bind:this={picker} onchange={openFile} />
    <button class="primary" id="download" disabled={!ready || busy} onclick={download}>Download DOCX</button>
  </div>
</div></header>
<main class="workspace">
  <div class="workspace-header">
    <div><p class="eyebrow">Document workspace</p><p class="mode"><span></span> Body text only · formatting and objects are not exported</p></div>
    <div class="actions">
      <button disabled={!ready} onmousedown={(e) => e.preventDefault()} onclick={() => history('undo')}>↶ Undo</button>
      <button disabled={!ready} onmousedown={(e) => e.preventDefault()} onclick={() => history('redo')}>↷ Redo</button>
    </div>
  </div>
  <article class="sheet">
    <h1>{title || 'Untitled document'}</h1>
    <div id="page" role="textbox" tabindex="0" aria-label="Document text" aria-multiline="true"
      contenteditable={ready ? 'plaintext-only' : 'false'} bind:this={page} oninput={input}></div>
  </article>
</main>
<footer class="status-bar"><div class="status-inner">
  <span id="status" role="status" data-state={dirty ? 'dirty' : 'ready'}>{status}</span>
  <span id="word-count">{words} {words === 1 ? 'word' : 'words'}</span>
</div></footer>

<style>
  .sheet h1 { padding: clamp(1.6rem, 7vw, 4rem) clamp(1.3rem, 9vw, 5.75rem) 0; font-family:Georgia,serif; color:#244649 }
  #page { padding-top:1.6rem }
</style>
