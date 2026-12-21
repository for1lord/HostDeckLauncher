<script lang="ts">
  import { untrack } from 'svelte';
  import Modal from './Modal.svelte';
  import { api } from '../lib/api';
  import type {
    Instance,
    LoaderKind,
    LoaderVersionItem,
    McVersionItem,
    ServerEntry,
  } from '../lib/types';

  interface Props {
    mode: 'instance' | 'server' | null;
    instances?: Instance[];
    defaultRamMb: number;
    onClose: () => void;
    onCreatedInstance: (inst: Instance) => void;
    onCreatedServer: (srv: ServerEntry) => void;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let {
    mode,
    instances = [],
    defaultRamMb,
    onClose,
    onCreatedInstance,
    onCreatedServer,
    onToast,
  }: Props = $props();

  let mcVersions = $state<McVersionItem[]>([]);
  let showSnapshots = $state(false);
  let mcQuery = $state('');
  let loadingMc = $state(false);
  let busy = $state(false);

  // New Instance form
  let instName = $state('');
  let instMc = $state('1.21.4');
  let instLoader = $state<LoaderKind>('fabric');
  let loaderVersions = $state<LoaderVersionItem[]>([]);
  let loadingLoaders = $state(false);
  let instLoaderVer = $state<string>('');
  let instRam = $state(4096);
  let instTemplateId = $state('');

  // New Server form
  let srvName = $state('Мой сервер HostDeck');
  let srvCore = $state('paper');
  let srvMc = $state('1.21.4');
  let srvPort = $state<number>(25565);
  let srvRamGb = $state<number>(4);
  let srvVersions = $state<string[]>([]);
  let loadingSrvVersions = $state(false);
  let srvVersionsFailed = $state(false);
  let srvVerReq = 0;

  $effect(() => {
    instRam = defaultRamMb;
  });

  $effect(() => {
    const m = mode;
    if (m) {
      untrack(() => {
        mcQuery = '';
        if (mcVersions.length === 0) {
          loadMcVersions();
        }
      });
    }
  });

  $effect(() => {
    const core = srvCore;
    const m = mode;
    if (m === 'server') {
      untrack(() => loadSrvVersions(core));
    }
  });

  $effect(() => {
    if (mode !== 'instance') return;
    const loader = instLoader, mc = instMc;
    loaderVersions = [];
    instLoaderVer = '';
    loadingLoaders = loader !== 'vanilla';
    if (loader === 'vanilla') return;
    let current = true;
    api.listLoaderVersions(loader, mc).then((list) => {
      if (current) {
        loaderVersions = list;
        instLoaderVer = list[0]?.version ?? '';
      }
    }).catch(() => {}).finally(() => { if (current) loadingLoaders = false; });
    return () => { current = false; };
  });

  // Every release of the manifest (newest first) - nothing is cut off.
  let releaseList = $derived(
    mcVersions.filter((v) => (showSnapshots ? true : v.kind === 'release'))
  );

  let filteredMc = $derived.by(() => {
    const q = mcQuery.trim().toLowerCase();
    const list = q ? releaseList.filter((v) => v.id.toLowerCase().includes(q)) : releaseList;
    // keep the selected version visible even when the filter hides it
    const cur = releaseList.find((v) => v.id === instMc);
    return cur && !list.some((v) => v.id === cur.id) ? [cur, ...list] : list;
  });

  // Versions the chosen server core actually has builds for; plain releases as a fallback.
  let srvVersionOptions = $derived(
    srvVersions.length > 0 ? srvVersions : releaseList.map((v) => v.id)
  );

  async function loadMcVersions() {
    loadingMc = true;
    try {
      mcVersions = await api.listMcVersions(false);
      const releases = mcVersions.filter((v) => v.kind === 'release');
      if (releases.length > 0 && !releases.some((v) => v.id === instMc)) {
        instMc = releases[0].id;
      }
    } catch {
      mcVersions = [{ id: '1.21.4', kind: 'release', url: '', releaseTime: '' }];
    } finally {
      loadingMc = false;
    }
  }

  async function loadSrvVersions(core: string) {
    const req = ++srvVerReq;
    loadingSrvVersions = true;
    srvVersionsFailed = false;
    try {
      const list = await api.listServerVersions(core);
      if (req !== srvVerReq) return;
      srvVersions = list;
      if (list.length > 0 && !list.includes(srvMc)) {
        srvMc = list[0];
      }
    } catch {
      if (req !== srvVerReq) return;
      srvVersions = [];
      srvVersionsFailed = true;
    } finally {
      if (req === srvVerReq) loadingSrvVersions = false;
    }
  }

  async function submitInstance(e: SubmitEvent) {
    e.preventDefault();
    if (busy || loadingMc || loadingLoaders) return;
    busy = true;
    try {
      const created = await api.createInstance({
        name: instName.trim() || `${instLoader} ${instMc}`,
        mcVersion: instMc,
        loader: instLoader,
        loaderVersion: instLoaderVer || null,
        ramMb: instRam,
        templateSourceId: instTemplateId || null,
      });
      onCreatedInstance(created);
      onClose();
      onToast(`Профиль "${created.name}" создан`, 'ok');
    } catch (err) {
      onToast(String(err), 'err');
    } finally {
      busy = false;
    }
  }

  async function submitServer(e: SubmitEvent) {
    e.preventDefault();
    if (busy || loadingSrvVersions) return;
    busy = true;
    try {
      const created = await api.createServer(
        srvName.trim() || `HostDeck ${srvMc}`,
        srvCore,
        srvMc,
        srvPort,
        srvRamGb
      );
      onCreatedServer(created);
      onClose();
      onToast(`Сервер "${created.name}" создан (порт ${created.port})`, 'ok');
    } catch (err) {
      onToast(String(err), 'err');
    } finally {
      busy = false;
    }
  }
</script>

{#if mode === 'instance'}
  <Modal label="Новый профиль Minecraft" onClose={() => !busy && onClose()}>
    <form onsubmit={submitInstance}>
      <h2>Новый профиль Minecraft</h2>
      <div class="sub">Выберите версию игры и загрузчик модов</div>

      <div class="field">
        <label for="newInstNm">Название</label>
        <input id="newInstNm" class="inp" placeholder="Например: Выживание 1.21.4 Fabric" bind:value={instName} />
      </div>

      <div class="field">
        <label for="newInstLdr">Загрузчик (Loader)</label>
        <div id="newInstLdr" class="seg">
          {#each ['vanilla', 'fabric', 'quilt', 'neoforge', 'forge'] as l}
            <button type="button" class:active={instLoader === l} onclick={() => (instLoader = l as LoaderKind)}>
              {l}
            </button>
          {/each}
        </div>
      </div>

      <div class="row2">
        <div class="field">
          <div style="display:flex;justify-content:space-between;gap:6px">
            <label for="newInstMc">Версия Minecraft</label>
            <label style="display:inline-flex;gap:4px;font-weight:600;cursor:pointer">
              <input type="checkbox" bind:checked={showSnapshots}
                onchange={(e) => {
                  if (!e.currentTarget.checked && !mcVersions.some((v) => v.id === instMc && v.kind === 'release')) {
                    instMc = mcVersions.find((v) => v.kind === 'release')?.id ?? '1.21.4';
                  }
                }} />
              <span>снапшоты</span>
            </label>
          </div>
          <select id="newInstMc" class="inp mono" bind:value={instMc}>
            {#if loadingMc}
              <option value={instMc}>{instMc} (загрузка...)</option>
            {:else}
              {#each filteredMc as v}
                <option value={v.id}>{v.id}</option>
              {/each}
            {/if}
          </select>
          <input
            class="inp mono"
            style="margin-top:6px"
            placeholder="Поиск версии (1.20.1, 1.16.5…)"
            bind:value={mcQuery}
          />
          <div class="hint" style="margin-top:4px">
            Показано {filteredMc.length} из {releaseList.length} {showSnapshots ? 'версий' : 'релизов'}
          </div>
        </div>

        <div class="field">
          <label for="newInstLver">Версия {instLoader}</label>
          <select id="newInstLver" class="inp mono" disabled={instLoader === 'vanilla' || loadingLoaders} bind:value={instLoaderVer}>
            {#if instLoader === 'vanilla'}
              <option value="">Vanilla</option>
            {:else if loadingLoaders}
              <option value="">Загрузка...</option>
            {:else if loaderVersions.length === 0}
              <option value="">Авто (последняя)</option>
            {:else}
              {#each loaderVersions as lv}
                <option value={lv.version}>{lv.version}{lv.stable ? '' : ' (beta)'}</option>
              {/each}
            {/if}
          </select>
        </div>
      </div>

      <div class="field">
        <label for="newInstRam">
          <span>Память (RAM)</span>
          <span class="val tnum">{instRam} MB</span>
        </label>
        <input id="newInstRam" type="range" min="1024" max="16384" step="512" bind:value={instRam} />
      </div>

      {#if instances.length > 0}
        <div class="field">
          <label for="newInstTpl">Перенести options.txt и servers.dat из (опц.)</label>
          <select id="newInstTpl" class="inp" bind:value={instTemplateId}>
            <option value="">Чистый профиль (не переносить)</option>
            {#each instances as existing}
              <option value={existing.id}>{existing.name} ({existing.mcVersion})</option>
            {/each}
          </select>
        </div>
      {/if}

      <div class="modal-actions">
        <button type="button" class="btn-secondary" disabled={busy} onclick={onClose}>Отмена</button>
        <button type="submit" class="btn-primary" disabled={busy || loadingMc || loadingLoaders} aria-busy={busy}>
          {busy ? 'Создание...' : 'Создать профиль'}
        </button>
      </div>
    </form>
  </Modal>
{:else if mode === 'server'}
  <Modal label="Новый встроенный сервер" onClose={() => !busy && onClose()}>
    <form onsubmit={submitServer}>
      <h2>Новый встроенный сервер</h2>
      <div class="sub">Сервер запустится локально с управлением CPU Job Object и консолью</div>

      <div class="field">
        <label for="newSrvNm">Название</label>
        <input id="newSrvNm" class="inp" bind:value={srvName} />
      </div>

      <div class="field">
        <label for="newSrvCore">Ядро</label>
        <div id="newSrvCore" class="seg">
          {#each ['paper', 'purpur', 'vanilla', 'fabric', 'neoforge', 'forge'] as c}
            <button type="button" class:active={srvCore === c} onclick={() => (srvCore = c)}>
              {c}
            </button>
          {/each}
        </div>
      </div>

      <div class="row2">
        <div class="field">
          <label for="newSrvMc">Версия MC</label>
          <select id="newSrvMc" class="inp mono" bind:value={srvMc} disabled={loadingSrvVersions}>
            {#if loadingSrvVersions}
              <option value={srvMc}>{srvMc} (загрузка...)</option>
            {:else}
              {#if !srvVersionOptions.includes(srvMc)}
                <option value={srvMc}>{srvMc}</option>
              {/if}
              {#each srvVersionOptions as v}
                <option value={v}>{v}</option>
              {/each}
            {/if}
          </select>
          {#if srvVersionsFailed}
            <div class="hint" style="margin-top:4px">
              Не удалось получить список версий для {srvCore} — показан общий список релизов.
            </div>
          {:else if !loadingSrvVersions}
            <div class="hint" style="margin-top:4px">
              Версии, для которых есть сборки {srvCore}: {srvVersionOptions.length}
            </div>
          {/if}
        </div>
        <div class="field">
          <label for="newSrvPort">Порт</label>
          <input id="newSrvPort" class="inp mono" type="number" min="1024" max="65535" bind:value={srvPort} />
        </div>
      </div>

      <div class="field">
        <label for="newSrvRam">
          <span>Память сервера</span>
          <span class="val tnum">{srvRamGb} GB</span>
        </label>
        <input id="newSrvRam" type="range" min="1" max="24" step="0.5" bind:value={srvRamGb} />
      </div>

      <div class="modal-actions">
        <button type="button" class="btn-secondary" disabled={busy} onclick={onClose}>Отмена</button>
        <button type="submit" class="btn-primary" disabled={busy || loadingSrvVersions} aria-busy={busy}>
          {busy ? 'Создание...' : 'Создать сервер'}
        </button>
      </div>
    </form>
  </Modal>
{/if}
