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
  import { onDestroy, tick } from 'svelte';

  let { disabled, onopen } = $props();
  let expanded = $state(false), loading = $state(false), opening = $state(false), restoring = $state(false);
  let documents = $state.raw([]), revisions = $state.raw([]), historyDocument = $state(null);
  let message = $state('');
  let libraryPanel, listRequest, restoreRequest, restoreAttempt, closeButton, returnFocus;
  let unavailable = $derived(disabled || loading || opening || restoring);

  onDestroy(() => {
    listRequest?.abort();
    restoreRequest?.abort();
  });

  export async function show(document, focusOpener) {
    if (disabled || opening || restoring) return;
    returnFocus = focusOpener;
    expanded = true;
    historyDocument = document ?? null;
    revisions = [];
    refresh();
    await tick();
    if (expanded) closeButton?.focus({preventScroll: true});
  }

  function close(restoreFocus = true) {
    expanded = false;
    historyDocument = null;
    revisions = [];
    listRequest?.abort();
    if (restoreFocus) returnFocus?.();
  }

  function keydown(event) {
    if (expanded && event.key === 'Escape' && libraryPanel.contains(event.target) && !opening && !restoring) {
      event.preventDefault();
      event.stopPropagation();
      close();
    }
  }

  export async function refresh(notice = '') {
    if (!expanded || opening || restoring) return;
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
      if (historyDocument) {
        const document = historyDocument;
        const history = await libraryPost('history', {document}, request.signal);
        if (request.signal.aborted) return;
        if (!Array.isArray(history?.revisions) || !history.revisions.length ||
            !history.revisions.every(item => isSavedDocument(item) && item.document === document) ||
            new Set(history.revisions.map(item => item.revision)).size !== history.revisions.length) {
          throw new Error('The library returned an invalid version history.');
        }
        revisions = history.revisions;
        // The history response may be newer than the preceding recent-documents response.
        documents = documents.map(item => item.document === document ? revisions[0] : item);
      }
      message = notice || (documents.length ? '' : 'No saved documents yet.');
    } catch (error) {
      if (!request.signal.aborted) {
        revisions = [];
        message = `${notice ? `${notice} ` : ''}Could not load saved documents. ${error.message}`;
      }
    } finally {
      if (listRequest === request) {
        listRequest = null;
        loading = false;
      }
    }
  }

  function showHistory(document) {
    if (unavailable) return;
    if (historyDocument !== document) revisions = [];
    historyDocument = document;
    refresh();
  }

  async function restore(item, version) {
    if (unavailable || item.document !== historyDocument || !revisions.includes(item)) return;
    const base = revisions[0].revision;
    if (item.revision === base ||
        !confirm(`Restore version ${version} as a new saved version? Your open editor will not change.`)) return;
    const attempt = restoreAttempt;
    const payload = attempt?.document === item.document && attempt.base === base && attempt.revision === item.revision
      ? attempt : {document: item.document, base, revision: item.revision, requestId: crypto.randomUUID()};
    restoreAttempt = payload;
    const request = new AbortController();
    restoreRequest = request;
    restoring = true;
    message = 'Restoring saved version…';
    let notice;
    try {
      const saved = await libraryPost('restore', payload, request.signal);
      if (request.signal.aborted) return;
      if (!isSavedDocument(saved) || saved.document !== item.document || saved.sha256 !== item.sha256 ||
          saved.name !== item.name || revisions.some(entry => entry.revision === saved.revision)) {
        throw new Error('The library did not acknowledge a new saved version.');
      }
      restoreAttempt = null;
      notice = `Version ${version} restored as a new saved version. Open the saved document to use it.`;
    } catch (error) {
      if (request.signal.aborted) return;
      if (error.status === 409) {
        restoreAttempt = null;
        notice = 'Restore conflict. Check the latest saved version before trying again.';
      } else {
        message = `Restore not confirmed. ${error.message}`;
      }
    } finally {
      restoreRequest = null;
      restoring = false;
    }
    if (notice) await refresh(notice);
  }

  async function open(document) {
    if (unavailable) return;
    opening = true;
    message = 'Opening saved document…';
    try {
      if (await onopen(document)) {
        close(false);
      }
      message = '';
    } catch (error) {
      message = `Could not open the saved document. ${error.message}`;
    } finally {
      opening = false;
    }
  }
</script>

<svelte:document onkeydown={keydown} />

<section class="library" aria-label="Document library" hidden={!expanded} bind:this={libraryPanel}>
  <div id="library-recent" class="rewrite-panel">
    <div class="actions">
      <button type="button" bind:this={closeButton} disabled={opening || restoring}
        onclick={() => close()}>Close recent documents</button>
    </div>
    <p>Open a saved DOCX in the formatting workspace. The separate text copy stays unchanged.</p>
    <p role="status">{message}</p>
    {#if documents.length}
      <ul>
        {#each documents as item (item.document)}
          <li>
            <button type="button" data-library-document={item.document}
              disabled={unavailable} onclick={() => open(item.document)}>{item.name}</button>
            <button type="button" data-library-history={item.document} aria-controls="library-history"
              aria-expanded={historyDocument === item.document} aria-label={`Version history for ${item.name}`}
              disabled={unavailable} onclick={() => showHistory(item.document)}>Version history</button>
          </li>
        {/each}
      </ul>
    {/if}
    <section id="library-history" aria-labelledby="library-history-title" hidden={!historyDocument}>
      <h3 id="library-history-title">Saved version history{revisions.length ? ` · ${revisions[0].name}` : ''}</h3>
      <p>Only library saves and restores appear here, not edits or undo steps in the open editor.</p>
      {#if revisions.length}
        <ol reversed>
          {#each revisions as item, index (item.revision)}
            {@const version = revisions.length - index}
            <li data-library-revision={item.revision}>
              Version {version} · {item.name}
              {#if index === 0}
                <strong>Current saved version</strong>
              {:else}
                <button type="button" data-library-restore={item.revision} aria-label={`Restore version ${version}`}
                  disabled={unavailable} onclick={() => restore(item, version)}>Restore</button>
              {/if}
            </li>
          {/each}
        </ol>
      {/if}
    </section>
  </div>
</section>

<style>
  .library {
    position: absolute;
    z-index: 5;
    inset-block-start: 100%;
    inset-inline-start: max(1rem, calc((100% - 86rem) / 2));
    width: min(34rem, calc(100% - 2rem));
    max-height: 65vh;
    overflow: auto;
    background: white;
    box-shadow: 0 .5rem 1.5rem #17213b22;
  }
</style>
