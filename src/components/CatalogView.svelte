<script lang="ts">
  import { untrack } from 'svelte';
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import type { CatalogHit, CatalogVersion, Instance, ServerEntry } from '../lib/types';

  interface Props {
    instances: Instance[];
    servers: ServerEntry[];
    activeInstance: Instance | null;
    initialProjectType?: string;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let {
    instances,
    servers,
    activeInstance,
    initialProjectType = 'mod',
    onToast,
  }: Props = $props();

  let query = $state('');
  let projectType = $state('mod');
  let loaderFilter = $state('fabric');
  let mcFilter = $state('1.21.4');
  let sort = $state('downloads');
  let serverOnly = $state(false);
  let targetKind = $state<'instance' | 'server'>('instance');
  let targetId = $state('');
  let hits = $state<CatalogHit[]>([]);
  let totalHits = $state(0);
  let searching = $state(false);

  // Version modal
  let pickedProject = $state<CatalogHit | null>(null);
  let versions = $state<CatalogVersion[]>([]);
  let loadingVersions = $state(false);
  let installingVer = $state<string | null>(null);

  $effect(() => {
    if (initialProjectType) projectType = initialProjectType;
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

  async function search() {
    searching = true;
    try {
      const resp = await api.searchCatalog({
        query,
        projectType,
        loader: projectType === 'mod' || projectType === 'plugin' ? loaderFilter : null,
        mcVersion: mcFilter.trim() || null,
        sort,
        serverOnly: projectType === 'mod' ? serverOnly : false,
        limit: 24,
      });
      hits = resp.hits;
      totalHits = resp.totalHits;
    } catch (e) {
      onToast(`Ошибка каталога: ${e}`, 'err');
    } finally {
      searching = false;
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
      versions = await api.getCatalogVersions(
        hit.projectId,
        projectType === 'mod' || projectType === 'plugin' ? loaderFilter : null,
        mcFilter.trim() || null
      );
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      loadingVersions = false;
    }
  }

  async function quickInstall(hit: CatalogHit, versionId?: string) {
    if (!targetId) {
      onToast('Сначала выберите инстанс или сервер для установки', 'err');
      return;
    }
    installingVer = versionId || hit.projectId;
    try {
      const pt = hit.projectType || projectType;
      const installedFiles = await api.installCatalogItem({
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
        placeholder="Поиск в Modrinth (Sodium, Iris, Create, Fabric API...)"
        bind:value={query}
      />

      <select
        class="inp"
        style="width:auto"
        bind:value={projectType}
        onchange={() => {
          if (projectType === 'plugin' && !['paper', 'purpur', 'folia', 'spigot', ''].includes(loaderFilter)) {
            loaderFilter = 'paper';
          } else if (projectType === 'mod' && !['fabric', 'neoforge', 'forge', 'quilt', ''].includes(loaderFilter)) {
            loaderFilter = 'fabric';
          }
          search();
        }}
      >
        <option value="mod">Моды</option>
        <option value="plugin">Плагины (Paper/Purpur)</option>
        <option value="modpack">Сборки</option>
        <option value="shader">Шейдеры</option>
        <option value="resourcepack">Ресурспаки</option>
        <option value="datapack">Датапаки</option>
      </select>

      {#if projectType === 'mod'}
        <select class="inp" style="width:auto" bind:value={loaderFilter} onchange={search}>
          <option value="fabric">Fabric</option>
          <option value="neoforge">NeoForge</option>
          <option value="forge">Forge</option>
          <option value="quilt">Quilt</option>
          <option value="">Любой</option>
        </select>
      {:else if projectType === 'plugin'}
        <select class="inp" style="width:auto" bind:value={loaderFilter} onchange={search}>
          <option value="paper">Paper</option>
          <option value="purpur">Purpur</option>
          <option value="folia">Folia</option>
          <option value="spigot">Spigot</option>
          <option value="">Любой</option>
        </select>
      {/if}

      <input class="inp mono" style="width:100px" placeholder="MC 1.21.4" bind:value={mcFilter} />

      <select class="inp" style="width:auto" bind:value={sort} onchange={search}>
        <option value="downloads">Популярные</option>
        <option value="relevance">По релевантности</option>
        <option value="updated">Недавно обновлены</option>
        <option value="newest">Новые</option>
      </select>

      {#if projectType === 'mod'}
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

      <button type="submit" class="btn-primary" disabled={searching}>
        {@html ICONS.search}
        <span>{searching ? 'Поиск...' : 'Найти'}</span>
      </button>
    </form>
  </div>

  <div class="catalog-layout">
    <div class="catalog-grid">
      {#if hits.length === 0 && !searching}
        <div class="empty" style="grid-column:1/-1">
          Ничего не найдено по заданным фильтрам ({projectType} • {mcFilter || 'все версии'}). Нажмите «Найти» или ослабьте фильтр версии.
        </div>
      {:else}
        {#each hits as hit (hit.projectId)}
          <div class="mod-card">
            <div class="mod-top">
              {#if hit.iconUrl}
                <img class="mod-ico" src={hit.iconUrl} alt={hit.title} loading="lazy" />
              {:else}
                <div class="mod-ico-letter">{hit.title.slice(0, 1).toUpperCase()}</div>
              {/if}
              <div style="min-width:0">
                <div class="mod-title">{hit.title}</div>
                <div class="mod-meta">
                  <span>{hit.author}</span>
                  <span class="tnum">{formatCount(hit.downloads)} dl</span>
                </div>
              </div>
            </div>

            <div class="mod-desc">{hit.description}</div>

            <div class="mod-meta">
              <span>server: {hit.serverSide}</span>
              <span>client: {hit.clientSide}</span>
            </div>

            <div style="display:flex;gap:7px;margin-top:auto">
              <button
                type="button"
                class="btn-primary"
                style="height:32px;font-size:11.5px;flex:1"
                disabled={installingVer === hit.projectId}
                onclick={() => quickInstall(hit)}
              >
                {@html ICONS.download}
                <span>{installingVer === hit.projectId ? 'Установка...' : 'Установить'}</span>
              </button>
              <button type="button" class="btn-secondary mini" onclick={() => openVersions(hit)}>
                Версии
              </button>
            </div>
          </div>
        {/each}
      {/if}
    </div>

    <aside class="card" style="display:flex;flex-direction:column;gap:10px">
      <h3>Куда устанавливать</h3>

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

      <div class="kv">
        <span>Найдено в Modrinth</span>
        <span class="tnum">{totalHits}</span>
      </div>
      <div class="kv" data-tip="Библиотечные моды (например Fabric API) скачиваются и проверяются по SHA-1 автоматически">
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
