<script>
  let { row, catalog, panel, range, reason = '', onformat } = $props();

  const symbols = ['©', '®', '™', '°', '±', '×', '—', '§', '✓', '•'];
  const ruleLabels = {
    keepWithNext: 'Keep with next paragraph',
    keepTogether: 'Keep lines together',
    widowControl: 'Widow and orphan control',
    pageBreakBefore: 'Start paragraph on a new page',
  };
  const numberLabels = {
    decimal: '1, 2, 3', upperRoman: 'I, II, III', lowerRoman: 'i, ii, iii',
    upperLetter: 'A, B, C', lowerLetter: 'a, b, c',
  };
  let busy = $state(false), error = $state('');
  let linkKind = $state('link'), target = $state(''), linkLabel = $state('');
  let bookmarkName = $state(''), symbol = $state(symbols[0]);
  let noteKind = $state('footnote'), noteText = $state('');
  let paper = $state(''), orientation = $state(''), margins = $state('');
  let columns = $state(1), numberFormat = $state(''), numberStart = $state();
  let storyText = $state('');
  let tools = $derived(row?.insertTools);
  let section = $derived(tools?.section);
  let bookmarks = $derived(catalog?.insertTools?.bookmarks ?? []);
  let unavailable = $derived(!!reason || busy || !tools);
  let atCaret = $derived(!!range && range.start === range.end);
  let hasSelection = $derived(!!range && range.start < range.end);
  let atParagraphEnd = $derived(atCaret && range.end === Array.from(row.text).length);

  $effect(() => {
    error = '';
    columns = section?.columns ?? 1;
    paper = orientation = margins = numberFormat = '';
    numberStart = undefined;
  });

  function inches(twips) {
    return twips == null ? 'not stored' : `${(twips / 1440).toLocaleString(undefined, {maximumFractionDigits: 2})}″`;
  }

  async function edit(command, fields = {}) {
    if (unavailable) return false;
    busy = true;
    error = '';
    try {
      return (await onformat('insertTools', {command, ...fields})) !== false;
    } catch (failure) {
      error = failure?.message || 'The edit could not be applied.';
      return false;
    } finally {
      busy = false;
    }
  }

  async function insertLink(event) {
    event.preventDefault();
    if (await edit(linkKind, {target, ...(linkLabel.trim() ? {label: linkLabel} : {})})) {
      target = linkLabel = '';
    }
  }

  async function addBookmark(event) {
    event.preventDefault();
    if (await edit('bookmark', {name: bookmarkName})) bookmarkName = '';
  }

  async function addNote(event) {
    event.preventDefault();
    if (await edit(noteKind, {text: noteText})) noteText = '';
  }

  function pageSetup(event) {
    event.preventDefault();
    edit('pageSetup', {
      ...(paper ? {size: paper} : {}),
      ...(orientation ? {orientation} : {}),
      ...(margins ? {margins} : {}),
    });
  }

  async function applyRule(event, rule, value) {
    const input = event.currentTarget;
    const requested = input.value;
    // Keep confirmed state visible if the request is rejected.
    input.value = `${value}`;
    await edit('keepRules', {[rule]: requested === 'null' ? null : requested === 'true'});
  }

  async function addStory(kind) {
    if (await edit(kind, {text: storyText})) storyText = '';
  }
</script>

