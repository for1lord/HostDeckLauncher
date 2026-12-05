import type { ServerEntry } from './types';

export const serverStatusLabel: Record<ServerEntry['status'], string> = {
  stopped: 'Остановлен',
  starting: 'Запуск',
  running: 'Онлайн',
  stopping: 'Остановка',
};

export const coreNames: Record<string, string> = {
  paper: 'Paper', purpur: 'Purpur', spigot: 'Spigot', folia: 'Folia', paperclip: 'Paper / Purpur',
  vanilla: 'Vanilla', fabric: 'Fabric', quilt: 'Quilt', neoforge: 'NeoForge', forge: 'Forge',
};
