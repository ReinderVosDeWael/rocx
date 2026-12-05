<script>
  let { page, ready, busy, title, onnew } = $props();
  let query = $state(''), replacement = $state(''), message = $state('');
  let spellcheck = $state(true), readingClipboard = $state(false), creating = $state(false);
  let pasteButton = $state();
  let match, caret, observer, clipboardRequest;
  const disabled = $derived(!ready || busy || creating);

  function invalidate() {
    match = caret = null;
    if (clipboardRequest) clipboardRequest.canceled = true;
  }

  $effect(() => {
    if (!ready || !page) return;
    const editor = page;
    const mutations = new MutationObserver(invalidate);
    observer = mutations;
    mutations.observe(editor, { subtree: true, childList: true, characterData: true });
    editor.addEventListener('input', editorInput);
    editor.addEventListener('focusout', rememberCaret);
    editor.addEventListener('compositionstart', invalidate);
    return () => {
      invalidate();
      mutations.disconnect();
      editor.removeEventListener('input', editorInput);
      editor.removeEventListener('focusout', rememberCaret);
      editor.removeEventListener('compositionstart', invalidate);
    };
  });

  $effect(() => {
    if (!ready || !page) return;
    const editor = page;
    const previous = editor.getAttribute('spellcheck');
    editor.spellcheck = spellcheck;
    return () => {
      if (previous === null) editor.removeAttribute('spellcheck');
      else editor.setAttribute('spellcheck', previous);
    };
  });

  $effect(() => {
    // An opening, a title edit or a busy transition makes old targets unsafe.
    void title;
    void disabled;
    invalidate();
  });

  function editable() {
    return !disabled && page?.isContentEditable && page.isConnected && !page.closest('[hidden]');
  }

  function inside(range) {
    return range && page?.contains(range.startContainer) && page.contains(range.endContainer);
  }

  function liveRange() {
    const selection = document.getSelection();
    const range = selection?.rangeCount === 1 ? selection.getRangeAt(0) : null;
    return inside(range) ? range : null;
  }

  function sameRange(a, b) {
    return a && b && a.startContainer === b.startContainer && a.startOffset === b.startOffset &&
      a.endContainer === b.endContainer && a.endOffset === b.endOffset;
  }

  function checkMutations() {
    if (observer?.takeRecords().length) invalidate();
  }

  function rememberCaret() {
    checkMutations();
    caret = liveRange()?.cloneRange();
    if (match && !sameRange(match.range, caret)) match = null;
  }

  function selectionChanged() {
    if (document.activeElement !== page) return;
    rememberCaret();
    if (clipboardRequest && !sameRange(clipboardRequest.range, caret)) clipboardRequest.canceled = true;
  }

  function focusChanged(event) {
    if (clipboardRequest && event.target !== pasteButton && event.target !== page) {
      clipboardRequest.canceled = true;
    }
  }

  function editorInput() {
    observer?.takeRecords();
    invalidate();
    if (document.activeElement === page) rememberCaret();
  }

  function* matches(needle) {
    if (!needle || /[\r\n\u2028\u2029]/u.test(needle)) return;
    let nodes = [], text = '';

    function* flush() {
      let offset = text.indexOf(needle), first = 0, last = 0;
      while (offset !== -1) {
        const end = offset + needle.length;
        while (nodes[first].end <= offset) first++;
        while (nodes[last].end < end) last++;
        const range = document.createRange();
        range.setStart(nodes[first].node, offset - nodes[first].start);
        range.setEnd(nodes[last].node, end - nodes[last].start);
        yield range;
        offset = text.indexOf(needle, end);
      }
      nodes = [];
      text = '';
    }

    function* visit(parent) {
      for (const node of parent.childNodes) {
        if (node.nodeType === Node.TEXT_NODE && node.length) {
          const start = text.length;
          text += node.data;
          nodes.push({node, start, end: text.length});
        } else if (node.nodeType === Node.ELEMENT_NODE) {
          // The plaintext editor represents native paragraph/line breaks
          // with block elements and BRs as well as literal newlines.
          const boundary = node.matches('div, p, br');
          if (boundary) yield* flush();
          yield* visit(node);
          if (boundary) yield* flush();
        }
      }
    }

    yield* visit(page);
    yield* flush();
  }

  function select(range) {
    page.focus({preventScroll: true});
    if (!inside(range)) return false;
    const selection = document.getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
    return sameRange(liveRange(), range);
  }

  function findNext() {
    if (!editable()) return;
    checkMutations();
    const after = (liveRange() ?? caret)?.cloneRange();
    after?.collapse(false);
    let first, next;
    for (const range of matches(query)) {
      first ??= range;
      if (!after || after.comparePoint(range.startContainer, range.startOffset) >= 0) {
        next = range;
        break;
      }
    }
    const range = next ?? first;
    match = range && select(range) ? {range: range.cloneRange(), query} : null;
    if (match) {
      const bounds = range.getBoundingClientRect();
      if (bounds.top < 0 || bounds.bottom > window.innerHeight) {
        const element = range.startContainer.parentElement;
        if (element === page) window.scrollBy(0, bounds.top - window.innerHeight / 2);
        else element?.scrollIntoView({block: 'center'});
      }
    }
    message = match ? (next ? 'Match selected.' : 'Wrapped to the first match.') : 'No matches.';
  }

  function nativeEdit(range, text) {
    const edit = range.cloneRange();
    if (!edit.collapsed) {
      // Gecko can absorb a literal newline next to a replacement in the
      // plaintext editor. Include and reinsert that boundary explicitly.
      const {startContainer, startOffset, endContainer, endOffset} = edit;
      let before = startContainer, start = startOffset;
      while (start === 0 && before.previousSibling?.nodeType === Node.TEXT_NODE) {
        before = before.previousSibling;
        start = before.length;
      }
      if (before.nodeType === Node.TEXT_NODE && before.data[start - 1] === '\n') {
        edit.setStart(before, start - 1);
        text = '\n' + text;
      }
      let after = endContainer, end = endOffset;
      while (end === after.length && after.nextSibling?.nodeType === Node.TEXT_NODE) {
        after = after.nextSibling;
        end = 0;
      }
      if (after.nodeType === Node.TEXT_NODE && after.data[end] === '\n') {
        edit.setEnd(after, end + 1);
        text += '\n';
      }
    }
    if (!select(edit)) return false;
    try {
      // DOM replacement bypasses native undo. Use the browser edit command
      // and its input event; if unsupported, leave the document unchanged.
      return text ? document.execCommand('insertText', false, text) :
        document.execCommand('delete');
    } catch {
      return false;
    }
  }

  function replaceSelected() {
    if (!editable()) return;
    checkMutations();
    const live = liveRange();
    if (!match || match.query !== query || !inside(match.range) || match.range.toString() !== query ||
        (document.activeElement === page && !sameRange(live, match.range)) ||
        (live && !live.collapsed && !sameRange(live, match.range))) {
      match = null;
      message = 'Choose Find next to select a current match.';
      return;
    }
    if (query === replacement) {
      message = 'Replacement is identical. Nothing changed.';
      return;
    }
    const range = match.range;
    match = null;
    message = nativeEdit(range, replacement) ? 'Replaced one match. Use Undo to revert.' :
      'This browser could not replace the match.';
  }

  function replaceAll() {
    if (!editable()) return;
    checkMutations();
    const ranges = [...matches(query)];
    match = null;
    if (!ranges.length || query === replacement) {
      message = ranges.length ? 'Replacement is identical. Nothing changed.' : 'No matches.';
      return;
    }
    let count = 0;
    // Work from the end so inserted text is never searched and preceding
    // ranges keep their offsets. Each command can enter native undo history.
    for (const range of ranges.reverse()) {
      if (!inside(range) || range.toString() !== query || !nativeEdit(range, replacement)) break;
      count++;
    }
    message = count === ranges.length ? `Replaced ${count} ${count === 1 ? 'match' : 'matches'}. Use Undo to revert.` :
      `Replaced ${count} of ${ranges.length} matches. The browser could not continue.`;
  }

  async function pastePlainText() {
    if (!editable() || readingClipboard) return;
    checkMutations();
    const range = (liveRange() ?? caret)?.cloneRange();
    if (!inside(range)) {
      message = 'Place the caret or select text in the document first.';
      return;
    }
    const fallback = 'Use your browser’s normal paste shortcut in the text-copy page.';
    if (!navigator.clipboard?.readText) {
      message = `Clipboard reading is unavailable. ${fallback}`;
      return;
    }
    const request = {range, page, title, canceled: false};
    clipboardRequest = request;
    readingClipboard = true;
    message = 'Reading clipboard…';
    try {
      const text = await navigator.clipboard.readText();
      checkMutations();
      const active = document.activeElement;
      if (request.canceled || request.page !== page || request.title !== title ||
          !editable() || !inside(range) || (active !== page && active !== pasteButton) ||
          (active === page && !sameRange(liveRange(), range))) {
        message = 'Paste canceled because the editing position changed. Try again.';
      } else if (!text) {
        message = 'The clipboard contains no plain text.';
      } else {
        message = nativeEdit(range, text) ? 'Pasted as plain text.' : `Could not insert clipboard text. ${fallback}`;
      }
    } catch {
      message = `Could not read clipboard text. ${fallback}`;
    } finally {
      clipboardRequest = null;
      readingClipboard = false;
    }
  }

  async function newDocument() {
    if (busy || creating) return;
    invalidate();
    creating = true;
    message = '';
    try {
      await onnew();
    } catch {
      message = 'Could not start a new document.';
    } finally {
      creating = false;
    }
  }
