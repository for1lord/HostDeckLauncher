import {
  App,
  applyDocumentTheme,
  applyHostStyleVariables,
} from '@modelcontextprotocol/ext-apps';

interface CheckRow {
  id: string;
  title: string;
  status: 'ok' | 'warn' | 'fail' | 'skip';
  detail: string;
}

interface LauncherDiagPayload {
  summary?: {
    verdict: 'healthy' | 'black_screen_risk' | 'stopped' | 'error';
    headline: string;
    detail: string;
  };
  install?: {
    installDir: string;
    exeExists: boolean;
    hasWebView2Loader: boolean;
    webView2LoaderVersion?: string | null;
    hasCompanionJar: boolean;
    dataDir: string;
  };
  runtime?: {
    running: boolean;
    pid?: number | null;
    ipcReachable: boolean;
    loadedWebView2Loader?: string | null;
    webview2ProcessCount: number;
    crashDumpCount: number;
    latestCrashDump?: string | null;
    uiHealth?: {
      mounted: boolean;
      activeView: string;
      rootHtmlLen: number;
      clientWidth: number;
      clientHeight: number;
      lastError?: string | null;
    } | null;
    window?: {
      visible: boolean;
      focused: boolean;
      title: string;
    } | null;
  };
  accounts?: Array<{
    id: string;
    kind: string;
    username: string;
    active: boolean;
    hasSkin: boolean;
  }>;
  instances?: Array<{
    id: string;
    name: string;
    mcVersion: string;
    loader: string;
    status: string;
  }>;
  servers?: Array<{
    id: number;
    name: string;
    core: string;
    port: number;
    status: string;
    cpu: number;
    ramUseGb: number;
  }>;
  checks?: CheckRow[];
  logs?: string;
}

const app = new App({ name: 'HostDeck Launcher Inspector', version: '0.1.1' }, {});

let state: LauncherDiagPayload = {};
let busy = false;
let notice = '';

const root = document.getElementById('root')!;

