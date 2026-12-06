<script>
  import { tick } from 'svelte';

  let { actions } = $props();
  let expanded = $state(false), active = $state(0);
  let root, trigger, menu;

  function close(restoreFocus = false) {
    expanded = false;
    if (restoreFocus) trigger.focus({preventScroll: true});
  }

  export function focusTrigger() {
    close(true);
  }

  function focusItem(index) {
    active = index;
    const item = menu?.querySelectorAll('[role=menuitem]')[index];
    if (!item) return;
    item.focus({preventScroll: true});
    const bounds = item.getBoundingClientRect(), viewport = menu.getBoundingClientRect();
    if (bounds.top < viewport.top) menu.scrollTop += bounds.top - viewport.top;
    else if (bounds.bottom > viewport.bottom) menu.scrollTop += bounds.bottom - viewport.bottom;
  }

  async function open(last = false) {
    expanded = true;
    active = last ? actions.length - 1 : 0;
    await tick();
    if (expanded) focusItem(active);
  }

  function triggerKey(event) {
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
    event.preventDefault();
    open(event.key === 'ArrowUp');
  }

  function menuKey(event) {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      close(true);
    } else if (event.key === 'Tab') {
      // Use the trigger as the starting point for the browser's normal Tab.
      close(true);
    } else {
      const count = actions.length;
      const next = {
        ArrowDown: (active + 1) % count, ArrowUp: (active + count - 1) % count,
        Home: 0, End: count - 1,
      }[event.key];
      if (next === undefined) return;
      event.preventDefault();
      focusItem(next);
    }
  }

  function dismissOutside(event) {
    if (expanded && !root.contains(event.target)) close();
  }

  function choose(action) {
    if (action.disabled) return;
    close(true);
    action.run();
  }
</script>

<svelte:document onpointerdown={dismissOutside} onfocusin={dismissOutside} />

<div class="file-menu" bind:this={root}>
  <button type="button" id="writer-file" bind:this={trigger}
    aria-haspopup="menu" aria-expanded={expanded} aria-controls="writer-file-menu"
    onclick={() => expanded ? close(true) : open()} onkeydown={triggerKey}>
    File <span aria-hidden="true">▾</span>
  </button>
  <div class="file-popover" id="writer-file-menu" role="menu" aria-labelledby="writer-file"
    tabindex="-1" hidden={!expanded} bind:this={menu} onkeydown={menuKey}>
    {#each actions as action, index (action.id)}
      <button type="button" role="menuitem" id={action.id} tabindex="-1"
        aria-disabled={action.disabled || undefined} aria-keyshortcuts={action.shortcut}
        aria-controls={action.controls} aria-haspopup={action.popup}
        aria-label={action.reason ? action.label : undefined}
        aria-describedby={action.reason ? `${action.id}-reason` : undefined}
        title={action.reason} onfocus={() => { active = index; }} onclick={() => choose(action)}>
        {action.label}
        {#if action.reason}<span id={`${action.id}-reason`} class="visually-hidden">{action.reason}</span>{/if}
      </button>
    {/each}
  </div>
</div>

<style>
  .file-menu { position: relative; }
  .file-popover {
    position: absolute;
    inset-block-start: calc(100% + .25rem);
    inset-inline-start: 0;
    z-index: 6;
    display: grid;
    gap: .15rem;
    min-width: max-content;
    max-width: calc(100vw - 2rem);
    max-height: min(60vh, 24rem);
    overflow: auto;
    padding: .35rem;
    border: 1px solid var(--rule);
    border-radius: .55rem;
    background: white;
    box-shadow: 0 .5rem 1.5rem #17213b22;
  }
  .file-popover button { justify-content: start; text-align: start; }
  .file-popover button[aria-disabled="true"] { opacity: .55; cursor: default; }
  .file-popover button:focus-visible { outline-offset: -2px; }
</style>
