<script lang="ts">
  import type { RepairActions } from '../lib/missingMods';
  import { serverStatusLabel } from '../lib/serverStatus';
  import { tick } from 'svelte';
  import { api } from '../lib/api';
  import type { ServerEntry } from '../lib/types';
  import MissingModHelp from './MissingModHelp.svelte';
  import CrashBanner from './CrashBanner.svelte';
  import ServerCommandLine from './ServerCommandLine.svelte';
  import { hasPaperCommands } from '../lib/serverCommands';

  interface Props {
    repairActions: RepairActions;
    server: ServerEntry;
    core: string;
    logs: string;
    onClearLogs: () => void;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let { repairActions, server, core, logs, onClearLogs, onToast }: Props = $props();

  let searchQuery = $state('');
  let levelFilter = $state<'all' | 'warn' | 'players'>('all');
  let autoScroll = $state(true);
  let bodyEl = $state<HTMLDivElement | null>(null);
  let commandLine: ServerCommandLine;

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
      <button type="button" class="btn-secondary mini" onclick={onClearLogs}>Очистить</button>
    </div>
  </div>

  <div class="console-quick-row">
    <span class="hint" style="font-weight:700">Быстрые команды:</span>
    {#each [
      ['list', 'Список игроков онлайн'],
      ...(hasPaperCommands(core) ? [['tps', 'Проверить TPS сервера']] : []),
      ['save-all', 'Сохранить мир на диск'],
      ['time set day', 'Установить день'],
      ['time set night', 'Установить ночь'],
      ['weather clear', 'Ясная погода'],
      ['gamerule keepInventory true', 'Сохранять инвентарь при смерти'],
      ['whitelist list', 'Показать белый список'],
    ] as [qcmd, qtip]}
      <button
        type="button"
        class="btn-secondary mini"
        style="height:26px;padding:0 8px;font-size:11px"
        disabled={server.status !== 'running'}
        data-tip={qtip}
        onclick={() => sendCmd(qcmd)}
      >
        {qcmd}
      </button>
    {/each}

    {#each [
      ['op ', 'Выдать права оператора: введите ник'],
      ['whitelist add ', 'Добавить игрока в белый список'],
      ['kick ', 'Кикнуть игрока с сервера'],
      ['say ', 'Отправить сообщение от имени сервера'],
    ] as [pref, ptip]}
      <button
        type="button"
        class="btn-secondary mini"
        style="height:26px;padding:0 8px;font-size:11px;border-style:dashed"
        data-tip={ptip}
        disabled={server.status !== 'running'}
        onclick={() => commandLine.prefill(pref)}
      >
        {pref.trim()} …
      </button>
    {/each}
  </div>

  <div style="padding:8px 14px;border-bottom:1px solid var(--border-subtle);background:var(--bg-surface)">
    <CrashBanner kind="server" targetId={String(server.id)} loader={core} mcVersion={server.mcVersion} stopped={server.status === 'stopped'} {logs} {onToast} />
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

  <ServerCommandLine bind:this={commandLine} running={server.status === 'running'} {core} onSend={sendCmd} />
</div>
