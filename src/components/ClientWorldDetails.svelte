<script lang="ts">
  import { untrack } from 'svelte';
  import Modal from './Modal.svelte';
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import type { Instance, ServerEntry, WorldInfo, WorldTransferPreview, WorldTransferResult } from '../lib/types';

  interface Props {
    world: WorldInfo;
    profile: Instance;
    servers: ServerEntry[];
    onClose: () => void;
    onCopied: () => Promise<void>;
    onCopySeed: (seed: string) => void;
    onOpenServerSettings: (id: number) => void;
    onToast: (message: string, kind?: 'ok' | 'err' | 'info') => void;
  }
  let { world, profile, servers, onClose, onCopied, onCopySeed, onOpenServerSettings, onToast }: Props = $props();

  // Prefer this save's companion, not the currently active (possibly unrelated) profile's.
  let chosen = $state(untrack(() => servers.find(s => s.id === profile.companionServerId)?.id ?? (servers.length === 1 ? servers[0].id : 0)));
  let server = $derived(servers.find(s => s.id === chosen));
  let currentId = $derived(server?.id ?? 0);
  let stopped = $derived(server?.status === 'stopped');
  let loaded = $state<{ id: number; preview: WorldTransferPreview } | null>(null);
  let plan = $derived(loaded && loaded.id === currentId ? loaded.preview : null);
  let replacing = $derived(!!plan?.target.replaceFolders.length);
  let accepted = $state(false);
  let revision = $state(0);
  let readError = $state('');
  let actionError = $state('');
  let busy = $state<'copy' | 'backup' | null>(null);
  let done = $state<{ serverName: string; level: string; result: WorldTransferResult } | null>(null);
  let canCopy = $derived(!!plan && stopped && profile.status === 'stopped' && (!replacing || accepted) && !busy && !done);

  $effect(() => {
    const id = currentId;
    void stopped; // a start/stop invalidates the previous review, not a metrics-only tick
    void revision;
    accepted = false;
    loaded = null;
    readError = '';
    let live = true;
    if (id) api.previewWorldTransfer(id).then(preview => {
      if (live) loaded = { id, preview };
    }).catch(e => { if (live) readError = String(e); });
    return () => { live = false; };
  });

  function close() { if (!busy) onClose(); }

  async function openFolder(path: string) {
    try { await api.openExternalTarget(path); } catch (e) { onToast(String(e), 'err'); }
  }

  async function backup() {
    if (busy) return;
    busy = 'backup';
    try {
      const file = await api.backupWorld(profile.id, world.folder);
      onToast(`Бэкап «${world.name}» сохранён: ${file}`, 'ok');
    } catch (e) { onToast(String(e), 'err'); }
    finally { busy = null; }
  }

  async function copy() {
    if (!canCopy || !server || !plan) return;
    const { id, name } = server;
    const expected = plan.target;
    busy = 'copy';
    actionError = '';
    try {
      const result = await api.transferWorldToServer(profile.id, world.folder, id, expected);
      done = { serverName: name, level: expected.levelFolder, result };
      if (!result.unchanged) await onCopied();
    } catch (e) {
      actionError = String(e);
      ++revision; // read the current destination again; never reuse consent after an error
    } finally {
      busy = null;
    }
  }
</script>

