import type { CatalogDescriptionRef, CatalogSource, InstalledMod } from './types';

/** Older .hostdeck-mods.json files predate the provider field. CurseForge uses
 * decimal project AND file IDs; Modrinth uses base62 for both. */
export function installedProjectSource(item: InstalledMod): CatalogSource {
  if (item.source) return item.source;
  if (item.clientSide || item.serverSide) return 'modrinth'; // legacy Modrinth project metadata
  const decimal = (id: string) => /^\d+$/.test(id.trim());
  return decimal(item.projectId ?? '') && (!item.versionId || decimal(item.versionId)) ? 'curseforge' : 'modrinth';
}

export function installedDescriptionRef(item: InstalledMod): CatalogDescriptionRef | null {
  if (item.projectId) return { source: installedProjectSource(item), projectId: item.projectId };
  // Local files and .mrpack entries need not have tracking metadata. Never
  // substitute a filename/title search: a similar project may be unrelated.
  return item.sha1 ? { source: 'modrinth', sha1: item.sha1 } : null;
}
