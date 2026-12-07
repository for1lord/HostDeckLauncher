<script lang="ts">
  import { api, type ConflictFile, type ConflictTarget } from '../lib/api';
  import Modal from './Modal.svelte';
  import { matchesExactVersion, prioritizeCandidates, versionHints } from '../lib/mclogsCandidates';
  import type { CatalogVersion, ModVersionTarget } from '../lib/types';

  let { target, stopped, onToast }: {
    target: ConflictTarget; stopped: boolean; onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  } = $props();
  let open = $state(false), loading = $state(false), busy = $state(false), error = $state('');
  let files = $state.raw<ConflictFile[]>([]), selected = $state.raw<ConflictFile | null>(null);
  let snapshot = $state.raw<ConflictTarget | null>(null);
  let fileAction = $state<'disable' | 'delete'>('disable');
  type Suggestion = { id: string; target: ModVersionTarget; version: CatalogVersion; pinned: boolean; requirement: string; jarVersion: string; jarSha1: string };
  let suggestions = $state.raw<Suggestion[]>([]), versionChoice = $state.raw<Suggestion | null>(null);
  let mclogsConsent = $state(false), mclogsLoading = $state(false), mclogsError = $state('');
  let advice = $state.raw<string[]>([]), searchDetails = $state.raw<string[]>([]), analysed = $state(false);
  let run = 0;

  async function find() {
    if (!stopped || loading) return;
    const token = ++run, request = { ...target };
    snapshot = request; open = true; loading = true; error = ''; selected = null; files = [];
    mclogsConsent = false; mclogsLoading = false; mclogsError = ''; advice = []; searchDetails = []; suggestions = []; versionChoice = null; analysed = false;
    try {
      const result = await api.planModConflicts(request);
      if (token === run) files = result;
    } catch (e) { if (token === run) error = String(e); }
    finally { if (token === run) loading = false; }
  }
  function close() { if (!busy) { run++; open = false; selected = null; } }
  async function apply() {
    if (!selected || !snapshot || busy || mclogsLoading || !stopped) return;
    const chosen = selected, request = snapshot, token = run;
    busy = true; error = '';
    try {
      if (fileAction === 'delete') await api.deleteConflictingMod(request, chosen);
      else await api.disableConflictingMod(request, chosen);
      if (token === run) {
        files = files.filter(f => f.id !== chosen.id || f.file !== chosen.file);
        selected = null;
        onToast(fileAction === 'delete' ? `Удалён ${chosen.file}` : `Отключён ${chosen.file}; файл сохранён с расширением .disabled`, 'info');
      }
    } catch (e) { if (token === run) error = String(e); }
    finally { if (token === run) busy = false; }
  }
  async function analyse() {
    if (!snapshot || !stopped || mclogsLoading || busy) return;
    const request = snapshot, token = run;
    mclogsConsent = false; mclogsLoading = true; mclogsError = ''; suggestions = []; advice = []; searchDetails = []; analysed = false;
    try {
      const problems = await api.analyseMclogs(request.targetKind, request.targetId);
      const hints = versionHints(problems);
      const result: Suggestion[] = [];
      const details: string[] = [];
      if (!hints.length) details.push('Не удалось однозначно связать рекомендацию с ID мода в ответе mclo.gs или распознать условие версии.');
      const installed = hints.length ? await api.listInstalledContent(request.targetKind, request.targetId, 'mod') : [];
      for (const hint of hints) {
        if (token !== run || !stopped) break;
        const file = await api.findConflictMod(request, hint.id);
        if (!file) { details.push(`${hint.name} (${hint.id}): не удалось однозначно найти установленный JAR по ID мода.`); continue; }
        const item = installed.find(m => m.file === file.file && m.sha1?.toLowerCase() === file.sha1.toLowerCase());
        if (!item) { details.push(`${hint.name}: файл отсутствует в списке модов или его SHA-1 изменился. Обновите список и повторите проверку.`); continue; }
        const modTarget: ModVersionTarget = { ...request, file: file.file, sha1: file.sha1 };
        try {
          const versions = await api.listModVersions(modTarget);
          let failed = 0, missingHash = 0, checked = 0;
          const previous = result.length;
          for (const version of prioritizeCandidates(versions, hint.versions)) {
            if (token !== run || !stopped) break;
            if (!version.sha1) { missingHash++; continue; }
            if (version.sha1.toLowerCase() === file.sha1.toLowerCase()) continue;
            if (result.some(s => s.target.file === file.file && s.version.id === version.id)) continue;
            try {
              checked++;
              const verified = await api.verifySuggestedModVersion(modTarget, version.id);
              if (token !== run || !stopped) break;
              if (verified.sha1.toLowerCase() !== version.sha1.toLowerCase() ||
                  !hint.versions.some(v => matchesExactVersion(verified.version, v))) continue;
              result.push({ id: hint.id, target: modTarget, version, pinned: !!item.versionPinned,
                requirement: hint.versions.join(' или '), jarVersion: verified.version, jarSha1: verified.sha1 });
            } catch { failed++; /* A failed or unidentifiable download is never suggested. */ }
            if (result.length >= 20) break;
          }
          if (result.length === previous) details.push(`${hint.name}: каталог вернул ${versions.length} версий; проверено ${checked}, ошибок загрузки или проверки ${failed}, без SHA-1 ${missingHash}. Подходящая версия среди проверенных не подтверждена${versions.length > 12 ? ' (предел поиска — 12)' : ''}.`);
        } catch (e) { details.push(`${hint.name}: не удалось получить версии проекта: ${String(e)}`); }
        if (result.length >= 20) break;
      }
      if (token === run) {
        suggestions = result;
        searchDetails = details;
        advice = problems.flatMap(p => p.solutions).filter(Boolean).slice(0, 20);
        analysed = true;
      }
    } catch (e) { if (token === run) mclogsError = String(e); }
    finally { if (token === run) mclogsLoading = false; }
  }

  async function applyVersion() {
    if (!versionChoice || busy || mclogsLoading || !stopped) return;
    const selectedVersion = versionChoice, token = run;
    busy = true; mclogsError = '';
    try {
      const name = await api.changeModVersion(selectedVersion.target, { kind: 'catalog', versionId: selectedVersion.version.id, expectedSha1: selectedVersion.jarSha1 });
      if (token === run) {
        onToast(`Установлен ${name}; выбранная версия закреплена`, 'info');
        versionChoice = null; suggestions = []; advice = []; analysed = false;
        files = files.filter(file => file.file !== selectedVersion.target.file);
        selected = null;
        mclogsError = 'Повторите запуск и анализ: список конфликтов мог измениться.';
      }
    } catch (e) { if (token === run) mclogsError = String(e); }
    finally { if (token === run) busy = false; }
  }