<Modal label={`На сервер: ${world.name}`} onClose={close}>
  <div class="transfer">
    <div class="eyebrow">Одиночный мир</div>
    <h2>{world.name}</h2>
    <p class="sub">Профиль: {profile.name} · MC {world.versionName || profile.mcVersion} · {world.sizeMb.toFixed(1)} MB</p>

    {#if done}
      <div class="result" role="status">
        <b>{done.result.unchanged ? 'На сервере уже такой же мир' : 'Мир скопирован'}</b>
        <p>Сервер: {done.serverName} · Папка: <span class="mono">{done.level}</span></p>
        {#if done.result.unchanged}<p class="hint">Файлы совпадают. Новая копия не создана.</p>{/if}
        {#if done.result.previousPath}
          <p class="hint">Предыдущая версия сохранена отдельно:<br/><span class="mono">{done.result.previousPath}</span></p>
          <button type="button" class="btn-secondary mini" onclick={() => openFolder(done!.result.previousPath!)}>{@html ICONS.folder} Открыть предыдущую версию</button>
        {/if}
      </div>
    {:else}
      <p class="hint path">Исходная папка: <span class="mono">{world.path || world.folder}</span></p>
      <div class="actions">
        <button type="button" class="btn-secondary mini" disabled={!world.path} onclick={() => world.path && openFolder(world.path)}>{@html ICONS.folder} Открыть папку мира</button>
        <button type="button" class="btn-secondary mini" disabled={!!busy} onclick={backup} aria-busy={busy === 'backup'}>{@html ICONS.download} {busy === 'backup' ? 'Архивация…' : 'Бэкап мира'}</button>
        {#if world.seed != null}<button type="button" class="btn-secondary mini" onclick={() => onCopySeed(world.seed!)}>Скопировать Seed</button>{/if}
      </div>

      <div class="section">
        {#if servers.length}
          <div class="field">
            <label for="world-destination">Сервер назначения</label>
            <div class="target-row">
              <select id="world-destination" class="inp" bind:value={chosen} disabled={!!busy} onchange={() => (actionError = '')}>
                <option value={0}>Выберите сервер</option>
                {#each servers as srv (srv.id)}<option value={srv.id}>{srv.name} · #{srv.id} (:{srv.port})</option>{/each}
              </select>
              {#if server}
                <button type="button" class="btn-secondary mini" disabled={!!busy} onclick={() => server && onOpenServerSettings(server.id)}>
                  {@html ICONS.sliders} Настройки сервера
                </button>
              {/if}
            </div>
          </div>
          {#if !server}
            <p class="hint">Выберите, где этот мир должен стать основным.</p>
          {:else if readError}
            <p class="error" role="alert">{readError}</p>
            <button type="button" class="btn-secondary mini" onclick={() => ++revision}>Повторить проверку</button>
          {:else if !plan}
            <p class="hint" role="status">Проверяем папку назначения…</p>
          {:else}
            <div class="destination">
              <div><b>Основная папка:</b> <span class="mono">{plan.target.levelFolder}</span></div>
              {#if replacing}
                <p>Прежние папки: <span class="mono">{plan.target.replaceFolders.join(', ')}</span>. При замене они будут сохранены в <span class="mono">{plan.historyPath}</span>.</p>
              {:else}
                <p>На сервере будет создан мир. Заменять существующие папки не потребуется.</p>
              {/if}
              <p class="hint">Копируется всё сохранение. Оригинал в профиле не изменится.</p>
            </div>
            {#if plan.legacyFolders.length || plan.hasHistory}
              <details>
                <summary>Где предыдущие версии?</summary>
                {#if plan.legacyFolders.length}
                  <p class="hint">Старые копии не удалены. В папке сервера: <span class="mono">{plan.legacyFolders.join(', ')}</span></p>
                  <button type="button" class="btn-secondary mini" onclick={() => plan && openFolder(plan.serverPath)}>{@html ICONS.folder} Папка сервера</button>
                {/if}
                {#if plan.hasHistory}<button type="button" class="btn-secondary mini" onclick={() => plan && openFolder(plan.historyPath)}>{@html ICONS.folder} Папка предыдущих версий</button>{/if}
              </details>
            {/if}
            {#if (world.versionName || profile.mcVersion) !== server.mcVersion}
              <p class="hint warning">Версии Minecraft различаются: мир — {world.versionName || profile.mcVersion}, сервер — {server.mcVersion}. Проверьте совместимость перед запуском.</p>
            {/if}
            {#if replacing}
              <label class="confirm"><input type="checkbox" bind:checked={accepted} disabled={!!busy || !stopped} /> Заменить текущий мир на сервере «{server.name}»</label>
            {/if}
          {/if}
          {#if server && !stopped}<p class="hint warning">Сначала остановите сервер «{server.name}».</p>{/if}
        {:else}
          <p class="hint">Для копирования сначала создайте сервер. Папка и бэкап одиночного мира доступны и без него.</p>
        {/if}
        {#if profile.status !== 'stopped'}<p class="hint warning">Закройте игру в профиле «{profile.name}» перед копированием.</p>{/if}
        {#if actionError}<p class="error" role="alert">{actionError}</p>{/if}
      </div>
    {/if}
  </div>
  <div class="modal-actions">
    <button type="button" class="btn-secondary" disabled={!!busy} onclick={close}>{done ? 'Готово' : 'Отмена'}</button>
    {#if !done}
      <button type="button" class="btn-primary" disabled={!canCopy} onclick={copy} aria-busy={busy === 'copy'}>{@html ICONS.upload} {busy === 'copy' ? 'Копирование…' : 'Скопировать на сервер'}</button>
    {/if}
  </div>
</Modal>

<style>
  .transfer { overflow-wrap: anywhere; }
  .eyebrow { color: var(--accent-primary); text-transform: uppercase; font-size: 11px; letter-spacing: .07em; font-weight: 800; }
  .path, .section p, .result p { margin: 6px 0; }
  .actions, .target-row { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
  .target-row select { flex: 1 1 190px; min-width: 0; }
  .section { margin-top: 14px; padding-top: 12px; border-top: 1px solid var(--border-subtle); }
  .destination, .result { padding: 10px 12px; background: var(--bg-input); border: 1px solid var(--border-subtle); border-radius: 8px; font-size: 12px; }
  .warning { color: var(--accent-primary); }
  .error { color: var(--semantic-danger); font-size: 12px; }
  .confirm { display: flex; align-items: baseline; gap: var(--space-2); margin-top: 10px; font-size: 12px; }
  .confirm input { accent-color: var(--accent-primary); }
  details { margin: 8px 0; font-size: 12px; }
  summary { cursor: pointer; color: var(--text-secondary); }
</style>
