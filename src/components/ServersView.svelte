<script lang="ts">
  import type { RepairActions } from '../lib/missingMods';
  import { isPluginCore } from '../lib/catalogBrowse';
  import { serverStatusLabel } from '../lib/serverStatus';
  import { untrack } from 'svelte';
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import { detectJvmPresetId, SERVER_JVM_PRESETS } from '../lib/jvmPresets';
  import { autoUpdateModsBeforeLaunch } from '../lib/modUpdater';
  import type {
    InstalledMod,
    NetworkInfo,
    PortProbeResult,
    ServerCoreStatus,
    ServerEntry,
    ServerResources,
    ServerTab,
  } from '../lib/types';
  import NetworkView from './NetworkView.svelte';
  import ServerConsolePanel from './ServerConsolePanel.svelte';
  import ServerPropertiesPanel from './ServerPropertiesPanel.svelte';

  interface Props {
    repairActions: RepairActions;
    contentRevision: number;
    server: ServerEntry | null;
    network: NetworkInfo;
    refreshingNetwork: boolean;
    onRefreshNetwork: () => void;
    autoUpdateMods?: boolean;
    activeTab: ServerTab;
    onSelectTab: (tab: ServerTab) => void;
    wanOpen?: boolean | null;
    onProbeUpdated: (serverId: number, res: PortProbeResult) => void;
    logs: string;
    onClearLogs: () => void;
    onRefreshServer: (srv: ServerEntry) => void;
    installingCore: boolean;
    onInstallCore: (id: number, core: string, mc: string, eula: boolean) => Promise<void>;
    onDeleted: (id: number) => void;
    onOpenCatalogForServer: (projectType: string) => void;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let {
    repairActions,
    contentRevision,
    server,
    network,
    refreshingNetwork,
    onRefreshNetwork,
    autoUpdateMods = false,
    activeTab,
    onSelectTab,
    wanOpen = null,
    onProbeUpdated,
    logs,
    onClearLogs,
    onRefreshServer,
    installingCore,
    onInstallCore,
    onDeleted,
    onOpenCatalogForServer,
    onToast,
  }: Props = $props();

  function resourceDraft({ id, name, ramGb, cpuLimit, jvmArgs }: ServerEntry): ServerResources {
    return { id, name, ramGb, cpuLimit, jvmArgs: jvmArgs ?? '' };
  }

  let draft = $state<ServerResources | null>(null);
  let draftDirty = $state(false);
  let coreChoice = $state('paper');
  let coreMc = $state('1.21.4');
  let coreVersions = $state<string[]>([]);
  let loadingCoreVersions = $state(false);
  let acceptEula = $state(true);
  let coreStatus = $state<ServerCoreStatus | null>(null);
  let inspectError = $state('');
  let inspectRevision = $state(0);
  // A metrics tick replaces the ServerEntry object but not its launch artifact.
  let artifactKey = $derived(server ? JSON.stringify([server.id, server.core, server.mcVersion, server.loaderVersion, server.command]) : '');
  let actualCore = $derived(coreStatus?.state === 'detected' || coreStatus?.state === 'mismatch' ? coreStatus.core : null);
  const coreNames: Record<string, string> = { paper: 'Paper', purpur: 'Purpur', vanilla: 'Vanilla', fabric: 'Fabric', neoforge: 'NeoForge', forge: 'Forge', paperclip: 'Paper / Purpur' };
  let saving = $state(false);
  let toggling = $state(false);
  let restarting = $state(false);
  let backingUp = $state(false);
  let confirmDelete = $state(false);
  let deleteTimer: ReturnType<typeof setTimeout> | null = null;
  let serverMods = $state<InstalledMod[]>([]);
  let cpuHistory = $state<number[]>([]);
  let chartEl = $state<HTMLCanvasElement | null>(null);
  let srvJvmPreset = $state('auto');

  // Bookkeeping that must not trigger the effects below.
  let draftFor: number | null = null;
  let coreSig = '';
  let modsSig = '';
  let modsLoadedAt = 0;
  let modsRequest = 0;
  let coreVerReq = 0;

  let serverContentKind = $derived(
    server && isPluginCore(server.core) ? 'plugin' : 'mod'
  );

  $effect(() => {
    const srv = server;
    if (!srv) {
      untrack(() => {
        draftFor = null;
        draftDirty = false;
        coreSig = '';
        modsSig = '';
        draft = null;
        serverMods = [];
      });
      return;
    }

    const sid = srv.id;
    const savedCore = (srv.core || 'paper').toLowerCase();
    const sig = `${savedCore}|${srv.mcVersion}`;
    const cpuVal = srv.cpu;

    if (sid !== draftFor) {
      draftFor = sid;
      coreSig = sig;
      untrack(() => {
        draft = resourceDraft(srv);
        srvJvmPreset = detectJvmPresetId(srv.jvmArgs, SERVER_JVM_PRESETS);
        draftDirty = false;
        confirmDelete = false;
        cpuHistory = [];
        coreChoice = savedCore;
        coreMc = srv.mcVersion;
      });
    } else {
      if (sig !== coreSig) {
        coreSig = sig;
        untrack(() => {
          coreChoice = savedCore;
          coreMc = srv.mcVersion;
        });
      }
      if (!untrack(() => draftDirty)) {
        untrack(() => {
          draft = resourceDraft(srv);
          srvJvmPreset = detectJvmPresetId(srv.jvmArgs, SERVER_JVM_PRESETS);
        });
      }
    }

    untrack(() => {
      cpuHistory = [...cpuHistory.slice(-49), cpuVal];
    });

    const mSig = `${sid}|${savedCore}|${contentRevision}`;
    const now = Date.now();
    if (mSig !== modsSig || now - modsLoadedAt > 20000) {
      if (mSig !== modsSig) serverMods = [];
      modsSig = mSig;
      modsLoadedAt = now;
      untrack(() => loadServerMods(sid, isPluginCore(savedCore) ? 'plugin' : 'mod'));
    }
  });

  $effect(() => {
    const c = coreChoice;
    untrack(() => loadCoreVersions(c));
  });

  $effect(() => {
    void artifactKey;
    void inspectRevision;
    const id = untrack(() => server?.id);
    let current = true;
    coreStatus = null;
    inspectError = '';
    if (id !== undefined && !installingCore) api.inspectServerCore(id)
      .then((result) => { if (current) coreStatus = result; })
      .catch((err) => { if (current) inspectError = String(err); });
    return () => { current = false; };
  });

  async function loadCoreVersions(core: string) {
    const req = ++coreVerReq;
    loadingCoreVersions = true;
    try {
      const list = await api.listServerVersions(core);
      if (req !== coreVerReq) return;
      // Update the options, not coreMc: switching core must not implicitly upgrade a world.
      coreVersions = list;
    } catch {
      if (req !== coreVerReq) return;
      coreVersions = [];
    } finally {
      if (req === coreVerReq) loadingCoreVersions = false;
    }
  }

  $effect(() => {
    const canvas = chartEl;
    const pts = cpuHistory;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const w = canvas.width;
    const h = canvas.height;
    ctx.clearRect(0, 0, w, h);
    ctx.fillStyle = '#141517';
    ctx.fillRect(0, 0, w, h);

    if (pts.length < 2) return;
    ctx.strokeStyle = '#ffd45c';
    ctx.lineWidth = 1.8;
    ctx.beginPath();
    pts.forEach((v, i) => {
      const x = (i / Math.max(1, pts.length - 1)) * w;
      const y = h - (Math.min(100, Math.max(0, v)) / 100) * (h - 8) - 4;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });
    ctx.stroke();
  });

  async function loadServerMods(serverId: number, kind = serverContentKind) {
    const request = ++modsRequest;
    try {
      const list = await api.listInstalledContent('server', String(serverId), kind);
      if (request === modsRequest && server?.id === serverId && kind === serverContentKind) serverMods = list;
    } catch {
      if (request === modsRequest) serverMods = [];
    }
  }

  async function toggleServerFile(file: string) {
    if (!server) return;
    try {
      await api.toggleContent('server', String(server.id), serverContentKind, file);
      await loadServerMods(server.id, serverContentKind);
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function deleteServerFile(file: string) {
    if (!server) return;
    try {
      await api.deleteContent('server', String(server.id), serverContentKind, file);
      await loadServerMods(server.id, serverContentKind);
      onToast(`Удалён файл ${file}`, 'info');
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  function formatUptime(sec: number): string {
    const m = Math.floor(sec / 60);
    const h = Math.floor(m / 60);
    if (h > 0) return `${h}ч ${m % 60}м`;
    if (m > 0) return `${m}м ${sec % 60}с`;
    return `${sec}с`;
  }

  function coreAllowsStart() {
    if (coreStatus && ['mismatch', 'invalid', 'missing'].includes(coreStatus.state)) {
      onToast('Запуск отменён: проверьте файл запуска в разделе «Обзор и ядро» и нажмите «Установить ядро».', 'err');
      onSelectTab('overview');
      inspectRevision++;
      return false;
    }
    return true;
  }

  async function toggleRun() {
    const srv = server;
    if (!srv || installingCore || toggling || restarting || !['stopped', 'running'].includes(srv.status)) return;
    if (srv.status === 'stopped' && !coreAllowsStart()) return;
    toggling = true;
    try {
      if (srv.status === 'running') {
        await api.stopServer(srv.id);
        onToast('Отправлена команда остановки сервера', 'info');
      } else {
        if (draftDirty) {
          const ok = await saveServer(true);
          if (!ok) return;
        }
        if (autoUpdateMods) {
          await autoUpdateModsBeforeLaunch({
            targetKind: 'server',
            targetId: String(srv.id),
            mcVersion: srv.mcVersion,
            loader: srv.core.toLowerCase(),
            onToast,
          });
        }
        await api.startServer(srv.id);
        onToast(`Сервер ${srv.name} запускается`, 'ok');
      }
    } catch (e) {
      if (server?.id === srv.id) inspectRevision++;
      onToast(String(e), 'err');
    } finally {
      toggling = false;
    }
  }

  async function restartServer() {
    const srv = server;
    if (!srv || installingCore || restarting || toggling || srv.status !== 'running') return;
    if (!coreAllowsStart()) return;
    restarting = true;
    try {
      if (draftDirty) {
        const ok = await saveServer(true);
        if (!ok) return;
      }
      await api.stopServer(srv.id);
      if (autoUpdateMods) {
        await autoUpdateModsBeforeLaunch({
          targetKind: 'server',
          targetId: String(srv.id),
          mcVersion: srv.mcVersion,
          loader: srv.core.toLowerCase(),
          onToast,
        });
      }
      await api.startServer(srv.id);
      onToast(`Сервер ${srv.name} перезапущен`, 'ok');
    } catch (e) {
      if (server?.id === srv.id) inspectRevision++;
      onToast(String(e), 'err');
    } finally {
      restarting = false;
    }
  }

  async function saveServer(silent = false): Promise<boolean> {
    if (!draft || !server) return false;
    saving = true;
    try {
      const updated = await api.updateServerResources({ ...draft });
      if (server?.id === updated.id) {
        draft = resourceDraft(updated);
        draftDirty = false;
      }
      onRefreshServer(updated);
      if (!silent) {
        onToast('Ресурсы сервера и лимиты CPU/RAM применены', 'ok');
      }
      return true;
    } catch (e) {
      onToast(String(e), 'err');
      return false;
    } finally {
      saving = false;
    }
  }

  async function installCore() {
    const id = server?.id;
    if (id === undefined || server?.status !== 'stopped' || installingCore || toggling || restarting) return;
    await onInstallCore(id, coreChoice, coreMc.trim(), acceptEula);
  }

  async function makeBackup() {
    if (!server) return;
    backingUp = true;
    try {
      const resp = await api.backupServer(server.id);
      onRefreshServer(resp.server);
      onToast(`Создан бэкап ${resp.item.file} (${resp.item.sizeMb.toFixed(1)} MB)`, 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      backingUp = false;
    }
  }

  async function removeServer() {
    if (!server) return;
    if (!confirmDelete) {
      confirmDelete = true;
      if (deleteTimer) clearTimeout(deleteTimer);
      deleteTimer = setTimeout(() => {
        confirmDelete = false;
      }, 3000);
      onToast('Нажмите ещё раз, чтобы подтвердить удаление сервера', 'info');
      return;
    }
    confirmDelete = false;
    const id = server.id;
    try {
      await api.deleteServer(id);
      onDeleted(id);
      onToast('Сервер удалён', 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    }
  }
</script>

<svelte:window onfocus={() => inspectRevision++} />

{#snippet coreDetection()}
  <div class="hint core-detection" class:core-warning={coreStatus?.state === 'mismatch' || coreStatus?.state === 'invalid'} aria-live="polite">
    {#if installingCore}Установка ядра…
    {:else if inspectError}Не удалось проверить ядро: {inspectError}
    {:else if !coreStatus}Проверка файла запуска…
    {:else if coreStatus.state === 'detected' || coreStatus.state === 'mismatch'}
      На диске: <b>{coreNames[coreStatus.core.name] ?? coreStatus.core.name}</b>{coreStatus.core.mcVersion ? ` ${coreStatus.core.mcVersion}` : ''}{coreStatus.core.loaderVersion ? ` (загрузчик ${coreStatus.core.loaderVersion})` : ''}.
      {#if coreStatus.state === 'mismatch'}В настройках: {coreNames[server?.core ?? ''] ?? server?.core} {server?.mcVersion}{server?.loaderVersion ? ` (загрузчик ${server.loaderVersion})` : ''}. Для замены нажмите «Установить ядро» в разделе «Обзор и ядро»{server?.status === 'running' ? ', предварительно остановив сервер' : ''}.{/if}
    {:else if coreStatus.state === 'missing'}Ядро ещё не установлено: файл запуска не найден.
    {:else if coreStatus.state === 'invalid'}Файл запуска повреждён. Переустановите ядро.
    {:else}Тип ядра не удалось определить по файлу запуска.{/if}
  </div>
{/snippet}

{#if !server || !draft}
  <div class="empty">
    <h2 style="color:var(--text-primary);font-size:17px;margin-bottom:8px">Нет встроенных серверов</h2>
    <p class="hint" style="max-width:460px;margin:0 auto 16px">
      Поднимите Paper, Purpur, Vanilla, Fabric, NeoForge или Forge сервер прямо в HostDeck Launcher с контролем CPU, RAM и чанков.
    </p>
    <p class="hint">Нажмите «Создать сервер» (+) в списке серверов слева.</p>
  </div>
{:else}
  <div class="srv-tabs-bar">
    <div class="seg" style="flex:1">
      <button type="button" class:active={activeTab === 'overview'} onclick={() => onSelectTab('overview')}>
        Обзор и ядро
      </button>
      <button type="button" class:active={activeTab === 'console'} onclick={() => onSelectTab('console')}>
        Консоль и краши
      </button>
      <button type="button" class:active={activeTab === 'properties'} onclick={() => onSelectTab('properties')}>
        Настройки (properties)
      </button>
      <button type="button" class:active={activeTab === 'mods'} onclick={() => onSelectTab('mods')}>
        {serverContentKind === 'plugin' ? 'Плагины' : 'Моды'} ({serverMods.length}) и бэкапы ({server.backups.items.length})
      </button>
      <button type="button" class:active={activeTab === 'network'} onclick={() => onSelectTab('network')}>
        Сеть и туннели
      </button>
    </div>
  </div>

  {#if activeTab === 'network'}
    <NetworkView {server} {network} {wanOpen} {refreshingNetwork} {onRefreshNetwork} {onProbeUpdated} {onToast} />
  {:else if activeTab === 'console'}
    {#key server.id}
      <ServerConsolePanel {repairActions} {server} core={actualCore?.name ?? server.core} {logs} {onClearLogs} {onToast} />
    {/key}
  {:else if activeTab === 'properties'}
    <ServerPropertiesPanel
      {server}
      {onRefreshServer}
      {onToast}
    />
  {:else if activeTab === 'mods'}
    <div class="inspector">
      <div class="grid2">
        <div class="card">
          <h3>
            <span>{serverContentKind === 'plugin' ? 'Плагины сервера (plugins/)' : 'Моды сервера (mods/)'} ({serverMods.length})</span>
            <div style="display:flex;gap:6px">
              <button
                type="button"
                class="btn-secondary mini"
                onclick={() => loadServerMods(server.id, serverContentKind)}
              >
                {@html ICONS.sync}
                <span>Обновить</span>
              </button>
              <button
                type="button"
                class="btn-primary"
                style="height:30px;padding:0 11px;font-size:11.5px"
                onclick={() => onOpenCatalogForServer(serverContentKind)}
              >
                {@html ICONS.plus}
                <span>Из каталога</span>
              </button>
            </div>
          </h3>

          {#if coreStatus?.state === 'mismatch' || coreStatus?.state === 'invalid'}{@render coreDetection()}{/if}
          <div style="max-height:420px;overflow-y:auto">
            {#if serverMods.length === 0}
              <div class="hint" style="padding:18px 4px">
                {#if serverContentKind === 'plugin'}
                  Папка plugins/ пуста. Выберите плагин кнопкой «Из каталога».
                {:else if server.core.toLowerCase() === 'vanilla'}
                  Vanilla не загружает моды. Для модов выберите совместимое ядро во вкладке «Обзор и ядро».
                {:else}
                  Папка mods/ пуста. Выберите мод в каталоге или синхронизируйте моды связанного профиля из его обзора.
                {/if}
              </div>
            {:else}
              {#each serverMods as m (m.file)}
                <div class="inst-item" class:off={!m.enabled}>
                  <div class="mod-row-ico">
                    {#if m.iconData}
                      <img src={m.iconData} alt="" />
                    {:else}
                      {(m.title || m.file).slice(0, 2).toUpperCase()}
                    {/if}
                  </div>
                  <div style="min-width:0;flex:1">
                    <div class="nm">{m.title || m.file}</div>
                    <div class="sz tnum">{m.file} • {(m.sizeBytes / 1024).toFixed(0)} KB</div>
                  </div>
                  <div class="inst-actions">
                    <button type="button" onclick={() => toggleServerFile(m.file)}>
                      {m.enabled ? 'Выкл' : 'Вкл'}
                    </button>
                    <button type="button" onclick={() => deleteServerFile(m.file)}>Удалить</button>
                  </div>
                </div>
              {/each}
            {/if}
          </div>
        </div>

        <div class="card">
          <h3>
            <span>ZIP-бэкапы сервера ({server.backups.items.length})</span>
            <button type="button" class="btn-secondary mini" disabled={backingUp || installingCore} onclick={makeBackup}>
              {@html ICONS.download}
              <span>{backingUp ? 'Архивация...' : 'Создать бэкап сервера'}</span>
            </button>
          </h3>

          <div class="kv">
            <span>Последний бэкап</span>
            <span>{server.backups.last || '—'}</span>
          </div>
          <div class="kv">
            <span>Общий размер архивов</span>
            <span class="tnum">{server.backups.sizeMb.toFixed(1)} MB</span>
          </div>

          <div style="margin-top:12px;max-height:360px;overflow-y:auto">
            {#if server.backups.items.length === 0}
              <div class="hint" style="padding:14px 0">Архивов бэкапов пока нет.</div>
            {:else}
              {#each server.backups.items as b (b.file)}
                <div class="kv" title={b.mtime ? new Date(b.mtime * 1000).toLocaleString() : b.file}>
                  <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">{b.file}</span>
                  <span class="tnum">{b.sizeMb.toFixed(1)} MB</span>
                </div>
              {/each}
            {/if}
          </div>
        </div>
      </div>
    </div>
  {:else}
    <div class="view-scroll">
      <div class="card">
        <div class="stage-head">
          <div class="stage-head-left">
            <div class="stage-emblem" aria-hidden="true">{@html ICONS.servers}</div>
            <div style="min-width:0">
              <h2 class="stage-title">Состояние сервера</h2>
              <div class="stage-sub">
                {#if actualCore}{coreNames[actualCore.name] ?? actualCore.name} {actualCore.mcVersion ?? ''}{coreStatus?.state === 'mismatch' ? ' (не совпадает с настройками)' : ''}{:else}{coreNames[server.core] ?? server.core} {server.mcVersion}{/if} • порт {server.port} • слотов: {server.maxPlayers}
                {#if server.cpuLimitApplied}
                  • CPU {server.cpuLimitApplied.how}
                {/if}
              </div>
            </div>
          </div>

          <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap">
            {#if server.cpuLimitCheck}
              <span
                class="badge"
                class:on={server.cpuLimitCheck.ok}
                class:bad={!server.cpuLimitCheck.ok}
                data-tip="Проверка системного ограничителя CPU: удерживает сервер в пределах заданного процента нагрузки"
              >
                CPU cap {server.cpuLimitCheck.limit}% {server.cpuLimitCheck.ok ? 'OK' : 'превышен'}
              </span>
            {/if}
            <span
              class="badge"
              class:on={server.status === 'running'}
              class:warn={server.status === 'starting' || server.status === 'stopping'}
              class:off={server.status === 'stopped'}
            >
              {serverStatusLabel[server.status]}
            </span>
          </div>
        </div>

        <div class="stats" style="margin-top:12px">
          <div class="stat">
            <div class="stat-v tnum">{server.cpu.toFixed(1)}%</div>
            <div class="stat-l">CPU (лимит {server.cpuLimit}%)</div>
          </div>
          <div class="stat">
            <div class="stat-v tnum">{server.ramUseGb.toFixed(2)} / {server.ramGb} GB</div>
            <div class="stat-l">Память RAM</div>
          </div>
          <div class="stat">
            <div class="stat-v tnum">{server.diskGb.toFixed(2)} GB</div>
            <div class="stat-l">Размер на диске</div>
          </div>
          <div class="stat">
            <div class="stat-v tnum">{server.status === 'running' ? formatUptime(server.uptimeSec) : '—'}</div>
            <div class="stat-l">{server.pingMs ? `Пинг ${server.pingMs} мс` : 'Аптайм'}</div>
          </div>
        </div>

        <canvas
          bind:this={chartEl}
          width="680"
          height="46"
          style="width:100%;height:46px;margin-top:10px;border-radius:8px;border:1px solid var(--border-subtle)"
        ></canvas>

        <div style="display:flex;gap:8px;flex-wrap:wrap;align-items:center;margin-top:12px">
          <button
            type="button"
            class={server.status === 'running' ? 'btn-danger' : 'btn-primary'}
            disabled={installingCore || toggling || restarting || !['stopped', 'running'].includes(server.status)}
            onclick={toggleRun}
          >
            {@html server.status === 'running' ? ICONS.stop : ICONS.play}
            <span>{server.status === 'running' ? 'Остановить сервер' : 'Запустить сервер'}</span>
          </button>

          {#if server.status === 'running'}
            <button type="button" class="btn-secondary" disabled={installingCore || toggling || restarting} onclick={restartServer}>
              {@html ICONS.sync}
              <span>{restarting ? 'Перезапуск...' : 'Перезапустить'}</span>
            </button>
          {/if}

          <div style="flex:1"></div>

          <button
            type="button"
            class="btn-danger"
            disabled={installingCore}
            onclick={removeServer}
            data-tip={confirmDelete ? 'Нажмите снова для подтверждения удаления' : 'Удалить сервер и его файлы'}
            aria-label="Удалить сервер"
          >
            {@html ICONS.trash}
            {#if confirmDelete}
              <span>Точно удалить?</span>
            {/if}
          </button>
        </div>
      </div>

      <div class="grid2">
        <div class="card" oninput={() => (draftDirty = true)} onchange={() => (draftDirty = true)}>
          <h3>
            <span>Ресурсы JVM и лимиты ОС</span>
            <button
              type="button"
              class="btn-secondary mini"
              style="border-color:var(--accent-primary);color:var(--accent-primary)"
              disabled={saving}
              onclick={() => saveServer()}
            >
              {saving ? '...' : draftDirty ? 'Применить*' : 'Применить'}
            </button>
          </h3>

          <div class="field">
            <label for="srvName">Название сервера</label>
            <input id="srvName" class="inp" bind:value={draft.name} />
          </div>

          <div class="field">
            <label for="srvRam">
              <span>Память JVM (Xmx)</span>
              <span class="val tnum">{draft.ramGb} GB</span>
            </label>
            <div class="slider-row">
              <input id="srvRam" type="range" min="1" max="24" step="0.5" bind:value={draft.ramGb} />
            </div>
          </div>

          <div class="field">
            <label
              for="srvCpu"
              data-tip="Ограничение процессорного времени сервера на уровне ОС — не даёт генерации чанков повесить ПК"
            >
              <span>Лимит CPU (Windows Job / cgroup)</span>
              <span class="val tnum">{draft.cpuLimit}%</span>
            </label>
            <div class="slider-row">
              <input id="srvCpu" type="range" min="15" max="100" step="5" bind:value={draft.cpuLimit} />
            </div>
          </div>

          <div class="field">
            <label for="srvJvmPre">Пресет флагов JVM (GC)</label>
            <select
              id="srvJvmPre"
              class="inp"
              value={srvJvmPreset}
              onchange={(e) => {
                const pid = (e.currentTarget as HTMLSelectElement).value;
                srvJvmPreset = pid;
                const found = SERVER_JVM_PRESETS.find((x) => x.id === pid);
                if (draft && found && pid !== 'custom') {
                  draft.jvmArgs = found.args;
                  draftDirty = true;
                }
              }}
            >
              {#each SERVER_JVM_PRESETS as p}
                <option value={p.id}>{p.label}</option>
              {/each}
            </select>
          </div>

          <div class="field">
            <label for="srvJvmArgs">Аргументы JVM сервера</label>
            <input
              id="srvJvmArgs"
              class="inp mono"
              placeholder="-XX:+UseG1GC ..."
              bind:value={draft.jvmArgs}
              oninput={() => (srvJvmPreset = detectJvmPresetId(draft?.jvmArgs, SERVER_JVM_PRESETS))}
            />
          </div>
        </div>

        <div class="card">
          <h3>Ядро сервера и версия Minecraft</h3>
          {@render coreDetection()}

          <div class="field">
            <label for="coreSel">Выбор ядра</label>
            <div id="coreSel" class="seg">
              {#each [
                ['paper', 'Paper — быстрое оптимизированное ядро для плагинов'],
                ['purpur', 'Purpur — расширенный форк Paper с доп. настройками'],
                ['vanilla', 'Vanilla — официальный сервер Mojang без модов и плагинов'],
                ['fabric', 'Fabric — сервер для Fabric-модов'],
                ['neoforge', 'NeoForge — современный загрузчик крупных модов'],
                ['forge', 'Forge — классический загрузчик для модпаков'],
              ] as [c, ctip]}
                <button type="button" class:active={coreChoice === c} aria-pressed={coreChoice === c} disabled={installingCore} data-tip={ctip} onclick={() => (coreChoice = c)}>
                  {c}
                </button>
              {/each}
            </div>
            <div class="hint" style="margin-top:6px">
              «Установить ядро» заменяет ядро остановленного сервера. Перед сменой ядра или версии Minecraft сделайте <button type="button" class="text-link" onclick={() => onSelectTab('mods')}>резервную копию сервера</button>.
            </div>
          </div>

          <div class="row2" style="align-items:end;margin-bottom:10px">
            <div class="field" style="margin-bottom:0">
              <label for="coreMc">Версия MC</label>
              {#if coreVersions.length > 0}
                <select id="coreMc" class="inp mono" bind:value={coreMc} disabled={installingCore || loadingCoreVersions}>
                  {#if !coreVersions.includes(coreMc)}
                    <option value={coreMc}>{coreMc} (нет в списке)</option>
                  {/if}
                  {#each coreVersions as v}
                    <option value={v}>{v}</option>
                  {/each}
                </select>
              {:else}
                <input
                  id="coreMc"
                  disabled={installingCore}
                  class="inp mono"
                  bind:value={coreMc}
                  placeholder={loadingCoreVersions ? 'Загрузка списка...' : 'Например, 1.21.4'}
                />
              {/if}
            </div>
            <button
              type="button"
              class="btn-secondary"
              disabled={installingCore || backingUp || toggling || restarting || loadingCoreVersions || !coreMc.trim() || server.status !== 'stopped'}
              data-tip={server.status !== 'stopped' ? 'Сначала остановите сервер' : 'Скачивает выбранное ядро и обновляет команду запуска'}
              onclick={installCore}
            >
              {installingCore ? 'Установка...' : 'Установить ядро'}
            </button>
          </div>

          <label style="display:flex;align-items:center;gap:6px;font-size:11.5px;color:var(--text-secondary);cursor:pointer">
            <input type="checkbox" disabled={installingCore} bind:checked={acceptEula} />
            <span>Принять Minecraft EULA (eula=true)</span>
          </label>
        </div>
      </div>
    </div>
  {/if}
{/if}

<style>
  .text-link { padding: 0; border: 0; background: none; color: var(--accent-primary); text-decoration: underline; font: inherit; }
  .core-detection { margin-bottom: 10px; color: var(--text-secondary); overflow-wrap: anywhere; }
  .core-warning { color: var(--accent-primary); }
</style>