</script>

<button type="button" class="btn-secondary mini" disabled={!stopped || loading} onclick={find}
  title={!stopped ? 'Сначала остановите игру или сервер' : 'Проверить конфликт модов в последнем логе'}>Проверить совместимость модов</button>
{#if open}
  <Modal label="Проверка совместимости модов" onClose={close}>
    <h2>Проверка совместимости модов</h2>
    <p class="explain">Проверка использует последний лог или отчёт о сбое и ищет описанные в нём конфликты. Если ошибка ещё не попадала в лог, сначала запустите игру или сервер. Файлы не изменяются без подтверждения.</p>
    <p class="sub">{target.targetKind === 'server' ? 'Сервер' : 'Профиль'} {target.targetId} · {target.loader} · Minecraft {target.mcVersion}</p>
    <p class="explain">mclo.gs может предложить требования к версиям. Лаунчер скачивает до 12 версий каждого мода для проверки их JAR-манифестов; совместимость со всеми остальными модами не проверяется.</p>
    <p class="explain">Отключение уберёт функции мода и может вызвать другие ошибки зависимостей. Файл сохраняется как .jar.disabled; его можно включить обратно в списке модов. После изменений запустите игру или сервер снова.</p>
    {#if !mclogsConsent}
      <button type="button" class="btn-secondary mini" disabled={busy || !stopped || mclogsLoading} onclick={() => mclogsConsent = true}>
        {mclogsLoading ? 'Анализ mclo.gs…' : 'Подобрать версии через mclo.gs'}
      </button>
    {:else}
      <div class="confirm" role="group" aria-label="Подтверждение отправки лога">
        <p>Отправить последний лог на внешний сервис mclo.gs для анализа? Лог может содержать личные данные, адреса и токены. Сервис получит его целиком; публичная ссылка не создаётся.</p>
        <button type="button" class="btn-secondary mini" onclick={() => mclogsConsent = false}>Отмена отправки</button>
        <button type="button" class="btn-primary mini" disabled={busy || !stopped} onclick={analyse}>Отправить и подобрать</button>
      </div>
    {/if}
    {#if mclogsError}<p role="alert" class="error">{mclogsError}</p>{/if}
    {#if analysed}
      <section aria-label="Рекомендации mclo.gs">
        <p class="explain">Рекомендации сервиса (не являются гарантией совместимости всей сборки):</p>
        {#if !advice.length}<p class="explain">Сервис не предложил решений.</p>{:else}<ul class="advice">{#each advice as line}<li>{line}</li>{/each}</ul>{/if}
        {#if searchDetails.length}<ul class="advice">{#each searchDetails as detail}<li>{detail}</li>{/each}</ul>{/if}
        {#if !suggestions.length}<p class="explain">Среди проверенных версий установленного мода совпадений не найдено. Проверьте рекомендации вручную.</p>
        {:else}<ul class="conflicts">
          {#each suggestions as suggestion (suggestion.target.file + ':' + suggestion.version.id)}
            <li><span><strong>{suggestion.id}</strong> · {suggestion.jarVersion}<br /><small>{suggestion.target.file} → {suggestion.version.fileName} · Требование: {suggestion.requirement}{suggestion.pinned ? ' · текущая версия закреплена' : ''}</small></span>
              <button type="button" class="btn-secondary mini" disabled={busy || !stopped} onclick={() => versionChoice = suggestion}>Выбрать…</button></li>
          {/each}
        </ul>{/if}
      </section>
    {/if}
    {#if versionChoice}
      <div class="confirm" role="group" aria-label="Подтверждение замены версии">
        <p>Заменить {versionChoice.target.file} на {versionChoice.version.fileName} ({versionChoice.jarVersion})? {versionChoice.pinned ? 'Текущая версия закреплена. ' : ''}Новая версия будет закреплена. Проверьте остальные зависимости: mclo.gs не гарантирует совместимость всей сборки. Автоматического отката после успешной замены нет.</p>
        <button type="button" class="btn-secondary mini" disabled={busy} onclick={() => versionChoice = null}>Отмена замены</button>
        <button type="button" class="btn-primary mini" disabled={busy || !stopped} onclick={applyVersion}>{busy ? 'Установка…' : 'Подтвердить замену'}</button>
      </div>
    {/if}
    {#if loading}<p role="status">Анализ файлов…</p>
    {:else if error}<p role="alert" class="error">{error}</p>
    {:else if !files.length}<p role="status">Не найдены однозначно определённые файлы для отключения. Проверьте последний лог и версии модов вручную.</p>
    {:else}
      <p class="explain">Если подходящей версии нет или после замены ошибка осталась, можно отключить либо удалить указанный мод.</p>
      <ul class="conflicts">
        {#each files as file (file.file)}
          <li><span><strong>{file.id}</strong><br /><small>{file.file}</small></span>
            <div class="file-actions">
              <button type="button" class="btn-secondary mini" disabled={busy || mclogsLoading || !stopped} onclick={() => { fileAction = 'disable'; selected = file; }}>Отключить…</button>
              <button type="button" class="btn-secondary mini" disabled={busy || mclogsLoading || !stopped} onclick={() => { fileAction = 'delete'; selected = file; }}>Удалить…</button>
            </div></li>
        {/each}
      </ul>
    {/if}
    {#if selected}
      <div class="confirm" role="group" aria-label="Подтверждение отключения">
        {#if fileAction === 'delete'}
          <p>Удалить <strong>{selected.id}</strong> ({selected.file})? Файл будет удалён без возможности восстановления. Восстановление модов сборки может скачать его заново. Лучше сначала отключить мод.</p>
        {:else}
          <p>Отключить <strong>{selected.id}</strong> ({selected.file})? Файл будет сохранён.</p>
        {/if}
        <button type="button" class="btn-secondary mini" disabled={busy} onclick={() => selected = null}>Отмена</button>
        <button type="button" class="btn-primary mini" disabled={busy || mclogsLoading || !stopped} onclick={apply}>{busy ? 'Выполнение…' : fileAction === 'delete' ? 'Подтвердить удаление' : 'Подтвердить отключение'}</button>
      </div>
    {/if}
    <div class="modal-actions"><button type="button" class="btn-secondary" disabled={busy} onclick={close}>Закрыть</button></div>
  </Modal>
{/if}
<style>
  .explain { margin: 10px 0; font-size: 12px; line-height: 1.45; }
  .advice { margin: 6px 0 6px 20px; font-size: 12px; overflow-wrap: anywhere; }
  .conflicts { list-style: none; max-height: 30vh; overflow: auto; }
  .conflicts li { display: flex; justify-content: space-between; align-items: center; gap: 8px; border-top: 1px solid var(--border-subtle); padding: 8px 0; }
  .file-actions { display: flex; flex-wrap: wrap; gap: 5px; }
  .conflicts span { min-width: 0; overflow-wrap: anywhere; }
  .conflicts small { color: var(--text-secondary); }
  .confirm { margin-top: 10px; padding: 10px; background: var(--bg-card2); border-radius: var(--radius-md); overflow-wrap: anywhere; }
  .confirm p { margin-bottom: 8px; }
  .error { color: var(--semantic-danger); overflow-wrap: anywhere; }
</style>
