<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import type {
    CatalogHit,
    CatalogSource,
    CatalogVersion,
    InstalledMod,
    Instance,
    LauncherSettings,
    McVersionItem,
    ServerEntry,
  } from '../lib/types';

  interface Props {
    instances: Instance[];
    servers: ServerEntry[];
    activeInstance: Instance | null;
    activeServer?: ServerEntry | null;
    settings: LauncherSettings;
    hasEmbeddedCfKey?: boolean;
    onSaveSettings: (s: LauncherSettings) => Promise<void>;
    initialProjectType?: string;
    initialTargetKind?: 'instance' | 'server';
    onCreatedInstance: (inst: Instance) => void;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let {
    instances,
    servers,
    activeInstance,
    activeServer = null,
    settings,
    hasEmbeddedCfKey = false,
    onSaveSettings,
    initialProjectType = 'mod',
    initialTargetKind = 'instance',
    onCreatedInstance,
    onToast,
  }: Props = $props();

  const PROJECT_TABS: [string, string][] = [
    ['mod', 'Моды'],
    ['plugin', 'Плагины'],
    ['modpack', 'Сборки'],
    ['shader', 'Шейдеры'],
    ['resourcepack', 'Ресурспаки'],
    ['datapack', 'Датапаки'],
  ];

  let source = $state<CatalogSource>('modrinth');
  let query = $state('');
  let projectType = $state('mod');
  let loaderFilter = $state('fabric');
  let mcFilter = $state('1.21.4');
  let sort = $state('downloads');
  let serverOnly = $state(false);
  let targetKind = $state<'instance' | 'server'>('instance');
  let targetId = $state('');
  const PAGE_SIZE = 24;
  let hits = $state<CatalogHit[]>([]);
  let totalHits = $state(0);
  let page = $state(1);
  let totalPages = $derived(
    Math.max(1, Math.ceil((source === 'curseforge' ? Math.min(totalHits, 10000) : totalHits) / PAGE_SIZE))
  );
  let gridEl = $state<HTMLDivElement | null>(null);
  let searching = $state(false);
  let mcVersions = $state<McVersionItem[]>([]);
  let installedItems = $state<InstalledMod[]>([]);

  let mcVersionOptions = $derived.by(() => {
    const releases = mcVersions.filter((v) => v.kind === 'release').map((v) => v.id);
    if (mcFilter && !releases.includes(mcFilter)) {
      return [mcFilter, ...releases];
    }
    return releases;
  });

  onMount(async () => {
    try {
      mcVersions = await api.listMcVersions(false);
    } catch {
      mcVersions = [];
    }
  });

  async function refreshInstalled() {
    if (!targetId || projectType === 'modpack') {
      installedItems = [];
      return;
    }
    try {
      installedItems = await api.listInstalledContent(targetKind, targetId, projectType);
    } catch {
      installedItems = [];
    }
  }

  $effect(() => {
    void targetKind;
    void targetId;
    void projectType;
    untrack(() => refreshInstalled());
  });

  function isHitInstalled(hit: CatalogHit): boolean {
    if (projectType === 'modpack' || installedItems.length === 0) return false;
    const pid = hit.projectId?.toLowerCase();
    const slug = hit.slug?.toLowerCase();
    const title = hit.title?.toLowerCase();
    return installedItems.some((item) => {
      if (pid && item.projectId && item.projectId.toLowerCase() === pid) return true;
      if (slug && item.slug && item.slug.toLowerCase() === slug) return true;
      if (title && item.title && item.title.toLowerCase() === title) return true;
      return false;
    });
  }

  // Inline CurseForge API key prompt when switching to CurseForge without a saved key
  let cfKeyDraft = $state('');
  let showInlineCfKey = $state(false);
  let savingCfKey = $state(false);
  let hasCfKey = $derived(hasEmbeddedCfKey || Boolean((settings.curseforgeApiKey || '').trim()));

  // Version modal
  let pickedProject = $state<CatalogHit | null>(null);
  let versions = $state<CatalogVersion[]>([]);
  let loadingVersions = $state(false);
  let installingVer = $state<string | null>(null);

  $effect(() => {
    if (initialProjectType) projectType = initialProjectType;
  });

  $effect(() => {
    if (initialTargetKind === 'server' && servers.length > 0) {
      targetKind = 'server';
      const sid = activeServer ? String(activeServer.id) : String(servers[0].id);
      targetId = sid;
      untrack(() => applyTargetDefaults('server', sid));
    } else if (initialTargetKind === 'instance') {
      targetKind = 'instance';
    }
  });

  $effect(() => {
    const tk = targetKind;
    const act = activeInstance;
    const insts = instances;
    const srvs = servers;
    untrack(() => {
      if (tk === 'instance') {
        if (act) {
          if (!targetId || !insts.some((i) => i.id === targetId)) {
            targetId = act.id;
          }
          if (act.loader !== 'vanilla') loaderFilter = act.loader;
          mcFilter = act.mcVersion;
        } else if (insts.length > 0 && !targetId) {
          targetId = insts[0].id;
        }
      } else if (srvs.length > 0 && (!targetId || !srvs.some((s) => String(s.id) === targetId))) {
        targetId = String(srvs[0].id);
      }
    });
  });

  function applyTargetDefaults(kind: 'instance' | 'server', id: string) {
    if (kind === 'instance') {
      const inst = instances.find((i) => i.id === id);
      if (inst) {
        mcFilter = inst.mcVersion;
        if (projectType === 'plugin') projectType = 'mod';
        if (inst.loader !== 'vanilla') loaderFilter = inst.loader;
      }
    } else {
      const srv = servers.find((s) => String(s.id) === id);
      if (srv) {
        mcFilter = srv.mcVersion;
        const c = srv.core.toLowerCase();
        if (c === 'paper' || c === 'purpur') {
          projectType = 'plugin';
          loaderFilter = c;
        } else {
          projectType = 'mod';
          if (c !== 'vanilla') loaderFilter = c;
        }
      }
    }
  }

  async function search(resetPage = true) {
    if (resetPage) page = 1;
    if (source === 'curseforge' && !hasCfKey) {
      hits = [];
      totalHits = 0;
      return;
    }
    searching = true;
    try {
      const resp = await api.searchCatalog({
        source,
        query,
        projectType,
        loader:
          projectType === 'mod' || projectType === 'plugin' || projectType === 'modpack'
            ? loaderFilter || null
            : null,
        mcVersion: mcFilter.trim() || null,
        sort,
        serverOnly: source === 'modrinth' && projectType === 'mod' ? serverOnly : false,
        limit: PAGE_SIZE,
        offset: (page - 1) * PAGE_SIZE,
      });
      hits = resp.hits;
      totalHits = resp.totalHits;
    } catch (e) {
      onToast(`Ошибка каталога: ${e}`, 'err');
    } finally {
      searching = false;
    }
  }

  function goToPage(nextPage: number) {
    const clamped = Math.max(1, Math.min(totalPages, nextPage));
    if (clamped === page) return;
    page = clamped;
    gridEl?.scrollTo({ top: 0 });
    void search(false);
  }

  function setSource(next: CatalogSource) {
    if (next === source) return;
    source = next;
    hits = [];
    totalHits = 0;
    if (next === 'modrinth' || hasCfKey) {
      search();
    }
  }

  async function saveInlineCfKey() {
    const trimmed = cfKeyDraft.trim();
    if (!trimmed) {
      onToast('Вставьте API-ключ CurseForge ($2a$10$...)', 'err');
      return;
    }
    savingCfKey = true;
    try {
      await onSaveSettings({ ...settings, curseforgeApiKey: trimmed });
      cfKeyDraft = '';
      onToast('API-ключ CurseForge сохранён', 'ok');
      await search();
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      savingCfKey = false;
    }
  }

  // Initial load on first mount
  let loadedOnce = false;
  $effect(() => {
    if (!loadedOnce) {
      loadedOnce = true;
      search();
    }
  });

  async function openVersions(hit: CatalogHit) {
    pickedProject = hit;
    loadingVersions = true;
    versions = [];
    try {
      const pt = hit.projectType || projectType;
      versions = await api.getCatalogVersions(
        hit.projectId,
        pt === 'mod' || pt === 'plugin' || pt === 'modpack' ? loaderFilter || null : null,
        mcFilter.trim() || null,
        source,
        pt
      );
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      loadingVersions = false;
    }
  }

  function setProjectType(pt: string) {
    if (pt === projectType) return;
    projectType = pt;
    if (pt === 'plugin' && !['paper', 'purpur', 'folia', 'spigot', ''].includes(loaderFilter)) {
      loaderFilter = 'paper';
    } else if (
      (pt === 'mod' || pt === 'modpack') &&
      !['fabric', 'neoforge', 'forge', 'quilt', ''].includes(loaderFilter)
    ) {
      loaderFilter = 'fabric';
    }
    search();
  }

  // A modpack is not installed into an existing profile: it is downloaded (.mrpack / CurseForge .zip)
  // and becomes a new profile with its own Minecraft version, loader, mods and configs.
  async function installModpack(hit: CatalogHit, versionId?: string) {
    installingVer = versionId || hit.projectId;
    try {
      const rep = await api.installModpack({
        source,
        projectId: hit.projectId,
        versionId: versionId ?? null,
        loader: loaderFilter || null,
        mcVersion: mcFilter.trim() || null,
        iconUrl: hit.iconUrl ?? null,
      });
      pickedProject = null;
      onCreatedInstance(rep.instance);
      const warn =
        rep.skippedWarnings.length > 0 ? ` Предупреждений: ${rep.skippedWarnings.length}.` : '';
      onToast(
        `Сборка «${rep.instance.name}» скачана (${rep.downloadedFiles} файлов) и добавлена в профили.${warn}`,
        rep.skippedWarnings.length > 0 ? 'info' : 'ok'
      );
    } catch (e) {
      onToast(`Ошибка загрузки сборки: ${e}`, 'err');
    } finally {
      installingVer = null;
    }
  }

  async function quickInstall(hit: CatalogHit, versionId?: string) {
    const pt = hit.projectType || projectType;
    if (pt === 'modpack') {
      await installModpack(hit, versionId);
      return;
    }
    if (!targetId) {
      onToast('Сначала выберите инстанс или сервер для установки', 'err');
      return;
    }
    installingVer = versionId || hit.projectId;
    try {
      const installedFiles = await api.installCatalogItem({
        source,
        targetKind,
        targetId,
        projectId: hit.projectId,
        projectType: pt,
        versionId: versionId ?? null,
        loader: pt === 'mod' || pt === 'plugin' ? loaderFilter : null,
        mcVersion: mcFilter.trim() || null,
      });
      onToast(
        `Установлено (${installedFiles.length} файл(ов)): ${installedFiles.join(', ')}`,
        'ok'
      );
      pickedProject = null;
      await refreshInstalled();
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      installingVer = null;
    }
  }

  function formatCount(n: number): string {
    if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
    if (n >= 1_000) return `${(n / 1_000).toFixed(0)}K`;
    return String(n);
  }
</script>

<div class="view-host">
  <div class="card" style="padding:12px">
    <div style="display:flex;gap:10px;flex-wrap:wrap;align-items:center;justify-content:space-between;margin-bottom:10px">
      <div class="seg" data-tip="Переключение источника каталога: Modrinth или CurseForge">
        <button
          type="button"
          class:active={source === 'modrinth'}
          onclick={() => setSource('modrinth')}
        >
          Modrinth
        </button>
        <button
          type="button"
          class:active={source === 'curseforge'}
          onclick={() => setSource('curseforge')}
        >
          CurseForge
        </button>
      </div>

      <div class="seg" style="flex:1;min-width:320px">
        {#each PROJECT_TABS as [pt, label]}
          <button type="button" class:active={projectType === pt} onclick={() => setProjectType(pt)}>
            {label}
          </button>
        {/each}
      </div>
    </div>

    <form
      style="display:flex;gap:8px;flex-wrap:wrap;align-items:center"
      onsubmit={(e) => {
        e.preventDefault();
        search();
      }}
    >
      <input
        class="inp"
        style="flex:1;min-width:200px"
        placeholder={source === 'curseforge'
          ? 'Поиск в CurseForge (JEI, Create, Biomes O Plenty, All the Mods...)'
          : 'Поиск в Modrinth (Sodium, Iris, Create, Fabric API...)'}
        bind:value={query}
      />

      {#if projectType === 'mod' || projectType === 'modpack'}
        <select class="inp" style="width:auto" bind:value={loaderFilter} onchange={() => search()}>
          <option value="fabric">Fabric</option>
          <option value="neoforge">NeoForge</option>
          <option value="forge">Forge</option>
          <option value="quilt">Quilt</option>
          <option value="">Любой</option>
        </select>
      {:else if projectType === 'plugin'}
        <select class="inp" style="width:auto" bind:value={loaderFilter} onchange={() => search()}>
          <option value="paper">Paper</option>
          <option value="purpur">Purpur</option>
          <option value="folia">Folia</option>
          <option value="spigot">Spigot</option>
          <option value="">Любой</option>
        </select>
      {/if}

      <select class="inp mono" style="width:auto" bind:value={mcFilter} onchange={() => search()}>
        <option value="">Любая</option>
        {#each mcVersionOptions as ver (ver)}
          <option value={ver}>{ver}</option>
        {/each}
      </select>

      <select class="inp" style="width:auto" bind:value={sort} onchange={() => search()}>
        <option value="downloads">Популярные</option>
        <option value="relevance">По релевантности</option>
        <option value="updated">Недавно обновлены</option>
        <option value="newest">Новые</option>
      </select>

      {#if source === 'modrinth' && projectType === 'mod'}
        <button
          type="button"
          class="btn-secondary"
          style={serverOnly ? 'border-color:var(--semantic-success);color:var(--semantic-success)' : ''}
          data-tip="Скрывает чисто клиентскую графику/HUD и оставляет моды, подходящие для сервера"
          onclick={() => {
            serverOnly = !serverOnly;
            search();
          }}
        >
          Только серверные
        </button>
      {/if}

      <button type="submit" class="btn-primary" disabled={searching || (source === 'curseforge' && !hasCfKey)}>
        {@html ICONS.search}
        <span>{searching ? 'Поиск...' : 'Найти'}</span>
      </button>
    </form>
  </div>

  <div class="catalog-layout">
    <div class="catalog-grid" bind:this={gridEl}>
      {#if source === 'curseforge' && !hasCfKey}
        <div class="card" style="grid-column:1/-1;max-width:620px;margin:12px auto;width:100%">
          <h3>Подключение API-ключа CurseForge</h3>
          <p class="hint" style="margin-bottom:12px">
            Для поиска и скачивания модов, шейдеров, ресурспаков и сборок из CurseForge вставьте ваш
            <b>Organization API Key</b> с портала <b>console.curseforge.com</b> (начинается с <code>$2a$10$...</code>).
            Ключ сохраняется только локально на вашем ПК (можно изменить в разделе «Лаунчер»).
          </p>
          <form
            style="display:flex;gap:8px;flex-wrap:wrap;align-items:center"
            onsubmit={(e) => {
              e.preventDefault();
              saveInlineCfKey();
            }}
          >
            <input
              class="inp mono"
              style="flex:1;min-width:240px"
              type={showInlineCfKey ? 'text' : 'password'}
              placeholder="$2a$10$..."
              autocomplete="off"
              spellcheck="false"
              bind:value={cfKeyDraft}
            />
            <button
              type="button"
              class="btn-secondary"
              onclick={() => (showInlineCfKey = !showInlineCfKey)}
            >
              {showInlineCfKey ? 'Скрыть' : 'Показать'}
            </button>
            <button type="submit" class="btn-primary" disabled={savingCfKey}>
              {savingCfKey ? 'Сохранение...' : 'Сохранить ключ и загрузить'}
            </button>
          </form>
        </div>
      {:else if hits.length === 0 && !searching}
        <div class="empty" style="grid-column:1/-1">
          Ничего не найдено по заданным фильтрам ({source === 'curseforge' ? 'CurseForge' : 'Modrinth'} • {projectType} • {mcFilter || 'все версии'}). Нажмите «Найти» или ослабьте фильтр версии.
        </div>
      {:else}
        {#each hits as hit (hit.projectId)}
          {@const installed = isHitInstalled(hit)}
          <div class="mod-card">
            <div class="mod-top">
              {#if hit.iconUrl}
                <img class="mod-ico" src={hit.iconUrl} alt={hit.title} loading="lazy" />
              {:else}
                <div class="mod-ico-letter">{hit.title.slice(0, 1).toUpperCase()}</div>
              {/if}
              <div style="min-width:0;flex:1">
                <div style="display:flex;align-items:center;gap:6px;justify-content:space-between">
                  <div class="mod-title" style="min-width:0">{hit.title}</div>
                  {#if installed}
                    <span
                      style="font-size:10.5px;font-weight:700;padding:2px 7px;border-radius:999px;background:rgba(74,222,128,0.14);color:var(--semantic-success);border:1px solid rgba(74,222,128,0.35);white-space:nowrap"
                    >
                      Установлен
                    </span>
                  {/if}
                </div>
                <div class="mod-meta">
                  <span>{hit.author}</span>
                  <span class="tnum">{formatCount(hit.downloads)} dl</span>
                </div>
              </div>
            </div>

            <div class="mod-desc">{hit.description}</div>

            <div class="mod-meta">
              {#if source === 'curseforge'}
                <span>CurseForge #{hit.projectId}</span>
                <span>{hit.categories.slice(0, 2).join(' • ') || hit.projectType}</span>
              {:else}
                <span>server: {hit.serverSide}</span>
                <span>client: {hit.clientSide}</span>
              {/if}
            </div>

            <div style="display:flex;gap:7px;margin-top:auto">
              <button
                type="button"
                class={installed ? 'btn-secondary' : 'btn-primary'}
                style={installed
                  ? 'height:32px;font-size:11.5px;flex:1;border-color:rgba(74,222,128,0.4);color:var(--semantic-success)'
                  : 'height:32px;font-size:11.5px;flex:1'}
                disabled={installingVer === hit.projectId}
                onclick={() => quickInstall(hit)}
              >
                {@html ICONS.download}
                <span>
                  {installingVer === hit.projectId
                    ? 'Загрузка...'
                    : (hit.projectType || projectType) === 'modpack'
                      ? 'Скачать сборку'
                      : installed
                        ? 'Установлен'
                        : 'Установить'}
                </span>
              </button>
              <button type="button" class="btn-secondary mini" onclick={() => openVersions(hit)}>
                Версии
              </button>
            </div>
          </div>
        {/each}

        {#if totalPages > 1}
          <div style="grid-column:1/-1;display:flex;align-items:center;justify-content:center;gap:10px;padding:8px 0">
            <button
              type="button"
              class="btn-secondary mini"
              disabled={searching || page <= 1}
              onclick={() => goToPage(page - 1)}
            >
              ← Назад
            </button>
            <span class="tnum" style="font-size:12px;color:var(--text-secondary)">
              Страница {page} из {totalPages}
            </span>
            <button
              type="button"
              class="btn-secondary mini"
              disabled={searching || page >= totalPages}
              onclick={() => goToPage(page + 1)}
            >
              Вперёд →
            </button>
          </div>
        {/if}
      {/if}
    </div>

    <aside class="card" style="display:flex;flex-direction:column;gap:10px">
      <h3>{projectType === 'modpack' ? 'Сборки (modpacks)' : 'Куда устанавливать'}</h3>

      {#if projectType === 'modpack'}
        <p class="hint">
          {#if source === 'curseforge'}
            Сборка скачивается архивом CurseForge (<b>manifest.json</b>), создаёт новый профиль, распаковывает
            <b>overrides</b> и автоматически докачивает все моды из манифеста по API-ключу.
          {:else}
            Сборка скачивается файлом <b>.mrpack</b> и создаёт новый профиль: версия Minecraft, загрузчик,
            моды и конфиги берутся из сборки. Скачанные сборки появляются во вкладке «Инстансы».
          {/if}
        </p>
      {:else}
        <div class="seg">
          <button
            type="button"
            class:active={targetKind === 'instance'}
            onclick={() => {
              targetKind = 'instance';
              targetId = activeInstance?.id ?? instances[0]?.id ?? '';
              applyTargetDefaults('instance', targetId);
              search();
            }}
          >
            В клиент
          </button>
          <button
            type="button"
            class:active={targetKind === 'server'}
            onclick={() => {
              targetKind = 'server';
              targetId = servers[0] ? String(servers[0].id) : '';
              applyTargetDefaults('server', targetId);
              search();
            }}
          >
            На сервер
          </button>
        </div>

        <div class="field">
          <label for="catTarget">Выбранная цель</label>
          {#if targetKind === 'instance'}
            <select
              id="catTarget"
              class="inp"
              bind:value={targetId}
              onchange={() => {
                applyTargetDefaults('instance', targetId);
                search();
              }}
            >
              {#each instances as inst}
                <option value={inst.id}>{inst.name} ({inst.mcVersion})</option>
              {/each}
            </select>
          {:else}
            <select
              id="catTarget"
              class="inp"
              bind:value={targetId}
              onchange={() => {
                applyTargetDefaults('server', targetId);
                search();
              }}
            >
              {#each servers as s}
                <option value={String(s.id)}>{s.name} ({s.core} {s.mcVersion})</option>
              {/each}
            </select>
          {/if}
        </div>
      {/if}

      <div class="kv">
        <span>Найдено в {source === 'curseforge' ? 'CurseForge' : 'Modrinth'}</span>
        <span class="tnum">{totalHits}</span>
      </div>
      <div class="kv" data-tip="Обязательные зависимости скачиваются и проверяются по SHA-1 автоматически">
        <span>Зависимости</span>
        <span>Автоустановка</span>
      </div>
      <p class="hint">
        При установке мода HostDeck автоматически докачивает обязательные зависимости (например Fabric API или библиотечные моды) с проверкой SHA-1.
      </p>
    </aside>
  </div>
</div>

{#if pickedProject}
  <div class="overlay" role="dialog" aria-modal="true">
    <div class="modal">
      <h2>{pickedProject.title}</h2>
      <div class="sub">Выберите конкретную версию для установки</div>

      {#if loadingVersions}
        <div class="hint" style="padding:16px 0">Загрузка списка версий...</div>
      {:else if versions.length === 0}
        <div class="hint" style="padding:16px 0">Нет подходящих файлов для выбранных фильтров.</div>
      {:else}
        <div style="max-height:360px;overflow-y:auto">
          {#each versions as v (v.id)}
            <div class="inst-item">
              <div style="min-width:0">
                <div class="nm">{v.versionNumber} — {v.name}</div>
                <div class="sz">{v.gameVersions.slice(0, 4).join(', ')} • {v.loaders.join(', ')}</div>
              </div>
              <button
                type="button"
                class="btn-primary"
                style="height:30px;font-size:11px;padding:0 11px;margin-left:auto"
                disabled={installingVer === v.id}
                onclick={() => pickedProject && quickInstall(pickedProject, v.id)}
              >
                {installingVer === v.id ? '...' : 'Выбрать'}
              </button>
            </div>
          {/each}
        </div>
      {/if}

      <div class="modal-actions">
        <button type="button" class="btn-secondary" onclick={() => (pickedProject = null)}>
          Закрыть
        </button>
      </div>
    </div>
  </div>
{/if}
