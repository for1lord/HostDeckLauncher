// Exercise the real app and its IPC adapter without a desktop window, keys, network or disk writes.
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';
import { emit } from '@tauri-apps/api/event';
import { api } from '../../src/lib/api';

const boot = await api.getBootstrap();
boot.instances.push({ ...boot.instances[0], id: 'forge', name: 'Forge QA', loader: 'forge', mcVersion: '1.20.1' });
boot.servers.push({ ...boot.servers[0], id: 2, name: 'Paper QA', core: 'paper', mcVersion: '1.21.1' });
const hit = (title, projectType = 'mod') => ({
  projectId: title, title, slug: title, author: 'QA', description: 'Fixture', downloads: 1,
  categories: [], projectType, serverSide: 'optional', clientSide: 'optional',
});
const defaults = {
  get_bootstrap: boot,
  check_launcher_release: null,
  list_mc_versions: await api.listMcVersions(),
  list_catalog_categories: [],
  list_loader_versions_cmd: [{ version: 'stable', stable: true }],
  inspect_server_core_cmd: { state: 'unknown' },
  list_server_versions_cmd: ['1.21.4', '1.21.1'],
  get_server_properties_cmd: await api.getServerProperties(1),
  list_all_worlds_cmd: await api.listAllWorlds(),
  get_network_info: { lanIp: boot.lanIp, tunnels: [] },
  list_installed_content_cmd: [], get_pending_cf_files: [], collect_all_pending_cf_from_downloads_cmd: [],
  detect_tunnels_cmd: [], get_instance_logs: '', get_server_logs_cmd: '', report_ui_health: null,
  get_instance_storage_cmd: {
    totalBytes: 536870912,
    parts: [
      { key: 'mods', bytes: 7340032 },
      { key: 'saves', bytes: 12582912 },
      { key: 'config', bytes: 1048576 },
      { key: 'logs', bytes: 524288 },
    ],
  },
  clear_instance_logs_cmd: 0,
  save_text_file_cmd: 'C:\\HostDeckData\\test.log',
  open_crash_reports_cmd: null,
  open_server_backups_folder_cmd: null,
  open_world_backups_folder_cmd: null,
  open_data_dir: null,
};
const handlers = {
  search_catalog: ({ offset, limit, query, projectType }) => ({
    hits: Array.from({ length: Math.min(limit, 26 - offset) }, (_, i) => hit(`${query || 'Project'} ${offset + i + 1}`, projectType)),
    totalHits: 26,
  }),
  get_catalog_description: ({ projectId, source }) => source === 'modrinth' ? `## About ${projectId}` : `<h2>About ${projectId}</h2>`,
  get_catalog_versions: ({ projectId }) => [{ id: `v-${projectId}`, versionNumber: '1.0', name: projectId, gameVersions: ['1.21.4'], loaders: ['fabric'] }],
  update_settings: ({ settings }) => (boot.settings = settings),
};
const calls = [], pending = {}, unexpected = [];
const hold = (cmd) => {
  pending[cmd] = [];
  handlers[cmd] = (args) => new Promise((resolve, reject) => {
    let index = 0;
    pending[cmd].push({ resolve, reject, progress: (message) =>
      window.__TAURI_INTERNALS__.runCallback(args.onProgress.id, { index: index++, message }) });
  });
};
window.fixture = { boot, hit, defaults, handlers, calls, hold, pending, unexpected, emit };
window.configureFixture?.(window.fixture);
mockWindows('main');
mockIPC((cmd, args) => {
  calls.push({ cmd, args: JSON.parse(JSON.stringify(args || {})) });
  if (cmd in handlers) return handlers[cmd](args);
  if (cmd in defaults) return defaults[cmd];
  unexpected.push(cmd);
  throw new Error(`Unexpected IPC: ${cmd}`);
}, { shouldMockEvents: true });
await import('../../src/main');