{#if catalog?.insertTools}
  <div class="insert-tools">
    <details>
      <summary>{panel === 'insert' ? 'Links, symbols, breaks & notes' : 'Paragraph pagination & section settings'}</summary>
      {#if reason}<p class="writer-hint">{reason}</p>{/if}
      {#if panel === 'insert'}
      <fieldset disabled={unavailable}>
        <legend>Links, symbols, breaks and notes</legend>
        {#if tools?.inline}
          <form onsubmit={insertLink}>
            <label>Link type
              <select bind:value={linkKind} onchange={() => { target = ''; }}>
                <option value="link">Web URL</option>
                {#if bookmarks.length || linkKind === 'bookmarkLink'}
                  <option value="bookmarkLink">Bookmark</option>
                {/if}
              </select>
            </label>
            {#if linkKind === 'link'}
              <label>HTTP or HTTPS URL <input type="url" bind:value={target} maxlength="2048" required /></label>
            {:else}
              <label>Target bookmark
                <select bind:value={target} required>
                  <option value="">Choose a bookmark</option>
                  {#each bookmarks as name (name)}<option value={name}>{name}</option>{/each}
                </select>
              </label>
            {/if}
            <label>Link text <input bind:value={linkLabel} maxlength="256" /></label>
            <button type="submit" disabled={!target || (atCaret ? !linkLabel.trim() : !hasSelection || !!linkLabel.trim())}>Insert link</button>
            <small>Select one complete unformatted run and leave link text empty, or place the caret after a run and enter link text.</small>
          </form>
          <form onsubmit={addBookmark}>
            <label>Bookmark name <input bind:value={bookmarkName} pattern="[A-Za-z_][A-Za-z0-9_]*" maxlength="40" required /></label>
            <button type="submit" disabled={!bookmarkName || !hasSelection}>Add bookmark</button>
            <small>Select one or more complete text runs.</small>
          </form>
        {/if}
        {#if tools?.symbol}
          <form onsubmit={(event) => { event.preventDefault(); edit('symbol', {text: symbol}); }}>
            <label>Symbol
              <select bind:value={symbol}>
                {#each symbols as glyph (glyph)}<option value={glyph}>{glyph}</option>{/each}
              </select>
            </label>
            <button type="submit" disabled={!atCaret}>Insert symbol at caret</button>
            {#if !atCaret}<small>Place the caret with no selected text to insert a symbol.</small>{/if}
          </form>
        {/if}
        {#if tools?.inline}
          <div class="control-row">
            <button type="button" disabled={!atCaret} onmousedown={(e) => e.preventDefault()} onclick={() => edit('lineBreak')}>Insert line break</button>
            <button type="button" disabled={!atCaret} onmousedown={(e) => e.preventDefault()} onclick={() => edit('pageBreak')}>Insert page break</button>
            <button type="button" disabled={!atCaret} onmousedown={(e) => e.preventDefault()} onclick={() => edit('columnBreak')}>Insert column break</button>
            <small>Place the caret immediately after a complete text run for breaks or notes.</small>
          </div>
          <form onsubmit={addNote}>
            <label>Note type
              <select bind:value={noteKind}><option value="footnote">Footnote</option><option value="endnote">Endnote</option></select>
            </label>
            <label>Note text <input bind:value={noteText} maxlength="512" required /></label>
            <button type="submit" disabled={!noteText.trim() || !atCaret}>Insert note</button>
          </form>
        {:else if tools && !tools.symbol}
          <small>This paragraph is not an eligible plain-text site for insertion.</small>
        {/if}
      </fieldset>
      {:else}
      <fieldset disabled={unavailable}>
        <legend>Paragraph and section layout</legend>
        {#if tools}
          <div class="control-row">
            {#each Object.entries(ruleLabels) as [rule, label] (rule)}
              {@const stored = tools.rules[rule]}
              <label>{label}
                <select value={`${stored}`} onchange={(event) => applyRule(event, rule, stored)}>
                  <option value="null">Inherit</option><option value="true">On</option><option value="false">Off</option>
                </select>
              </label>
            {/each}
          </div>
        {/if}
        {#if section}
          <p>Section {section.number} · Stored dimensions: {inches(section.width)} × {inches(section.height)}
            · {section.orientation ?? 'orientation not stored'}<br />
            Stored margins (left, right, top, bottom): {section.margins.map(inches).join(', ')}
          </p>
          {#if section.canPageSetup}
            <form onsubmit={pageSetup}>
              <label>Paper size
                <select bind:value={paper}>
                  <option value="">Leave unchanged</option><option value="letter">Letter</option>
                  <option value="a4">A4</option><option value="legal">Legal</option>
                </select>
              </label>
              <label>Orientation
                <select bind:value={orientation}>
                  <option value="">Leave unchanged</option><option value="portrait">Portrait</option>
                  <option value="landscape">Landscape</option>
                </select>
              </label>
              <label>Margins
                <select bind:value={margins}>
                  <option value="">Leave unchanged</option><option value="normal">Normal (1″)</option>
                  <option value="narrow">Narrow (½″)</option>
                </select>
              </label>
              <button type="submit" disabled={!paper && !orientation && !margins}>Apply page setup</button>
            </form>
          {:else}
            <small>Page setup requires supported stored page dimensions and margins.</small>
          {/if}
          <form onsubmit={(event) => { event.preventDefault(); edit('columns', {count: columns}); }}>
            <label>Equal columns
              <select bind:value={columns}>
                {#if section.columns > 3}<option value={section.columns} disabled>{section.columns} (stored)</option>{/if}
                <option value={1}>One</option>
                <option value={2} disabled={!section.canUseMultipleColumns}>Two</option>
                <option value={3} disabled={!section.canUseThreeColumns}>Three</option>
              </select>
            </label>
            <button type="submit" disabled={columns === section.columns || columns > 3}>Apply columns</button>
          </form>
          {#if section.canSplit}
            <div class="control-row">
              <button type="button" disabled={!atParagraphEnd}
                onmousedown={(e) => e.preventDefault()} onclick={() => edit('sectionBreak')}>Insert next-page section break</button>
              <small>Place the caret at the end of the paragraph.</small>
            </div>
          {/if}
          <form onsubmit={(event) => {
            event.preventDefault();
            edit('pageNumbering', {
              ...(numberFormat ? {format: numberFormat} : {}),
              ...(numberStart == null ? {} : {start: numberStart}),
            });
          }}>
            <label>Page number format
              <select bind:value={numberFormat}>
                <option value="">Leave unchanged</option>
                {#each Object.entries(numberLabels) as [format, label] (format)}
                  <option value={format}>{label}</option>
                {/each}
              </select>
            </label>
            <label>Restart page numbering at
              <input type="number" min="1" max="9999" placeholder={section.pageStart ?? 'Not stored'} bind:value={numberStart} />
            </label>
            <button type="submit" disabled={!numberFormat && numberStart == null}>Apply page numbering</button>
            {#if section.pageStart != null}
              <button type="button" onclick={() => edit('pageNumbering', {start: null})}>Clear page restart</button>
            {/if}
            <small>Stored format: {numberLabels[section.pageFormat] ?? section.pageFormat ?? 'not stored'}. Does not insert a page number field.</small>
          </form>
        {:else if tools}
          <small>No supported section settings for this paragraph.</small>
        {/if}
      </fieldset>
      {/if}
    </details>
    {#if panel === 'insert'}
      <details>
        <summary>Header &amp; footer</summary>
        {#if reason}<p class="writer-hint">{reason}</p>{/if}
        {#if section?.canCreateHeader || section?.canCreateFooter}
          <fieldset disabled={unavailable}>
            <legend>Default header and footer</legend>
            <div class="control-row">
              <label>Header or footer text <input bind:value={storyText} maxlength="512" /></label>
              {#if section.canCreateHeader}
                <button type="button" disabled={!storyText.trim()} onclick={() => addStory('header')}>Create default header</button>
              {/if}
              {#if section.canCreateFooter}
                <button type="button" disabled={!storyText.trim()} onclick={() => addStory('footer')}>Create default footer</button>
              {/if}
              <small>Creates an unused default story in the final section. Existing stories are not replaced.</small>
            </div>
          </fieldset>
        {:else if !reason}
          <p class="writer-hint">No unused default header or footer can be created at this target.</p>
        {/if}
      </details>
    {/if}
    {#if error}<p role="alert">{error}</p>{/if}
  </div>
{/if}

<style>
  .insert-tools {
    display: grid;
    gap: .5rem;
  }
  summary {
    cursor: pointer;
  }
  fieldset, form, .control-row {
    display: flex;
    flex-wrap: wrap;
    gap: .5rem;
    align-items: center;
  }
  fieldset {
    margin-block: .5rem;
    min-inline-size: 0;
  }
  form, .control-row, small {
    flex-basis: 100%;
  }
  input[type="number"] {
    width: 7rem;
  }
</style>
