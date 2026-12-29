export type NavView =
  | 'instances'
  | 'servers'
  | 'catalog'
  | 'worlds'
  | 'accounts'
  | 'settings';

export type InstanceTab = 'overview' | 'content' | 'logs' | 'settings';
export type ServerTab = 'overview' | 'console' | 'properties' | 'mods' | 'backups' | 'network';
export type ModSideOverride = 'auto' | 'client' | 'server' | 'both';
export type CatalogSource = 'modrinth' | 'curseforge';
export type CatalogDescriptionRef = { source: CatalogSource; projectId: string } | { source: 'modrinth'; sha1: string };

export type AccountKind = 'microsoft' | 'offline';
export type LoaderKind = 'vanilla' | 'fabric' | 'quilt' | 'forge' | 'neoforge';

export interface Account {
  id: string;
  kind: AccountKind;
  username: string;
  uuid: string;
  expiresAt?: number | null;
  skinUrl?: string | null;
  skinVariant: 'classic' | 'slim';
  active: boolean;
}

export interface Instance {
  id: string;
  name: string;
  mcVersion: string;
  loader: LoaderKind;
  loaderVersion?: string | null;
  ramMb: number;
  jvmArgs: string;
  width: number;
  height: number;
  cpuLimit: number;
  javaPath?: string | null;
  companionServerId?: number | null;
  sourceServerId?: number | null;
  companionModEnabled: boolean;
  status: 'stopped' | 'preparing' | 'running';
  lastPlayed?: number | string | null;
  playTimeSec: number;
  icon?: string | null;
}

export interface ModVersionTarget {
  targetKind: 'instance' | 'server';
  targetId: string;
  file: string;
  sha1: string;
  loader: string;
  mcVersion: string;
}

export interface InstalledMod {
  versionPinned?: boolean;
  file: string;
  sizeBytes: number;
  enabled: boolean;
  sha1?: string | null;
  source?: CatalogSource | null;
  projectId?: string | null;
  slug?: string | null;
  title?: string | null;
  versionId?: string | null;
  versionNumber?: string | null;
  serverSide?: string | null;
  clientSide?: string | null;
  iconData?: string | null;
  sideOverride?: ModSideOverride | null;
}

export interface CrashDiagnosis {
  hasIssue: boolean;
  severity: 'ok' | 'warn' | 'error' | string;
  summary: string;
  culpritMod?: string | null;
  suggestion: string;
  logSource: string;
  snippet: string;
}

export interface MclogsUploadResp {
  id: string;
  url: string;
}

export type DimensionKind = 'overworld' | 'nether' | 'end';
export interface ServerWorldDimension {
  kind: DimensionKind;
  folder: string;
  path: string;
  sizeMb: number;
}

export interface WorldInfo {
  /** Source-local save key; a server group may have dimensions but no matching root. */
  folder: string;
  name: string;
  gameMode: string;
  hardcore: boolean;
  versionName?: string | null;
  seed?: string | null;
  lastPlayed?: number | null;
  sizeMb: number;
  iconBase64?: string | null;
  customIcon?: boolean;
  path?: string;
  sourceKind?: 'instance' | 'server' | string;
  sourceId?: string;
  sourceName?: string;
  dimensions?: ServerWorldDimension[];
}

export interface WorldTransferTarget {
  levelFolder: string;
  replaceFolders: string[];
}
export interface WorldTransferPreview {
  target: WorldTransferTarget;
  historyPath: string;
  hasHistory: boolean;
  serverPath: string;
  legacyFolders: string[];
}
export interface WorldTransferResult {
  unchanged: boolean;
  previousPath: string | null;
}

export interface BackupItem {
  file: string;
  sizeMb: number;
  mtime: number;
}

export interface BackupResp {
  item: BackupItem;
  server: ServerEntry;
}

export interface InstanceStoragePart {
  key: string;
  bytes: number;
}

export interface InstanceStorage {
  totalBytes: number;
  parts: InstanceStoragePart[];
}

export interface ServerCpuReport {
  limit: number;
  how: string;
  note?: string | null;
  ok?: boolean;
  peak?: number | null;
}

export type ServerCoreStatus =
  | { state: 'missing' | 'unknown' | 'invalid' }
  | { state: 'detected' | 'mismatch'; core: { name: string; mcVersion: string | null; loaderVersion: string | null } };

export interface ServerEntry {
  id: number;
  name: string;
  core: string;
  mcVersion: string;
  loaderVersion?: string | null;
  port: number;
  ramGb: number;
  maxPlayers: number;
  seed: string;
  cpuLimit: number;
  status: 'stopped' | 'starting' | 'running' | 'stopping';
  cpu: number;
  ramUseGb: number;
  diskGb: number;
  pingMs?: number | null;
  uptimeSec: number;
  linkedInstanceId?: string | null;
  icon?: string | null;
  quickCommands?: string[];
  command: string[];
  sw: Record<string, boolean>;
  backups: {
    mode: string;
    count: number;
    keep: number;
    sizeMb: number;
    last: string;
    items: BackupItem[];
  };
  cpuLimitApplied?: ServerCpuReport | null;
  cpuLimitCheck?: ServerCpuReport | null;
  jvmArgs?: string;
  javaPath?: string | null;
}

