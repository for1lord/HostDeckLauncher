<script lang="ts">
  import { onDestroy, onMount, untrack } from 'svelte';
  import { getCurrentWebview } from '@tauri-apps/api/webview';
  import AccountsView from './components/AccountsView.svelte';
  import CatalogView from './components/CatalogView.svelte';
  import CreateModals from './components/CreateModals.svelte';
  import HoverTip from './components/HoverTip.svelte';
  import InstancesView from './components/InstancesView.svelte';
  import ServersView from './components/ServersView.svelte';
  import SettingsView from './components/SettingsView.svelte';
  import SidebarRail from './components/SidebarRail.svelte';
  import SidePanel from './components/SidePanel.svelte';
  import TopBar from './components/TopBar.svelte';
  import WorldsView from './components/WorldsView.svelte';
  import { api, isTauriEnv, subscribeEvents } from './lib/api';
  import { CatalogDownloads } from './lib/catalogDownloads.svelte';
  import type {
    Account,
    Instance,
    JavaRuntime,
    LauncherSettings,
    NavView,
    ProgressEvent,
    ServerEntry,
    ServerNetProbeEvent,
    ServerTab,
    TunnelInfo,
  } from './lib/types';

  interface Toast {
    id: number;
    msg: string;
    kind: 'ok' | 'err' | 'info';
  }

  let loaded = $state(false);
  let activeView = $state<NavView>('instances');
  let serverSubTab = $state<ServerTab>('overview');
  let catalogProjectType = $state('mod');
  const catalogDownloads = new CatalogDownloads();
  let catalogTargetKind = $state<'instance' | 'server'>('instance');

  let appVersion = $state('0.3.5');
  let dataDir = $state('');
  let lanIp = $state('127.0.0.1');
  let wanIp = $state<string | null>(null);
  let tunnels = $state<TunnelInfo[]>([]);
  let serverNetProbes = $state<Record<number, ServerNetProbeEvent>>({});
  let cpuCores = $state(4);
  let hasEmbeddedCfKey = $state(false);
  let accounts = $state<Account[]>([]);
  let instances = $state<Instance[]>([]);
  let servers = $state<ServerEntry[]>([]);
  let javas = $state<JavaRuntime[]>([]);
  let settings = $state<LauncherSettings>({
    uiScale: 100,
    minimizeToTray: false,
    closeToTray: true,
    hideOnGameLaunch: false,
    defaultRamMb: 4096,
    defaultCpuLimit: 80,
    customMsClientId: '',
    playitEnabled: false,
    zerotierEnabled: false,
    companionIpcPort: 29485,
    showTooltips: true,
    autoUpdateMods: false,
    curseforgeApiKey: '',
    sidePanelCollapsed: false,
  });

  let selectedInstanceId = $state<string | null>(null);
  let selectedServerId = $state<number | null>(null);
  let createModalMode = $state<'instance' | 'server' | null>(null);

  let progress = $state<ProgressEvent | null>(null);
  let instanceLogs = $state<Record<string, string>>({});
  let serverLogs = $state<Record<number, string>>({});
  let toasts = $state<Toast[]>([]);
  let lastUiError = $state<string | null>(null);
  let nextToastId = 1;
  let unsubs: (() => void)[] = [];
  let pendingRefreshTick = $state(0);
  let dragOverWindow = $state(false);
  let globalDownloadsScanBusy = false;

  function pushUiHealth(errOverride?: string | null) {
    const htmlLen = document.getElementById('app')?.innerHTML.length ?? 0;
    const viewSnapshot = untrack(() => activeView);
    const errSnapshot = errOverride !== undefined ? errOverride : untrack(() => lastUiError);
    api
      .reportUiHealth({
        mounted: untrack(() => loaded),
        activeView: viewSnapshot,
        rootHtmlLen: htmlLen,
        clientWidth: document.documentElement.clientWidth,
        clientHeight: document.documentElement.clientHeight,
        lastError: errSnapshot,
      })
      .catch(() => {});
  }

  let activeAccount = $derived(accounts.find((a) => a.active) ?? accounts[0] ?? null);
  let activeInstance = $derived(instances.find((i) => i.id === selectedInstanceId) ?? instances[0] ?? null);
  let activeServer = $derived(servers.find((s) => s.id === selectedServerId) ?? servers[0] ?? null);
  let companionServer = $derived(
    activeInstance?.companionServerId
      ? servers.find((s) => s.id === activeInstance.companionServerId) ?? null
      : null
  );
  let runningInstances = $derived(instances.filter((i) => i.status === 'running').length);
  let runningServers = $derived(servers.filter((s) => s.status === 'running').length);

  let isServerSection = $derived(activeView === 'servers');
  let showSidePanel = $derived(activeView === 'instances' || isServerSection);

  // Notices must remain readable above native modal dialogs.
  function showNotice(node: HTMLElement) {
    node.showPopover?.();
  }

  function addToast(msg: string, kind: 'ok' | 'err' | 'info' = 'info') {
    const id = nextToastId++;
    toasts = [...toasts, { id, msg, kind }];
    setTimeout(() => {
      toasts = toasts.filter((t) => t.id !== id);
    }, 4500);
  }

  function selectNavView(v: NavView) {
    if (v === 'catalog' && activeView !== 'catalog') {
      catalogTargetKind = activeView === 'servers' ? 'server' : 'instance';
      catalogProjectType = catalogTargetKind === 'server' && ['paper', 'purpur'].includes(activeServer?.core.toLowerCase() ?? '') ? 'plugin' : 'mod';
    }
    activeView = v;
  }

  // Вкладки внутри раздела «Серверы» переключают только содержимое справа —
  // левый рельс всегда остаётся на пункте «Серверы».
  function selectServerTab(tab: ServerTab) {
    serverSubTab = tab;
    activeView = 'servers';
  }

  $effect(() => {
    const zoomPct = Math.max(80, Math.min(150, settings.uiScale || 100));
    if (isTauriEnv()) {
      document.documentElement.style.zoom = '';
      api.previewUiScale(zoomPct).catch(() => {});
    } else {
      document.documentElement.style.zoom = `${zoomPct}%`;
    }
  });

  $effect(() => {
    if (loaded) {
      void activeView;
      void accounts.length;
      setTimeout(() => pushUiHealth(), 40);
    }
  });

  onMount(async () => {
    const onWinErr = (ev: ErrorEvent) => {
      lastUiError = ev.message || 'Unknown error';
      pushUiHealth(lastUiError);
    };
    const onRej = (ev: PromiseRejectionEvent) => {
      lastUiError = String(ev.reason || 'Unhandled rejection');
      pushUiHealth(lastUiError);
    };
    window.addEventListener('error', onWinErr);
    window.addEventListener('unhandledrejection', onRej);
    unsubs.push(
      () => window.removeEventListener('error', onWinErr),
      () => window.removeEventListener('unhandledrejection', onRej)
    );

    const pendingStatus = new Map<
      string,
      { status: 'stopped' | 'preparing' | 'running'; lastPlayed?: number | null; playTimeSec?: number | null }
    >();
    let pendingSelectId: string | null = null;
    let bootDone = false;

    const evUnsubs = await subscribeEvents({
      onProgress: (ev) => {
        progress = ev;
        if (ev.done) {
          setTimeout(() => {
            if (progress?.taskId === ev.taskId) progress = null;
          }, 1800);
        }
      },
      onServersTick: (list) => {
        servers = list;
      },
      onInstanceStatus: ({ id, status, lastPlayed, playTimeSec }) => {
        if (!bootDone) {
          pendingStatus.set(id, { status, lastPlayed, playTimeSec });
          return;
        }
        instances = instances.map((x) =>
          x.id === id
            ? {
                ...x,
                status,
                lastPlayed: lastPlayed ?? x.lastPlayed,
                playTimeSec: playTimeSec ?? x.playTimeSec,
              }
            : x
        );
      },
      onInstanceSelect: (id) => {
        if (!bootDone) {
          pendingSelectId = id;
          return;
        }
        if (instances.some((x) => x.id === id)) {
          selectedInstanceId = id;
          activeView = 'instances';
        }
      },
      onLaunchError: (err) => {
        addToast(err, 'err');
      },
      onInstanceLog: ({ id, line }) => {
        const prev = instanceLogs[id] ?? '';
        const merged = (prev ? prev + '\n' : '') + line;
        instanceLogs = {
          ...instanceLogs,
          [id]: merged.length > 26000 ? merged.slice(-26000) : merged,
        };
      },
      onInstanceExit: ({ id, code }) => {
        instances = instances.map((x) => (x.id === id ? { ...x, status: 'stopped' } : x));
        addToast(`Minecraft завершился (код ${code ?? 0})`, code === 0 ? 'info' : 'err');
      },
      onServerLog: ({ id, line }) => {
        const prev = serverLogs[id] ?? '';
        const merged = (prev ? prev + '\n' : '') + line;
        serverLogs = {
          ...serverLogs,
          [id]: merged.length > 26000 ? merged.slice(-26000) : merged,
        };
      },
      onServerNetProbe: (ev) => {
        serverNetProbes = { ...serverNetProbes, [ev.serverId]: ev };
        if (ev.wanIp) wanIp = ev.wanIp;
      },
      onDiagSwitchView: (v) => {
        const valid: NavView[] = [
          'instances',
          'servers',
          'catalog',
          'worlds',
          'accounts',
          'settings',
        ];
        if (v === 'network') {
          activeView = 'servers';
          serverSubTab = 'network';
          return;
        }
        // Старые диагностические ссылки (отдельные пункты «Консоль»/«Конфиг»)
        // открываем как вкладки внутри раздела «Серверы».
        if (v === 'server-console' || v === 'server-settings') {
          activeView = 'servers';
          serverSubTab = v === 'server-console' ? 'console' : 'properties';
          return;
        }
        if (valid.includes(v as NavView)) {
          selectNavView(v as NavView);
        }
      },
      onCfPendingUpdated: ({ instanceId, collected, remaining }) => {
        if (collected > 0) {
          const instName = instances.find((x) => x.id === instanceId)?.name ?? instanceId;
          addToast(`${instName}: установлено из встроенного окна (${collected})`, 'ok');
          if (remaining.length === 0) {
            addToast(`${instName}: все недостающие моды установлены!`, 'ok');
          }
          pendingRefreshTick += 1;
        }
      },
    }).catch((err) => {
      addToast(`Не удалось подключить события лаунчера: ${err}`, 'err');
      return [];
    });
    unsubs.push(...evUnsubs);

    try {
      const boot = await api.getBootstrap();
      appVersion = boot.appVersion || '0.3.1';
      dataDir = boot.dataDir;
      accounts = boot.accounts;
      instances = boot.instances.map((x) => {
        const p = pendingStatus.get(x.id);
        return p
          ? {
              ...x,
              status: p.status,
              lastPlayed: p.lastPlayed ?? x.lastPlayed,
              playTimeSec: p.playTimeSec ?? x.playTimeSec,
            }
          : x;
      });
      servers = boot.servers;
      settings = boot.settings;
      javas = boot.javas;
      lanIp = boot.lanIp;
      cpuCores = boot.cpuCores;
      hasEmbeddedCfKey = Boolean(boot.hasEmbeddedCfKey);
      selectedInstanceId =
        pendingSelectId && instances.some((x) => x.id === pendingSelectId)
          ? pendingSelectId
          : (instances[0]?.id ?? null);
      if (pendingSelectId && instances.some((x) => x.id === pendingSelectId)) {
        activeView = 'instances';
      }
      selectedServerId = servers[0]?.id ?? null;

      if (selectedInstanceId) {
        const log = await api.getInstanceLogs(selectedInstanceId);
        if (log) instanceLogs = { ...instanceLogs, [selectedInstanceId]: log };
      }
      if (selectedServerId) {
        const slog = await api.getServerLogs(selectedServerId);
        if (slog) serverLogs = { ...serverLogs, [selectedServerId]: slog };
      }
    } catch (e) {
      addToast(`Ошибка инициализации: ${e}`, 'err');
    } finally {
      bootDone = true;
      loaded = true;
    }

    void api
      .getNetworkInfo()
      .then((info) => {
        if (info.lanIp) lanIp = info.lanIp;
        wanIp = info.wanIp ?? null;
        tunnels = info.tunnels ?? [];
      })
      .catch(() => {});

    // Глобальный мониторинг Downloads на любой вкладке
    const runGlobalDownloadsScan = async () => {
      if (globalDownloadsScanBusy || instances.length === 0) return;
      globalDownloadsScanBusy = true;
      try {
        const updates = await api.collectAllPendingCfFromDownloads(true);
        let anyCollected = false;
        for (const u of updates) {
          if (u.collected > 0) {
            anyCollected = true;
            addToast(`${u.instanceName}: перенесено из Загрузок (${u.collected})`, 'ok');
          }
        }
        if (anyCollected) pendingRefreshTick += 1;
      } catch {
      } finally {
        globalDownloadsScanBusy = false;
      }
    };
    const refreshTunnelsOnFocus = () => {
      void api
        .detectTunnels()
        .then((list) => {
          tunnels = list;
        })
        .catch(() => {});
    };
    const dlTimer = setInterval(runGlobalDownloadsScan, 4000);
    window.addEventListener('focus', runGlobalDownloadsScan);
    window.addEventListener('focus', refreshTunnelsOnFocus);
    unsubs.push(() => {
      clearInterval(dlTimer);
      window.removeEventListener('focus', runGlobalDownloadsScan);
      window.removeEventListener('focus', refreshTunnelsOnFocus);
    });

    if (isTauriEnv()) {
      try {
        const unlistenDrop = await getCurrentWebview().onDragDropEvent(async (ev) => {
          if (ev.payload.type === 'enter' || ev.payload.type === 'over') {
            dragOverWindow = true;
          } else if (ev.payload.type === 'leave') {
            dragOverWindow = false;
          } else if (ev.payload.type === 'drop') {
            dragOverWindow = false;
            const instId = untrack(() => selectedInstanceId);
            const paths = ev.payload.paths ?? [];
            if (!instId || paths.length === 0) return;
            try {
              const res = await api.importDroppedCfFiles(instId, paths);
              if (res.collected > 0) {
                addToast(`Установлено перетаскиванием: ${res.collected} файл(ов)`, 'ok');
                pendingRefreshTick += 1;
              } else {
                addToast('Перетащённые файлы не совпали с ожидаемыми модами CurseForge', 'info');
              }
            } catch (e) {
              addToast(String(e), 'err');
            }
          }
        });
        unsubs.push(unlistenDrop);
      } catch {}
    }

    pushUiHealth();
  });

  onDestroy(() => {
    unsubs.forEach((u) => u());
  });

  async function selectInstance(id: string) {
    selectedInstanceId = id;
    activeView = 'instances';
    if (!(id in instanceLogs)) {
      const log = await api.getInstanceLogs(id);
      if (log) instanceLogs = { ...instanceLogs, [id]: log };
    }
  }

  async function selectServer(id: number) {
    selectedServerId = id;
    if (!isServerSection) {
      activeView = 'servers';
      serverSubTab = 'overview';
    }
    if (!(id in serverLogs)) {
      const log = await api.getServerLogs(id);
      if (log) serverLogs = { ...serverLogs, [id]: log };
    }
  }

  async function importArchive() {
    try {
      const path = await api.pickImportArchive();
      if (!path) return;
      addToast('Импорт сборки начат...', 'info');
      const rep = await api.importModpack(path, null);
      instances = [...instances, rep.instance];
      selectedInstanceId = rep.instance.id;
      activeView = 'instances';
      addToast(
        `Сборка "${rep.instance.name}" импортирована (${rep.downloadedFiles} файлов)`,
        'ok'
      );
    } catch (e) {
      addToast(`Ошибка импорта: ${e}`, 'err');
    }
  }

  async function saveSettings(next: LauncherSettings) {
    const saved = await api.updateSettings(next);
    settings = saved;
  }

  function toggleSideCollapse() {
    const next = { ...settings, sidePanelCollapsed: !settings.sidePanelCollapsed };
    settings = next;
    void api.updateSettings(next).catch(() => {});
  }
