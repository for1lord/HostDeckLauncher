import { api } from './api';
import { installedDescriptionRef } from './installedProject';
import type { CatalogSource, InstalledMod } from './types';

const cfPaths: Record<string, string> = { mod: 'mc-mods', plugin: 'bukkit-plugins', modpack: 'modpacks',
  shader: 'shaders', resourcepack: 'texture-packs', datapack: 'data-packs' };
const slugOk = (s?: string | null): s is string => !!s && s !== '.' && s !== '..' && /^[a-zA-Z0-9._-]+$/.test(s);

export function projectPageUrl(source: CatalogSource, type: string, id: string, slug?: string | null): string | null {
  if (!Object.hasOwn(cfPaths, type)) return null;
  if (source === 'curseforge') {
    if (slugOk(slug)) return `https://www.curseforge.com/minecraft/${cfPaths[type]}/${slug}`;
    return /^\d+$/.test(id) ? `https://www.curseforge.com/projects/${id}` : null;
  }
  const key = slugOk(slug) ? slug : id;
  return slugOk(key) ? `https://modrinth.com/${type}/${key}` : null;
}

export function installedPageUrl(item: InstalledMod, type: string) {
  const ref = installedDescriptionRef(item);
  if (!ref) return null;
  if ('projectId' in ref) return projectPageUrl(ref.source, type, ref.projectId, item.slug);
  return api.findModrinthProjectByHash(ref.sha1).then(id => id ? projectPageUrl('modrinth', type, id) : null);
}

type Link = string | null;
let lastCopy = 0;
export async function copyProjectLink(event: MouseEvent, getLink: () => Link | Promise<Link>,
  notify: (message: string, kind: 'ok' | 'info' | 'err') => void) {
  event.preventDefault();
  const request = ++lastCopy;
  const missing = Symbol();
  const found = (url: Link) => { if (request !== lastCopy || !url) throw missing; return url; };
  try {
    const result = getLink();
    if (result instanceof Promise && typeof ClipboardItem !== 'undefined' && typeof navigator.clipboard?.write === 'function') {
      // WebKit needs the clipboard write to begin during the contextmenu gesture,
      // even if resolving an installed file by hash takes several seconds.
      const text = result.then(found);
      const type = 'text/plain';
      const item = new ClipboardItem({ [type]: text.then(url => new Blob([url], { type })) });
      await Promise.all([text, navigator.clipboard.write([item])]);
    } else {
      const url = found(result instanceof Promise ? await result : result);
      await navigator.clipboard.writeText(url);
    }
    if (request === lastCopy) notify('Ссылка на проект скопирована', 'ok');
  } catch (e) {
    if (request !== lastCopy) return;
    if (e === missing) notify('Для этого файла не найдена страница проекта.', 'info');
    else notify(`Не удалось скопировать ссылку: ${String(e)}`, 'err');
  }
}
