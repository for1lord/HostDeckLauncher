<script lang="ts">
  import { tick } from 'svelte';
  import { consoleCompletions, consoleText, type CommandWord } from '../lib/serverCommands';

  interface Props { running: boolean; core: string; discovered?: CommandWord[]; onSend: (command: string) => Promise<boolean> }
  let { running, core, discovered = [], onSend }: Props = $props();
  const listId = 'server-command-options';
  let text = $state(''), caret = $state(0), selected = $state(0);
  let focused = $state(false), dismissed = $state(false), sending = $state(false);
  let input: HTMLInputElement;
  let list = $state<HTMLDivElement>();
  let history: string[] = [], historyIndex = -1, historyDraft = '';
  let result = $derived(consoleCompletions(text, caret, core, discovered));
  let open = $derived(running && focused && !dismissed && !!(result.items.length || result.usage));
  let active = $derived(Math.min(selected, result.items.length - 1));

  // Scroll the options, not the console or the surrounding compact layout.
  $effect(() => {
    if (!open || !list || !result.items[active]) return;
    const row = list.children[active] as HTMLElement | undefined;
    if (!row) return;
    // Leave a small inset: scrollTop and offsetHeight round differently at zoom.
    const top = row.offsetTop - 2;
    const bottom = row.offsetTop + row.offsetHeight + 2;
    if (top < list.scrollTop) list.scrollTop = top;
    else if (bottom > list.scrollTop + list.clientHeight) list.scrollTop = bottom - list.clientHeight;
  });

  function readCaret() {
    const pos = input.selectionStart === input.selectionEnd ? input.selectionStart ?? text.length : -1;
    if (caret !== pos) { caret = pos; selected = 0; }
  }

  function edit() {
    text = input.value;
    readCaret(); selected = 0; dismissed = false; historyIndex = -1;
  }

  async function insert(value: string, pos: number, showHints: boolean) {
    text = value; caret = pos; selected = 0; dismissed = !showHints;
    await tick();
    if (!input?.isConnected || !running || text !== value) return;
    input.focus(); input.setSelectionRange(pos, pos);
  }

  export function prefill(value: string) {
    if (!running) return;
    historyIndex = -1;
    void insert(value, value.length, true);
  }

  function accept(item: CommandWord) {
    if (!open || !running) return;
    const left = text.slice(0, result.from) + item.word;
    const rest = text.slice(result.to);
    // Move into the next argument only for words that can take one. Any
    // existing separator and everything after it belong to the user's draft.
    const next = item.args ? left + (rest || ' ') : left + rest;
    const pos = item.args ? left.length + 1 : left.length;
    historyIndex = -1;
    void insert(next, pos, !!item.args && !rest.trim());
  }

  function keys(e: KeyboardEvent) {
    if (e.isComposing || e.ctrlKey || e.altKey || e.metaKey || e.shiftKey) return;
    if (open && e.key === 'Escape') { e.preventDefault(); dismissed = true; return; }
    if (open && active >= 0) {
      if (e.key === 'Tab') { e.preventDefault(); accept(result.items[active]); return; }
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        selected = (active + (e.key === 'ArrowDown' ? 1 : -1) + result.items.length) % result.items.length;
        return;
      }
    }
    if (!history.length || (e.key !== 'ArrowUp' && e.key !== 'ArrowDown')) return;
    if (historyIndex < 0 && e.key === 'ArrowDown') return;
    e.preventDefault();
    if (historyIndex < 0) { historyDraft = text; historyIndex = history.length; }
    historyIndex += e.key === 'ArrowUp' ? -1 : 1;
    historyIndex = historyIndex >= history.length ? -1 : Math.max(0, historyIndex);
    const value = historyIndex < 0 ? historyDraft : history[historyIndex];
    void insert(value, value.length, false);
  }

  async function submit() {
    const draft = text, command = consoleText(draft);
    if (!command || !running || sending) return;
    sending = true;
    try {
      if (await onSend(command)) {
        const entry = draft.trim();
        history = [...history.filter(previous => previous !== entry), entry].slice(-40);
        historyIndex = -1;
        if (text === draft) { text = ''; caret = 0; dismissed = true; }
      }
    } finally { sending = false; }
  }
