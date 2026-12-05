<script>
  let {row, disabled = false, onformat} = $props();
  let family = $state('');
  let size = $state(undefined);
  let color = $state('#000000');
  let blocked = $derived(disabled || !row?.textTools);
  let validSize = $derived(Number.isFinite(size) && size >= 1 && size <= 1638 && Number.isInteger(size * 2));

  function send(command, value) {
    if (blocked) return;
    return onformat('textTools', value === undefined ? {command} : {command, value});
  }
</script>

<p>Select text in one supported paragraph to use these tools. Formatting applies only to the selection.</p>
<fieldset disabled={blocked} aria-label="Selected text tools">
  <div class="setting">
    <label>Font family (Latin) <input bind:value={family} maxlength="80" placeholder="e.g. Arial" /></label>
    <button type="button" disabled={!family.trim()} onclick={() => send('fontFamily', family)}>Apply font</button>
  </div>
  <div class="setting">
    <label>Size (pt) <input type="number" bind:value={size} min="1" max="1638" step="0.5" /></label>
    <button type="button" disabled={!validSize} onclick={() => send('fontSize', size)}>Apply size</button>
  </div>
  <div class="setting">
    <label>Text color <input type="color" bind:value={color} /></label>
    <button type="button" onclick={() => send('color', color)}>Apply color</button>
  </div>
  <div class="setting">
    <button type="button" onclick={() => send('underline', true)}>Underline</button>
    <button type="button" onclick={() => send('underline', false)}>No underline</button>
    <button type="button" onclick={() => send('strike', true)}>Strikethrough</button>
    <button type="button" onclick={() => send('strike', false)}>No strikethrough</button>
  </div>
  <div class="setting">
    <button type="button" onclick={() => send('script', 'superscript')}>Superscript</button>
    <button type="button" onclick={() => send('script', 'subscript')}>Subscript</button>
    <button type="button" onclick={() => send('script', 'baseline')}>Baseline</button>
  </div>
  <div class="setting">
    <button type="button" onclick={() => send('changeCase', 'upper')}>UPPERCASE</button>
    <button type="button" onclick={() => send('changeCase', 'lower')}>lowercase</button>
    <button type="button" onclick={() => send('clear')}>Clear direct formatting</button>
  </div>
</fieldset>

<style>
  fieldset { display: grid; gap: .5rem; min-inline-size: 0; border: 0; padding: 0; }
  .setting { display: flex; align-items: center; flex-wrap: wrap; gap: .4rem; }
  label { display: inline-flex; align-items: center; gap: .35rem; }
  input[type="number"] { inline-size: 5rem; }
</style>
