<script lang="ts">
  import Modal from './Modal.svelte';
  import { api } from '../lib/api';
  import { isModLoader } from '../lib/catalogBrowse';
  import type { CatalogVersion, InstalledMod, ModVersionTarget } from '../lib/types';

  let { item, targetKind, targetId, loader, mcVersion, destination, blocked = '', onChanged, onToast }: {
    item: InstalledMod; targetKind: 'instance' | 'server'; targetId: string; loader: string; mcVersion: string;
    destination: string; blocked?: string; onChanged: (id: string) => void; onToast: (msg: string, kind: 'info' | 'err') => void;
  } = $props();
  type View = { target: ModVersionTarget; item: InstalledMod; destination: string };
  let view = $state.raw<View | null>(null);
  let versions = $state.raw<CatalogVersion[]>([]), selected = $state('');
  let local = $state.raw<File | null>(null);
  let loading = $state(false), busy = $state(false), listError = $state(''), error = $state('');
  let reason = $derived(blocked || (!isModLoader(loader) ? 'Нужен загрузчик модов' : !item.sha1 ? 'Не удалось прочитать SHA-1 файла' : ''));
  let chosen = $derived(versions.find(v => v.id === selected));
  const current = (v: CatalogVersion, row: InstalledMod) => v.sha1 && row.sha1 ? v.sha1.toLowerCase() === row.sha1.toLowerCase() : v.id === row.versionId;

  function open() {
    if (reason || !item.sha1) return;
    const v = { target: { targetKind, targetId, loader, mcVersion, file: item.file, sha1: item.sha1 }, item: { ...item }, destination };
    view = v; local = null; selected = ''; error = ''; busy = false;
    void load(v);
  }
  async function load(v: View) {
    loading = true; listError = ''; versions = [];
    try {
      const result = await api.listModVersions(v.target);
      if (view === v) versions = result;
    } catch (e) { if (view === v) listError = String(e); }
    finally { if (view === v) loading = false; }
  }
  function close() { if (!busy) view = null; }
  function pick(file?: File) {
    error = ''; local = null;
    if (!file) return;
    if (!/\.jar$/i.test(file.name) || !file.size || file.size > 512 * 1024 * 1024) { error = 'Выберите непустой файл .jar до 512 МиБ.'; return; }
    local = file; selected = '';
  }
  async function apply(v: View, action: 'install' | 'pin') {
    if (busy || reason || view !== v) return;
    const version = chosen, file = local;
    if (action === 'install' && !file && (!version || current(version, v.item))) return;
    busy = true; error = '';
    try {
      const name = action === 'pin' ? await api.changeModVersion(v.target, { kind: 'pin', pinned: !v.item.versionPinned })
        : file ? await api.replaceModWithJar(v.target, file, () => {})
        : await api.changeModVersion(v.target, { kind: 'catalog', versionId: version!.id });
      onToast(`${v.destination}: ${action === 'pin' && v.item.versionPinned ? 'снято закрепление' : 'версия закреплена'} · ${name}`, 'info');
      onChanged(v.target.targetId);
      if (view === v) view = null;
    } catch (e) { if (view === v) error = String(e); }
    finally { if (view === v || !view) busy = false; }
  }
</script>

<button type="button" data-tip={reason || 'Выбрать версию этого мода'} disabled={!!reason} onclick={open}>Версии</button>
{#if view && view.target.targetId === targetId && view.target.file === item.file && view.target.sha1 === item.sha1 && view.target.mcVersion === mcVersion && view.target.loader === loader}
  {@const v = view}
  <Modal label="Версия мода" onClose={close}>
    <h2>Версия мода · {v.item.title || v.item.file}</h2>
    <p class="sub">{v.destination} · {loader} · Minecraft {mcVersion}</p>
    <p class="installed">Сейчас: <b>{v.item.versionNumber || v.item.file}</b>{v.item.versionNumber ? ` · ${v.item.file}` : ''}{v.item.enabled ? '' : ' · отключён'}{v.item.versionPinned ? ' · закреплена' : ''}</p>
    <div class="chooser">
      {#if loading}<p class="hint" role="status">Поиск совместимых версий…</p>
      {:else if listError}<p class="hint" role="alert">{listError}</p><button type="button" class="btn-secondary mini" disabled={busy} onclick={() => load(v)}>Повторить поиск</button>
      {:else if versions.length === 0}<p class="hint">В каталоге нет версий для {loader} {mcVersion}.</p>
      {:else}
        <label>Совместимая версия
          <!-- A single-row select opens a system popup outside the WebView on Windows. -->
          <select class="inp version-list" size={Math.max(2, Math.min(6, versions.length))}
            bind:value={selected} disabled={busy} onchange={() => { local = null; error = ''; }}>
            {#each versions as version (version.id)}<option value={version.id}>{version.versionNumber || version.name}{current(version, v.item) ? ' · установлена' : ''}</option>{/each}
          </select>
        </label>
        {#if chosen}<p class="hint mono">{chosen.fileName}</p>{/if}
      {/if}
      <label class="local">Или свой JAR <input type="file" accept=".jar" disabled={busy} onchange={e => { pick(e.currentTarget.files?.[0]); e.currentTarget.value = ''; }} /></label>
      {#if local}<strong class="mono">{local.name}</strong>{/if}
      <p class="hint">Для своего JAR проверяются загрузчик и ID мода. Проверьте версию Minecraft и зависимости самостоятельно.</p>
    </div>
    <p class="hint">Заменится только этот файл. Выбранную версию автообновление пропустит; закрепление можно снять здесь же.</p>
    {#if error || reason}<p class="hint problem" role="alert">{error || reason}</p>{/if}
    <div class="modal-actions">
      <button type="button" class="btn-secondary mini" disabled={busy || !!reason} onclick={() => apply(v, 'pin')}>{v.item.versionPinned ? 'Снять закрепление' : 'Закрепить текущую'}</button>
      <button type="button" class="btn-secondary" disabled={busy} onclick={close}>Закрыть</button>
      <button type="button" class="btn-primary" disabled={busy || !!reason || (!local && (!chosen || current(chosen, v.item)))} onclick={() => apply(v, 'install')} aria-busy={busy}>{busy ? 'Сохранение…' : 'Установить версию'}</button>
    </div>
  </Modal>
{/if}

<style>
  h2, .installed, .chooser, .problem { overflow-wrap: anywhere; }
  .installed { font-size: 12px; color: var(--text-secondary); }
  .chooser { display: grid; gap: 7px; margin: 14px 0; }
  .chooser label { display: grid; min-width: 0; gap: 5px; font-size: 12px; }
  .version-list { min-width: 0; max-height: 22vh; padding: 3px; overflow-y: auto; overscroll-behavior-y: contain; color-scheme: dark; }
  .version-list option { padding: 3px 7px; overflow: hidden; text-overflow: ellipsis; }
  .local input { max-width: 100%; }
  .problem { color: var(--semantic-danger); }
  .modal-actions { flex-wrap: wrap; }
</style>
