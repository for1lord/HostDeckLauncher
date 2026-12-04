import type { ServerEntry } from './types';

export const serverStatusLabel: Record<ServerEntry['status'], string> = {
  stopped: 'Остановлен',
  starting: 'Запуск',
  running: 'Онлайн',
  stopping: 'Остановка',
};
