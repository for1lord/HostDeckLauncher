<script lang="ts">
  import { untrack } from 'svelte';
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import ConflictRepair from './ConflictRepair.svelte';
  import type { CrashDiagnosis } from '../lib/types';

  interface Props {
    kind: 'instance' | 'server';
    targetId: string;
    logs: string;
    loader: string;
    mcVersion: string;
    stopped: boolean;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
    onOpenMods?: () => void;
  }

  let { kind, targetId, logs, loader, mcVersion, stopped, onToast, onOpenMods }: Props = $props();

  let diagnosis = $state<CrashDiagnosis | null>(null);
  let analyzing = $state(false);
  let confirmMclogs = $state(false);
  let uploadingMclogs = $state(false);
  let mclogsUrl = $state('');
  let prevSig = '';

  $effect(() => {
    const sig = `${kind}|${targetId}`;
    if (sig !== prevSig) {
      prevSig = sig;
      untrack(() => {
        diagnosis = null;
        confirmMclogs = false;
        mclogsUrl = '';
      });
    }
  });

  async function runAnalyze() {
    analyzing = true;
    try {
      diagnosis = await api.analyzeLogs(kind, targetId);
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      analyzing = false;
    }
  }

  async function doUploadMclogs() {
    uploadingMclogs = true;
    try {
      const res = await api.uploadLogMclogs(kind, targetId);
      mclogsUrl = res.url;
      confirmMclogs = false;
      try {
        await navigator.clipboard.writeText(res.url);
        onToast(`Лог загружен и ссылка скопирована: ${res.url}`, 'ok');
      } catch {
        onToast(`Лог загружен: ${res.url}`, 'ok');
      }
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      uploadingMclogs = false;
    }
  }

  async function copyUrl() {
    if (!mclogsUrl) return;
    try {
      await navigator.clipboard.writeText(mclogsUrl);
      onToast(`Скопировано: ${mclogsUrl}`, 'ok');
    } catch {
      onToast(mclogsUrl, 'info');
    }
  }
</script>

<div class="crash-bar">
  <div class="crash-head">
    <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap">
      <button
        type="button"
        class="btn-secondary mini"
        disabled={analyzing || !logs.trim()}
        onclick={runAnalyze}
        data-tip="Ищет виновный мод, несовместимую Java, OOM и конфликты в последнем crash-report или логе"
      >
        {@html ICONS.bug}
        <span>{analyzing ? 'Анализ...' : 'Разобрать ошибку'}</span>
      </button>

      {#if ['fabric', 'quilt'].includes(loader.toLowerCase())}
        {#key `${kind}|${targetId}|${loader}|${mcVersion}`}
          <ConflictRepair target={{ targetKind: kind, targetId, loader: loader.toLowerCase(), mcVersion }} {stopped} {onToast} />
        {/key}
      {/if}

      {#if !confirmMclogs}
        <button
          type="button"
          class="btn-secondary mini"
          disabled={uploadingMclogs}
          onclick={() => (confirmMclogs = true)}
          data-tip="Отправляет лог на https://api.mclo.gs (сервис автоматически вырезает IP и токены)"
        >
          {@html ICONS.upload}
          <span>Загрузить на mclo.gs</span>
        </button>
      {:else}
        <span class="hint" style="color:var(--accent-primary);font-weight:700">
          Отправить лог на внешний сервис api.mclo.gs?
        </span>
        <button type="button" class="btn-primary mini" style="height:26px;padding:0 9px;font-size:11px" disabled={uploadingMclogs} onclick={doUploadMclogs}>
          {uploadingMclogs ? 'Загрузка...' : 'Подтвердить'}
        </button>
        <button type="button" class="btn-secondary mini" style="height:26px;padding:0 8px;font-size:11px" onclick={() => (confirmMclogs = false)}>
          Отмена
        </button>
      {/if}

      {#if mclogsUrl}
        <button
          type="button"
          class="btn-secondary mini mono"
          style="border-color:var(--semantic-success);color:var(--semantic-success)"
          onclick={copyUrl}
          title="Нажмите, чтобы скопировать ссылку"
        >
          {@html ICONS.copy}
          <span>{mclogsUrl}</span>
        </button>
      {/if}
    </div>

    {#if diagnosis?.hasIssue && onOpenMods}
      <button type="button" class="btn-secondary mini" onclick={onOpenMods}>
        К списку модов
      </button>
    {/if}
  </div>

  {#if diagnosis}
    <div
      class="crash-card"
      class:err={diagnosis.severity === 'error'}
      class:warn={diagnosis.severity === 'warn'}
      class:ok={diagnosis.severity === 'ok'}
    >
      <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap">
        <strong style="font-size:12.5px;color:var(--text-primary)">{diagnosis.summary}</strong>
        <span class="mono" style="font-size:10.5px;color:var(--text-muted)">{diagnosis.logSource}</span>
      </div>
      {#if diagnosis.culpritMod}
        <div class="mono" style="font-size:11.5px;color:var(--accent-primary)">
          Причина / мод: {diagnosis.culpritMod}
        </div>
      {/if}
      <div class="hint">{diagnosis.suggestion}</div>
      {#if diagnosis.snippet}
        <pre class="crash-snippet mono">{diagnosis.snippet}</pre>
      {/if}
    </div>
  {/if}
</div>
