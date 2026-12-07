<script lang="ts">
  import { api, type ConflictFile, type ConflictTarget } from '../lib/api';
  import Modal from './Modal.svelte';

  let { target, stopped, onToast }: {
    target: ConflictTarget; stopped: boolean; onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  } = $props();
  let open = $state(false), loading = $state(false), busy = $state(false), error = $state('');
  let files = $state.raw<ConflictFile[]>([]), selected = $state.raw<ConflictFile | null>(null);
  let snapshot = $state.raw<ConflictTarget | null>(null);
  let run = 0;

  async function find() {
    if (!stopped || loading) return;
    const token = ++run, request = { ...target };
    snapshot = request; open = true; loading = true; error = ''; selected = null; files = [];
    try {
      const result = await api.planModConflicts(request);
      if (token === run) files = result;
    } catch (e) { if (token === run) error = String(e); }
    finally { if (token === run) loading = false; }
  }
  function close() { if (!busy) { run++; open = false; selected = null; } }
  async function apply() {
    if (!selected || !snapshot || busy || !stopped) return;
    const chosen = selected, request = snapshot, token = run;
    busy = true; error = '';
    try {
      await api.disableConflictingMod(request, chosen);
      if (token === run) {
        files = files.filter(f => f.id !== chosen.id || f.file !== chosen.file);
        selected = null;
        onToast(`Отключён ${chosen.file}; файл сохранён с расширением .disabled`, 'info');
      }
    } catch (e) { if (token === run) error = String(e); }
    finally { if (token === run) busy = false; }
  }
</script>

<button type="button" class="btn-secondary mini" disabled={!stopped || loading} onclick={find}
  title={!stopped ? 'Сначала остановите игру или сервер' : 'Проверить конфликт модов в последнем логе'}>Исправить конфликт модов</button>
{#if open}
  <Modal label="Исправление конфликтов модов" onClose={close}>
    <h2>Конфликт модов</h2>
    <p class="sub">{target.targetKind === 'server' ? 'Сервер' : 'Профиль'} {target.targetId} · {target.loader} · Minecraft {target.mcVersion}</p>
    <p class="explain">По последнему логу можно временно отключить указанные моды. Автоматический подбор совместимых версий пока не поддерживается.</p>
    <p class="explain">Отключение уберёт функции мода и может вызвать другие ошибки зависимостей. Файл сохраняется как .jar.disabled; его можно включить обратно в списке модов. После изменений запустите игру или сервер снова.</p>
    {#if loading}<p role="status">Анализ файлов…</p>
    {:else if error}<p role="alert" class="error">{error}</p>
    {:else if !files.length}<p role="status">Не найдены однозначно определённые файлы для отключения. Проверьте последний лог и версии модов вручную.</p>
    {:else}
      <ul class="conflicts">
        {#each files as file (file.file)}
          <li><span><strong>{file.id}</strong><br /><small>{file.file}</small></span>
            <button type="button" class="btn-secondary mini" disabled={busy || !stopped} onclick={() => selected = file}>Отключить…</button></li>
        {/each}
      </ul>
    {/if}
    {#if selected}
      <div class="confirm" role="group" aria-label="Подтверждение отключения">
        <p>Отключить <strong>{selected.id}</strong> ({selected.file})? Файл будет сохранён.</p>
        <button type="button" class="btn-secondary mini" disabled={busy} onclick={() => selected = null}>Отмена</button>
        <button type="button" class="btn-primary mini" disabled={busy || !stopped} onclick={apply}>{busy ? 'Отключение…' : 'Подтвердить отключение'}</button>
      </div>
    {/if}
    <div class="modal-actions"><button type="button" class="btn-secondary" disabled={busy} onclick={close}>Закрыть</button></div>
  </Modal>
{/if}
<style>
  .explain { margin: 10px 0; font-size: 12px; line-height: 1.45; }
  .conflicts { list-style: none; max-height: 30vh; overflow: auto; }
  .conflicts li { display: flex; justify-content: space-between; align-items: center; gap: 8px; border-top: 1px solid var(--border-subtle); padding: 8px 0; }
  .conflicts span { min-width: 0; overflow-wrap: anywhere; }
  .conflicts small { color: var(--text-secondary); }
  .confirm { margin-top: 10px; padding: 10px; background: var(--bg-card2); border-radius: var(--radius-md); overflow-wrap: anywhere; }
  .confirm p { margin-bottom: 8px; }
  .error { color: var(--semantic-danger); overflow-wrap: anywhere; }
</style>
