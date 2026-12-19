<script lang="ts">
  import { onDestroy } from 'svelte';
  import { api } from '../lib/api';
  import { CatalogDownloads, packResult } from '../lib/catalogDownloads.svelte';
  import type { PackLink } from '../lib/packDrop';
  import type { CatalogTransfer, Instance, PackServerVersions, PreparedServerPack, ServerEntry } from '../lib/types';
  import Modal from './Modal.svelte';
  import PackDropZone from './PackDropZone.svelte';

  type Openers = { profile: (instance: Instance) => void; server: (server: ServerEntry) => void };
  type Item = { file: File; pack: boolean } | { link: PackLink };
  type Batch = { items: Item[]; open: Openers; profileId: string | null; profileName: string };
  let { ready, downloads, profile, hovering = $bindable(false), capture, onPending, onToast }: {
    ready: boolean; downloads: CatalogDownloads; profile: Instance | null; hovering?: boolean;
    capture: () => Openers; onPending: () => void; onToast: (msg: string, kind: 'info' | 'err') => void;
  } = $props();
  let choices = $state.raw<Batch[]>([]);
  let batch = $derived(choices[0]);
  const title = (i: Item) => 'link' in i ? `${i.link.project}${i.link.version ? ` · ${i.link.version}` : ''}` : i.file.name;
  const isPack = (i: Item) => 'link' in i || i.pack;
  type Setup = { pack: PreparedServerPack; resolve: (v: PackServerVersions | null) => void };
  let setup = $state.raw<Setup | null>(null);
  let mc = $state(''), core = $state(''), loader = $state('');
  const version = (s: string) => /^[a-z0-9][a-z0-9+._-]{0,79}$/i.test(s) && !s.endsWith('.');
  let validSetup = $derived(!!core && version(mc.trim()) && (core === 'vanilla' || !loader.trim() || version(loader.trim())));
  function closeSetup(ok: boolean) {
    const pending = setup;
    setup = null;
    pending?.resolve(ok ? { mcVersion: mc.trim(), core, loaderVersion: core === 'vanilla' ? null : loader.trim() || null } : null);
  }
  let alive = true;
  onDestroy(() => { alive = false; closeSetup(false); });

  async function installServer(item: Item, open: Openers, report: (v: CatalogTransfer) => void) {
    const pack = 'link' in item ? await api.prepareLinkedServerPack(item.link, report) : await api.prepareDroppedServerPack(item.file, report);
    try {
      if (!alive) return null;
      let versions: PackServerVersions | null = { mcVersion: pack.mcVersion, core: pack.core, loaderVersion: pack.loaderVersion };
      if (!versions.mcVersion || !versions.core) {
        mc = pack.mcVersion ?? ''; core = pack.core ?? ''; loader = pack.loaderVersion ?? '';
        report({ kind: 'serverSetup' });
        versions = await new Promise<PackServerVersions | null>(resolve => { setup = { pack, resolve }; });
      }
      if (!versions) return null;
      const srv = await api.createServerFromPack(pack.token, versions);
      open.server(srv);
      return { detail: `Создан сервер S${srv.id} «${srv.name}». Файлов сборки: ${pack.files}. Перед запуском нажмите «Установить ядро» в обзоре сервера.` };
    } finally { await api.discardServerPack(pack.token).catch(() => {}); }
  }

  function enqueue(b: Batch, server: boolean) {
    let added = 0;
    for (const i of b.items) {
      const pack = isPack(i), link = 'link' in i ? i.link : null;
      const toServer = pack && server;
      if (downloads.enqueue({ source: link?.source ?? 'local', title: title(i), version: link?.version ?? null,
        projectId: 'file' in i ? JSON.stringify([i.file.name, i.file.size, i.file.lastModified]) : i.link.project,
        targetKey: pack ? (toServer ? 'new-server' : 'new-profile') : `pending:${b.profileId}`,
        destination: pack ? (toServer ? 'Новый сервер' : 'Новый профиль') : `Ожидаемые файлы: ${b.profileName}`,
      }, async report => {
        if (toServer) return installServer(i, b.open, report);
        if ('link' in i) {
          const ref = await api.resolvePackLink(i.link);
          const rep = await api.installModpack({ source: i.link.source, ...ref }, report);
          b.open.profile(rep.instance); return packResult(rep);
        }
        const res = await api.installDroppedFile(i.file, b.profileId, report, !i.pack);
        if (res.kind === 'pack') { b.open.profile(res.result.instance); return packResult(res.result); }
        onPending(); return { detail: `В профиль «${b.profileName}» перенесено файлов: ${res.result.collected}.` };
      })) added++;
    }
    onToast(added ? `Добавлено: ${added}. Ход установки: Каталог → Загрузки` : 'Уже в очереди', 'info');
  }
  function choose(target: 'profile' | 'server' | null) {
    if (!batch) return;
    const b = batch;
    choices = choices.slice(1);
    if (target) enqueue(b, target === 'server');
  }

  // Serialize inexpensive classification, not transfers. Several drops can arrive
  // while a dialog is open; hold their Files only until confirmation or cancellation.
  let classify = Promise.resolve();
  function drop(files: File[], links: PackLink[]) {
    if (!ready) { onToast('Импорт доступен в настольном лаунчере', 'info'); return; }
    if (!files.length && !links.length) { onToast('Перетащите файл сборки или HTTPS-ссылку на сборку Modrinth / CurseForge', 'info'); return; }
    const b: Batch = { open: capture(), profileId: profile?.id ?? null, profileName: profile?.name ?? 'нет профиля', items: [] };
    classify = classify.then(async () => {
      if (links.length) b.items = links.map(link => ({ link }));
      else {
        const pending = b.profileId && files.some(f => /\.zip$/i.test(f.name))
          ? await api.getPendingCfFiles(b.profileId).catch(() => []) : [];
        b.items = files.map(file => ({ file, pack: /\.(zip|mrpack)$/i.test(file.name) && !pending.some(p => p.fileName.toLowerCase() === file.name.toLowerCase()) }));
      }
      if (b.items.some(isPack)) choices = [...choices, b];
      else enqueue(b, false);
    }).catch(err => onToast(`Не удалось прочитать перетаскивание: ${err}`, 'err'));
  }
