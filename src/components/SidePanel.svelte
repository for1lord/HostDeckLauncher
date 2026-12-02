<script lang="ts">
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
    {#if mode === 'instances'}
      <div class="side-sec-head" class:centered={collapsed}>
        {#if !collapsed}
          <h4>Профили ({instances.length})</h4>
        {/if}
        <div style="display:flex;gap:4px">
          {#if !collapsed}
            <button
              type="button"
              class="icon-btn-sm"
              data-tip="Импортировать готовую сборку (.mrpack, CurseForge .zip или Prism)"
              aria-label="Импорт сборки"
              onclick={onImportModpack}
            >
              {@html ICONS.upload}
            </button>
            <button
              type="button"
              class="icon-btn-sm"
              data-tip="Создать новый профиль Minecraft"
              aria-label="Создать профиль"
              onclick={onNewInstance}
            >
              {@html ICONS.plus}
            </button>
          {/if}
          <button
            type="button"
            class="icon-btn-sm"
            data-tip={collapsed ? 'Развернуть боковую панель' : 'Свернуть боковую панель'}
            aria-label={collapsed ? 'Развернуть панель' : 'Свернуть панель'}
            onclick={onToggleCollapse}
          >
            {@html collapsed ? ICONS.chevRight : ICONS.chevLeft}
          </button>
        </div>
      </div>

      <div class="side-list" style="flex:1">
        {#if instances.length === 0}
          {#if !collapsed}
            <div class="hint" style="padding:8px 4px">
              Нет профилей. Нажмите «+» или импортируйте `.mrpack`.
            </div>
          {/if}
        {:else}
          {#each instances as inst (inst.id)}
            <button
              type="button"
              class="side-item"
              class:active={selectedInstanceId === inst.id}
              title={`${inst.name} (${inst.mcVersion} • ${inst.loader})`}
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
                  title={inst.status === 'running' ? 'Запущен' : 'Остановлен'}
                ></span>
              {/if}
            </button>
          {/each}
        {/if}
      </div>
    {:else}
      <div class="side-sec-head" class:centered={collapsed}>
        {#if !collapsed}
          <h4>Серверы ({servers.length})</h4>
        {/if}
        <div style="display:flex;gap:4px">
          {#if !collapsed}
            <button
              type="button"
              class="icon-btn-sm"
              data-tip="Создать новый выделенный сервер"
              aria-label="Создать сервер"
              onclick={onNewServer}
            >
              {@html ICONS.plus}
            </button>
          {/if}
          <button
            type="button"
            class="icon-btn-sm"
            data-tip={collapsed ? 'Развернуть боковую панель' : 'Свернуть боковую панель'}
            aria-label={collapsed ? 'Развернуть панель' : 'Свернуть панель'}
            onclick={onToggleCollapse}
          >
            {@html collapsed ? ICONS.chevRight : ICONS.chevLeft}
          </button>
        </div>
      </div>

      <div class="side-list" style="flex:1">
        {#if servers.length === 0}
          {#if !collapsed}
            <div class="hint" style="padding:8px 4px">
              Нет серверов. Нажмите «+», чтобы создать сервер.
            </div>
          {/if}
        {:else}
          {#each servers as srv (srv.id)}
            <button
              type="button"
              class="side-item"
              class:active={selectedServerId === srv.id}
              title={`${srv.name} (${srv.core} ${srv.mcVersion} :${srv.port})`}
              onclick={() => onSelectServer(srv.id)}
            >
              <div class="side-item-ico">S{srv.id}</div>
              {#if !collapsed}
                <div class="side-item-info">
                  <div class="side-item-title">{srv.name}</div>
                  <div class="side-item-sub">
                    {srv.core} {srv.mcVersion} • :{srv.port}
                    {#if srv.status === 'running'}
                      • {srv.cpu.toFixed(0)}%
                    {/if}
                  </div>
                </div>
                <span
                  class="dot"
                  class:on={srv.status === 'running'}
                  class:warn={srv.status === 'starting' || srv.status === 'stopping'}
                  title={srv.status === 'running' ? 'Онлайн' : 'Остановлен'}
                ></span>
              {/if}
            </button>
          {/each}
        {/if}
      </div>
    {/if}
  </div>
</aside>
