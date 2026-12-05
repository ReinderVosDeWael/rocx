<script module>
  export async function libraryPost(action, payload, signal) {
    const response = await fetch(`/api/library/${action}`, {
      method: 'POST', cache: 'no-store', signal,
      headers: {'Content-Type': 'application/json'}, body: JSON.stringify(payload),
    });
    if (response.ok) return response.json();
    const result = await response.json().catch(() => null);
    const error = new Error(typeof result?.error === 'string' && result.error.trim()
      ? result.error.trim().slice(0, 400) : `Request failed (${response.status}).`);
    error.status = response.status;
    throw error;
  }

  export function isSavedDocument(value) {
    return typeof value?.document === 'string' && !!value.document &&
      typeof value.revision === 'string' && !!value.revision &&
      typeof value.name === 'string' && !!value.name.trim() &&
      typeof value.sha256 === 'string' && /^[a-f0-9]{64}$/u.test(value.sha256);
  }
</script>

<script>
  import { onDestroy } from 'svelte';

  let { disabled, onopen } = $props();
  let expanded = $state(false), loading = $state(false), opening = $state(false);
  let documents = $state.raw([]), message = $state('');
  let listRequest, listButton;

  onDestroy(() => listRequest?.abort());

  export async function refresh() {
    if (!expanded || opening) return;
    listRequest?.abort();
    const request = new AbortController();
    listRequest = request;
    loading = true;
    message = 'Loading saved documents…';
    try {
      const result = await libraryPost('list', {}, request.signal);
      if (request.signal.aborted) return;
      if (!Array.isArray(result?.documents) || !result.documents.every(isSavedDocument) ||
          new Set(result.documents.map(item => item.document)).size !== result.documents.length) {
        throw new Error('The library returned an invalid document list.');
      }
      documents = result.documents;
      message = documents.length ? '' : 'No saved documents yet.';
    } catch (error) {
      if (!request.signal.aborted) message = `Could not load saved documents. ${error.message}`;
    } finally {
      if (listRequest === request) {
        listRequest = null;
        loading = false;
      }
    }
  }

  async function open(document) {
    if (disabled || loading || opening) return;
    opening = true;
    message = 'Opening saved document…';
    try {
      if (await onopen(document)) expanded = false;
      message = '';
    } catch (error) {
      message = `Could not open the saved document. ${error.message}`;
    } finally {
      opening = false;
    }
  }
</script>

<section class="workspace library" aria-label="Local document library">
  <button id="library-list" type="button" bind:this={listButton} aria-expanded={expanded} aria-controls="library-recent"
    disabled={disabled || opening || loading} onclick={() => { expanded = true; refresh(); }}>
    Recent saved documents
  </button>
  <div id="library-recent" class="rewrite-panel" hidden={!expanded}>
    <div class="actions">
      <button type="button" disabled={opening || loading}
        onclick={() => { expanded = false; listButton.focus(); }}>Close recent documents</button>
    </div>
    <p>Open a saved DOCX in the formatting workspace. The separate text copy stays unchanged.</p>
    <p role="status">{message}</p>
    {#if documents.length}
      <ul>
        {#each documents as item (item.document)}
          <li>
            <button type="button" data-library-document={item.document}
              disabled={disabled || loading || opening} onclick={() => open(item.document)}>{item.name}</button>
          </li>
        {/each}
      </ul>
    {/if}
  </div>
</section>

<style>
  .library { flex: none; padding-block: .65rem 0; }
  #library-recent { margin-block-start: .5rem; }
</style>
