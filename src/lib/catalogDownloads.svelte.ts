import type { CatalogSource, CatalogTransfer } from './types';

interface DownloadSelection {
  title: string;
  projectId: string;
  source: CatalogSource;
  targetKey: string;
  destination: string;
  version: string | null;
}

type DownloadState =
  | { kind: 'active'; transfer: CatalogTransfer | null }
  | { kind: 'installed' | 'warning' | 'error'; detail: string };

export interface CatalogDownload extends DownloadSelection {
  id: number;
  state: DownloadState;
}

// Owned by App, not by the catalog route. A transfer, its destination and its
// install lock survive navigation; only the ten latest entries live in memory.
export class CatalogDownloads {
  entries = $state.raw<CatalogDownload[]>([]);
  active = $derived(this.entries.find((entry) => entry.state.kind === 'active'));
  private nextId = 1;

  begin(selection: DownloadSelection) {
    if (this.active) return;
    const entry: CatalogDownload = { ...selection, id: this.nextId++, state: { kind: 'active', transfer: null } };
    this.entries = [entry, ...this.entries.slice(0, 9)];
    return entry.id;
  }

  private update(id: number, state: DownloadState) {
    // An IPC message may arrive after the install promise settled or a retry began.
    if (this.active?.id !== id) return;
    this.entries = this.entries.map((entry) => entry.id === id ? { ...entry, state } : entry);
  }

  progressHandler(id: number) {
    return (transfer: CatalogTransfer) => this.update(id, { kind: 'active', transfer });
  }

  complete(id: number, detail: string, warnings: string[]) {
    this.update(id, warnings.length
      ? { kind: 'warning', detail: `${detail} Предупреждений: ${warnings.length}. ${warnings[0]}` }
      : { kind: 'installed', detail });
  }

  fail(id: number, detail: string) {
    this.update(id, { kind: 'error', detail });
  }

  clearFinished() {
    this.entries = this.entries.filter((entry) => entry.state.kind === 'active');
  }
}
