import { Channel, invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { ModRepair } from './missingMods';
import type { PackLink } from './packDrop';
import { version as packageVersion } from '../../package.json';
import type {
  Account,
  BackupResp,
  BootstrapData,
  CatalogCategory,
  CatalogDescriptionRef,
  CatalogHit,
  CatalogInstallReport,
  CatalogSource,
  CatalogTransfer,
  CatalogVersion,
  ClientSnapshot,
  CollectPendingResp,
  CompanionSyncResp,
  CrashDiagnosis,
  DeviceCodePrompt,
  ImportReport,
  InstalledMod,
  Instance,
  InstanceStorage,
  JavaRuntime,
  LauncherSettings,
  LoaderKind,
  LoaderVersionItem,
  MclogsUploadResp,
  McVersionItem,
  ModSideOverride,
  ModVersionTarget,
  NetworkInfo,
  PackServerVersions,
  PreparedServerPack,
  PendingCfFile,
  PendingInstanceUpdate,
  PortProbeResult,
  ProgressEvent,
  ServerCoreStatus,
  ServerEntry,
  ServerResources,
  ServerNetProbeEvent,
  TunnelInfo,
  WorldInfo,
  WorldTransferPreview,
  WorldTransferResult,
  WorldTransferTarget,
} from './types';

export interface LauncherRelease { version: string; notes: string }

type ServerWorldSelection = { serverId: number; worldFolder: string; dimensionFolder: string };

export function isTauriEnv(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

function previewBootstrap(): BootstrapData {
  return {
    appVersion: packageVersion,
    dataDir: 'C:\\Users\\player\\AppData\\Roaming\\HostDeckLauncher',
    accounts: [
      {
        id: 'off-preview',
        kind: 'offline',
        username: 'HostDeckPlayer',
        uuid: '8f4c12a0993138e0a1b2c3d4e5f60708',
        skinVariant: 'classic',
        active: true,
      },
    ],
    instances: [
      {
        id: 'fabric-smp-1',
        name: 'Fabric SMP 1.21.4',
        mcVersion: '1.21.4',
        loader: 'fabric',
        loaderVersion: '0.16.10',
        ramMb: 4096,
        jvmArgs: '-XX:+UseG1GC',
        width: 1280,
        height: 720,
        cpuLimit: 100,
        companionServerId: 1,
        companionModEnabled: true,
        status: 'stopped',
        playTimeSec: 5400,
      },
    ],
    servers: [
      {
        id: 1,
        name: 'SMP Companion',
        core: 'fabric',
        mcVersion: '1.21.4',
        loaderVersion: '0.16.10',
        port: 25565,
        ramGb: 4,
        maxPlayers: 10,
        seed: '',
        cpuLimit: 75,
        status: 'stopped',
        cpu: 0,
        ramUseGb: 0,
        diskGb: 0.42,
        uptimeSec: 0,
        linkedInstanceId: 'fabric-smp-1',
        command: ['java', '-Xmx4G', '-jar', 'fabric-server-launch.jar', 'nogui'],
        sw: {
          whitelist: false,
          onlineMode: false,
          pvp: true,
          commandBlocks: false,
          flight: true,
        },
        backups: {
          mode: 'manual',
          count: 1,
          keep: 5,
          sizeMb: 38.4,
          last: 'Сегодня 14:20',
          items: [{ file: 'srv-1-initial.zip', sizeMb: 38.4, mtime: 1796180000 }],
        },
      },
    ],
    settings: {
      uiScale: 100,
      minimizeToTray: true,
      closeToTray: true,
      hideOnGameLaunch: false,
      defaultRamMb: 4096,
      defaultCpuLimit: 100,
      customMsClientId: '',
      playitEnabled: false,
      zerotierEnabled: false,
      companionIpcPort: 29485,
      showTooltips: true,
      autoUpdateMods: false,
      repairClientPackMods: true,
      curseforgeApiKey: '',
      sidePanelCollapsed: false,
    },
    javas: [
      { major: 17, path: 'C:\\Program Files\\Eclipse Adoptium\\jdk-17\\bin\\java.exe', label: 'Temurin JDK 17', managed: false },
      { major: 21, path: 'C:\\Program Files\\Eclipse Adoptium\\jdk-21\\bin\\java.exe', label: 'Temurin JDK 21', managed: true },
    ],
    lanIp: '192.168.1.42',
    cpuCores: 12,
    hasEmbeddedCfKey: false,
  };
}

async function call<T>(cmd: string, args?: Record<string, unknown>, fallback?: () => T): Promise<T> {
  if (!isTauriEnv()) {
    if (fallback) return fallback();
    throw new Error(`Команда "${cmd}" доступна только в десктоп-приложении HostDeck Launcher`);
  }
  return invoke<T>(cmd, args);
}

type OnCatalogProgress = (event: CatalogTransfer) => void;
function catalogChannel(handler?: OnCatalogProgress) {
  return handler && isTauriEnv() ? new Channel<CatalogTransfer>(handler) : null;
}

async function withDroppedFile<T>(file: File, report: OnCatalogProgress, finish: (token: string) => Promise<T>): Promise<T> {
  const token = await call<string>('begin_dropped_file', { name: file.name, size: file.size });
  try {
    const chunkSize = 1024 * 1024;
    let lastUpdate = 0;
    report({ kind: 'staging', file: file.name, copied: 0, total: file.size });
    for (let i = 0; i < file.size; i += chunkSize) {
      const bytes = await file.slice(i, i + chunkSize).arrayBuffer();
      await invoke('append_dropped_file', bytes, { headers: { 'x-drop-token': token } });
      const copied = i + bytes.byteLength, now = performance.now();
      if (copied === file.size || now - lastUpdate > 150) {
        report({ kind: 'staging', file: file.name, copied, total: file.size });
        lastUpdate = now;
      }
    }
    return await finish(token);
  } finally {
    await call<void>('discard_dropped_file', { token }).catch(() => {});
  }
}

export const api = {
  getBootstrap: () => call<BootstrapData>('get_bootstrap', undefined, previewBootstrap),
  checkLauncherRelease: () => call<LauncherRelease | null>('check_launcher_release', undefined, () => null),
  downloadLauncherRelease: (version: string) => call<string>('download_launcher_release', { version }),
  discardLauncherRelease: () => call<void>('discard_launcher_release'),
  installLauncherRelease: (stopServers: boolean) => call<void>('install_launcher_release', { stopServers }),

  updateSettings: (settings: LauncherSettings) =>
    call<LauncherSettings>('update_settings', { settings }, () => settings),

  openDataDir: (instanceId?: string) => call<void>('open_data_dir', { instanceId: instanceId ?? null }, () => undefined),
  openExternalTarget: (target: string) =>
    call<void>('open_external_target', { target }, () => undefined),

  hideToTray: () => call<void>('hide_to_tray', undefined, () => undefined),
  quitApp: () => call<void>('quit_app', undefined, () => undefined),
  reportUiHealth: (payload: {
    mounted: boolean;
    activeView: string;
    rootHtmlLen: number;
    clientWidth: number;
    clientHeight: number;
    lastError?: string | null;
  }) => call<void>('report_ui_health', { ...payload, lastError: payload.lastError ?? null }, () => undefined),

  // Native file dialogs (desktop)
  pickImportArchive: () => call<string | null>('pick_import_archive', undefined, () => null),
  pickExportMrpack: (defaultName: string) =>
    call<string | null>('pick_export_mrpack', { defaultName }, () => null),
  pickInstanceIcon: () => call<string | null>('pick_instance_icon', undefined, () => null),
  pickServerIcon: () => call<string | null>('pick_server_icon', undefined, () => null),
  readServerIconSource: (imagePath: string) => call<string>('read_server_icon_source_cmd', { imagePath }),
  setServerIcon: (serverId: number, pngData: string | null) => call<ServerEntry>('set_server_icon_cmd', { serverId, pngData }),
  saveTextFile: (suggestedName: string, content: string) =>
    call<string | null>('save_text_file_cmd', { suggestedName, content }, () => null),
  openCrashReports: (kind: 'instance' | 'server', id: string) =>
    call<void>('open_crash_reports_cmd', { kind, id }, () => undefined),
  getInstanceStorage: (instanceId: string) =>
    call<InstanceStorage>('get_instance_storage_cmd', { instanceId }, () => ({ totalBytes: 0, parts: [] })),
  clearInstanceLogs: (instanceId: string) =>
    call<number>('clear_instance_logs_cmd', { instanceId }, () => 0),

  // Accounts & skins
  loginOffline: (username: string) => call<Account[]>('login_offline', { username }),
  loginMicrosoftWebview: () => call<Account[]>('login_microsoft_webview'),
  startMsDeviceCode: () => call<DeviceCodePrompt>('start_ms_device_code'),
  pollMsDeviceCode: (deviceCode: string) => call<Account[]>('poll_ms_device_code', { deviceCode }),
  refreshAccount: (id: string) => call<Account[]>('refresh_account', { id }),
  selectAccount: (id: string) => call<Account[]>('select_account', { id }),
  deleteAccount: (id: string) => call<Account[]>('delete_account', { id }),
  uploadSkinBase64: (accountId: string, pngBase64: string, variant: string) =>
    call<Account[]>('upload_skin_base64', { accountId, pngBase64, variant }),

  // Java & Versions
  listJavas: () => call<JavaRuntime[]>('list_javas', undefined, () => previewBootstrap().javas),
  installJava: (major: number) => call<JavaRuntime[]>('install_java', { major }),
  listMcVersions: (force = false) =>
    call<McVersionItem[]>('list_mc_versions', { force }, () => [
      { id: '1.21.4', kind: 'release', url: '', releaseTime: '2024-12-03T00:00:00Z' },
      { id: '1.21.1', kind: 'release', url: '', releaseTime: '2024-08-08T00:00:00Z' },
      { id: '1.20.4', kind: 'release', url: '', releaseTime: '2023-12-07T00:00:00Z' },
      { id: '1.20.1', kind: 'release', url: '', releaseTime: '2023-06-12T00:00:00Z' },
    ]),
  listLoaderVersions: (loader: LoaderKind, mcVersion: string) =>
    call<LoaderVersionItem[]>('list_loader_versions_cmd', { loader, mcVersion }, () => [
      { version: 'latest', stable: true },
    ]),

  // Instances
  createInstance: (req: {
    name: string;
    mcVersion: string;
    loader: LoaderKind;
    loaderVersion?: string | null;
    ramMb?: number;
    templateSourceId?: string | null;
  }) => call<Instance>('create_instance', { req }),
  setInstanceIcon: (instanceId: string, imagePath?: string | null) =>
    call<Instance>('set_instance_icon_cmd', { instanceId, imagePath: imagePath ?? null }),
  cloneInstance: (instanceId: string, newName?: string | null, includeWorlds = false) =>
    call<Instance>('clone_instance_cmd', {
      instanceId,
      newName: newName ?? null,
      includeWorlds,
    }),
  copyProfileTemplate: (
    srcInstanceId: string,
    dstInstanceId: string,
    includeOptions = true,
    includeServers = true
  ) =>
    call<number>('copy_profile_template_cmd', {
      srcInstanceId,
      dstInstanceId,
      includeOptions,
      includeServers,
    }),
  createDesktopShortcut: (instanceId: string, quickPlayServerId?: number | null) =>
    call<string>('create_desktop_shortcut_cmd', {
      instanceId,
      quickPlayServerId: quickPlayServerId ?? null,
    }),
  updateInstance: (inst: Instance) => call<Instance>('update_instance', { inst }),
  deleteInstance: (id: string) => call<void>('delete_instance', { id }),
  launchInstance: (instanceId: string, quickPlayServerId?: number | null) =>
    call<void>('launch_instance_cmd', {
      instanceId,
      quickPlayServerId: quickPlayServerId ?? null,
    }),
  getInstanceLogs: (instanceId: string) =>
    call<string>('get_instance_logs', { instanceId }, () => ''),
  importModpack: (archivePath: string, customName?: string | null, report?: OnCatalogProgress) =>
    call<ImportReport>('import_modpack_cmd', {
      archivePath,
      customName: customName ?? null,
      onProgress: catalogChannel(report),
    }),
  resolvePackLink: (link: PackLink) => call<{ projectId: string; versionId: string | null }>('resolve_pack_link', link),
  installDroppedFile: (file: File, instanceId: string | null, report: OnCatalogProgress, pendingOnly = false) =>
    withDroppedFile(file, report, token => call<{ kind: 'pack'; result: ImportReport } | { kind: 'pending'; result: CollectPendingResp }>(
      'install_dropped_file', { token, instanceId, pendingOnly, onProgress: catalogChannel(report) })),
  prepareDroppedServerPack: (file: File, report: OnCatalogProgress) =>
    withDroppedFile(file, report, token => call<PreparedServerPack>('prepare_dropped_server_pack', { token, onProgress: catalogChannel(report) })),
  prepareLinkedServerPack: (link: PackLink, report: OnCatalogProgress) =>
    call<PreparedServerPack>('prepare_catalog_server_pack', { ...link, onProgress: catalogChannel(report) }),
  createServerFromPack: (token: string, versions: PackServerVersions) => call<ServerEntry>('create_server_from_pack', { token, versions }),
  discardServerPack: (token: string) => call<void>('discard_server_pack', { token }),
  installRepairJar: (file: File, { target, missing }: ModRepair, report: OnCatalogProgress) =>
    withDroppedFile(file, report, token => call<string>('install_repair_jar', {
      token, serverId: target.id, loader: target.loader, mcVersion: target.mcVersion, requiredId: missing.id,
    })),
  installModpack: (params: {
    source?: CatalogSource;
    projectId: string;
    versionId?: string | null;
    loader?: string | null;
    mcVersion?: string | null;
    iconUrl?: string | null;
  }, onProgress?: OnCatalogProgress) =>
    call<ImportReport>('install_modpack_from_catalog', {
      onProgress: catalogChannel(onProgress),
      source: params.source || 'modrinth',
      projectId: params.projectId,
      versionId: params.versionId || null,
      loader: params.loader || null,
      mcVersion: params.mcVersion || null,
      iconUrl: params.iconUrl || null,
    }),
  exportModpack: (
    instanceId: string,
    destPath: string,
    serverName?: string | null,
    serverAddr?: string | null
  ) =>
    call<string>('export_modpack_cmd', {
      instanceId,
      destPath,
      serverName: serverName ?? null,
      serverAddr: serverAddr ?? null,
    }),

  // Modrinth & CurseForge Catalog & Content
  listCatalogCategories: (source: CatalogSource, projectType: string) =>
    call<CatalogCategory[]>('list_catalog_categories', { source, projectType }, () => []),
  searchCatalog: (params: {
    source?: CatalogSource;
    query: string;
    projectType: string;
    loader?: string | null;
    mcVersion?: string | null;
    category?: string | null;
    sort: string;
    serverOnly: boolean;
    limit?: number;
    offset?: number;
  }) =>
    call<{ hits: CatalogHit[]; totalHits: number }>(
      'search_catalog',
      {
        source: params.source || 'modrinth',
        query: params.query,
        projectType: params.projectType,
        loader: params.loader || null,
        mcVersion: params.mcVersion || null,
        category: params.category || null,
        sort: params.sort,
        serverOnly: params.serverOnly,
        limit: params.limit ?? 24,
        offset: params.offset ?? 0,
      },
      () => ({ hits: [], totalHits: 0 })
    ),
  findModrinthProjectByHash: (sha1: string) => call<string | null>('find_modrinth_project_by_hash', { sha1 }),
  getCatalogDescription: (reference: CatalogDescriptionRef) =>
    call<string | null>('get_catalog_description', reference),
  getCatalogVersions: (
    projectId: string,
    loader?: string | null,
    mcVersion?: string | null,
    source: CatalogSource = 'modrinth',
    projectType?: string | null
  ) =>
    call<CatalogVersion[]>('get_catalog_versions', {
      source,
      projectId,
      projectType: projectType || null,
      loader: loader || null,
      mcVersion: mcVersion || null,
    }),
  installCatalogItem: (params: {
    source?: CatalogSource;
    targetKind: 'instance' | 'server';
    targetId: string;
    projectId: string;
    projectType: string;
    repairFor?: string;
    versionId?: string | null;
    loader?: string | null;
    mcVersion?: string | null;
  }, onProgress?: OnCatalogProgress) =>
    call<CatalogInstallReport>('install_catalog_item', {
      onProgress: catalogChannel(onProgress),
      source: params.source || 'modrinth',
      ...(params.repairFor ? { repairFor: params.repairFor } : {}),
      targetKind: params.targetKind,
      targetId: params.targetId,
      projectId: params.projectId,
      projectType: params.projectType,
      versionId: params.versionId || null,
      loader: params.loader || null,
      mcVersion: params.mcVersion || null,
    }),
  listModVersions: (target: ModVersionTarget) => call<CatalogVersion[]>('list_mod_versions', { target }),
  changeModVersion: (target: ModVersionTarget, selection: { kind: 'catalog'; versionId: string; automatic?: boolean } | { kind: 'pin'; pinned: boolean }) =>
    call<string>('change_mod_version', { target, selection }),
  replaceModWithJar: (target: ModVersionTarget, file: File, report: OnCatalogProgress) =>
    withDroppedFile(file, report, token => call<string>('change_mod_version', { target, selection: { kind: 'local', token } })),
  listInstalledContent: (targetKind: 'instance' | 'server', targetId: string, projectType: string) =>
    call<InstalledMod[]>(
      'list_installed_content_cmd',
      { targetKind, targetId, projectType },
      () => []
    ),
  checkModSides: (instanceId: string) => call<{ mods: { file: string; sha1: string | null; side: string; reason: string; warnings: string[] }[]; modrinthOnline: boolean }>('check_mod_sides_cmd', { instanceId }),
  deleteCatalogFile: (args: { targetKind: 'instance' | 'server'; targetId: string; projectType: string; file: string; hash: string; source: CatalogSource; projectId: string }) =>
    call<void>('delete_catalog_file_cmd', args),
  toggleContent: (targetKind: 'instance' | 'server', targetId: string, projectType: string, file: string) =>
    call<boolean>('toggle_content_cmd', { targetKind, targetId, projectType, file }),
  deleteContent: (targetKind: 'instance' | 'server', targetId: string, projectType: string, file: string) =>
    call<void>('delete_content_cmd', { targetKind, targetId, projectType, file }),
  setModSideOverride: (
    targetKind: 'instance' | 'server',
    targetId: string,
    file: string,
    sideOverride: ModSideOverride
  ) =>
    call<void>('set_mod_side_override_cmd', {
      targetKind,
      targetId,
      file,
      sideOverride,
    }),
  setContentEnabledBatch: (
    targetKind: 'instance' | 'server',
    targetId: string,
    projectType: string,
    files: string[],
    enabled: boolean
  ) =>
    call<number>('set_content_enabled_batch_cmd', {
      targetKind,
      targetId,
      projectType,
      files,
      enabled,
    }),
  deleteContentBatch: (
    targetKind: 'instance' | 'server',
    targetId: string,
    projectType: string,
    files: string[]
  ) =>
    call<number>('delete_content_batch_cmd', {
      targetKind,
      targetId,
      projectType,
      files,
    }),
  analyzeLogs: (kind: 'instance' | 'server', id: string) =>
    call<CrashDiagnosis>('analyze_logs_cmd', { kind, id }),
  uploadLogMclogs: (kind: 'instance' | 'server', id: string) =>
    call<MclogsUploadResp>('upload_log_mclogs_cmd', { kind, id }),
  getPendingCfFiles: (instanceId: string) =>
    call<PendingCfFile[]>('get_pending_cf_files', { instanceId }, () => []),
  collectPendingCfFromDownloads: (instanceId: string, recentHashesOnly = false) =>
    call<CollectPendingResp>('collect_pending_cf_from_downloads_cmd', { instanceId, recentHashesOnly }),
  collectAllPendingCfFromDownloads: (recentHashesOnly = true) =>
    call<PendingInstanceUpdate[]>('collect_all_pending_cf_from_downloads_cmd', { recentHashesOnly }, () => []),
  openCfWebviewDownloader: (instanceId: string, startFileId?: number | null) =>
    call<void>('open_cf_webview_downloader', { instanceId, startFileId: startFileId ?? null }),
  dismissPendingCfFiles: (instanceId: string) =>
    call<void>('dismiss_pending_cf_files', { instanceId }),

  // Worlds
  pickWorldIcon: () => call<string | null>('pick_world_icon', undefined, () => null),
  setWorldIcon: (sourceKind: string, sourceId: string, folder: string, imagePath: string | null) =>
    call<void>('set_world_icon_cmd', { sourceKind, sourceId, folder, imagePath }),
  listWorlds: (instanceId: string) => call<WorldInfo[]>('list_worlds_cmd', { instanceId }, () => []),
  listServerWorlds: (serverId: number) =>
    call<WorldInfo[]>('list_server_worlds_cmd', { serverId }, () => []),
  listAllWorlds: () =>
    call<WorldInfo[]>('list_all_worlds_cmd', undefined, () => [
      {
        folder: 'world',
        name: 'SMP Companion World',
        gameMode: 'Выживание',
        hardcore: false,
        versionName: '1.21.4',
        seed: '849102938412',
        sizeMb: 42.6,
        sourceKind: 'server',
        sourceId: '1',
        sourceName: 'SMP Companion',
        path: 'HostDeckData/servers/1/world',
        lastPlayed: Date.now(),
        dimensions: [
          { kind: 'overworld', folder: 'world', path: 'HostDeckData/servers/1/world', sizeMb: 28.1 },
          { kind: 'nether', folder: 'world/DIM-1', path: 'HostDeckData/servers/1/world/DIM-1', sizeMb: 9 },
          { kind: 'end', folder: 'world/DIM1', path: 'HostDeckData/servers/1/world/DIM1', sizeMb: 5.5 },
        ],
      },
    ]),
  backupWorld: (instanceId: string, worldFolder: string) =>
    call<string>('backup_world_cmd', { instanceId, worldFolder }),
  backupServerWorld: (selection: ServerWorldSelection) =>
    call<string>('backup_server_world_cmd', selection),
  openWorldBackupsFolder: () =>
    call<void>('open_world_backups_folder_cmd', undefined, () => undefined),
  previewWorldTransfer: (serverId: number) =>
    call<WorldTransferPreview>('preview_world_transfer_cmd', { serverId }, () => ({
      target: { levelFolder: 'world', replaceFolders: ['world'] }, serverPath: `HostDeckData/servers/${serverId}`,
      historyPath: `HostDeckData/backups/srv-${serverId}/worlds-before-transfer`, hasHistory: false, legacyFolders: [],
    })),
  transferWorldToServer: (instanceId: string, worldFolder: string, serverId: number, expected: WorldTransferTarget) =>
    call<WorldTransferResult>('transfer_world_to_server_cmd', { instanceId, worldFolder, serverId, expected }),
  transferServerWorldToInstance: (selection: ServerWorldSelection, instanceId: string) =>
    call<string>('transfer_server_world_to_instance_cmd', { ...selection, instanceId }),

  // Built-in Dedicated Servers
  createServer: (name: string, core: string, mcVersion: string, port?: number | null, ramGb = 4) =>
    call<ServerEntry>('create_server_cmd', { name, core, mcVersion, port: port ?? null, ramGb }),
  inspectServerCore: (serverId: number) =>
    call<ServerCoreStatus>('inspect_server_core_cmd', { serverId }, () => ({ state: 'unknown' })),
  listServerVersions: (core: string) =>
    call<string[]>('list_server_versions_cmd', { core }, () => []),
  getServerProperties: (serverId: number) =>
    call<Record<string, string>>('get_server_properties_cmd', { serverId }, () => ({
      'view-distance': '10',
      'simulation-distance': '10',
      'entity-broadcast-range-percentage': '100',
      gamemode: 'survival',
      difficulty: 'easy',
      hardcore: 'false',
      pvp: 'true',
      'allow-flight': 'true',
      'enable-command-block': 'false',
      'spawn-protection': '16',
      'level-name': 'world',
      'level-seed': '',
      'level-type': 'minecraft:normal',
      'generate-structures': 'true',
      'allow-nether': 'true',
      'spawn-monsters': 'true',
      'spawn-animals': 'true',
      'spawn-npcs': 'true',
      motd: 'SMP Companion',
      'server-port': '25565',
      'max-players': '10',
      'online-mode': 'false',
      'enforce-secure-profile': 'false',
      'white-list': 'false',
    })),
  saveServerProperties: (serverId: number, props: Record<string, string>) =>
    call<ServerEntry>('save_server_properties_cmd', { serverId, props }),
  updateServerResources: (server: ServerResources) => call<ServerEntry>('update_server_cmd', { server }),
  deleteServer: (serverId: number) => call<void>('delete_server_cmd', { serverId }),
  installServerCore: (
    serverId: number,
    core: string,
    mcVersion: string,
    loaderVersion: string | null,
    eula: boolean
  ) =>
    call<ServerEntry>('install_server_core_cmd', {
      serverId,
      core,
      mcVersion,
      loaderVersion,
      eula,
    }),
  createClientFromServer: (serverId: number) =>
    call<ClientSnapshot>('create_client_from_server_cmd', { serverId }),
  syncCompanionServer: (instanceId: string) =>
    call<CompanionSyncResp>('sync_companion_server_cmd', { instanceId }),
  startServer: (serverId: number) => call<void>('start_server_cmd', { serverId }),
  stopServer: (serverId: number) => call<void>('stop_server_cmd', { serverId }),
  forceStopServer: (serverId: number) => call<void>('stop_server_cmd', { serverId, force: true }),
  setServerQuickCommands: (serverId: number, commands: string[]) =>
    call<ServerEntry>('set_server_quick_commands_cmd', { serverId, commands }),
  sendServerCommand: (serverId: number, command: string) =>
    call<void>('send_server_command_cmd', { serverId, command }),
  getServerLogs: (serverId: number) => call<string>('get_server_logs_cmd', { serverId }, () => ''),
  backupServer: (serverId: number) => call<BackupResp>('backup_server_cmd', { serverId }),
  restoreServerBackup: (serverId: number, file: string) =>
    call<ServerEntry>('restore_server_backup_cmd', { serverId, file }),
  deleteServerBackup: (serverId: number, file: string) =>
    call<ServerEntry>('delete_server_backup_cmd', { serverId, file }),
  openServerBackupsFolder: (serverId: number) =>
    call<void>('open_server_backups_folder_cmd', { serverId }, () => undefined),
  probeServerPort: (port: number, checkWan = true) =>
    call<PortProbeResult>('probe_server_port_cmd', { port, checkWan }, () => ({
      port,
      tcpListening: false,
      udpFree: true,
      upnpOk: null,
      wanIp: null,
      wanOpen: null,
    })),
  detectTunnels: () => call<TunnelInfo[]>('detect_tunnels_cmd', undefined, () => []),
  getNetworkInfo: () =>
    call<NetworkInfo>('get_network_info', undefined, () => ({
      lanIp: '127.0.0.1',
      wanIp: null,
      tunnels: [],
    })),
};

export interface InstanceStatusEvent {
  id: string;
  status: 'stopped' | 'preparing' | 'running';
  lastPlayed?: number | null;
  playTimeSec?: number | null;
}

export async function subscribeEvents(handlers: {
  onProgress?: (ev: ProgressEvent) => void;
  onServersTick?: (servers: ServerEntry[]) => void;
  onInstanceStatus?: (ev: InstanceStatusEvent) => void;
  onInstanceSelect?: (id: string) => void;
  onLaunchError?: (err: string) => void;
  onClientPackRestored?: (ev: { id: string; count: number }) => void;
  onInstanceLog?: (ev: { id: string; line: string }) => void;
  onInstanceExit?: (ev: { id: string; code: number | null }) => void;
  onServerStopError?: (error: string) => void;
  onServerLogReset?: (id: number) => void;
  onServerLog?: (ev: { id: number; line: string }) => void;
  onServerNetProbe?: (ev: ServerNetProbeEvent) => void;
  onDiagSwitchView?: (view: string) => void;
  onCfPendingUpdated?: (ev: { instanceId: string; collected: number; remaining: PendingCfFile[] }) => void;
}): Promise<UnlistenFn[]> {
  if (!isTauriEnv()) return [];
  const unsubs: UnlistenFn[] = [];
  if (handlers.onProgress) {
    unsubs.push(await listen<ProgressEvent>('task-progress', (e) => handlers.onProgress?.(e.payload)));
  }
  if (handlers.onServersTick) {
    unsubs.push(await listen<ServerEntry[]>('servers-tick', (e) => handlers.onServersTick?.(e.payload)));
  }
  if (handlers.onInstanceStatus) {
    unsubs.push(
      await listen<InstanceStatusEvent>('instance-status', (e) => handlers.onInstanceStatus?.(e.payload))
    );
  }
  if (handlers.onInstanceSelect) {
    unsubs.push(await listen<string>('instance-select', (e) => handlers.onInstanceSelect?.(e.payload)));
  }
  if (handlers.onLaunchError) {
    unsubs.push(await listen<string>('launch-error', (e) => handlers.onLaunchError?.(e.payload)));
  }
  if (handlers.onClientPackRestored) {
    unsubs.push(await listen<{ id: string; count: number }>('client-pack-restored', (e) => handlers.onClientPackRestored?.(e.payload)));
  }
  if (handlers.onInstanceLog) {
    unsubs.push(
      await listen<{ id: string; line: string }>('instance-log', (e) =>
        handlers.onInstanceLog?.(e.payload)
      )
    );
  }
  if (handlers.onInstanceExit) {
    unsubs.push(
      await listen<{ id: string; code: number | null }>('instance-exit', (e) =>
        handlers.onInstanceExit?.(e.payload)
      )
    );
  }
  if (handlers.onServerStopError) {
    unsubs.push(await listen<string>('server-stop-error', (e) => handlers.onServerStopError?.(e.payload)));
  }
  if (handlers.onServerLogReset) {
    unsubs.push(await listen<number>('server-log-reset', (e) => handlers.onServerLogReset?.(e.payload)));
  }
  if (handlers.onServerLog) {
    unsubs.push(
      await listen<{ id: number; line: string }>('server-log', (e) => handlers.onServerLog?.(e.payload))
    );
  }
  if (handlers.onServerNetProbe) {
    unsubs.push(
      await listen<ServerNetProbeEvent>('server-net-probe', (e) =>
        handlers.onServerNetProbe?.(e.payload)
      )
    );
  }
  if (handlers.onDiagSwitchView) {
    unsubs.push(
      await listen<string>('diag-switch-view', (e) => handlers.onDiagSwitchView?.(e.payload))
    );
  }
  if (handlers.onCfPendingUpdated) {
    unsubs.push(
      await listen<{ instanceId: string; collected: number; remaining: PendingCfFile[] }>(
        'cf-pending-updated',
        (e) => handlers.onCfPendingUpdated?.(e.payload)
      )
    );
  }
  return unsubs;
}
