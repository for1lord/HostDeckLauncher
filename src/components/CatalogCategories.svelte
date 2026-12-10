<script lang="ts">
  import { categoryTitle } from '../lib/catalogBrowse';
  import type { CatalogCategory } from '../lib/types';

  interface Props {
    categories: CatalogCategory[];
    selected: CatalogCategory | null;
    loading: boolean;
    error: string;
    onSelect: (category: CatalogCategory | null) => void;
    onRetry: () => void;
  }
  let { categories, selected, loading, error, onSelect, onRetry }: Props = $props();
  let filter = $state('');
  const collator = new Intl.Collator('ru', { numeric: true, sensitivity: 'base' });
  let groups = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    const buckets = new Map<string, CatalogCategory[]>();
    for (const topic of categories) {
      const name = categoryTitle(topic.name);
      const group = topic.group && topic.group !== 'categories' ? categoryTitle(topic.group) : '';
      if (q && !`${name} ${topic.name} ${group} ${topic.group ?? ''}`.toLowerCase().includes(q)) continue;
      const bucket = buckets.get(group) ?? [];
      bucket.push(topic);
      buckets.set(group, bucket);
    }
    return [...buckets.entries()].sort(([a], [b]) => collator.compare(a, b)).map(([group, items]) => ({
      group, items: items.sort((a, b) => collator.compare(categoryTitle(a.name), categoryTitle(b.name))),
    }));
  });
</script>

<div class="picker">
  <h3>Категории {#if categories.length}<span>{categories.length}</span>{/if}</h3>
  {#if categories.length}
    <input type="search" class="inp" aria-label="Найти категорию" placeholder="Найти категорию…" bind:value={filter} />
  {/if}
  <button type="button" class="topic all" aria-pressed={!selected} onclick={() => onSelect(null)}>Все категории</button>
  <div class="topics" aria-busy={loading}>
    {#if loading}
      <p class="hint">Загрузка категорий…</p>
    {:else if error}
      <p class="hint" role="alert">Не удалось загрузить категории: {error}</p>
      <button type="button" class="btn-secondary mini" onclick={onRetry}>Повторить загрузку категорий</button>
    {:else if !categories.length}
      <p class="hint">Источник не вернул категорий для этого раздела.</p>
    {:else if !groups.length}
      <p class="hint">Категория не найдена. Попробуйте другое название.</p>
    {:else}
      {#each groups as { group, items } (group)}
        {#if group}<h4>{group}</h4>{/if}
        {#each items as topic (topic.id)}
          <button type="button" class="topic" data-tip={topic.name} aria-pressed={selected?.id === topic.id}
            onclick={() => onSelect(topic)}>{categoryTitle(topic.name)}</button>
        {/each}
      {/each}
    {/if}
  </div>
</div>

<style>
  .picker { display: flex; flex-direction: column; gap: 6px; min-height: 0; height: 100%; }
  .picker h3 { display: flex; justify-content: space-between; align-items: center; margin: 0 0 4px; font-size: 12px; color: var(--text-secondary); }
  h3 span { font: 11px var(--mono); }
  .inp { padding: 5px 9px; height: 30px; font-size: 12px; }
  .topics { min-height: 0; overflow-y: auto; overscroll-behavior: contain; padding: 2px; overflow-wrap: anywhere; }
  .topic { display: block; width: 100%; padding: 6px 9px; border-radius: 7px; border: 1px solid transparent; background: transparent; color: var(--text-secondary); text-align: left; font-size: 12px; overflow-wrap: anywhere; }
  .topic:hover { color: var(--text-primary); background: var(--bg-hover); }
  .topic[aria-pressed='true'] { color: var(--accent-primary); border-color: var(--border-strong); background: var(--bg-elevated); font-weight: 700; }
  .all { font-weight: 700; }
  h4 { padding: 10px 8px 4px; font-size: 10.5px; color: var(--text-muted); }
  .hint { padding: 6px 2px; }
</style>
