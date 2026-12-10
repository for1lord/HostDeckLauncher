import { listen } from '@tauri-apps/api/event';
import type { CommandWord } from './serverCommands';

const strip = (line: string) => line.replace(/\x1b\[[0-9;]*m/g, '').replace(/§[0-9A-FK-OR]/gi, '').replace(/^.*?\]:\s*/, '').trim();

/** Accept only command-shaped help entries, not arbitrary chat or log text. */
export function parseHelpEntry(line: string): CommandWord | null {
  const text = strip(line);
  const match = text.match(/^\/([a-z0-9_.-]+(?::[a-z0-9_.-]+)?)(?=\s|:|$)(.*)$/i);
  if (!match) return null;
  const rest = match[2].trim();
  // A namespaced command is parsed above; the remaining colon is a description separator.
  const description = rest.startsWith(':') ? rest.slice(1).trim().slice(0, 180) : 'Команда из справки сервера';
  return { word: match[1], description: description || 'Команда из справки сервера', args: rest && !rest.startsWith(':') ? rest.slice(0, 180) : undefined };
}

export function helpPageCount(line: string): number | null {
  const text = strip(line);
  const match = text.match(/(?:help\s+page\s+\d+\s+of\s+(\d+)|help\s*:\s*index\s*\(\s*\d+\s*\/\s*(\d+)\s*\))/i);
  const count = Number(match?.[1] || match?.[2]);
  return Number.isInteger(count) && count > 0 ? count : null;
}

/** One explicit request initiates a bounded sequence of help page requests.
 * Console output is unstructured; the result is best-effort, never an allowlist. */
export async function refreshServerHelp(
  serverId: number, send: (serverId: number, command: string) => Promise<void>, signal: AbortSignal,
): Promise<{ commands: CommandWord[]; partial: boolean }> {
  if (signal.aborted) throw new Error('Обновление отменено');
  let current: ((line: string) => void) | null = null;
  const unlisten = await listen<{ id: number; line: string }>('server-log', event => {
    if (event.payload.id === serverId) current?.(event.payload.line);
  });
  try {
    const all = new Map<string, CommandWord>();
    let total = 1, partial = false;
    for (let page = 1; page <= Math.min(total, 30); page++) {
      if (signal.aborted) throw new Error('Обновление отменено');
      const result = await new Promise<{ commands: CommandWord[]; pages: number | null }>((resolve, reject) => {
        let quiet: ReturnType<typeof setTimeout> | undefined;
        let timer: ReturnType<typeof setTimeout> | undefined;
        let pages: number | null = null;
        const commands: CommandWord[] = [];
        let done = false;
        const finish = (error?: string) => {
          if (done) return;
          done = true; current = null;
          clearTimeout(quiet); clearTimeout(timer);
          signal.removeEventListener('abort', abort);
          if (error) reject(new Error(error)); else resolve({ commands, pages });
        };
        const abort = () => finish('Обновление отменено');
        signal.addEventListener('abort', abort, { once: true });
        current = line => {
          const count = helpPageCount(line);
          const entry = parseHelpEntry(line);
          if (count !== null) pages = count;
          if (entry) commands.push(entry);
          if (count !== null || entry) {
            clearTimeout(quiet);
            quiet = setTimeout(() => finish(), 600);
          }
        };
        timer = setTimeout(() => finish('Сервер не вернул распознаваемую справку'), 6000);
        // Subscribe before sending: some servers reply immediately.
        void send(serverId, page === 1 ? 'help' : `help ${page}`).catch(e => finish(String(e)));
      }).catch(error => {
        if (page === 1 || signal.aborted) throw error;
        partial = true;
        return null;
      });
      if (!result) break;
      if (result.pages !== null) total = result.pages;
      for (const cmd of result.commands) all.set(cmd.word.toLowerCase(), cmd);
    }
    if (!all.size) throw new Error('Сервер не вернул распознаваемый список команд');
    return { commands: [...all.values()], partial: partial || total > 30 };
  } finally { current = null; unlisten(); }
}
