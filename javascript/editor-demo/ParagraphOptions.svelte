<script>
  let { catalog, row, part, reason = '', onformat } = $props();

  const lineOptions = [['1', 'Single'], ['1.15', '1.15'], ['1.5', '1.5'], ['2', 'Double']];
  const maxPoints = 107374182.35;
  let busy = $state(false), error = $state('');
  let style = $state(''), name = $state(''), before = $state(), after = $state(), line = $state('');
  let baseChoice = $state(''), fontSize = $state(), color = $state('');
  let styles = $derived(catalog?.paragraphStyles ?? []);
  let basedOn = $derived(
    styles.some(item => item.id === baseChoice) ? baseChoice :
    (styles.find(item => item.id === 'Normal') ?? styles[0])?.id ?? ''
  );
  let storedStyle = $derived(row?.paragraphStyleId ?? '');
  let storedSpacing = $derived(row?.spacing);
  let storedLine = $derived(storedSpacing?.lineMultiple == null ? '' : `${storedSpacing.lineMultiple}`);
  let unavailable = $derived(!!reason || busy || !row);

  $effect(() => {
    style = row?.paragraphStyleId ?? '';
    before = row?.spacing?.beforePt ?? undefined;
    after = row?.spacing?.afterPt ?? undefined;
    line = row?.spacing?.lineMultiple == null ? '' : `${row.spacing.lineMultiple}`;
    error = '';
  });

  function spacingEdit() {
    const edit = {};
    if (part === 'spacing' && before != null && before !== storedSpacing?.beforePt) edit.beforePt = before;
    if (part === 'spacing' && after != null && after !== storedSpacing?.afterPt) edit.afterPt = after;
    if (part === 'line' && line && line !== storedLine) edit.lineMultiple = Number(line);
    return edit;
  }

  async function format(kind, value) {
    if (unavailable) return false;
    busy = true;
    error = '';
    try {
      return (await onformat(kind, value)) !== false;
    } catch (failure) {
      error = failure?.message || 'Paragraph formatting failed.';
      return false;
    } finally {
      busy = false;
    }
  }

  async function applyStyle(event) {
    const id = event.currentTarget.value;
    if (id && id !== storedStyle) await format('paragraphStyle', id);
    style = storedStyle;
  }

  async function createStyle(event) {
    event.preventDefault();
    const trimmed = name.trim();
    if (!trimmed || !basedOn) return;
    const definition = {name: trimmed, basedOn};
    if (fontSize != null) definition.fontSizePt = fontSize;
    if (color) definition.color = color;
    if (await format('createStyle', definition)) name = '';
  }

  async function applySpacing(event) {
    event.preventDefault();
    const edit = spacingEdit();
    if (Object.keys(edit).length) await format('spacing', edit);
  }
</script>

{#if reason}<p class="writer-hint">{reason}</p>{/if}
<fieldset class="paragraph-options" disabled={unavailable}>
  <legend>{part === 'styles' ? 'Paragraph styles' : part === 'line' ? 'Line spacing' : 'Paragraph spacing'}</legend>
  {#if part === 'styles'}
  <label for="para-style">Paragraph style</label>
  <select id="para-style" bind:value={style} onchange={applyStyle} disabled={!styles.length}>
    {#if !styles.some(item => item.id === storedStyle)}
      <option value={storedStyle} disabled>{storedStyle ? `${storedStyle} (unavailable)` : 'Default style'}</option>
    {/if}
    {#each styles as item (item.id)}
      <option value={item.id}>{item.name}</option>
    {/each}
  </select>

  <form onsubmit={createStyle}>
    <label for="para-style-name">New paragraph style name</label>
    <input id="para-style-name" bind:value={name} maxlength="80" required disabled={!basedOn}/>
    <label for="para-style-base">Based on</label>
    <select id="para-style-base" value={basedOn} onchange={(event) => baseChoice = event.currentTarget.value}
      disabled={!basedOn} required>
      {#each styles as item (item.id)}
        <option value={item.id}>{item.name}</option>
      {/each}
    </select>
    <label for="para-style-size">Style font size (pt, optional)</label>
    <input id="para-style-size" type="number" min="1" max="1638" step="0.5" bind:value={fontSize} disabled={!basedOn}/>
    <label for="para-style-color">Style color (#RRGGBB, optional)</label>
    <input id="para-style-color" pattern="#[0-9A-Fa-f]{6}" placeholder="#224488" maxlength="7" bind:value={color}
      disabled={!basedOn}/>
    <button id="para-create-style" type="submit" disabled={!basedOn || !name.trim()}>
      Create style
    </button>
    <small>{basedOn ? 'Blank properties inherit from the base. Create, then select the new style to apply it.' : 'Creating a style requires an existing paragraph style.'}</small>
  </form>

  {:else}
  <form onsubmit={applySpacing}>
    {#if part === 'spacing'}
    <label for="para-space-before">Space before (pt)</label>
    <input id="para-space-before" type="number" min="0" max={maxPoints} step="0.05" bind:value={before}/>
    <label for="para-space-after">Space after (pt)</label>
    <input id="para-space-after" type="number" min="0" max={maxPoints} step="0.05" bind:value={after}/>
    {:else}
    <label for="para-line">Line spacing</label>
    <select id="para-line" bind:value={line}>
      {#if !lineOptions.some(([value]) => value === storedLine)}
        <option value={storedLine} disabled>{storedLine ? `${storedLine} (existing)` : 'Inherited or other'}</option>
      {/if}
      {#each lineOptions as [value, label]}
        <option {value}>{label}</option>
      {/each}
    </select>
    {/if}
    <button id={part === 'line' ? 'para-apply-line' : 'para-apply-spacing'} type="submit"
      disabled={!storedSpacing || !Object.keys(spacingEdit()).length}>
      {part === 'line' ? 'Apply line spacing' : 'Apply spacing'}
    </button>
    <small>Shows direct spacing only.{part === 'spacing' ? ' Blank point fields stay unchanged.' : ''}</small>
  </form>
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
</fieldset>

<style>
  .paragraph-options, form {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: .5rem;
  }

  form {
    flex-basis: 100%;
  }

  input[type="number"] {
    width: 6rem;
  }
</style>
