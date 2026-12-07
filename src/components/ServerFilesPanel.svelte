<script lang="ts">
  import type { Snippet } from 'svelte';
  import ModVersionPicker from './ModVersionPicker.svelte';
  import { api } from '../lib/api';
  import { isModLoader, isPluginCore } from '../lib/catalogBrowse';
  import { ICONS } from '../lib/icons';
  import { coreNames } from '../lib/serverStatus';
  import type { InstalledMod } from '../lib/types';

  type Kind = 'mod' | 'plugin';
  interface Props {
    serverId: string;
    core: string;
    mcVersion: string;
    stopped: boolean;
    catalogBlocked: boolean;
    contentRevision: number;
    onRefreshFiles: (serverId: string) => void;
    onOpenCatalogForServer: (kind: Kind) => void;
    onOpenDescription: (item: InstalledMod, kind: Kind, opener: HTMLButtonElement) => void;
    onCopyLink: (event: MouseEvent, item: InstalledMod, kind: Kind) => void;
    onToast: (msg: string, kind: 'err' | 'info') => void;
    children: Snippet;
  }
  let { serverId, core, mcVersion, stopped, catalogBlocked, contentRevision, onRefreshFiles, onOpenCatalogForServer, onOpenDescription, onCopyLink, onToast, children }: Props = $props();

  // Core selects the initial folder, not which files the user is allowed to see.
  let pluginCore = $derived(isPluginCore(core) || core === 'paperclip');
  let choice = $state<Kind | null>(null);
  let kind = $derived(choice ?? (pluginCore ? 'plugin' : 'mod'));
  let folder = $derived(kind === 'mod' ? 'mods' : 'plugins');
  let compatible = $derived(kind === 'mod' ? isModLoader(core) : pluginCore);
  let files = $state.raw<InstalledMod[] | null>(null);
  let search = $state('');
  let query = $derived(search.trim().toLocaleLowerCase());
  let filteredFiles = $derived(files?.filter(m => !query ||
    [m.title, m.file].some(value => value?.toLocaleLowerCase().includes(query))) ?? []);
  let error = $state<string | null>(null);
  let writing = $state(false);

  // Listing hashes files and extracts JAR icons. Scan just the visible folder;
  // a slow scan from a previous selection must not replace the current list.
  $effect(() => {
    const id = serverId, type = kind;
    void contentRevision;
    let current = true;
    files = null;
    error = null;
    api.listInstalledContent('server', id, type).then(
      list => { if (current) files = list; },
      err => { if (current) error = String(err); },
    );
    return () => { current = false; };
  });

  async function changeFile(action: 'toggle' | 'delete', file: string) {
    if (writing) return;
    const id = serverId, type = kind;
    writing = true;
    try {
      if (action === 'delete') {
        await api.deleteContent('server', id, type, file);
        onToast(`S${id}: удалён файл ${file}`, 'info');
      } else {
        await api.toggleContent('server', id, type, file);
      }
      onRefreshFiles(id);
    } catch (e) { onToast(String(e), 'err'); }
    finally { writing = false; }
  }
</script>

