<script lang="ts">
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import type { JavaRuntime, LauncherSettings } from '../lib/types';

  interface Props {
    dataDir: string;
    cpuCores: number;
    javas: JavaRuntime[];
    settings: LauncherSettings;
    onSaveSettings: (s: LauncherSettings) => Promise<void>;
    onUpdateJavas: (list: JavaRuntime[]) => void;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let { dataDir, cpuCores, javas, settings, onSaveSettings, onUpdateJavas, onToast }: Props =
    $props();

  let draft = $state<LauncherSettings>({
    uiScale: 100,
    minimizeToTray: true,
    closeToTray: true,
    hideOnGameLaunch: false,
    defaultRamMb: 4096,
    defaultCpuLimit: 100,
    customMsClientId: '',
    playitEnabled: false,
    zerotierEnabled: false,
    companionIpcPort: 29485,
    showTooltips: true,
  });
  let installingMajor = $state<number | null>(null);
  let saving = $state(false);

  $effect(() => {
    draft = { ...settings };
  });

  async function save() {
    saving = true;
    try {
      await onSaveSettings(draft);
      onToast('Настройки лаунчера сохранены', 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      saving = false;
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
      await onSaveSettings({ ...draft });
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

      <div class="field">
        <label for="setScale">
          <span>Масштаб интерфейса</span>
          <span class="val tnum">{draft.uiScale}%</span>
        </label>
        <input id="setScale" type="range" min="80" max="150" step="5" bind:value={draft.uiScale} />
      </div>

      <div class="field">
        <label for="setRam">
          <span>RAM по умолчанию для новых профилей</span>
          <span class="val tnum">{draft.defaultRamMb} MB</span>
        </label>
        <input id="setRam" type="range" min="1024" max="16384" step="512" bind:value={draft.defaultRamMb} />
      </div>

      <div class="field">
        <label for="setCpu">
          <span>Лимит CPU по умолчанию</span>
          <span class="val tnum">{draft.defaultCpuLimit}%</span>
        </label>
        <input id="setCpu" type="range" min="20" max="100" step="5" bind:value={draft.defaultCpuLimit} />
      </div>

      <div class="row2">
        <div class="field" data-tip="Локальный порт (127.0.0.1) для диагностики и связи с модом мониторинга">
          <label for="setIpc">IPC-порт мода</label>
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
          <div class="sw-label">Сворачивать в трей при закрытии окна</div>
          <div class="sw-hint">Встроенные серверы продолжат работать в фоне</div>
        </div>
        <button type="button" aria-label="Сворачивать в трей" class="switch" class:on={draft.closeToTray} onclick={() => flip('closeToTray')}></button>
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
        <span style="max-width:260px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap" title={dataDir}>{dataDir}</span>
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
