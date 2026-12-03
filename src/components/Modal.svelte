<script lang="ts">
  import { onMount, type Snippet } from 'svelte';

  let { label, onClose, children }: { label: string; onClose: () => void; children: Snippet } = $props();
  let dialog: HTMLDialogElement;

  onMount(() => {
    const opener = document.activeElement;
    const el = dialog;
    el.showModal();
    return () => {
      el.close();
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus({ preventScroll: true });
    };
  });
</script>

<dialog class="modal" aria-label={label} bind:this={dialog}
  oncancel={(e) => { e.preventDefault(); onClose(); }}>
  {@render children()}
</dialog>
