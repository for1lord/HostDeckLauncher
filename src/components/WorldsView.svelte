<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import ClientWorldDetails from './ClientWorldDetails.svelte';
  import ServerWorldDetails from './ServerWorldDetails.svelte';
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import type { Instance, ServerEntry, WorldInfo } from '../lib/types';

  interface Props {
    instances: Instance[];
    activeInstance: Instance | null;
    servers: ServerEntry[];
    onOpenServerSettings: (id: number) => void;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let { instances, activeInstance, servers, onOpenServerSettings, onToast }: Props = $props();

  const worldKey = (w: WorldInfo) => `${w.sourceKind}:${w.sourceId}:${w.folder}`;
  let detailsKey = $state<string | null>(null);
  let allWorlds = $state<WorldInfo[]>([]);
  let loading = $state(false);
  let loadError = $state('');
  let loadRequest = 0;
  let mounted = true;
  onDestroy(() => {
    mounted = false;
    ++loadRequest;
  });
  let sourceFilter = $state<'all' | 'instance' | 'server'>('all');
  let targetInstanceId = $state<string>('');

  $effect(() => {
    const insts = instances;
    const curId = activeInstance?.id;
    untrack(() => {
      if (!insts.some((i) => i.id === targetInstanceId)) {
        targetInstanceId = curId || insts[0]?.id || '';
      }
    });
  });

  // Shutdown can publish save files that weren't visible while running. Rescan
  // at the stopped/active boundary, not on every CPU tick or while stopping.
  let scanKey = $derived(JSON.stringify([
    instances.map((i) => [i.id, i.name]),
    servers.map((s) => [s.id, s.name, s.status === 'stopped']),
  ]));
  $effect(() => {
    void scanKey;
    untrack(() => reload());
  });

  async function reload() {
    if (!mounted) return;
    const request = ++loadRequest;
    loading = true;
    loadError = '';
    try {
      const list = await api.listAllWorlds();
      if (request === loadRequest) {
        allWorlds = list;
        if (!list.some((w) => worldKey(w) === detailsKey)) detailsKey = null;
      }
    } catch (err) {
      if (request === loadRequest) loadError = String(err);
    } finally {
      if (request === loadRequest) loading = false;
    }
  }

  let detailWorld = $derived(detailsKey ? allWorlds.find((w) => worldKey(w) === detailsKey) : null);
  let detailOwner = $derived(detailWorld ? servers.find((s) => s.id === Number(detailWorld.sourceId)) : null);
  let sourceProfile = $derived(detailWorld && detailWorld.sourceKind !== 'server' ? instances.find((i) => i.id === detailWorld.sourceId) : null);
  let clientCount = $derived(allWorlds.filter((w) => w.sourceKind !== 'server').length);
  let serverCount = $derived(allWorlds.filter((w) => w.sourceKind === 'server').length);

  let visibleWorlds = $derived.by(() => {
    if (sourceFilter === 'instance') return allWorlds.filter((w) => w.sourceKind !== 'server');
    if (sourceFilter === 'server') return allWorlds.filter((w) => w.sourceKind === 'server');
    return allWorlds;
  });

  let iconBusy = $state<string | null>(null);
  async function changeIcon(world: WorldInfo, reset = false) {
    if (iconBusy || !world.sourceKind || !world.sourceId) return;
    const key = worldKey(world);
    const kind = world.sourceKind, id = world.sourceId, folder = world.folder;
    iconBusy = key;
    try {
      const path = reset ? null : await api.pickWorldIcon();
      if (!reset && !path) return;
      await api.setWorldIcon(kind, id, folder, path);
      await reload();
      onToast(reset ? 'Иконка мира сброшена' : 'Иконка мира обновлена', 'ok');
    } catch (error) { onToast(String(error), 'err'); }
    finally { iconBusy = null; }
  }

  async function copySeed(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      onToast(`Сид скопирован: ${text}`, 'ok');
    } catch {
      onToast(text, 'info');
    }
  }

  async function openBackupsFolder() {
    try {
      await api.openWorldBackupsFolder();
    } catch (error) {
      onToast(String(error), 'err');
    }
  }
