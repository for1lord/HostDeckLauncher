import type { CatalogSource } from './types';

export type PackLink = { source: CatalogSource; project: string; version: string | null; byId: boolean };
const slug = /^[a-z0-9._-]+$/i;
const id = /^[a-z0-9]+$/i;
const number = /^[1-9]\d*$/;

/** Extract identifiers, never a URL to fetch. The provider must then confirm
 * that the project is a Minecraft modpack. Ignore tracking queries/fragments. */
export function parsePackLink(text: string): PackLink | null {
  try {
    const url = new URL(text);
    if (url.protocol !== 'https:' || url.port || url.username || url.password) return null;
    const parts = url.pathname.slice(1).replace(/\/$/, '').split('/').map(decodeURIComponent);
    if (parts.some(s => !s || s === '.' || s === '..' || /[\\/\u0000-\u001f]/.test(s))) return null;
    const [type, project, subpage, version, file] = parts;
    switch (url.hostname) {
      case 'modrinth.com':
      case 'www.modrinth.com': {
        if (!project || !slug.test(project) || (type !== 'modpack' && type !== 'project')) return null;
        const ref = { source: 'modrinth', project, byId: false } as const;
        if (parts.length === 2 || (parts.length === 3 && subpage === 'versions')) return { ...ref, version: null };
        if (parts.length === 4 && subpage === 'version') return { ...ref, version };
        break;
      }
      case 'cdn.modrinth.com':
        if (parts.length === 5 && type === 'data' && id.test(project) && subpage === 'versions' && id.test(version) && /\.mrpack$/i.test(file)) {
          return { source: 'modrinth', project, version, byId: true };
        }
        break;
      case 'curseforge.com':
      case 'www.curseforge.com': {
        if (parts.length === 2 && type === 'projects' && number.test(project)) {
          return { source: 'curseforge', project, version: null, byId: true };
        }
        const [game, category, pack, page, fileId] = parts;
        if (game !== 'minecraft' || category !== 'modpacks' || !pack || !slug.test(pack)) return null;
        const ref = { source: 'curseforge', project: pack, byId: false } as const;
        if (parts.length === 3 || (page === 'files' && (parts.length === 4 || (parts.length === 5 && fileId === 'all')))) {
          return { ...ref, version: null };
        }
        if (parts.length === 5 && (page === 'files' || page === 'download') && number.test(fileId)) return { ...ref, version: fileId };
      }
    }
  } catch { /* malformed URL / percent encoding */ }
  return null;
}

export function droppedLinks(data: DataTransfer): PackLink[] {
  // Firefox's x-moz-url alternates URL/title lines. Never parse dropped HTML.
  const mozUrls = data.getData('text/x-moz-url').split(/\r?\n/).filter((_, i) => i % 2 === 0);
  const text = data.getData('text/uri-list') || mozUrls.join('\n') || data.getData('text/plain');
  const lines = text.split(/\r?\n/).map(s => s.trim()).filter(s => s && !s.startsWith('#'));
  return [...new Set(lines)].map(parsePackLink).filter((v): v is PackLink => !!v);
}
