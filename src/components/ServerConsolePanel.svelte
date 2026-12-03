<script lang="ts">
  import { tick } from 'svelte';
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import type { ServerEntry } from '../lib/types';
  import CrashBanner from './CrashBanner.svelte';

  interface Props {
    server: ServerEntry;
    busy: boolean;
    logs: string;
    onClearLogs: () => void;
    onToggleRun: () => void;
    onRestartServer: () => void;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let { server, busy, logs, onClearLogs, onToggleRun, onRestartServer, onToast }: Props = $props();

  let cmdInput = $state('');
  let searchQuery = $state('');
  let levelFilter = $state<'all' | 'warn' | 'players'>('all');
  let autoScroll = $state(true);
  let cmdHistory = $state<string[]>([]);
  let historyIdx = $state(-1);
  let bodyEl = $state<HTMLDivElement | null>(null);
  let inputEl = $state<HTMLInputElement | null>(null);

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

  async function sendCmd(raw?: string) {
    const text = (raw ?? cmdInput).trim();
    if (!text || server.status !== 'running') return;
    try {
      await api.sendServerCommand(server.id, text);
      if (!raw) {
        cmdHistory = [...cmdHistory.filter((x) => x !== text).slice(-39), text];
        historyIdx = -1;
        cmdInput = '';
      }
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  function prefillCmd(prefix: string) {
    cmdInput = prefix;
    inputEl?.focus();
  }

  function handleKeydown(e: KeyboardEvent) {
    if (cmdHistory.length === 0) return;
    if (e.key === 'ArrowUp') {
      e.preventDefault();
      const next = historyIdx < 0 ? cmdHistory.length - 1 : Math.max(0, historyIdx - 1);
      historyIdx = next;
      cmdInput = cmdHistory[next];
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      if (historyIdx < 0) return;
      if (historyIdx >= cmdHistory.length - 1) {
        historyIdx = -1;
        cmdInput = '';
      } else {
        historyIdx += 1;
        cmdInput = cmdHistory[historyIdx];
      }
    }
  }

  async function copyLogs() {
    const text = filteredLines.join('\n');
    if (!text || server.status !== 'running') return;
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
        {server.status === 'running' ? 'Онлайн' : server.status === 'starting' ? 'Запуск' : server.status === 'stopping' ? 'Остановка' : 'Остановлен'}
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

      {#if server.status === 'running'}
        <button type="button" class="btn-secondary mini" disabled={busy} onclick={onRestartServer}>
          {@html ICONS.sync}
          <span>Перезапуск</span>
        </button>
      {/if}
      <button
        type="button"
        class={server.status === 'running' ? 'btn-danger' : 'btn-primary'}
        style="height:30px;padding:0 11px;font-size:11.5px"
        disabled={busy || !['stopped', 'running'].includes(server.status)}
        onclick={onToggleRun}
      >
        {@html server.status === 'running' ? ICONS.stop : ICONS.play}
        <span>{server.status === 'running' ? 'Стоп' : 'Старт'}</span>
      </button>
    </div>
  </div>

  <div class="console-quick-row">
    <span class="hint" style="font-weight:700">Быстрые команды:</span>
    {#each [
      ['list', 'Список игроков онлайн'],
      ['tps', 'Проверить TPS сервера'],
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
        onclick={() => prefillCmd(pref)}
      >
        {pref.trim()} …
      </button>
    {/each}
  </div>

  <div style="padding:8px 14px;border-bottom:1px solid var(--border-subtle);background:var(--bg-surface)">
    <CrashBanner kind="server" targetId={String(server.id)} {logs} {onToast} />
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

  <form
    class="console-input"
    onsubmit={(e) => {
      e.preventDefault();
      sendCmd();
    }}
  >
    <span>&gt;</span>
    <input
      disabled={server.status !== 'running'}
      bind:this={inputEl}
      placeholder={server.status === 'running'
        ? 'Введите команду сервера (без слэша /: op Ник, gamemode creative Ник, gamerule ...) • ↑/↓ история'
        : 'Сервер остановлен — запустите сервер для отправки команд'}
      bind:value={cmdInput}
      onkeydown={handleKeydown}
    />
    <button
      type="submit"
      class="btn-primary"
      style="height:30px;margin:4px 6px;padding:0 12px;font-size:11.5px"
      disabled={server.status !== 'running' || !cmdInput.trim()}
    >
      Отправить
    </button>
  </form>
</div>
