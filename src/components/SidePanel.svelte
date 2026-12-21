<script lang="ts">
  import { serverStatusLabel } from '../lib/serverStatus';
  import { ICONS } from '../lib/icons';
  import type { Instance, ServerEntry } from '../lib/types';

  interface Props {
    mode: 'instances' | 'servers';
    collapsed: boolean;
    instances: Instance[];
    servers: ServerEntry[];
    selectedInstanceId: string | null;
    selectedServerId: number | null;
    onToggleCollapse: () => void;
    onSelectInstance: (id: string) => void;
    onSelectServer: (id: number) => void;
    onNewInstance: () => void;
    onImportModpack: () => void;
    onNewServer: () => void;
  }

  let {
    mode,
    collapsed,
    instances,
    servers,
    selectedInstanceId,
    selectedServerId,
    onToggleCollapse,
    onSelectInstance,
    onSelectServer,
    onNewInstance,
    onImportModpack,
    onNewServer,
  }: Props = $props();

  const instanceStatusLabel: Record<Instance['status'], string> = {
    stopped: 'Остановлен',
    preparing: 'Подготовка',
    running: 'Запущен',
  };

  // Two letters taken from the name, so profiles that share a loader stay distinguishable.
  function initials(name: string, fallback: string) {
    const words = name.trim().split(/[\s_\-.]+/).filter(Boolean);
    const letters = words.length > 1 ? [...words[0]][0] + [...words[1]][0] : [...(words[0] ?? '')].slice(0, 2).join('');
    return (letters || fallback).toUpperCase();
  }

  // A stable colour per name for items without an icon.
  function hue(seed: string) {
    let h = 0;
    for (const ch of seed) h = (h * 31 + (ch.codePointAt(0) ?? 0)) >>> 0;
    return [45, 154, 210, 265][h % 4];
  }
</script>

<aside
  class="sidebar"
  class:collapsed
  aria-label={mode === 'servers' ? 'Список серверов' : 'Список профилей'}
>
  <div class="sidebar-panel">
    <div class="side-sec-head" class:centered={collapsed}>
      {#if !collapsed}
        <h4>{mode === 'servers' ? `Серверы (${servers.length})` : `Профили (${instances.length})`}</h4>
      {/if}
      <div class="collection-actions">
        {#if mode === 'instances'}
          <button type="button" class="icon-btn-sm" data-tip="Импортировать сборку в новый профиль. Можно также перетащить архив или ссылку на сборку прямо в окно." aria-label="Импорт сборки" onclick={onImportModpack}>
            {@html ICONS.upload}
          </button>
        {/if}
        <button type="button" class="icon-btn-sm" data-tip={mode === 'servers' ? 'Создать сервер' : 'Создать профиль'} aria-label={mode === 'servers' ? 'Создать сервер' : 'Создать профиль'} onclick={mode === 'servers' ? onNewServer : onNewInstance}>
          {@html ICONS.plus}
        </button>
        <button type="button" class="icon-btn-sm" data-tip={collapsed ? 'Развернуть боковую панель' : 'Свернуть боковую панель'} aria-label={collapsed ? 'Развернуть панель' : 'Свернуть панель'} onclick={onToggleCollapse}>
          {@html collapsed ? ICONS.chevRight : ICONS.chevLeft}
        </button>
      </div>
    </div>
    {#if mode === 'instances'}
      <div class="side-list" style="flex:1">
        {#if instances.length === 0}
          {#if !collapsed}
            <div class="side-empty">
              <p class="hint">Нет профилей. Создайте первый или перетащите архив сборки в окно.</p>
              <button type="button" class="btn-secondary" onclick={onNewInstance}>Создать первый профиль</button>
            </div>
          {/if}
        {:else}
          {#each instances as inst (inst.id)}
            {@const status = instanceStatusLabel[inst.status]}
            <button
              type="button"
              class="side-item"
              class:active={selectedInstanceId === inst.id}
              aria-pressed={selectedInstanceId === inst.id}
              aria-label={inst.name}
              aria-describedby={`inst-status-${inst.id}`}
              data-tip={`${inst.name} (${inst.mcVersion} • ${inst.loader}) · ${status}`}
              onclick={() => onSelectInstance(inst.id)}
            >
              <div class="side-item-ico" class:auto={!inst.icon} style:--hue={hue(inst.name)}>
                {#if inst.icon}
                  <img src={inst.icon} alt="" />
                {:else}
                  {initials(inst.name, inst.loader.slice(0, 2))}
                {/if}
                <span class="dot" aria-hidden="true" class:on={inst.status === 'running'} class:warn={inst.status === 'preparing'}></span>
              </div>
              <span class="sr-only" id={`inst-status-${inst.id}`}>{#if collapsed}{inst.name}, {/if}{inst.mcVersion} • {inst.loader}, {status}</span>
              {#if !collapsed}
                <div class="side-item-info">
                  <div class="side-item-title">{inst.name}</div>
                  <div class="side-item-sub">{inst.mcVersion} • {inst.loader}</div>
                </div>
              {/if}
            </button>
          {/each}
        {/if}
      </div>
    {:else}
      <div class="side-list" style="flex:1">
        {#if servers.length === 0}
          {#if !collapsed}
            <div class="side-empty">
              <p class="hint">Нет серверов. Создайте первый, чтобы запустить его прямо из лаунчера.</p>
              <button type="button" class="btn-secondary" onclick={onNewServer}>Создать первый сервер</button>
            </div>
          {/if}
        {:else}
          {#each servers as srv (srv.id)}
            {@const status = serverStatusLabel[srv.status]}
            <button
              type="button"
              class="side-item"
              class:active={selectedServerId === srv.id}
              aria-label={`${srv.name} (S${srv.id})`}
              aria-describedby={`srv-status-${srv.id}`}
              aria-pressed={selectedServerId === srv.id}
              data-tip={`${srv.name} (${srv.core} ${srv.mcVersion} :${srv.port}) · ${status}`}
              onclick={() => onSelectServer(srv.id)}
            >
              <div class="side-item-ico server-icon" class:auto={!srv.icon} style:--hue={hue(srv.name)}>
                {#if srv.icon}<img src={srv.icon} alt="" />{:else}S{srv.id}{/if}
                <span class="dot" aria-hidden="true" class:on={srv.status === 'running'} class:warn={srv.status === 'starting' || srv.status === 'stopping'}></span>
              </div>
              <span class="sr-only" id={`srv-status-${srv.id}`}>{#if collapsed}{srv.name}, {/if}{status}</span>
              {#if !collapsed}
                <div class="side-item-info">
                  <div class="side-item-title server-name">{srv.name}</div>
                  <div class="side-item-sub">
                    {status}
                    {#if srv.status === 'running'}
                      • {srv.cpu.toFixed(0)}%
                    {/if}
                  </div>
                </div>
              {/if}
            </button>
          {/each}
        {/if}
      </div>
    {/if}
  </div>
</aside>

<style>
  .collection-actions { display: flex; gap: 4px; }
  .centered .collection-actions { flex-direction: column; }
  .side-item-ico { position: relative; }
  .side-item-ico .dot {
    position: absolute;
    right: 1px;
    bottom: 1px;
    width: 9px;
    height: 9px;
    outline: 2px solid var(--bg-surface);
  }
  .side-empty { display: flex; flex-direction: column; align-items: flex-start; gap: 8px; padding: 8px 4px; }
  .side-item.active .server-name {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    white-space: normal;
    overflow-wrap: anywhere;
  }
</style>
