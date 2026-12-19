<script lang="ts">
  import { missingMods, type MissingMod, type RepairActions, type RepairTarget } from '../lib/missingMods';

  let { logs, target, stopped, actions, onToast }: {
    logs: string; target: RepairTarget; stopped: boolean; actions: RepairActions;
    onToast: (msg: string, kind: 'info' | 'err') => void;
  } = $props();
  let missing = $derived(missingMods(logs));
  let label = $derived(`S${target.id} · ${target.name}`);
  let dragging = $state(''), over = $state('');
  const hintType = 'application/x-hostdeck-missing-mod';
  const request = (mod: MissingMod) => ({ target: { ...target }, missing: { id: mod.id, reasons: [...mod.reasons] } });
  function reset() { dragging = ''; over = ''; }
  function files(mod: MissingMod, list: File[]) {
    if (!stopped) { onToast('Перед установкой остановите сервер.', 'info'); return; }
    if (list.length !== 1 || !/\.jar$/i.test(list[0].name)) {
      onToast('Для этой строки выберите один файл мода .jar.', 'info'); return;
    }
    actions.install(request(mod), list[0]);
  }
  function fileDrop(e: DragEvent, mod?: MissingMod) {
    if (e.defaultPrevented || !e.dataTransfer?.types.includes('Files')) return;
    e.preventDefault(); reset(); // Consume even an invalid file; never route it to a client profile.
    if (mod) files(mod, Array.from(e.dataTransfer.files));
    else onToast('Перетащите .jar на строку нужного мода.', 'info');
  }
  function startDrag(e: DragEvent, id: string) {
    if (!e.dataTransfer) return;
    dragging = id;
    e.dataTransfer.effectAllowed = 'copy';
    e.dataTransfer.setData(hintType, id);
  }
  function dragOver(e: DragEvent, id?: string) {
    const data = e.dataTransfer;
    if (!data || !(id ? data.types.includes('Files') : dragging && data.types.includes(hintType))) return;
    e.preventDefault(); data.dropEffect = 'copy'; over = id ?? 'catalog';
  }
  function hintDrop(e: DragEvent) {
    // Only a hint dragged from this mounted console may activate its target.
    const mod = missing.find(m => m.id === dragging && m.id === e.dataTransfer?.getData(hintType));
    reset();
    if (mod) { e.preventDefault(); actions.search(request(mod)); }
  }
</script>

{#if missing.length}
  <section class="missing" aria-label="Недостающие моды" data-repair-files ondrop={e => fileDrop(e)}>
    <details open>
      <summary><strong>При запуске не найдены моды ({missing.length})</strong> <span>{target.loader} · Minecraft {target.mcVersion}</span></summary>
      <p>Перетащите .jar на нужную строку. Нет файла? Перетащите строку в область поиска или нажмите на ID мода.</p>
      <ul>
        {#each missing as mod (mod.id)}
          <li draggable="true" class:over={over === mod.id}
            ondragstart={e => startDrag(e, mod.id)} ondragend={reset}
            ondragover={e => dragOver(e, mod.id)} ondragleave={() => over = ''} ondrop={e => fileDrop(e, mod)}>
            <div class="reason"><button type="button" class="mod-id" aria-label={`Найти ${mod.id} в каталоге`}
              data-tip="Перетащите ID в область каталога или нажмите для поиска"
              onclick={() => actions.search(request(mod))}>{mod.id}</button>
              <span>Кому нужен: {mod.reasons.join('; ')}</span></div>
            <label class="file" class:disabled={!stopped}>Выбрать .jar<input type="file" accept=".jar" disabled={!stopped} aria-label={`Файл .jar для ${mod.id}`}
              onchange={e => { const input = e.currentTarget; if (input.files?.length) files(mod, Array.from(input.files)); input.value = ''; }} /></label>
          </li>
        {/each}
      </ul>
      <div class="hint-target" class:ready={dragging} class:over={over === 'catalog'} role="group" aria-label={`Подбор в каталоге — ${label}`}
        ondragover={e => dragOver(e)}
        ondragleave={() => over = ''} ondrop={hintDrop}>
        <strong>Сервер {label}</strong><span>Перетащите сюда ID, чтобы подобрать мод в каталоге</span>
      </div>
      <p>{stopped ? 'После установки запустите сервер снова: подсказки взяты из лога, а не из списка файлов.' : 'Для установки остановите сервер.'}</p>
    </details>
  </section>
{/if}

<style>
  .missing { margin: 7px 0 0; padding: 9px 11px; background: var(--bg-input); border: 1px solid var(--border-subtle); border-radius: var(--radius-md); max-height: 34vh; overflow-y: auto; overflow-wrap: anywhere; }
  li, .hint-target { display: flex; align-items: center; justify-content: space-between; gap: 6px 12px; flex-wrap: wrap; }
  summary { cursor: pointer; } summary strong { font-size: 13px; } summary span { margin-left: 6px; } summary span, p, .reason span, .hint-target span { font-size: 11px; color: var(--text-secondary); }
  p { margin: 4px 0; } ul { list-style: none; margin: 5px 0; padding: 0; max-height: 18vh; overflow-y: auto; }
  li { border-top: 1px solid var(--border-subtle); padding: 5px; cursor: grab; }
  .reason { display: flex; align-items: baseline; flex-wrap: wrap; gap: var(--space-1) 9px; min-width: 0; }
  .mod-id { border: 0; background: transparent; color: var(--accent-primary); font: 700 13px var(--mono); cursor: grab; }
  .file { position: relative; font-size: 11px; color: var(--text-primary); cursor: pointer; padding: 3px 8px; border: 1px solid var(--border-strong); border-radius: 5px; }
  .file:focus-within { outline: 2px solid var(--accent-primary); } .file.disabled { opacity: .5; }
  input { position: absolute; width: 1px; height: 1px; opacity: 0; }
  .hint-target { border: 1px dashed var(--border-strong); border-radius: 6px; padding: 5px 8px; font-size: 12px; }
  .ready, .over { outline: 1px solid var(--accent-primary); } .over { background: var(--bg-hover); }
</style>
