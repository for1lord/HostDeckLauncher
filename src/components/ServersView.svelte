<script lang="ts">
  import type { RepairActions } from '../lib/missingMods';
  import type { CommandWord } from '../lib/serverCommands';
  import { coreNames, serverStatusLabel } from '../lib/serverStatus';
  import { tick, untrack } from 'svelte';
  import { installedDescriptionRef } from '../lib/installedProject';
  import { copyProjectLink, installedPageUrl } from '../lib/projectLinks';
  import { api } from '../lib/api';
  import { isModLoader } from '../lib/catalogBrowse';
  import { ICONS } from '../lib/icons';
  import { detectJvmPresetId, SERVER_JVM_PRESETS } from '../lib/jvmPresets';
  import { autoUpdateModsBeforeLaunch } from '../lib/modUpdater';
  import type {
    CatalogDescriptionRef,
    InstalledMod,
    JavaRuntime,
    NetworkInfo,
    PortProbeResult,
    ServerCoreStatus,
    ServerEntry,
    ServerResources,
    ServerTab,
  } from '../lib/types';
  import NetworkView from './NetworkView.svelte';
  import Modal from './Modal.svelte';
  import ServerConsolePanel from './ServerConsolePanel.svelte';
  import ServerFilesPanel from './ServerFilesPanel.svelte';
  import CatalogProjectPage from './CatalogProjectPage.svelte';
  import ServerPropertiesPanel from './ServerPropertiesPanel.svelte';

  interface Props {
    repairActions: RepairActions;
    contentRevision: number;
    onRefreshFiles: (serverId: string) => void;
    server: ServerEntry | null;
    javas: JavaRuntime[];
    network: NetworkInfo;
    refreshingNetwork: boolean;
    onRefreshNetwork: () => void;
    autoUpdateMods?: boolean;
    activeTab: ServerTab;
    onSelectTab: (tab: ServerTab) => void;
    wanOpen?: boolean | null;
    onProbeUpdated: (serverId: number, res: PortProbeResult) => void;
    logs: string;
    onClearLogs: () => void;
    onRefreshServer: (srv: ServerEntry) => void;
    onServerIconChanged: (serverId: number, icon: string | null) => void;
    discoveredCommands: CommandWord[];
    onDiscoveredCommands: (serverId: number, commands: CommandWord[]) => void;
    onQuickCommandsChanged: (serverId: number, commands: string[]) => void;
    installingCore: boolean;
    creatingClient: boolean;
    onCreateClient: (serverId: number) => void;
    onInstallCore: (id: number, core: string, mc: string, eula: boolean) => Promise<void>;
    onDeleted: (id: number) => void;
    onOpenCatalogForServer: (projectType: string) => void;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let {
    repairActions,
    contentRevision,
    onRefreshFiles,
    server,
    javas,
    network,
    refreshingNetwork,
    onRefreshNetwork,
    autoUpdateMods = false,
    activeTab,
    onSelectTab,
    wanOpen = null,
    onProbeUpdated,
    logs,
    onClearLogs,
    onRefreshServer,
    onServerIconChanged,
    discoveredCommands,
    onDiscoveredCommands,
    onQuickCommandsChanged,
    installingCore,
    creatingClient,
    onCreateClient,
    onInstallCore,
    onDeleted,
    onOpenCatalogForServer,
    onToast,
  }: Props = $props();

  type ContentKind = 'mod' | 'plugin';
  let openedContent = $state.raw<{ serverId: number; item: InstalledMod; kind: ContentKind; reference: CatalogDescriptionRef | null; opener: HTMLButtonElement; scrollTop: number } | null>(null);
  let inspector = $state<HTMLDivElement | null>(null);
  let currentContent = $derived(activeTab === 'mods' && openedContent?.serverId === server?.id ? openedContent : null);
  let previousTarget = '';
  $effect(() => {
    const key = `${server?.id ?? ''}|${activeTab}`;
    if (key !== previousTarget) { previousTarget = key; untrack(() => { openedContent = null; }); }
  });
  function openDescription(item: InstalledMod, kind: ContentKind, opener: HTMLButtonElement) {
    if (!server) return;
    openedContent = { serverId: server.id, item, kind, reference: installedDescriptionRef(item), opener, scrollTop: inspector?.scrollTop ?? 0 };
  }
  async function backToFiles() {
    const point = openedContent;
    openedContent = null;
    await tick();
    if (!point || point.serverId !== server?.id || activeTab !== 'mods') return;
    if (inspector?.isConnected) inspector.scrollTop = point.scrollTop;
    if (point.opener.isConnected) point.opener.focus({ preventScroll: true });
  }
  function copyLink(e: MouseEvent, item: InstalledMod, kind: ContentKind) {
    return copyProjectLink(e, () => installedPageUrl(item, kind), onToast);
  }

  function resourceDraft({ id, name, ramGb, cpuLimit, jvmArgs, javaPath }: ServerEntry): ServerResources {
    return { id, name, ramGb, cpuLimit, jvmArgs: jvmArgs ?? '', javaPath: javaPath ?? '' };
  }

  let draft = $state<ServerResources | null>(null);
  let draftDirty = $state(false);
  let coreChoice = $state('paper');
  let coreMc = $state('1.21.4');
  let coreVersions = $state<string[]>([]);
  let loadingCoreVersions = $state(false);
  let acceptEula = $state(true);
  let inspection = $state.raw<{ key: string; status?: ServerCoreStatus; error?: string } | null>(null);
  let inspectRevision = $state(0);
  // A metrics tick replaces the ServerEntry object but not its launch artifact.
  // Don't use the previous server's detected core while the new one is being inspected.
  let artifactKey = $derived(server ? JSON.stringify([server.id, server.core, server.mcVersion, server.loaderVersion, server.command]) : '');
  let currentInspection = $derived(inspection?.key === artifactKey ? inspection : null);
  let coreStatus = $derived(currentInspection?.status ?? null);
  let inspectError = $derived(currentInspection?.error ?? '');
  let actualCore = $derived(coreStatus?.state === 'detected' || coreStatus?.state === 'mismatch' ? coreStatus.core : null);
  let catalogBlocked = $derived(installingCore || !coreStatus || coreStatus.state === 'mismatch' || coreStatus.state === 'invalid');
  let moddedClient = $derived(isModLoader(actualCore?.name ?? server?.core ?? ''));
  let needsLoaderPin = $derived(moddedClient && !(actualCore?.loaderVersion || server?.loaderVersion));
  let serverBusy = $derived(installingCore || creatingClient);
  let saving = $state(false);
  let toggling = $state(false);
  let restarting = $state(false);
  let stoppingId = $state<number | null>(null);
  let deleting = $state(false);
  let backingUp = $state(false);
  let backupBusy = $state<'' | 'restore' | 'delete'>('');
  let restoreTarget = $state<string | null>(null);
  let backupDeleteArmed = $state('');
  let backupDeleteTimer: ReturnType<typeof setTimeout> | undefined;
  let moreMenuOpen = $state(false);
  let confirmAction = $state<'delete' | 'force' | null>(null);
  let cpuHistory = $state<number[]>([]);
  let chartEl = $state<HTMLCanvasElement | null>(null);
  let srvJvmPreset = $state('auto');

  // Bookkeeping that must not trigger the effects below.
  let draftFor: number | null = null;
  let coreSig = '';
  let coreVerReq = 0;

  $effect(() => {
    const srv = server;
    if (!srv) {
      untrack(() => {
        draftFor = null;
        draftDirty = false;
        coreSig = '';
        draft = null;
      });
      return;
    }

    const sid = srv.id;
    const savedCore = (srv.core || 'paper').toLowerCase();
    const sig = `${savedCore}|${srv.mcVersion}`;
    const cpuVal = srv.cpu;

    if (sid !== draftFor) {
      draftFor = sid;
      coreSig = sig;
      untrack(() => {
        draft = resourceDraft(srv);
        srvJvmPreset = detectJvmPresetId(srv.jvmArgs, SERVER_JVM_PRESETS);
        draftDirty = false;
        moreMenuOpen = false;
        confirmAction = null;
        restoreTarget = null;
        backupDeleteArmed = '';
        clearTimeout(backupDeleteTimer);
        cpuHistory = [];
        coreChoice = savedCore;
        coreMc = srv.mcVersion;
      });
    } else {
      if (sig !== coreSig) {
        coreSig = sig;
        untrack(() => {
          coreChoice = savedCore;
          coreMc = srv.mcVersion;
        });
      }
      if (!untrack(() => draftDirty)) {
        untrack(() => {
          draft = resourceDraft(srv);
          srvJvmPreset = detectJvmPresetId(srv.jvmArgs, SERVER_JVM_PRESETS);
        });
      }
    }

    untrack(() => {
      cpuHistory = [...cpuHistory.slice(-49), cpuVal];
    });
  });

  $effect(() => {
    const c = coreChoice;
    untrack(() => loadCoreVersions(c));
  });

  $effect(() => {
    const key = artifactKey;
    void inspectRevision;
    const id = untrack(() => server?.id);
    if (id === undefined || installingCore) {
      inspection = null;
      return;
    }
    let current = true;
    api.inspectServerCore(id)
      .then(status => { if (current) inspection = { key, status }; })
      .catch(err => { if (current) inspection = { key, error: String(err) }; });
    return () => { current = false; };
  });

  async function loadCoreVersions(core: string) {
    const req = ++coreVerReq;
    loadingCoreVersions = true;
    try {
      const list = await api.listServerVersions(core);
      if (req !== coreVerReq) return;
      // Update the options, not coreMc: switching core must not implicitly upgrade a world.
      coreVersions = list;
    } catch {
      if (req !== coreVerReq) return;
      coreVersions = [];
    } finally {
      if (req === coreVerReq) loadingCoreVersions = false;
    }
  }

  $effect(() => {
    const canvas = chartEl;
    const pts = cpuHistory;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const w = canvas.width;
    const h = canvas.height;
    ctx.clearRect(0, 0, w, h);
    ctx.fillStyle = '#141517';
    ctx.fillRect(0, 0, w, h);

    if (pts.length < 2) return;
    ctx.strokeStyle = '#ffd45c';
    ctx.lineWidth = 1.8;
    ctx.beginPath();
    pts.forEach((v, i) => {
      const x = (i / Math.max(1, pts.length - 1)) * w;
      const y = h - (Math.min(100, Math.max(0, v)) / 100) * (h - 8) - 4;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });
    ctx.stroke();
  });

  function formatUptime(sec: number): string {
    const m = Math.floor(sec / 60);
    const h = Math.floor(m / 60);
    if (h > 0) return `${h}ч ${m % 60}м`;
    if (m > 0) return `${m}м ${sec % 60}с`;
    return `${sec}с`;
  }

  function coreAllowsStart() {
    if (coreStatus && ['mismatch', 'invalid', 'missing'].includes(coreStatus.state)) {
      onToast('Запуск отменён: проверьте файл запуска в разделе «Обзор» и нажмите «Установить ядро».', 'err');
      onSelectTab('overview');
      inspectRevision++;
      return false;
    }
    return true;
  }

  async function toggleRun() {
    const srv = server;
    if (!srv || serverBusy || toggling || restarting || deleting || !['stopped', 'running'].includes(srv.status)) return;
    if (srv.status === 'stopped' && !coreAllowsStart()) return;
    moreMenuOpen = false;
    toggling = true;
    try {
      if (srv.status === 'running') {
        stoppingId = srv.id;
        await api.stopServer(srv.id);
        onToast('Сервер остановлен', 'ok');
      } else {
        if (draftDirty) {
          const ok = await saveServer(true);
          if (!ok) return;
        }
        if (autoUpdateMods) {
          await autoUpdateModsBeforeLaunch({
            targetKind: 'server',
            targetId: String(srv.id),
            mcVersion: srv.mcVersion,
            loader: srv.core.toLowerCase(),
            onToast,
          });
        }
        await api.startServer(srv.id);
        onToast(`Сервер ${srv.name} запускается`, 'ok');
      }
    } catch (e) {
      if (server?.id === srv.id) inspectRevision++;
      onToast(String(e), 'err');
    } finally {
      toggling = false;
      stoppingId = null;
    }
  }

  function requestForceStop() {
    moreMenuOpen = false;
    if (!server || server.status !== 'running' || serverBusy || toggling || restarting || deleting) return;
    confirmAction = 'force';
  }

  async function forceStopServer() {
    const srv = server;
    if (!srv || srv.status !== 'running' || serverBusy || toggling || restarting || deleting) return;
    confirmAction = null;
    toggling = true;
    try {
      await api.forceStopServer(srv.id);
      onToast('Сервер принудительно остановлен', 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      toggling = false;
    }
  }

  async function restartServer() {
    const srv = server;
    if (!srv || serverBusy || restarting || toggling || deleting || srv.status !== 'running') return;
    if (!coreAllowsStart()) return;
    moreMenuOpen = false;
    restarting = true;
    try {
      if (draftDirty) {
        const ok = await saveServer(true);
        if (!ok) return;
      }
      stoppingId = srv.id;
      await api.stopServer(srv.id);
      stoppingId = null;
      if (autoUpdateMods) {
        await autoUpdateModsBeforeLaunch({
          targetKind: 'server',
          targetId: String(srv.id),
          mcVersion: srv.mcVersion,
          loader: srv.core.toLowerCase(),
          onToast,
        });
      }
      await api.startServer(srv.id);
      onToast(`Сервер ${srv.name} перезапущен`, 'ok');
    } catch (e) {
      if (server?.id === srv.id) inspectRevision++;
      onToast(String(e), 'err');
    } finally {
      restarting = false;
      stoppingId = null;
    }
  }

  let iconBusy = $state(false);
  function minecraftIcon(source: string): Promise<string> {
    return new Promise((resolve, reject) => {
      const img = new Image();
      img.onerror = () => reject(new Error('Не удалось открыть изображение'));
      img.onload = () => {
        try {
          if (!img.naturalWidth || !img.naturalHeight || img.naturalWidth * img.naturalHeight > 40_000_000) {
            throw new Error('Размер изображения слишком велик');
          }
          const canvas = document.createElement('canvas');
          canvas.width = canvas.height = 64;
          const ctx = canvas.getContext('2d');
          if (!ctx) throw new Error('Не удалось обработать изображение');
          // Centre-crop to avoid distorting a non-square image.
          const side = Math.min(img.naturalWidth, img.naturalHeight);
          ctx.drawImage(img, (img.naturalWidth - side) / 2, (img.naturalHeight - side) / 2, side, side, 0, 0, 64, 64);
          resolve(canvas.toDataURL('image/png'));
        } catch (e) { reject(e); }
      };
      img.src = source;
    });
  }
  async function changeServerIcon(clear = false) {
    if (!server || iconBusy) return;
    const id = server.id;
    iconBusy = true;
    try {
      const path = clear ? null : await api.pickServerIcon();
      if (!clear && !path) return;
      const png = path ? await minecraftIcon(await api.readServerIconSource(path)) : null;
      const updated = await api.setServerIcon(id, png);
      onServerIconChanged(id, updated.icon ?? null);
      onToast(clear ? 'Иконка в HostDeck сброшена; иконка Minecraft сохранена' : 'Иконка обновлена. Для Minecraft перезапустите сервер и обновите список серверов.', 'ok');
    } catch (e) { onToast(String(e), 'err'); }
    finally { iconBusy = false; }
  }

  async function saveServer(silent = false): Promise<boolean> {
    if (!draft || !server) return false;
    saving = true;
    try {
      const updated = await api.updateServerResources({ ...draft });
      if (server?.id === updated.id) {
        draft = resourceDraft(updated);
        draftDirty = false;
      }
      onRefreshServer(updated);
      if (!silent) {
        onToast('Настройки сервера сохранены. Java применяется при следующем запуске.', 'ok');
      }
      return true;
    } catch (e) {
      onToast(String(e), 'err');
      return false;
    } finally {
      saving = false;
    }
  }

  async function installCore() {
    const id = server?.id;
    if (id === undefined || server?.status !== 'stopped' || serverBusy || toggling || restarting) return;
    await onInstallCore(id, coreChoice, coreMc.trim(), acceptEula);
  }

  async function makeBackup() {
    if (!server) return;
    backingUp = true;
    try {
      const resp = await api.backupServer(server.id);
      onRefreshServer(resp.server);
      onToast(`Создан бэкап ${resp.item.file} (${resp.item.sizeMb.toFixed(1)} MB)`, 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      backingUp = false;
    }
  }

  async function openBackupsFolder() {
    if (!server) return;
    try {
      await api.openServerBackupsFolder(server.id);
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  function requestRestoreBackup(file: string) {
    if (!server || server.status !== 'stopped' || backingUp || backupBusy) return;
    restoreTarget = file;
  }

  async function restoreBackup() {
    if (!server || !restoreTarget || backupBusy) return;
    const id = server.id, file = restoreTarget;
    backupBusy = 'restore';
    try {
      const updated = await api.restoreServerBackup(id, file);
      onRefreshServer(updated);
      restoreTarget = null;
      onToast(`Сервер восстановлен из ${file}. Прежнее состояние сохранено отдельным бэкапом.`, 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      backupBusy = '';
    }
  }

  async function deleteBackup(file: string) {
    if (!server || backingUp || backupBusy) return;
    if (backupDeleteArmed !== file) {
      backupDeleteArmed = file;
      clearTimeout(backupDeleteTimer);
      backupDeleteTimer = setTimeout(() => {
        if (backupDeleteArmed === file) backupDeleteArmed = '';
      }, 6000);
      return;
    }
    backupDeleteArmed = '';
    clearTimeout(backupDeleteTimer);
    backupBusy = 'delete';
    try {
      const updated = await api.deleteServerBackup(server.id, file);
      onRefreshServer(updated);
      onToast(`Бэкап ${file} удалён`, 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      backupBusy = '';
    }
  }

  function resetDraft() {
    if (!server) return;
    draft = resourceDraft(server);
    srvJvmPreset = detectJvmPresetId(server.jvmArgs, SERVER_JVM_PRESETS);
    draftDirty = false;
  }

  function requestRemoveServer() {
    moreMenuOpen = false;
    if (!server || serverBusy || toggling || restarting || deleting) return;
    confirmAction = 'delete';
  }

  async function removeServer() {
    if (!server || serverBusy || toggling || restarting || deleting) return;
    confirmAction = null;
    const id = server.id;
    deleting = true;
    try {
      await api.deleteServer(id);
      onDeleted(id);
      onToast('Сервер удалён', 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      deleting = false;
    }
  }
</script>

<svelte:window
  onfocus={() => inspectRevision++}
  onpointerdown={(e) => {
    const target = e.target as HTMLElement | null;
    if (!target?.closest('.more-menu-wrap')) moreMenuOpen = false;
  }}
  onkeydown={(e) => { if (e.key === 'Escape') moreMenuOpen = false; }}
/>

{#snippet coreDetection()}
  <div class="hint core-detection" class:core-warning={coreStatus?.state === 'mismatch' || coreStatus?.state === 'invalid'} aria-live="polite">
    {#if installingCore}Установка ядра…
    {:else if inspectError}Не удалось проверить ядро: {inspectError}
    {:else if !coreStatus}Проверка файла запуска…
    {:else if coreStatus.state === 'detected' || coreStatus.state === 'mismatch'}
      На диске: <b>{coreNames[coreStatus.core.name] ?? coreStatus.core.name}</b>{coreStatus.core.mcVersion ? ` ${coreStatus.core.mcVersion}` : ''}{coreStatus.core.loaderVersion ? ` (загрузчик ${coreStatus.core.loaderVersion})` : ''}.
      {#if coreStatus.state === 'mismatch'}В настройках: {coreNames[server?.core ?? ''] ?? server?.core} {server?.mcVersion}{server?.loaderVersion ? ` (загрузчик ${server.loaderVersion})` : ''}. Для замены нажмите «Установить ядро» в разделе «Обзор и ядро»{server?.status === 'running' ? ', предварительно остановив сервер' : ''}.{/if}
    {:else if coreStatus.state === 'missing'}Ядро ещё не установлено: файл запуска не найден.
    {:else if coreStatus.state === 'invalid'}Файл запуска повреждён. Переустановите ядро.
    {:else}Тип ядра не удалось определить по файлу запуска.{/if}
  </div>
{/snippet}

{#if !server || !draft}
  <div class="empty">
    <h2 style="color:var(--text-primary);font-size:17px;margin-bottom:8px">Нет встроенных серверов</h2>
    <p class="hint" style="max-width:460px;margin:0 auto 16px">
      Поднимите Paper, Purpur, Vanilla, Fabric, NeoForge или Forge сервер прямо в HostDeck Launcher с контролем CPU, RAM и чанков.
    </p>
    <p class="hint">Нажмите «Создать сервер» (+) в списке серверов слева.</p>
  </div>
{:else}
  <div class="srv-tabs-bar" style:display={currentContent ? 'none' : undefined}>
    <div class="seg" style="flex:1">
      <button type="button" aria-pressed={activeTab === 'overview'} class:active={activeTab === 'overview'} onclick={() => onSelectTab('overview')}>
        Обзор
      </button>
      <button type="button" aria-pressed={activeTab === 'console'} class:active={activeTab === 'console'} onclick={() => onSelectTab('console')}>
        Консоль и краши
      </button>
      <button type="button" aria-pressed={activeTab === 'properties'} class:active={activeTab === 'properties'} onclick={() => onSelectTab('properties')}>
        Свойства
      </button>
      <button type="button" aria-pressed={activeTab === 'mods'} class:active={activeTab === 'mods'} onclick={() => onSelectTab('mods')}>
        Моды и плагины
      </button>
      <button type="button" aria-pressed={activeTab === 'backups'} class:active={activeTab === 'backups'} onclick={() => onSelectTab('backups')}>
        Бэкапы
      </button>
      <button type="button" aria-pressed={activeTab === 'network'} class:active={activeTab === 'network'} onclick={() => onSelectTab('network')}>
        Сеть и туннели
      </button>
    </div>
  </div>

  {#if activeTab === 'network'}
    <NetworkView {server} {network} {wanOpen} {refreshingNetwork} {onRefreshNetwork} {onProbeUpdated} {onToast} />
  {:else if activeTab === 'console'}
    {#key server.id}
      <ServerConsolePanel {repairActions} {server} core={actualCore?.name ?? server.core} {logs} {onClearLogs} {onToast}
        discovered={discoveredCommands} onDiscovered={onDiscoveredCommands} onQuickChanged={onQuickCommandsChanged} />
    {/key}
  {:else if activeTab === 'properties'}
    <ServerPropertiesPanel
      {server}
      {onRefreshServer}
      {onToast}
    >
      {#snippet children()}
        {@render resourceCard()}
      {/snippet}
    </ServerPropertiesPanel>
    {#if draftDirty}
      <div class="apply-bar" role="status">
        <span class="hint">Есть несохранённые изменения ресурсов сервера</span>
        <div style="display:flex;gap:8px;flex-wrap:wrap">
          <button type="button" class="btn-secondary mini" disabled={saving} onclick={resetDraft}>Сбросить</button>
          <button type="button" class="btn-primary mini" disabled={saving} onclick={() => saveServer()} aria-busy={saving}>
            {saving ? 'Сохранение…' : 'Применить'}
          </button>
        </div>
      </div>
    {/if}
  {:else if activeTab === 'mods'}
    <div class="inspector" bind:this={inspector} hidden={currentContent !== null}>
      {#key server.id}
        <ServerFilesPanel
          serverId={String(server.id)}
          core={actualCore?.name ?? server.core}
          mcVersion={server.mcVersion} stopped={server.status === 'stopped' && !serverBusy && !toggling && !restarting}
          {catalogBlocked}
          {contentRevision} {onRefreshFiles} {onOpenCatalogForServer} onOpenDescription={openDescription} onCopyLink={copyLink} {onToast}
        >
          {#if catalogBlocked || coreStatus?.state === 'missing'}
            {@render coreDetection()}
          {/if}
        </ServerFilesPanel>
      {/key}
    </div>
    {#if currentContent}
      {@const content = currentContent}
      <CatalogProjectPage onCopy={e => copyLink(e, content.item, content.kind)}
        project={{ title: content.item.title || content.item.file, iconUrl: content.item.iconData }}
        reference={content.reference} typeLabel={content.kind === 'mod' ? 'Мод сервера' : 'Плагин сервера'}
        backLabel="Назад к файлам сервера" destination={`Сервер: ${server.name}`}
        onBack={backToFiles} {onToast}>
        <span class="hint">{content.item.enabled ? 'Включён' : 'Отключён'}{content.item.versionNumber ? ` · ${content.item.versionNumber}` : ''}</span>
      </CatalogProjectPage>
    {/if}
  {:else if activeTab === 'backups'}
    <div class="view-scroll">
      <div class="card">
        <header class="card-header">
          <h3>ZIP-бэкапы сервера ({server.backups.items.length})</h3>
          <div style="display:flex;gap:6px;flex-wrap:wrap">
            <button type="button" class="btn-secondary mini" onclick={openBackupsFolder}>Открыть папку</button>
            <button type="button" class="btn-primary mini" disabled={backingUp || Boolean(backupBusy) || serverBusy} onclick={makeBackup} aria-busy={backingUp}>
              {@html ICONS.download}
              <span>{backingUp ? 'Архивация...' : 'Создать бэкап сервера'}</span>
            </button>
          </div>
        </header>
        <p class="hint" style="margin-bottom:10px">Для согласованного снимка мира остановите игру и сервер перед копированием. Восстановление заменяет файлы сервера и сначала создаёт бэкап текущего состояния.</p>

        <div class="kv">
          <span>Последний бэкап</span>
          <span>{server.backups.last || '—'}</span>
        </div>
        <div class="kv">
          <span>Общий размер архивов</span>
          <span class="tnum">{server.backups.sizeMb.toFixed(1)} MB</span>
        </div>

        <div class="backup-list">
          {#if server.backups.items.length === 0}
            <div class="hint" style="padding:14px 0">Архивов бэкапов пока нет.</div>
          {:else}
            {#each server.backups.items as b (b.file)}
              <div class="backup-row" data-tip={b.mtime ? new Date(b.mtime * 1000).toLocaleString() : b.file}>
                <div class="backup-meta">
                  <span class="backup-file">{b.file}</span>
                  <span class="hint tnum">{b.mtime ? new Date(b.mtime * 1000).toLocaleString() : '—'} · {b.sizeMb.toFixed(1)} MB</span>
                </div>
                <div class="backup-actions">
                  <button type="button" class="btn-secondary mini"
                    aria-label={`Восстановить ${b.file}`}
                    disabled={server.status !== 'stopped' || backingUp || Boolean(backupBusy) || serverBusy}
                    data-tip={server.status !== 'stopped' ? 'Сначала остановите сервер' : 'Заменить файлы сервера содержимым этого архива'}
                    onclick={() => requestRestoreBackup(b.file)}>Восстановить</button>
                  <button type="button" class="btn-secondary mini" class:armed={backupDeleteArmed === b.file}
                    aria-label={`${backupDeleteArmed === b.file ? 'Подтвердить удаление' : 'Удалить'} ${b.file}`}
                    disabled={backingUp || Boolean(backupBusy) || serverBusy}
                    onclick={() => void deleteBackup(b.file)}>{backupDeleteArmed === b.file ? 'Точно удалить?' : 'Удалить'}</button>
                </div>
              </div>
            {/each}
          {/if}
        </div>
      </div>
    </div>
  {:else}
    <div class="view-scroll">
      <div class="card">
        <div class="stage-head">
          <div class="stage-head-left">
            <div class="stage-emblem" aria-hidden="true">{#if server.icon}<img src={server.icon} alt="" />{:else}{@html ICONS.servers}{/if}</div>
            <div style="min-width:0">
              <h2 class="stage-title">Состояние сервера</h2>
              <div class="stage-sub">
                {#if actualCore}{coreNames[actualCore.name] ?? actualCore.name} {actualCore.mcVersion ?? ''}{coreStatus?.state === 'mismatch' ? ' (не совпадает с настройками)' : ''}{:else}{coreNames[server.core] ?? server.core} {server.mcVersion}{/if} • порт {server.port} • слотов: {server.maxPlayers}
                {#if server.cpuLimitApplied}
                  • CPU {server.cpuLimitApplied.how}
                {/if}
              </div>
            </div>
          </div>

          <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap">
            {#if server.cpuLimitCheck}
              <span
                class="badge"
                class:on={server.cpuLimitCheck.ok}
                class:bad={!server.cpuLimitCheck.ok}
                data-tip="Проверка системного ограничителя CPU: удерживает сервер в пределах заданного процента нагрузки"
              >
                CPU cap {server.cpuLimitCheck.limit}% {server.cpuLimitCheck.ok ? 'OK' : 'превышен'}
              </span>
            {/if}
            <span
              class="badge"
              class:on={server.status === 'running'}
              class:warn={server.status === 'starting' || server.status === 'stopping'}
              class:off={server.status === 'stopped'}
            >
              {serverStatusLabel[server.status]}
            </span>
          </div>
        </div>

        <div class="stats" style="margin-top:12px">
          <div class="stat">
            <div class="stat-v tnum">{server.cpu.toFixed(1)}%</div>
            <div class="stat-l">CPU (лимит {server.cpuLimit}%)</div>
          </div>
          <div class="stat">
            <div class="stat-v tnum">{server.ramUseGb.toFixed(2)} / {server.ramGb} GB</div>
            <div class="stat-l">Память RAM</div>
          </div>
          <div class="stat">
            <div class="stat-v tnum">{server.diskGb.toFixed(2)} GB</div>
            <div class="stat-l">Размер на диске</div>
          </div>
          <div class="stat">
            <div class="stat-v tnum">{server.status === 'running' ? formatUptime(server.uptimeSec) : '—'}</div>
            <div class="stat-l">{server.pingMs ? `Пинг ${server.pingMs} мс` : 'Аптайм'}</div>
          </div>
        </div>

        <canvas
          bind:this={chartEl}
          width="680"
          height="46"
          style="width:100%;height:46px;margin-top:10px;border-radius:8px;border:1px solid var(--border-subtle)"
        ></canvas>

        <div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center;margin-top:12px">
          <button
            type="button"
            class={server.status === 'running' ? 'btn-danger' : 'btn-primary'}
            disabled={serverBusy || toggling || restarting || deleting || !['stopped', 'running'].includes(server.status)}
            onclick={toggleRun}
            aria-busy={stoppingId === server.id || server.status === 'stopping'}
          >
            {@html server.status === 'running' ? ICONS.stop : ICONS.play}
            <span>{stoppingId === server.id || server.status === 'stopping' ? 'Остановка и сохранение…' : server.status === 'running' ? 'Остановить сервер' : 'Запустить сервер'}</span>
          </button>

          {#if server.status === 'running'}
            <button type="button" class="btn-secondary" disabled={serverBusy || toggling || restarting || deleting} onclick={restartServer} aria-busy={restarting}>
              {@html ICONS.sync}
              <span>{restarting ? 'Перезапуск...' : 'Перезапустить'}</span>
            </button>
          {/if}

          <div style="flex:1"></div>

          <div class="more-menu-wrap">
            <button
              type="button"
              class="btn-secondary"
              style="padding:0 10px"
              aria-label="Другие действия сервера"
              aria-expanded={moreMenuOpen}
              disabled={serverBusy || toggling || restarting || deleting}
              data-tip="Принудительная остановка и удаление сервера"
              onclick={() => (moreMenuOpen = !moreMenuOpen)}
            >
              {@html ICONS.dots}
            </button>
            {#if moreMenuOpen}
              <div class="more-menu">
                {#if server.status === 'running'}
                  <button type="button" disabled={serverBusy || toggling || restarting || deleting} onclick={requestForceStop}>
                    Принудительно остановить
                  </button>
                {/if}
                <button type="button" class="danger" disabled={serverBusy || toggling || restarting || deleting} onclick={requestRemoveServer}>
                  Удалить сервер
                </button>
              </div>
            {/if}
          </div>
        </div>
      </div>

      <div class="card">
        <h3>Клиент для этого сервера</h3>
        <div class="companion-strip">
          {#if installingCore || coreStatus?.state === 'mismatch' || coreStatus?.state === 'invalid' || inspectError || !coreStatus || needsLoaderPin}
          <div class="hint" style="flex:1 1 280px">
            {#if installingCore}Дождитесь окончания установки ядра.
            {:else if coreStatus?.state === 'mismatch' || coreStatus?.state === 'invalid'}Проверьте файл запуска ядра перед созданием клиента.
            {:else if inspectError}Не удалось проверить ядро. Подробности — в разделе «Выбор ядра» ниже.
            {:else if !coreStatus}Проверка файла запуска…
            {:else if needsLoaderPin}Для клиента нужна точная версия загрузчика. Установите ядро сервера.
            {/if}
          </div>
          {/if}
          <button type="button" class="btn-secondary" disabled={creatingClient || backingUp || catalogBlocked || needsLoaderPin || toggling || restarting}
            data-tip={moddedClient ? 'Отдельный профиль с версиями модов из папки сервера. Остальные моды можно добавить вручную.' : 'Отдельный профиль Vanilla той же версии Minecraft. Серверные плагины клиенту не нужны.'}
            onclick={() => server && onCreateClient(server.id)} aria-busy={creatingClient}>
            {@html ICONS.sync}
            <span>{creatingClient ? 'Создание клиента…' : 'Создать клиент из сборки'}</span>
          </button>
        </div>
      </div>

      <div class="card">
        <h3>Ядро сервера и версия Minecraft</h3>
          {@render coreDetection()}

          <div class="field">
            <label for="coreSel">Выбор ядра</label>
            <div id="coreSel" class="seg">
              {#each [
                ['paper', 'Paper — быстрое оптимизированное ядро для плагинов'],
                ['purpur', 'Purpur — расширенный форк Paper с доп. настройками'],
                ['vanilla', 'Vanilla — официальный сервер Mojang без модов и плагинов'],
                ['fabric', 'Fabric — сервер для Fabric-модов'],
                ['neoforge', 'NeoForge — современный загрузчик крупных модов'],
                ['forge', 'Forge — классический загрузчик для модпаков'],
              ] as [c, ctip]}
                <button type="button" class:active={coreChoice === c} aria-pressed={coreChoice === c} disabled={installingCore} data-tip={ctip} onclick={() => (coreChoice = c)}>
                  {c}
                </button>
              {/each}
            </div>
            <div class="hint" style="margin-top:6px">
              «Установить ядро» заменяет ядро остановленного сервера. Перед сменой ядра или версии Minecraft сделайте <button type="button" class="text-link" onclick={() => onSelectTab('backups')}>резервную копию сервера</button>.
            </div>
          </div>

          <div class="row2" style="align-items:end;margin-bottom:10px">
            <div class="field" style="margin-bottom:0">
              <label for="coreMc">Версия MC</label>
              {#if coreVersions.length > 0}
                <select id="coreMc" class="inp mono" bind:value={coreMc} disabled={installingCore || loadingCoreVersions}>
                  {#if !coreVersions.includes(coreMc)}
                    <option value={coreMc}>{coreMc} (нет в списке)</option>
                  {/if}
                  {#each coreVersions as v}
                    <option value={v}>{v}</option>
                  {/each}
                </select>
              {:else}
                <input
                  id="coreMc"
                  disabled={installingCore}
                  class="inp mono"
                  bind:value={coreMc}
                  placeholder={loadingCoreVersions ? 'Загрузка списка...' : 'Например, 1.21.4'}
                />
              {/if}
            </div>
            <button
              type="button"
              class="btn-secondary"
              disabled={serverBusy || backingUp || toggling || restarting || loadingCoreVersions || !coreMc.trim() || server.status !== 'stopped'}
              data-tip={server.status !== 'stopped' ? 'Сначала остановите сервер' : 'Скачивает выбранное ядро и обновляет команду запуска'}
              onclick={installCore}
              aria-busy={installingCore}
            >
              {installingCore ? 'Установка...' : 'Установить ядро'}
            </button>
          </div>

          <label style="display:flex;align-items:center;gap:6px;font-size:11.5px;color:var(--text-secondary);cursor:pointer">
            <input type="checkbox" disabled={installingCore} bind:checked={acceptEula} />
            <span>Принять Minecraft EULA (eula=true)</span>
        </label>
      </div>
    </div>
  {/if}
{/if}

{#snippet resourceCard()}
  {#if draft && server}
    <div class="card" oninput={() => (draftDirty = true)} onchange={() => (draftDirty = true)}>
      <h3>Ресурсы сервера и JVM</h3>

      <div class="field">
        <label for="srvName">Название сервера</label>
        <input id="srvName" class="inp" bind:value={draft.name} />
      </div>

      <div class="field">
        <div style="font-size:11px;font-weight:700;color:var(--text-secondary);margin-bottom:5px">Иконка сервера</div>
        <div style="display:flex;align-items:center;gap:10px;flex-wrap:wrap">
          <div class="stage-emblem" style="width:42px;height:42px" aria-hidden="true">
            {#if server.icon}<img src={server.icon} alt="" />{:else}S{server.id}{/if}
          </div>
          <button type="button" class="btn-secondary mini" disabled={iconBusy} onclick={() => changeServerIcon()}>
            {@html ICONS.image}<span>Выбрать изображение</span>
          </button>
          {#if server.icon}<button type="button" class="btn-secondary mini" disabled={iconBusy} onclick={() => changeServerIcon(true)}>Сбросить иконку</button>{/if}
        </div>
        <p class="hint" style="margin-top:6px">Изображение обрезается до 64×64 и сохраняется как server-icon.png. Minecraft подхватит его после перезапуска. Прежний файл — в папке данных HostDeck/server-icon-backups.</p>
      </div>

      <div class="field">
        <label for="srvRam">
          <span>Память JVM (Xmx)</span>
          <span class="val tnum">{draft.ramGb} GB</span>
        </label>
        <div class="slider-row">
          <input id="srvRam" type="range" min="1" max="24" step="0.5" bind:value={draft.ramGb} />
        </div>
      </div>

      <div class="field">
        <label
          for="srvCpu"
          data-tip="Ограничение процессорного времени сервера на уровне ОС — не даёт генерации чанков повесить ПК"
        >
          <span>Лимит CPU (Windows Job / cgroup)</span>
          <span class="val tnum">{draft.cpuLimit}%</span>
        </label>
        <div class="slider-row">
          <input id="srvCpu" type="range" min="15" max="100" step="5" bind:value={draft.cpuLimit} />
        </div>
      </div>

      <div class="field" data-tip="Применяется при следующем запуске. Java можно скачать в настройках лаунчера. Выбирайте версию, совместимую с ядром и плагинами.">
        <label for="srvJava">Java для сервера</label>
        <select id="srvJava" class="inp" bind:value={draft.javaPath}>
          <option value="">По умолчанию (команда ядра)</option>
          {#if draft.javaPath && !javas.some(j => j.path === draft?.javaPath)}
            <option value={draft.javaPath}>Недоступная Java: {draft.javaPath}</option>
          {/if}
          {#each javas as java (java.path)}
            <option value={java.path}>Java {java.major} · {java.managed ? 'HostDeck' : 'Система'} · {java.path}</option>
          {/each}
        </select>
      </div>

      <div class="field">
        <label for="srvJvmPre">Пресет флагов JVM (GC)</label>
        <select
          id="srvJvmPre"
          class="inp"
          value={srvJvmPreset}
          onchange={(e) => {
            const pid = (e.currentTarget as HTMLSelectElement).value;
            srvJvmPreset = pid;
            const found = SERVER_JVM_PRESETS.find((x) => x.id === pid);
            if (draft && found && pid !== 'custom') {
              draft.jvmArgs = found.args;
              draftDirty = true;
            }
          }}
        >
          {#each SERVER_JVM_PRESETS as p}
            <option value={p.id}>{p.label}</option>
          {/each}
        </select>
      </div>

      <div class="field">
        <label for="srvJvmArgs">Аргументы JVM сервера</label>
        <input
          id="srvJvmArgs"
          class="inp mono"
          placeholder="-XX:+UseG1GC ..."
          bind:value={draft.jvmArgs}
          oninput={() => (srvJvmPreset = detectJvmPresetId(draft?.jvmArgs, SERVER_JVM_PRESETS))}
        />
      </div>
    </div>
  {/if}
{/snippet}

{#if restoreTarget && server}
  <Modal label="Восстановить сервер из бэкапа" onClose={() => { if (!backupBusy) restoreTarget = null; }}>
    <h2>Восстановить «{server.name}»?</h2>
    <p class="hint">Файлы сервера будут заменены содержимым архива <span class="mono">{restoreTarget}</span>. Текущее состояние сначала сохранится отдельным бэкапом.</p>
    <div class="modal-actions">
      <button type="button" class="btn-secondary" disabled={Boolean(backupBusy)} onclick={() => (restoreTarget = null)}>Отмена</button>
      <button type="button" class="btn-danger" disabled={Boolean(backupBusy)} aria-busy={backupBusy === 'restore'} onclick={restoreBackup}>
        {backupBusy === 'restore' ? 'Восстановление...' : 'Восстановить'}
      </button>
    </div>
  </Modal>
{/if}

{#if confirmAction && server}
  <Modal label={confirmAction === 'delete' ? 'Удалить сервер' : 'Принудительная остановка'} onClose={() => (confirmAction = null)}>
    {#if confirmAction === 'delete'}
      <h2>Удалить сервер «{server.name}»?</h2>
      <p class="hint">Файлы мира, конфиги, моды и бэкапы сервера будут удалены без возможности восстановления.</p>
    {:else}
      <h2>Принудительно остановить сервер?</h2>
      <p class="hint">Процесс будет завершён немедленно. Несохранённые изменения могут потеряться.</p>
    {/if}
    <div class="modal-actions">
      <button type="button" class="btn-secondary" onclick={() => (confirmAction = null)}>Отмена</button>
      <button type="button" class="btn-danger" onclick={confirmAction === 'delete' ? removeServer : forceStopServer}
        aria-busy={confirmAction === 'delete' ? deleting : toggling}>
        {confirmAction === 'delete' ? 'Удалить сервер' : 'Остановить принудительно'}
      </button>
    </div>
  </Modal>
{/if}

<style>
  .backup-list { margin-top: 12px; max-height: 360px; overflow-y: auto; }
  .backup-row { display: flex; align-items: center; justify-content: space-between; gap: 10px; flex-wrap: wrap; padding: 8px 0; border-bottom: 1px solid var(--border-subtle); }
  .backup-row:last-child { border-bottom: 0; }
  .backup-meta { display: flex; flex-direction: column; gap: 2px; min-width: 0; flex: 1 1 220px; }
  .backup-file { color: var(--text-primary); font-weight: 600; overflow-wrap: anywhere; }
  .backup-actions { display: flex; gap: 6px; flex-wrap: wrap; }
  .backup-actions .armed { color: #ff7474; border-color: #ff7474; background: #ff747426; }
  .text-link { padding: 0; border: 0; background: none; color: var(--accent-primary); text-decoration: underline; font: inherit; }
  .core-detection { margin-bottom: 10px; color: var(--text-secondary); overflow-wrap: anywhere; }
  .core-warning { color: var(--accent-primary); }
</style>
