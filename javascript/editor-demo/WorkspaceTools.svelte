<script>
  import { onMount, tick, untrack } from 'svelte';
  import WriterGroup from './WriterGroup.svelte';
  import './workspace-tools.css';

  let { preserving, title, query = $bindable(''), zoom = $bindable(100),
    fit = $bindable(false), showMarks = $bindable(false) } = $props();
  let toolbar;
  let view = $state.raw(null), headings = $state.raw([]);
  let active = $state(0);
  let paint = $state.raw([]);
  let frame = 0;
  const surface = $derived(view?.node ?? null);
  const needsLines = $derived(Boolean(query.trim()) || showMarks);
  const lines = $derived(needsLines && view ? readLines(view.node) : []);
  const matches = $derived(findMatches(lines, query));
  const current = $derived(matches[Math.min(active, matches.length - 1)]);

  // Build searchable visual lines/paragraphs, joining inline runs but never
  // joining editable blocks, separate source rows or explicit line breaks.
  function readLines(root) {
    const result = [];
    const block = 'div, p, h1, h2, h3, h4, h5, h6, li, blockquote, pre';
    const rows = root.id === 'core-rows' ? root.querySelectorAll('[data-core-row]') : [root];
    for (const row of rows) {
      let text = '', segments = [];
      function finish(mark, boundary) {
        result.push({text, segments, mark, boundary});
        text = '';
        segments = [];
      }
      function visit(element) {
        for (const child of element.childNodes) {
          if (child.nodeType === Node.TEXT_NODE) {
            let offset = 0;
            function append(end) {
              const part = child.data.slice(offset, end);
              if (part) {
                segments.push({node: child, offset, start: text.length, end: text.length + part.length});
                text += part;
              }
            }
            for (const newline of child.data.matchAll(/\r\n|[\r\n\u2028\u2029]/gu)) {
              append(newline.index);
              finish(root === row ? '¶' : '↵', [child, newline.index]);
              offset = newline.index + newline[0].length;
            }
            append(child.length);
          } else if (child instanceof HTMLElement && !child.hidden) {
            if (child.tagName === 'BR') {
              finish(root === row ? '¶' : '↵', child);
            } else if (child.matches(block)) {
              if (segments.length) finish('¶');
              visit(child);
              if (segments.length) finish('¶');
            } else {
              visit(child);
            }
          }
        }
      }
      visit(row);
      if (segments.length) finish('¶');
    }
    return result;
  }

  function findMatches(source, term) {
    if (!term.trim()) return [];
    const literal = new RegExp(term.replace(/[.*+?^${}()|[\]\\]/gu, '\\$&'), 'giu');
    const result = [];
    for (const {text, segments} of source) {
      let index = 0;
      for (const match of text.matchAll(literal)) {
        const start = match.index, end = start + match[0].length;
        while (segments[index].end <= start) index++;
        const first = segments[index];
        while (segments[index].end < end) index++;
        const last = segments[index];
        const range = new Range();
        range.setStart(first.node, first.offset + start - first.start);
        range.setEnd(last.node, last.offset + end - last.start);
        result.push(range);
      }
    }
    return result;
  }

  function refresh(records, mode = preserving) {
    const node = document.getElementById(mode ? 'core-rows' : 'page');
    const visible = node?.getClientRects().length && (mode || node.isContentEditable);
    const next = visible ? node : null;
    const replaced = next !== surface;
    if (!replaced && records && !records.some(record => next?.contains(record.target))) return;
    view = next ? {node: next} : null;
    headings = next ? Array.from(next.querySelectorAll('h1, h2, h3, h4, h5, h6'))
      .filter(node => node.textContent.trim() && node.getClientRects().length)
      .map(node => ({node, label: node.textContent.trim(), level: Number(node.tagName.slice(1))})) : [];
    if (replaced) active = 0;
  }

  function markRect({segments, boundary}) {
    const range = new Range();
    const last = segments.at(-1);
    if (last) {
      range.setStart(last.node, last.offset + last.end - last.start);
      range.collapse(true);
    } else if (Array.isArray(boundary)) {
      range.setStart(...boundary);
      range.collapse(true);
    } else if (boundary) {
      range.selectNode(boundary);
    } else {
      return null;
    }
    return range.getClientRects()[0] ?? null;
  }

  function schedulePaint() {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => {
      const visible = ({bottom, top, left, right, height}) =>
        height && bottom > 0 && top < innerHeight && right >= 0 && left < innerWidth;
      const marks = [];
      if (showMarks) {
        for (const line of lines) {
          const rect = markRect(line);
          if (rect && visible(rect)) marks.push({rect, text: line.mark});
        }
      }
      if (current && !globalThis.CSS?.highlights) {
        for (const rect of current.getClientRects()) {
          if (visible(rect)) marks.push({rect, text: ''});
        }
      }
      paint = marks;
    });
  }

  onMount(() => {
    refresh();
    const observer = new MutationObserver(records => refresh(records));
    observer.observe(document.getElementById('app'), {
      subtree: true, childList: true, characterData: true,
      attributes: true, attributeFilter: ['hidden', 'contenteditable'],
    });
    window.addEventListener('scroll', schedulePaint, true);
    window.addEventListener('resize', schedulePaint);
    return () => {
      observer.disconnect();
      window.removeEventListener('scroll', schedulePaint, true);
      window.removeEventListener('resize', schedulePaint);
      cancelAnimationFrame(frame);
    };
  });

  $effect(() => {
    // Parent visibility props and conditional row mounts settle before reading.
    const mode = preserving;
    tick().then(() => refresh(null, mode));
  });

  $effect(() => {
    const workspace = surface?.closest('.workspace');
    if (!workspace) return;
    workspace.style.setProperty('--workspace-view-zoom', String(zoom / 100));
    workspace.classList.toggle('workspace-fit-width', fit);
    return () => {
      workspace.style.removeProperty('--workspace-view-zoom');
      workspace.classList.remove('workspace-fit-width');
    };
  });

  $effect(() => {
    const highlights = globalThis.CSS?.highlights;
    if (!highlights) return;
    if (matches.length) {
      const all = new Highlight();
      for (const match of matches) all.add(match);
      highlights.set('workspace-find', all);
    }
    return () => { highlights.delete('workspace-find'); };
  });

  $effect(() => {
    const highlights = globalThis.CSS?.highlights;
    if (!highlights || !current) return;
    const selected = new Highlight(current);
    selected.priority = 1;
    highlights.set('workspace-current', selected);
    return () => { highlights.delete('workspace-current'); };
  });

  $effect(() => {
    if (!surface) return;
    const observer = new ResizeObserver(schedulePaint);
    observer.observe(surface);
    observer.observe(toolbar);
    return () => { observer.disconnect(); };
  });

  $effect(() => {
    // Geometry changes on a new match, new content or a different view scale.
    const marking = showMarks && lines.length;
    if (current || marking || untrack(() => paint.length)) {
      // Keep the overlay out of dependency tracking; it is the output.
      void zoom;
      void fit;
      schedulePaint();
    }
  });

  function reveal(rect) {
    const top = Math.max(0, toolbar.getBoundingClientRect().bottom);
    if (rect.top < top || rect.bottom > innerHeight || rect.left < 0 || rect.right > innerWidth) {
      const x = rect.left < 0 || rect.right > innerWidth ? rect.left - innerWidth / 3 : 0;
      window.scrollBy(x, rect.top - (top + innerHeight) / 2);
    }
  }

  async function search(event) {
    query = event.currentTarget.value;
    active = 0;
    await tick();
    if (current) reveal(current.getBoundingClientRect());
  }

  function step(delta) {
    if (!matches.length) return;
    active = (Math.min(active, matches.length - 1) + delta + matches.length) % matches.length;
    reveal(matches[active].getBoundingClientRect());
  }

  function findKey(event) {
    if (event.isComposing) return;
    if (event.key === 'Enter') {
      event.preventDefault();
      step(event.shiftKey ? -1 : 1);
    } else if (event.key === 'Escape' && query) {
      event.preventDefault();
      query = '';
      active = 0;
    }
  }

  function scale(value, fitWidth = false) {
    zoom = value;
    fit = fitWidth;
  }

  // Pointer actions are for viewing, not replacing a live editor selection.
  function keepSelection(event) { event.preventDefault(); }
