<script lang="ts">
  import { untrack } from 'svelte';
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import type { Instance, ServerEntry, WorldInfo } from '../lib/types';

  interface Props {
    instance: Instance | null;
    servers: ServerEntry[];
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let { instance, servers, onToast }: Props = $props();

  let worlds = $state<WorldInfo[]>([]);
  let loading = $state(false);
  let targetServerId = $state<number>(0);

  $effect(() => {
    const srvs = servers;
    const compId = instance?.companionServerId;
    untrack(() => {
      if (srvs.length > 0 && (!targetServerId || !srvs.some((s) => s.id === targetServerId))) {
        targetServerId = compId || srvs[0].id;
      }
    });
  });

  $effect(() => {
    const id = instance?.id;
    if (!id) {
      worlds = [];
      return;
    }
    reload(id);
  });

  async function reload(id: string) {
    loading = true;
    try {
      worlds = await api.listWorlds(id);
    } catch {
      worlds = [];
    } finally {
      loading = false;
    }
  }

  async function backup(folder: string) {
    if (!instance) return;
    try {
      const path = await api.backupWorld(instance.id, folder);
      onToast(`Бэкап мира сохранён: ${path}`, 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function transferToServer(folder: string) {
    if (!instance || !targetServerId) {
      onToast('Нет целевого сервера для переноса', 'err');
      return;
    }
    try {
      await api.transferWorldToServer(instance.id, folder, targetServerId);
      onToast(`Мир "${folder}" перенесён на сервер #${targetServerId}`, 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    }
  }
</script>

<div class="view-scroll">
  <div class="card" style="display:flex;align-items:center;justify-content:space-between;flex-wrap:wrap;gap:10px">
    <div>
      <h3 style="margin-bottom:4px">Менеджер миров (NBT level.dat)</h3>
      <p class="hint">
        {#if instance}
          Миры профиля <b>{instance.name}</b>. Можно сделать ZIP-бэкап или в 1 клик перенести одиночный мир на выделенный сервер.
        {:else}
          Выберите клиентский инстанс в левой панели.
        {/if}
      </p>
    </div>

    {#if servers.length > 0}
      <div style="display:flex;align-items:center;gap:8px">
        <span class="hint">Целевой сервер:</span>
        <select class="inp" style="width:auto" bind:value={targetServerId}>
          {#each servers as srv}
            <option value={srv.id}>{srv.name} (:{srv.port})</option>
          {/each}
        </select>
      </div>
    {/if}
  </div>

  {#if !instance}
    <div class="empty">Выберите инстанс слева, чтобы просмотреть сохранения.</div>
  {:else if loading}
    <div class="empty">Сканирование saves/...</div>
  {:else if worlds.length === 0}
    <div class="empty">
      В папке saves этого инстанса пока нет сохранённых миров. Создайте мир в Minecraft, и он появится здесь с превью, сидом и режимом игры.
    </div>
  {:else}
    <div class="catalog-grid">
      {#each worlds as w (w.folder)}
        <div class="mod-card">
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
                <span>{w.gameMode}{w.hardcore ? ' (Hardcore)' : ''}</span>
                <span class="tnum">{w.sizeMb.toFixed(1)} MB</span>
              </div>
            </div>
          </div>

          <div class="kv">
            <span>Папка</span>
            <span>{w.folder}</span>
          </div>
          {#if w.versionName}
            <div class="kv">
              <span>Версия</span>
              <span>{w.versionName}</span>
            </div>
          {/if}
          {#if w.seed}
            <div class="kv">
              <span>Seed</span>
              <span>{w.seed}</span>
            </div>
          {/if}

          <div style="display:flex;gap:7px;margin-top:8px">
            <button type="button" class="btn-secondary" style="flex:1;height:32px;font-size:11.5px" onclick={() => backup(w.folder)}>
              {@html ICONS.download}
              <span>Бэкап ZIP</span>
            </button>
            <button
              type="button"
              class="btn-primary"
              style="flex:1;height:32px;font-size:11.5px"
              disabled={!targetServerId}
              data-tip="Копирует этот одиночный мир в world/ выбранного встроенного сервера"
              onclick={() => transferToServer(w.folder)}
            >
              {@html ICONS.upload}
              <span>На сервер</span>
            </button>
          </div>
        </div>
      {/each}
    </div>
  {/if}
</div>
