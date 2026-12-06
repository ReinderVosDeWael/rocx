<script>
  let { row, catalog, part, reason = '', onformat } = $props();

  const alignments = [['left', 'Left'], ['center', 'Center'], ['right', 'Right'], ['both', 'Justify']];
  const tabAlignments = [...alignments.slice(0, 3), ['decimal', 'Decimal']];
  const tabLeaders = [
    ['none', 'None'], ['dot', 'Dots'], ['hyphen', 'Hyphens'], ['underscore', 'Underline'],
    ['heavy', 'Heavy'], ['middleDot', 'Middle dots'],
  ];
  const maxPoints = 107374182.35;
  let stored = $derived(row?.listTools);
  let list = $derived(stored?.list);
  let busy = $state(false), error = $state('');
  let unavailable = $derived(!!reason || busy || !stored);
  let left = $state(), right = $state(), firstLine = $state();
  let tabPosition = $state(), tabAlignment = $state('left'), tabLeader = $state('none');
  let indents = $derived(changedIndents(stored?.indents, {leftPt: left, rightPt: right, firstLinePt: firstLine}));

  $effect(() => {
    left = stored?.indents?.leftPt ?? undefined;
    right = stored?.indents?.rightPt ?? undefined;
    firstLine = stored?.indents?.firstLinePt ?? undefined;
    tabPosition = undefined;
    tabAlignment = 'left';
    tabLeader = 'none';
    error = '';
  });

  function changedIndents(current, draft) {
    return Object.fromEntries(Object.entries(draft)
      .map(([key, value]) => [key, value ?? null])
      .filter(([key, value]) => value !== (current?.[key] ?? null)));
  }

  async function format(command, value = {}) {
    if (unavailable) return;
    busy = true;
    error = '';
    try {
      await onformat('listTools', {command, ...value});
    } catch (failure) {
      error = failure?.message || 'Paragraph formatting failed.';
    } finally {
      busy = false;
    }
  }

  function submitIndents(event) {
    event.preventDefault();
    if (Object.keys(indents).length) format('indents', {indents});
  }

  function submitTab(event) {
    event.preventDefault();
    if (tabPosition != null) {
      format('setTab', {positionPt: tabPosition, alignment: tabAlignment, leader: tabLeader});
    }
  }

  function selectLevel(event) {
    const input = event.currentTarget;
    const level = Number(input.value);
    input.value = String(list.level);
    if (level !== list.level) format('listLevel', {level});
  }
</script>

{#if reason}<p class="writer-hint">{reason}</p>{/if}
<fieldset class="list-tools" disabled={unavailable}>
  <legend>{part === 'indents' ? 'Paragraph indents' : 'Paragraph alignment and lists'}</legend>

  {#if part !== 'indents'}
  <div class="group" role="group" aria-label="Paragraph alignment">
    {#each alignments as [value, label]}
      <button type="button" aria-pressed={stored?.alignment === value}
        onclick={() => format('alignment', {alignment: value})}>{label}</button>
    {/each}
    <button type="button" disabled={stored?.alignment == null}
      onclick={() => format('alignment', {alignment: null})}>Clear direct alignment</button>
    {#if stored?.alignment == null}
      <small>No direct alignment</small>
    {:else if !alignments.some(([value]) => value === stored.alignment)}
      <small>Current direct alignment: {stored.alignment}</small>
    {/if}
  </div>
  {/if}

  {#if part === 'indents'}
  <form class="group" onsubmit={submitIndents}>
    <label>Left indent (pt)
      <input type="number" min={-maxPoints} max={maxPoints} step="0.05" bind:value={left}/>
    </label>
    <label>Right indent (pt)
      <input type="number" min={-maxPoints} max={maxPoints} step="0.05" bind:value={right}/>
    </label>
    <label>First line (pt)
      <input type="number" min={-maxPoints} max={maxPoints} step="0.05" bind:value={firstLine}/>
    </label>
    <button type="submit" disabled={!Object.keys(indents).length}>Apply indents</button>
    <small>Negative first line creates a hanging indent. Clearing a field removes its direct indent.</small>
  </form>
  {:else}

  <div class="group" role="group" aria-label="Paragraph list">
    <button type="button" disabled={!catalog?.listTools?.canStartList || !list?.readable}
      onclick={() => format('startList', {style: 'bullet'})}>Start bulleted list</button>
    <button type="button" disabled={!catalog?.listTools?.canStartList || !list?.readable}
      onclick={() => format('startList', {style: 'decimal'})}>Start numbered list</button>
    {#if list?.continueStyle}
      <button type="button" onclick={() => format('continueList')}>Continue preceding list</button>
    {/if}
    {#if list?.hasDirectList}
      <button type="button" onclick={() => format('removeList')}>Remove direct list</button>
      {#if list.levels.length > 1}
        <label>List level
          <select value={list.level} onchange={selectLevel}>
            {#each list.levels as level (level)}
              <option value={level}>{level}</option>
            {/each}
          </select>
        </label>
      {/if}
      {#if list.canRestart}
        <button type="button" onclick={() => format('restartList')}>Restart this paragraph at 1</button>
      {/if}
      <small>{list.style === 'bullet' ? 'Bulleted list' : list.style === 'decimal' ? 'Numbered list' : 'Other direct list'} · Level {list.level}</small>
    {:else if list?.readable}
      <small>No direct list. Inherited lists are not shown.</small>
    {:else if list}
      <small>Stored list is not editable.</small>
    {/if}
  </div>

  <form class="group" onsubmit={submitTab}>
    <label>Tab stop (pt)
      <input type="number" min={-maxPoints} max={maxPoints} step="0.05" required bind:value={tabPosition}/>
    </label>
    <label>Tab alignment
      <select bind:value={tabAlignment}>
        {#each tabAlignments as [value, label]}<option {value}>{label}</option>{/each}
      </select>
    </label>
    <label>Tab leader
      <select bind:value={tabLeader}>
        {#each tabLeaders as [value, label]}<option {value}>{label}</option>{/each}
      </select>
    </label>
    <button type="submit" disabled={tabPosition == null}>Set tab stop</button>
    <small>Setting an existing position replaces only that direct stop.</small>
  </form>
  {#if stored?.tabs?.length}
    <ul class="tab-stops">
      {#each stored.tabs as tab (tab.positionPt)}
        <li>
          {tab.positionPt} pt · {tab.alignment}{tab.leader && tab.leader !== 'none' ? ` · ${tab.leader}` : ''}
          <button type="button" aria-label={`Remove tab stop at ${tab.positionPt} pt`}
            onclick={() => format('removeTab', {positionPt: tab.positionPt})}>Remove</button>
        </li>
      {/each}
    </ul>
  {/if}
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
</fieldset>

<style>
  .list-tools, .group {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: .5rem;
  }

  .group {
    flex-basis: 100%;
  }

  input[type="number"] {
    width: 6rem;
  }

  button[aria-pressed="true"] {
    font-weight: bold;
  }

  .tab-stops {
    margin: 0;
  }
</style>