export type ServerResources = Pick<ServerEntry, 'id' | 'name' | 'ramGb' | 'cpuLimit'> & { jvmArgs: string; javaPath: string };

export interface JavaRuntime {
  major: number;
  path: string;
  label: string;
  managed: boolean;
}

export interface LauncherSettings {
  uiScale: number;
  minimizeToTray: boolean;
  closeToTray: boolean;
  hideOnGameLaunch: boolean;
  defaultRamMb: number;
  defaultCpuLimit: number;
  customMsClientId: string;
  playitEnabled: boolean;
  zerotierEnabled: boolean;
  companionIpcPort: number;
  showTooltips: boolean;
  autoUpdateMods: boolean;
  repairClientPackMods: boolean;
  curseforgeApiKey: string;
  sidePanelCollapsed?: boolean;
}

export interface ProgressEvent {
  taskId: string;
  label: string;
  current: number;
  total: number;
  pct: number;
  done: boolean;
  error?: string | null;
}

export interface DeviceCodePrompt {
  deviceCode: string;
  userCode: string;
  verificationUri: string;
  expiresIn: number;
  interval: number;
}

export interface McVersionItem {
  id: string;
  kind: 'release' | 'snapshot' | string;
  url: string;
  releaseTime: string;
}

export interface LoaderVersionItem {
  version: string;
  stable: boolean;
}

export interface CatalogCategory {
  id: string;
  name: string;
  group?: string | null;
}

export interface CatalogHit {
  projectId: string;
  slug: string;
  title: string;
  description: string;
  author: string;
  iconUrl?: string | null;
  downloads: number;
  categories: string[];
  projectType: string;
  serverSide: string;
  clientSide: string;
}

export interface ModDependency {
  projectId?: string | null;
  versionId?: string | null;
  dependencyType: string;
}

export interface CatalogVersion {
  id: string;
  name: string;
  versionNumber: string;
  loaders: string[];
  gameVersions: string[];
  fileName: string;
  url: string;
  sha1?: string | null;
  dependencies: ModDependency[];
  datePublished?: string | null;
  versionType?: string | null;
}

// Messages belong to the IPC channel of a single catalog install. File totals
// are response-body bytes (null for unknown length); pack totals count files.
export type CatalogTransfer =
  | { kind: 'staging'; file: string; copied: number; total: number }
  | { kind: 'file'; file: string; stage: 'checking' | 'saving' }
  | { kind: 'file'; file: string; stage: 'downloading'; received: number; total: number | null }
  | { kind: 'dependency'; project: string }
  | { kind: 'importing' }
  | { kind: 'serverSetup' }
  | { kind: 'packFiles'; processed: number; total: number };

export interface CatalogInstallReport {
  installedFiles: string[];
  skippedWarnings: string[];
}

export interface ImportReport {
  instance: Instance;
  downloadedFiles: number;
  skippedWarnings: string[];
}

export interface PackServerVersions {
  core: string | null;
  mcVersion: string | null;
  loaderVersion: string | null;
}
export interface PreparedServerPack extends PackServerVersions {
  token: string;
  name: string;
  files: number;
}

export interface ClientSnapshot {
  instance: Instance;
  copiedMods: number;
  skippedServerMods: number;
}

export interface CompanionSyncResp {
  server: ServerEntry;
  syncedMods: number;
  skippedClientMods: number;
}

export interface BootstrapData {
  appVersion: string;
  dataDir: string;
  accounts: Account[];
  instances: Instance[];
  servers: ServerEntry[];
  settings: LauncherSettings;
  javas: JavaRuntime[];
  lanIp: string;
  cpuCores: number;
  hasEmbeddedCfKey?: boolean;
}

export interface TunnelInfo {
  id: string;
  name: string;
  hint: string;
  installed: boolean;
  running: boolean;
  address?: string | null;
  execPath?: string | null;
  downloadUrl: string;
}

export interface NetworkInfo {
  lanIp: string;
  wanIp?: string | null;
  tunnels?: TunnelInfo[];
}

export interface PortProbeResult {
  port: number;
  tcpListening: boolean;
  udpFree: boolean;
  upnpOk?: boolean | null;
  wanIp?: string | null;
  wanOpen?: boolean | null;
}

export interface ServerNetProbeEvent {
  serverId: number;
  port: number;
  upnpOk: boolean;
  wanIp?: string | null;
  wanOpen?: boolean | null;
}

export interface PendingCfFile {
  projectId: number;
  fileId: number;
  modName: string;
  slug: string;
  fileName: string;
  sha1?: string | null;
  subdir: string;
  pageUrl: string;
  downloadUrl: string;
}

export interface CollectPendingResp {
  collected: number;
  remaining: PendingCfFile[];
}

export interface PendingInstanceUpdate {
  instanceId: string;
  instanceName: string;
  collected: number;
  remainingCount: number;
}

