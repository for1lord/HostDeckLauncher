<script lang="ts">
  import { onDestroy, onMount, untrack } from 'svelte';
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import type { JavaRuntime, LauncherSettings } from '../lib/types';
  import Switch from './Switch.svelte';

  interface Props {
    dataDir: string;
    appVersion: string | null;
    checkingLauncherRelease: boolean;
    onCheckLauncherRelease: () => void;
    cpuCores: number;
    javas: JavaRuntime[];
    settings: LauncherSettings;
    hasEmbeddedCfKey?: boolean;
    onSaveSettings: (patch: Partial<LauncherSettings>) => Promise<void>;
    onReturnToCatalog?: () => void;
    onUpdateJavas: (list: JavaRuntime[]) => void;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let {
    dataDir,
    appVersion,
    checkingLauncherRelease,
    onCheckLauncherRelease,
    cpuCores,
    javas,
    settings,
    hasEmbeddedCfKey = false,
    onSaveSettings,
    onReturnToCatalog,
    onUpdateJavas,
    onToast,
  }: Props = $props();

  let draft = $state<LauncherSettings>(untrack(() => ({ ...settings })));
  let installingMajor = $state<number | null>(null);
  let saving = $state(false);
  let pendingSaves = $state(0);
  let saveFlash = $state<'' | 'saved' | 'error'>('');
  let flashTimer: ReturnType<typeof setTimeout> | null = null;
  let keyInput: HTMLInputElement;
  onMount(() => { if (onReturnToCatalog) keyInput.focus(); });
  let showCfKey = $state(false);
  let keyRequired = $derived(Boolean(onReturnToCatalog) && !hasEmbeddedCfKey);
  let portChanged = $derived(draft.companionIpcPort !== settings.companionIpcPort);
  let saveMessage = $derived(
    pendingSaves > 0
      ? 'Сохранение…'
      : saveFlash === 'saved'
        ? 'Сохранено'
        : saveFlash === 'error'
          ? 'Ошибка сохранения'
          : 'Изменения сохраняются автоматически'
  );

  function flash(kind: 'saved' | 'error') {
    saveFlash = kind;
    if (flashTimer) clearTimeout(flashTimer);
    if (kind === 'saved') flashTimer = setTimeout(() => { saveFlash = ''; }, 2000);
  }

  function validPort(value: number) {
    return Number.isInteger(value) && value >= 1024 && value <= 65535;
  }

  function revert(keys: (keyof LauncherSettings)[]) {
    for (const key of keys) {
      (draft as unknown as Record<string, unknown>)[key] = settings[key];
    }
  }

  async function persist(patch: Partial<LauncherSettings>, revertKeys: (keyof LauncherSettings)[]) {
    if (patch.companionIpcPort !== undefined && !validPort(patch.companionIpcPort)) {
      onToast('IPC-порт должен быть целым числом от 1024 до 65535', 'err');
      revert(['companionIpcPort']);
      return;
    }
    pendingSaves++;
    saveFlash = '';
    try {
      await onSaveSettings(patch);
      flash('saved');
    } catch (e) {
      revert(revertKeys);
      flash('error');
      onToast(String(e), 'err');
    } finally {
      pendingSaves--;
    }
  }

  async function commitField<K extends keyof LauncherSettings>(key: K) {
    if (key === 'curseforgeApiKey' && onReturnToCatalog) return;
    let value = draft[key];
    if (key === 'curseforgeApiKey' || key === 'customMsClientId') {
      value = String(value ?? '').trim() as LauncherSettings[K];
      (draft as unknown as Record<string, unknown>)[key] = value;
    }
    if (key === 'companionIpcPort' && !validPort(Number(value))) {
      onToast('IPC-порт должен быть целым числом от 1024 до 65535', 'err');
      revert(['companionIpcPort']);
      return;
    }
    if (value === settings[key]) return;
    await persist({ [key]: value } as Partial<LauncherSettings>, [key]);
  }

  async function toggleSetting(key: 'showTooltips' | 'repairClientPackMods' | 'autoUpdateMods' | 'closeToTray' | 'minimizeToTray' | 'hideOnGameLaunch') {
    const next = !draft[key];
    draft[key] = next;
    await persist({ [key]: next }, [key]);
  }

  function settingsPatch(): Partial<LauncherSettings> {
    draft.curseforgeApiKey = draft.curseforgeApiKey.trim();
    return {
      curseforgeApiKey: draft.curseforgeApiKey,
      defaultRamMb: draft.defaultRamMb,
      defaultCpuLimit: draft.defaultCpuLimit,
      companionIpcPort: draft.companionIpcPort,
      customMsClientId: draft.customMsClientId.trim(),
      minimizeToTray: draft.minimizeToTray,
      closeToTray: draft.closeToTray,
      hideOnGameLaunch: draft.hideOnGameLaunch,
      showTooltips: draft.showTooltips,
      repairClientPackMods: draft.repairClientPackMods,
      autoUpdateMods: draft.autoUpdateMods,
    };
  }

  async function saveAndReturn() {
    if (saving) return;
    if (keyRequired && !draft.curseforgeApiKey.trim()) return;
    if (!validPort(draft.companionIpcPort)) {
      onToast('IPC-порт должен быть целым числом от 1024 до 65535', 'err');
      return;
    }
    saving = true;
    try {
      const prevPort = settings.companionIpcPort;
      await onSaveSettings(settingsPatch());
      flash('saved');
      if (draft.companionIpcPort !== prevPort) {
        onToast('Настройки сохранены (новый IPC-порт применится после перезапуска)', 'info');
      } else {
        onToast('Настройки лаунчера сохранены', 'ok');
      }
      onReturnToCatalog?.();
    } catch (e) {
      flash('error');
      onToast(String(e), 'err');
    } finally {
      saving = false;
    }
  }

  let scaleDraft = $state<number | null>(null);
  let scale = $derived(scaleDraft ?? settings.uiScale);
  let scaleEdit = 0;

  // Zooming during `input` resizes the range under the pointer. Keep its
  // geometry fixed until the native `change` (release or keyboard step).
  function stageScale(value: number) {
    scaleDraft = value;
    return ++scaleEdit;
  }

  async function commitUiScale(value: number) {
    const edit = stageScale(value);
    pendingSaves++;
    saveFlash = '';
    try {
      await onSaveSettings({ uiScale: value });
      flash('saved');
    } catch (e) {
      flash('error');
      onToast(String(e), 'err');
    } finally {
      pendingSaves--;
      // Show the last successful setting unless a newer edit is on screen.
      if (edit === scaleEdit) scaleDraft = null;
    }
  }

  async function openDataFolder() {
    try {
      await api.openDataDir();
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function downloadJava(major: number) {
    installingMajor = major;
    try {
      const updated = await api.installJava(major);
      onUpdateJavas(updated);
      onToast(`Eclipse Temurin JDK ${major} установлен`, 'ok');
    } catch (e) {
      onToast(`Ошибка установки Java ${major}: ${e}`, 'err');
    } finally {
      installingMajor = null;
    }
  }

  onDestroy(() => {
    if (flashTimer) clearTimeout(flashTimer);
  });
</script>

<div class="view-scroll settings-view">
  <div class="settings-stack">
    <form class="card" onsubmit={(e) => { e.preventDefault(); if (onReturnToCatalog) void saveAndReturn(); }}>
      <h3 style="flex-wrap:wrap">
        <span>Настройки лаунчера</span>
        {#if onReturnToCatalog}
          <button type="submit" class="btn-primary" disabled={saving || (keyRequired && !draft.curseforgeApiKey.trim())} aria-busy={saving}>
            {saving ? 'Сохранение...' : 'Сохранить и вернуться в каталог'}
          </button>
        {/if}
      </h3>
      <p class="hint save-state" aria-live="polite">{saveMessage}</p>

      <div class="field">
        <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:5px">
          <label for="setCfKey" style="margin-bottom:0">
            API-ключ CurseForge {hasEmbeddedCfKey ? '(опц. замена)' : '(CurseForge for Studios)'}
          </label>
          <span style="display:inline-flex;align-items:center;gap:6px">
            {#if hasEmbeddedCfKey && !(draft.curseforgeApiKey || '').trim()}
              <span style="font-size:11px;color:var(--semantic-success);font-weight:600">
                Встроен в сборку
              </span>
            {/if}
            <button
              type="button"
              class="btn-secondary mini"
              style="height:20px;padding:0 7px;font-size:11px"
              onclick={() => (showCfKey = !showCfKey)}
            >
              {showCfKey ? 'Скрыть' : 'Показать'}
            </button>
          </span>
        </div>
        <input
          id="setCfKey"
          bind:this={keyInput}
          class="inp mono"
          type={showCfKey ? 'text' : 'password'}
          placeholder={hasEmbeddedCfKey ? 'Пусто = встроенный ключ лаунчера' : '$2a$10$...'}
          autocomplete="off"
          spellcheck="false"
          aria-describedby="cfKeyHelp"
          required={keyRequired}
          bind:value={draft.curseforgeApiKey}
          onchange={() => commitField('curseforgeApiKey')}
        />
        <p id="cfKeyHelp" class="hint" style="margin-top:4px">Organization API Key с console.curseforge.com. Ключ хранится на этом компьютере.</p>
      </div>

      <div class="field" data-tip="Отпустите ползунок, чтобы применить масштаб. Стрелки меняют его с шагом 5%.">
        <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:5px">
          <label for="setScale" style="margin-bottom:0">Масштаб интерфейса</label>
          <span style="display:inline-flex;align-items:center;gap:6px">
            <button type="button" class="btn-secondary mini" style="height:20px;padding:0 6px;font-size:11px"
              aria-label="Сбросить масштаб до 100%" disabled={scale === 100} onclick={() => commitUiScale(100)}>
              Сбросить до 100%
            </button>
            <span class="val tnum" style="min-width:4ch;text-align:right;color:var(--text-primary);font-family:var(--mono);font-size:11px;font-weight:700">{scale}%</span>
          </span>
        </div>
        <input id="setScale" type="range" min="80" max="150" step="5" value={scale} aria-valuetext={`${scale}%`}
          oninput={(e) => stageScale(e.currentTarget.valueAsNumber)}
          onchange={(e) => commitUiScale(e.currentTarget.valueAsNumber)}
          onpointercancel={() => (scaleDraft = null)} />
      </div>

      <div class="field">
        <label for="setRam">
          <span>RAM по умолчанию для новых профилей</span>
          <span class="val tnum">{draft.defaultRamMb} MB</span>
        </label>
        <input id="setRam" type="range" min="1024" max="16384" step="512" bind:value={draft.defaultRamMb}
          onchange={() => commitField('defaultRamMb')} />
      </div>

      <div class="field" data-tip="Подставляется по умолчанию при создании новых профилей Minecraft и серверов">
        <label for="setCpu">
          <span>Лимит CPU по умолчанию</span>
          <span class="val tnum">{draft.defaultCpuLimit}%</span>
        </label>
        <input id="setCpu" type="range" min="20" max="100" step="5" bind:value={draft.defaultCpuLimit}
          onchange={() => commitField('defaultCpuLimit')} />
      </div>

      <div class="row2">
        <div class="field" data-tip="Локальный порт (127.0.0.1) для диагностики и связи с модом мониторинга (требуется перезапуск)">
          <label for="setIpc">IPC-порт мода {portChanged ? '(нужен рестарт)' : ''}</label>
          <input id="setIpc" class="inp mono" type="number" min="1024" max="65535" bind:value={draft.companionIpcPort}
            onchange={() => commitField('companionIpcPort')} />
        </div>
        <div class="field" data-tip="Опциональный Azure Client ID для входа по Device Code (пусто = встроенный Microsoft Live ID)">
          <label for="setCid">Custom Azure Client ID (опц.)</label>
          <input id="setCid" class="inp mono" placeholder="Пусто = встроенный Live ID" bind:value={draft.customMsClientId}
            onchange={() => commitField('customMsClientId')} />
        </div>
      </div>

      <div class="switch-row" data-tip="При наведении на неочевидные кнопки и опции показывает краткую подсказку; применяется сразу">
        <div>
          <div class="sw-label">Показывать подсказки при наведении</div>
        </div>
        <Switch checked={draft.showTooltips} label="Показывать подсказки при наведении" onToggle={() => toggleSetting('showTooltips')} />
      </div>

      <div class="switch-row" data-tip="Перед запуском клиента возвращает файлы исходной версии. Не обновляет моды и не включает отключённые.">
        <div>
          <div class="sw-label">Восстанавливать недостающие моды сборки</div>
        </div>
        <Switch checked={draft.repairClientPackMods} label="Восстанавливать недостающие моды сборки" onToggle={() => toggleSetting('repairClientPackMods')} />
      </div>

      <div class="switch-row" data-tip="Перед запуском клиента или сервера проверяет и обновляет установленные моды с Modrinth/CurseForge">
        <div>
          <div class="sw-label">Автообновление модов перед запуском</div>
        </div>
        <Switch checked={draft.autoUpdateMods} label="Автообновление модов перед запуском" onToggle={() => toggleSetting('autoUpdateMods')} />
      </div>

      <div class="switch-row" data-tip="При закрытии окно прячется в системный трей. Встроенные серверы продолжат работать в фоне.">
        <div>
          <div class="sw-label">Сворачивать в трей при закрытии окна</div>
        </div>
        <Switch checked={draft.closeToTray} label="Сворачивать в трей при закрытии" onToggle={() => toggleSetting('closeToTray')} />
      </div>

      <div class="switch-row" data-tip="При нажатии на стандартную кнопку минимизации окно прячется в трей Windows">
        <div>
          <div class="sw-label">Убирать в трей при сворачивании окна</div>
        </div>
        <Switch checked={draft.minimizeToTray} label="Убирать в трей при сворачивании" onToggle={() => toggleSetting('minimizeToTray')} />
      </div>

      <div class="switch-row" data-tip="Прячет окно на время игры и автоматически восстанавливает после закрытия Minecraft">
        <div>
          <div class="sw-label">Скрывать лаунчер при запуске Minecraft</div>
        </div>
        <Switch checked={draft.hideOnGameLaunch} label="Скрывать при запуске игры" onToggle={() => toggleSetting('hideOnGameLaunch')} />
      </div>

      <div class="kv" style="margin-top:8px">
        <span>Логических потоков CPU</span>
        <span class="tnum">{cpuCores}</span>
      </div>
      <div class="kv">
        <span>Директория данных</span>
        <span style="display:inline-flex;align-items:center;gap:6px;min-width:0">
          <span style="max-width:190px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap" data-tip={dataDir}>{dataDir}</span>
          <button type="button" class="btn-secondary mini" style="height:22px;padding:0 7px;font-size:11px" onclick={openDataFolder}>Открыть</button>
        </span>
      </div>
    </form>

    <div class="card">
      <h3>Менеджер Java (Adoptium Temurin)</h3>
      <p class="hint" style="margin:-6px 0 12px">
        Java 8 — до 1.16.5, 17 — для 1.18–1.20.4, 21 — для 1.20.5–1.21.x, 25 — с 26.1. Для серверных ядер требования могут отличаться.
      </p>

      <div style="display:flex;gap:8px;flex-wrap:wrap;margin-bottom:14px">
        {#each [8, 11, 16, 17, 21, 25] as mj}
          <button
            type="button"
            class="btn-secondary"
            disabled={installingMajor !== null}
            onclick={() => downloadJava(mj)}
          >
            {@html ICONS.download}
            <span>{installingMajor === mj ? `Скачивание Java ${mj}...` : `Скачать Java ${mj}`}</span>
          </button>
        {/each}
      </div>

      {#if javas.length === 0}
        <div class="hint">Java не найдена. Выберите версию выше или запустите профиль для автоматической установки.</div>
      {:else}
        {#each javas as j}
          <div class="inst-item">
            <div style="min-width:0">
              <div class="nm">
                {j.label}
                <span style="color:var(--text-primary);font-size:11px;margin-left:6px">Java {j.major}</span>
              </div>
              <div class="sz" data-tip={j.path}>{j.path}</div>
            </div>
            <span class="badge" class:on={j.managed} class:off={!j.managed} style="margin-left:auto">
              {j.managed ? 'HostDeck' : 'Система'}
            </span>
          </div>
        {/each}
      {/if}
    </div>

    <div class="card">
      <h3>Обновление лаунчера</h3>
      <div style="display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap">
        <p class="hint" style="flex:1;min-width:180px">Текущая версия: {appVersion ?? 'неизвестна'}. Новые стабильные релизы проверяются на GitHub при запуске.</p>
        <button type="button" class="btn-secondary mini" disabled={checkingLauncherRelease} onclick={onCheckLauncherRelease} aria-busy={checkingLauncherRelease}>
          {checkingLauncherRelease ? 'Проверка...' : 'Проверить обновления'}
        </button>
      </div>
    </div>
  </div>
</div>

<style>
  .settings-stack {
    width: 100%;
    max-width: 600px;
    margin-inline: auto;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 12px;
    align-items: start;
  }
  .save-state { margin: -6px 0 12px; }
</style>