</script>

<section id="workspace-tools" bind:this={toolbar}
  aria-label={!preserving && title ? `View tools for ${title}` : 'Document view tools'}>
  <div class="workspace-tool-controls">
    <WriterGroup label="Navigation" flyout>
      <div class="actions" role="search" aria-label="Document text">
        <label for="workspace-find">Find</label>
        <input id="workspace-find" type="search" value={query} oninput={search} onkeydown={findKey}
          disabled={!surface} autocomplete="off" aria-describedby="workspace-find-status"
          aria-keyshortcuts="Enter Shift+Enter Escape" />
        <button type="button" aria-label="Previous match" disabled={!matches.length}
          onmousedown={keepSelection} onclick={() => step(-1)}>Previous</button>
        <button type="button" aria-label="Next match" disabled={!matches.length}
          onmousedown={keepSelection} onclick={() => step(1)}>Next</button>
        <span id="workspace-find-status" role="status">
          {query.trim() ? (matches.length ? `${Math.min(active + 1, matches.length)} of ${matches.length} matches` : 'No matches') : ''}
        </span>
      </div>
      {#if headings.length}
        <details class="workspace-outline">
          <summary>Headings ({headings.length})</summary>
          <nav aria-label="Document headings">
            <ol>
              {#each headings as heading (heading.node)}
                <li style:--heading-level={heading.level - 1}>
                  <button type="button" onmousedown={keepSelection}
                    onclick={() => reveal(heading.node.getBoundingClientRect())}>{heading.label}</button>
                </li>
              {/each}
            </ol>
          </nav>
        </details>
      {/if}
    </WriterGroup>
    <WriterGroup label="Display">
      <div class="actions">
        <button type="button" aria-label="Zoom out" disabled={!surface || zoom <= 50}
          onmousedown={keepSelection} onclick={() => scale(zoom - 25)}>−</button>
        <button type="button" aria-label="Zoom in" disabled={!surface || zoom >= 200}
          onmousedown={keepSelection} onclick={() => scale(zoom + 25)}>+</button>
        <button type="button" disabled={!surface} onmousedown={keepSelection} onclick={() => scale(100)}>Reset zoom</button>
        <button type="button" disabled={!surface} aria-pressed={fit}
          onmousedown={keepSelection} onclick={() => scale(100, !fit)}>Fit width</button>
        <output aria-live="polite" class="workspace-zoom">{fit ? 'Fit width' : `${zoom}%`}</output>
        <button type="button" disabled={!surface} aria-pressed={showMarks}
          title="Show paragraph and available line-break marks"
          onmousedown={keepSelection} onclick={() => { showMarks = !showMarks; }}>Paragraph marks</button>
        <button type="button" disabled={!surface} onmousedown={keepSelection} onclick={() => window.print()}
          title="Print visible document text with browser pagination, not Word layout">Print</button>
      </div>
    </WriterGroup>
  </div>
</section>

{#if paint.length}
  <div class="workspace-view-overlay" aria-hidden="true">
    {#each paint as {rect, text}}
      <span class:workspace-match-box={!text} style:left={`${rect.left}px`} style:top={`${rect.top}px`}
        style:height={`${rect.height}px`} style:width={text ? undefined : `${rect.width}px`}
        style:font-size={text ? `${rect.height * 0.85}px` : undefined}>{text}</span>
    {/each}
  </div>
{/if}
