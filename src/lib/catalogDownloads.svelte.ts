import type { CatalogSource, CatalogTransfer, ImportReport } from './types';

interface DownloadSelection {
  title: string;
  projectId: string;
  packSlug?: string; // Dropped page URLs may name the same catalog pack by slug, not ID.
  source: CatalogSource | 'local';
  targetKey: string;
  destination: string;
  version: string | null;
}

type DownloadState =
  | { kind: 'queued' }
  | { kind: 'active'; transfer: CatalogTransfer | null }
  | { kind: 'installed' | 'warning' | 'error'; detail: string };
export interface CatalogDownload extends DownloadSelection { id: number; state: DownloadState }
type Result = { detail: string; warnings?: string[] };
type Work = (report: (transfer: CatalogTransfer) => void) => Promise<Result | null>;
export const unfinished = (e: CatalogDownload) => e.state.kind === 'active' || e.state.kind === 'queued';
export const packResult = (rep: ImportReport): Result => ({
  detail: `Профиль «${rep.instance.name}» создан. Скачано файлов: ${rep.downloadedFiles}.`, warnings: rep.skippedWarnings,
});

// Session-owned FIFO. Only waiting jobs retain their callbacks (or dropped Files).
// Never trim live work to enforce the ten-entry display/history budget.
export class CatalogDownloads {
  entries = $state.raw<CatalogDownload[]>([]);
  active = $derived(this.entries.find(e => e.state.kind === 'active'));
  private jobs = new Map<number, Work>();
  private nextId = 1;
  constructor(private notify: (message: string, kind: 'ok' | 'info' | 'err') => void) {}

  pending(source: DownloadSelection['source'], projectId: string, targetKey: string, packSlug?: string) {
    return this.entries.find(e => unfinished(e) && e.source === source && e.targetKey === targetKey &&
      (e.projectId === projectId || e.packSlug === projectId || (packSlug && e.projectId === packSlug)));
  }

  private publish(entries: CatalogDownload[]) {
    const live = entries.filter(unfinished);
    this.entries = [...live, ...entries.filter(e => !unfinished(e)).slice(0, Math.max(0, 10 - live.length))];
  }

  enqueue(selection: DownloadSelection, work: Work) {
    if (this.pending(selection.source, selection.projectId, selection.targetKey, selection.packSlug)) return false;
    const id = this.nextId++;
    this.jobs.set(id, work);
    this.publish([...this.entries, { ...selection, id, state: { kind: 'queued' } }]);
    void this.next();
    return true;
  }

  private async next() {
    if (this.active) return;
    const job = this.entries.find(e => e.state.kind === 'queued');
    if (!job) return;
    const work = this.jobs.get(job.id)!;
    this.jobs.delete(job.id);
    const update = (state: DownloadState) => this.publish([{ ...job, state }, ...this.entries.filter(e => e.id !== job.id)]);
    update({ kind: 'active', transfer: null }); // acquire the slot before the first await
    try {
      const result = await work(transfer => {
        if (this.active?.id === job.id) update({ kind: 'active', transfer });
      });
      if (!result) { // User cancelled server setup; not a successful installation or a failure.
        this.entries = this.entries.filter(e => e.id !== job.id);
        return;
      }
      const { detail, warnings } = result;
      const message = warnings?.length ? `${detail} Предупреждений: ${warnings.length}. ${warnings[0]}` : detail;
      update({ kind: warnings?.length ? 'warning' : 'installed', detail: message });
      this.notify(`«${job.title}»: ${message}`, warnings?.length ? 'info' : 'ok');
    } catch (err) {
      update({ kind: 'error', detail: String(err) });
      this.notify(`Не удалось установить «${job.title}»: ${err}`, 'err');
    } finally {
      void this.next();
    }
  }

  cancelWaiting(id: number) {
    if (this.jobs.delete(id)) this.entries = this.entries.filter(e => e.id !== id);
  }
  clearFinished() { this.entries = this.entries.filter(unfinished); }
}
