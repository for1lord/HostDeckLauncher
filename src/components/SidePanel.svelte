<script lang="ts">
  import { ICONS } from '../lib/icons';
  import type { Instance, ServerEntry } from '../lib/types';

  interface Props {
    mode: 'instances' | 'servers';
    instances: Instance[];
    servers: ServerEntry[];
    selectedInstanceId: string | null;
    selectedServerId: number | null;
    onSelectInstance: (id: string) => void;
    onSelectServer: (id: number) => void;
    onNewInstance: () => void;
    onImportModpack: () => void;
    onNewServer: () => void;
  }

  let {
    mode,
    instances,
    servers,
    selectedInstanceId,
    selectedServerId,
    onSelectInstance,
    onSelectServer,
    onNewInstance,
    onImportModpack,
    onNewServer,
  }: Props = $props();
</script>

<aside class="sidebar" aria-label={mode === 'servers' ? 'Список серверов' : 'Список инстансов'}>
  <div class="sidebar-panel">
    {#if mode === 'instances'}
      <div class="side-sec-head">
        <h4>Инстансы ({instances.length})</h4>
        <div style="display:flex;gap:4px">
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
            data-tip="Создать новый клиентский профиль Minecraft"
            aria-label="Создать инстанс"
            onclick={onNewInstance}
          >
            {@html ICONS.plus}
          </button>
        </div>
      </div>

      <div class="side-list" style="flex:1">
        {#if instances.length === 0}
          <div class="hint" style="padding:8px 4px">
            Нет клиентских профилей. Нажмите «+» или импортируйте сборку `.mrpack`.
          </div>
        {:else}
          {#each instances as inst (inst.id)}
            <button
              type="button"
              class="side-item"
              class:active={selectedInstanceId === inst.id}
              onclick={() => onSelectInstance(inst.id)}
            >
              <div class="side-item-ico">{inst.loader.slice(0, 2).toUpperCase()}</div>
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
            </button>
          {/each}
        {/if}
      </div>
    {:else}
      <div class="side-sec-head">
        <h4>Серверы ({servers.length})</h4>
        <button
          type="button"
          class="icon-btn-sm"
          data-tip="Создать новый выделенный сервер"
          aria-label="Создать сервер"
          onclick={onNewServer}
        >
          {@html ICONS.plus}
        </button>
      </div>

      <div class="side-list" style="flex:1">
        {#if servers.length === 0}
          <div class="hint" style="padding:8px 4px">
            Нет встроенных серверов. Нажмите «+», чтобы создать выделенный сервер.
          </div>
        {:else}
          {#each servers as srv (srv.id)}
            <button
              type="button"
              class="side-item"
              class:active={selectedServerId === srv.id}
              onclick={() => onSelectServer(srv.id)}
            >
              <div class="side-item-ico">S{srv.id}</div>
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
            </button>
          {/each}
        {/if}
      </div>
    {/if}
  </div>
</aside>
