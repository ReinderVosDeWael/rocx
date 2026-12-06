<script>
  import { onDestroy } from 'svelte';

  let { model, disabled, onrestore } = $props();
  let expanded = $state(false), reload = $state(0);
  let entries = $state.raw([]), message = $state(''), downloading = $state(false);
  let downloadRequest;
  const digestPattern = /^[a-f0-9]{64}$/u;

  onDestroy(() => downloadRequest?.abort());

  async function load(opening, revision, sourceSha256, signal) {
    try {
      const response = await fetch('/api/core/history', {
        method: 'POST', cache: 'no-store', signal,
        headers: {'Content-Type': 'application/json'}, body: JSON.stringify({opening, revision}),
      });
      if (response.status === 409) {
        throw new Error('This opening is no longer current or has expired. Reopen the original to start a new session.');
      }
      if (!response.ok) throw new Error('Could not load session history.');
      const result = await response.json();
      if (!Array.isArray(result.entries) || !result.entries.every(entry =>
        typeof entry?.revision === 'string' && typeof entry.sourceSha256 === 'string' &&
        digestPattern.test(entry.sourceSha256) && typeof entry.current === 'boolean' &&
        typeof entry.original === 'boolean') ||
        new Set(result.entries.map(entry => entry.revision)).size !== result.entries.length ||
        result.entries.filter(entry => entry.original).length !== 1 ||
        result.entries.filter(entry => entry.current).length !== 1 ||
        !result.entries.some(entry => entry.current && entry.revision === revision &&
          entry.sourceSha256 === sourceSha256)) {
        throw new Error('The server returned invalid session history.');
      }
      if (signal.aborted) return;
      entries = result.entries;
      message = '';
    } catch (error) {
      if (!signal.aborted) message = error instanceof Error ? error.message : 'Could not load session history.';
    }
  }

  $effect(() => {
    const {opening, revision, sourceSha256} = model ?? {};
    if (!expanded || !opening || !revision) return;
    // A manual refresh retries the same address.
    void reload;
    const request = new AbortController();
    entries = [];
    message = 'Loading session history…';
    load(opening, revision, sourceSha256, request.signal);
    return () => request.abort();
  });

  async function download(entry) {
    if (disabled || downloading) return;
    const {opening} = model;
    const {revision} = entry;
    const request = new AbortController();
    downloadRequest = request;
    downloading = true;
    message = 'Downloading DOCX…';
    try {
      const response = await fetch(`/api/core/download?${new URLSearchParams({opening, revision})}`, {
        cache: 'no-store', signal: request.signal,
      });
      if (response.status === 404) {
        throw new Error('That revision is no longer available. Refresh session history.');
      }
      if (!response.ok) throw new Error('Could not download the revision.');
      const blob = await response.blob();
      if (request.signal.aborted) return;
      const url = URL.createObjectURL(blob);
      const link = document.createElement('a');
      link.href = url;
      link.download = entry.original ? 'original.docx' : `revision-${revision.slice(0, 8)}.docx`;
      link.click();
      setTimeout(() => URL.revokeObjectURL(url), 10000);
      message = 'DOCX download started.';
    } catch (error) {
      if (!request.signal.aborted) message = error instanceof Error ? error.message : 'Could not download the revision.';
    } finally {
      downloadRequest = null;
      downloading = false;
    }
  }

  function label(entry) {
    if (entry.original) return entry.current ? 'Original upload (current)' : 'Original upload';
    return entry.current ? 'Current revision' : `Earlier revision ${entry.revision.slice(0, 8)}`;
  }
</script>

{#if model}
  <details class="rewrite-panel" ontoggle={(event) => { expanded = event.currentTarget.open; }}>
    <summary>Session history</summary>
    <p>This server temporarily keeps the original upload and a limited number of recent revisions.
      History expires and is lost on server restart. Download a DOCX to keep a copy.</p>
    <p role="status">{message}</p>
    {#if entries.length}
      <ul>
        {#each entries as entry (entry.revision)}
          <li>
            <strong>{label(entry)}</strong>
            <p class="core-digest">SHA-256: <code>{entry.sourceSha256}</code></p>
            <div class="actions" role="group" aria-label={label(entry)}>
              <button type="button" disabled={disabled || downloading} onclick={() => download(entry)}>
                Download DOCX
              </button>
              {#if !entry.current}
                 <button type="button" disabled={disabled || downloading}
                   onclick={() => onrestore(entry.revision, entry.sourceSha256)}>
                  Restore as current
                </button>
              {/if}
            </div>
          </li>
        {/each}
      </ul>
    {/if}
    <button type="button" disabled={disabled || downloading} onclick={() => reload++}>Refresh history</button>
  </details>
{/if}
