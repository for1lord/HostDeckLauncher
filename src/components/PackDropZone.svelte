<script lang="ts">
  import { droppedLinks, type PackLink } from '../lib/packDrop';
  let { onDrop, hovering = $bindable(false) }: {
    onDrop: (files: File[], links: PackLink[]) => void; hovering?: boolean;
  } = $props();
  let depth = 0, internal = false;
  function accepts(e: DragEvent) {
    return !internal && e.dataTransfer?.types.some(t => ['Files', 'text/uri-list', 'text/x-moz-url', 'text/plain'].includes(t));
  }
  function localFiles(e: DragEvent) {
    return e.dataTransfer?.types.includes('Files') && e.target instanceof Element && e.target.closest('[data-repair-files]');
  }
  function reset() { depth = 0; hovering = false; internal = false; }
  function drop(e: DragEvent) {
    const external = !internal;
    reset();
    if (!e.dataTransfer || e.defaultPrevented) return;
    if (!external) {
      if (e.dataTransfer.types.includes('text/uri-list')) e.preventDefault();
      return;
    }
    e.preventDefault(); // do not navigate the WebView to a file/URL
    onDrop(Array.from(e.dataTransfer.files), droppedLinks(e.dataTransfer));
  }
</script>

<svelte:window ondragstart={() => internal = true} ondragend={reset} onblur={reset}
  ondragenter={e => { if (accepts(e)) { e.preventDefault(); depth++; hovering = !localFiles(e); } }}
  ondragover={e => { if (accepts(e) && e.dataTransfer) { e.preventDefault(); hovering = !localFiles(e); e.dataTransfer.dropEffect = 'copy'; } }}
  ondragleave={() => { if (depth > 0 && --depth === 0) hovering = false; }} ondrop={drop} />

{#if hovering}
  <div class="drop-zone" role="status"><div><strong>Отпустите сборку для импорта</strong>
    <p>Файл .mrpack, ZIP-сборка или ссылка на сборку Modrinth / CurseForge</p>
    <small>Сборка создаст новый профиль. Ожидаемые файлы CurseForge попадут в выбранный профиль.</small>
  </div></div>
{/if}

<style>
  .drop-zone { position: fixed; inset: 8px; z-index: 100; pointer-events: none; display: grid; place-items: center;
    padding: 20px; border: 2px dashed var(--accent-primary); border-radius: var(--radius-lg); background: rgba(12,14,16,.9); text-align: center; }
  strong { color: var(--text-primary); font-size: 20px; }
  p { margin: 5px 0; } small { color: var(--text-secondary); }
</style>