</script>

<div class="view-scroll">
  <div class="card" style="display:flex;align-items:center;justify-content:space-between;flex-wrap:wrap;gap:12px">
    <div>
      <h3 data-tip="Отображаются сохранения клиентских профилей и миры встроенных серверов (чтение NBT level.dat).">Менеджер миров (одиночные saves и миры серверов)</h3>
    </div>

    <div style="display:flex;gap:6px;flex-wrap:wrap">
      <button type="button" class="btn-secondary mini" onclick={() => void openBackupsFolder()}>Папка бэкапов</button>
      <button type="button" class="btn-secondary mini" disabled={loading} onclick={reload} aria-busy={loading}>
        {@html ICONS.sync}
        <span>{loading ? 'Поиск...' : 'Обновить'}</span>
      </button>
    </div>
  </div>

  <div class="seg" style="flex-shrink:0">
    <button type="button" aria-pressed={sourceFilter === 'all'} class:active={sourceFilter === 'all'} onclick={() => (sourceFilter = 'all')}>
      Все миры ({allWorlds.length})
    </button>
    <button type="button" aria-pressed={sourceFilter === 'instance'} class:active={sourceFilter === 'instance'} onclick={() => (sourceFilter = 'instance')}>
      Одиночные • Клиенты ({clientCount})
    </button>
    <button type="button" aria-pressed={sourceFilter === 'server'} class:active={sourceFilter === 'server'} onclick={() => (sourceFilter = 'server')}>
      Миры серверов ({serverCount})
    </button>
  </div>

  {#if loading && !allWorlds.length}
    <div class="empty">Сканирование папок миров (saves/ и миры серверов)...</div>
  {:else if loadError}
    <div class="empty" role="alert">Не удалось прочитать список миров: {loadError}</div>
  {:else if visibleWorlds.length === 0}
    <div class="empty">
      {#if sourceFilter === 'instance'}
        В папках saves клиентских инстансов пока нет одиночных миров. Создайте одиночный мир в игре или скопируйте мир с вашего сервера через «Подробнее → В одиночную».
      {:else if sourceFilter === 'server'}
        На встроенных серверах пока нет созданных миров. Запустите сервер хотя бы один раз, чтобы сгенерировалась папка world/.
      {:else}
        Пока не найдено ни одного сохранённого мира ни в клиентских профилях (saves/), ни на встроенных серверах (world/). Запустите сервер или создайте мир в Minecraft, затем нажмите «Обновить».
      {/if}
    </div>
  {:else}
    <div class="catalog-grid world-grid" aria-busy={loading}>
      {#each visibleWorlds as w (worldKey(w))}
        {@const isServer = w.sourceKind === 'server'}
        {@const source = isServer ? `Сервер: ${w.sourceName || '#' + w.sourceId}` : `Клиент: ${w.sourceName || w.sourceId}`}
        <article class="mod-card" aria-label={w.name}>
          <div class="world-byline">
            <span class="badge source-badge" class:on={isServer} class:off={!isServer} data-tip={source}>{source}</span>
            {#if w.lastPlayed}
              <span class="hint mono world-date">{new Date(w.lastPlayed).toLocaleDateString()}</span>
            {/if}
          </div>

          <div class="mod-top">
            <button type="button" class="mod-ico-letter world-icon" aria-label={`Выбрать иконку мира ${w.name}`}
              data-tip="Выбрать иконку мира" disabled={iconBusy !== null || !w.sourceKind || !w.sourceId}
              onclick={() => changeIcon(w)}>
              {#if w.iconBase64}
                <img class="mod-ico" src={w.iconBase64.startsWith('data:') ? w.iconBase64 : `data:image/png;base64,${w.iconBase64}`} alt="" />
              {:else}
                {w.name.slice(0, 1).toUpperCase()}
              {/if}
            </button>
            <div style="min-width:0">
              <div class="mod-title">{w.name}</div>
              {#if w.customIcon}<button type="button" class="reset-icon" disabled={iconBusy !== null} onclick={() => changeIcon(w, true)}>Сбросить иконку</button>{/if}
              <div class="mod-meta">
                <span>{w.gameMode}{w.hardcore ? ' (Хардкор)' : ''}</span>
                <span class="tnum">{w.sizeMb.toFixed(1)} MB</span>
                {#if isServer && (w.dimensions?.length ?? 0) > 1}<span>Измерений: {w.dimensions?.length}</span>{/if}
              </div>
            </div>
          </div>

          <div class="kv">
            {#if isServer && !w.path}
              <span>Обычный мир</span>
              <span>Не распознан на диске</span>
            {:else}
              <span>Папка</span>
              <span class="mono">{w.folder}</span>
            {/if}
          </div>
          {#if w.versionName}
            <div class="kv">
              <span>Версия MC</span>
              <span class="mono">{w.versionName}</span>
            </div>
          {/if}
          {#if w.seed !== null && w.seed !== undefined}
            <div class="kv">
              <span>Seed</span>
              {#if isServer}
                <button type="button" class="mono seed" data-tip="Нажмите, чтобы скопировать сид мира" onclick={() => copySeed(w.seed!)}>{w.seed}</button>
              {:else}
                <span class="mono seed">{w.seed}</span>
              {/if}
            </div>
          {/if}

          <div class="world-actions">
            {#if isServer}
              <button type="button" class="btn-secondary details-link" aria-haspopup="dialog" onclick={() => (detailsKey = worldKey(w))}>
                Подробнее
                {@html ICONS.chevRight}
              </button>
            {:else}
              <button type="button" class="btn-primary details-link" aria-haspopup="dialog" onclick={() => (detailsKey = worldKey(w))}>
                На сервер
                {@html ICONS.chevRight}
              </button>
            {/if}
          </div>
        </article>
      {/each}
    </div>
  {/if}
</div>

{#if detailWorld}
  {#key worldKey(detailWorld)}
    {#if detailWorld.sourceKind === 'server' && detailOwner}
      <ServerWorldDetails world={detailWorld} server={detailOwner}
        {instances} bind:targetInstanceId onClose={() => (detailsKey = null)} {onOpenServerSettings} onCopied={reload} {onToast} />
    {:else if sourceProfile}
      <ClientWorldDetails world={detailWorld} profile={sourceProfile} {servers}
        onClose={() => (detailsKey = null)} onCopySeed={copySeed} onCopied={reload} {onOpenServerSettings} {onToast} />
    {/if}
  {/key}
{/if}

<style>
  /* The badge yields space to the date, not the other way around. */
  @media (max-height: 480px) {
    .world-grid { flex: none; overflow: visible; }
  }
  .world-icon { padding: 0; overflow: hidden; cursor: pointer; }
  .world-icon:hover { border-color: var(--accent-primary); }
  .world-icon:disabled { cursor: wait; opacity: .6; }
  .reset-icon { padding: 0; border: 0; background: none; color: var(--text-secondary); cursor: pointer; font-size: 11px; }
  .reset-icon:hover { color: var(--accent-primary); }
  .world-byline { display: flex; align-items: center; gap: 8px; margin-bottom: 6px; min-width: 0; }
  .source-badge { display: block; min-width: 0; flex-shrink: 1; overflow: hidden; text-overflow: ellipsis; }
  .world-date { margin-left: auto; flex: none; white-space: nowrap; font-size: 11px; }
  .kv .seed { background: none; border: none; color: var(--accent-primary); padding: 0; font-size: 11px; }
  .world-actions { display: flex; margin-top: 8px; }
  .details-link { flex: 1; height: 32px; justify-content: space-between; }
</style>
