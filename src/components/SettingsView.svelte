<script lang="ts">
  import { untrack } from 'svelte';
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import type { JavaRuntime, LauncherSettings } from '../lib/types';

  interface Props {
    dataDir: string;
    cpuCores: number;
    javas: JavaRuntime[];
    settings: LauncherSettings;
    hasEmbeddedCfKey?: boolean;
    onSaveSettings: (s: LauncherSettings) => Promise<void>;
    onUpdateJavas: (list: JavaRuntime[]) => void;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let {
    dataDir,
    cpuCores,
    javas,
    settings,
    hasEmbeddedCfKey = false,
    onSaveSettings,
    onUpdateJavas,
    onToast,
  }: Props = $props();

  let draft = $state<LauncherSettings>(untrack(() => ({ ...settings })));
  let installingMajor = $state<number | null>(null);
  let saving = $state(false);
  let showCfKey = $state(false);
  let portChanged = $derived(draft.companionIpcPort !== settings.companionIpcPort);

  async function save() {
    if (!Number.isInteger(draft.companionIpcPort) || draft.companionIpcPort < 1024 || draft.companionIpcPort > 65535) {
      onToast('IPC-порт должен быть целым числом от 1024 до 65535', 'err');
      return;
    }
    saving = true;
    try {
      const prevPort = settings.companionIpcPort;
      draft.curseforgeApiKey = draft.curseforgeApiKey.trim();
      await onSaveSettings({ ...draft });
      if (draft.companionIpcPort !== prevPort) {
        onToast('Настройки сохранены (новый IPC-порт применится после перезапуска)', 'info');
      } else {
        onToast('Настройки лаунчера сохранены', 'ok');
      }
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      saving = false;
    }
  }

  async function onScaleInput() {
    await api.previewUiScale(draft.uiScale).catch(() => {});
  }

  async function commitUiScale(nextScale?: number) {
    if (typeof nextScale === 'number') {
      draft.uiScale = nextScale;
      await api.previewUiScale(nextScale).catch(() => {});
    }
    try {
      await onSaveSettings({ ...settings, uiScale: draft.uiScale });
    } catch (e) {
      onToast(String(e), 'err');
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
      await onSaveSettings({ ...settings, showTooltips: draft.showTooltips });
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function toggleAutoUpdateModsImmediate() {
    draft.autoUpdateMods = !draft.autoUpdateMods;
    try {
      await onSaveSettings({ ...settings, autoUpdateMods: draft.autoUpdateMods });
    } catch (e) {
      onToast(String(e), 'err');
    }
  }
</script>

<div class="view-scroll">
  <div class="grid2">
    <div class="card">
        <h3>
          <span>Системные настройки и трей</span>
          <button type="button" class="btn-secondary mini" style="border-color:var(--accent-primary);color:var(--accent-primary)" disabled={saving} onclick={save}>
            {saving ? '...' : 'Сохранить'}
          </button>
        </h3>

      <div class="field" data-tip="Меняет масштаб интерфейса WebView2 (применяется и сохраняется сразу)">
        <div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:5px">
          <label for="setScale" style="margin-bottom:0">Масштаб интерфейса</label>
          <span style="display:inline-flex;align-items:center;gap:6px">
            {#if draft.uiScale !== 100}
              <button type="button" class="btn-secondary mini" style="height:20px;padding:0 6px;font-size:10px" onclick={() => commitUiScale(100)}>
                100%
              </button>
            {/if}
            <span class="val tnum" style="color:var(--accent-primary);font-family:var(--mono);font-size:11px;font-weight:700">{draft.uiScale}%</span>
          </span>
        </div>
        <input id="setScale" type="range" min="80" max="150" step="5" bind:value={draft.uiScale} oninput={onScaleInput} onchange={() => commitUiScale()} />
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

      <div class="field" data-tip="Ключ Organization API Key с console.curseforge.com. Если ключ встроен при сборке лаунчера (CURSEFORGE_API_KEY), все пользователи качают моды сразу без заполнения этого поля.">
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
        <div style="display:flex;gap:6px">
          <input
            id="setCfKey"
            class="inp mono"
            type={showCfKey ? 'text' : 'password'}
            placeholder={hasEmbeddedCfKey ? 'Пусто = встроенный ключ лаунчера' : '$2a$10$...'}
            autocomplete="off"
            spellcheck="false"
            bind:value={draft.curseforgeApiKey}
          />
          {#if (draft.curseforgeApiKey || '').trim() !== (settings.curseforgeApiKey || '').trim()}
            <button
              type="button"
              class="btn-primary mini"
              style="height:32px;padding:0 10px;white-space:nowrap"
              disabled={saving}
              onclick={save}
            >
              Применить
            </button>
          {/if}
        </div>
      </div>

      <div class="switch-row" data-tip="При наведении на неочевидные кнопки и опции показывает краткую подсказку; применяется сразу">
        <div>
          <div class="sw-label">Показывать подсказки при наведении</div>
          <div class="sw-hint">Краткие пояснения для неочевидных параметров (вкл/выкл сразу)</div>
        </div>
        <button type="button" aria-label="Показывать подсказки при наведении" class="switch" class:on={draft.showTooltips} onclick={toggleTooltipsImmediate}></button>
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
    </div>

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
