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
            <div class="hint" style="padding:8px 4px">
              Нет профилей.
            </div>
          {/if}
        {:else}
          {#each instances as inst (inst.id)}
            <button
              type="button"
              class="side-item"
              class:active={selectedInstanceId === inst.id}
              data-tip={`${inst.name} (${inst.mcVersion} • ${inst.loader})`}
              onclick={() => onSelectInstance(inst.id)}
            >
              <div class="side-item-ico">
                {#if inst.icon}
                  <img src={inst.icon} alt={inst.name} />
                {:else}
                  {inst.loader.slice(0, 2).toUpperCase()}
                {/if}
              </div>
              {#if !collapsed}
                <div class="side-item-info">
                  <div class="side-item-title">{inst.name}</div>
                  <div class="side-item-sub">{inst.mcVersion} • {inst.loader}</div>
                </div>
                <span
                  class="dot"
                  class:on={inst.status === 'running'}
                  class:warn={inst.status === 'preparing'}
                  data-tip={inst.status === 'running' ? 'Запущен' : 'Остановлен'}
                ></span>
              {/if}
            </button>
          {/each}
        {/if}
      </div>
    {:else}
      <div class="side-list" style="flex:1">
        {#if servers.length === 0}
          {#if !collapsed}
            <div class="hint" style="padding:8px 4px">
              Нет серверов.
            </div>
          {/if}
        {:else}
          {#each servers as srv (srv.id)}
            <button
              type="button"
              class="side-item"
              class:active={selectedServerId === srv.id}
              aria-label={collapsed ? `${srv.name} (S${srv.id})` : undefined}
              aria-pressed={selectedServerId === srv.id}
              data-tip={`${srv.name} (${srv.core} ${srv.mcVersion} :${srv.port}) · ${serverStatusLabel[srv.status]}`}
              onclick={() => onSelectServer(srv.id)}
            >
              <div class="side-item-ico server-icon">
                {#if srv.icon}<img src={srv.icon} alt="" />{:else}S{srv.id}{/if}
                <span class="dot" aria-hidden="true" class:on={srv.status === 'running'} class:warn={srv.status === 'starting' || srv.status === 'stopping'}></span>
              </div>
              {#if !collapsed}
                <div class="side-item-info">
                  <div class="side-item-title server-name">{srv.name}</div>
                  <div class="side-item-sub">
                    {serverStatusLabel[srv.status]}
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
  .server-icon { position: relative; }
  .server-icon .dot { position: absolute; right: 2px; bottom: 2px; width: 6px; height: 6px; }
  .side-item.active .server-name {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    white-space: normal;
    overflow-wrap: anywhere;
  }
</style>
