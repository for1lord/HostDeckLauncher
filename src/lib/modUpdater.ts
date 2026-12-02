import { api } from './api';
import type { CatalogSource } from './types';

export interface AutoUpdateModsOptions {
  targetKind: 'instance' | 'server';
  targetId: string;
  mcVersion: string;
  loader?: string | null;
  onToast?: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
}

function guessSource(projectId: string): CatalogSource {
  return /^\d+$/.test(projectId.trim()) ? 'curseforge' : 'modrinth';
}

export async function autoUpdateModsBeforeLaunch(opts: AutoUpdateModsOptions): Promise<number> {
  const { targetKind, targetId, mcVersion, loader = null, onToast } = opts;
  if (!targetId || !mcVersion) return 0;

  let installed;
  try {
    installed = await api.listInstalledContent(targetKind, targetId, 'mod');
  } catch {
    return 0;
  }

  const tracked = installed.filter((m) => m.projectId && m.versionId && m.enabled);
  if (tracked.length === 0) return 0;

  onToast?.(`Проверка обновлений модов (${tracked.length})...`, 'info');

  let updatedCount = 0;
  const BATCH_SIZE = 8;

  for (let i = 0; i < tracked.length; i += BATCH_SIZE) {
    const batch = tracked.slice(i, i + BATCH_SIZE);
    await Promise.all(
      batch.map(async (mod) => {
        const projectId = mod.projectId!;
        const currentVersionId = mod.versionId!;
        const source = guessSource(projectId);
        try {
          const versions = await api.getCatalogVersions(
            projectId,
            loader && loader !== 'vanilla' ? loader : null,
            mcVersion,
            source,
            'mod'
          );
          if (versions.length > 0 && versions[0].id && versions[0].id !== currentVersionId) {
            await api.installCatalogItem({
              source,
              targetKind,
              targetId,
              projectId,
              projectType: 'mod',
              versionId: versions[0].id,
              loader: loader && loader !== 'vanilla' ? loader : null,
              mcVersion,
            });
            updatedCount += 1;
          }
        } catch {
          // Never block game/server launch if a single mod update check fails
        }
      })
    );
  }

  if (updatedCount > 0) {
    onToast?.(`Автообновление: обновлено модов (${updatedCount})`, 'ok');
  }
  return updatedCount;
}
