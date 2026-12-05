<script>
  let { id, tabs, active = $bindable('home') } = $props();
  let list;
  const selected = $derived(tabs.some(tab => tab.id === active) ? active : tabs[0].id);

  function navigate(event, index) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const offset = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? tabs.length - 1 :
      offset ? (index + offset + tabs.length) % tabs.length : -1;
    if (next < 0) return;
    event.preventDefault();
    active = tabs[next].id;
    list.querySelectorAll('[role=tab]')[next]?.focus({preventScroll: true});
  }
</script>

<div class="writer-ribbon">
  <div class="writer-tablist" role="tablist" aria-label="Writer tools" bind:this={list}>
    {#each tabs as tab, index (tab.id)}
      <button type="button" role="tab" id={`${id}-${tab.id}-tab`}
        aria-selected={selected === tab.id} aria-controls={`${id}-${tab.id}-panel`}
        tabindex={selected === tab.id ? 0 : -1} onkeydown={(event) => navigate(event, index)}
        onclick={() => { active = tab.id; }}>{tab.label}</button>
    {/each}
  </div>
  <!-- Keep local inputs and pending review work alive while hiding inactive panels. -->
  {#each tabs as tab (tab.id)}
    <div class="writer-panel" role="tabpanel" id={`${id}-${tab.id}-panel`}
      aria-labelledby={`${id}-${tab.id}-tab`} tabindex="0" hidden={selected !== tab.id}>
      {@render tab.content()}
    </div>
  {/each}
</div>