</script>

<div class="app" class:no-side={!showSidePanel} class:side-collapsed={showSidePanel && Boolean(settings.sidePanelCollapsed)}>
  <SidebarRail
    {activeView}
    {runningInstances}
    {runningServers}
    {appVersion}
    onSelect={selectNavView}
  />

  {#if showSidePanel}
    <SidePanel
      mode={isServerSection ? 'servers' : 'instances'}
      collapsed={Boolean(settings.sidePanelCollapsed)}
      {instances}
      {servers}
      selectedInstanceId={activeInstance?.id ?? null}
      selectedServerId={activeServer?.id ?? null}
      onToggleCollapse={toggleSideCollapse}
      onSelectInstance={selectInstance}
      onSelectServer={selectServer}
      onNewInstance={() => (createModalMode = 'instance')}
      onImportModpack={importArchive}
      onNewServer={() => (createModalMode = 'server')}
    />
  {/if}

  <main class="main" class:full={!showSidePanel}>
    <TopBar
      {activeAccount}
      {activeInstance}
      {activeServer}
      {activeView}
      {progress}
      onOpenAccounts={() => selectNavView('accounts')}
      onHideToTray={() => api.hideToTray()}
    />

    {#if !loaded}
      <div class="empty">Загрузка HostDeck Launcher...</div>
    {:else if activeView === 'instances'}
      <InstancesView
        instance={activeInstance}
        allInstances={instances}
        autoUpdateMods={settings.autoUpdateMods}
        {pendingRefreshTick}
        dragHovering={dragOverWindow}
        {companionServer}
        {lanIp}
        {wanIp}
        activeTunnel={tunnels.find((t) => t.running && t.address) ?? null}
        companionWanOpen={
          companionServer &&
          companionServer.status === 'running' &&
          serverNetProbes[companionServer.id]?.port === companionServer.port
            ? (serverNetProbes[companionServer.id]?.wanOpen ?? null)
            : null
        }
        {javas}
        logs={activeInstance ? (instanceLogs[activeInstance.id] ?? '') : ''}
        onClearLogs={() => {
          if (activeInstance) instanceLogs = { ...instanceLogs, [activeInstance.id]: '' };
        }}
        onRefreshInstance={(inst) => {
          instances = instances.map((x) => (x.id === inst.id ? inst : x));
        }}
        onAddedInstance={(inst) => {
          instances = [...instances, inst];
          selectedInstanceId = inst.id;
        }}
        onDeleted={(id) => {
          instances = instances.filter((x) => x.id !== id);
          if (selectedInstanceId === id) selectedInstanceId = instances[0]?.id ?? null;
        }}
        onSyncedCompanion={(instId, srv, synced, skipped) => {
          const exists = servers.some((s) => s.id === srv.id);
          servers = exists ? servers.map((s) => (s.id === srv.id ? srv : s)) : [...servers, srv];
          instances = instances.map((x) =>
            x.id === instId ? { ...x, companionServerId: srv.id } : x
          );
          selectedServerId = srv.id;
          addToast(
            `Сервер сборки "${srv.name}" синхронизирован: ${synced} модов, пропущено клиентских: ${skipped}`,
            'ok'
          );
        }}
        onOpenCreateModal={() => (createModalMode = 'instance')}
        onImportArchive={importArchive}
        onOpenCatalogFor={(pt) => {
          catalogTargetKind = 'instance';
          catalogProjectType = pt;
          activeView = 'catalog';
        }}
        onOpenServer={(sid) => selectServer(sid)}
        onToast={addToast}
      />
    {:else if isServerSection}
      <ServersView
        server={activeServer}
        allServers={servers}
        {settings}
        autoUpdateMods={settings.autoUpdateMods}
        activeTab={serverSubTab}
        onSelectTab={selectServerTab}
        {lanIp}
        {wanIp}
        activeTunnel={tunnels.find((t) => t.running && t.address) ?? null}
        wanOpen={
          activeServer &&
          activeServer.status === 'running' &&
          serverNetProbes[activeServer.id]?.port === activeServer.port
            ? (serverNetProbes[activeServer.id]?.wanOpen ?? null)
            : null
        }
        onNetworkUpdated={(info) => {
          if (info.lanIp) lanIp = info.lanIp;
          if (info.wanIp !== undefined) wanIp = info.wanIp ?? null;
          if (info.tunnels) tunnels = info.tunnels;
        }}
        onProbeUpdated={(res) => {
          if (activeServer && res.port === activeServer.port) {
            serverNetProbes = {
              ...serverNetProbes,
              [activeServer.id]: {
                serverId: activeServer.id,
                port: res.port,
                upnpOk: Boolean(res.upnpOk),
                wanIp: res.wanIp ?? wanIp,
                wanOpen: res.wanOpen ?? null,
              },
            };
          }
          if (res.wanIp) wanIp = res.wanIp;
        }}
        logs={activeServer ? (serverLogs[activeServer.id] ?? '') : ''}
        onClearLogs={() => {
          if (activeServer) serverLogs = { ...serverLogs, [activeServer.id]: '' };
        }}
        onRefreshServer={(srv) => {
          servers = servers.map((s) => (s.id === srv.id ? srv : s));
        }}
        onDeleted={(id) => {
          servers = servers.filter((s) => s.id !== id);
          if (selectedServerId === id) selectedServerId = servers[0]?.id ?? null;
        }}
        onOpenCreateModal={() => (createModalMode = 'server')}
        onOpenCatalogForServer={(pt) => {
          catalogTargetKind = 'server';
          catalogProjectType = pt;
          activeView = 'catalog';
        }}
        onToast={addToast}
      />
    {:else if activeView === 'catalog'}
      <CatalogView
        {instances}
        {servers}
        {activeInstance}
        {activeServer}
        {settings}
        {hasEmbeddedCfKey}
        {pendingRefreshTick}
        downloads={catalogDownloads}
        onContentInstalled={() => pendingRefreshTick++}
        onSaveSettings={saveSettings}
        initialProjectType={catalogProjectType}
        initialTargetKind={catalogTargetKind}
        onCreatedInstance={(inst) => {
          instances = [...instances, inst];
          if (activeView === 'catalog') {
            selectedInstanceId = inst.id;
            activeView = 'instances';
          }
        }}
        onToast={addToast}
      />
    {:else if activeView === 'worlds'}
      <WorldsView {instances} {activeInstance} {servers} onToast={addToast} />
    {:else if activeView === 'accounts'}
      <AccountsView
        {accounts}
        customMsClientId={settings.customMsClientId}
        onUpdateAccounts={(list) => (accounts = list)}
        onToast={addToast}
      />
    {:else if activeView === 'settings'}
      <SettingsView
        {dataDir}
        {cpuCores}
        {javas}
        {settings}
        {hasEmbeddedCfKey}
        onSaveSettings={saveSettings}
        onUpdateJavas={(list) => (javas = list)}
        onToast={addToast}
      />
    {/if}
  </main>
</div>

<CreateModals
  mode={createModalMode}
  {instances}
  defaultRamMb={settings.defaultRamMb}
  onClose={() => (createModalMode = null)}
  onCreatedInstance={(inst) => {
    instances = [...instances, inst];
    selectedInstanceId = inst.id;
    activeView = 'instances';
  }}
  onCreatedServer={(srv) => {
    servers = [...servers, srv];
    selectedServerId = srv.id;
    activeView = 'servers';
    serverSubTab = 'overview';
  }}
  onToast={addToast}
/>

{#if toasts.length > 0}
  <div class="toast-wrap" aria-live="polite" popover="manual" use:showNotice>
    {#each toasts as t (t.id)}
      <div class="toast {t.kind}">{t.msg}</div>
    {/each}
  </div>
{/if}

<HoverTip enabled={settings.showTooltips} />
