<script>
  let { row, catalog, reason = '', onformat } = $props();

  let review = $derived(catalog?.reviewTools);
  let revisions = $derived(row?.reviewTools?.revisions ?? []);
  let busy = $state(false);
  let error = $state('');
  let unavailable = $derived(!!reason || busy || !row);
  let bulkAvailable = $derived(review?.reviewableCount > 0 &&
    review.reviewableCount <= review.bulkLimit);

  $effect(() => {
    // Clear errors when a new revision or active body row is installed.
    if (review || row) error = '';
  });

  async function apply(command, target) {
    if (unavailable) return;
    busy = true;
    error = '';
    try {
      await onformat('reviewTools', target == null ? { command } : { command, target });
    } catch (failure) {
      error = failure?.message || 'Revision review failed.';
    } finally {
      busy = false;
    }
  }
</script>

<div>
  {#if review}
    <h3>Comments</h3>
    {#if review.commentCount == null}
      <p>Comments could not be inspected.</p>
    {:else if !review.commentCount}
      <p>No comment definitions found.</p>
    {:else}
      <ul>
        {#each review.comments as comment}
          <li>
            <strong>{comment.author || 'Unknown author'}</strong>
            {#if comment.id != null} · #{comment.id}{/if}
            {#if comment.date} · {comment.date}{/if}
            <p class="excerpt">{comment.text || 'No plain-text excerpt.'}</p>
            {#each comment.bodyMarkers as marker}
              <small>
                Range {marker.kind === 'commentRangeStart' ? 'start' : 'end'}:
                body block {marker.block}
              </small>
            {/each}
          </li>
        {/each}
      </ul>
      {#if review.commentCount > review.comments.length}
        <p>Showing {review.comments.length} of {review.commentCount} definitions.</p>
      {/if}
    {/if}
    <p>Comments are read-only. Only direct body range markers are shown;
      adding comments, replying, and resolving are not supported here.</p>

    <h3>Tracked changes</h3>
    <p>Review covers supported text, bold, and paragraph-mark changes directly in body paragraphs.
      Moves, nested changes, tables and other stories are outside this scope.
      Protected markup can block a review.</p>
    {#if reason}<p class="writer-hint">{reason}</p>{/if}
    {#if revisions.length}
      <ul>
        {#each revisions as revision (revision.target)}
          <li>
            <strong>{revision.kind}</strong> · {revision.author || 'Unknown author'}
            {#if revision.date} · {revision.date}{/if}
            <p class="excerpt">{revision.text || 'No plain-text excerpt.'}</p>
            {#if revision.reviewable}
              <button type="button" disabled={unavailable} onmousedown={(event) => event.preventDefault()}
                onclick={() => apply('accept', revision.target)}>Accept change</button>
              <button type="button" disabled={unavailable} onmousedown={(event) => event.preventDefault()}
                onclick={() => apply('reject', revision.target)}>Reject change</button>
            {:else}
              <small>Inspection only</small>
            {/if}
          </li>
        {/each}
      </ul>
    {:else}
      <p>{row ? 'No direct revisions on the active row.' : 'Activate a body paragraph to inspect its changes.'}</p>
    {/if}
    {#if review.reviewableCount > review.bulkLimit}
      <p>Bulk review is limited to {review.bulkLimit} changes. Review individual changes first.</p>
    {:else}
      <div class="bulk-actions">
        <button type="button" disabled={unavailable || !bulkAvailable} onmousedown={(event) => event.preventDefault()}
          onclick={() => apply('acceptAll')}>Accept all supported body changes ({review.reviewableCount})</button>
        <button type="button" disabled={unavailable || !bulkAvailable} onmousedown={(event) => event.preventDefault()}
          onclick={() => apply('rejectAll')}>Reject all supported body changes ({review.reviewableCount})</button>
      </div>
    {/if}
    {#if review.unsupportedCount > 0}
      <p>Out-of-scope direct body revisions: {review.unsupportedCount}.</p>
    {/if}
    {#if error}<p role="alert">{error}</p>{/if}
  {/if}

  <h3>Browser spelling</h3>
  <p>Check a temporary text copy using your browser’s spelling support, if enabled.
    This does not edit the DOCX or run a grammar check.</p>
  {#key row?.id}
    <label>
      Text for browser spellcheck
      <textarea rows="2" spellcheck="true" value={row?.text ?? ''}></textarea>
    </label>
  {/key}
</div>

<style>
  .bulk-actions { display: flex; flex-wrap: wrap; gap: .5rem; }
  .excerpt { white-space: pre-wrap; overflow-wrap: anywhere; }
  small { display: block; }
  textarea { display: block; width: 100%; }
</style>
