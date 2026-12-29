<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import { CLIENT_JVM_PRESETS, detectJvmPresetId } from '../lib/jvmPresets';
  import { copyProjectLink, installedPageUrl } from '../lib/projectLinks';
  import { installedDescriptionRef } from '../lib/installedProject';
  import { autoUpdateModsBeforeLaunch } from '../lib/modUpdater';
  import type {
    CatalogDescriptionRef,
    InstalledMod,
    Instance,
    InstanceStorage,
    InstanceTab,
    JavaRuntime,
    ModSideOverride,
    PendingCfFile,
    ServerEntry,
    NetworkInfo,
  } from '../lib/types';
  import { serverInvites } from '../lib/serverInvites';
  import Modal from './Modal.svelte';
  import ModVersionPicker from './ModVersionPicker.svelte';
  import CrashBanner from './CrashBanner.svelte';
  import CatalogProjectPage from './CatalogProjectPage.svelte';
  import Switch from './Switch.svelte';

  interface Props {
    instance: Instance | null;
    allInstances: Instance[];
    autoUpdateMods?: boolean;
    pendingRefreshTick?: number;
    dragHovering?: boolean;
    companionServer: ServerEntry | null;
    network: NetworkInfo;
    inviteServer: ServerEntry | null;
    inviteWanOpen?: boolean | null;
    javas: JavaRuntime[];
    logs: string;
    onClearLogs: () => void;
    onRefreshInstance: (inst: Instance) => void;
    onAddedInstance: (inst: Instance) => void;
    onDeleted: (id: string) => void;
    onSyncedCompanion: (instId: string, srv: ServerEntry, synced: number, skipped: number) => void;
    onOpenCatalogFor: (projectType: string) => void;
    onOpenServer: (serverId: number) => void;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let {
    instance,
    allInstances,
    autoUpdateMods = false,
    pendingRefreshTick = 0,
    dragHovering = false,
    companionServer,
    network,
    inviteServer,
    inviteWanOpen = null,
    javas,
    logs,
    onClearLogs,
    onRefreshInstance,
    onAddedInstance,
    onDeleted,
    onSyncedCompanion,
    onOpenCatalogFor,
    onOpenServer,
    onToast,
  }: Props = $props();

  let activeTab = $state<InstanceTab>('overview');
  let draft = $state<Instance | null>(null);
  let jvmPreset = $state('default');
  let saving = $state(false);
  let launching = $state(false);
  let syncing = $state(false);
  let exporting = $state(false);
  let cloning = $state(false);
  let confirmDeleteOpen = $state(false);
  let moreMenuOpen = $state(false);
  let diagMenuOpen = $state(false);
  let rowMenuFile = $state<string | null>(null);
  let storage = $state<InstanceStorage | null>(null);
  let storageClearing = $state(false);
  let storageClearArmed = $state(false);
  let storageClearTimer: ReturnType<typeof setTimeout> | undefined;
  let storageRequest = 0;

  // Content & mods
  let contentTab = $state<'mod' | 'shader' | 'resourcepack' | 'datapack'>('mod');
  let contentSearch = $state('');
  let installed = $state<InstalledMod[]>([]);
  let sideChecking = $state(false);
  let sideReports = $state<Record<string, { sha1: string | null; side: string; reason: string; warnings: string[] }>>({});
  async function checkModSides() {
    if (!instance || sideChecking) return;
    const id = instance.id;
    sideChecking = true;
    try {
      const result = await api.checkModSides(id);
      if (instanceId !== id) return;
      sideReports = Object.fromEntries(result.mods.map(m => [m.file, m]));
      onToast(result.modrinthOnline ? 'Проверка завершена. Результаты не меняют синхронизацию: проверьте их и при необходимости выберите сторону вручную.' : 'Modrinth недоступен: показаны только локальные данные.', 'info');
    } catch (e) { onToast(String(e), 'err'); }
    finally { sideChecking = false; }
  }

  let loadingContent = $state(false);
  let selectedFiles = $state<string[]>([]);
  let batchBusy = $state(false);
  let contentList = $state<HTMLDivElement | null>(null);
  let openedContent = $state.raw<{
    item: InstalledMod; reference: CatalogDescriptionRef | null; opener: HTMLButtonElement; scrollTop: number;
  } | null>(null);

  function copyLink(e: MouseEvent, item: InstalledMod) {
    return copyProjectLink(e, () => installedPageUrl(item, contentTab), onToast);
  }

  function openDescription(item: InstalledMod, opener: HTMLButtonElement) {
    openedContent = { item, reference: installedDescriptionRef(item), opener, scrollTop: contentList?.scrollTop ?? 0 };
  }

  async function backToContent() {
    const point = openedContent;
    openedContent = null;
    await tick();
    if (!contentList?.isConnected || !point) return;
    contentList.scrollTop = point.scrollTop;
    if (point.opener.isConnected) {
      point.opener.focus({ preventScroll: true });
      point.opener.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    }
  }

  // CurseForge manual queue
  let pendingCf = $state<PendingCfFile[]>([]);
  let collectingPending = $state(false);
  let queueActive = $state(false);
  let queueCurrentFileId = $state<number | null>(null);

  // 50/50 Bisect state
  let bisectActive = $state(false);
  let bisectStep = $state(1);
  let bisectSuspects = $state<string[]>([]);
  let bisectTestHalf = $state<string[]>([]);
  let bisectRestHalf = $state<string[]>([]);
  let bisectOrigDisabled = $state<string[]>([]);
  let bisectCulprit = $state<string | null>(null);

  // Template transfer & modals
  let tplSourceId = $state('');
  let tplOptions = $state(true);
  let tplServers = $state(true);
  let copyingTpl = $state(false);
  let friendModalOpen = $state(false);
  let friendEmbedServer = $state(true);
  let friendAddrChoice = $state('');
  let shortcutModalOpen = $state(false);
  let shortcutQuickPlay = $state(true);

  let contentRequest = 0;
  let pendingRequest = 0;
  let instanceId = $derived(instance?.id);

  $effect(() => {
    const id = instanceId;
    untrack(() => {
      draft = instance ? { ...instance } : null;
      jvmPreset = detectJvmPresetId(instance?.jvmArgs, CLIENT_JVM_PRESETS);
      moreMenuOpen = false;
      pendingCf = [];
      openedContent = null;
      installed = [];
      bisectActive = false;
      bisectCulprit = null;
      queueActive = false;
      queueCurrentFileId = null;
      confirmDeleteOpen = false;
      diagMenuOpen = false;
      rowMenuFile = null;
      storage = null;
      storageClearArmed = false;
      clearTimeout(storageClearTimer);
      if (!allInstances.some((x) => x.id !== id && x.id === tplSourceId)) {
        tplSourceId = allInstances.find((x) => x.id !== id)?.id ?? '';
      }
      friendModalOpen = false;
      shortcutModalOpen = false;
    });
  });

  $effect(() => {
    const id = instanceId;
    const pt = contentTab;
    void pendingRefreshTick;
    if (!id) {
      installed = [];
      pendingCf = [];
      storage = null;
      return;
    }
    untrack(() => {
      void loadStorage(id);
      loadPendingCf(id);
      loadContent(id, pt);
    });
  });

  let filteredInstalled = $derived.by(() => {
    const q = contentSearch.trim().toLowerCase();
    if (!q) return installed;
    return installed.filter(
      (x) =>
        x.file.toLowerCase().includes(q) ||
        (x.title ?? '').toLowerCase().includes(q)
    );
  });

  let otherInstances = $derived(allInstances.filter((x) => x.id !== instance?.id));

  let friendAddrOptions = $derived(inviteServer ? serverInvites(inviteServer.port, network, inviteWanOpen) : []);

  function formatPlayTime(sec: number): string {
    const m = Math.floor(sec / 60);
    const h = Math.floor(m / 60);
    return h > 0 ? `${h}ч ${m % 60}м` : `${m}м`;
  }

  function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} Б`;
    const kb = bytes / 1024;
    if (kb < 1024) return `${kb.toFixed(0)} KB`;
    const mb = kb / 1024;
    if (mb < 1024) return `${mb.toFixed(1)} MB`;
    return `${(mb / 1024).toFixed(2)} GB`;
  }

  const STORAGE_LABELS: Record<string, string> = {
    mods: 'Моды', saves: 'Миры', config: 'Конфиги', resourcepacks: 'Ресурспаки',
    shaderpacks: 'Шейдеры', logs: 'Логи', crashReports: 'Краши',
  };

  async function loadStorage(id: string | undefined = instanceId) {
    if (!id) return;
    const request = ++storageRequest;
    try {
      const value = await api.getInstanceStorage(id);
      if (request === storageRequest && instanceId === id) storage = value;
    } catch {
      if (request === storageRequest && instanceId === id) storage = null;
    }
  }

  async function clearProfileLogs() {
    if (!instance || storageClearing) return;
    if (instance.status !== 'stopped') {
      onToast('Сначала закройте Minecraft, затем очищайте логи профиля', 'err');
      return;
    }
    if (!storageClearArmed) {
      storageClearArmed = true;
      clearTimeout(storageClearTimer);
      storageClearTimer = setTimeout(() => (storageClearArmed = false), 6000);
      return;
    }
    storageClearArmed = false;
    clearTimeout(storageClearTimer);
    const id = instance.id;
    storageClearing = true;
    try {
      const freed = await api.clearInstanceLogs(id);
      if (instanceId === id) {
        onToast(`Очищено логов и крашей: ${formatBytes(freed)}`, 'ok');
        await loadStorage(id);
      }
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      storageClearing = false;
    }
  }

  async function saveTextLog(suggestedName: string, content: string) {
    try {
      const path = await api.saveTextFile(suggestedName, content);
      if (path) onToast(`Файл сохранён: ${path}`, 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function openCrashReports(kind: 'instance' | 'server', id: string) {
    try {
      await api.openCrashReports(kind, id);
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  // App monitors Downloads for every profile. Advance this profile's browser
  // queue from the refreshed list, regardless of which collector imported a file.
  function acceptPending(items: PendingCfFile[]) {
    pendingCf = items;
    if (!queueActive || items.some((f) => f.fileId === queueCurrentFileId)) return;
    if (items.length === 0) {
      queueActive = false;
      queueCurrentFileId = null;
    } else {
      queueCurrentFileId = items[0].fileId;
      void openPendingUrl(items[0].pageUrl || items[0].downloadUrl);
    }
  }

  async function loadPendingCf(instId: string) {
    const request = ++pendingRequest;
    try {
      const items = await api.getPendingCfFiles(instId);
      if (request === pendingRequest && instanceId === instId) acceptPending(items);
    } catch {
      if (request === pendingRequest && instanceId === instId) pendingCf = [];
    }
  }

  async function loadContent(instId: string, pt: string) {
    const request = ++contentRequest;
    const current = () => request === contentRequest && instId === instanceId && pt === contentTab;
    loadingContent = true;
    try {
      const list = await api.listInstalledContent('instance', instId, pt);
      if (!current()) return;
      installed = list;
      sideReports = {};
      selectedFiles = selectedFiles.filter((f) => list.some((i) => i.file === f));
    } catch {
      if (current()) installed = [];
    } finally {
      if (current()) loadingContent = false;
    }
  }

  // A batch action must never include invisible files left over from another filter/folder.
  $effect(() => {
    void contentTab;
    void contentSearch;
    void instanceId;
    selectedFiles = [];
  });

  async function collectFromDownloads() {
    if (!instance || collectingPending) return;
    collectingPending = true;
    const id = instance.id;
    try {
      // The manual check also considers older files (unlike the automatic scan).
      const res = await api.collectPendingCfFromDownloads(id, false);
      if (id !== instanceId) return;
      pendingRequest++;
      acceptPending(res.remaining);
      if (res.collected > 0) {
        onToast(`Перенесено из загрузок: ${res.collected}`, 'ok');
        await loadContent(id, contentTab);
      } else {
        onToast('В папке Downloads пока нет совпадающих файлов', 'info');
      }
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      collectingPending = false;
    }
  }

  async function openPendingUrl(url: string) {
    try {
      await api.openExternalTarget(url);
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function toggleBrowserQueue() {
    if (queueActive) {
      queueActive = false;
      queueCurrentFileId = null;
      return;
    }
    if (pendingCf.length === 0) return;
    queueActive = true;
    queueCurrentFileId = pendingCf[0].fileId;
    await openPendingUrl(pendingCf[0].pageUrl || pendingCf[0].downloadUrl);
  }

  async function dismissPending() {
    if (!instance) return;
    queueActive = false;
    queueCurrentFileId = null;
    const id = instance.id;
    try {
      await api.dismissPendingCfFiles(id);
      if (instanceId === id) pendingCf = [];
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function launch(quickServerId?: number | null) {
    const inst = instance;
    if (!inst || inst.status !== 'stopped' || launching) return;
    launching = true;
    try {
      if (autoUpdateMods && inst.sourceServerId == null) {
        await autoUpdateModsBeforeLaunch({
          targetKind: 'instance',
          targetId: inst.id,
          mcVersion: inst.mcVersion,
          loader: inst.loader,
          onToast,
        });
      }
      await api.launchInstance(inst.id, quickServerId ?? null);
      onToast(quickServerId ? 'Запуск с входом на сервер...' : 'Minecraft запущен', 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      launching = false;
    }
  }

  async function syncCompanion() {
    if (!instance) return;
    syncing = true;
    const id = instance.id;
    try {
      const resp = await api.syncCompanionServer(id);
      onSyncedCompanion(id, resp.server, resp.syncedMods, resp.skippedClientMods);
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      syncing = false;
    }
  }

  function openFriendExport() {
    moreMenuOpen = false;
    friendModalOpen = true;
    friendEmbedServer = Boolean(inviteServer);
    friendAddrChoice = friendAddrOptions[0]?.address ?? '';
  }

  async function submitFriendExport() {
    if (!instance) return;
    exporting = true;
    try {
      const dest = await api.pickExportMrpack(instance.name);
      if (!dest) return;
      const addr = friendEmbedServer && friendAddrChoice.trim() ? friendAddrChoice.trim() : null;
      const sname = inviteServer?.name ?? instance.name;
      const outPath = await api.exportModpack(instance.id, dest, sname, addr);
      friendModalOpen = false;
      onToast(addr ? `Пакет для друга сохранён (с servers.dat): ${outPath}` : `Сборка экспортирована: ${outPath}`, 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      exporting = false;
    }
  }

  async function cloneProfile() {
    if (!instance || cloning) return;
    moreMenuOpen = false;
    cloning = true;
    try {
      const cloned = await api.cloneInstance(instance.id, `${instance.name} (Копия)`, false);
      onAddedInstance(cloned);
      onToast(`Профиль клонирован: «${cloned.name}»`, 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      cloning = false;
    }
  }

  async function createShortcut() {
    if (!instance) return;
    try {
      const qp = shortcutQuickPlay && companionServer ? companionServer.id : null;
      const path = await api.createDesktopShortcut(instance.id, qp);
      shortcutModalOpen = false;
      onToast(`Ярлык создан: ${path}`, 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function openInstanceFolder() {
    if (!instance) return;
    moreMenuOpen = false;
    try {
      await api.openDataDir(instance.id);
    } catch (err) {
      onToast(String(err), 'err');
    }
  }

  function requestRemoveInstance() {
    if (!instance) return;
    moreMenuOpen = false;
    confirmDeleteOpen = true;
  }

  async function removeInstance() {
    if (!instance) return;
    confirmDeleteOpen = false;
    const id = instance.id;
    try {
      await api.deleteInstance(id);
      onDeleted(id);
      onToast('Профиль удалён', 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function saveSettings() {
    if (!instance || !draft) return;
    saving = true;
    try {
      // Don't roll back a status, icon, linked server or play time that changed while editing.
      const { name, ramMb, cpuLimit, width, height, javaPath, jvmArgs, companionModEnabled } = draft;
      const updated = await api.updateInstance({ ...instance, name, ramMb, cpuLimit, width, height, javaPath, jvmArgs, companionModEnabled });
      onRefreshInstance(updated);
      onToast('Настройки профиля сохранены', 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      saving = false;
    }
  }

  function applyJvmPreset(id: string) {
    jvmPreset = id;
    if (!draft) return;
    const found = CLIENT_JVM_PRESETS.find((p) => p.id === id);
    if (found && id !== 'custom') {
      draft.jvmArgs = found.args;
    }
  }

  async function pickIcon() {
    if (!instance) return;
    try {
      const picked = await api.pickInstanceIcon();
      if (!picked) return;
      const updated = await api.setInstanceIcon(instance.id, picked);
      onRefreshInstance(updated);
      onToast('Иконка сборки обновлена', 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function clearIcon() {
    if (!instance) return;
    try {
      const updated = await api.setInstanceIcon(instance.id, null);
      onRefreshInstance(updated);
      onToast('Иконка сброшена', 'info');
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function applyTemplateFromOther() {
    if (!instance || !tplSourceId) return;
    copyingTpl = true;
    try {
      const n = await api.copyProfileTemplate(tplSourceId, instance.id, tplOptions, tplServers);
      onToast(`Скопировано файлов конфигурации: ${n}`, n > 0 ? 'ok' : 'info');
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      copyingTpl = false;
    }
  }

  async function toggleFile(file: string) {
    if (!instance) return;
    try {
      await api.toggleContent('instance', instance.id, contentTab, file);
      await loadContent(instance.id, contentTab);
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function deleteFile(file: string) {
    if (!instance) return;
    try {
      await api.deleteContent('instance', instance.id, contentTab, file);
      await loadContent(instance.id, contentTab);
      onToast(`Удалён файл ${file}`, 'info');
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function changeModSide(file: string, side: ModSideOverride) {
    if (!instance) return;
    try {
      await api.setModSideOverride('instance', instance.id, file, side);
      installed = installed.map((m) => (m.file === file ? { ...m, sideOverride: side } : m));
      const { [file]: _old, ...rest } = sideReports;
      sideReports = rest;
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  function toggleSelectFile(file: string) {
    if (selectedFiles.includes(file)) {
      selectedFiles = selectedFiles.filter((f) => f !== file);
    } else {
      selectedFiles = [...selectedFiles, file];
    }
  }

  function toggleSelectAll() {
    if (selectedFiles.length === filteredInstalled.length) {
      selectedFiles = [];
    } else {
      selectedFiles = filteredInstalled.map((m) => m.file);
    }
  }

  async function runBatch(action: 'enable' | 'disable' | 'delete') {
    if (!instance || batchBusy || loadingContent || selectedFiles.length === 0) return;
    batchBusy = true;
    try {
      if (action === 'delete') {
        const n = await api.deleteContentBatch('instance', instance.id, contentTab, selectedFiles);
        onToast(`Удалено файлов: ${n}`, 'info');
      } else {
        const n = await api.setContentEnabledBatch('instance', instance.id, contentTab, selectedFiles, action === 'enable');
        onToast(`Обновлено файлов: ${n}`, 'ok');
      }
      selectedFiles = [];
      await loadContent(instance.id, contentTab);
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      batchBusy = false;
    }
  }

  // ---- 50/50 Bisect helper ----
  async function startBisect() {
    if (!instance || contentTab !== 'mod') return;
    const enabled = installed.filter((m) => m.enabled).map((m) => m.file);
    if (enabled.length < 2) {
      onToast('Для поиска 50/50 нужно хотя бы 2 включённых мода', 'info');
      return;
    }
    bisectOrigDisabled = installed.filter((m) => !m.enabled).map((m) => m.file);
    bisectActive = true;
    bisectStep = 1;
    bisectCulprit = null;
    await applyBisectSplit(enabled);
  }

  async function applyBisectSplit(suspects: string[]) {
    if (!instance) return;
    bisectSuspects = suspects;
    if (suspects.length <= 1) {
      bisectCulprit = suspects[0] ?? null;
      return;
    }
    const mid = Math.ceil(suspects.length / 2);
    const testHalf = suspects.slice(0, mid);
    const restHalf = suspects.slice(mid);
    bisectTestHalf = testHalf;
    bisectRestHalf = restHalf;

    // Enable ONLY testHalf; disable restHalf + anything else not in testHalf
    const toDisable = installed
      .map((m) => m.file.replace(/\.disabled$/, ''))
      .filter((base) => !testHalf.includes(base));
    await api.setContentEnabledBatch('instance', instance.id, 'mod', testHalf, true);
    await api.setContentEnabledBatch('instance', instance.id, 'mod', toDisable, false);
    await loadContent(instance.id, 'mod');
  }

  async function stepBisect(crashed: boolean) {
    const next = crashed ? bisectTestHalf : bisectRestHalf;
    bisectStep += 1;
    await applyBisectSplit(next);
  }

  async function resetBisect(disableCulprit = false) {
    if (!instance) return;
    const origDisabledSet = new Set(bisectOrigDisabled.map((f) => f.replace(/\.disabled$/, '')));
    const allBases = installed.map((m) => m.file.replace(/\.disabled$/, ''));
    const enableBack = allBases.filter((b) => !origDisabledSet.has(b) && !(disableCulprit && b === bisectCulprit));
    const disableBack = allBases.filter((b) => origDisabledSet.has(b) || (disableCulprit && b === bisectCulprit));
    await api.setContentEnabledBatch('instance', instance.id, 'mod', enableBack, true);
    await api.setContentEnabledBatch('instance', instance.id, 'mod', disableBack, false);
    bisectActive = false;
    bisectCulprit = null;
    await loadContent(instance.id, 'mod');
    onToast(disableCulprit ? 'Проблемный мод отключён, остальные восстановлены' : 'Исходный список модов восстановлен', 'ok');
  }
</script>

<svelte:window
  onpointerdown={(e) => {
    const target = e.target as HTMLElement | null;
    if (target?.closest('.more-menu-wrap')) return;
    moreMenuOpen = false;
    diagMenuOpen = false;
    rowMenuFile = null;
  }}
  onkeydown={(e) => {
    if (e.key === 'Escape') {
      moreMenuOpen = false;
      diagMenuOpen = false;
      rowMenuFile = null;
    }
  }}
/>

{#if !instance || !draft}
  <div class="empty">
    <h2 style="color:var(--text-primary);font-size:17px;margin-bottom:8px">Нет выбранного профиля</h2>
    <p class="hint" style="max-width:440px;margin:0 auto 16px">
      Создайте чистый профиль Vanilla / Fabric / Quilt / NeoForge / Forge или импортируйте сборку в формате .mrpack, CurseForge .zip или Prism.
    </p>
    <p class="hint">Используйте «Создать профиль» (+) или «Импорт сборки» в списке профилей слева.</p>
  </div>
{:else}
  <div class="srv-tabs-bar" hidden={openedContent !== null}>
    <div class="seg" style="flex:1">
      <button type="button" aria-pressed={activeTab === 'overview'} class:active={activeTab === 'overview'} onclick={() => (activeTab = 'overview')}>
        Обзор
      </button>
      <button type="button" aria-pressed={activeTab === 'content'} class:active={activeTab === 'content'} onclick={() => (activeTab = 'content')}>
        Контент ({installed.length})
      </button>
      <button type="button" aria-pressed={activeTab === 'logs'} class:active={activeTab === 'logs'} onclick={() => (activeTab = 'logs')}>
        Логи и краши
      </button>
      <button type="button" aria-pressed={activeTab === 'settings'} class:active={activeTab === 'settings'} onclick={() => (activeTab = 'settings')}>
        Настройки профиля
      </button>
    </div>
  </div>

  {#if activeTab === 'overview'}
    <div class="view-scroll">
      <div class="card">
        <div class="stage-head">
          <div class="stage-head-left profile-identity">
            <div class="stage-emblem">
              {#if instance.icon}
                <img src={instance.icon} alt={instance.name} />
              {:else}
                {instance.loader.slice(0, 2).toUpperCase()}
              {/if}
            </div>
            <div style="min-width:0">
              <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap">
                <div class="stage-title">{instance.name}</div>
                <span
                  class="badge"
                  class:on={instance.status === 'running'}
                  class:warn={instance.status === 'preparing'}
                  class:off={instance.status === 'stopped'}
                >
                  {instance.status === 'running' ? 'Запущен' : instance.status === 'preparing' ? 'Подготовка' : 'Остановлен'}
                </span>
              </div>
              <div class="stage-sub">
                Minecraft {instance.mcVersion} • {instance.loader}
                {#if instance.loaderVersion}
                  {instance.loaderVersion}
                {/if}
                {#if instance.sourceServerId != null}
                  <div>Копия сборки S{instance.sourceServerId} · Моды не обновляются автоматически</div>
                {/if}
              </div>
              <button
                type="button"
                class="btn-primary profile-play"
                disabled={launching || instance.status !== 'stopped'}
                onclick={() => launch(null)}
              >
                {@html ICONS.play}
                <span>{instance.status === 'running' ? 'Запущено' : instance.status === 'preparing' ? 'Подготовка...' : 'Играть'}</span>
              </button>
            </div>
          </div>

          <div class="more-menu-wrap">
            <button
              type="button"
              class="btn-secondary"
              style="padding:0 10px"
              aria-label="Дополнительные действия"
              data-tip="Клонировать, ярлык, пакет для друга, открыть папку или удалить"
              onclick={() => (moreMenuOpen = !moreMenuOpen)}
            >
              {@html ICONS.dots}
            </button>

            {#if moreMenuOpen}
              <div class="more-menu">
                <button type="button" disabled={cloning} onclick={cloneProfile}>
                  Клонировать профиль
                </button>
                <button type="button" onclick={openFriendExport}>
                  Пакет для друга (.mrpack)
                </button>
                <button type="button" onclick={() => { moreMenuOpen = false; shortcutModalOpen = true; }}>
                  Ярлык на рабочий стол (.lnk)
                </button>
                <button type="button" onclick={openInstanceFolder}>
                  Открыть папку профиля
                </button>
                <div class="more-sep"></div>
                <button
                  type="button"
                  class="danger"
                  disabled={instance.status !== 'stopped'}
                  onclick={requestRemoveInstance}
                >
                  Удалить профиль
                </button>
              </div>
            {/if}
          </div>
        </div>

        <div class="stats" style="margin-top:14px">
          <div class="stat">
            <div class="stat-v tnum">{(instance.ramMb / 1024).toFixed(1)} GB</div>
            <div class="stat-l">Память</div>
          </div>
          <div class="stat">
            <div class="stat-v tnum">{instance.cpuLimit}%</div>
            <div class="stat-l">Лимит CPU</div>
          </div>
          <div class="stat">
            <div class="stat-v tnum">{instance.width}×{instance.height}</div>
            <div class="stat-l">Окно</div>
          </div>
          <div class="stat">
            <div class="stat-v tnum">{formatPlayTime(instance.playTimeSec)}</div>
            <div class="stat-l">В игре</div>
          </div>
        </div>
      </div>

      <div class="card">
        <h3>
          <span>Связанный выделенный сервер</span>
          {#if companionServer}
            <span class="badge" class:on={companionServer.status === 'running'} class:off={companionServer.status !== 'running'}>
              {companionServer.status === 'running' ? 'Онлайн' : 'Остановлен'}
            </span>
          {/if}
        </h3>

        {#if companionServer}
          <div class="companion-strip">
            <div style="min-width:0">
              <div style="font-size:13.5px;font-weight:700;color:var(--text-primary)">{companionServer.name}</div>
              <div class="sz mono" style="color:var(--text-muted);margin-top:2px">
                {companionServer.core} {companionServer.mcVersion} •
                {friendAddrOptions[0]?.label} {friendAddrOptions[0]?.address}
              </div>
            </div>
            <div style="display:flex;gap:8px;flex-wrap:wrap">
              <button
                type="button"
                class="btn-secondary mini"
                disabled={launching || instance.status !== 'stopped'}
                onclick={() => launch(companionServer.id)}
                data-tip="Запускает игру и сразу подключает к этому серверу (QuickPlay)"
              >
                {@html ICONS.play}
                <span>Зайти на :{companionServer.port}</span>
              </button>
              <button
                type="button"
                class="btn-secondary mini"
                disabled={syncing}
                onclick={syncCompanion}
                data-tip="Копирует моды на сервер с учётом ручных отметок и автофильтра"
                aria-busy={syncing}
              >
                {@html ICONS.sync}
                <span>{syncing ? 'Синхронизация...' : 'Синхронизировать'}</span>
              </button>
              <button type="button" class="btn-secondary mini" onclick={() => onOpenServer(companionServer.id)}>
                {@html ICONS.servers}
                <span>Открыть сервер</span>
              </button>
            </div>
          </div>
        {:else}
          <div class="companion-strip">
            <div class="hint">У этого профиля пока нет связанного сервера для совместной игры по LAN / Radmin VPN.</div>
            <button type="button" class="btn-secondary" disabled={syncing} onclick={syncCompanion} aria-busy={syncing}>
              {@html ICONS.sync}
              <span>{syncing ? 'Создание...' : 'Создать сервер из сборки'}</span>
            </button>
          </div>
        {/if}
      </div>

      <div class="card">
        <h3>
          <span>Хранилище профиля</span>
          {#if storage}<span class="hint tnum">{formatBytes(storage.totalBytes)}</span>{/if}
        </h3>
        {#if storage && storage.parts.length}
          <div class="storage-parts">
            {#each storage.parts as part (part.key)}
              <span class="storage-chip">{STORAGE_LABELS[part.key] ?? part.key}: <b class="tnum">{formatBytes(part.bytes)}</b></span>
            {/each}
          </div>
        {:else}
          <p class="hint">{storage ? 'Папка профиля пуста или данные ещё не созданы.' : 'Подсчёт размера профиля...'}</p>
        {/if}
        <div class="storage-actions">
          <button type="button" class="btn-secondary mini" onclick={openInstanceFolder}>Открыть папку .minecraft</button>
          <button type="button" class="btn-secondary mini" class:armed={storageClearArmed}
            disabled={instance.status !== 'stopped' || storageClearing}
            data-tip={instance.status !== 'stopped' ? 'Сначала закройте Minecraft' : 'Удаляет файлы logs и crash-reports внутри папки профиля'}
            onclick={() => void clearProfileLogs()}>
            {storageClearing ? 'Очистка...' : storageClearArmed ? 'Подтвердить очистку' : 'Очистить логи и краши'}
          </button>
        </div>
      </div>
    </div>
  {:else if activeTab === 'content'}
    <div class="view-scroll" bind:this={contentList} hidden={openedContent !== null}>
      <div class="card">
        <h3>
          <span>Контент профиля ({filteredInstalled.length})</span>
          <div style="display:flex;gap:6px;flex-wrap:wrap">
            {#if contentTab === 'mod'}
              <div class="more-menu-wrap">
                <button type="button" class="btn-secondary mini" aria-expanded={diagMenuOpen} onclick={() => (diagMenuOpen = !diagMenuOpen)}>
                  Диагностика
                </button>
                {#if diagMenuOpen}
                  <div class="more-menu" style="top:36px">
                    <button type="button" disabled={sideChecking} onclick={() => { diagMenuOpen = false; void checkModSides(); }}>
                      {sideChecking ? 'Проверка...' : 'Проверить сторону модов'}
                    </button>
                    <button type="button" onclick={() => { diagMenuOpen = false; bisectActive ? void resetBisect(false) : void startBisect(); }}>
                      {bisectActive ? 'Сбросить 50/50' : 'Поиск вылета 50/50'}
                    </button>
                  </div>
                {/if}
              </div>
            {/if}
            <button type="button" class="btn-primary mini" onclick={() => onOpenCatalogFor(contentTab)}>
              {@html ICONS.plus}
              <span>Из каталога</span>
            </button>
          </div>
        </h3>

        {#if pendingCf.length > 0}
          <div
            style={`margin-bottom:10px;padding:10px 12px;border-radius:8px;background:${dragHovering ? 'rgba(255,212,92,0.08)' : 'var(--bg-input)'};border:1px solid ${dragHovering ? 'var(--accent-primary)' : 'rgba(255,212,92,0.45)'}`}
          >
            <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;margin-bottom:6px">
              <div style="font-size:12px;font-weight:700;color:var(--accent-primary)">
                Требуется скачать с CurseForge ({pendingCf.length})
              </div>
              <div style="display:flex;gap:6px;flex-wrap:wrap">
                <button type="button" class="btn-secondary mini" onclick={toggleBrowserQueue}>
                  {queueActive ? 'Стоп очередь' : 'Очередь'}
                </button>
                <button type="button" class="btn-secondary mini" disabled={collectingPending} onclick={collectFromDownloads} aria-busy={collectingPending}>
                  {collectingPending ? 'Поиск...' : 'Проверить'}
                </button>
                <button type="button" class="btn-secondary mini" onclick={dismissPending} aria-label="Скрыть" data-tip="Скрыть">×</button>
              </div>
            </div>
            <p class="hint" style="margin:0 0 6px">Откройте страницу файла и нажмите Download. Если сайт не открывается во встроенном окне, используйте браузер и затем «Проверить».</p>
            <div style="max-height:110px;overflow-y:auto;display:flex;flex-direction:column;gap:4px">
              {#each pendingCf as pf (pf.fileId)}
                <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;font-size:11.5px;padding:4px 6px;border-radius:5px;background:var(--bg-surface);border:1px solid var(--border-subtle)">
                  <span style="min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap">
                    {pf.modName} <span class="mono" style="color:var(--text-muted)">({pf.fileName})</span>
                  </span>
                  <div style="display:flex;gap:4px;flex-shrink:0">
                    <button
                      type="button"
                      class="btn-secondary mini"
                      onclick={() => instance && api.openCfWebviewDownloader(instance.id, pf.fileId).catch((e) => onToast(String(e), 'err'))}
                    >
                      В окне
                    </button>
                    <button type="button" class="btn-secondary mini" onclick={() => void openPendingUrl(pf.pageUrl || pf.downloadUrl)}>
                      В браузере
                    </button>
                  </div>
                </div>
              {/each}
            </div>
          </div>
        {/if}

        <div class="seg" style="margin-bottom:10px">
          <button type="button" aria-pressed={contentTab === 'mod'} class:active={contentTab === 'mod'} onclick={() => (contentTab = 'mod')}>Моды</button>
          <button type="button" aria-pressed={contentTab === 'shader'} class:active={contentTab === 'shader'} onclick={() => (contentTab = 'shader')}>Шейдеры</button>
          <button type="button" aria-pressed={contentTab === 'resourcepack'} class:active={contentTab === 'resourcepack'} onclick={() => (contentTab = 'resourcepack')}>Ресурсы</button>
          <button type="button" aria-pressed={contentTab === 'datapack'} class:active={contentTab === 'datapack'} onclick={() => (contentTab = 'datapack')}>Датапаки</button>
        </div>

        {#if bisectActive && contentTab === 'mod'}
          <div class="bisect-box">
            {#if bisectCulprit}
              <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap">
                <div>
                  <div style="font-weight:800;color:var(--accent-primary)">Найден вероятный виновник вылета:</div>
                  <div class="mono" style="color:var(--text-primary);margin-top:2px">{bisectCulprit}</div>
                </div>
                <div style="display:flex;gap:6px">
                  <button type="button" class="btn-danger mini" onclick={() => void resetBisect(true)}>Отключить его и вернуть все остальные</button>
                </div>
              </div>
            {:else}
              <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap">
                <div style="font-weight:700;color:var(--accent-primary)">
                  Поиск 50/50 · Шаг {bisectStep} · Подозреваемых: {bisectSuspects.length} (включено {bisectTestHalf.length})
                </div>
                <div style="display:flex;gap:6px;flex-wrap:wrap">
                  <button type="button" class="btn-danger mini" onclick={() => void stepBisect(true)}>Крашится</button>
                  <button type="button" class="btn-secondary mini" style="color:var(--semantic-success)" onclick={() => void stepBisect(false)}>Работает</button>
                </div>
              </div>
              <div class="hint" style="margin-top:4px">
                Половина модов временно отключена. На вкладке «Обзор» нажмите «Играть» под названием профиля. Затем вернитесь в «Контент» и отметьте результат.
              </div>
            {/if}
          </div>
        {/if}

        <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;margin-bottom:10px">
          {#if filteredInstalled.length > 0}
            <label style="display:inline-flex;align-items:center;gap:5px;font-size:11.5px;color:var(--text-secondary);cursor:pointer">
              <input
                type="checkbox"
                checked={selectedFiles.length > 0 && selectedFiles.length === filteredInstalled.length}
                onchange={toggleSelectAll}
              />
              <span>Все</span>
            </label>
          {/if}
          <input class="inp" style="flex:1;min-width:180px;padding:6px 10px" placeholder="Фильтр по названию или .jar..." bind:value={contentSearch} />
          {#if selectedFiles.length > 0}
            <div style="display:flex;align-items:center;gap:5px">
              <span class="hint mono" style="color:var(--accent-primary);font-weight:700">Выбрано: {selectedFiles.length}</span>
              <button type="button" class="btn-secondary mini" disabled={batchBusy} onclick={() => void runBatch('enable')}>Вкл</button>
              <button type="button" class="btn-secondary mini" disabled={batchBusy} onclick={() => void runBatch('disable')}>Выкл</button>
              <button type="button" class="btn-danger mini" style="height:30px;padding:0 9px;font-size:11px" disabled={batchBusy} onclick={() => void runBatch('delete')}>Удалить</button>
            </div>
          {/if}
        </div>

        {#if loadingContent}
          <div class="hint" style="padding:14px 4px">Загрузка списка файлов...</div>
        {:else if filteredInstalled.length === 0}
          <div class="empty">
            {installed.length === 0 ? 'В этой папке пока пусто.' : 'Ничего не найдено по фильтру.'}
          </div>
        {:else}
          {#each filteredInstalled as item (item.file)}
            <div class="inst-item" class:off={!item.enabled}>
              <input
                type="checkbox"
                aria-label={`Выбрать ${item.file}`}
                checked={selectedFiles.includes(item.file)}
                onchange={() => toggleSelectFile(item.file)}
              />
              <button type="button" class="mod-row-ico" aria-label={`Открыть описание: ${item.title || item.file}`}
                onclick={(e) => openDescription(item, e.currentTarget)}>
                {#if item.iconData}
                  <img src={item.iconData} alt="" />
                {:else}
                  {(item.title || item.file).slice(0, 2).toUpperCase()}
                {/if}
              </button>
              <div style="min-width:0;flex:1">
                <div class="nm">
                  <button type="button" class="project-name" data-tip="ПКМ — скопировать ссылку на проект" oncontextmenu={e => copyLink(e, item)} onclick={(e) => openDescription(item, e.currentTarget)}>{item.title || item.file}</button>
                  {#if item.versionNumber}
                    <span class="mono" style="color:var(--text-muted);font-weight:500;font-size:11px;margin-left:5px">{item.versionNumber}</span>
                  {/if}
                </div>
                <div class="sz">{item.file} • {(item.sizeBytes / 1024).toFixed(0)} KB{item.versionPinned ? ' · Версия закреплена' : ''}</div>
                {#if contentTab === 'mod' && sideReports[item.file] && item.sha1 && sideReports[item.file].sha1 === item.sha1}
                  {@const report = sideReports[item.file]}
                  <div class="sz" style="white-space:normal;overflow-wrap:anywhere">
                    Объявлено: {report.side === 'client' ? 'клиент' : report.side === 'server' ? 'сервер' : report.side === 'both' ? 'клиент и сервер' : 'неизвестно'} · {report.reason}
                    {#each report.warnings as warning}<br /><span style="color:var(--accent-primary)">{warning}</span>{/each}
                  </div>
                {/if}
              </div>

              {#if contentTab === 'mod' && companionServer}
                <div class="seg" style="padding:2px;gap:2px" data-tip="Сторона мода при синхронизации на выделенный сервер">
                  {#each [
                    ['auto', 'Авто'],
                    ['client', 'Клиент'],
                    ['server', 'Сервер'],
                    ['both', 'Оба'],
                  ] as [sv, sl]}
                    <button
                      type="button"
                      aria-pressed={(item.sideOverride || 'auto') === sv}
                      class:active={(item.sideOverride || 'auto') === sv}
                      style="padding:3px 7px;font-size:11px"
                      onclick={() => void changeModSide(item.file, sv as ModSideOverride)}
                    >
                      {sl}
                    </button>
                  {/each}
                </div>
              {/if}

              <div class="inst-actions">
                {#if contentTab === 'mod' && /\.jar(?:\.disabled)?$/i.test(item.file)}
                  <ModVersionPicker {item} targetKind="instance" targetId={instance.id} loader={instance.loader} mcVersion={instance.mcVersion}
                    destination={`Профиль: ${instance.name}`} blocked={instance.status !== 'stopped' || launching ? 'Сначала закройте Minecraft' : bisectActive ? 'Сначала завершите поиск вылета 50/50' : batchBusy || syncing ? 'Завершите операцию с модами' : ''}
                    onChanged={id => { if (instanceId === id && contentTab === 'mod') void loadContent(id, 'mod'); }} {onToast} />
                {/if}
                <div class="more-menu-wrap mod-row-menu">
                  <button
                    type="button"
                    class="row-actions-btn"
                    aria-label={`Действия с ${item.title || item.file}`}
                    aria-expanded={rowMenuFile === item.file}
                    onclick={() => (rowMenuFile = rowMenuFile === item.file ? null : item.file)}
                  >
                    {@html ICONS.dots}
                  </button>
                  {#if rowMenuFile === item.file}
                    <div class="more-menu" style="top:34px">
                      <button type="button" onclick={() => { rowMenuFile = null; void toggleFile(item.file); }}>
                        {item.enabled ? 'Отключить' : 'Включить'}
                      </button>
                      <button type="button" class="danger" onclick={() => { rowMenuFile = null; void deleteFile(item.file); }}>
                        Удалить
                      </button>
                    </div>
                  {/if}
                </div>
              </div>
            </div>
          {/each}
        {/if}
      </div>
    </div>
    {#if openedContent}
      {@const item = openedContent.item}
      <CatalogProjectPage onCopy={e => copyLink(e, item)}
        project={{ title: item.title || item.file, iconUrl: item.iconData }}
        reference={openedContent.reference} typeLabel="Контент профиля"
        backLabel="Назад к контенту профиля" destination={`Профиль: ${instance.name}`}
        onBack={backToContent} {onToast}
      >
        <span class="hint">{item.enabled ? 'Включён' : 'Отключён'}{item.versionNumber ? ` · ${item.versionNumber}` : ''}</span>
      </CatalogProjectPage>
    {/if}
  {:else if activeTab === 'logs'}
    <div class="console-full-card">
      <div class="console-toolbar">
        <span style="font-size:12px;font-weight:800;color:var(--text-primary)">Логи запуска и диагностика крашей</span>
        <div style="display:flex;gap:6px;flex-wrap:wrap">
          <button type="button" class="btn-secondary mini" onclick={() => void saveTextLog(`hostdeck-${instance.id}-latest.log`, logs)}>Сохранить лог</button>
          <button type="button" class="btn-secondary mini" onclick={() => void openCrashReports('instance', instance.id)}>Открыть crash-reports</button>
          <button type="button" class="btn-secondary mini" onclick={onClearLogs}>Очистить</button>
        </div>
      </div>
      <div style="padding:10px 14px;border-bottom:1px solid var(--border-subtle);background:var(--bg-card2)">
        <CrashBanner
          kind="instance"
          targetId={instance.id}
          {logs}
          {onToast}
          onOpenMods={() => { contentTab = 'mod'; activeTab = 'content'; }}
        />
      </div>
      <div class="console-body console-body-lg">
        {logs || 'Лог клиента появится здесь после запуска Minecraft...'}
      </div>
    </div>
  {:else}
    <div class="view-scroll">
      <div class="grid2">
        <div class="card">
          <h3>
            <span>Профиль и производительность</span>
            <button type="button" class="btn-primary mini" disabled={saving} onclick={saveSettings} aria-busy={saving}>
              {saving ? 'Сохранение...' : 'Сохранить'}
            </button>
          </h3>

          <div class="field">
            <label for="instName">Название профиля</label>
            <input id="instName" class="inp" bind:value={draft.name} />
          </div>

          <div class="field">
            <div style="font-size:11px;font-weight:700;color:var(--text-secondary);margin-bottom:5px">Иконка сборки</div>
            <div style="display:flex;align-items:center;gap:10px">
              <div class="stage-emblem" style="width:42px;height:42px">
                {#if instance.icon}
                  <img src={instance.icon} alt="" />
                {:else}
                  {instance.loader.slice(0, 2).toUpperCase()}
                {/if}
              </div>
              <button type="button" class="btn-secondary mini" onclick={pickIcon}>
                {@html ICONS.image}
                <span>Выбрать PNG / WEBP</span>
              </button>
              {#if instance.icon}
                <button type="button" class="btn-secondary mini" onclick={clearIcon}>Сброс</button>
              {/if}
            </div>
          </div>

          <div class="field">
            <label for="instRam">
              <span>Выделение RAM (Xmx)</span>
              <span class="val tnum">{draft.ramMb} MB</span>
            </label>
            <input id="instRam" type="range" min="512" max="16384" step="256" bind:value={draft.ramMb} />
          </div>

          <div class="field">
            <label for="instCpu">
              <span>Ограничение CPU клиента</span>
              <span class="val tnum">{draft.cpuLimit}%</span>
            </label>
            <input id="instCpu" type="range" min="20" max="100" step="5" bind:value={draft.cpuLimit} />
          </div>

          <div class="row2">
            <div class="field">
              <label for="instW">Ширина окна</label>
              <input id="instW" class="inp mono" type="number" min="640" max="3840" bind:value={draft.width} />
            </div>
            <div class="field">
              <label for="instH">Высота окна</label>
              <input id="instH" class="inp mono" type="number" min="480" max="2160" bind:value={draft.height} />
            </div>
          </div>

          <div class="field">
            <label for="instJava">Версия Java</label>
            <select id="instJava" class="inp" bind:value={draft.javaPath}>
              <option value={null}>Автовыбор (Temurin по версии MC)</option>
              {#each javas as j}
                <option value={j.path}>{j.label} (Java {j.major})</option>
              {/each}
            </select>
          </div>

          <div class="field">
            <label for="instPreset">Пресет JVM-флагов</label>
            <select
              id="instPreset"
              class="inp"
              value={jvmPreset}
              onchange={(e) => applyJvmPreset((e.currentTarget as HTMLSelectElement).value)}
            >
              {#each CLIENT_JVM_PRESETS as p}
                <option value={p.id}>{p.label}</option>
              {/each}
            </select>
          </div>

          <div class="field">
            <label for="instJvm">Аргументы JVM</label>
            <input
              id="instJvm"
              class="inp mono"
              placeholder="-XX:+UseG1GC"
              bind:value={draft.jvmArgs}
              oninput={() => (jvmPreset = detectJvmPresetId(draft?.jvmArgs, CLIENT_JVM_PRESETS))}
            />
          </div>
        </div>

        <div class="card">
          <h3>Шаблон настроек и совместимость</h3>

          <div class="field">
            <label for="tplSrcSel">Перенести options.txt и servers.dat из другого профиля</label>
            {#if otherInstances.length === 0}
              <div class="hint">Создайте ещё один профиль, чтобы копировать управление и список серверов.</div>
            {:else}
              <div style="display:flex;gap:8px;margin-bottom:8px">
                <select id="tplSrcSel" class="inp" bind:value={tplSourceId}>
                  {#each otherInstances as o}
                    <option value={o.id}>{o.name} ({o.mcVersion})</option>
                  {/each}
                </select>
                <button type="button" class="btn-secondary mini" disabled={copyingTpl} onclick={applyTemplateFromOther} aria-busy={copyingTpl}>
                  {copyingTpl ? '...' : 'Перенести'}
                </button>
              </div>
              <div style="display:flex;gap:14px;font-size:12px;color:var(--text-secondary)">
                <label style="display:inline-flex;gap:5px;align-items:center;margin:0;cursor:pointer">
                  <input type="checkbox" bind:checked={tplOptions} />
                  <span>options.txt (бинды, звук)</span>
                </label>
                <label style="display:inline-flex;gap:5px;align-items:center;margin:0;cursor:pointer">
                  <input type="checkbox" bind:checked={tplServers} />
                  <span>servers.dat</span>
                </label>
              </div>
            {/if}
          </div>

          <div class="switch-row" style="margin-top:14px" data-tip={draft.loader === 'fabric' || draft.loader === 'quilt'
            ? 'Мод Fabric/Quilt: статус локального сервера по 127.0.0.1'
            : 'Java-агент: работает без модов на любом загрузчике'}>
            <div>
              <div class="sw-label">Встроенный мониторинг HostDeck</div>
            </div>
            <Switch checked={draft.companionModEnabled} label="Встроенный мониторинг HostDeck"
              onToggle={() => { if (draft) draft.companionModEnabled = !draft.companionModEnabled; }} />
          </div>
        </div>
      </div>
    </div>
  {/if}
{/if}

{#if confirmDeleteOpen && instance}
  <Modal label="Удалить профиль" onClose={() => (confirmDeleteOpen = false)}>
    <h2>Удалить профиль «{instance.name}»?</h2>
    <p class="hint">Файлы профиля, включая миры, конфиги и моды, будут удалены без возможности восстановления.</p>
    <div class="modal-actions">
      <button type="button" class="btn-secondary" onclick={() => (confirmDeleteOpen = false)}>Отмена</button>
      <button type="button" class="btn-danger" onclick={removeInstance}>Удалить профиль</button>
    </div>
  </Modal>
{/if}

{#if friendModalOpen && instance}
  <Modal label="Пакет для друга" onClose={() => (friendModalOpen = false)}>
      <h2>Экспорт «Пакет для друга» (.mrpack)</h2>
      <div class="sub">Собирает моды, конфиги, ресурспаки и шейдеры профиля «{instance.name}» в архив .mrpack</div>
      {#if inviteServer}
        <label style="display:flex;align-items:center;gap:8px;margin-bottom:10px;font-size:12.5px;cursor:pointer">
          <input type="checkbox" bind:checked={friendEmbedServer} />
          <span>Вшить адрес сервера в список серверов игры (servers.dat)</span>
        </label>
        {#if friendEmbedServer}
          <div class="field">
            <label for="frAddr">Адрес приглашения</label>
            <select id="frAddr" class="inp mono" bind:value={friendAddrChoice}>
              {#each friendAddrOptions as opt}
                <option value={opt.address}>{opt.label}: {opt.address}{opt.note ? ` (${opt.note})` : ''}</option>
              {/each}
            </select>
          </div>
        {/if}
      {:else}
        <div class="hint">Связанного сервера пока нет — экспорт создаст стандартный .mrpack.</div>
      {/if}
      <div class="modal-actions">
        <button type="button" class="btn-secondary" onclick={() => (friendModalOpen = false)}>Отмена</button>
        <button type="button" class="btn-primary" disabled={exporting} onclick={submitFriendExport} aria-busy={exporting}>
          {exporting ? 'Упаковка...' : 'Сохранить .mrpack'}
        </button>
      </div>
  </Modal>
{/if}

{#if shortcutModalOpen && instance}
  <Modal label="Ярлык на рабочий стол" onClose={() => (shortcutModalOpen = false)}>
      <h2>Ярлык на рабочий стол (.lnk)</h2>
      <div class="sub">Создаёт ярлык запуска «{instance.name}» одним кликом</div>
      {#if companionServer}
        <label style="display:flex;align-items:center;gap:8px;font-size:12.5px;cursor:pointer">
          <input type="checkbox" bind:checked={shortcutQuickPlay} />
          <span>Автоподключение к серверу :{companionServer.port} (QuickPlay)</span>
        </label>
      {/if}
      <div class="modal-actions">
        <button type="button" class="btn-secondary" onclick={() => (shortcutModalOpen = false)}>Отмена</button>
        <button type="button" class="btn-primary" onclick={createShortcut}>Создать ярлык</button>
      </div>
  </Modal>
{/if}

<style>
  [hidden] { display: none; }
  .mod-row-ico:hover { border-color: var(--accent-primary); }
  .profile-identity { align-items: flex-start; }
  .profile-play { margin-top: 8px; }
  .storage-parts { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 4px; }
  .storage-chip { padding: 3px 8px; border: 1px solid var(--border-subtle); border-radius: 99px; background: var(--bg-elevated); color: var(--text-secondary); font-size: 11px; }
  .storage-chip b { color: var(--text-primary); font-weight: 700; }
  .storage-actions { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 10px; }
  .storage-actions .armed { color: #ff7474; border-color: #ff7474; background: #ff747426; }
</style>
