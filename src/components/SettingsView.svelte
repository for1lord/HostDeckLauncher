<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import type { JavaRuntime, LauncherSettings } from '../lib/types';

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
  let keyInput: HTMLInputElement;
  onMount(() => { if (onReturnToCatalog) keyInput.focus(); });
  let showCfKey = $state(false);
  let keyRequired = $derived(Boolean(onReturnToCatalog) && !hasEmbeddedCfKey);
  let portChanged = $derived(draft.companionIpcPort !== settings.companionIpcPort);

  async function save() {
    if (saving) return;
    if (!Number.isInteger(draft.companionIpcPort) || draft.companionIpcPort < 1024 || draft.companionIpcPort > 65535) {
      onToast('IPC-порт должен быть целым числом от 1024 до 65535', 'err');
      return;
    }
    saving = true;
    try {
      const prevPort = settings.companionIpcPort;
      draft.curseforgeApiKey = draft.curseforgeApiKey.trim();
      // Scale and the immediate switches have their own commits. Don't write
      // an old copy of them (or the sidebar state) with this form.
      await onSaveSettings({
        curseforgeApiKey: draft.curseforgeApiKey,
        defaultRamMb: draft.defaultRamMb,
        defaultCpuLimit: draft.defaultCpuLimit,
        companionIpcPort: draft.companionIpcPort,
        customMsClientId: draft.customMsClientId,
        minimizeToTray: draft.minimizeToTray,
        closeToTray: draft.closeToTray,
        hideOnGameLaunch: draft.hideOnGameLaunch,
      });
      if (draft.companionIpcPort !== prevPort) {
        onToast('Настройки сохранены (новый IPC-порт применится после перезапуска)', 'info');
      } else {
        onToast('Настройки лаунчера сохранены', 'ok');
      }
      onReturnToCatalog?.();
    } catch (e) {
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
    try {
      await onSaveSettings({ uiScale: value });
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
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

  function flip(key: 'minimizeToTray' | 'closeToTray' | 'hideOnGameLaunch') {
    draft[key] = !draft[key];
  }

  async function toggleTooltipsImmediate() {
    draft.showTooltips = !draft.showTooltips;
    try {
      await onSaveSettings({ showTooltips: draft.showTooltips });
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  let savingRepair = $state(false);
  async function toggleClientRepair() {
    if (savingRepair) return;
    savingRepair = true;
    try {
      await onSaveSettings({ repairClientPackMods: !settings.repairClientPackMods });
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      savingRepair = false;
    }
  }

  async function toggleAutoUpdateModsImmediate() {
    draft.autoUpdateMods = !draft.autoUpdateMods;
    try {
      await onSaveSettings({ autoUpdateMods: draft.autoUpdateMods });
    } catch (e) {
      onToast(String(e), 'err');
    }
  }
</script>

<div class="view-scroll settings-view">
  <div class="card" style="margin-bottom:12px">
    <h3>Обновление лаунчера</h3>
    <p class="hint">Текущая версия: {appVersion ?? 'неизвестна'}. Новые стабильные релизы проверяются на GitHub при запуске.</p>
    <button type="button" class="btn-secondary" disabled={checkingLauncherRelease} onclick={onCheckLauncherRelease}>
      {checkingLauncherRelease ? 'Проверка...' : 'Проверить обновления'}
    </button>
  </div>
  <div class="settings-stack">
    <form class="card" onsubmit={(e) => { e.preventDefault(); void save(); }}>
      <h3 style="flex-wrap:wrap">
        <span>Настройки лаунчера</span>
        <button type="submit" class="btn-primary" disabled={saving || (keyRequired && !draft.curseforgeApiKey.trim())}>
          {saving ? 'Сохранение...' : onReturnToCatalog ? 'Сохранить и вернуться в каталог' : 'Сохранить'}
        </button>
      </h3>

      <div class="field">
        <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:5px">
          <label for="setCfKey" style="margin-bottom:0">
            API-ключ CurseForge {hasEmbeddedCfKey ? '(опц. замена)' : '(CurseForge for Studios)'}
          </label>
          <span style="display:inline-flex;align-items:center;gap:6px">
            {#if hasEmbeddedCfKey && !(draft.curseforgeApiKey || '').trim()}
              <span style="font-size:10.5px;color:var(--semantic-success);font-weight:600">
                Встроен в сборку
              </span>
            {/if}
            <button
              type="button"
              class="btn-secondary mini"
              style="height:20px;padding:0 7px;font-size:10px"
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
        />
        <p class="hint" id="cfKeyHelp">Organization API Key из console.curseforge.com. Ключ хранится в настройках на этом компьютере.</p>
      </div>

      <div class="field" data-tip="Отпустите ползунок, чтобы применить масштаб. Стрелки меняют его с шагом 5%.">
        <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:5px">
          <label for="setScale" style="margin-bottom:0">Масштаб интерфейса</label>
          <span style="display:inline-flex;align-items:center;gap:6px">
            <button type="button" class="btn-secondary mini" style="height:20px;padding:0 6px;font-size:10px"
              aria-label="Сбросить масштаб до 100%" disabled={scale === 100} onclick={() => commitUiScale(100)}>
              Сбросить до 100%
            </button>
            <span class="val tnum" style="min-width:4ch;text-align:right;color:var(--accent-primary);font-family:var(--mono);font-size:11px;font-weight:700">{scale}%</span>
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
        <input id="setRam" type="range" min="1024" max="16384" step="512" bind:value={draft.defaultRamMb} />
      </div>

      <div class="field" data-tip="Подставляется по умолчанию при создании новых профилей Minecraft и серверов">
        <label for="setCpu">
          <span>Лимит CPU по умолчанию</span>
          <span class="val tnum">{draft.defaultCpuLimit}%</span>
        </label>
        <input id="setCpu" type="range" min="20" max="100" step="5" bind:value={draft.defaultCpuLimit} />
      </div>

      <div class="row2">
        <div class="field" data-tip="Локальный порт (127.0.0.1) для диагностики и связи с модом мониторинга (требуется перезапуск)">
          <label for="setIpc">IPC-порт мода {portChanged ? '(нужен рестарт)' : ''}</label>
          <input id="setIpc" class="inp mono" type="number" min="1024" max="65535" bind:value={draft.companionIpcPort} />
        </div>
        <div class="field" data-tip="Опциональный Azure Client ID для входа по Device Code (пусто = встроенный Microsoft Live ID)">
          <label for="setCid">Custom Azure Client ID (опц.)</label>
          <input id="setCid" class="inp mono" placeholder="Пусто = встроенный Live ID" bind:value={draft.customMsClientId} />
        </div>
      </div>

      <div class="switch-row" data-tip="При наведении на неочевидные кнопки и опции показывает краткую подсказку; применяется сразу">
        <div>
          <div class="sw-label">Показывать подсказки при наведении</div>
          <div class="sw-hint">Краткие пояснения для неочевидных параметров (вкл/выкл сразу)</div>
        </div>
        <button type="button" aria-label="Показывать подсказки при наведении" class="switch" class:on={draft.showTooltips} onclick={toggleTooltipsImmediate}></button>
      </div>

      <div class="switch-row">
        <div>
          <div class="sw-label">Восстанавливать недостающие моды сборки</div>
          <div class="sw-hint">Перед запуском клиента возвращает файлы исходной версии. Не обновляет моды и не включает отключённые.</div>
        </div>
        <button type="button" aria-label="Восстанавливать недостающие моды сборки" aria-pressed={settings.repairClientPackMods}
          disabled={savingRepair} class="switch" class:on={settings.repairClientPackMods} onclick={toggleClientRepair}></button>
      </div>

      <div class="switch-row" data-tip="Перед запуском клиента или сервера проверяет и обновляет установленные моды с Modrinth/CurseForge">
        <div>
          <div class="sw-label">Автообновление модов перед запуском</div>
          <div class="sw-hint">Проверяет и скачивает свежие совместимые версии модов при старте игры или сервера</div>
        </div>
        <button type="button" aria-label="Автообновление модов перед запуском" class="switch" class:on={draft.autoUpdateMods} onclick={toggleAutoUpdateModsImmediate}></button>
      </div>

      <div class="switch-row">
        <div>
          <div class="sw-label">Сворачивать в трей при закрытии окна</div>
          <div class="sw-hint">Встроенные серверы продолжат работать в фоне</div>
        </div>
        <button type="button" aria-label="Сворачивать в трей при закрытии" class="switch" class:on={draft.closeToTray} onclick={() => flip('closeToTray')}></button>
      </div>

      <div class="switch-row" data-tip="При нажатии на стандартную кнопку минимизации окно прячется в трей Windows">
        <div>
          <div class="sw-label">Убирать в трей при сворачивании окна</div>
          <div class="sw-hint">Кнопка «_» свернёт лаунчер с панели задач в системный трей</div>
        </div>
        <button type="button" aria-label="Убирать в трей при сворачивании" class="switch" class:on={draft.minimizeToTray} onclick={() => flip('minimizeToTray')}></button>
      </div>

      <div class="switch-row" data-tip="Прячет окно на время игры и автоматически восстанавливает после закрытия Minecraft">
        <div>
          <div class="sw-label">Скрывать лаунчер при запуске Minecraft</div>
          <div class="sw-hint">Окно вернётся автоматически после выхода из игры</div>
        </div>
        <button type="button" aria-label="Скрывать при запуске игры" class="switch" class:on={draft.hideOnGameLaunch} onclick={() => flip('hideOnGameLaunch')}></button>
      </div>

      <div class="kv" style="margin-top:8px">
        <span>Логических потоков CPU</span>
        <span class="tnum">{cpuCores}</span>
      </div>
      <div class="kv">
        <span>Директория данных</span>
        <span style="display:inline-flex;align-items:center;gap:6px;min-width:0">
          <span style="max-width:190px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap" title={dataDir}>{dataDir}</span>
          <button type="button" class="btn-secondary mini" style="height:22px;padding:0 7px;font-size:10.5px" onclick={openDataFolder}>Открыть</button>
        </span>
      </div>
    </form>

    <div class="card">
      <h3>Менеджер Java (Adoptium Temurin)</h3>
      <p class="hint" style="margin-bottom:12px">
        Автоподбор по версии игры (Java 8 для 1.16 и ниже, Java 17 для 1.17–1.20.4, Java 21 для 1.20.5+). Можно скачать нужную версию в один клик.
      </p>

      <div style="display:flex;gap:8px;flex-wrap:wrap;margin-bottom:14px">
        {#each [8, 17, 21, 25] as mj}
          <button
            type="button"
            class="btn-secondary"
            disabled={installingMajor !== null}
            data-tip={mj === 8
              ? 'Нужна для старых версий Minecraft 1.16 и ниже'
              : mj === 17
                ? 'Подходит для Minecraft 1.17 – 1.20.4'
                : 'Рекомендуется для Minecraft 1.20.5 и новее'}
            onclick={() => downloadJava(mj)}
          >
            {@html ICONS.download}
            <span>{installingMajor === mj ? `Скачивание Java ${mj}...` : `Скачать JDK ${mj}`}</span>
          </button>
        {/each}
      </div>

      {#if javas.length === 0}
        <div class="hint">Установленные Java Runtime не найдены. Нажмите кнопку выше для установки JDK 21.</div>
      {:else}
        {#each javas as j}
          <div class="inst-item">
            <div style="min-width:0">
              <div class="nm">
                {j.label}
                <span style="color:var(--accent-primary);font-size:10px;margin-left:6px">Java {j.major}</span>
              </div>
              <div class="sz" title={j.path}>{j.path}</div>
            </div>
            <span class="badge" class:on={j.managed} class:off={!j.managed} style="margin-left:auto">
              {j.managed ? 'HostDeck' : 'Система'}
            </span>
          </div>
        {/each}
      {/if}
    </div>
  </div>
</div>

<style>
  .settings-view > .card, .settings-stack {
    width: 100%;
    max-width: 600px;
    margin-inline: auto;
  }
  .settings-stack { display: grid; grid-template-columns: minmax(0, 1fr); gap: 12px; align-items: start; }
</style>
