<script>
  import { readTextCopy } from './text-copy.mjs';
  import {createLanguageChecker, LanguageCheckError, languages, replaceProofreadMatch, serviceUnavailable} from './proofread.mjs';

  let {text = '', page, scope, onreplace} = $props();
  const instance = $props.id();
  const checker = createLanguageChecker();
  let language = $state('en-US'), message = $state('');
  let attempt = $state.raw(null), results = $state.raw(null);
  let previewing = $state(false);
  let observer;
  const current = $derived(attempt && attempt.text === text && attempt.page === page &&
    attempt.scope === scope && attempt.language === language);

  function invalidate(reason) {
    if (!attempt) return;
    checker.invalidate();
    attempt = results = null;
    message = reason;
  }

  function editorChanged() {
    observer?.takeRecords();
    invalidate('Text changed. Run the check again.');
  }

  $effect(() => {
    if (!page) return;
    const editor = page;
    const changes = new MutationObserver(editorChanged);
    observer = changes;
    changes.observe(editor, {subtree: true, childList: true, characterData: true});
    editor.addEventListener('input', editorChanged);
    editor.addEventListener('compositionstart', editorChanged);
    return () => {
      editorChanged();
      changes.disconnect();
      observer = null;
      editor.removeEventListener('input', editorChanged);
      editor.removeEventListener('compositionstart', editorChanged);
    };
  });

  $effect(() => {
    if (attempt && !current) invalidate('Text, source, or language changed. Run the check again.');
  });

  $effect(() => () => checker.invalidate());

  function live(candidate) {
    if (observer?.takeRecords().length) editorChanged();
    return attempt === candidate && current &&
      (!page || (page.isContentEditable && readTextCopy(page) === candidate.text));
  }

  async function check() {
    if (!text.trim() || (page && (!page.isContentEditable || readTextCopy(page) !== text))) return;
    if (observer?.takeRecords().length) editorChanged();
    const candidate = {text, page, language, scope};
    attempt = candidate;
    results = null;
    message = 'Checking with the configured proofreading service…';
    try {
      const matches = await checker.check(candidate.text, candidate.language);
      if (!matches || !live(candidate)) return;
      results = matches;
      message = matches.length ? `${matches.length} ${matches.length === 1 ? 'issue' : 'issues'} found.` :
        'No issues found by LanguageTool.';
    } catch (error) {
      if (live(candidate)) message = error instanceof LanguageCheckError ? error.message : serviceUnavailable;
    }
  }

  async function apply(issue, replacement) {
    const candidate = attempt;
    if (!candidate || !live(candidate) || previewing || !results?.includes(issue) ||
        !issue.replacements.includes(replacement)) return;
    const {start, end, original} = issue;
    if (onreplace) {
      // Source-bound callers own target validation, preview, and acceptance.
      previewing = true;
      message = 'Preparing correction preview…';
      try {
        const prepared = await onreplace({offset: start, length: end - start, original, replacement});
        if (live(candidate)) message = prepared ? 'Correction sent to preview.' :
          'Could not preview that suggestion safely.';
      } catch {
        if (live(candidate)) message = 'Could not preview that suggestion safely.';
      } finally {
        previewing = false;
      }
      return;
    }
    if (!replaceProofreadMatch({page, text: candidate.text, start, end, original, replacement}, () => live(candidate))) {
      if (live(candidate)) message = 'Could not apply that suggestion safely.';
      return;
    }
    invalidate('');
    message = 'Suggestion applied. Use Undo to revert, or Check current text again.';
  }
</script>

<details data-proofread>
  <summary>Proofread text</summary>
  <p>Check {page ? 'the text-copy page' : 'the current passage'} for spelling and grammar.
    The editor sends the text to the configured proofreading service only when you choose Check current text.</p>
  <label for={`${instance}-language`}>Proofreading language</label>
  <select id={`${instance}-language`} data-proofread-language bind:value={language}>
    {#each languages as [code, label]}
      <option value={code}>{label}</option>
    {/each}
  </select>
  <button data-proofread-check type="button" disabled={!text.trim()} onclick={check}>Check current text</button>
  <p data-proofread-status role="status">{message}</p>
  {#if current && results?.length}
    <ol data-proofread-results>
      {#each results as issue}
        <li>
          <strong>{issue.message}</strong>
          <p class="context">{issue.before}<mark>{issue.original || '▏'}</mark>{issue.after}</p>
          {#if issue.replacements.length}
            <ul class="suggestions" aria-label="Suggestions">
              {#each issue.replacements as replacement}
                <li>
                  {#if page || onreplace}
                    <button type="button" disabled={previewing} onclick={() => apply(issue, replacement)}>
                      {onreplace ? 'Preview correction' : 'Apply correction'}: {replacement || 'remove marked text'}
                    </button>
                  {:else}
                    {replacement || 'Remove marked text'}
                  {/if}
                </li>
              {/each}
            </ul>
          {:else}
            <p>No replacement suggested.</p>
          {/if}
        </li>
      {/each}
    </ol>
  {/if}
</details>

<style>
  details { margin:.45rem 0; color:var(--muted); font-size:.9rem }
  summary, button { cursor:pointer }
  .context { white-space:pre-wrap; overflow-wrap:anywhere }
  .suggestions { display:flex; flex-wrap:wrap; gap:.35rem; list-style:none; padding:0 }
  .suggestions button { max-width:100%; white-space:pre-wrap; overflow-wrap:anywhere }
</style>
