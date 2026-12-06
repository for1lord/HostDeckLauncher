import { api } from './api';
import { installedProjectSource } from './installedProject';
import { isModLoader } from './catalogBrowse';

export interface AutoUpdateModsOptions {
  targetKind: 'instance' | 'server';
  targetId: string;
  mcVersion: string;
  loader?: string | null;
  onToast?: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
}

export async function autoUpdateModsBeforeLaunch(opts: AutoUpdateModsOptions): Promise<number> {
  const { targetKind, targetId, mcVersion, loader = null, onToast } = opts;
  if (!targetId || !mcVersion || !loader || !isModLoader(loader)) return 0;

  let installed;
  try {
    installed = await api.listInstalledContent(targetKind, targetId, 'mod');
  } catch {
    return 0;
  }

  const tracked = installed.filter((m) => m.projectId && m.sha1 && m.enabled && !m.versionPinned);
  if (tracked.length === 0) return 0;

  onToast?.(`Проверка обновлений модов (${tracked.length})...`, 'info');

  let updatedCount = 0;
  const BATCH_SIZE = 8;

  for (let i = 0; i < tracked.length; i += BATCH_SIZE) {
    const batch = tracked.slice(i, i + BATCH_SIZE);
    const updates = await Promise.all(batch.map(async mod => {
      try {
        const versions = await api.getCatalogVersions(mod.projectId!, loader, mcVersion, installedProjectSource(mod), 'mod');
        const next = versions.find(v => v.loaders.some(l => l.toLowerCase() === loader) && v.gameVersions.includes(mcVersion));
        return next && next.id !== mod.versionId && next.sha1 !== mod.sha1 ? { mod, id: next.id } : null;
      } catch { return null; }
    }));
    // Publish one replacement at a time for this target. An additive catalog
    // install could leave the old JAR active or upgrade a pinned dependency.
    for (const update of updates) {
      if (!update) continue;
      try {
        await api.changeModVersion({ targetKind, targetId, loader, mcVersion, file: update.mod.file, sha1: update.mod.sha1! },
          { kind: 'catalog', versionId: update.id, automatic: true });
        updatedCount++;
      } catch { /* Never block launch on a failed update or a newly pinned file. */ }
    }
  }

  if (updatedCount > 0) {
    onToast?.(`Автообновление: обновлено модов (${updatedCount})`, 'ok');
  }
  return updatedCount;
}
