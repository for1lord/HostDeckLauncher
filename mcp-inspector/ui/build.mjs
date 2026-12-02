import fs from 'node:fs';
import path from 'node:path';
import esbuild from 'esbuild';

const uiDir = path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Z]:)/, '$1'));
const outHtml = path.join(path.dirname(uiDir), 'app.html');

const bundled = await esbuild.build({
  entryPoints: [path.join(uiDir, 'src', 'app.ts')],
  bundle: true,
  minify: true,
  format: 'iife',
  write: false,
  target: 'es2020',
});

const js = bundled.outputFiles[0].text;

const html = `<!doctype html>
<html lang="ru">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>HostDeck Launcher Inspector</title>
<style>
  :root { color-scheme: light dark; }
  * { box-sizing: border-box; }
  body {
    margin: 0;
    padding: 14px;
    background: var(--color-background-primary, #111213);
    color: var(--color-text-primary, #f2f4f7);
    font-family: var(--font-sans, system-ui, -apple-system, Segoe UI, sans-serif);
    font-size: 13px;
    line-height: 1.45;
  }
  .mono { font-family: ui-monospace, Consolas, monospace; word-break: break-all; }
  .top {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
    justify-content: space-between;
    padding-bottom: 10px;
    border-bottom: 1px solid var(--color-border-primary, #2b2e31);
    margin-bottom: 12px;
  }
  .brand { display: flex; align-items: center; gap: 8px; font-weight: 800; font-size: 15px; }
  .dot { width: 9px; height: 9px; border-radius: 50%; background: #ffd45c; display: inline-block; }
  .actions { display: flex; flex-wrap: wrap; gap: 6px; }
  button {
    background: var(--color-background-secondary, #23262a);
    color: var(--color-text-primary, #f2f4f7);
    border: 1px solid var(--color-border-primary, #35393f);
    border-radius: 7px;
    padding: 5px 10px;
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
  }
  button:hover:not(:disabled) { border-color: #ffd45c; }
  button:disabled { opacity: 0.5; cursor: not-allowed; }
  button.primary { background: #ffd45c; color: #111213; border-color: #d6a92e; }
  .notice {
    background: var(--color-background-secondary, #1c1f24);
    border: 1px solid #ffd45c;
    border-radius: 8px;
    padding: 7px 10px;
    margin-bottom: 10px;
    font-size: 12px;
  }
  .grid2 { display: grid; grid-template-columns: repeat(auto-fit, minmax(290px, 1fr)); gap: 10px; }
  .card {
    background: var(--color-background-secondary, #181a1b);
    border: 1px solid var(--color-border-primary, #2b2e31);
    border-radius: 10px;
    padding: 11px 12px;
    margin-bottom: 10px;
  }
  .card-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-bottom: 8px; }
  h3 { margin: 0; font-size: 13px; font-weight: 800; }
  .muted { color: var(--color-text-secondary, #9da4af); font-size: 12px; }
  .pill { font-size: 10.5px; font-weight: 800; padding: 2px 7px; border-radius: 999px; white-space: nowrap; }
  .pill-ok { background: rgba(74, 222, 128, 0.16); color: #4ade80; }
  .pill-warn { background: rgba(255, 212, 92, 0.18); color: #ffd45c; }
  .pill-fail { background: rgba(248, 113, 113, 0.18); color: #f87171; }
  .pill-skip { background: rgba(148, 163, 184, 0.18); color: #94a3b8; }
  .checks { display: grid; gap: 6px; }
  .check-row {
    display: flex;
    gap: 8px;
    align-items: flex-start;
    padding: 7px 9px;
    border-radius: 7px;
    background: var(--color-background-tertiary, #121315);
    border: 1px solid var(--color-border-secondary, #25282c);
  }
  .check-title { font-weight: 700; font-size: 12.5px; }
  .check-detail { color: var(--color-text-secondary, #9da4af); font-size: 11.5px; word-break: break-word; }
  .kv {
    display: flex;
    justify-content: space-between;
    gap: 10px;
    font-size: 12px;
    padding: 5px 0;
    border-top: 1px solid var(--color-border-secondary, #25282c);
  }
  .kv:first-of-type { border-top: none; }
  pre.log {
    margin: 0;
    padding: 8px;
    background: var(--color-background-tertiary, #121315);
    border-radius: 7px;
    font-size: 11px;
    max-height: 200px;
    overflow: auto;
    white-space: pre-wrap;
    word-break: break-word;
  }
</style>
</head>
<body>
<div id="root"></div>
<script>${js}</script>
</body>
</html>
`;

fs.writeFileSync(outHtml, html, 'utf8');
console.log('Built MCP App singlefile:', outHtml, `(${html.length} bytes)`);
