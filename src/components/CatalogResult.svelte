<script lang="ts">
  import { categoryTitle, type CatalogLayout } from '../lib/catalogBrowse';
  import { ICONS } from '../lib/icons';
  import type { CatalogHit } from '../lib/types';

  interface Props {
    hit: CatalogHit;
    layout: CatalogLayout;
    isPack: boolean;
    installed: boolean;
    installing: boolean;
    downloading: boolean;
    loadingInstalled: boolean;
    installHint: string;
    onInstall: () => void;
    onVersions: () => void;
  }
  let { hit, layout, isPack, installed, installing, downloading, loadingInstalled, installHint, onInstall, onVersions }: Props = $props();
  const count = new Intl.NumberFormat('ru-RU', { notation: 'compact', maximumFractionDigits: 1 });
  const supported = (side: string) => side === 'required' || side === 'optional';
  let environment = $derived(supported(hit.clientSide) ? (supported(hit.serverSide) ? 'Клиент и сервер' : 'Клиент')
    : supported(hit.serverSide) ? 'Сервер' : '');
  let tags = $derived(hit.categories.map(categoryTitle));
</script>

<article class="mod-card" class:row={layout === 'list'} aria-label={hit.title}>
  <div class="mod-ico-letter" aria-hidden="true">
    {#if hit.iconUrl}
      {#key hit.iconUrl}
        <img class="mod-ico" src={hit.iconUrl} alt="" loading="lazy" onerror={(e) => e.currentTarget.setAttribute('hidden', '')} />
      {/key}
    {/if}
    <span>{hit.title.slice(0, 1).toUpperCase()}</span>
  </div>
  <header>
    <h3 class="mod-title">{hit.title}</h3>
    <div class="byline">
      {#if hit.author}<span>{hit.author}</span>{/if}
      <span class="downloads" title={`Загрузки: ${hit.downloads.toLocaleString('ru-RU')}`}>
        {@html ICONS.download} {count.format(hit.downloads)}
      </span>
      {#if environment}<span title={`client: ${hit.clientSide} · server: ${hit.serverSide}`}>{environment}</span>{/if}
    </div>
  </header>
  {#if hit.description}<p class="mod-desc">{hit.description}</p>{/if}
  {#if tags.length}
    <div class="tags">
      {#each tags.slice(0, 5) as tag}<span>{tag}</span>{/each}
      {#if tags.length > 5}<span title={tags.slice(5).join(' · ')}>+{tags.length - 5}</span>{/if}
    </div>
  {/if}
  <div class="actions">
    <button type="button" class={installed ? 'btn-secondary installed' : 'btn-primary'}
      disabled={installing || loadingInstalled || installed || Boolean(installHint)} title={installHint || undefined} onclick={onInstall}>
      {@html ICONS.download}
      {downloading ? 'Загрузка...' : isPack ? 'Скачать сборку' : installed ? 'Установлен' : 'Установить'}
    </button>
    <button type="button" class="btn-secondary mini" disabled={installing} onclick={onVersions}>Версии</button>
  </div>
</article>

<style>
  .mod-card { display: grid; grid-template-columns: auto minmax(0, 1fr); grid-template-areas: 'icon head' 'desc desc' 'tags tags' 'actions actions'; grid-template-rows: auto auto 1fr auto; gap: 7px 11px; align-items: start; }
  .mod-ico-letter { grid-area: icon; }
  header { grid-area: head; min-width: 0; align-self: center; }
  header h3 { display: block; margin: 0; }
  .byline { display: flex; align-items: center; flex-wrap: wrap; gap: 3px 12px; margin-top: 3px; font-size: 11px; color: var(--text-secondary); }
  .downloads { display: inline-flex; align-items: center; gap: 4px; color: var(--text-muted); font-variant-numeric: tabular-nums; }
  .downloads :global(svg) { width: 12px; height: 12px; }
  .mod-desc { grid-area: desc; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 3; line-clamp: 3; overflow: hidden; }
  .tags { grid-area: tags; display: flex; flex-wrap: wrap; gap: 3px 5px; }
  .tags span { font-size: 10.5px; padding: 1px 6px; color: var(--text-secondary); background: var(--bg-elevated); border: 1px solid var(--border-subtle); border-radius: 5px; }
  .actions { grid-area: actions; align-self: end; display: flex; flex-wrap: wrap; gap: 5px; }
  .actions button { height: 30px; font-size: 11.5px; }
  .installed { color: var(--semantic-success); }
  .row { grid-template-columns: auto minmax(0, 1fr) auto; grid-template-areas: 'icon head actions' 'icon desc actions' 'icon tags actions'; grid-template-rows: auto; gap: 4px 12px; }
  .row .actions { align-self: center; flex-direction: column; }
  @container (max-width: 425px) {
    .row { grid-template-columns: auto minmax(0, 1fr); grid-template-areas: 'icon head' 'desc desc' 'tags tags' 'actions actions'; }
    .row .actions { flex-direction: row; }
  }
</style>
