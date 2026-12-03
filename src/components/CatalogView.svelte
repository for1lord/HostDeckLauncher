<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { api, isTauriEnv } from '../lib/api';
  import Modal from './Modal.svelte';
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
    pendingRefreshTick: number;
    installingVer: string | null;
    onContentInstalled: () => void;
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
    pendingRefreshTick,
    installingVer = $bindable(),
    onContentInstalled,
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

  const desktop = isTauriEnv();
  let source = $state<CatalogSource>('modrinth');
  let query = $state('');
  let submittedQuery = $state('');
  let projectType = $state(untrack(() => initialProjectType));
  let loaderFilter = $state('');
  let mcFilter = $state('');
  let sort = $state('downloads');
  let serverOnly = $state(false);
  type TargetKind = 'instance' | 'server';
  let targetKind = $state<TargetKind>(untrack(() => initialTargetKind));
  let requestedId = $state('');
  // A servers-tick replaces the objects, not the user's choice. Track identity and
  // compatibility separately from live CPU/status data.
  let target = $derived(
    targetKind === 'instance'
      ? instances.find((i) => i.id === requestedId) ?? activeInstance ?? instances[0]
      : servers.find((s) => String(s.id) === requestedId) ?? activeServer ?? servers[0]
  );
  let targetId = $derived(target ? String(target.id) : '');
  let targetLoader = $derived(target ? ('core' in target ? target.core.toLowerCase() : target.loader) : '');
  let targetMc = $derived(target?.mcVersion ?? '');
  const isPluginCore = (core: string) => ['paper', 'purpur', 'spigot', 'folia'].includes(core);
  const isModLoader = (loader: string) => ['fabric', 'forge', 'neoforge', 'quilt'].includes(loader);
  let hasLoaderFilter = $derived(projectType === 'mod' || projectType === 'modpack' ||
    (projectType === 'plugin' && source === 'modrinth'));
  let loader = $derived(
    projectType === 'datapack' && source === 'modrinth' ? 'datapack' : hasLoaderFilter ? loaderFilter || null : null
  );
  let installHint = $derived.by(() => {
    if (projectType === 'modpack') return '';
    if (!target) return targetKind === 'instance' ? 'Сначала создайте клиентский профиль.' : 'Сначала создайте сервер.';
    if (projectType === 'plugin' && (targetKind !== 'server' || !isPluginCore(targetLoader))) {
      return 'Для установки плагина выберите сервер с поддержкой плагинов.';
    }
    if (projectType === 'mod' && !isModLoader(targetLoader)) return 'Для установки модов нужна цель с загрузчиком модов.';
    return '';
  });
  const PAGE_SIZE = 24;
  const CF_RESULT_LIMIT = 10_000;
  let hits = $state<CatalogHit[]>([]);
  let totalHits = $state(0);
  let page = $state(1);
  let searchRevision = $state(0);
  let searchError = $state('');
  function pagesFor(count: number) {
    const accessible = source === 'curseforge' ? Math.min(count, CF_RESULT_LIMIT) : count;
    return Math.max(1, Math.ceil(accessible / PAGE_SIZE));
  }
  let totalPages = $derived(pagesFor(totalHits));
  let gridEl = $state<HTMLDivElement | null>(null);
  let searching = $state(false);
  let mcVersions = $state<McVersionItem[]>([]);
  let installedItems = $state<InstalledMod[]>([]);

  let mcVersionOptions = $derived.by(() => {
    const releases = mcVersions.filter((v) => v.kind === 'release').map((v) => v.id);
    // Snapshot/custom target versions must remain selectable even after clearing the filter.
    const extra = [targetMc, mcFilter].filter((v) => v && !releases.includes(v));
    return [...new Set(extra), ...releases];
  });

  onMount(async () => {
    try {
      mcVersions = await api.listMcVersions(false);
    } catch {
      mcVersions = [];
    }
  });

  let loadingInstalled = $state(false);
  $effect(() => {
    const kind = targetKind, id = targetId, type = projectType;
    void pendingRefreshTick;
    let current = true;
    installedItems = [];
    if (!desktop || !id || type === 'modpack') {
      loadingInstalled = false;
      return;
    }
    loadingInstalled = true;
    api.listInstalledContent(kind, id, type)
      .then((items) => { if (current) installedItems = items; })
      .catch(() => {})
      .finally(() => { if (current) loadingInstalled = false; });
    return () => { current = false; };
  });

  function isHitInstalled(hit: CatalogHit): boolean {
    if (projectType === 'modpack' || installedItems.length === 0) return false;
    const pid = hit.projectId;
    const slug = hit.slug?.toLowerCase();
    const title = hit.title?.toLowerCase();
    return installedItems.some((item) => {
      if (pid && item.projectId) return item.projectId === pid;
      if (slug && item.slug) return item.slug.toLowerCase() === slug;
      if (title && item.title && item.title.toLowerCase() === title) return true;
      return false;
    });
  }

  // Inline CurseForge API key prompt when switching to CurseForge without a saved key
  let cfKeyDraft = $state('');
  let showInlineCfKey = $state(false);
  let savingCfKey = $state(false);
  let hasCfKey = $derived(hasEmbeddedCfKey || Boolean((settings.curseforgeApiKey || '').trim()));

  let needsCfKey = $derived(source === 'curseforge' && !hasCfKey);

  // Version modal
  let pickedProject = $state<CatalogHit | null>(null);
  let versions = $state<CatalogVersion[]>([]);
  let loadingVersions = $state(false);

  let versionsError = $state('');

  function defaultLoader(pt: string, core: string) {
    if (pt === 'plugin') return isPluginCore(core) ? core : '';
    return isModLoader(core) ? core : '';
  }

  function submitSearch() {
    submittedQuery = query.trim();
    page = 1;
    searchRevision++;
  }

  $effect(() => {
    void targetKind;
    void targetId;
    const core = targetLoader, mc = targetMc;
    untrack(() => {
      loaderFilter = defaultLoader(projectType, core);
      mcFilter = mc;
      pickedProject = null;
      submitSearch();
    });
  });

  function selectTarget(kind: TargetKind, id = '') {
    requestedId = id;
    targetKind = kind;
    if (kind === 'instance' && projectType === 'plugin') projectType = 'mod';
    if (kind === 'server' && ['mod', 'plugin', 'shader', 'resourcepack'].includes(projectType)) {
      projectType = isPluginCore(targetLoader) ? 'plugin' : 'mod';
    }
  }

  function setProjectType(pt: string) {
    if (pt === projectType) return;
    if (pt === 'plugin' && (targetKind !== 'server' || !isPluginCore(targetLoader))) {
      selectTarget('server', String(servers.find((s) => isPluginCore(s.core.toLowerCase()))?.id ?? ''));
    } else if ((pt === 'shader' || pt === 'resourcepack') && targetKind !== 'instance') {
      selectTarget('instance');
    }
    projectType = pt;
    if (pt === 'plugin' ? !isPluginCore(loaderFilter) : !isModLoader(loaderFilter)) {
      loaderFilter = defaultLoader(pt, targetLoader);
    }
    submitSearch();
  }

  $effect(() => {
    const requestedPage = page;
    const offset = (requestedPage - 1) * PAGE_SIZE;
    const params = {
      source, query: submittedQuery, projectType, loader, mcVersion: mcFilter || null, sort,
      serverOnly: source === 'modrinth' && projectType === 'mod' && serverOnly,
      offset, limit: source === 'curseforge' ? Math.min(PAGE_SIZE, CF_RESULT_LIMIT - offset) : PAGE_SIZE,
    };
    void searchRevision;
    hits = [];
    totalHits = 0;
    searchError = '';
    if (!desktop || needsCfKey) {
      searching = false;
      return;
    }
    searching = true;
    let current = true;
    api.searchCatalog(params).then((resp) => {
      if (!current) return;
      const lastPage = pagesFor(resp.totalHits);
      if (requestedPage > lastPage) {
        page = lastPage;
        return;
      }
      hits = resp.hits;
      totalHits = resp.totalHits;
    }).catch((err) => {
      if (current) searchError = String(err);
    }).finally(() => {
      if (current) searching = false;
    });
    return () => { current = false; };
  });

  function goToPage(nextPage: number) {
    page = Math.max(1, Math.min(totalPages, nextPage));
    gridEl?.scrollTo({ top: 0 });
    gridEl?.scrollIntoView({ block: 'nearest' });
  }

  function setSource(next: CatalogSource) {
    if (next === source) return;
    source = next;
    submitSearch();
  }

  async function saveInlineCfKey() {
    if (savingCfKey) return;
    const trimmed = cfKeyDraft.trim();
    if (!trimmed) {
      onToast('Вставьте API-ключ CurseForge ($2a$10$...)', 'err');
      return;
    }
    savingCfKey = true;
    submitSearch();
    try {
      await onSaveSettings({ ...settings, curseforgeApiKey: trimmed });
      cfKeyDraft = '';
      onToast('API-ключ CurseForge сохранён', 'ok');
      // The search effect resumes when the saved key arrives via settings.
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      savingCfKey = false;
    }
  }

  $effect(() => {
    const hit = pickedProject;
    if (!hit) return;
    let current = true;
    versions = [];
    versionsError = '';
    loadingVersions = true;
    api.getCatalogVersions(hit.projectId, loader, mcFilter || null, source, projectType)
      .then((list) => { if (current) versions = list; })
      .catch((e) => { if (current) versionsError = String(e); })
      .finally(() => { if (current) loadingVersions = false; });
    return () => { current = false; };
  });

  // A modpack is not installed into an existing profile: it is downloaded (.mrpack / CurseForge .zip)
  // and becomes a new profile with its own Minecraft version, loader, mods and configs.
  async function installModpack(hit: CatalogHit, versionId?: string) {
    installingVer = versionId || hit.projectId;
    try {
      const rep = await api.installModpack({
        source,
        projectId: hit.projectId,
        versionId: versionId ?? null,
        loader,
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
    if (installingVer !== null || installHint || (!versionId && (loadingInstalled || isHitInstalled(hit)))) return;
    // Modrinth v2 reports plugins and datapacks as 'mod'; use the searched category.
    const pt = projectType;
    if (pt === 'modpack') {
      await installModpack(hit, versionId);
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
        loader,
        mcVersion: mcFilter.trim() || null,
      });
      onToast(
        `Установлено (${installedFiles.length} файл(ов)): ${installedFiles.join(', ')}`,
        'ok'
      );
      pickedProject = null;
      onContentInstalled();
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

<div class="view-host catalog-view">
  <div class="card" style="padding:12px">
    <div style="display:flex;gap:10px;flex-wrap:wrap;align-items:center;justify-content:space-between;margin-bottom:10px">
      <div class="seg" data-tip="Переключение источника каталога: Modrinth или CurseForge">
        <button
          type="button"
          aria-pressed={source === 'modrinth'}
          class:active={source === 'modrinth'}
          onclick={() => setSource('modrinth')}
        >
          Modrinth
        </button>
        <button
          type="button"
          aria-pressed={source === 'curseforge'}
          class:active={source === 'curseforge'}
          onclick={() => setSource('curseforge')}
        >
          CurseForge
        </button>
      </div>

      <div class="seg" style="flex:1 1 320px;min-width:0">
        {#each PROJECT_TABS as [pt, label]}
          <button type="button" aria-pressed={projectType === pt} class:active={projectType === pt} onclick={() => setProjectType(pt)}>
            {label}
          </button>
        {/each}
      </div>
    </div>

    <form
      style="display:flex;gap:8px;flex-wrap:wrap;align-items:center"
      onsubmit={(e) => {
        e.preventDefault();
        submitSearch();
      }}
    >
      <input
        class="inp"
        style="flex:1;min-width:200px"
        aria-label="Поиск в каталоге"
        placeholder={source === 'curseforge'
          ? 'Поиск в CurseForge (JEI, Create, Biomes O Plenty, All the Mods...)'
          : 'Поиск в Modrinth (Sodium, Iris, Create, Fabric API...)'}
        bind:value={query}
      />

      {#if projectType === 'mod' || projectType === 'modpack'}
        <select class="inp" aria-label="Загрузчик" style="width:auto" bind:value={loaderFilter} onchange={submitSearch}>
          <option value="fabric">Fabric</option>
          <option value="neoforge">NeoForge</option>
          <option value="forge">Forge</option>
          <option value="quilt">Quilt</option>
          <option value="">Любой</option>
        </select>
      {:else if projectType === 'plugin' && hasLoaderFilter}
        <select class="inp" aria-label="Загрузчик" style="width:auto" bind:value={loaderFilter} onchange={submitSearch}>
          <option value="paper">Paper</option>
          <option value="purpur">Purpur</option>
          <option value="folia">Folia</option>
          <option value="spigot">Spigot</option>
          <option value="">Любой</option>
        </select>
      {/if}

      <select class="inp mono" aria-label="Версия Minecraft" style="width:auto" bind:value={mcFilter} onchange={submitSearch}>
        <option value="">Любая</option>
        {#each mcVersionOptions as ver (ver)}
          <option value={ver}>{ver}</option>
        {/each}
      </select>

      <select class="inp" aria-label="Сортировка" style="width:auto" bind:value={sort} onchange={submitSearch}>
        <option value="downloads">По загрузкам</option>
        <option value="relevance">{source === 'curseforge' ? 'По популярности' : 'По релевантности'}</option>
        <option value="updated">Недавно обновлены</option>
        <option value="newest">Новые</option>
      </select>

      {#if source === 'modrinth' && projectType === 'mod'}
        <button
          type="button"
          class="btn-secondary"
          aria-pressed={serverOnly}
          style={serverOnly ? 'border-color:var(--semantic-success);color:var(--semantic-success)' : ''}
          data-tip="Скрывает чисто клиентскую графику/HUD и оставляет моды, подходящие для сервера"
          onclick={() => {
            serverOnly = !serverOnly;
            submitSearch();
          }}
        >
          Только серверные
        </button>
      {/if}

      <button type="submit" class="btn-primary" disabled={!desktop || needsCfKey}>
        {@html ICONS.search}
        <span>{searching ? 'Поиск...' : 'Найти'}</span>
      </button>
    </form>
  </div>

  <div class="catalog-layout">
    <div class="catalog-grid" bind:this={gridEl} aria-busy={searching}>
      {#if !desktop}
        <div class="empty" style="grid-column:1/-1">Поиск и установка из каталога доступны в настольном приложении HostDeck.</div>
      {:else if needsCfKey}
        <div class="card" style="grid-column:1/-1;max-width:620px;margin:12px auto;width:100%">
          <h3>Подключение API-ключа CurseForge</h3>
          <p class="hint" style="margin-bottom:12px">
            Для поиска и скачивания модов, шейдеров, ресурспаков и сборок из CurseForge вставьте ваш
            <b>Organization API Key</b> с портала <b>console.curseforge.com</b> (начинается с <code>$2a$10$...</code>).
            Ключ сохраняется только локально на вашем ПК (можно изменить в разделе «Настройки»).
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
      {:else if searching}
        <div class="empty" role="status" style="grid-column:1/-1">Загрузка каталога...</div>
      {:else if searchError}
        <div class="empty" role="alert" style="grid-column:1/-1">
          Не удалось загрузить каталог: {searchError}
          <button type="button" class="btn-secondary mini" onclick={() => searchRevision++}>Повторить</button>
        </div>
      {:else if hits.length === 0}
        <div class="empty" style="grid-column:1/-1">
          Ничего не найдено по заданным фильтрам ({source === 'curseforge' ? 'CurseForge' : 'Modrinth'} • {projectType} • {mcFilter || 'все версии'}). Нажмите «Найти» или ослабьте фильтр версии.
        </div>
      {:else}
        {#each hits as hit (hit.projectId)}
          {@const installed = isHitInstalled(hit)}
          <div class="mod-card">
            <div class="mod-top">
              <div class="mod-ico-letter" aria-hidden="true">
                {#if hit.iconUrl}
                  {#key hit.iconUrl}
                    <img class="mod-ico" src={hit.iconUrl} alt="" loading="lazy" onerror={(e) => e.currentTarget.setAttribute('hidden', '')} />
                  {/key}
                {/if}
                <span>{hit.title.slice(0, 1).toUpperCase()}</span>
              </div>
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
                disabled={installingVer !== null || loadingInstalled || installed || Boolean(installHint)}
                title={installHint || undefined}
                onclick={() => quickInstall(hit)}
              >
                {@html ICONS.download}
                <span>
                  {installingVer === hit.projectId
                    ? 'Загрузка...'
                    : projectType === 'modpack'
                      ? 'Скачать сборку'
                      : installed
                        ? 'Установлен'
                        : 'Установить'}
                </span>
              </button>
              <button type="button" class="btn-secondary mini" disabled={installingVer !== null} onclick={() => (pickedProject = hit)}>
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
            моды и конфиги берутся из сборки. Скачанные сборки появляются в разделе «Профили».
          {/if}
        </p>
      {:else}
        <div class="seg">
          <button
            type="button"
            aria-pressed={targetKind === 'instance'}
            class:active={targetKind === 'instance'}
            onclick={() => targetKind !== 'instance' && selectTarget('instance')}
          >
            В клиент
          </button>
          <button
            type="button"
            aria-pressed={targetKind === 'server'}
            class:active={targetKind === 'server'}
            onclick={() => targetKind !== 'server' && selectTarget('server')}
          >
            На сервер
          </button>
        </div>

        <div class="field">
          <label for="catTarget">Выбранная цель</label>
          <select id="catTarget" class="inp" value={targetId} disabled={!target} title={target?.name}
            onchange={(e) => selectTarget(targetKind, e.currentTarget.value)}>
            {#if !target}
              <option value="">{targetKind === 'server' ? 'Нет серверов' : 'Нет профилей'}</option>
            {:else if targetKind === 'instance'}
              {#each instances as inst}
                <option value={inst.id}>{inst.name} ({inst.mcVersion})</option>
              {/each}
            {:else}
              {#each servers as s}
                <option value={String(s.id)}>{s.name} ({s.core} {s.mcVersion})</option>
              {/each}
            {/if}
          </select>
          {#if installHint}<p class="hint">{installHint}</p>{/if}
        </div>
      {/if}

      <div class="kv">
        <span>Найдено в {source === 'curseforge' ? 'CurseForge' : 'Modrinth'}</span>
        <span class="tnum">{!desktop || needsCfKey || searching || searchError ? '—' : totalHits}</span>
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
  <Modal label={pickedProject.title} onClose={() => (pickedProject = null)}>
      <h2>{pickedProject.title}</h2>
      <div class="sub">
        {projectType === 'modpack' ? 'Выберите версию сборки для нового профиля' : `Установка ${targetKind === 'server' ? 'на сервер' : 'в профиль'}: ${target?.name ?? 'цель не выбрана'}`}
      </div>

      {#if loadingVersions}
        <div class="hint" style="padding:16px 0">Загрузка списка версий...</div>
      {:else if versionsError}
        <p class="hint" role="alert">Не удалось загрузить версии: {versionsError}</p>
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
                disabled={installingVer !== null || Boolean(installHint)}
                title={installHint || undefined}
                onclick={() => pickedProject && quickInstall(pickedProject, v.id)}
              >
                {installingVer === v.id ? '...' : 'Выбрать'}
              </button>
            </div>
          {/each}
        </div>
      {/if}

      {#if installHint}<p class="hint">{installHint}</p>{/if}
      <div class="modal-actions">
        <button type="button" class="btn-secondary" onclick={() => (pickedProject = null)}>
          Закрыть
        </button>
      </div>
  </Modal>
{/if}
