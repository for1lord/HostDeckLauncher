<script lang="ts">
  import { ICONS } from '../lib/icons';
  import type { Instance, NavView, ServerEntry } from '../lib/types';

  interface Props {
    instances: Instance[];
    servers: ServerEntry[];
    selectedInstanceId: string | null;
    selectedServerId: number | null;
    onSelectInstance: (id: string) => void;
    onSelectServer: (id: number) => void;
    onNewInstance: () => void;
    onImportModpack: () => void;
    onNewServer: () => void;
    activeView: NavView;
  }

  let {
    instances,
    servers,
    selectedInstanceId,
    selectedServerId,
    onSelectInstance,
    onSelectServer,
    onNewInstance,
    onImportModpack,
    onNewServer,
    activeView,
  }: Props = $props();
</script>

<aside class="sidebar" aria-label="Инстансы и серверы">
  <div class="sidebar-panel">
    <div class="side-sec-head">
      <h4>Клиенты ({instances.length})</h4>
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
          data-tip="Создать новый профиль Minecraft"
          aria-label="Создать инстанс"
          onclick={onNewInstance}
        >
          {@html ICONS.plus}
        </button>
      </div>
    </div>

    <div class="side-list" style="flex:1.15">
      {#if instances.length === 0}
        <div class="hint" style="padding:8px 4px">
          Нет инстансов. Создайте профиль или импортируйте `.mrpack`.
        </div>
      {:else}
        {#each instances as inst (inst.id)}
          <button
            type="button"
            class="side-item"
            class:active={selectedInstanceId === inst.id && activeView !== 'servers'}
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
              title={inst.status}
            ></span>
          </button>
        {/each}
      {/if}
    </div>

    <div class="side-sec-head" style="margin-top:4px;padding-top:8px;border-top:1px solid var(--border-subtle)">
      <h4>Серверы ({servers.length})</h4>
      <button type="button" class="icon-btn-sm" data-tip="Создать новый выделенный сервер" aria-label="Создать сервер" onclick={onNewServer}>
        {@html ICONS.plus}
      </button>
    </div>

    <div class="side-list" style="flex:0.85">
      {#if servers.length === 0}
        <div class="hint" style="padding:8px 4px">
          Нет встроенных серверов. Создайте вручную или из клиента.
        </div>
      {:else}
        {#each servers as srv (srv.id)}
          <button
            type="button"
            class="side-item"
            class:active={selectedServerId === srv.id && activeView === 'servers'}
            onclick={() => onSelectServer(srv.id)}
          >
            <div class="side-item-ico">S{srv.id}</div>
            <div class="side-item-info">
              <div class="side-item-title">{srv.name}</div>
              <div class="side-item-sub">{srv.core} {srv.mcVersion} • :{srv.port}</div>
            </div>
            <span
              class="dot"
              class:on={srv.status === 'running'}
              class:warn={srv.status === 'starting' || srv.status === 'stopping'}
              title={srv.status}
            ></span>
          </button>
        {/each}
      {/if}
    </div>
  </div>
</aside>