</script>

<svelte:document onselectionchange={selectionChanged} onfocusin={focusChanged} />

<section class="rewrite-panel" id="text-editing-tools" aria-labelledby="text-tools-heading">
  <h2 id="text-tools-heading">Text-copy editing tools</h2>
  <p>These tools apply only to the text-copy workspace, not the original DOCX.</p>
  <div class="actions">
    <button id="text-new" type="button" disabled={busy || creating} onclick={newDocument}>New document</button>
    <button id="text-paste-plain" type="button" bind:this={pasteButton} {disabled}
      aria-disabled={readingClipboard} onclick={pastePlainText}>Paste as plain text</button>
    <label><input id="text-spellcheck" type="checkbox" bind:checked={spellcheck} {disabled} /> Browser spellcheck</label>
  </div>
  <form onsubmit={(event) => { event.preventDefault(); findNext(); }}>
    <fieldset {disabled}>
      <legend>Find &amp; replace</legend>
      <p>Finds exact, case-sensitive text within a paragraph.</p>
      <div class="fields">
        <label for="text-find-query">Find text
          <input id="text-find-query" type="text" bind:value={query} oninput={() => { match = null; message = ''; }} />
        </label>
        <label for="text-replacement">Replace with
          <input id="text-replacement" type="text" bind:value={replacement} placeholder="Leave empty to delete" />
        </label>
      </div>
      <div class="actions">
        <button id="text-find-next" type="submit" disabled={!query}>Find next match</button>
        <button id="text-replace" type="button" disabled={!query} onclick={replaceSelected}>Replace selected match</button>
        <button id="text-replace-all" type="button" disabled={!query} onclick={replaceAll}>Replace all</button>
      </div>
    </fieldset>
  </form>
  <p id="text-tools-status" role="status">{message}</p>
</section>

<style>
  form { margin-top: .75rem; }
  fieldset { border: 1px solid var(--rule); border-radius: .35rem; padding: .65rem; }
  legend { font-weight: 650; }
  .fields { display: flex; flex-wrap: wrap; gap: .5rem; }
  .fields label { flex: 1 1 12rem; min-width: 0; }
  .fields input { display: block; box-sizing: border-box; width: 100%; padding: .35rem; font: inherit; }
  fieldset .actions { margin-top: .5rem; }
  #text-tools-status:empty { margin: 0; }
</style>
