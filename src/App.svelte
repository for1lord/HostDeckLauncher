<script lang="ts">
  import { isPluginCore } from './lib/catalogBrowse';
  import { marked } from 'marked';
  import DOMPurify from 'dompurify';
  import { onDestroy, onMount, untrack } from 'svelte';
  import PackImport from './components/PackImport.svelte';
  import Modal from './components/Modal.svelte';
  import type { LauncherRelease } from './lib/api';
  import type { ModRepair, RepairActions } from './lib/missingMods';
  import AccountsView from './components/AccountsView.svelte';
  import CatalogView from './components/CatalogView.svelte';
  import CreateModals from './components/CreateModals.svelte';
  import HoverTip from './components/HoverTip.svelte';
  import InstancesView from './components/InstancesView.svelte';
  import ServersView from './components/ServersView.svelte';
  import SettingsView from './components/SettingsView.svelte';
  import ToastHost from './components/ToastHost.svelte';
  import SidebarRail from './components/SidebarRail.svelte';
  import SidePanel from './components/SidePanel.svelte';
  import TopBar from './components/TopBar.svelte';
  import WorldsView from './components/WorldsView.svelte';
  import { api, isTauriEnv, subscribeEvents } from './lib/api';
  import { CatalogDownloads, packResult, unfinished } from './lib/catalogDownloads.svelte';
  import { ToastStore } from './lib/toasts.svelte';
  import type {
    Account,
    Instance,
    JavaRuntime,
    LauncherSettings,
    NavView,
    NetworkInfo,
    ProgressEvent,
    ServerEntry,
    ServerNetProbeEvent,
    ServerTab,
  } from './lib/types';

  let loaded = $state(false);
  let activeView = $state<NavView>('instances');
  let installingCoreIds = $state<number[]>([]);
  let creatingClientIds = $state<number[]>([]);
  let serverSubTab = $state<ServerTab>('overview');
  let configuringCatalogKey = $state(false);
  let catalogProjectType = $state('mod');
  const toastStore = new ToastStore();
  const addToast = toastStore.add;
  const catalogDownloads = new CatalogDownloads(addToast);
  let catalogRepair = $state.raw<ModRepair | null>(null);
  const repairActions: RepairActions = {
    search(request) {
      catalogRepair = request;
      catalogTargetKind = 'server';
      catalogProjectType = 'mod';
      activeView = 'catalog';
    },
    install(request, file) {
      if (!isTauriEnv()) { addToast('Установка доступна в настольном лаунчере', 'info'); return; }
      const { target, missing } = request;
      const destination = `S${target.id} · ${target.name}`;
      const added = catalogDownloads.enqueue({ source: 'local', projectId: `missing:${missing.id}`, targetKey: `server:${target.id}:mod`,
        title: missing.id, destination, version: null }, async report => {
        const name = await api.installRepairJar(file, request, report);
        contentInstalled('server', String(target.id));
        return { detail: `${destination} · ${name}. Проверьте результат при следующем запуске.` };
      });
      addToast(added ? `В очереди: ${missing.id} → ${destination}. Ход установки: Каталог → Загрузки` : 'Этот мод уже в очереди', 'info');
    },
  };
  let catalogTargetKind = $state<'instance' | 'server'>('instance');

  let appVersion = $state<string | null>(null);
  let launcherRelease = $state<LauncherRelease | null>(null);
  let checkingLauncherRelease = $state(false);
  let downloadingLauncherRelease = $state(false);
  let downloadedLauncherRelease = $state('');
  let launcherReleaseError = $state('');
  let installingLauncherRelease = $state(false);
  let confirmingServerStop = $state(false);

  async function installLauncherRelease(stopServers: boolean) {
    if (installingLauncherRelease || !downloadedLauncherRelease) return;
    if (catalogDownloads.entries.some(unfinished) || installingCoreIds.length || creatingClientIds.length || (progress && !progress.done)) {
      launcherReleaseError = 'Дождитесь окончания загрузок и операций с сервером';
      return;
    }
    installingLauncherRelease = true;
    launcherReleaseError = '';
    try { await api.installLauncherRelease(stopServers); }
    catch (e) { launcherReleaseError = String(e); confirmingServerStop = false; }
    finally { installingLauncherRelease = false; }
  }

  function requestLauncherInstall() {
    if (servers.some(s => s.status !== 'stopped')) confirmingServerStop = true;
    else void installLauncherRelease(false);
  }

  async function downloadLauncherRelease() {
    if (!launcherRelease || downloadingLauncherRelease) return;
    downloadingLauncherRelease = true;
    launcherReleaseError = '';
    try {
      downloadedLauncherRelease = await api.downloadLauncherRelease(launcherRelease.version);
    } catch (e) {
      launcherReleaseError = String(e);
    } finally {
      downloadingLauncherRelease = false;
    }
  }

  function closeLauncherRelease() {
    if (!downloadingLauncherRelease && !installingLauncherRelease) {
      if (downloadedLauncherRelease) void api.discardLauncherRelease().catch(() => {});
      launcherRelease = null;
      downloadedLauncherRelease = '';
      launcherReleaseError = '';
      confirmingServerStop = false;
    }
  }

  async function checkLauncherRelease(manual = false) {
    if (checkingLauncherRelease) return;
    if (!isTauriEnv()) {
      if (manual) addToast('Проверка обновлений доступна в настольном лаунчере', 'info');
      return;
    }
    checkingLauncherRelease = true;
    try {
      const release = await api.checkLauncherRelease();
      if (release) launcherRelease = release;
      else if (manual) addToast('Установлена актуальная стабильная версия лаунчера', 'ok');
    } catch (e) {
      if (manual) addToast(`Не удалось проверить обновления: ${e}`, 'err');
    } finally {
      checkingLauncherRelease = false;
    }
  }

  // Release notes are untrusted GitHub data. Never embed scripts, remote images,
  // links or event handlers into the privileged application document.
  let releaseNotesHtml = $derived(launcherRelease?.notes.trim()
    ? DOMPurify.sanitize(marked.parse(launcherRelease.notes, { async: false }), {
        ALLOWED_TAGS: ['p', 'br', 'h1', 'h2', 'h3', 'h4', 'strong', 'em', 'ul', 'ol', 'li', 'code', 'pre', 'blockquote'],
        ALLOWED_ATTR: [],
      })
    : 'Описание изменений не указано в релизе.');
  let dataDir = $state('');
  let network = $state<NetworkInfo>({ lanIp: '127.0.0.1', wanIp: null, tunnels: [] });
  let refreshingNetwork = $state(false);
  let tunnelRequest = 0;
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
    repairClientPackMods: true,
    curseforgeApiKey: '',
    sidePanelCollapsed: false,
  });

  // Very narrow windows (for example 960px at 150% UI scale) collapse the list
  // for the session. The saved preference is left alone.
  let narrow = $state(false);
  let narrowExpanded = $state(false);
  $effect(() => {
    const query = window.matchMedia('(max-width: 760px)');
    const update = () => {
      narrow = query.matches;
      if (!narrow) narrowExpanded = false;
    };
    update();
    query.addEventListener('change', update);
    return () => query.removeEventListener('change', update);
  });
  let sideCollapsed = $derived(narrow ? !narrowExpanded : Boolean(settings.sidePanelCollapsed));

  let selectedInstanceId = $state<string | null>(null);
  let selectedServerId = $state<number | null>(null);
  let createModalMode = $state<'instance' | 'server' | null>(null);
  let accountsCreateTick = $state(0);

  function openAccounts(create = false) {
    if (create) accountsCreateTick++;
    if (activeView !== 'accounts') selectNavView('accounts');
  }

  async function selectAccount(id: string) {
    try {
      accounts = await api.selectAccount(id);
      const name = accounts.find((a) => a.id === id)?.username;
      if (name) addToast(`Активный профиль игрока: ${name}`, 'ok');
    } catch (e) {
      addToast(String(e), 'err');
    }
  }

  let progress = $state<ProgressEvent | null>(null);
  let instanceLogs = $state<Record<string, string>>({});
  let discoveredServerCommands = $state<Record<number, import('./lib/serverCommands').CommandWord[]>>({});
  let serverLogs = $state<Record<number, string>>({});
  let lastUiError = $state<string | null>(null);
  let unsubs: (() => void)[] = [];
  let pendingRefreshTick = $state(0);
  let serverContentRevision = $state<Record<string, number>>({});
  function refreshServerFiles(id: string) {
    serverContentRevision[id] = (serverContentRevision[id] ?? 0) + 1;
  }
  function contentInstalled(kind: 'server' | 'instance', id: string) {
    if (kind === 'server') refreshServerFiles(id);
    pendingRefreshTick++;
  }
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
  // A snapshot can share its source's invitation without becoming a sync target.
  let inviteServer = $derived(companionServer ?? servers.find(s => s.id === activeInstance?.sourceServerId) ?? null);
  let runningInstances = $derived(instances.filter((i) => i.status === 'running').length);
  let runningServers = $derived(servers.filter((s) => s.status === 'running').length);

  let isServerSection = $derived(activeView === 'servers');
  let showSidePanel = $derived(activeView === 'instances' || isServerSection);

  async function refreshNetwork(notify = true) {
    if (refreshingNetwork) return;
    refreshingNetwork = true;
    tunnelRequest++;
    try {
      const info = await api.getNetworkInfo(); // includes tunnel discovery
      network = { ...info, lanIp: info.lanIp || network.lanIp };
    } catch (err) {
      if (notify) addToast(String(err), 'err');
    } finally {
      refreshingNetwork = false;
    }
  }

  function rememberProbe(probe: ServerNetProbeEvent) {
    if (probe.wanIp) network.wanIp = probe.wanIp;
    serverNetProbes[probe.serverId] = { ...probe, wanIp: probe.wanIp ?? network.wanIp };
  }

  function wanOpenFor(server: ServerEntry | null) {
    if (!server || server.status !== 'running') return null;
    const probe = serverNetProbes[server.id];
    return probe?.port === server.port && probe.wanIp === network.wanIp ? probe.wanOpen ?? null : null;
  }

  function refreshServer(updated: ServerEntry) {
    servers = servers.map((s) => s.id === updated.id ? updated : s);
  }

  // An installation can outlive the Servers view. Keep both its target and its
  // busy state until IPC settles, even across navigation or server selection.
  async function installCore(id: number, core: string, mc: string, eula: boolean) {
    if (installingCoreIds.includes(id)) return;
    installingCoreIds = [...installingCoreIds, id];
    try {
      const updated = await api.installServerCore(id, core, mc, null, eula);
      refreshServer(updated);
      addToast(`На «${updated.name}» установлено ядро ${updated.core} ${updated.mcVersion}`, 'ok');
    } catch (err) {
      addToast(String(err), 'err');
    } finally {
      installingCoreIds = installingCoreIds.filter((sid) => sid !== id);
    }
  }

  async function createClientFromServer(id: number) {
    if (creatingClientIds.includes(id)) return;
    creatingClientIds = [...creatingClientIds, id];
    try {
      const { instance, copiedMods, skippedServerMods } = await api.createClientFromServer(id);
      addPack(instance, activeView === 'servers' && activeServer?.id === id && serverSubTab === 'overview');
      addToast(`Создан профиль «${instance.name}». Модов скопировано: ${copiedMods}; пропущено серверных: ${skippedServerMods}.`, 'ok');
    } catch (err) {
      addToast(`Не удалось создать клиент из S${id}: ${err}`, 'err');
    } finally {
      creatingClientIds = creatingClientIds.filter(sid => sid !== id);
    }
  }

  function selectNavView(v: NavView) {
    if (v === activeView) return;
    const returningToSearch = activeView === 'settings' && configuringCatalogKey && v === 'catalog';
    configuringCatalogKey = false;
    if (!returningToSearch) catalogRepair = null;
    if (v === 'catalog' && !returningToSearch) {
      catalogTargetKind = activeView === 'servers' ? 'server' : 'instance';
      catalogProjectType = catalogTargetKind === 'server' && isPluginCore(activeServer?.core ?? '') ? 'plugin' : 'mod';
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
    // On desktop the native window applies the persisted zoom at startup and
    // when it changes. Only the browser preview needs a CSS equivalent.
    if (!isTauriEnv()) {
      const zoomPct = Math.max(80, Math.min(150, settings.uiScale || 100));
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
      onClientPackRestored: ({ id, count }) => {
        const name = instances.find(i => i.id === id)?.name ?? id;
        addToast(`${name}: восстановлено модов сборки — ${count}`, 'ok');
        if (selectedInstanceId === id) pendingRefreshTick++;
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
      onServerLogReset: id => { serverLogs[id] = ''; const { [id]: _old, ...rest } = discoveredServerCommands; discoveredServerCommands = rest; },
      onServerLog: ({ id, line }) => {
        const prev = serverLogs[id] ?? '';
        const merged = (prev ? prev + '\n' : '') + line;
        serverLogs = {
          ...serverLogs,
          [id]: merged.length > 26000 ? merged.slice(-26000) : merged,
        };
      },
      onServerNetProbe: rememberProbe,
      onServerStopError: (error) => addToast(error, 'err'),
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
      appVersion = boot.appVersion?.trim() || null;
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
      network.lanIp = boot.lanIp;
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
      if (selectedServerId) await loadServerLog(selectedServerId);
    } catch (e) {
      addToast(`Ошибка инициализации: ${e}`, 'err');
    } finally {
      bootDone = true;
      loaded = true;
    }

    if (appVersion && isTauriEnv()) void checkLauncherRelease();
    void refreshNetwork(false);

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
      if (refreshingNetwork) return;
      const request = ++tunnelRequest;
      void api
        .detectTunnels()
        .then((list) => {
          if (request === tunnelRequest) network.tunnels = list;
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

  async function selectServer(id: number, tab?: ServerTab) {
    if (!servers.some((s) => s.id === id)) return;
    selectedServerId = id;
    if (tab || !isServerSection) selectServerTab(tab ?? 'overview');
    await loadServerLog(id);
  }

  async function loadServerLog(id: number) {
    if (id in serverLogs) return;
    const log = await api.getServerLogs(id);
    // Don't restore a stale disk snapshot over a new run or a manual clear.
    if (!(id in serverLogs) && log) serverLogs[id] = log;
  }

  function addPack(inst: Instance, open: boolean) {
    instances = [...instances, inst];
    if (open && !catalogDownloads.entries.some(e => e.state.kind === 'queued')) {
      selectedInstanceId = inst.id;
      activeView = 'instances';
    }
  }

  // Do not pull the user away from another view/profile when a slow import ends.
  function captureDrop() {
    const view = activeView, inst = selectedInstanceId, sid = selectedServerId, tab = serverSubTab;
    const canOpen = () => activeView === view && (view !== 'instances' || selectedInstanceId === inst) &&
      (view !== 'servers' || (selectedServerId === sid && serverSubTab === tab));
    return {
      profile: (i: Instance) => addPack(i, canOpen()),
      server: (s: ServerEntry) => {
        const open = canOpen() && !catalogDownloads.entries.some(e => e.state.kind === 'queued');
        servers = [...servers.filter(old => old.id !== s.id), s];
        if (open) void selectServer(s.id, 'overview');
      },
    };
  }

  async function importArchive() {
    try {
      const path = await api.pickImportArchive();
      if (!path) return;
      const created = captureDrop().profile;
      const added = catalogDownloads.enqueue({ source: 'local', projectId: path, targetKey: 'new-profile',
        title: path.split(/[\\/]/).pop() || 'Архив', destination: 'Новый профиль', version: null }, async report => {
        const rep = await api.importModpack(path, null, report);
        created(rep.instance);
        return packResult(rep);
      });
      addToast(added ? 'Сборка добавлена в загрузки каталога' : 'Эта сборка уже в очереди', 'info');
    } catch (e) { addToast(`Ошибка импорта: ${e}`, 'err'); }
  }

  // The backend persists the full settings object. Merge each patch with the
  // latest successful write so a slow key repeat/reset can't restore old zoom
  // or overwrite an unrelated setting after navigating away.
  type SettingsPatch = Partial<LauncherSettings>;
  let settingsWrites = Promise.resolve();
  function saveSettings(change: SettingsPatch | ((current: LauncherSettings) => SettingsPatch)) {
    const write = settingsWrites.then(async () => {
      const patch = typeof change === 'function' ? change(settings) : change;
      settings = await api.updateSettings({ ...settings, ...patch });
    });
    settingsWrites = write.catch(() => {}); // a failed save must not block the next one
    return write;
  }

  function toggleSideCollapse() {
    if (narrow) {
      narrowExpanded = !narrowExpanded;
      return;
    }
    void saveSettings(s => ({ sidePanelCollapsed: !s.sidePanelCollapsed })).catch(e => addToast(String(e), 'err'));
  }
</script>

<div class="app" class:no-side={!showSidePanel} class:side-collapsed={showSidePanel && sideCollapsed}>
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
      collapsed={sideCollapsed}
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
      {accounts}
      {activeAccount}
      {activeInstance}
      {activeServer}
      {activeView}
      sidePanelCollapsed={sideCollapsed}
      {progress}
      downloads={catalogDownloads}
      onOpenAccounts={() => openAccounts()}
      onSelectAccount={selectAccount}
      onCreateAccount={() => openAccounts(true)}
      onOpenCatalog={() => selectNavView('catalog')}
    />

    {#if !loaded}
      <div class="loading-state" role="status">
        <div class="loading-label"><span class="spinner" aria-hidden="true"></span>Загрузка HostDeck Launcher...</div>
        <span class="skeleton skeleton-stage" aria-hidden="true"></span>
        <span class="skeleton skeleton-row" aria-hidden="true"></span>
        <span class="skeleton skeleton-row" aria-hidden="true"></span>
      </div>
    {:else if activeView === 'instances'}
      <InstancesView
        instance={activeInstance}
        allInstances={instances}
        autoUpdateMods={settings.autoUpdateMods}
        {pendingRefreshTick}
        dragHovering={dragOverWindow}
        {companionServer}
        {network}
        {inviteServer}
        inviteWanOpen={wanOpenFor(inviteServer)}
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
        onOpenCatalogFor={(pt) => {
          catalogRepair = null;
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
        {javas}
        {refreshingNetwork}
        onRefreshNetwork={() => refreshNetwork()}
        autoUpdateMods={settings.autoUpdateMods}
        activeTab={serverSubTab}
        onSelectTab={selectServerTab}
        {network}
        wanOpen={wanOpenFor(activeServer)}
        onProbeUpdated={(sid, res) => {
          if (servers.some((s) => s.id === sid && s.port === res.port)) {
            rememberProbe({ ...res, serverId: sid, upnpOk: Boolean(res.upnpOk) });
          }
        }}
        logs={activeServer ? (serverLogs[activeServer.id] ?? '') : ''}
        onClearLogs={() => {
          if (activeServer) serverLogs = { ...serverLogs, [activeServer.id]: '' };
        }}
        onRefreshServer={refreshServer}
        onServerIconChanged={(id, icon) => { servers = servers.map(s => s.id === id ? { ...s, icon } : s); }}
        discoveredCommands={activeServer ? discoveredServerCommands[activeServer.id] ?? [] : []}
        onDiscoveredCommands={(id, commands) => { discoveredServerCommands = { ...discoveredServerCommands, [id]: commands }; }}
        onQuickCommandsChanged={(id, commands) => { servers = servers.map(s => s.id === id ? { ...s, quickCommands: commands } : s); }}
        installingCore={activeServer !== null && installingCoreIds.includes(activeServer.id)}
        onInstallCore={installCore}
        creatingClient={activeServer !== null && creatingClientIds.includes(activeServer.id)}
        onCreateClient={createClientFromServer}
        onDeleted={(id) => {
          servers = servers.filter((s) => s.id !== id);
          if (selectedServerId === id) selectedServerId = servers[0]?.id ?? null;
        }}
        {repairActions}
        onRefreshFiles={refreshServerFiles}
        contentRevision={activeServer ? serverContentRevision[activeServer.id] ?? 0 : 0}
        onOpenCatalogForServer={(pt) => {
          catalogRepair = null;
          catalogTargetKind = 'server';
          catalogProjectType = pt;
          activeView = 'catalog';
        }}
        onToast={addToast}
      />
    {:else if activeView === 'catalog' || (activeView === 'settings' && configuringCatalogKey)}
      <!-- Keep the search draft (including the actual chosen target) only for this settings detour. -->
      <CatalogView
        {instances}
        {servers}
        {activeInstance}
        {activeServer}
        hasCfKey={hasEmbeddedCfKey || Boolean(settings.curseforgeApiKey?.trim())}
        suspended={activeView !== 'catalog'}
        onConfigureCurseForge={() => {
          configuringCatalogKey = true;
          activeView = 'settings';
        }}
        {pendingRefreshTick}
        downloads={catalogDownloads} repair={catalogRepair}
        onCloseRepair={() => {
          const id = catalogRepair?.target.id;
          selectNavView('servers');
          if (id !== undefined) void selectServer(id, 'console');
        }}
        onContentInstalled={contentInstalled}
        initialProjectType={catalogProjectType}
        initialTargetKind={catalogTargetKind}
        onCreatedInstance={inst => addPack(inst, activeView === 'catalog')}
        onToast={addToast}
      />
    {:else if activeView === 'worlds'}
      <WorldsView {instances} {activeInstance} {servers} onOpenServerSettings={(id) => selectServer(id, 'properties')} onToast={addToast} />
    {:else if activeView === 'accounts'}
      <AccountsView
        {accounts}
        focusCreateTick={accountsCreateTick}
        customMsClientId={settings.customMsClientId}
        onUpdateAccounts={(list) => (accounts = list)}
        onToast={addToast}
      />
    {/if}
    {#if loaded && activeView === 'settings'}
      <SettingsView
        {dataDir}
        {cpuCores}
        {javas}
        {settings}
        {hasEmbeddedCfKey}
        {appVersion}
        {checkingLauncherRelease}
        onCheckLauncherRelease={() => checkLauncherRelease(true)}
        onSaveSettings={saveSettings}
        onReturnToCatalog={configuringCatalogKey ? () => {
          if (activeView === 'settings' && configuringCatalogKey) selectNavView('catalog');
        } : undefined}
        onUpdateJavas={(list) => (javas = list)}
        onToast={addToast}
      />
    {/if}
  </main>
</div>

<PackImport ready={loaded && isTauriEnv()} profile={activeInstance} downloads={catalogDownloads} capture={captureDrop}
  onPending={() => pendingRefreshTick++} onToast={addToast} bind:hovering={dragOverWindow} />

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

<ToastHost store={toastStore} />

{#if launcherRelease}
  <Modal label="Обновление лаунчера" onClose={closeLauncherRelease}>
    <h2>Доступна новая версия лаунчера</h2>
    <p>Установлена версия {appVersion}. Новая версия: <b>{launcherRelease.version}</b>.</p>
    <div class="release-notes" aria-label="Описание обновления">{@html releaseNotesHtml}</div>
    {#if launcherReleaseError}<p class="release-error" role="alert">{launcherReleaseError}</p>{/if}
    {#if downloadedLauncherRelease}
      <p class="hint">Файл {downloadedLauncherRelease} загружен, контрольная сумма SHA-256 проверена. Перед установкой закройте Minecraft и дождитесь окончания загрузок.</p>
      {#if confirmingServerStop}
        <p class="release-error" role="alert">Остановить запущенные серверы и установить обновление? Если сервер не завершится вовремя, он может быть остановлен принудительно.</p>
      {/if}
    {:else}
      <p class="hint">Файл скачивается из GitHub Releases и проверяется по SHA-256.</p>
    {/if}
    <div class="modal-actions">
      <button type="button" class="btn-secondary" disabled={downloadingLauncherRelease || installingLauncherRelease} onclick={closeLauncherRelease}>Позже</button>
      {#if !downloadedLauncherRelease}
        <button type="button" class="btn-primary" disabled={downloadingLauncherRelease} aria-busy={downloadingLauncherRelease} onclick={downloadLauncherRelease}>
          {downloadingLauncherRelease ? 'Загрузка и проверка SHA-256…' : 'Скачать обновление'}
        </button>
      {:else if confirmingServerStop}
        <button type="button" class="btn-secondary" disabled={installingLauncherRelease} onclick={() => (confirmingServerStop = false)}>Назад</button>
        <button type="button" class="btn-primary" disabled={installingLauncherRelease} aria-busy={installingLauncherRelease} onclick={() => installLauncherRelease(true)}>
          {installingLauncherRelease ? 'Подготовка установки…' : 'Остановить серверы и установить'}
        </button>
      {:else}
        <button type="button" class="btn-primary" disabled={installingLauncherRelease} aria-busy={installingLauncherRelease} onclick={requestLauncherInstall}>
          {installingLauncherRelease ? 'Подготовка установки…' : 'Установить обновление'}
        </button>
      {/if}
    </div>
  </Modal>
{/if}

<HoverTip enabled={settings.showTooltips} />

<style>
  .release-error { color: var(--semantic-danger); overflow-wrap: anywhere; }
  .release-notes {
    max-height: 35vh;
    overflow: auto;
    overflow-wrap: anywhere;
    margin: 16px 0;
    line-height: 1.5;
  }
  .release-notes :global(h1), .release-notes :global(h2),
  .release-notes :global(h3), .release-notes :global(h4) {
    color: var(--text-primary);
    font-size: 15px;
    font-weight: 800;
    margin: 16px 0 8px;
  }
  .release-notes :global(p), .release-notes :global(ul),
  .release-notes :global(ol), .release-notes :global(pre),
  .release-notes :global(blockquote) { margin: 8px 0; }
  .release-notes :global(ul), .release-notes :global(ol) { padding-left: 22px; }
  .release-notes :global(ul) { list-style: disc; }
  .release-notes :global(ol) { list-style: decimal; }
  .release-notes :global(li + li) { margin-top: 8px; }
  .release-notes :global(li::marker) { color: var(--accent-primary); }
  .release-notes :global(pre) { white-space: pre-wrap; }
  .release-notes :global(blockquote) { border-left: 2px solid var(--border-strong); padding-left: 12px; }
  .release-notes > :global(:first-child) { margin-top: 0; }
  .release-notes > :global(:last-child) { margin-bottom: 0; }
</style>
