<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { api, isTauriEnv } from '../lib/api';
  import Modal from './Modal.svelte';
  import CatalogFilterSelect from './CatalogFilterSelect.svelte';
  import CatalogCategories from './CatalogCategories.svelte';
  import CatalogResult from './CatalogResult.svelte';
  import CatalogProjectPage from './CatalogProjectPage.svelte';
  import CatalogResultsBar from './CatalogResultsBar.svelte';
  import { categoryTitle, isModLoader, isPluginCore, readCatalogLayout, saveCatalogLayout, type CatalogLayout } from '../lib/catalogBrowse';
  import CatalogDownloadList from './CatalogDownloadList.svelte';
  import { packResult, type CatalogDownloads } from '../lib/catalogDownloads.svelte';
  import { copyProjectLink, projectPageUrl } from '../lib/projectLinks';
  import { installedProjectSource } from '../lib/installedProject';
  import type { ModRepair } from '../lib/missingMods';
  import { ICONS } from '../lib/icons';
  import type {
    CatalogCategory,
    CatalogHit,
    CatalogSource,
    CatalogVersion,
    InstalledMod,
    Instance,
    McVersionItem,
    ServerEntry,
  } from '../lib/types';

  interface Props {
    instances: Instance[];
    servers: ServerEntry[];
    activeInstance: Instance | null;
    activeServer?: ServerEntry | null;
    hasCfKey: boolean;
    suspended: boolean;
    onConfigureCurseForge: () => void;
    pendingRefreshTick: number;
    downloads: CatalogDownloads;
    repair: ModRepair | null;
    onCloseRepair: () => void;
    onContentInstalled: (kind: 'server' | 'instance', id: string) => void;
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
    hasCfKey,
    suspended,
    onConfigureCurseForge,
    pendingRefreshTick,
    downloads,
    repair,
    onCloseRepair,
    onContentInstalled,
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
  const LOADER_OPTIONS = [
    { value: 'fabric', label: 'Fabric' },
    { value: 'neoforge', label: 'NeoForge' },
    { value: 'forge', label: 'Forge' },
    { value: 'quilt', label: 'Quilt' },
    { value: '', label: 'Любой загрузчик' },
  ];
  const PLUGIN_LOADER_OPTIONS = [
    { value: 'paper', label: 'Paper' },
    { value: 'purpur', label: 'Purpur' },
    { value: 'folia', label: 'Folia' },
    { value: 'spigot', label: 'Spigot' },
    { value: '', label: 'Любой загрузчик' },
  ];

  const desktop = isTauriEnv();
  let sourceMenu = $state<HTMLDetailsElement | null>(null);
  let filtersMenu = $state<HTMLDetailsElement | null>(null);
  let categoryMenu = $state<HTMLDetailsElement | null>(null);
  function dismissMenus(event: PointerEvent) {
    const target = event.target;
    if (!(target instanceof Node)) return;
    for (const menu of [sourceMenu, filtersMenu, categoryMenu]) {
      if (menu?.open && !menu.contains(target)) menu.open = false;
    }
  }
  function dismissMenusOnEscape(event: KeyboardEvent) {
    if (event.key !== 'Escape') return;
    const menu = [sourceMenu, filtersMenu, categoryMenu].find(item => item?.open && item.contains(document.activeElement));
    if (menu) { event.preventDefault(); menu.open = false; menu.querySelector('summary')?.focus(); }
  }

  let source = $state<CatalogSource>('modrinth');
  let query = $state(untrack(() => repair?.missing.id ?? ''));
  let submittedQuery = $state(untrack(() => query));
  let projectType = $state(untrack(() => initialProjectType));
  let loaderFilter = $state('');
  let mcFilter = $state('');
  let sort = $state(untrack(() => repair ? 'relevance' : 'downloads'));
  let serverOnly = $state(untrack(() => Boolean(repair)));
  type TargetKind = 'instance' | 'server';
  let targetKind = $state<TargetKind>(untrack(() => initialTargetKind));
  let requestedId = $state('');
  // A servers-tick replaces the objects, not the user's choice. Track identity and
  // compatibility separately from live CPU/status data.
  let target = $derived(
    repair ? servers.find(s => s.id === repair.target.id) : targetKind === 'instance'
      ? instances.find((i) => i.id === requestedId) ?? activeInstance ?? instances[0]
      : servers.find((s) => String(s.id) === requestedId) ?? activeServer ?? servers[0]
  );
  let targetId = $derived(target ? String(target.id) : '');
  let targetLoader = $derived(target ? ('core' in target ? target.core.toLowerCase() : target.loader) : '');
  let targetMc = $derived(target?.mcVersion ?? '');
  let hasLoaderFilter = $derived(projectType === 'mod' || projectType === 'modpack' ||
    (projectType === 'plugin' && source === 'modrinth'));
  let loaderOptions = $derived(projectType === 'plugin' ? PLUGIN_LOADER_OPTIONS : LOADER_OPTIONS);
  let sortOptions = $derived([
    { value: 'downloads', label: 'По загрузкам' },
    { value: 'relevance', label: source === 'curseforge' ? 'По популярности' : 'По релевантности' },
    { value: 'updated', label: 'Недавно обновлены' },
    { value: 'newest', label: 'Новые' },
  ]);
  let loader = $derived(
    projectType === 'datapack' && source === 'modrinth' ? 'datapack' : hasLoaderFilter ? loaderFilter || null : null
  );
  let installHint = $derived.by(() => {
    if (repair) {
      if (!target) return 'Сервер из подсказки удалён. Установка недоступна.';
      if (targetMc !== repair.target.mcVersion || targetLoader !== repair.target.loader) return 'Версия или загрузчик сервера изменились. Проверьте новый лог.';
      if (target.status !== 'stopped') return 'Перед установкой остановите сервер.';
    }
    if (projectType === 'modpack') return '';
    if (!target) return targetKind === 'instance' ? 'Сначала создайте клиентский профиль.' : 'Сначала создайте сервер.';
    if (projectType === 'plugin' && (targetKind !== 'server' || !isPluginCore(targetLoader))) {
      return 'Для установки плагина выберите сервер с поддержкой плагинов.';
    }
    if (projectType === 'mod' && !isModLoader(targetLoader)) return 'Для установки модов нужна цель с загрузчиком модов.';
    return '';
  });
  let pageSize = $state(24);
  let layout = $state<CatalogLayout>(readCatalogLayout());
  const CF_RESULT_LIMIT = 10_000;
  let hits = $state<CatalogHit[]>([]);
  let page = $state(1);
  let searchRevision = $state(0);
  // Keep the pager (and keyboard focus) during navigation, but never show a
  // count from a different set of filters.
  let resultCount = $state<{ revision: number; count: number } | null>(null);
  let totalHits = $derived(resultCount?.revision === searchRevision ? resultCount.count : null);
  let displayedTotal = $derived(totalHits === null ? null : source === 'curseforge' ? Math.min(totalHits, CF_RESULT_LIMIT) : totalHits);
  let searchError = $state('');
  function pagesFor(count: number) {
    const accessible = source === 'curseforge' ? Math.min(count, CF_RESULT_LIMIT) : count;
    return Math.max(1, Math.ceil(accessible / pageSize));
  }
  let totalPages = $derived(pagesFor(totalHits ?? 0));
  let gridEl = $state<HTMLDivElement | null>(null);
  let catalogEl = $state<HTMLDivElement | null>(null);
  let openedProject = $state<CatalogHit | null>(null);
  let returnPoint: { opener: HTMLButtonElement; grid: number; view: number } | null = null;

  function openProject(hit: CatalogHit, opener: HTMLButtonElement) {
    returnPoint = { opener, grid: gridEl?.scrollTop ?? 0, view: catalogEl?.scrollTop ?? 0 };
    openedProject = hit;
  }

  function copyLink(e: MouseEvent, hit: CatalogHit) {
    return copyProjectLink(e, () => projectPageUrl(source, projectType, hit.projectId, hit.slug), onToast);
  }

  async function backToResults() {
    const point = returnPoint;
    openedProject = null;
    returnPoint = null;
    await tick();
    if (!point || !catalogEl?.isConnected) return;
    gridEl?.scrollTo({ top: point.grid });
    catalogEl.scrollTo({ top: point.view }); // At high UI scale the whole catalog scrolls.
    if (point.opener.isConnected) {
      point.opener.focus({ preventScroll: true });
      point.opener.scrollIntoView({ block: 'nearest', inline: 'nearest' }); // also handles a resized window
    }
  }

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
    if (suspended || !desktop || !id || type === 'modpack') {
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
    if (repair) return installedItems.some(item => item.enabled && item.projectId === pid && installedProjectSource(item) === source);
    const slug = hit.slug?.toLowerCase();
    const title = hit.title?.toLowerCase();
    return installedItems.some((item) => {
      if (pid && item.projectId) return item.projectId === pid;
      if (slug && item.slug) return item.slug.toLowerCase() === slug;
      if (title && item.title && item.title.toLowerCase() === title) return true;
      return false;
    });
  }

  // Deletion requires an unambiguous provider/project identity and a content hash.
  function exactInstalled(hit: CatalogHit): InstalledMod[] {
    return installedItems.filter(item => item.projectId === hit.projectId && installedProjectSource(item) === source);
  }
  let deleteArmed = $state('');
  let deleteBusy = $state(false);
  let deleteTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    void targetKind; void targetId; void projectType; void source;
    deleteArmed = '';
    clearTimeout(deleteTimer);
  });
  async function deleteProject(hit: CatalogHit, item: InstalledMod) {
    if (!item.sha1 || !targetId || deleteBusy || target?.status !== 'stopped') return;
    const key = `${targetKind}:${targetId}:${projectType}:${source}:${hit.projectId}:${item.file}:${item.sha1}`;
    if (deleteArmed !== key) {
      deleteArmed = key;
      clearTimeout(deleteTimer);
      deleteTimer = setTimeout(() => { deleteArmed = ''; }, 6000);
      return;
    }
    deleteArmed = '';
    clearTimeout(deleteTimer);
    const args = { targetKind, targetId, projectType, file: item.file, hash: item.sha1, source, projectId: hit.projectId };
    deleteBusy = true;
    try {
      await api.deleteCatalogFile(args);
      if (targetKind === args.targetKind && targetId === args.targetId && projectType === args.projectType) {
        installedItems = installedItems.filter(row => row.file !== args.file);
      }
      onContentInstalled(args.targetKind, args.targetId);
      onToast(`Удалён файл ${args.file}`, 'ok');
    } catch (e) { onToast(String(e), 'err'); }
    finally { deleteBusy = false; }
  }

  let needsCfKey = $derived(source === 'curseforge' && !hasCfKey);

  let selectedCategory = $state<CatalogCategory | null>(null);
  let categories = $state<CatalogCategory[]>([]);
  let categoryError = $state('');
  let loadingCategories = $state(false);
  let categoryRevision = $state(0);
  const categoryCache = new Map<string, CatalogCategory[]>();

  $effect(() => {
    const provider = source, type = projectType;
    const key = `${provider}:${type}`;
    void categoryRevision;
    categoryError = '';
    categories = [];
    loadingCategories = false;
    if (suspended || !desktop || needsCfKey) return;
    const saved = categoryCache.get(key);
    if (saved) { categories = saved; return; }
    let current = true;
    loadingCategories = true;
    api.listCatalogCategories(provider, type).then((topics) => {
      if (current) {
        categoryCache.set(key, topics);
        categories = topics;
      }
    }).catch((e) => { if (current) categoryError = String(e); })
      .finally(() => { if (current) loadingCategories = false; });
    return () => { current = false; };
  });

  function selectCategory(topic: CatalogCategory | null) {
    if (categoryMenu) {
      categoryMenu.open = false;
      categoryMenu.querySelector('summary')?.focus({ preventScroll: true });
    }
    if (selectedCategory?.id === topic?.id) return;
    selectedCategory = topic;
    submitSearch();
  }

  // Version modal
  let pickedProject = $state<CatalogHit | null>(null);
  let versions = $state<CatalogVersion[]>([]);
  let loadingVersions = $state(false);
  let versionSearch = $state('');
  let versionChannel = $state('all');
  const VERSION_CHANNEL_LABELS: Record<string, string> = { release: 'Релиз', beta: 'Бета', alpha: 'Альфа' };
  const VERSION_CHANNEL_ORDER = ['release', 'beta', 'alpha'];

  let versionsError = $state('');

  function openVersions(hit: CatalogHit) {
    versionSearch = '';
    versionChannel = 'all';
    pickedProject = hit;
  }
  function versionDate(v: CatalogVersion): string {
    if (!v.datePublished) return '';
    const d = new Date(v.datePublished);
    return Number.isNaN(d.getTime()) ? '' : d.toLocaleDateString('ru-RU');
  }
  function versionDateMs(v: CatalogVersion): number | null {
    if (!v.datePublished) return null;
    const ms = new Date(v.datePublished).getTime();
    return Number.isNaN(ms) ? null : ms;
  }
  function versionCompatibility(v: CatalogVersion): string {
    return [(v.gameVersions ?? []).slice(0, 4).join(', '), (v.loaders ?? []).join(', ')]
      .filter(Boolean)
      .join(' • ');
  }
  function projectDependencies(v: CatalogVersion) {
    return Array.isArray(v.dependencies) ? v.dependencies : [];
  }
  function dependencyCount(v: CatalogVersion, type: string): number {
    return projectDependencies(v).filter(d => d.dependencyType === type).length;
  }
  function requiredDependencyHint(v: CatalogVersion): string {
    return projectDependencies(v)
      .filter(d => d.dependencyType === 'required')
      .map(d => d.projectId ?? d.versionId ?? '—')
      .join(', ');
  }
  let availableChannels = $derived.by(() => {
    const found = [...new Set(versions.map(v => v.versionType).filter((t): t is string => Boolean(t)))];
    return found.sort((a, b) => {
      const ai = VERSION_CHANNEL_ORDER.indexOf(a), bi = VERSION_CHANNEL_ORDER.indexOf(b);
      if (ai !== -1 && bi !== -1) return ai - bi;
      if (ai !== -1) return -1;
      if (bi !== -1) return 1;
      return a.localeCompare(b);
    });
  });
  let filteredVersions = $derived.by(() => {
    const q = versionSearch.trim().toLowerCase();
    const rows = versions.filter(v => {
      if (versionChannel !== 'all' && v.versionType !== versionChannel) return false;
      if (!q) return true;
      return [v.versionNumber, v.name, v.fileName, ...(v.gameVersions ?? []), ...(v.loaders ?? [])]
        .filter((value): value is string => typeof value === 'string')
        .some(value => value.toLowerCase().includes(q));
    });
    return rows
      .map((v, index) => ({ v, index }))
      .sort((a, b) => {
        const da = versionDateMs(a.v), db = versionDateMs(b.v);
        if (da !== null && db !== null && da !== db) return db - da;
        if (da !== null && db === null) return -1;
        if (da === null && db !== null) return 1;
        return a.index - b.index;
      })
      .map(row => row.v);
  });

  function defaultLoader(pt: string, core: string) {
    if (pt === 'plugin') return isPluginCore(core) ? core : '';
    return pt === 'mod' && isModLoader(core) ? core : '';
  }
  let defaultLoaderFilter = $derived(defaultLoader(projectType, repair?.target.loader ?? (projectType === 'modpack' ? '' : targetLoader)));
  let defaultMcFilter = $derived(repair?.target.mcVersion ?? (projectType === 'modpack' ? '' : targetMc));
  let defaultSort = $derived(repair ? 'relevance' : 'downloads');
  let defaultServerOnly = $derived(Boolean(repair));
  let activeFilters = $derived.by(() => {
    const list: string[] = [];
    if (hasLoaderFilter && loaderFilter) {
      list.push(loaderOptions.find(option => option.value === loaderFilter)?.label ?? loaderFilter);
    }
    if (mcFilter) list.push(`Minecraft ${mcFilter}`);
    if (selectedCategory) list.push(categoryTitle(selectedCategory.name));
    if (serverOnly) list.push('Только серверные');
    list.push(sortOptions.find(option => option.value === sort)?.label ?? sort);
    return list;
  });
  let canResetFilters = $derived(
    loaderFilter !== defaultLoaderFilter || mcFilter !== defaultMcFilter ||
    sort !== defaultSort || serverOnly !== defaultServerOnly || selectedCategory !== null
  );
  let installDestination = $derived.by(() => {
    if (repair) return '';
    if (projectType === 'modpack') return 'Новый профиль';
    if (!target) return 'Цель не выбрана';
    return `${targetKind === 'server' ? 'Сервер' : 'Профиль'} «${target.name}»`;
  });
  function resetFilters() {
    loaderFilter = defaultLoaderFilter;
    mcFilter = defaultMcFilter;
    sort = defaultSort;
    serverOnly = defaultServerOnly;
    selectedCategory = null;
    submitSearch();
  }

  function submitSearch() {
    submittedQuery = query.trim();
    page = 1;
    searchRevision++;
    gridEl?.scrollTo({ top: 0 });
  }

  $effect(() => {
    if (suspended || openedProject || !desktop || needsCfKey || query.trim() === submittedQuery) return;
    const timer = setTimeout(submitSearch, 300);
    return () => clearTimeout(timer); // Enter or a filter change flushes the draft immediately.
  });

  $effect(() => {
    const type = projectType, isPack = type === 'modpack';
    // Packs create a new profile. Neither the selected target nor its ticks
    // should narrow a pack search or overwrite manual pack filters.
    if (!isPack) { void targetKind; void targetId; }
    const loaderValue = defaultLoaderFilter, mcValue = defaultMcFilter;
    untrack(() => {
      loaderFilter = loaderValue;
      mcFilter = mcValue;
      pickedProject = null;
      openedProject = null;
      returnPoint = null;
      submitSearch();
    });
  });

  function changeType(pt: string) {
    if (projectType !== pt) {
      selectedCategory = null;
      projectType = pt;
    }
  }

  function selectTarget(kind: TargetKind, id = '') {
    requestedId = id;
    targetKind = kind;
    if (kind === 'instance' && projectType === 'plugin') changeType('mod');
    if (kind === 'server' && ['mod', 'plugin', 'shader', 'resourcepack'].includes(projectType)) {
      changeType(isPluginCore(targetLoader) ? 'plugin' : 'mod');
    }
  }

  function setProjectType(pt: string) {
    if (pt === projectType) return;
    if (pt === 'plugin' && (targetKind !== 'server' || !isPluginCore(targetLoader))) {
      const preferred = activeServer && isPluginCore(activeServer.core) ? activeServer : servers.find(s => isPluginCore(s.core));
      selectTarget('server', String(preferred?.id ?? ''));
    } else if ((pt === 'shader' || pt === 'resourcepack') && targetKind !== 'instance') {
      selectTarget('instance');
    }
    changeType(pt);
  }

  $effect(() => {
    const requestedPage = page;
    const offset = (requestedPage - 1) * pageSize;
    const params = {
      source, query: submittedQuery, projectType, loader, mcVersion: mcFilter || null, sort,
      category: selectedCategory?.id ?? null,
      serverOnly: source === 'modrinth' && projectType === 'mod' && serverOnly,
      offset, limit: source === 'curseforge' ? Math.min(pageSize, CF_RESULT_LIMIT - offset) : pageSize,
    };
    const revision = searchRevision;
    hits = [];
    searchError = '';
    if (suspended || !desktop || needsCfKey) {
      searching = false;
      return;
    }
    searching = true;
    let current = true;
    api.searchCatalog(params).then((resp) => {
      if (!current) return;
      resultCount = { revision, count: resp.totalHits };
      const lastPage = pagesFor(resp.totalHits);
      if (requestedPage > lastPage) {
        page = lastPage;
        return;
      }
      hits = resp.hits;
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
    selectedCategory = null;
    source = next;
    submitSearch();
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

  let targetKey = $derived(projectType === 'modpack' ? 'new-profile' : `${targetKind}:${targetId}:${projectType}`);
  function quickInstall(hit: CatalogHit, version?: CatalogVersion) {
    if (installHint || (!version && (loadingInstalled || isHitInstalled(hit)))) return;
    // Freeze the target and all compatibility/version choices at click time. The
    // worker may run long after this view has changed filters or been destroyed.
    const params = { source, projectId: hit.projectId, versionId: version?.id, loader, mcVersion: mcFilter.trim() || null };
    const item = { ...params, targetKind, targetId, projectType, repairFor: repair?.missing.id };
    const isPack = projectType === 'modpack', iconUrl = hit.iconUrl;
    const created = onCreatedInstance, installed = onContentInstalled;
    if (downloads.enqueue({
      title: hit.title, projectId: hit.projectId, packSlug: isPack ? hit.slug : undefined, source, targetKey, version: version?.versionNumber ?? null,
      destination: isPack ? 'Новый профиль' : `${targetKind === 'server' ? 'Сервер' : 'Профиль'}: ${target?.name}`,
    }, async report => {
      if (isPack) {
        const rep = await api.installModpack({ ...params, iconUrl }, report);
        created(rep.instance);
        return packResult(rep);
      }
      const rep = await api.installCatalogItem(item, report);
      installed(item.targetKind, item.targetId);
      return { detail: rep.installedFiles.length === 1 ? rep.installedFiles[0] : `Установлено файлов: ${rep.installedFiles.length}.`,
        warnings: rep.skippedWarnings };
    })) pickedProject = null;
  }
</script>

{#snippet categoryPicker()}
  {#key `${source}:${projectType}`}
    <CatalogCategories {categories} selected={selectedCategory} loading={loadingCategories} error={categoryError}
      onSelect={selectCategory} onRetry={() => categoryRevision++} />
  {/key}
{/snippet}

{#snippet projectActions(hit: CatalogHit)}
  {@const installed = isHitInstalled(hit)}
  {@const pending = downloads.pending(source, hit.projectId, targetKey, projectType === 'modpack' ? hit.slug : undefined)}
  <button type="button" class="project-action {installed ? 'btn-secondary installed' : 'btn-primary'}"
    disabled={Boolean(pending) || loadingInstalled || installed || Boolean(installHint)}
    data-tip={installHint || (installDestination ? `Установка: ${installDestination}` : undefined)} onclick={() => quickInstall(hit)}>
    {@html ICONS.download}
    {pending?.state.kind === 'active' ? 'Загрузка...' : pending ? 'В очереди' : projectType === 'modpack' ? 'Скачать сборку' : installed ? 'Установлен' : 'Установить'}
  </button>
  <button type="button" class="project-action btn-secondary mini" disabled={Boolean(pending)} onclick={() => openVersions(hit)}>Версии</button>
  {@const exact = exactInstalled(hit)}
  {#if projectType !== 'modpack' && exact.length === 1 && exact[0].sha1}
    {@const item = exact[0]}
    {@const key = `${targetKind}:${targetId}:${projectType}:${source}:${hit.projectId}:${item.file}:${item.sha1}`}
    <button type="button" class="delete-project" class:armed={deleteArmed === key}
      aria-label={deleteArmed === key ? `Подтвердить удаление ${hit.title}` : `Удалить ${hit.title}`}
      data-tip={target?.status !== 'stopped' ? 'Сначала остановите профиль или сервер' : deleteArmed === key ? `Нажмите ещё раз, чтобы удалить ${item.file}` : `Удалить ${item.file}`}
      disabled={deleteBusy || loadingInstalled || Boolean(pending) || target?.status !== 'stopped'}
      onclick={() => deleteProject(hit, item)}>{@html ICONS.trash}</button>
  {/if}
{/snippet}

<svelte:window onpointerdown={dismissMenus} onkeydown={dismissMenusOnEscape} />

{#if !suspended}
<div class="view-host catalog-view" bind:this={catalogEl} hidden={openedProject !== null}>
  <div class="card" style="padding:12px">
    {#if repair}
      <div class="repair-context">
        <div><strong>Подбор мода {repair.missing.id} для S{repair.target.id} · {repair.target.name}</strong>
          <p class="hint">Кому нужен: {repair.missing.reasons.join('; ')}.</p>
          <p class="hint">Название проекта может отличаться от ID. Выберите проект: будет добавлен только файл, в котором найден {repair.missing.id}.</p></div>
        <button type="button" class="btn-secondary mini" onclick={onCloseRepair}>Вернуться в консоль</button>
      </div>
    {/if}
    <div class="catalog-menu-row">
    <details class="catalog-menu" bind:this={sourceMenu} aria-label="Источник и тип контента">
      <summary class="btn-secondary menu-summary"><span>{source === 'modrinth' ? 'Modrinth' : 'CurseForge'} · {PROJECT_TABS.find(([pt]) => pt === projectType)?.[1]}</span><span aria-hidden="true">▾</span></summary>
      <div class="catalog-menu-content">
        <span class="menu-label">Источник</span>
        <div class="seg" data-tip="Переключение источника каталога: Modrinth или CurseForge">
          <button type="button" aria-pressed={source === 'modrinth'} class:active={source === 'modrinth'} onclick={() => { setSource('modrinth'); if (sourceMenu) sourceMenu.open = false; }}>Modrinth</button>
          <button type="button" aria-pressed={source === 'curseforge'} class:active={source === 'curseforge'} onclick={() => { setSource('curseforge'); if (sourceMenu) sourceMenu.open = false; }}>CurseForge</button>
        </div>
        <span class="menu-label">Тип контента</span>
        <div class="seg type-choices">
          {#each PROJECT_TABS.filter(([pt]) => !repair || pt === 'mod') as [pt, label]}
            <button type="button" aria-pressed={projectType === pt} class:active={projectType === pt} onclick={() => { setProjectType(pt); if (sourceMenu) sourceMenu.open = false; }}>{label}</button>
          {/each}
        </div>
      </div>
    </details>

      <details class="catalog-menu filter-menu" bind:this={filtersMenu} aria-label="Фильтры каталога">
        <summary class="btn-secondary menu-summary">
          <span>Фильтры и сортировка</span>
          <span class="menu-summary-side">
            {#if activeFilters.length}<b class="filter-count tnum">{activeFilters.length}</b>{/if}
            <span aria-hidden="true">▾</span>
          </span>
        </summary>
        <div class="search-filters">
        {#if projectType === 'mod' || projectType === 'modpack'}
          <CatalogFilterSelect label="Загрузчик" value={loaderFilter} disabled={Boolean(repair)} options={loaderOptions}
            onChange={(value) => { loaderFilter = value; submitSearch(); }} />
        {:else if projectType === 'plugin' && hasLoaderFilter}
          <CatalogFilterSelect label="Загрузчик" value={loaderFilter} options={loaderOptions}
            onChange={(value) => { loaderFilter = value; submitSearch(); }} />
        {/if}
        <CatalogFilterSelect label="Версия Minecraft" value={mcFilter} disabled={Boolean(repair)}
          options={[{ value: '', label: 'Любая версия' }, ...mcVersionOptions.map(ver => ({ value: ver, label: ver }))]}
          onChange={(value) => { mcFilter = value; submitSearch(); }} />
        <CatalogFilterSelect label="Сортировка" value={sort} options={sortOptions}
          onChange={(value) => { sort = value; submitSearch(); }} />

        {#if source === 'modrinth' && projectType === 'mod'}
          <button
            type="button"
            class="btn-secondary"
            disabled={Boolean(repair)} aria-pressed={serverOnly}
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
        </div>
      </details>
      {#if desktop && !needsCfKey}
        <details class="catalog-menu category-menu" bind:this={categoryMenu} aria-label="Категории каталога">
          <summary class="btn-secondary menu-summary" data-tip={selectedCategory ? categoryTitle(selectedCategory.name) : 'Все категории'}><span>Категории{selectedCategory ? `: ${categoryTitle(selectedCategory.name)}` : ''}</span><span aria-hidden="true">▾</span></summary>
          <section class="catalog-menu-content category-content" aria-label="Выбор категории">{@render categoryPicker()}</section>
        </details>
      {/if}
    </div>
    <form class="catalog-search" onsubmit={(e) => { e.preventDefault(); submitSearch(); }}>
      <div class="query-row">
        <input class="inp" type="search" aria-label="Поиск в каталоге" bind:value={query}
          placeholder={`Поиск ${source === 'curseforge' ? 'в CurseForge' : 'в Modrinth'} по названию или описанию…`} />
      </div>
    </form>
  </div>

  <div class="catalog-layout" class:with-toolbar={desktop && !needsCfKey}>
    {#if desktop && !needsCfKey}
      <CatalogResultsBar limited={source === 'curseforge' && (totalHits ?? 0) > CF_RESULT_LIMIT}
        total={displayedTotal} searching={searching} destination={installDestination}
        filters={activeFilters} canReset={canResetFilters} onReset={resetFilters}
        {page} pages={totalPages} {pageSize} {layout} onPage={goToPage}
        onSize={(size) => { pageSize = size; submitSearch(); }} onLayout={(next) => { layout = next; saveCatalogLayout(next); }} />
    {/if}
    <div class="catalog-grid" class:rows={layout === 'list'} bind:this={gridEl} aria-busy={searching}>
      {#if !desktop}
        <div class="empty" style="grid-column:1/-1">Поиск и установка из каталога доступны в настольном приложении HostDeck.</div>
      {:else if needsCfKey}
        <div class="card" style="grid-column:1/-1;max-width:620px;margin:12px auto;width:100%">
          <h3>Для CurseForge нужен API-ключ</h3>
          <p class="hint" style="margin-bottom:12px">
            Укажите ключ в настройках лаунчера. После сохранения вы вернётесь к этому поиску с выбранной целью и фильтрами.
          </p>
          <button type="button" class="btn-primary" onclick={() => { submitSearch(); onConfigureCurseForge(); }}>Настроить CurseForge</button>
        </div>
      {:else if searching}
        <div class="loading-label" role="status" style="grid-column:1/-1"><span class="spinner" aria-hidden="true"></span>Загрузка каталога...</div>
        {#each Array(6) as _, index (index)}<span class="skeleton skeleton-card" aria-hidden="true"></span>{/each}
      {:else if searchError}
        <div class="empty" role="alert" style="grid-column:1/-1">
          Не удалось загрузить каталог: {searchError}
          <button type="button" class="btn-secondary mini" onclick={() => searchRevision++}>Повторить</button>
        </div>
      {:else if hits.length === 0}
        <div class="empty" style="grid-column:1/-1">
          {repair ? 'Нет результатов для этого сервера. Попробуйте название проекта вместо ID, другой источник или файл .jar.' : 'Ничего не найдено. Попробуйте другой запрос, категорию или версию Minecraft.'}
        </div>
      {:else}
        {#each hits as hit (hit.projectId)}
          <CatalogResult {hit} {layout} onCopy={e => copyLink(e, hit)} onOpen={(opener) => openProject(hit, opener)}>
            {@render projectActions(hit)}
          </CatalogResult>
        {/each}
      {/if}
    </div>

    <aside class="card" style="display:flex;flex-direction:column;gap:10px">
      {#if projectType === 'modpack'}
        <h3 data-tip={source === 'curseforge'
          ? 'Сборка скачивается архивом CurseForge, создаёт новый профиль и докачивает моды из манифеста по API-ключу.'
          : 'Сборка скачивается как .mrpack и создаёт новый профиль с версией Minecraft, загрузчиком, модами и конфигами.'}>Установка сборки</h3>
      {:else if repair}
        <p><b>Сервер S{repair.target.id} · {target?.name ?? repair.target.name}</b></p>
        <p class="hint">{installHint || `${repair.target.loader} · Minecraft ${repair.target.mcVersion} · папка mods`}</p>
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
          <select id="catTarget" class="inp" aria-label="Профиль или сервер для установки" value={targetId} disabled={!target} data-tip={installHint || target?.name}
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
        </div>
      {/if}

      <CatalogDownloadList {downloads} />
    </aside>
  </div>
</div>

{#if openedProject}
  <CatalogProjectPage onCopy={e => openedProject && copyLink(e, openedProject)} project={openedProject} reference={{ source, projectId: openedProject.projectId }}
    typeLabel={PROJECT_TABS.find(([pt]) => pt === projectType)?.[1] ?? ''}
    destination={projectType === 'modpack' ? 'Новый профиль' : target ? `${targetKind === 'server' ? 'Сервер' : 'Профиль'}: ${target.name}` : ''}
    {installHint} onBack={backToResults} {onToast}>
    {@render projectActions(openedProject)}
  </CatalogProjectPage>
{/if}

{#if pickedProject}
  <Modal label={pickedProject.title} onClose={() => (pickedProject = null)}>
      <h2>{pickedProject.title}</h2>
      <div class="sub">
        {projectType === 'modpack' ? 'Выберите версию сборки для нового профиля' : `Установка ${targetKind === 'server' ? 'на сервер' : 'в профиль'}: ${target?.name ?? 'цель не выбрана'}`}
      </div>

      {#if loadingVersions}
        <div class="hint loading-label" role="status" style="padding:16px 0"><span class="spinner" aria-hidden="true"></span>Загрузка списка версий...</div>
      {:else if versionsError}
        <p class="hint" role="alert">Не удалось загрузить версии: {versionsError}</p>
      {:else if versions.length === 0}
        <div class="hint" style="padding:16px 0">Нет подходящих файлов для выбранных фильтров.</div>
      {:else}
        <div class="version-controls">
          <input class="inp" type="search" aria-label="Поиск по версиям" placeholder="Поиск по версии, файлу или Minecraft..." bind:value={versionSearch} />
          {#if availableChannels.length}
            <div class="seg" role="group" aria-label="Канал версий">
              <button type="button" class:active={versionChannel === 'all'} aria-pressed={versionChannel === 'all'} onclick={() => (versionChannel = 'all')}>Все</button>
              {#each availableChannels as channel (channel)}
                <button type="button" class:active={versionChannel === channel} aria-pressed={versionChannel === channel}
                  onclick={() => (versionChannel = channel)}>{VERSION_CHANNEL_LABELS[channel] ?? channel}</button>
              {/each}
            </div>
          {/if}
        </div>
        {#if filteredVersions.length === 0}
          <div class="hint" style="padding:16px 0">Нет версий под выбранный поиск или канал. Измените условия.</div>
        {:else}
          <div class="version-list">
            {#each filteredVersions as v (v.id)}
              <div class="inst-item">
                <div style="min-width:0">
                  <div class="nm">{v.versionNumber} — {v.name}</div>
                  <div class="sz">{versionCompatibility(v)}</div>
                  <div class="sz version-meta">
                    {#if v.versionType}<span class="version-channel">{VERSION_CHANNEL_LABELS[v.versionType] ?? v.versionType}</span>{/if}
                    {#if versionDate(v)}<span>{versionDate(v)}</span>{/if}
                    {#if dependencyCount(v, 'required') > 0}
                      <span data-tip={requiredDependencyHint(v)}>Обязательных зависимостей: {dependencyCount(v, 'required')} (установятся автоматически)</span>
                    {/if}
                    {#if dependencyCount(v, 'incompatible') > 0}
                      <span style="color:var(--semantic-danger)">Несовместимых: {dependencyCount(v, 'incompatible')}</span>
                    {/if}
                  </div>
                </div>
                <button
                  type="button"
                  class="btn-primary"
                  style="height:30px;font-size:11px;padding:0 11px;margin-left:auto"
                  disabled={Boolean(downloads.pending(source, pickedProject.projectId, targetKey, projectType === 'modpack' ? pickedProject.slug : undefined)) || Boolean(installHint)}
                  data-tip={installHint || undefined}
                  onclick={() => pickedProject && quickInstall(pickedProject, v)}
                >
                  Выбрать
                </button>
              </div>
            {/each}
          </div>
        {/if}
      {/if}

      {#if installHint}<p class="hint">{installHint}</p>{/if}
      <div class="modal-actions">
        <button type="button" class="btn-secondary" onclick={() => (pickedProject = null)}>
          Закрыть
        </button>
      </div>
  </Modal>
{/if}
{/if}

<style>
  .repair-context { display:flex; align-items:center; justify-content:space-between; gap:8px; flex-wrap:wrap; padding-bottom:10px; overflow-wrap:anywhere; }
  .catalog-view[hidden] { display: none; }
  .project-action { height: 30px; font-size: 11.5px; }
  .project-action.installed { color: var(--semantic-success); }
  .delete-project { width: 30px; height: 30px; padding: 0; display: inline-flex; align-items: center; justify-content: center; border: 1px solid var(--border-subtle); border-radius: 8px; background: var(--bg-elevated); color: var(--text-secondary); cursor: pointer; }
  .delete-project:hover, .delete-project.armed { color: #ff7474; border-color: #ff7474; }
  .delete-project.armed { background: #ff747426; }
  .delete-project:disabled { opacity: .45; cursor: not-allowed; }
  .catalog-menu-row { display: flex; align-items: flex-start; flex-wrap: wrap; gap: 8px; margin-bottom: 8px; }
  .catalog-menu { position: relative; display: inline-block; vertical-align: top; max-width: 100%; }
  .menu-summary { display: inline-flex; width: 194px; max-width: 100%; align-items: center; justify-content: space-between; gap: 8px; cursor: pointer; list-style: none; }
  .menu-summary span:first-child { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .menu-summary-side { display: inline-flex; align-items: center; gap: 5px; flex: none; }
  .filter-count { display: inline-grid; place-items: center; min-width: 17px; height: 17px; padding: 0 4px; border-radius: 99px; background: var(--bg-elevated); color: var(--accent-primary); font-family: var(--font-sans); font-size: 10px; font-weight: 800; line-height: 1; }
  .menu-summary::-webkit-details-marker { display: none; }
  .catalog-menu-content, .search-filters {
    position: absolute; z-index: 20; top: calc(100% + 4px); left: 0; width: 194px;
    max-width: calc(100vw - 24px); max-height: min(65vh, 420px); overflow-y: auto;
    box-sizing: border-box; padding: 7px; border: 1px solid var(--border-subtle);
    border-radius: 10px; background: var(--bg-surface); box-shadow: 0 8px 24px #0008;
    animation: menu-open 160ms ease-out;
  }
  @keyframes menu-open { from { opacity: 0; transform: translateY(-6px); } to { opacity: 1; transform: translateY(0); } }
  .catalog-menu-content { display: grid; gap: 5px; }
  .category-content { display: block; height: min(65vh, 420px); overflow: hidden; }
  .menu-label { color: var(--text-secondary); font-size: 11px; font-weight: 700; }
  .type-choices { display: grid; gap: 2px; }
  .type-choices button { text-align: left; }
  .filter-menu { margin: 0; }
  .filter-menu .menu-summary { width: auto; min-width: 194px; }
  .filter-menu .search-filters { left: 0; right: auto; width: 100%; min-width: 194px; }
  .search-filters { display: grid; gap: 6px; }
  .search-filters button { width: 100%; min-width: 0; }
  .catalog-search, .query-row { display: flex; align-items: center; gap: 8px; }
  .catalog-search { flex-wrap: wrap; }
  .query-row { flex: 1 1 250px; min-width: 0; }
  .query-row input { flex: 1; min-width: 0; }
  @media (max-width: 480px) { .query-row { flex-basis: 100%; } }
  .catalog-layout.with-toolbar { grid-template-rows: auto minmax(0, 1fr); }
  .with-toolbar > aside { grid-column: -2 / -1; grid-row: 1 / 3; }
  .catalog-grid { container-type: inline-size; }
  .version-controls { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin: 10px 0 6px; }
  .version-controls input { flex: 1 1 220px; min-width: 0; }
  .version-list { max-height: min(320px, 38vh); overflow-y: auto; }
  .version-meta { display: flex; flex-wrap: wrap; gap: 4px 8px; margin-top: 3px; }
  .version-channel { color: var(--accent-primary); font-weight: 700; }
  .catalog-grid.rows { grid-template-columns: minmax(0, 1fr); gap: 7px; }
</style>
