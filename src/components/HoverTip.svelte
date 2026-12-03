<script lang="ts">
  import { onDestroy, onMount, tick } from 'svelte';

  interface Props {
    enabled?: boolean;
  }

  let { enabled = true }: Props = $props();

  let text = $state('');
  let visible = $state(false);
  let x = $state(0);
  let y = $state(0);
  let tipEl = $state<HTMLDivElement | null>(null);

  let activeAnchor: Element | null = null;
  let timer: ReturnType<typeof setTimeout> | null = null;

  function clearTimer() {
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
  }

  function hide() {
    clearTimer();
    activeAnchor = null;
    visible = false;
  }

  $effect(() => {
    if (!enabled) {
      hide();
    }
  });

  async function positionAndShow(anchor: Element, tipText: string) {
    if (!enabled) return;
    text = tipText;
    visible = true;
    await tick();
    if (!tipEl || !enabled || activeAnchor !== anchor || !anchor.isConnected) return;

    const r = anchor.getBoundingClientRect();
    const tw = tipEl.offsetWidth || 220;
    const th = tipEl.offsetHeight || 34;
    const vw = document.documentElement.clientWidth;
    const vh = document.documentElement.clientHeight;
    const pad = 10;
    const gap = 8;

    let left = r.left + r.width / 2 - tw / 2;
    left = Math.max(pad, Math.min(vw - tw - pad, left));

    let top = r.top - th - gap;
    if (top < pad) {
      top = Math.min(vh - th - pad, r.bottom + gap);
    }

    x = Math.round(left);
    y = Math.round(top);
  }

  onMount(() => {
    const onOver = (ev: MouseEvent) => {
      if (!enabled) return;
      const target = ev.target as Element | null;
      const anchor = target?.closest?.('[data-tip]') ?? null;
      if (anchor === activeAnchor) return;

      clearTimer();
      activeAnchor = anchor;

      if (!anchor) {
        visible = false;
        return;
      }

      const tip = anchor.getAttribute('data-tip')?.trim();
      if (!tip) {
        visible = false;
        return;
      }

      timer = setTimeout(() => {
        if (enabled && activeAnchor === anchor && document.contains(anchor)) {
          positionAndShow(anchor, tip);
        }
      }, 200);
    };

    const onOut = (ev: MouseEvent) => {
      if (!activeAnchor) return;
      const rel = ev.relatedTarget as Element | null;
      if (rel && activeAnchor.contains(rel)) return;
      if (rel?.closest?.('[data-tip]') === activeAnchor) return;
      hide();
    };

    const onFocusIn = (ev: FocusEvent) => {
      if (!enabled) return;
      const target = ev.target as Element | null;
      const anchor = target?.closest?.('[data-tip]') ?? null;
      if (!anchor) return;
      const tip = anchor.getAttribute('data-tip')?.trim();
      if (!tip) return;
      // Focus events can fire synchronously while Svelte removes a focused
      // element. Update the tooltip after that DOM update, not during it.
      queueMicrotask(() => {
        if (!anchor.contains(document.activeElement)) return;
        activeAnchor = anchor;
        positionAndShow(anchor, tip);
      });
    };

    const onHideEvent = () => hide();
    const onFocusOut = () => queueMicrotask(hide);

    document.addEventListener('mouseover', onOver, true);
    document.addEventListener('mouseout', onOut, true);
    document.addEventListener('focusin', onFocusIn, true);
    document.addEventListener('focusout', onFocusOut, true);
    document.addEventListener('pointerdown', onHideEvent, true);
    document.addEventListener('scroll', onHideEvent, true);

    return () => {
      clearTimer();
      document.removeEventListener('mouseover', onOver, true);
      document.removeEventListener('mouseout', onOut, true);
      document.removeEventListener('focusin', onFocusIn, true);
      document.removeEventListener('focusout', onFocusOut, true);
      document.removeEventListener('pointerdown', onHideEvent, true);
      document.removeEventListener('scroll', onHideEvent, true);
    };
  });

  onDestroy(clearTimer);
</script>

{#if enabled && visible && text}
  <div
    bind:this={tipEl}
    class="hd-tip"
    role="tooltip"
    style="left:{x}px;top:{y}px"
  >
    {text}
  </div>
{/if}
