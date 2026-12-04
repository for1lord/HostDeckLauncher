<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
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
  let targetServerId = $state<number>(0);
  let targetInstanceId = $state<string>('');

  $effect(() => {
    const srvs = servers;
    const compId = activeInstance?.companionServerId;
    untrack(() => {
      if (!srvs.some((s) => s.id === targetServerId)) {
        targetServerId = srvs.find((s) => s.id === compId)?.id ?? srvs[0]?.id ?? 0;
      }
    });
  });

  $effect(() => {
    const insts = instances;
    const curId = activeInstance?.id;
    untrack(() => {
      if (!insts.some((i) => i.id === targetInstanceId)) {
        targetInstanceId = curId || insts[0]?.id || '';
      }
    });
  });

  // World enumeration walks saves on disk. Metrics-only server ticks are not changes of source.
  let sourceList = $derived(JSON.stringify([...instances, ...servers].map((s) => [s.id, s.name])));
  $effect(() => {
    void sourceList;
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
  let clientCount = $derived(allWorlds.filter((w) => w.sourceKind !== 'server').length);
  let serverCount = $derived(allWorlds.filter((w) => w.sourceKind === 'server').length);

  let visibleWorlds = $derived.by(() => {
    if (sourceFilter === 'instance') return allWorlds.filter((w) => w.sourceKind !== 'server');
    if (sourceFilter === 'server') return allWorlds.filter((w) => w.sourceKind === 'server');
    return allWorlds;
  });

  async function backup(w: WorldInfo) {
    try {
      const path = await api.backupWorld(w.sourceId || activeInstance?.id || '', w.folder);
      onToast(`Бэкап мира сохранён: ${path}`, 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function transferToServer(w: WorldInfo) {
    const instId = w.sourceId || activeInstance?.id;
    if (!instId || !targetServerId) {
      onToast('Выберите целевой сервер для переноса', 'err');
      return;
    }
    try {
      await api.transferWorldToServer(instId, w.folder, targetServerId);
      onToast(`Мир «${w.name}» перенесён на сервер #${targetServerId}`, 'ok');
      await reload();
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function openFolder(path?: string) {
    if (!path) return;
    try {
      await api.openExternalTarget(path);
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function copySeed(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      onToast(`Сид скопирован: ${text}`, 'ok');
    } catch {
      onToast(text, 'info');
    }
  }
</script>

<div class="view-scroll">
  <div class="card" style="display:flex;align-items:center;justify-content:space-between;flex-wrap:wrap;gap:12px">
    <div>
      <h3 style="margin-bottom:4px">Менеджер миров (одиночные saves и миры серверов)</h3>
      <p class="hint">
        Отображаются все сохранения клиентских профилей и миры встроенных серверов (чтение NBT level.dat).
      </p>
    </div>

    <div class="world-tools">
      {#if sourceFilter !== 'server' && clientCount > 0 && servers.length > 0}
        <label class="target-server">
          <span class="hint">На сервер:</span>
          <select class="inp" bind:value={targetServerId}>
            {#each servers as srv}
              <option value={srv.id}>{srv.name} (:{srv.port})</option>
            {/each}
          </select>
        </label>
      {/if}

      <button type="button" class="btn-secondary mini" disabled={loading} onclick={reload}>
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
            <span class="badge source-badge" class:on={isServer} class:off={!isServer} title={source}>{source}</span>
            {#if w.lastPlayed}
              <span class="hint mono world-date">{new Date(w.lastPlayed).toLocaleDateString()}</span>
            {/if}
          </div>

          <div class="mod-top">
            {#if w.iconBase64}
              <img
                class="mod-ico"
                src={w.iconBase64.startsWith('data:') ? w.iconBase64 : `data:image/png;base64,${w.iconBase64}`}
                alt={w.name}
              />
            {:else}
              <div class="mod-ico-letter">{w.name.slice(0, 1).toUpperCase()}</div>
            {/if}
            <div style="min-width:0">
              <div class="mod-title">{w.name}</div>
              <div class="mod-meta">
                <span>{w.gameMode}{w.hardcore ? ' (Хардкор)' : ''}</span>
                <span class="tnum">{w.sizeMb.toFixed(1)} MB</span>
                {#if isServer && (w.dimensions?.length ?? 0) > 1}<span>Измерений: {w.dimensions?.length}</span>{/if}
              </div>
            </div>
          </div>

          <div class="kv">
            <span>Папка</span>
            <span class="mono">{w.folder}</span>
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
              <button
                type="button"
                class="mono"
                style="background:none;border:none;color:var(--accent-primary);padding:0;font-size:11px"
                data-tip="Нажмите, чтобы скопировать сид мира"
                onclick={() => copySeed(w.seed!)}
              >
                {w.seed}
              </button>
            </div>
          {/if}

          <div class="world-actions">
            {#if isServer}
              <button type="button" class="btn-secondary details-link" aria-haspopup="dialog" onclick={() => (detailsKey = worldKey(w))}>
                Подробнее
                {@html ICONS.chevRight}
              </button>
            {:else}
              {#if w.path}
                <button
                  type="button"
                  class="btn-secondary"
                  style="height:32px;padding:0 10px;font-size:11.5px"
                  aria-label="Открыть папку мира"
                  data-tip="Открыть папку мира в проводнике"
                  onclick={() => openFolder(w.path)}
                >
                  {@html ICONS.folder}
                </button>
              {/if}

              <button
                type="button"
                class="btn-secondary"
                style="flex:1;height:32px;font-size:11.5px"
                onclick={() => backup(w)}
              >
                {@html ICONS.download}
                <span>Бэкап мира</span>
              </button>

              <button
                type="button"
                class="btn-primary"
                style="flex:1;height:32px;font-size:11.5px"
                disabled={!targetServerId}
                data-tip="Копирует одиночный мир на выбранный выделенный сервер (сервер должен быть остановлен)"
                onclick={() => transferToServer(w)}
              >
                {@html ICONS.upload}
                <span>На сервер</span>
              </button>
            {/if}
          </div>
        </article>
      {/each}
    </div>
  {/if}
</div>

{#if detailWorld && detailOwner}
  {#key worldKey(detailWorld)}
    <ServerWorldDetails world={detailWorld} server={detailOwner}
      {instances} bind:targetInstanceId onClose={() => (detailsKey = null)} {onOpenServerSettings} onCopied={reload} {onToast} />
  {/key}
{/if}

<style>
  /* The badge yields space to the date, not the other way around. */
  @media (max-height: 480px) {
    .world-grid { flex: none; overflow: visible; }
  }
  .world-byline { display: flex; align-items: center; gap: 8px; margin-bottom: 6px; min-width: 0; }
  .source-badge { display: block; min-width: 0; flex-shrink: 1; overflow: hidden; text-overflow: ellipsis; }
  .world-date { margin-left: auto; flex: none; white-space: nowrap; font-size: 10px; }
  .world-tools, .world-actions { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; }
  .world-tools, .target-server { min-width: 0; max-width: 100%; }
  .target-server { display: flex; align-items: center; gap: 6px; }
  .target-server span { white-space: nowrap; }
  .target-server select { width: auto; min-width: 0; height: 32px; }
  .world-actions { margin-top: 8px; }
  .details-link { flex: 1; height: 32px; justify-content: space-between; }
</style>