<section class="card" aria-label="Файлы сервера">
  <header class="card-header">
    <h3>Файлы сервера</h3>
    <div class="tools">
      <button type="button" class="btn-secondary mini" disabled={files === null && error === null} onclick={() => onRefreshFiles(serverId)}>
        {@html ICONS.sync} Обновить
      </button>
      <button type="button" class="btn-primary" disabled={catalogBlocked || !compatible} onclick={() => onOpenCatalogForServer(kind)}>
        {@html ICONS.plus} Из каталога
      </button>
    </div>
  </header>
  <div class="seg" role="group" aria-label="Папка файлов сервера">
    <button type="button" class:active={kind === 'mod'} aria-pressed={kind === 'mod'} onclick={() => choice = 'mod'}>Моды</button>
    <button type="button" class:active={kind === 'plugin'} aria-pressed={kind === 'plugin'} onclick={() => choice = 'plugin'}>Плагины</button>
  </div>
  <div class="file-search">
    <input class="inp" type="search" aria-label="Поиск файлов сервера"
      placeholder={kind === 'mod' ? 'Поиск модов по названию или файлу' : 'Поиск плагинов по названию или файлу'}
      bind:value={search} />
    {#if search}
      <button type="button" class="btn-secondary mini" onclick={() => search = ''}>Очистить поиск</button>
    {/if}
  </div>
  <p class="location">
    <code>servers/{serverId}/{folder}/</code>
    {#if files !== null}· Файлов на диске: {files.length}{#if query}{' · Найдено: '}{filteredFiles.length}{/if}{/if}
  </p>
  {@render children()}
  {#if !compatible}
    <p class="hint note">{coreNames[core] ?? core} не загружает {kind === 'mod' ? 'моды из mods/' : 'плагины из plugins/'}. Наличие файла в этой папке не означает, что он работает на сервере.</p>
  {/if}
  {#if error !== null}
    <p class="hint" role="alert">Не удалось прочитать {folder}/: {error}</p>
  {:else if files === null}
    <p class="hint" role="status">Чтение файлов…</p>
  {:else if !files.length}
    <p class="hint">В {folder}/ файлы не найдены.{kind === 'plugin' ? ' Файлы модов сборки смотрите в разделе «Моды».' : ''}</p>
  {:else if filteredFiles.length === 0}
    <p class="hint" role="status">По вашему запросу файлы не найдены.</p>
  {:else}
    <ul class="files" aria-label={kind === 'mod' ? 'Файлы модов' : 'Файлы плагинов'}>
      {#each filteredFiles as m (m.file)}
        <li class="inst-item" class:off={!m.enabled}>
          <button type="button" class="mod-row-ico" aria-label={`Открыть описание: ${m.title || m.file}`}
            onclick={(e) => onOpenDescription(m, kind, e.currentTarget)}>
            {#if m.iconData}<img src={m.iconData} alt="" />{:else}{(m.title || m.file).slice(0, 2).toUpperCase()}{/if}
          </button>
          <div class="file-detail">
            <div class="nm"><button type="button" class="project-name" data-tip="ПКМ — скопировать ссылку на проект" oncontextmenu={e => onCopyLink(e, m, kind)} onclick={e => onOpenDescription(m, kind, e.currentTarget)}>{m.title || m.file}</button></div>
            <div class="sz tnum">{m.file} • {(m.sizeBytes / 1024).toFixed(0)} KB{m.versionNumber ? ` · ${m.versionNumber}` : ''}{m.versionPinned ? ' · Версия закреплена' : ''}{m.enabled ? '' : ' • отключён'}</div>
          </div>
          <div class="inst-actions">
            {#if kind === 'mod' && /\.jar(?:\.disabled)?$/i.test(m.file)}
              <ModVersionPicker item={m} targetKind="server" targetId={serverId} loader={core.toLowerCase()} {mcVersion} destination={`Сервер S${serverId}`}
                blocked={!stopped ? 'Сначала остановите сервер' : catalogBlocked || writing ? 'Проверьте ядро или дождитесь завершения операции' : ''}
                onChanged={onRefreshFiles} {onToast} />
            {/if}
            <button type="button" disabled={writing} onclick={() => changeFile('toggle', m.file)}>{m.enabled ? 'Выкл' : 'Вкл'}</button>
            <button type="button" disabled={writing} onclick={() => changeFile('delete', m.file)}>Удалить</button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .tools { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; }
  .tools .btn-primary { height: 30px; padding: 0 10px; font-size: 11.5px; }
  .file-search { display: flex; align-items: center; gap: 6px; margin-top: 8px; }
  .file-search input { flex: 1; min-width: 0; }
  .file-search button { flex: none; }
  .location, .note { margin: 8px 0; overflow-wrap: anywhere; }
  .location { font-size: 12px; color: var(--text-secondary); }
  .files { max-height: 420px; overflow-y: auto; list-style: none; }
  .file-detail { flex: 1; min-width: 0; }
  .inst-actions button:disabled { opacity: .45; cursor: not-allowed; }
</style>
