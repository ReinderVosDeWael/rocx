<script>
  let { row, catalog, disabled, onformat } = $props();
  const tableActions = [
    ['appendTableRow', 'Add row'],
    ['appendTableColumn', 'Add column'],
    ['removeEmptyTableRow', 'Remove empty last row'],
    ['removeEmptyTableColumn', 'Remove empty last column'],
  ];

  function submit(event, command, fields) {
    event.preventDefault();
    if (disabled) return;
    const data = new FormData(event.currentTarget);
    onformat('objectTools', { command, ...fields, ...Object.fromEntries(data) });
  }
</script>

{#if row?.objectTools?.length}
  {#key row.id}
    <div class="object-tools">
      {#each row.objectTools as tool, index (tool.target ?? 'table')}
        {#if tool.kind === 'table'}
          <fieldset {disabled}>
            <legend>Table · {tool.rows} × {tool.columns}</legend>
            {#each tableActions as [command, label] (command)}
              {#if tool.commands.includes(command)}
                <button type="button" onclick={() => onformat('objectTools', { command })}>{label}</button>
              {/if}
            {/each}
            {#if tool.commands.includes('setTableLayout')}
              <form onsubmit={event => submit(event, 'setTableLayout', {})}>
                <label>
                  Table layout
                  <select name="layout" value={tool.layout ?? ''} required>
                    <option value="" disabled>Not set directly</option>
                    <option value="fixed">Fixed</option>
                    <option value="autofit">AutoFit</option>
                  </select>
                </label>
                <button type="submit">Apply table layout</button>
              </form>
            {/if}
          </fieldset>
        {:else if tool.kind === 'image' && tool.commands.includes('setImageAltText')}
          <fieldset {disabled}>
            <legend>Inline picture{row.objectTools.length > 1 ? ` (${index + 1})` : ''}</legend>
            <form onsubmit={event => submit(event, 'setImageAltText', { target: tool.target })}>
              <label>Alt text <input name="text" value={tool.altText ?? ''} maxlength="250" /></label>
              <button type="submit">Apply alt text</button>
            </form>
          </fieldset>
        {:else if tool.kind === 'link' && tool.commands.includes('setLinkTooltip')}
          <fieldset {disabled}>
            <legend>Hyperlink{row.objectTools.length > 1 ? ` (${index + 1})` : ''}</legend>
            <form onsubmit={event => submit(event, 'setLinkTooltip', { target: tool.target })}>
              <label>ScreenTip <input name="text" value={tool.tooltip ?? ''} maxlength="250" /></label>
              <button type="submit">Apply ScreenTip</button>
            </form>
          </fieldset>
        {/if}
      {/each}
    </div>
  {/key}
{/if}

<style>
  .object-tools {
    display: grid;
    gap: .5rem;
    margin-block: .5rem;
  }

  fieldset, form, label {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: .5rem;
  }

  fieldset {
    min-inline-size: 0;
  }

  input {
    max-inline-size: 100%;
  }
</style>
