<script lang="ts">
  import { untrack } from 'svelte';
  import Modal from './Modal.svelte';
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import type { DimensionKind, Instance, ServerEntry, WorldInfo } from '../lib/types';

  interface Props {
    world: WorldInfo;
    server: ServerEntry;
    instances: Instance[];
    targetInstanceId: string;
    onCopied: () => Promise<void>;
    onOpenServerSettings: (id: number) => void;
    onClose: () => void;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }
  let {
    world, server, instances, targetInstanceId = $bindable(), onCopied, onOpenServerSettings, onClose, onToast,
  }: Props = $props();

  const labels: Record<DimensionKind, string> = { overworld: 'Обычный мир', nether: 'Незер', end: 'Энд' };
  let parts = $derived(world.dimensions ?? []);
  // Keyed by world in the parent. A refresh must not silently change the
  // selected folder (e.g. from a missing Nether to the surface).
  let selectedFolder = $state(untrack(() => parts[0]?.folder ?? ''));
  let part = $derived(parts.find((p) => p.folder === selectedFolder));
  let profile = $derived(instances.find((i) => i.id === targetInstanceId));
  let busy = $state<'backup' | 'copy' | null>(null);

  async function openFolder() {
    if (!part?.path) return;
    try {
      await api.openExternalTarget(part.path);
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function run(action: 'backup' | 'copy') {
    if (busy || !part) return;
    const { folder, kind } = part;
    const selection = { serverId: server.id, worldFolder: world.folder, dimensionFolder: folder };
    busy = action;
    try {
      if (action === 'backup') {
        const file = await api.backupServerWorld(selection);
        onToast(`Бэкап «${folder}» сохранён: ${file}`, 'ok');
      } else if (profile) {
        const { id, name } = profile;
        const dest = await api.transferServerWorldToInstance(selection, id);
        onToast(`${labels[kind]} скопирован в профиль «${name}»: saves/${dest}`, 'ok');
        await onCopied();
      }
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      busy = null;
    }
  }
</script>

<Modal label={`Подробнее: ${world.name}`} {onClose}>
  <div class="world-detail">
    <div class="eyebrow">Мир сервера</div>
    <h2>{world.name}</h2>
    <p class="sub">Сервер #{server.id} · {server.name}</p>
    {#if !world.path && server.status !== 'stopped'}
      <p class="hint">Обычный мир пока не распознан на диске. После остановки сервера список измерений обновится.</p>
    {/if}

    <fieldset class="dimensions" disabled={!!busy}>
      <legend>Измерения</legend>
      {#each parts as p (p.folder)}
        <label class="dimension" class:selected={selectedFolder === p.folder}>
          <input type="radio" name="world-dimension" value={p.folder} bind:group={selectedFolder} />
          <span><b>{labels[p.kind]}</b><span class="folder mono">{p.folder}</span></span>
          <span class="size mono">{p.sizeMb.toFixed(1)} MB</span>
        </label>
      {/each}
    </fieldset>
    {#if part}
      <p class="location"><span class="hint">Выбранная папка:</span> <span class="mono">{part.path}</span></p>
    {:else}
      <p class="location" role="status">Папка больше не найдена. Выберите доступное измерение или обновите список миров.</p>
    {/if}
    <div class="actions">
      <button type="button" class="btn-secondary mini" disabled={!part?.path} onclick={openFolder}>
        {@html ICONS.folder} Открыть папку
      </button>
      <button type="button" class="btn-secondary mini" disabled={!!busy || !part} onclick={() => run('backup')} aria-busy={busy === 'backup'}>
        {@html ICONS.download} {busy === 'backup' ? 'Архивация…' : 'Бэкап измерения'}
      </button>
    </div>

    <div class="section">
      {#if instances.length > 0}
        <div class="field">
          <label for="world-copy-profile">Скопировать выбранное измерение в профиль</label>
          <div class="copy-row">
            <select id="world-copy-profile" class="inp" bind:value={targetInstanceId} disabled={!!busy}>
              {#each instances as inst (inst.id)}<option value={inst.id}>{inst.name} ({inst.mcVersion})</option>{/each}
            </select>
            <button type="button" class="btn-primary" disabled={!!busy || !part || !profile} onclick={() => run('copy')} aria-busy={busy === 'copy'}>
              {@html ICONS.download} {busy === 'copy' ? 'Копирование…' : 'В одиночную'}
            </button>
          </div>
        </div>
        <p class="hint">Копия появится в saves как новое сохранение. Существующие миры не изменятся.
          {#if part && part.kind !== 'overworld'}Рельеф останется {part.kind === 'nether' ? 'в Незере' : 'в Энде'}.{/if}
        </p>
      {:else}
        <p class="hint">Для копирования в одиночную игру сначала создайте клиентский профиль.</p>
      {/if}
      {#if server.status !== 'stopped'}
        <p class="hint warning">Для целостной копии сначала остановите сервер: пока он работает, файлы мира могут меняться.</p>
      {/if}
    </div>

    <div class="section settings">
      <span class="hint">Режим игры, сложность, PvP и генерация задаются для всего сервера в server.properties.</span>
      <button type="button" class="btn-secondary mini" onclick={() => onOpenServerSettings(server.id)}>
        {@html ICONS.sliders} Настройки сервера
      </button>
    </div>
  </div>
  <div class="modal-actions"><button type="button" class="btn-secondary" onclick={onClose}>Закрыть</button></div>
</Modal>

<style>
  .world-detail { overflow-wrap: anywhere; }
  .eyebrow { color: var(--semantic-success); font-size: 11px; text-transform: uppercase; letter-spacing: .07em; font-weight: 800; }
  .dimensions { border: 0; padding: 0; min-width: 0; }
  .dimensions legend { font-size: 12px; font-weight: 800; margin-bottom: 4px; }
  .dimension { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; gap: 10px; padding: 6px 10px; border: 1px solid var(--border-subtle); border-radius: 8px; margin: 3px 0; font-size: 12px; cursor: pointer; }
  .dimension.selected { background: var(--bg-input); border-color: var(--accent-primary); }
  .dimension input { accent-color: var(--accent-primary); }
  .folder { display: block; color: var(--text-secondary); font-size: 11px; }
  .size { white-space: nowrap; font-size: 11px; }
  .location { margin: 8px 0; font-size: 11px; }
  .actions, .settings, .copy-row { display: flex; align-items: center; gap: var(--space-2); flex-wrap: wrap; }
  .section { margin-top: 12px; border-top: 1px solid var(--border-subtle); padding-top: 12px; }
  .copy-row select { flex: 1 1 180px; min-width: 0; }
  .settings .hint { flex: 1 1 210px; }
  .warning { color: var(--accent-primary); margin-top: 4px; }
</style>
