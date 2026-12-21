<script lang="ts">
  import type { ToastStore } from '../lib/toasts.svelte';

  let { store }: { store: ToastStore } = $props();

  // Notices must remain readable above native modal dialogs.
  function showNotice(node: HTMLElement) {
    node.showPopover?.();
  }
</script>

{#if store.items.length > 0}
  <div class="toast-wrap" aria-live="polite" popover="manual" use:showNotice>
    {#each store.items as t (t.id)}
      <div
        class="toast {t.kind}"
        role={t.kind === 'err' ? 'alert' : undefined}
        onmouseenter={() => store.pause(t.id, 'pointer')}
        onmouseleave={() => store.resume(t.id, 'pointer')}
        onfocusin={() => store.pause(t.id, 'focus')}
        onfocusout={() => store.resume(t.id, 'focus')}
      >
        <span class="toast-msg">{t.msg}{#if t.count > 1} <span class="toast-count">×{t.count}</span>{/if}</span>
        <button type="button" class="toast-close" aria-label="Скрыть уведомление" onclick={() => store.dismiss(t.id)}>×</button>
      </div>
    {/each}
  </div>
{/if}
