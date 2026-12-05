<script>
  import TextTools from './TextTools.svelte';
  import ListTools from './ListTools.svelte';
  import InsertTools from './InsertTools.svelte';
  import ReviewTools from './ReviewTools.svelte';
  import ObjectTools from './ObjectTools.svelte';

  let {row, catalog, disabled, onformat} = $props();
  let group = $state('');
  const groups = [
    ['Text', TextTools], ['Paragraph & lists', ListTools], ['Insert & layout', InsertTools],
    ['Review', ReviewTools], ['Objects', ObjectTools],
  ];
</script>

<section aria-label="Document tools">
  <div class="tool-groups">
    {#each groups as [name]}
      <button type="button" aria-expanded={group === name}
        onmousedown={(event) => event.preventDefault()}
        onclick={() => group = group === name ? '' : name}>{name}</button>
    {/each}
  </div>
  {#each groups as [name, Component]}
    {#if group === name}
      <div class="group-panel" role="region" aria-label={name}>
        <Component {row} {catalog} {disabled} {onformat} />
      </div>
    {/if}
  {/each}
</section>

<style>
  .tool-groups { display:flex; flex-wrap:wrap; gap:.35rem }
  button { border:1px solid var(--rule); border-radius:.35rem; padding:.35rem .6rem; background:white; cursor:pointer }
  button[aria-expanded=true] { color:var(--accent); background:#edf0fc }
  .group-panel { padding:.7rem 0 }
</style>
