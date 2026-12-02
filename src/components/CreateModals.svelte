<script lang="ts">
  import { untrack } from 'svelte';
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
    defaultRamMb: number;
    onClose: () => void;
    onCreatedInstance: (inst: Instance) => void;
    onCreatedServer: (srv: ServerEntry) => void;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let {
    mode,
    defaultRamMb,
    onClose,
    onCreatedInstance,
    onCreatedServer,
    onToast,
  }: Props = $props();

  let mcVersions = $state<McVersionItem[]>([]);
  let showSnapshots = $state(false);
  let loadingMc = $state(false);
  let busy = $state(false);

  // New Instance form
  let instName = $state('');
  let instMc = $state('1.21.4');
  let instLoader = $state<LoaderKind>('fabric');
  let loaderVersions = $state<LoaderVersionItem[]>([]);
  let instLoaderVer = $state<string>('');
  let instRam = $state(4096);

  // New Server form
  let srvName = $state('Мой сервер HostDeck');
  let srvCore = $state('paper');
  let srvMc = $state('1.21.4');
  let srvPort = $state<number>(25565);
  let srvRamGb = $state<number>(4);

  $effect(() => {
    instRam = defaultRamMb;
  });

  $effect(() => {
    const m = mode;
    if (m && untrack(() => mcVersions.length === 0)) {
      loadMcVersions();
    }
  });

  $effect(() => {
    if (mode === 'instance') {
      loadLoaderVers(instLoader, instMc);
    }
  });

  let filteredMc = $derived(
    mcVersions.filter((v) => (showSnapshots ? true : v.kind === 'release')).slice(0, 60)
  );

  async function loadMcVersions() {
    loadingMc = true;
    try {
      mcVersions = await api.listMcVersions(false);
    } catch {
      mcVersions = [{ id: '1.21.4', kind: 'release', url: '', releaseTime: '' }];
    } finally {
      loadingMc = false;
    }
  }

  async function loadLoaderVers(loader: LoaderKind, mc: string) {
    if (loader === 'vanilla') {
      loaderVersions = [];
      instLoaderVer = '';
      return;
    }
    try {
      loaderVersions = await api.listLoaderVersions(loader, mc);
      instLoaderVer = loaderVersions[0]?.version ?? '';
    } catch {
      loaderVersions = [];
      instLoaderVer = '';
    }
  }

  async function submitInstance(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    try {
      const created = await api.createInstance({
        name: instName.trim() || `${instLoader} ${instMc}`,
        mcVersion: instMc,
        loader: instLoader,
        loaderVersion: instLoaderVer || null,
        ramMb: instRam,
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
  <div class="overlay" role="dialog" aria-modal="true">
    <form class="modal" onsubmit={submitInstance}>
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
          <label for="newInstMc">
            <span>Версия Minecraft</span>
            <label style="display:inline-flex;gap:4px;font-weight:600;cursor:pointer">
              <input type="checkbox" bind:checked={showSnapshots} />
              <span>снапшоты</span>
            </label>
          </label>
          <select id="newInstMc" class="inp mono" bind:value={instMc}>
            {#if loadingMc}
              <option value={instMc}>{instMc} (загрузка...)</option>
            {:else}
              {#each filteredMc as v}
                <option value={v.id}>{v.id}</option>
              {/each}
            {/if}
          </select>
        </div>

        <div class="field">
          <label for="newInstLver">Версия {instLoader}</label>
          <select id="newInstLver" class="inp mono" disabled={instLoader === 'vanilla'} bind:value={instLoaderVer}>
            {#if instLoader === 'vanilla'}
              <option value="">Vanilla</option>
            {:else if loaderVersions.length === 0}
              <option value="">Авто (последняя)</option>
            {:else}
              {#each loaderVersions.slice(0, 30) as lv}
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

      <div class="modal-actions">
        <button type="button" class="btn-secondary" onclick={onClose}>Отмена</button>
        <button type="submit" class="btn-primary" disabled={busy}>
          {busy ? 'Создание...' : 'Создать профиль'}
        </button>
      </div>
    </form>
  </div>
{:else if mode === 'server'}
  <div class="overlay" role="dialog" aria-modal="true">
    <form class="modal" onsubmit={submitServer}>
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
          <input id="newSrvMc" class="inp mono" bind:value={srvMc} />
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
        <button type="button" class="btn-secondary" onclick={onClose}>Отмена</button>
        <button type="submit" class="btn-primary" disabled={busy}>
          {busy ? 'Создание...' : 'Создать сервер'}
        </button>
      </div>
    </form>
  </div>
{/if}
