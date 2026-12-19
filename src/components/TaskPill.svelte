<script lang="ts">
  import { onMount } from 'svelte';
  import { unfinished, type CatalogDownloads } from '../lib/catalogDownloads.svelte';
  import { describeDownload } from '../lib/downloadStatus';
  import type { ProgressEvent } from '../lib/types';

  interface Props {
    progress: ProgressEvent | null;
    downloads: CatalogDownloads;
    onOpenCatalog: () => void;
  }
  let { progress, downloads, onOpenCatalog }: Props = $props();

  let open = $state(false);
  let root = $state<HTMLElement | null>(null);
  let pill = $state<HTMLButtonElement | null>(null);

  let task = $derived(progress && !progress.done ? progress : null);
  let queue = $derived(downloads.entries.filter(unfinished));
  let active = $derived(queue.find((e) => e.state.kind === 'active') ?? null);
  let waiting = $derived(queue.filter((e) => e.state.kind === 'queued'));
  let activeStatus = $derived(active ? describeDownload(active) : null);
  let visible = $derived(Boolean(task) || queue.length > 0);

  let label = $derived(task ? task.label : active ? active.title : `В очереди: ${waiting.length}`);
  let pct = $derived(task ? Math.round(task.pct) : (activeStatus?.percent ?? null));
  let more = $derived((task ? 1 : 0) + queue.length - 1);

  $effect(() => {
    if (!visible) open = false;
  });

  onMount(() => {
    const outside = (e: PointerEvent) => {
      if (open && root && !root.contains(e.target as Node)) open = false;
    };
    document.addEventListener('pointerdown', outside, true);
    return () => document.removeEventListener('pointerdown', outside, true);
  });

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape' && open) {
      e.stopPropagation();
      open = false;
      pill?.focus();
    }
  }
</script>

{#if visible}
  <div class="task-wrap" bind:this={root} role="presentation" onkeydown={onKey}>
    <button
      type="button"
      class="task-pill"
      bind:this={pill}
      aria-expanded={open}
      aria-controls="task-pop"
      data-tip={open ? undefined : label}
      onclick={() => (open = !open)}
    >
      <span class="spinner" aria-hidden="true"></span>
      <span class="task-pill-txt">{label}</span>
      {#if more > 0}<span class="task-pill-pct tnum">+{more}</span>{/if}
      {#if pct !== null}<span class="task-pill-pct tnum">{pct}%</span>{/if}
    </button>
    {#if open}
      <div class="task-pop" id="task-pop" role="region" aria-label="Активные задачи">
        <h4>Активные задачи</h4>
        {#if task}
          {@const value = Math.min(100, Math.max(0, Math.round(task.pct)))}
          <div class="task-row">
            <div class="task-row-head">
              <span class="task-row-title">{task.label}</span>
              <span class="task-pill-pct tnum">{value}%</span>
            </div>
            <div class="task-bar" role="progressbar" aria-label={task.label} aria-valuemin="0" aria-valuemax="100" aria-valuenow={value}>
              <span style:width="{value}%"></span>
            </div>
          </div>
        {/if}
        {#if active && activeStatus}
          <div class="task-row">
            <div class="task-row-head">
              <span class="task-row-title">{active.title}{active.version ? ` · ${active.version}` : ''}</span>
              {#if activeStatus.percent !== undefined}<span class="task-pill-pct tnum">{activeStatus.percent}%</span>{/if}
            </div>
            <div class="task-row-sub">{activeStatus.label}{activeStatus.detail ? ` · ${activeStatus.detail}` : ''}</div>
            {#if activeStatus.amount}<div class="task-row-sub">{activeStatus.amount}</div>{/if}
            <div
              class="task-bar"
              class:indeterminate={activeStatus.percent === undefined}
              role="progressbar"
              aria-label={`${active.title}: ${activeStatus.label}`}
              aria-valuemin="0"
              aria-valuemax="100"
              aria-valuenow={activeStatus.percent}
            >
              <span style:width={activeStatus.percent === undefined ? undefined : `${activeStatus.percent}%`}></span>
            </div>
          </div>
        {/if}
        {#each waiting as entry (entry.id)}
          <div class="task-row">
            <div class="task-row-head">
              <span class="task-row-title">{entry.title}{entry.version ? ` · ${entry.version}` : ''}</span>
              <button type="button" class="clear-btn" aria-label={`Убрать из очереди: ${entry.title}`} onclick={() => downloads.cancelWaiting(entry.id)}>Убрать</button>
            </div>
            <div class="task-row-sub">В очереди · {entry.destination}</div>
          </div>
        {/each}
        <button
          type="button"
          class="btn-secondary"
          onclick={() => {
            open = false;
            onOpenCatalog();
          }}
        >Открыть каталог</button>
      </div>
    {/if}
  </div>
{/if}

<style>
  .clear-btn {
    flex-shrink: 0;
    background: transparent;
    border: 0;
    border-radius: 4px;
    padding: 3px 6px;
    font-size: 11px;
    color: var(--text-secondary);
  }
  .clear-btn:hover {
    background: var(--bg-hover);
    color: var(--text-primary);
  }
</style>
