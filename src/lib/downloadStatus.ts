import type { CatalogDownload } from './catalogDownloads.svelte';

const number = new Intl.NumberFormat('ru-RU', { maximumFractionDigits: 1 });

export function bytes(n: number) {
  const units = ['Б', 'КиБ', 'МиБ', 'ГиБ'];
  let i = 0;
  while (n >= 1024 && i < units.length - 1) { n /= 1024; i++; }
  return `${number.format(n)} ${units[i]}`;
}

export interface DownloadStatus { label: string; detail?: string; amount?: string; percent?: number }

/** Human-readable state of one catalog download, shared by the catalog list and the top-bar task popover. */
export function describeDownload({ state }: CatalogDownload): DownloadStatus {
  if (state.kind === 'queued') return { label: 'В очереди' };
  if (state.kind !== 'active') {
    const labels = { installed: 'Установлено', warning: 'С предупреждениями', error: 'Ошибка' };
    return { label: labels[state.kind], detail: state.detail };
  }
  const t = state.transfer;
  if (!t) return { label: 'Подготовка' };
  switch (t.kind) {
    case 'staging': return { label: 'Чтение файла', detail: t.file, amount: `${bytes(t.copied)} из ${bytes(t.total)}`,
      percent: t.total ? Math.floor(t.copied / t.total * 100) : undefined };
    case 'dependency': return { label: 'Подбор зависимости', detail: t.project };
    case 'serverSetup': return { label: 'Укажите версию и загрузчик сервера' };
    case 'importing': return { label: 'Установка сборки' };
    case 'packFiles': return { label: 'Установка сборки', detail: `Обработано файлов: ${t.processed} из ${t.total}`,
      percent: t.total > 0 ? Math.floor(t.processed / t.total * 100) : undefined };
    case 'file':
      if (t.stage === 'downloading') {
        const file = { label: 'Скачивание', detail: t.file };
        if (!t.total) return { ...file, amount: `Получено: ${bytes(t.received)}` };
        return { ...file, amount: `${bytes(t.received)} из ${bytes(t.total)}`,
          percent: Math.min(100, Math.floor(t.received / t.total * 100)) };
      }
      return { label: t.stage === 'checking' ? 'Проверка файла' : 'Сохранение файла', detail: t.file };
  }
}
