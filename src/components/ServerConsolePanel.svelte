<script lang="ts">
  import type { RepairActions } from '../lib/missingMods';
  import { serverStatusLabel } from '../lib/serverStatus';
  import { tick, onDestroy } from 'svelte';
  import { api } from '../lib/api';
  import type { ServerEntry } from '../lib/types';
  import MissingModHelp from './MissingModHelp.svelte';
  import CrashBanner from './CrashBanner.svelte';
  import ServerCommandLine from './ServerCommandLine.svelte';
  import { refreshServerHelp } from '../lib/serverHelp';
  import type { CommandWord } from '../lib/serverCommands';

  interface Props {
    repairActions: RepairActions;
    server: ServerEntry;
    core: string;
    logs: string;
    onClearLogs: () => void;
    discovered: CommandWord[];
    onDiscovered: (serverId: number, commands: CommandWord[]) => void;
    onQuickChanged: (serverId: number, commands: string[]) => void;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let { repairActions, server, core, logs, onClearLogs, onToast, discovered, onDiscovered, onQuickChanged }: Props = $props();

  let searchQuery = $state('');
  let levelFilter = $state<'all' | 'warn' | 'players'>('all');
  let autoScroll = $state(true);
  let bodyEl = $state<HTMLDivElement | null>(null);
  let commandLine: ServerCommandLine;

  let quickInput = $state('');
  let quickBusy = $state(false);
  let helpBusy = $state(false);
  let helpAbort: AbortController | null = null;
  let disposed = false;
  onDestroy(() => { disposed = true; helpAbort?.abort(); });
  $effect(() => { if (server.status !== 'running') helpAbort?.abort(); });

  async function updateHelp() {
    if (helpBusy || server.status !== 'running') return;
    const id = server.id;
    const controller = new AbortController();
    helpAbort = controller; helpBusy = true;
    try {
      const result = await refreshServerHelp(id, api.sendServerCommand, controller.signal);
      if (disposed || controller.signal.aborted) return;
      onDiscovered(id, result.commands);
      onToast(`Обновлено команд: ${result.commands.length}${result.partial ? ' (не все страницы получены)' : ''}. Справка сервера может быть неполной.`, 'info');
    } catch (e) { if (!disposed && !controller.signal.aborted) onToast(String(e), 'err'); }
    finally { if (helpAbort === controller) { helpAbort = null; helpBusy = false; } }
  }

  async function saveQuick(commands: string[]) {
    if (quickBusy) return false;
    quickBusy = true;
    const id = server.id;
    try {
      const updated = await api.setServerQuickCommands(id, commands);
      onQuickChanged(id, updated.quickCommands ?? []);
      return true;
    } catch (e) { if (!disposed) onToast(String(e), 'err'); return false; }
    finally { quickBusy = false; }
  }
  async function addQuick() {
    const value = quickInput.trim();
    if (!value || /[\x00-\x1f\x7f]/.test(value) || new TextEncoder().encode(value).length > 256) {
      onToast('Введите команду без переносов строки, длиной до 256 байт', 'err'); return;
    }
    if ((server.quickCommands ?? []).includes(value)) { onToast('Такая команда уже добавлена', 'err'); return; }
    if (await saveQuick([...(server.quickCommands ?? []), value])) quickInput = '';
  }

  let rawLines = $derived(logs ? logs.split('\n') : []);

  let filteredLines = $derived.by(() => {
    const q = searchQuery.trim().toLowerCase();
    return rawLines.filter((line) => {
      if (levelFilter === 'warn') {
        const up = line.toUpperCase();
        if (!up.includes('WARN') && !up.includes('ERROR') && !up.includes('EXCEPTION') && !up.includes('FATAL')) {
          return false;
        }
      } else if (levelFilter === 'players') {
        const low = line.toLowerCase();
        if (
          !low.includes('joined the game') &&
          !low.includes('left the game') &&
          !low.includes('logged in') &&
          !low.includes('lost connection') &&
          !low.includes('<') &&
          !low.includes('[server]') &&
          !low.includes('players online')
        ) {
          return false;
        }
      }
      if (q && !line.toLowerCase().includes(q)) return false;
      return true;
    });
  });

  $effect(() => {
    void logs;
    void levelFilter;
    if (autoScroll && bodyEl) {
      tick().then(() => {
        if (bodyEl) bodyEl.scrollTop = bodyEl.scrollHeight;
      });
    }
  });

  function classifyLine(line: string): string {
    const up = line.toUpperCase();
    if (up.includes('ERROR') || up.includes('EXCEPTION') || up.includes('FATAL')) return 'err';
    if (up.includes('WARN')) return 'warn';
    if (line.includes('Done (') || line.includes('joined the game')) return 'ok';
    return '';
  }

  async function sendCmd(command: string): Promise<boolean> {
    if (server.status !== 'running') return false;
    try {
      await api.sendServerCommand(server.id, command);
      return true;
    } catch (e) {
      onToast(String(e), 'err');
      return false;
    }
  }

  async function copyLogs() {
    const text = filteredLines.join('\n');
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      onToast('Лог консоли скопирован в буфер обмена', 'ok');
    } catch {
      onToast('Не удалось скопировать лог', 'err');
    }
  }

  async function saveLogs() {
    const text = filteredLines.join('\n');
    if (!text) return;
    try {
      const path = await api.saveTextFile(`hostdeck-server-${server.id}-latest.log`, text);
      if (path) onToast(`Лог сохранён: ${path}`, 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function openCrashFolder() {
    try {
      await api.openCrashReports('server', String(server.id));
    } catch (e) {
      onToast(String(e), 'err');
    }
  }
</script>

<div class="console-full-card">
  <div class="console-toolbar">
    <div style="display:flex;align-items:center;gap:10px;flex-wrap:wrap">
      <span
        class="badge"
        class:on={server.status === 'running'}
        class:warn={server.status === 'starting' || server.status === 'stopping'}
        class:off={server.status === 'stopped'}
      >
        {serverStatusLabel[server.status]}
      </span>
      <span class="hint mono">
        CPU {server.cpu.toFixed(1)}% • RAM {server.ramUseGb.toFixed(2)}/{server.ramGb} GB • строк: {filteredLines.length}
      </span>
    </div>

    <div style="display:flex;align-items:center;gap:7px;flex-wrap:wrap">
      <input
        class="inp"
        style="width:190px;height:30px;padding:4px 9px;font-size:11.5px"
        placeholder="Поиск по консоли..."
        bind:value={searchQuery}
      />

      <div class="seg" style="padding:2px">
        <button type="button" class:active={levelFilter === 'all'} onclick={() => (levelFilter = 'all')}>
          Все
        </button>
        <button type="button" class:active={levelFilter === 'warn'} onclick={() => (levelFilter = 'warn')}>
          Ошибки / Warn
        </button>
        <button type="button" class:active={levelFilter === 'players'} onclick={() => (levelFilter = 'players')}>
          Игроки
        </button>
      </div>

      <label style="display:inline-flex;align-items:center;gap:5px;font-size:11px;color:var(--text-secondary);cursor:pointer">
        <input type="checkbox" bind:checked={autoScroll} />
        <span>Автоскролл</span>
      </label>

      <button type="button" class="btn-secondary mini" onclick={copyLogs}>Копировать</button>
      <button type="button" class="btn-secondary mini" onclick={() => void saveLogs()}>Сохранить</button>
      <button type="button" class="btn-secondary mini" onclick={() => void openCrashFolder()}>Папка крашей</button>
      <button type="button" class="btn-secondary mini" onclick={onClearLogs}>Очистить</button>
    </div>
  </div>

  <div class="console-quick-row">
    <button type="button" class="btn-secondary mini" disabled={helpBusy || server.status !== 'running'} onclick={updateHelp}
      data-tip="Запрашивает help и страницы справки; список может быть неполным" aria-busy={helpBusy}>
      {helpBusy ? 'Получение команд…' : 'Обновить список команд'}
    </button>
    {#each server.quickCommands ?? [] as command (command)}
      <div class="quick-item">
        <button type="button" class="btn-secondary mini" disabled={server.status !== 'running'}
          data-tip="Вставить в консоль без отправки" onclick={() => commandLine.prefill(command)}>{command}</button>
        <button type="button" class="quick-remove" disabled={quickBusy} aria-label={`Удалить быструю команду ${command}`}
          onclick={() => saveQuick((server.quickCommands ?? []).filter(c => c !== command))}>×</button>
      </div>
    {/each}
    <form class="quick-form" onsubmit={(e) => { e.preventDefault(); void addQuick(); }}>
      <input class="inp" aria-label="Новая быстрая команда" placeholder="Команда" bind:value={quickInput} maxlength="256" />
      <button type="submit" class="btn-secondary mini" disabled={quickBusy || !quickInput.trim()}>Добавить</button>
    </form>
  </div>

  <div style="padding:8px 14px;border-bottom:1px solid var(--border-subtle);background:var(--bg-surface)">
    <CrashBanner kind="server" targetId={String(server.id)} {logs} {onToast} />
    <MissingModHelp {logs} {onToast} actions={repairActions} stopped={server.status === 'stopped'}
      target={{ id: server.id, name: server.name, loader: server.core.toLowerCase(), mcVersion: server.mcVersion }} />
  </div>

  <div class="console-body console-body-lg" bind:this={bodyEl}>
    {#if filteredLines.length === 0}
      <span class="hint">
        {logs
          ? 'Нет строк, подходящих под выбранный фильтр.'
          : 'Консоль сервера пуста. Запустите сервер, чтобы видеть вывод в реальном времени.'}
      </span>
    {:else}
      {#each filteredLines as line}
        <div class="log-line {classifyLine(line)}">{line}</div>
      {/each}
    {/if}
  </div>

  <ServerCommandLine bind:this={commandLine} running={server.status === 'running'} {core} {discovered} onSend={sendCmd} />
</div>

<style>
  .quick-item { display:flex; align-items:center; max-width:100%; }
  .quick-item > button:first-child { max-width:220px; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; }
  .quick-remove { border:0; background:none; color:var(--text-muted); cursor:pointer; padding:4px; }
  .quick-form { display:flex; gap:5px; align-items:center; flex-wrap:wrap; }
  .quick-form input { width:160px; height:26px; padding:3px 8px; font-size:11px; }
</style>