</script>

<div class="command-line">
  {#if open}
    <div class="suggestions">
      <div class="suggestion-head">
        <b>{result.usage ? 'Формат' : 'Команды'}</b>
        {#if result.usage}<code id="server-command-usage">{result.usage}</code>{/if}
        {#if result.items.length}<small>↑↓ выбор · Tab вставить · Enter отправить</small>{/if}
      </div>
      {#if result.items.length}
        <div id={listId} role="listbox" aria-label="Подсказки команд" class="suggestion-list" bind:this={list}>
          {#each result.items as item, i (item.word)}
            <button type="button" role="option" tabindex="-1" id={`${listId}-${i}`} aria-selected={i === active}
              onmousedown={(e) => e.preventDefault()} onclick={() => accept(item)}>
              <code><b>{item.word.slice(0, result.prefix.length)}</b>{item.word.slice(result.prefix.length)}</code>
              <span>{item.description}</span>
            </button>
          {/each}
        </div>
      {/if}
    </div>
  {/if}
  <form class="console-input" onsubmit={(e) => { e.preventDefault(); void submit(); }}>
    <span aria-hidden="true">&gt;</span>
    <input bind:this={input} role="combobox" aria-label="Команда сервера" aria-autocomplete="list"
      aria-expanded={open && active >= 0} aria-controls={open && active >= 0 ? listId : undefined}
      aria-describedby={open && result.usage ? 'server-command-usage' : undefined}
      aria-activedescendant={open && active >= 0 ? `${listId}-${active}` : undefined}
      autocomplete="off" spellcheck="false" disabled={!running} value={text}
      placeholder={running ? 'Команда или / для списка · Enter — отправить' : 'Сервер остановлен — запустите сервер для отправки команд'}
      onfocus={() => { focused = true; dismissed = false; readCaret(); }} onblur={() => (focused = false)}
      oninput={edit} onclick={readCaret} onselect={readCaret} onkeyup={readCaret} onkeydown={keys} />
    <button type="submit" class="btn-primary" disabled={!running || !consoleText(text) || sending}>Отправить</button>
  </form>
</div>

<style>
  .command-line { position: relative; flex: none; }
  .console-input button { height: 30px; margin: 4px 6px; padding: 0 12px; font-size: 11.5px; }
  .suggestions { position: absolute; bottom: calc(100% + 3px); left: 6px; right: 6px; z-index: 2; max-width: 540px; max-height: min(244px, 35vh); display: flex; flex-direction: column; overflow: hidden; border: 1px solid var(--border-strong); border-radius: 10px; background: var(--bg-card2); box-shadow: 0 6px 18px #0006; }
  .suggestion-head { flex: none; display: flex; align-items: baseline; flex-wrap: wrap; gap: var(--space-1) 10px; padding: 6px 10px; color: var(--text-secondary); font-size: 11px; }
  .suggestion-head b { color: var(--accent-primary); text-transform: uppercase; letter-spacing: .05em; font-size: 11px; }
  .suggestion-head code { overflow-wrap: anywhere; }
  .suggestion-head small { margin-left: auto; font-size: 11px; }
  .suggestion-list { position: relative; min-height: 0; padding-block: 2px; overflow-y: auto; overscroll-behavior: contain; border-top: 1px solid var(--border-subtle); }
  [role='option'] { display: grid; grid-template-columns: minmax(0, 2fr) minmax(0, 3fr); align-items: baseline; gap: 10px; width: 100%; padding: 5px 10px; background: none; border: 0; border-left: 2px solid transparent; color: var(--text-primary); text-align: left; }
  [role='option']:hover { background: var(--bg-hover); }
  [role='option'][aria-selected='true'] { border-left-color: var(--accent-primary); background: var(--bg-elevated); }
  [role='option'] code { font: 600 12px var(--mono); overflow-wrap: anywhere; }
  [role='option'][aria-selected='true'] code, [role='option'] code b { color: var(--accent-primary); }
  [role='option'] span { color: var(--text-secondary); font-size: 11px; }
</style>
