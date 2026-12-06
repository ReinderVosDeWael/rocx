<script>
  import { getContext, onDestroy } from 'svelte';

  let { label, flyout = false, children } = $props();
  const id = $props.id();
  const ribbon = getContext('writer-ribbon');
  let root;
  let trigger;
  const group = {
    contains(target) { return root?.contains(target); },
    restoreFocus() {
      if (!trigger?.getClientRects().length) return false;
      trigger.focus({preventScroll: true});
      return true;
    },
  };
  const expanded = $derived(ribbon.isOpen(group));

  // Use with bind:this when an action needs to reveal a field before focusing
  // it. Ordinary row groups always keep the same instance of their controls.
  export function reveal() {
    if (!trigger?.getClientRects().length) return;
    ribbon.open(group);
  }

  export function dismiss() {
    ribbon.close(group);
  }

  function toggle() {
    if (expanded) dismiss();
    else reveal();
  }

  onDestroy(dismiss);
</script>

<div class="writer-group" class:writer-group-flyout={flyout}
  class:writer-group-expanded={expanded} bind:this={root}>
  <button type="button" class="writer-group-trigger" bind:this={trigger}
    aria-expanded={expanded} aria-controls={`${id}-controls`} onclick={toggle}>
    {label}<span aria-hidden="true">▾</span>
  </button>
  <div class="writer-group-content" id={`${id}-controls`} role="group" aria-label={label}>
    {@render children()}
  </div>
  <span class="writer-group-label" aria-hidden="true">{label}</span>
</div>