</script>

<PackDropZone onDrop={drop} bind:hovering />
{#if setup}
  <Modal label="Параметры серверной сборки" onClose={() => closeSetup(false)}>
    <h2>Параметры серверной сборки</h2>
    <p class="sub">В «{setup.pack.name}» указаны не все версии. Возьмите их со страницы именно этого релиза. Это версия Minecraft, а не номер сборки.</p>
    <form onsubmit={e => { e.preventDefault(); if (validSetup) closeSetup(true); }}>
      <label class="field">Версия Minecraft<input class="inp" required bind:value={mc} readonly={!!setup.pack.mcVersion} placeholder="Например, 1.20.1" maxlength="80" /></label>
      <label class="field">Загрузчик<select class="inp" required bind:value={core} disabled={!!setup.pack.core}>
        <option value="" disabled>Выберите загрузчик</option><option value="fabric">Fabric</option><option value="forge">Forge</option><option value="neoforge">NeoForge</option><option value="vanilla">Vanilla</option>
      </select></label>
      {#if core && core !== 'vanilla'}<label class="field">Версия загрузчика (необязательно)<input class="inp" bind:value={loader} readonly={!!setup.pack.loaderVersion} placeholder="Из описания серверного архива" maxlength="80" /></label>{/if}
      <div class="modal-actions"><button type="button" class="btn-secondary" onclick={() => closeSetup(false)}>Отмена</button>
        <button class="btn-primary" type="submit" disabled={!validSetup}>Создать сервер</button></div>
    </form>
  </Modal>
{:else if batch}
  <Modal label="Что создать из сборки?" onClose={() => choose(null)}>
    <h2>Что создать из сборки?</h2>
    <ul class="sources">{#each batch.items.filter(isPack) as i}<li>{title(i)}</li>{/each}</ul>
    <p class="sub">Каждая сборка будет установлена отдельно. Ни один существующий сервер не будет заменён.</p>
    <button type="button" class="choice" aria-label="Профиль одиночной игры" onclick={() => choose('profile')}>
      <strong>Профиль одиночной игры</strong><span>Клиентская сборка Modrinth, CurseForge или Prism для запуска игры.</span>
    </button>
    <button type="button" class="choice" aria-label="Новый сервер" onclick={() => choose('server')}>
      <strong>Новый сервер</strong><span>Серверный ZIP с модами или .mrpack. Моды и конфиги попадут в отдельный сервер. Ядро устанавливается перед первым запуском.</span>
    </button>
    {#if batch.items.some(i => !isPack(i))}<small>Ожидаемые файлы CurseForge будут переданы в профиль «{batch.profileName}».</small>{/if}
    <div class="modal-actions"><button type="button" class="btn-secondary" onclick={() => choose(null)}>Отмена</button></div>
  </Modal>
{/if}

<style>
  .sources { margin: 6px 0 8px; padding: 0; list-style: none; color: var(--text-primary); max-height: 5em; overflow: auto; overflow-wrap: anywhere; }
  .choice { display: grid; gap: 3px; width: 100%; text-align: left; margin-top: 8px; padding: 10px 12px; background: var(--bg-input); border: 1px solid var(--border-strong); border-radius: var(--radius-md); }
  .choice:hover, .choice:focus-visible { border-color: var(--accent-primary); }
  .choice strong { color: var(--text-primary); } .choice span, small { font-size: 12px; color: var(--text-secondary); }
  .field { display: grid; gap: var(--space-1); margin-top: 8px; }
</style>