function esc(s: unknown): string {
  return String(s ?? '')
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function pillClass(st: string): string {
  if (st === 'ok' || st === 'healthy' || st === 'running') return 'pill-ok';
  if (st === 'warn' || st === 'stopped') return 'pill-warn';
  if (st === 'fail' || st === 'black_screen_risk' || st === 'error') return 'pill-fail';
  return 'pill-skip';
}

function render() {
  const caps = app.getHostCapabilities();
  const canMessage = Boolean((caps as Record<string, unknown> | undefined)?.message);
  const s = state.summary;
  const inst = state.install;
  const rt = state.runtime;
  const checks = state.checks ?? [];
  const accounts = state.accounts ?? [];
  const servers = state.servers ?? [];
  const instances = state.instances ?? [];

  root.innerHTML = `
    <div class="top">
      <div class="brand">
        <span class="dot"></span>
        <span>HostDeck Launcher Inspector</span>
        ${
          s
            ? `<span class="pill ${pillClass(s.verdict)}">${esc(
                s.verdict === 'healthy'
                  ? 'UI АКТИВЕН'
                  : s.verdict === 'black_screen_risk'
                    ? 'РИСК ЧЁРНОГО ЭКРАНА'
                    : s.verdict === 'stopped'
                      ? 'НЕ ЗАПУЩЕН'
                      : 'ОШИБКА'
              )}</span>`
            : ''
        }
      </div>
      <div class="actions">
        <button id="btnRefresh" ${busy ? 'disabled' : ''}>Обновить</button>
        <button id="btnDiag" class="primary" ${busy ? 'disabled' : ''}>Диагностика железа/WebView2</button>
        <button id="btnProbeViews" ${busy ? 'disabled' : ''}>Проверить 7 вкладок</button>
        <button id="btnReloadUi" ${busy ? 'disabled' : ''}>Reload UI</button>
        <button id="btnRestart" ${busy ? 'disabled' : ''}>Перезапустить .exe</button>
        ${canMessage ? `<button id="btnReport" ${busy ? 'disabled' : ''}>Отправить агенту</button>` : ''}
      </div>
    </div>

    ${notice ? `<div class="notice">${esc(notice)}</div>` : ''}

    ${
      s
        ? `<div class="card">
            <div class="card-head">
              <h3>${esc(s.headline)}</h3>
              <span class="muted">${rt?.pid ? `PID ${rt.pid}` : 'offline'}</span>
            </div>
            <div class="muted">${esc(s.detail)}</div>
          </div>`
        : '<div class="card muted">Загрузка телеметрии HostDeck Launcher...</div>'
    }

    ${
      checks.length
        ? `<div class="card">
            <div class="card-head"><h3>Проверки (${checks.length})</h3></div>
            <div class="checks">
              ${checks
                .map(
                  (c) => `
                  <div class="check-row">
                    <span class="pill ${pillClass(c.status)}">${esc(c.status.toUpperCase())}</span>
                    <div style="min-width:0">
                      <div class="check-title">${esc(c.title)}</div>
                      <div class="check-detail">${esc(c.detail)}</div>
                    </div>
                  </div>`
                )
                .join('')}
            </div>
          </div>`
        : ''
    }

    <div class="grid2">
      <div class="card">
        <div class="card-head"><h3>Состояние WebView2 и окна</h3></div>
        ${
          rt || inst
            ? `<div class="kv"><span>Папка установки</span><span class="mono">${esc(inst?.installDir || '—')}</span></div>
               <div class="kv"><span>WebView2Loader.dll рядом</span><span class="mono">${
                 inst?.hasWebView2Loader ? `Да (${esc(inst.webView2LoaderVersion || '?')})` : 'НЕТ!'
               }</span></div>
               <div class="kv"><span>Загруженная DLL в PID</span><span class="mono">${esc(
                 rt?.loadedWebView2Loader || '—'
               )}</span></div>
               <div class="kv"><span>Процессы msedgewebview2</span><span class="mono">${
                 rt?.webview2ProcessCount ?? 0
               }</span></div>
               <div class="kv"><span>DOM / Svelte UI</span><span class="mono">${
                 rt?.uiHealth?.mounted
                   ? `OK (${esc(rt.uiHealth.activeView)}, ${rt.uiHealth.rootHtmlLen} B)`
                   : 'Нет ответа DOM'
               }</span></div>
               <div class="kv"><span>Crashpad дампы</span><span class="mono">${
                 rt?.crashDumpCount ?? 0
               }${rt?.latestCrashDump ? ` (${esc(rt.latestCrashDump)})` : ''}</span></div>`
            : '<div class="muted">Нет данных</div>'
        }
      </div>

      <div class="card">
        <div class="card-head"><h3>Аккаунты (${accounts.length}), профили (${instances.length}), серверы (${servers.length})</h3></div>
        ${
          accounts.length
            ? accounts
                .map(
                  (a) => `<div class="kv">
                    <span>${esc(a.username)} (${esc(a.kind)})</span>
                    <span class="mono">${a.active ? 'АКТИВЕН' : 'резерв'}${a.hasSkin ? ' • скин' : ''}</span>
                  </div>`
                )
                .join('')
            : '<div class="muted">Нет сохранённых аккаунтов</div>'
        }
        ${servers
          .map(
            (sv) => `<div class="kv">
              <span>${esc(sv.name)} (${esc(sv.core)} :${sv.port})</span>
              <span class="mono">${esc(sv.status)} • CPU ${sv.cpu.toFixed(1)}%</span>
            </div>`
          )
          .join('')}
      </div>
    </div>

    ${
      state.logs
        ? `<div class="card">
            <div class="card-head"><h3>События / диагностический лог</h3></div>
            <pre class="log">${esc(state.logs)}</pre>
          </div>`
        : ''
    }
  `;

  document.getElementById('btnRefresh')?.addEventListener('click', () => callApp('app_refresh_launcher', {}));
  document.getElementById('btnDiag')?.addEventListener('click', () => callApp('run_launcher_diagnostics', {}));
  document
    .getElementById('btnProbeViews')
    ?.addEventListener('click', () => callApp('control_launcher', { action: 'probe_all_views' }));
  document
    .getElementById('btnReloadUi')
    ?.addEventListener('click', () => callApp('control_launcher', { action: 'reload_ui' }));
  document
    .getElementById('btnRestart')
    ?.addEventListener('click', () => callApp('control_launcher', { action: 'restart_local' }));
  document.getElementById('btnReport')?.addEventListener('click', async () => {
    try {
      await app.sendMessage({
        role: 'user',
        content: [
          {
            type: 'text',
            text: `Результат проверки HostDeck Launcher Inspector: ${state.summary?.headline || 'готово'}. Проверь детали диагностики.`,
          },
        ],
      });
    } catch (e) {
      notice = `Ошибка отправки сообщения: ${String(e)}`;
      render();
    }
  });
}

async function callApp(name: string, args: Record<string, unknown>) {
  busy = true;
  notice = `Выполнение ${name}...`;
  render();
  try {
    const res = await app.callServerTool({ name, arguments: args });
    if (res.structuredContent) {
      state = res.structuredContent as unknown as LauncherDiagPayload;
      notice = '';
    } else if (res.content?.[0]?.type === 'text') {
      notice = res.content[0].text;
    }
  } catch (e) {
    notice = `Ошибка вызова ${name}: ${String(e)}`;
  } finally {
    busy = false;
    render();
  }
}

app.ontoolinput = () => {
  busy = true;
  notice = 'Опрос локального HostDeck Launcher...';
  render();
};

app.ontoolresult = (result) => {
  busy = false;
  notice = '';
  if (result.structuredContent) {
    state = result.structuredContent as unknown as LauncherDiagPayload;
  }
  render();
};

app.ontoolcancelled = () => {
  busy = false;
  notice = 'Вызов отменён.';
  render();
};

app.onhostcontextchanged = (ctx) => {
  if (ctx.theme) applyDocumentTheme(ctx.theme);
  if (ctx.styles?.variables) applyHostStyleVariables(ctx.styles.variables);
};

async function init() {
  render();
  await app.connect();
  const ctx = app.getHostContext();
  if (ctx?.theme) applyDocumentTheme(ctx.theme);
  if (ctx?.styles?.variables) applyHostStyleVariables(ctx.styles.variables);
}

init().catch((e) => {
  notice = `Ошибка подключения MCP App: ${String(e)}`;
  render();
});
