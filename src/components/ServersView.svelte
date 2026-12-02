<script lang="ts">
  import { untrack } from 'svelte';
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import type { InstalledMod, ServerEntry } from '../lib/types';

  interface Props {
    server: ServerEntry | null;
    lanIp: string;
    logs: string;
    onClearLogs: () => void;
    onRefreshServer: (srv: ServerEntry) => void;
    onDeleted: (id: number) => void;
    onOpenCreateModal: () => void;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let {
    server,
    lanIp,
    logs,
    onClearLogs,
    onRefreshServer,
    onDeleted,
    onOpenCreateModal,
    onToast,
  }: Props = $props();

  let draft = $state<ServerEntry | null>(null);
  let cmdInput = $state('');
  let coreChoice = $state('paper');
  let coreMc = $state('1.21.4');
  let acceptEula = $state(true);
  let installingCore = $state(false);
  let saving = $state(false);
  let backingUp = $state(false);
  let confirmDelete = $state(false);
  let deleteTimer: ReturnType<typeof setTimeout> | null = null;
  let serverMods = $state<InstalledMod[]>([]);
  let cpuHistory = $state<number[]>([]);
  let chartEl = $state<HTMLCanvasElement | null>(null);

  let serverContentKind = $derived(
    server && ['paper', 'purpur'].includes(server.core.toLowerCase()) ? 'plugin' : 'mod'
  );

  $effect(() => {
    if (server) {
      draft = {
        ...server,
        sw: { ...server.sw },
      };
      coreChoice = (server.core || 'paper').toLowerCase();
      coreMc = server.mcVersion;
      const cpuVal = server.cpu;
      const sid = server.id;
      const kind = ['paper', 'purpur'].includes(coreChoice) ? 'plugin' : 'mod';
      untrack(() => {
        cpuHistory = [...cpuHistory.slice(-49), cpuVal];
        loadServerMods(sid, kind);
      });
    } else {
      draft = null;
      serverMods = [];
    }
  });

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
    try {
      serverMods = await api.listInstalledContent('server', String(serverId), kind);
    } catch {
      serverMods = [];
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

  async function toggleRun() {
    if (!server) return;
    try {
      if (server.status === 'running') {
        await api.stopServer(server.id);
        onToast('Отправлена команда остановки stop', 'info');
      } else {
        await api.startServer(server.id);
        onToast(`Сервер ${server.name} запускается`, 'ok');
      }
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function sendCmd(raw?: string) {
    if (!server) return;
    const text = (raw ?? cmdInput).trim();
    if (!text) return;
    try {
      await api.sendServerCommand(server.id, text);
      if (!raw) cmdInput = '';
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function saveServer() {
    if (!draft) return;
    saving = true;
    try {
      const updated = await api.updateServer(draft);
      onRefreshServer(updated);
      onToast('Настройки сервера и CPU лимит применены', 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      saving = false;
    }
  }

  async function installCore() {
    if (!server) return;
    installingCore = true;
    try {
      const updated = await api.installServerCore(server.id, coreChoice, coreMc, null, acceptEula);
      onRefreshServer(updated);
      onToast(`Ядро ${coreChoice} ${coreMc} установлено`, 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      installingCore = false;
    }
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
    try {
      await api.deleteServer(server.id);
      onDeleted(server.id);
      onToast('Сервер удалён', 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function copyAddress() {
    if (!server) return;
    const addr = `${lanIp}:${server.port}`;
    try {
      await navigator.clipboard.writeText(addr);
      onToast(`Скопировано: ${addr}`, 'ok');
    } catch {
      onToast(addr, 'info');
    }
  }

  function toggleProp(key: string) {
    if (!draft) return;
    draft.sw[key] = !draft.sw[key];
  }
</script>

{#if !server || !draft}
  <div class="empty">
    <h2 style="color:var(--text-primary);font-size:17px;margin-bottom:8px">Нет встроенных серверов</h2>
    <p class="hint" style="max-width:460px;margin:0 auto 16px">
      Поднимите Paper, Purpur, Vanilla, Fabric, NeoForge или Forge сервер прямо в HostDeck Launcher с контролем CPU и RAM.
    </p>
    <button type="button" class="btn-primary" onclick={onOpenCreateModal}>
      {@html ICONS.plus}
      <span>Создать выделенный сервер</span>
    </button>
  </div>
{:else}
  <section class="stage">
    <div class="stage-left">
      <div class="stage-head">
        <div class="stage-head-left">
          <div class="stage-emblem">S{server.id}</div>
          <div style="min-width:0">
            <div class="stage-title">{server.name}</div>
            <div class="stage-sub">
              {server.core} {server.mcVersion} • порт {server.port}
              {#if server.cpuLimitApplied}
                • CPU {server.cpuLimitApplied.how}
              {/if}
            </div>
          </div>
        </div>
        <span
          class="badge"
          class:on={server.status === 'running'}
          class:warn={server.status === 'starting' || server.status === 'stopping'}
          class:off={server.status === 'stopped'}
        >
          {server.status === 'running' ? 'Онлайн' : server.status === 'starting' ? 'Запуск' : 'Остановлен'}
        </span>
      </div>

      <div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap">
        <div class="ip-chip">
          <span class="tnum">{lanIp}:{server.port}</span>
          <button type="button" onclick={copyAddress}>Копировать</button>
        </div>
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
      </div>

      <div class="stats">
        <div class="stat">
          <div class="stat-v tnum">{server.cpu.toFixed(1)}%</div>
          <div class="stat-l">CPU (cap {server.cpuLimit}%)</div>
        </div>
        <div class="stat">
          <div class="stat-v tnum">{server.ramUseGb.toFixed(2)} / {server.ramGb} GB</div>
          <div class="stat-l">RAM</div>
        </div>
        <div class="stat">
          <div class="stat-v tnum">{server.diskGb.toFixed(2)} GB</div>
          <div class="stat-l">Диск</div>
        </div>
        <div class="stat">
          <div class="stat-v tnum">{server.status === 'running' ? formatUptime(server.uptimeSec) : '—'}</div>
          <div class="stat-l">{server.pingMs ? `Пинг ${server.pingMs} мс` : 'Аптайм'}</div>
        </div>
      </div>

      <canvas bind:this={chartEl} width="460" height="44" style="width:100%;height:44px;border-radius:8px;border:1px solid var(--border-subtle)"></canvas>

      <div class="stage-actions">
        <button
          type="button"
          class={server.status === 'running' ? 'btn-danger' : 'btn-primary'}
          onclick={toggleRun}
        >
          {@html server.status === 'running' ? ICONS.stop : ICONS.play}
          <span>{server.status === 'running' ? 'Остановить' : 'Запустить сервер'}</span>
        </button>

        <button
          type="button"
          class="btn-secondary"
          disabled={backingUp}
          data-tip="Создаёт ZIP-архив мира и настроек сервера в папке backups/"
          onclick={makeBackup}
        >
          {@html ICONS.download}
          <span>{backingUp ? 'Архивация...' : 'Бэкап ZIP'}</span>
        </button>

        <button
          type="button"
          class="btn-danger"
          onclick={removeServer}
          data-tip={confirmDelete ? 'Нажмите снова для подтверждения удаления' : 'Удалить сервер и его файлы'}
          aria-label="Удалить сервер"
        >
          {@html ICONS.trash}
          {#if confirmDelete}
            <span>Точно?</span>
          {/if}
        </button>
      </div>
    </div>

    <div class="console">
      <div class="console-head">
        <b>Консоль сервера</b>
        <div style="display:flex;gap:6px">
          {#each [
            ['list', 'Показать список игроков онлайн'],
            ['save-all', 'Принудительно сохранить мир на диск'],
            ['tps', 'Проверить тикрейт сервера (норма — 20 TPS)'],
          ] as [qcmd, qtip]}
            <button type="button" class="btn-secondary mini" data-tip={qtip} onclick={() => sendCmd(qcmd)}>
              {qcmd}
            </button>
          {/each}
          <button type="button" class="btn-secondary mini" onclick={onClearLogs}>Очистить</button>
        </div>
      </div>
      <div class="console-body">
        {logs || 'Лог сервера пуст. Нажмите «Запустить сервер»...'}
      </div>
      <form
        class="console-input"
        onsubmit={(e) => {
          e.preventDefault();
          sendCmd();
        }}
      >
        <span>&gt;</span>
        <input placeholder="Команда сервера (say, op, whitelist add ...)" bind:value={cmdInput} />
      </form>
    </div>
  </section>

  <div class="inspector">
    <div class="grid3">
      <div class="card">
        <h3>
          <span>Ресурсы и CPU Job Object</span>
          <button type="button" class="btn-secondary mini" style="border-color:var(--accent-primary);color:var(--accent-primary)" disabled={saving} onclick={saveServer}>
            {saving ? '...' : 'Применить'}
          </button>
        </h3>

        <div class="field">
          <label for="srvName">Название сервера</label>
          <input id="srvName" class="inp" bind:value={draft.name} />
        </div>

        <div class="row2">
          <div class="field">
            <label for="srvPort">Порт</label>
            <input id="srvPort" class="inp mono" type="number" min="1024" max="65535" bind:value={draft.port} />
          </div>
          <div class="field">
            <label for="srvMaxPl">Слоты игроков</label>
            <input id="srvMaxPl" class="inp mono" type="number" min="1" max="500" bind:value={draft.maxPlayers} />
          </div>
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

        <div class="field" data-tip="Ограничение процессорного времени сервера на уровне ОС — не даёт генерации чанков повесить ПК">
          <label for="srvCpu">
            <span>Лимит CPU (Windows Job 8B / cgroup)</span>
            <span class="val tnum">{draft.cpuLimit}%</span>
          </label>
          <div class="slider-row">
            <input id="srvCpu" type="range" min="15" max="100" step="5" bind:value={draft.cpuLimit} />
          </div>
        </div>

        <div class="field" data-tip="Ключ генерации нового мира (оставьте пустым для случайного сида)">
          <label for="srvSeed">Seed мира</label>
          <input id="srvSeed" class="inp mono" placeholder="Случайный" bind:value={draft.seed} />
        </div>
      </div>

      <div class="card">
        <h3>Ядро и server.properties</h3>

        <div class="field">
          <label for="coreSel">Ядро сервера</label>
          <div id="coreSel" class="seg">
            {#each [
              ['paper', 'Paper — быстрое оптимизированное ядро для плагинов'],
              ['purpur', 'Purpur — расширенный форк Paper с доп. настройками'],
              ['vanilla', 'Vanilla — официальный сервер Mojang без модов и плагинов'],
              ['fabric', 'Fabric — сервер для лёгких Fabric-модов'],
              ['neoforge', 'NeoForge — современный загрузчик крупных модов'],
              ['forge', 'Forge — классический загрузчик для модпаков'],
            ] as [c, ctip]}
              <button type="button" class:active={coreChoice === c} data-tip={ctip} onclick={() => (coreChoice = c)}>
                {c}
              </button>
            {/each}
          </div>
        </div>

        <div class="row2" style="align-items:end;margin-bottom:10px">
          <div class="field" style="margin-bottom:0">
            <label for="coreMc">Версия MC</label>
            <input id="coreMc" class="inp mono" bind:value={coreMc} />
          </div>
          <button
            type="button"
            class="btn-secondary"
            disabled={installingCore || server.status !== 'stopped'}
            onclick={installCore}
          >
            {installingCore ? 'Установка...' : 'Установить ядро'}
          </button>
        </div>

        <label style="display:flex;align-items:center;gap:6px;font-size:11.5px;color:var(--text-secondary);margin-bottom:10px;cursor:pointer">
          <input type="checkbox" bind:checked={acceptEula} />
          <span>Принять Minecraft EULA (eula=true)</span>
        </label>

        {#each [
          ['onlineMode', 'Лицензионная проверка (online-mode)', 'Выключите, чтобы друзья с оффлайн-профилей могли зайти на сервер'],
          ['whitelist', 'Белый список (whitelist)', 'Пускает на сервер только ники из списка whitelist.json'],
          ['pvp', 'PvP между игроками', 'Разрешает или запрещает урон игроков друг по другу'],
          ['commandBlocks', 'Командные блоки', 'Разрешает работу Command Blocks в мире'],
          ['flight', 'Разрешить полёт (allow-flight)', 'Отключает автокик за полёт — полезно для модов с джетпаками или при лагах'],
        ] as [key, label, tip]}
          <div class="switch-row" data-tip={tip}>
            <span class="sw-label">{label}</span>
            <button
              type="button"
              aria-label={label}
              class="switch"
              class:on={Boolean(draft.sw[key])}
              onclick={() => toggleProp(key)}
            ></button>
          </div>
        {/each}
      </div>

      <div class="card">
        <h3>Бэкапы ({server.backups.items.length}) и моды ({serverMods.length})</h3>
        <div class="kv">
          <span>Последний бэкап</span>
          <span>{server.backups.last || '—'}</span>
        </div>
        <div class="kv">
          <span>Размер архивов</span>
          <span class="tnum">{server.backups.sizeMb.toFixed(1)} MB</span>
        </div>

        <div style="margin-top:10px;max-height:130px;overflow-y:auto">
          {#each server.backups.items as b (b.file)}
            <div class="kv" title={b.mtime ? new Date(b.mtime * 1000).toLocaleString() : b.file}>
              <span style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">{b.file}</span>
              <span class="tnum">{b.sizeMb.toFixed(1)} MB</span>
            </div>
          {/each}
        </div>

        <h3 style="margin-top:14px">
          {serverContentKind === 'plugin' ? 'Плагины сервера (plugins/)' : 'Моды сервера (mods/)'}
        </h3>
        <div style="max-height:140px;overflow-y:auto">
          {#if serverMods.length === 0}
            <div class="hint">Пусто. Установите через Каталог или синхронизируйте сборку.</div>
          {:else}
            {#each serverMods as m (m.file)}
              <div class="inst-item" class:off={!m.enabled}>
                <div style="min-width:0">
                  <div class="nm">{m.title || m.file}</div>
                  <div class="sz tnum">{(m.sizeBytes / 1024).toFixed(0)} KB</div>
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
    </div>
  </div>
{/if}
