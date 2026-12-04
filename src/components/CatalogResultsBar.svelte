<script lang="ts">
  import { pageLinks, type CatalogLayout } from '../lib/catalogBrowse';
  import { ICONS } from '../lib/icons';

  interface Props {
    theme: string;
    expanded: boolean;
    inlinePicker: boolean;
    onCategories: () => void;
    total: number | null;
    page: number;
    pages: number;
    pageSize: number;
    limited: boolean;
    layout: CatalogLayout;
    onPage: (page: number) => void;
    onSize: (size: number) => void;
    onLayout: (layout: CatalogLayout) => void;
  }
  let { theme, expanded, inlinePicker, onCategories, total, page, pages, pageSize, limited, layout, onPage, onSize, onLayout }: Props = $props();
  let numbers = $derived(pageLinks(page, pages));
</script>

<div class="results-bar">
  <button type="button" class="btn-secondary mini trigger" aria-expanded={expanded}
    aria-haspopup={inlinePicker ? undefined : 'dialog'} onclick={onCategories}>
    {@html ICONS.sliders} <span>Категории{theme ? `: ${theme}` : ''}</span>
  </button>
  <span class="total" aria-live="polite">Найдено проектов: <b class="tnum">{total?.toLocaleString('ru-RU') ?? '—'}</b></span>

  {#if pages > 1}
    <nav aria-label="Страницы каталога" class="pages">
      <button type="button" aria-label="Назад" title="Предыдущая страница" disabled={page === 1} onclick={() => onPage(page - 1)}>{@html ICONS.chevLeft}</button>
      {#each numbers as n, i (n)}
        {#if i && n > numbers[i - 1] + 1}<span aria-hidden="true">…</span>{/if}
        <button type="button" class="tnum" aria-label={`Страница ${n}`} aria-current={n === page ? 'page' : undefined} onclick={() => onPage(n)}>{n}</button>
      {/each}
      <button type="button" aria-label="Вперёд" title="Следующая страница" disabled={page === pages} onclick={() => onPage(page + 1)}>{@html ICONS.chevRight}</button>
    </nav>
  {/if}

  <div class="display-options">
    <label>На странице <select class="inp" aria-label="Проектов на странице" value={pageSize} onchange={(e) => onSize(Number(e.currentTarget.value))}>
      {#each [12, 24, 48] as size}<option value={size}>{size}</option>{/each}
    </select></label>
    <div class="seg" role="group" aria-label="Вид результатов">
      <button type="button" aria-pressed={layout === 'list'} class:active={layout === 'list'} onclick={() => onLayout('list')}>Список</button>
      <button type="button" aria-pressed={layout === 'grid'} class:active={layout === 'grid'} onclick={() => onLayout('grid')}>Плитки</button>
    </div>
  </div>
  {#if limited}<span class="limit">CurseForge показывает первые 10 000 проектов. Уточните поиск, чтобы увидеть остальные.</span>{/if}
</div>

<style>
  .results-bar, .display-options, label, .pages { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 10px; }
  .results-bar { color: var(--text-secondary); font-size: 12px; }
  .trigger { max-width: min(100%, 260px); }
  .trigger span { overflow: hidden; text-overflow: ellipsis; }
  .trigger :global(svg) { width: 15px; height: 15px; flex-shrink: 0; }
  .total b { color: var(--text-primary); }
  .display-options { margin-inline-start: auto; }
  label { gap: 5px; font-size: 11px; }
  select.inp { width: auto; height: 30px; padding: 3px 7px; }
  .seg { flex-wrap: nowrap; }
  .seg button { padding: 3px 8px; }
  .pages { gap: 2px; }
  .pages button { display: grid; place-items: center; min-width: 26px; height: 28px; padding: 0 4px; border-radius: 6px; border: 1px solid transparent; background: transparent; color: var(--text-secondary); font-size: 12px; }
  .pages button:hover:not(:disabled) { color: var(--text-primary); background: var(--bg-hover); }
  .pages button[aria-current] { color: var(--accent-primary); border-color: var(--border-strong); background: var(--bg-elevated); font-weight: 800; }
  .pages button:disabled { opacity: .4; }
  .limit { flex-basis: 100%; color: var(--text-muted); font-size: 11px; }
</style>
