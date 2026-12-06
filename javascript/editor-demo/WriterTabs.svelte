<script>
  import { onMount, setContext, untrack } from 'svelte';
  import WriterGroup from './WriterGroup.svelte';

  let { id, tabs, active = $bindable('home'), collapsed = $bindable(false) } = $props();
  let ribbon;
  let list;
  let toggle;
  let openGroup = $state.raw(null);
  const selected = $derived(tabs.some(tab => tab.id === active) ? active : tabs[0]?.id);

  function replaceGroup(next) {
    if (openGroup === next) return;
    openGroup?.dismiss?.();
    openGroup = next;
  }

  setContext('writer-ribbon', {
    isOpen(group) { return openGroup === group; },
    open(group) { replaceGroup(group); },
    close(group) { if (openGroup === group) replaceGroup(null); },
  });

  $effect.pre(() => {
    // Programmatic tab changes also dismiss the flyout without unmounting
    // its controls, so that form values and pending work survive.
    void selected;
    void collapsed;
    untrack(() => replaceGroup(null));
  });

  function disclosureToggled(event) {
    // A details element in a wide inline group opens in an overlay. In a
    // compact group it stays in that group's scrollable flyout instead.
    const details = event.target;
    if (!details.matches('details:not(details details)')) return;
    if (!details.open) {
      if (openGroup?.element === details) replaceGroup(null);
      return;
    }
    const group = details.closest('.writer-group');
    const trigger = group?.querySelector(':scope > .writer-group-trigger');
    const summary = details.querySelector(':scope > summary');
    if (!summary?.getClientRects().length || !trigger || trigger.getClientRects().length) return;
    replaceGroup({
      element: details,
      contains(target) { return details.contains(target); },
      dismiss() { details.open = false; },
      restoreFocus() {
        if (!summary.getClientRects().length) return false;
        summary.focus({preventScroll: true});
        return true;
      },
    });
  }

  onMount(() => {
    const root = ribbon;
    // toggle is not a bubbling event.
    root.addEventListener('toggle', disclosureToggled, true);
    return () => root.removeEventListener('toggle', disclosureToggled, true);
  });

  function tabButton() {
    return list?.querySelector('[aria-selected="true"]');
  }

  function select(next) {
    replaceGroup(null);
    active = next;
    collapsed = false;
  }

  function navigate(event, index) {
    if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const offset = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? tabs.length - 1 :
      offset ? (index + offset + tabs.length) % tabs.length : -1;
    if (next < 0) return;
    event.preventDefault();
    select(tabs[next].id);
    list.querySelectorAll('[role=tab]')[next]?.focus({preventScroll: true});
  }

  function pointerOutside(event) {
    if (openGroup && !openGroup.contains(event.target)) replaceGroup(null);
  }

  function focusOutside(event) {
    // A concrete focus destination means the user or command has left the
    // flyout. Don't act on blur alone: native pickers and temporarily disabled
    // controls can leave focus on the body while the flyout is still in use.
    const target = event.target;
    if (target !== document.activeElement || target === document.body || target === document.documentElement) return;
    if (openGroup && !openGroup.contains(target)) replaceGroup(null);
  }

  function escape(event) {
    if (event.key !== 'Escape' || event.defaultPrevented || event.isComposing ||
        event.target.closest?.('dialog[open]') || !ribbon?.getClientRects().length) return;
    if (openGroup) {
      if (!openGroup.contains(event.target)) return;
      event.preventDefault();
      const group = openGroup;
      replaceGroup(null);
      if (!group.restoreFocus()) tabButton()?.focus({preventScroll: true});
    } else if (!collapsed && event.target.closest?.('.writer-panel')?.closest('.writer-ribbon') === ribbon) {
      event.preventDefault();
      tabButton()?.focus({preventScroll: true});
    }
  }

  function setCollapsed(value, focus = false) {
    replaceGroup(null);
    collapsed = value;
    if (focus) toggle?.focus({preventScroll: true});
  }
</script>

<svelte:document onpointerdown={pointerOutside} onfocusin={focusOutside} onkeydown={escape} />

<div class="writer-ribbon" bind:this={ribbon}>
  <div class="writer-tabbar">
    <div class="writer-tablist" role="tablist" aria-label="Writer tools" bind:this={list}>
      {#each tabs as tab, index (tab.id)}
        <button type="button" role="tab" id={`${id}-${tab.id}-tab`}
          aria-selected={selected === tab.id} aria-controls={`${id}-${tab.id}-panel`}
          tabindex={selected === tab.id ? 0 : -1} onkeydown={(event) => navigate(event, index)}
          onclick={() => select(tab.id)}>{tab.label}</button>
      {/each}
    </div>
  </div>
  <div class="writer-commands" id={`${id}-commands`} hidden={collapsed}>
    <!-- Keep local inputs and pending review work alive while hiding inactive panels. -->
    {#each tabs as tab (tab.id)}
      <div class="writer-panel" role="tabpanel" id={`${id}-${tab.id}-panel`}
        aria-labelledby={`${id}-${tab.id}-tab`} tabindex="0" hidden={selected !== tab.id}>
        {@render tab.content()}
        {#if tab.id === 'view'}
          <WriterGroup label="Ribbon">
            <div class="actions">
              <button type="button" onclick={() => setCollapsed(true, true)}>Collapse ribbon</button>
            </div>
          </WriterGroup>
        {/if}
      </div>
    {/each}
  </div>
  <button type="button" class="writer-ribbon-toggle" bind:this={toggle}
    aria-label={collapsed ? 'Expand ribbon' : 'Hide ribbon commands'} aria-expanded={!collapsed}
    aria-controls={`${id}-commands`} title={collapsed ? 'Expand ribbon' : 'Hide ribbon commands'}
    onclick={() => setCollapsed(!collapsed)}>
    <svg aria-hidden="true" viewBox="0 0 16 16" width="16" height="16" fill="none"
      stroke="currentColor" stroke-width="1.5">
      <path d={collapsed ? 'm4 6 4 4 4-4' : 'm4 10 4-4 4 4'} />
    </svg>
  </button>
</div>
