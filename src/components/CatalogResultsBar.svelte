<script lang="ts">
  import { pageLinks, type CatalogLayout } from '../lib/catalogBrowse';
  import { ICONS } from '../lib/icons';

  interface Props {
    page: number;
    pages: number;
    pageSize: number;
    limited: boolean;
    layout: CatalogLayout;
    total: number | null;
    searching: boolean;
    destination: string;
    filters: string[];
    canReset: boolean;
    onReset: () => void;
    onPage: (page: number) => void;
    onSize: (size: number) => void;
    onLayout: (layout: CatalogLayout) => void;
  }
  let {
    page, pages, pageSize, limited, layout, total, searching, destination, filters, canReset, onReset,
    onPage, onSize, onLayout,
  }: Props = $props();
  const number = new Intl.NumberFormat('ru-RU');
  let numbers = $derived(pageLinks(page, pages));
</script>

<div class="results-bar">
  <div class="context">
    {#if total !== null}
      <span class="found" aria-live="polite">Найдено: <b class="tnum">{number.format(total)}</b></span>
    {:else if searching}
      <span class="found">Поиск…</span>
    {/if}
    {#if destination}
      <span class="destination" data-tip="Выбранная цель установки">Установка: {destination}</span>
    {/if}
    {#each filters as filter}
      <span class="filter-chip">{filter}</span>
    {/each}
    {#if canReset}
      <button type="button" class="reset" onclick={onReset} data-tip="Вернуть фильтры к параметрам цели">Сбросить фильтры</button>
    {/if}
  </div>

  <div class="controls">
    {#if pages > 1}
      <nav aria-label="Страницы каталога" class="pages">
        <button type="button" aria-label="Назад" data-tip="Предыдущая страница" disabled={page === 1} onclick={() => onPage(page - 1)}>{@html ICONS.chevLeft}</button>
        {#each numbers as n, i (n)}
          {#if i && n > numbers[i - 1] + 1}<span aria-hidden="true">…</span>{/if}
          <button type="button" class="tnum" aria-label={`Страница ${n}`} aria-current={n === page ? 'page' : undefined} onclick={() => onPage(n)}>{n}</button>
        {/each}
        <button type="button" aria-label="Вперёд" data-tip="Следующая страница" disabled={page === pages} onclick={() => onPage(page + 1)}>{@html ICONS.chevRight}</button>
      </nav>
    {/if}

    <div class="display-options">
      <label><select class="inp" aria-label="Проектов на странице" value={pageSize} onchange={(e) => onSize(Number(e.currentTarget.value))}>
        {#each [12, 24, 48] as size}<option value={size}>{size}</option>{/each}
      </select></label>
      <div class="seg" role="group" aria-label="Вид результатов">
        <button type="button" aria-pressed={layout === 'list'} class:active={layout === 'list'} onclick={() => onLayout('list')}>Список</button>
        <button type="button" aria-pressed={layout === 'grid'} class:active={layout === 'grid'} onclick={() => onLayout('grid')}>Плитки</button>
      </div>
    </div>
  </div>
  {#if limited}<span class="limit">CurseForge показывает первые 10 000 проектов. Уточните поиск, чтобы увидеть остальные.</span>{/if}
</div>

<style>
  .results-bar { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 12px; color: var(--text-secondary); font-size: 12px; }
  .context { flex: 1 1 300px; display: flex; flex-wrap: wrap; align-items: center; gap: 5px 7px; min-width: 0; }
  .controls, .display-options, label, .pages { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 10px; }
  .controls { margin-inline-start: auto; max-width: 100%; }
  .found { white-space: nowrap; }
  .found b { color: var(--text-primary); font-weight: 800; }
  .destination { color: var(--text-primary); font-weight: 700; overflow-wrap: anywhere; }
  .filter-chip { padding: 2px 7px; border: 1px solid var(--border-subtle); border-radius: 99px; background: var(--bg-elevated); color: var(--text-secondary); font-size: 11px; line-height: 1.35; overflow-wrap: anywhere; }
  .reset { border: 0; padding: 2px 4px; border-radius: 5px; background: transparent; color: var(--semantic-info); font-size: 11px; text-decoration: underline; }
  .reset:hover { color: var(--text-primary); background: var(--bg-hover); }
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
  @media (max-width: 760px), (max-height: 480px) {
    .destination { display: none; }
  }
</style>
