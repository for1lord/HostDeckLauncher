<script lang="ts">
  import { unfinished, type CatalogDownload, type CatalogDownloads } from '../lib/catalogDownloads.svelte';
  import { ICONS } from '../lib/icons';

  let { downloads }: { downloads: CatalogDownloads } = $props();

  const number = new Intl.NumberFormat('ru-RU', { maximumFractionDigits: 1 });
  function bytes(n: number) {
    const units = ['Б', 'КиБ', 'МиБ', 'ГиБ'];
    let i = 0;
    while (n >= 1024 && i < units.length - 1) { n /= 1024; i++; }
    return `${number.format(n)} ${units[i]}`;
  }

  interface Status { label: string; detail?: string; amount?: string; percent?: number }
  function describe({ state }: CatalogDownload): Status {
    if (state.kind === 'queued') return { label: 'В очереди' };
    if (state.kind !== 'active') {
      const labels = { installed: 'Установлено', warning: 'С предупреждениями', error: 'Ошибка' };
      return { label: labels[state.kind], detail: state.detail };
    }
    const t = state.transfer;
    if (!t) return { label: 'Подготовка' };
    switch (t.kind) {
      case 'staging': return { label: 'Чтение файла', detail: t.file, amount: `${bytes(t.copied)} из ${bytes(t.total)}`,
        percent: t.total ? Math.floor(t.copied / t.total * 100) : undefined };
      case 'dependency': return { label: 'Подбор зависимости', detail: t.project };
      case 'serverSetup': return { label: 'Укажите версию и загрузчик сервера' };
      case 'importing': return { label: 'Установка сборки' };
      case 'packFiles': return { label: 'Установка сборки', detail: `Обработано файлов: ${t.processed} из ${t.total}`,
        percent: t.total > 0 ? Math.floor(t.processed / t.total * 100) : undefined };
      case 'file':
        if (t.stage === 'downloading') {
          const file = { label: 'Скачивание', detail: t.file };
          if (!t.total) return { ...file, amount: `Получено: ${bytes(t.received)}` };
          return { ...file, amount: `${bytes(t.received)} из ${bytes(t.total)}`,
            percent: Math.min(100, Math.floor(t.received / t.total * 100)) };
        }
        return { label: t.stage === 'checking' ? 'Проверка файла' : 'Сохранение файла', detail: t.file };
    }
  }
</script>

<section class="downloads" aria-labelledby="catalog-downloads-title">
  <div class="heading">
    <h3 id="catalog-downloads-title"><span aria-hidden="true">{@html ICONS.download}</span> Загрузки</h3>
    {#if downloads.entries.some(entry => !unfinished(entry))}
      <button type="button" class="clear" aria-label="Очистить завершённые загрузки" onclick={() => downloads.clearFinished()}>Очистить</button>
    {/if}
  </div>
  {#if !downloads.entries.length}
    <p class="idle">Загрузок пока нет</p>
  {:else}
    <ol>
      {#each downloads.entries as entry (entry.id)}
        {@const status = describe(entry)}
        <li data-state={entry.state.kind}>
          <strong>{entry.title}{entry.version ? ` · ${entry.version}` : ''}</strong>
          <div class="meta">{entry.source === 'local' ? 'Локальный файл' : entry.source === 'curseforge' ? 'CurseForge' : 'Modrinth'} · {entry.destination}</div>
          <div class="status"><span aria-live="polite">{status.label}</span>
            {#if entry.state.kind === 'queued'}
              <button type="button" class="clear" aria-label={`Убрать из очереди: ${entry.title}`} onclick={() => downloads.cancelWaiting(entry.id)}>Убрать</button>
            {/if}
            {#if status.percent !== undefined}<span class="tnum">{status.percent}%</span>{/if}
          </div>
          {#if status.percent !== undefined}
            <progress value={status.percent} max="100" aria-label={`${status.label}: ${status.detail}`}></progress>
          {/if}
          {#if status.amount}<div class="meta">{status.amount}</div>{/if}
          {#if status.detail}<div class="detail">{status.detail}</div>{/if}
        </li>
      {/each}
    </ol>
  {/if}
</section>

<style>
  .downloads { display: flex; flex-direction: column; gap: 8px; min-height: 78px; padding-top: 12px; border-top: 1px solid var(--border-subtle); }
  .heading, .status { display: flex; align-items: center; justify-content: space-between; gap: 6px; }
  .heading h3 { margin: 0; color: var(--text-secondary); gap: 6px; }
  .heading h3 span { display: inline-flex; }
  .clear { background: transparent; border: 0; border-radius: 4px; padding: 3px 4px; font-size: 11px; color: var(--text-secondary); }
  .clear:hover { background: var(--bg-hover); color: var(--text-primary); }
  .idle { border: 1px dashed var(--border-strong); border-radius: var(--radius-md); padding: 12px; color: var(--text-secondary); font-size: 12px; }
  ol { list-style: none; display: grid; align-content: start; gap: 7px; overflow-y: auto; }
  li { padding: 9px 10px; background: var(--bg-input); border: 1px solid var(--border-subtle); border-radius: var(--radius-md); min-width: 0; overflow-wrap: anywhere; }
  strong { color: var(--text-primary); }
  .meta, .detail { font-size: 11px; }
  .meta { color: var(--text-secondary); }
  .status { margin-top: 6px; font-size: 12px; font-weight: 700; color: var(--accent-primary); }
  [data-state='installed'] .status { color: var(--semantic-success); }
  [data-state='error'] .status { color: var(--semantic-danger); }
  progress { display: block; width: 100%; height: 6px; margin: 5px 0; accent-color: var(--accent-primary); }
  @media (max-width: 760px), (max-height: 480px) { ol { max-height: 42vh; } }
</style>
