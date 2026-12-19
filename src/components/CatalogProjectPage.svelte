<script lang="ts">
  import { onMount, type Snippet } from 'svelte';
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import type { CatalogDescriptionRef } from '../lib/types';

  interface Props {
    project: { title: string; iconUrl?: string | null; author?: string; description?: string };
    reference: CatalogDescriptionRef | null;
    typeLabel: string;
    backLabel?: string;
    destination: string;
    installHint?: string;
    onCopy: (event: MouseEvent) => void;
    onBack: () => void;
    onToast: (msg: string, kind: 'err') => void;
    children: Snippet;
  }
  let { project, reference, typeLabel, backLabel = 'Назад к результатам', destination, installHint, onCopy, onBack, onToast, children }: Props = $props();
  let back: HTMLButtonElement;
  onMount(() => back.focus({ preventScroll: true }));

  type Description = { kind: 'loading' | 'empty' | 'unmatched' } | { kind: 'ready'; fragment: DocumentFragment } | { kind: 'error'; message: string };
  let description = $state.raw<Description>({ kind: 'loading' });
  let attempt = $state(0);
  async function openAuthorLink(url: string) {
    try { await api.openExternalTarget(url); }
    catch (e) { onToast(`Не удалось открыть ссылку: ${e}`, 'err'); }
  }
  $effect(() => {
    const ref = reference;
    void attempt;
    if (!ref) { description = { kind: 'unmatched' }; return; }
    let current = true;
    description = { kind: 'loading' };
    Promise.all([api.getCatalogDescription(ref), import('../lib/catalogDescription')])
      .then(([body, { descriptionContent }]) => {
        if (!current) return;
        if (body === null) { description = { kind: 'unmatched' }; return; }
        const fragment = descriptionContent(ref.source, body, openAuthorLink);
        description = fragment ? { kind: 'ready', fragment } : { kind: 'empty' };
      }).catch(e => { if (current) description = { kind: 'error', message: String(e) }; });
    return () => { current = false; };
  });

  // With a hash, the provider is only known after an exact match.
  let provider = $derived(reference && ('projectId' in reference || description.kind === 'ready' || description.kind === 'empty')
    ? (reference.source === 'modrinth' ? 'Modrinth' : 'CurseForge') : null);

  function insertDescription(node: HTMLDivElement, fragment: DocumentFragment) {
    node.replaceChildren(fragment);
    return { update: (next: DocumentFragment) => node.replaceChildren(next) };
  }
</script>

<section class="view-host project-page" aria-label={`Страница проекта: ${project.title}`}>
  <div class="page-bar">
    <button type="button" class="btn-secondary mini" bind:this={back} onclick={onBack}>{@html ICONS.chevLeft} {backLabel}</button>
    <span>{provider ? `${provider} · ` : ''}{typeLabel}</span>
  </div>
  <div class="reader">
    <article class="sheet">
      <header class="hero">
        <div class="mod-ico-letter" aria-hidden="true">
          {#if project.iconUrl}<img class="mod-ico" src={project.iconUrl} alt="" onerror={e => e.currentTarget.setAttribute('hidden', '')} />{/if}
          <span>{project.title.slice(0, 1).toUpperCase()}</span>
        </div>
        <div class="identity"><h1 data-tip="ПКМ — скопировать ссылку на проект" oncontextmenu={onCopy}>{project.title}</h1>{#if project.author}<p>{project.author}</p>{/if}</div>
        <div class="install">
          <div class="actions">{@render children()}</div>
          {#if installHint || destination}<span>{installHint || destination}</span>{/if}
        </div>
        {#if project.description}<p class="summary">{project.description}</p>{/if}
      </header>
      <section class="description" aria-label="Описание проекта" aria-busy={description.kind === 'loading'}>
        {#if description.kind === 'loading'}
          <p class="hint" role="status">Загрузка описания…</p>
        {:else if description.kind === 'error'}
          <p role="alert">Не удалось загрузить описание: {description.message}</p>
          <button type="button" class="btn-secondary mini retry" onclick={() => attempt++}>Повторить</button>
        {:else if description.kind === 'ready'}
          <div class="prose" use:insertDescription={description.fragment}></div>
        {:else if description.kind === 'unmatched'}
          <p class="hint">Для этого файла не найден проект в каталоге. Подробное описание недоступно.</p>
        {:else}
          <p class="hint">Автор пока не добавил подробное описание.</p>
        {/if}
      </section>
    </article>
  </div>
</section>

<style>
  .project-page, .reader { min-width: 0; }
  .page-bar, .hero, .actions { display: flex; align-items: center; flex-wrap: wrap; gap: var(--space-2) 12px; }
  .page-bar { flex: none; }
  .page-bar span, .identity p, .install span { color: var(--text-secondary); font-size: 12px; }
  .reader { flex: 1; min-height: 0; overflow: auto; scrollbar-gutter: stable; }
  .sheet { max-width: 1024px; margin: 0 auto; background: var(--bg-surface); border: 1px solid var(--border-subtle); border-radius: var(--radius-lg); overflow-wrap: anywhere; }
  .hero, .description { padding: clamp(16px, 2.4vw, 30px); }
  .hero { gap: 10px 15px; border-bottom: 1px solid var(--border-subtle); }
  .mod-ico-letter { width: 56px; height: 56px; font-size: 22px; }
  .identity { flex: 1 1 160px; min-width: 0; }
  h1 { color: var(--text-primary); font-size: clamp(19px, 2.3vw, 27px); line-height: 1.2; }
  .identity p { margin-top: 3px; }
  .install { max-width: 100%; }
  .install span { display: block; margin-top: 4px; font-size: 11px; }
  .actions { gap: 6px; }
  .summary { flex: 1 0 100%; font-size: 13px; color: var(--text-secondary); }
  .description { min-width: 0; }
  .retry { margin-top: 8px; }
  .prose { max-width: 90ch; margin-inline: auto; font-size: 14px; line-height: 1.65; }
  .prose :global(:is(h1, h2, h3, h4, h5, h6)) { color: var(--text-primary); line-height: 1.25; margin: 1.15em 0 .45em; }
  .prose :global(:first-child) { margin-top: 0; }
  .prose :global(:is(p, pre, blockquote, table, ul, ol, details, figure)) { margin-bottom: .8em; }
  .prose :global(:is(ul, ol, dd)) { padding-inline-start: 1.6em; }
  .prose :global(img) { max-width: 100%; height: auto; vertical-align: middle; }
  .prose :global(blockquote) { border-left: 3px solid var(--border-strong); padding-left: 1em; color: var(--text-secondary); }
  .prose :global(:is(code, kbd, pre)) { background: var(--bg-input); border-radius: 4px; font: .92em var(--mono); }
  .prose :global(pre) { padding: 12px; overflow-x: auto; }
  .prose :global(table) { display: block; overflow-x: auto; border-collapse: collapse; }
  .prose :global(:is(th, td)) { border: 1px solid var(--border-strong); padding: 4px 8px; }
  .prose :global(hr) { border: none; border-top: 1px solid var(--border-strong); margin-block: 1em; }
  .prose :global(button) { max-width: 100%; background: none; border: 0; color: var(--semantic-info); text-decoration: underline; overflow-wrap: anywhere; }
</style>
