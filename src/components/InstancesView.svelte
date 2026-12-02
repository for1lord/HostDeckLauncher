<script lang="ts">
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import { autoUpdateModsBeforeLaunch } from '../lib/modUpdater';
  import type { InstalledMod, Instance, JavaRuntime, PendingCfFile, ServerEntry } from '../lib/types';

  interface Props {
    instance: Instance | null;
    autoUpdateMods?: boolean;
    pendingRefreshTick?: number;
    dragHovering?: boolean;
    companionServer: ServerEntry | null;
    javas: JavaRuntime[];
    logs: string;
    onClearLogs: () => void;
    onRefreshInstance: (inst: Instance) => void;
    onDeleted: (id: string) => void;
    onSyncedCompanion: (instId: string, srv: ServerEntry, synced: number, skipped: number) => void;
    onOpenCreateModal: () => void;
    onImportArchive: () => void;
    onOpenCatalogFor: (projectType: string) => void;
    onOpenServer: (serverId: number) => void;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let {
    instance,
    autoUpdateMods = false,
    pendingRefreshTick = 0,
    dragHovering = false,
    companionServer,
    javas,
    logs,
    onClearLogs,
    onRefreshInstance,
    onDeleted,
    onSyncedCompanion,
    onOpenCreateModal,
    onImportArchive,
    onOpenCatalogFor,
    onOpenServer,
    onToast,
  }: Props = $props();

  let draft = $state<Instance | null>(null);
  let saving = $state(false);
  let syncing = $state(false);
  let exporting = $state(false);
  let confirmDelete = $state(false);
  let deleteTimer: ReturnType<typeof setTimeout> | null = null;
  let contentTab = $state<'mod' | 'shader' | 'resourcepack' | 'datapack' | 'modpack'>('mod');
  let installed = $state<InstalledMod[]>([]);
  let loadingContent = $state(false);
  let pendingCf = $state<PendingCfFile[]>([]);
  let collectingPending = $state(false);
  let queueActive = $state(false);
  let queueCurrentFileId = $state<number | null>(null);
  let autoScanBusy = false;

  $effect(() => {
    draft = instance ? { ...instance } : null;
  });

  $effect(() => {
    const id = instance?.id;
    const pt = contentTab;
    void pendingRefreshTick;
    if (!id) {
      installed = [];
      pendingCf = [];
      return;
    }
    loadPendingCf(id);
    if (pt === 'modpack') {
      installed = [];
      return;
    }
    loadContent(id, pt);
  });

  $effect(() => {
    if (!instance?.id) {
      queueActive = false;
      queueCurrentFileId = null;
    }
  });

  // Авто-сканирование Downloads каждые 2.5с и при возврате фокуса, пока есть pendingCf
  $effect(() => {
    const id = instance?.id;
    const hasPending = pendingCf.length > 0;
    if (!id || !hasPending) return;

    const runAutoScan = () => {
      void collectFromDownloads(true);
    };
    const timer = setInterval(runAutoScan, 2500);
    window.addEventListener('focus', runAutoScan);
    return () => {
      clearInterval(timer);
      window.removeEventListener('focus', runAutoScan);
    };
  });

  async function loadPendingCf(instId: string) {
    try {
      pendingCf = await api.getPendingCfFiles(instId);
    } catch {
      pendingCf = [];
    }
  }

  async function collectFromDownloads(silent = false) {
    if (!instance || autoScanBusy) return;
    autoScanBusy = true;
    if (!silent) collectingPending = true;
    try {
      const res = await api.collectPendingCfFromDownloads(instance.id, silent);
      pendingCf = res.remaining;
      if (res.collected > 0) {
        onToast(`Автоперенесено из Загрузок: ${res.collected} файл(ов)`, 'ok');
        if (contentTab !== 'modpack') {
          await loadContent(instance.id, contentTab);
        }
        if (queueActive) {
          if (res.remaining.length === 0) {
            queueActive = false;
            queueCurrentFileId = null;
            onToast('Все недостающие моды скачаны и установлены!', 'ok');
          } else if (
            queueCurrentFileId !== null &&
            !res.remaining.some((x) => x.fileId === queueCurrentFileId)
          ) {
            const next = res.remaining[0];
            queueCurrentFileId = next.fileId;
            setTimeout(() => {
              if (queueActive) {
                void openPendingUrl(next.downloadUrl || next.pageUrl);
              }
            }, 400);
          }
        }
      } else if (!silent) {
        onToast('В папке «Загрузки» (Downloads) пока нет совпадающих файлов', 'info');
      }
    } catch (e) {
      if (!silent) onToast(String(e), 'err');
    } finally {
      autoScanBusy = false;
      if (!silent) collectingPending = false;
    }
  }

  async function openPendingUrl(url: string) {
    try {
      await api.openExternalTarget(url);
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function toggleBrowserQueue() {
    if (queueActive) {
      queueActive = false;
      queueCurrentFileId = null;
      return;
    }
    if (pendingCf.length === 0) return;
    queueActive = true;
    const first = pendingCf[0];
    queueCurrentFileId = first.fileId;
    await openPendingUrl(first.downloadUrl || first.pageUrl);
  }

  async function dismissPending() {
    if (!instance) return;
    queueActive = false;
    queueCurrentFileId = null;
    await api.dismissPendingCfFiles(instance.id);
    pendingCf = [];
  }

  async function loadContent(instId: string, pt: string) {
    loadingContent = true;
    try {
      installed = await api.listInstalledContent('instance', instId, pt);
    } catch {
      installed = [];
    } finally {
      loadingContent = false;
    }
  }

  function formatPlayTime(sec: number): string {
    const m = Math.floor(sec / 60);
    const h = Math.floor(m / 60);
    if (h > 0) return `${h}ч ${m % 60}м`;
    return `${m}м`;
  }

  async function saveSettings() {
    if (!draft) return;
    saving = true;
    try {
      const updated = await api.updateInstance(draft);
      onRefreshInstance(updated);
      onToast('Настройки инстанса сохранены', 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      saving = false;
    }
  }

  async function launch(quickServerId?: number | null) {
    if (!instance) return;
    try {
      if (autoUpdateMods) {
        await autoUpdateModsBeforeLaunch({
          targetKind: 'instance',
          targetId: instance.id,
          mcVersion: instance.mcVersion,
          loader: instance.loader,
          onToast,
        });
      }
      await api.launchInstance(instance.id, quickServerId ?? null);
      onRefreshInstance({ ...instance, status: 'running' });
      onToast(
        quickServerId ? 'Запуск Minecraft с входом на встроенный сервер...' : 'Minecraft запущен',
        'ok'
      );
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function syncCompanion() {
    if (!instance) return;
    syncing = true;
    try {
      const resp = await api.syncCompanionServer(instance.id);
      onSyncedCompanion(instance.id, resp.server, resp.syncedMods, resp.skippedClientMods);
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      syncing = false;
    }
  }

  async function exportPack() {
    if (!instance) return;
    exporting = true;
    try {
      const dest = await api.pickExportMrpack(instance.name);
      if (!dest) return;
      const outPath = await api.exportModpack(instance.id, dest);
      onToast(`Сборка экспортирована: ${outPath}`, 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      exporting = false;
    }
  }

  async function removeInstance() {
    if (!instance) return;
    if (!confirmDelete) {
      confirmDelete = true;
      if (deleteTimer) clearTimeout(deleteTimer);
      deleteTimer = setTimeout(() => {
        confirmDelete = false;
      }, 3000);
      onToast('Нажмите ещё раз, чтобы подтвердить удаление профиля', 'info');
      return;
    }
    confirmDelete = false;
    try {
      await api.deleteInstance(instance.id);
      onDeleted(instance.id);
      onToast('Инстанс удалён', 'ok');
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function toggleFile(file: string) {
    if (!instance) return;
    try {
      await api.toggleContent('instance', instance.id, contentTab, file);
      await loadContent(instance.id, contentTab);
    } catch (e) {
      onToast(String(e), 'err');
    }
  }

  async function deleteFile(file: string) {
    if (!instance) return;
    try {
      await api.deleteContent('instance', instance.id, contentTab, file);
      await loadContent(instance.id, contentTab);
      onToast(`Удалён файл ${file}`, 'info');
    } catch (e) {
      onToast(String(e), 'err');
    }
  }
</script>

{#if !instance || !draft}
  <div class="empty">
    <h2 style="color:var(--text-primary);font-size:17px;margin-bottom:8px">Нет выбранного инстанса</h2>
    <p class="hint" style="max-width:440px;margin:0 auto 16px">
      Создайте чистый профиль Vanilla / Fabric / Quilt / NeoForge / Forge или импортируйте готовую сборку `.mrpack`, CurseForge `.zip` или Prism.
    </p>
    <div style="display:flex;gap:10px;justify-content:center;flex-wrap:wrap">
      <button type="button" class="btn-primary" onclick={onOpenCreateModal}>
        {@html ICONS.plus}
        <span>Создать инстанс</span>
      </button>
      <button type="button" class="btn-secondary" onclick={onImportArchive}>
        {@html ICONS.upload}
        <span>Импорт сборки</span>
      </button>
    </div>
  </div>
{:else}
  <section class="stage">
    <div class="stage-left">
      <div class="stage-head">
        <div class="stage-head-left">
          <div class="stage-emblem">{instance.loader.slice(0, 2).toUpperCase()}</div>
          <div style="min-width:0">
            <div class="stage-title">{instance.name}</div>
            <div class="stage-sub">
              Minecraft {instance.mcVersion} • {instance.loader}
              {#if instance.loaderVersion}
                {instance.loaderVersion}
              {/if}
            </div>
          </div>
        </div>
        <span
          class="badge"
          class:on={instance.status === 'running'}
          class:warn={instance.status === 'preparing'}
          class:off={instance.status === 'stopped'}
        >
          {instance.status === 'running'
            ? 'Запущен'
            : instance.status === 'preparing'
              ? 'Подготовка'
              : 'Остановлен'}
        </span>
      </div>

      <div class="stats">
        <div class="stat">
          <div class="stat-v tnum">{(instance.ramMb / 1024).toFixed(1)} GB</div>
          <div class="stat-l">Память</div>
        </div>
        <div class="stat">
          <div class="stat-v tnum">{instance.cpuLimit}%</div>
          <div class="stat-l">Лимит CPU</div>
        </div>
        <div class="stat">
          <div class="stat-v tnum">{instance.width}×{instance.height}</div>
          <div class="stat-l">Окно</div>
        </div>
        <div class="stat">
          <div class="stat-v tnum">{formatPlayTime(instance.playTimeSec)}</div>
          <div class="stat-l">В игре</div>
        </div>
      </div>

      <div class="stage-actions">
        <button
          type="button"
          class="btn-primary"
          disabled={instance.status !== 'stopped'}
          onclick={() => launch(null)}
        >
          {@html ICONS.play}
          <span>{instance.status === 'running' ? 'Запущено' : 'Играть'}</span>
        </button>

        {#if companionServer}
          <button
            type="button"
            class="btn-secondary"
            disabled={instance.status !== 'stopped'}
            onclick={() => launch(companionServer.id)}
            data-tip="Запускает игру и сразу подключает к встроенному серверу этой сборки (QuickPlay)"
          >
            {@html ICONS.play}
            <span>На сервер :{companionServer.port}</span>
          </button>
          <button
            type="button"
            class="btn-secondary"
            data-tip="Открывает консоль, CPU/RAM и параметры привязанного сервера сборки"
            onclick={() => onOpenServer(companionServer.id)}
          >
            {@html ICONS.servers}
            <span>Настройки сервера</span>
          </button>
        {/if}

        <button
          type="button"
          class="btn-secondary"
          disabled={syncing}
          data-tip="Ставит серверное ядро и переносит моды из этой сборки, пропуская чисто клиентские (Sodium, шейдеры и т.п.)"
          onclick={syncCompanion}
        >
          {@html ICONS.sync}
          <span>
            {syncing
              ? 'Синхронизация...'
              : companionServer
                ? 'Синхронизировать сервер'
                : 'Создать сервер из сборки'}
          </span>
        </button>

        <button
          type="button"
          class="btn-secondary"
          disabled={exporting}
          data-tip="Экспортирует моды, конфиги и параметры профиля в файл .mrpack для обмена"
          onclick={exportPack}
        >
          {@html ICONS.download}
          <span>{exporting ? 'Экспорт...' : 'Экспорт .mrpack'}</span>
        </button>

        <button
          type="button"
          class="btn-danger"
          disabled={instance.status !== 'stopped'}
          onclick={removeInstance}
          data-tip={confirmDelete ? 'Нажмите снова для подтверждения удаления' : 'Удалить профиль и все его файлы'}
          aria-label="Удалить инстанс"
        >
          {@html ICONS.trash}
          {#if confirmDelete}
            <span>Точно?</span>
          {/if}
        </button>
      </div>
    </div>

    <div class="console">
      <div class="console-head">
        <b>Лог клиента Minecraft</b>
        <button type="button" class="btn-secondary mini" onclick={onClearLogs}>Очистить</button>
      </div>
      <div class="console-body">
        {logs || 'Лог клиента появится здесь сразу после запуска Minecraft...'}
      </div>
    </div>
  </section>

  <div class="inspector">
    <div class="grid2">
      <div class="card">
        <h3>
          <span>Параметры запуска</span>
          <button type="button" class="btn-secondary mini" style="border-color:var(--accent-primary);color:var(--accent-primary)" disabled={saving} onclick={saveSettings}>
            {saving ? 'Сохранение...' : 'Сохранить'}
          </button>
        </h3>

        <div class="field">
          <label for="instName">Название профиля</label>
          <input id="instName" class="inp" bind:value={draft.name} />
        </div>

        <div class="field" data-tip="Максимум оперативной памяти (Xmx) для игры. Для сборок обычно хватает 4096–6144 MB">
          <label for="instRam">
            <span>Выделение RAM (Xmx)</span>
            <span class="val tnum">{draft.ramMb} MB</span>
          </label>
          <div class="slider-row">
            <input id="instRam" type="range" min="512" max="16384" step="256" bind:value={draft.ramMb} />
          </div>
        </div>

        <div class="field" data-tip="Жёсткое ограничение нагрузки игры на процессор средствами ОС (Windows Job Object)">
          <label for="instCpu">
            <span>Ограничение CPU клиента (Job Object)</span>
            <span class="val tnum">{draft.cpuLimit}%</span>
          </label>
          <div class="slider-row">
            <input id="instCpu" type="range" min="20" max="100" step="5" bind:value={draft.cpuLimit} />
          </div>
        </div>

        <div class="row2">
          <div class="field">
            <label for="instW">Ширина окна</label>
            <input id="instW" class="inp mono" type="number" min="640" max="3840" bind:value={draft.width} />
          </div>
          <div class="field">
            <label for="instH">Высота окна</label>
            <input id="instH" class="inp mono" type="number" min="480" max="2160" bind:value={draft.height} />
          </div>
        </div>

        <div class="field">
          <label for="instJava">Версия Java</label>
          <select id="instJava" class="inp" bind:value={draft.javaPath}>
            <option value={null}>Автовыбор (Temurin по версии MC)</option>
            {#each javas as j}
              <option value={j.path}>{j.label} (Java {j.major})</option>
            {/each}
          </select>
        </div>

        <div class="field" data-tip="Дополнительные флаги Java-машины (например, -XX:+UseG1GC)">
          <label for="instJvm">Дополнительные аргументы JVM</label>
          <input id="instJvm" class="inp mono" placeholder="-XX:+UseG1GC" bind:value={draft.jvmArgs} />
        </div>

        <div class="switch-row" data-tip="Работает на всех версиях Minecraft и загрузчиках: Vanilla, Fabric, Quilt, Forge и NeoForge. На Fabric/Quilt устанавливается как обычный клиентский мод, на остальных запускается как встроенный Java-агент.">
          <div>
            <div class="sw-label">Встроенный мониторинг HostDeck</div>
            <div class="sw-hint">
              {draft.loader === 'fabric' || draft.loader === 'quilt'
                ? 'Клиентский мод Fabric/Quilt: статус локального сервера и LAN IP по 127.0.0.1'
                : 'Java-агент: мониторинг по 127.0.0.1 без установки мода, работает даже на Vanilla'}
            </div>
          </div>
          <button
            type="button"
            aria-label="Включить встроенный мониторинг сервера"
            class="switch"
            class:on={draft.companionModEnabled}
            onclick={() => {
              if (draft) {
                draft.companionModEnabled = !draft.companionModEnabled;
              }
            }}
          ></button>
        </div>
      </div>

      <div class="card">
        <h3>
          <span>
            {contentTab === 'modpack' ? 'Сборки (modpacks)' : `Установленный контент (${installed.length})`}
          </span>
          <button type="button" class="btn-secondary mini" onclick={() => onOpenCatalogFor(contentTab)}>
            {contentTab === 'modpack' ? 'Каталог сборок' : 'Открыть каталог'}
          </button>
        </h3>

        {#if pendingCf.length > 0}
          <div
            style={`margin-bottom:10px;padding:10px 12px;border-radius:8px;background:${dragHovering ? 'rgba(255,212,92,0.08)' : 'var(--bg-input)'};border:1px solid ${dragHovering ? 'var(--accent-primary)' : 'rgba(255,212,92,0.45)'}`}
          >
            <div style="display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;margin-bottom:6px">
              <div style="font-size:12px;font-weight:700;color:var(--accent-primary)">
                Требуется скачать с CurseForge ({pendingCf.length})
              </div>
              <div style="display:flex;gap:6px;flex-wrap:wrap">
                <button
                  type="button"
                  class="btn-primary mini"
                  onclick={() => {
                    if (instance && pendingCf[0]) {
                      queueCurrentFileId = pendingCf[0].fileId;
                      api.openCfWebviewDownloader(instance.id, pendingCf[0].fileId).catch((e) =>
                        onToast(String(e), 'err')
                      );
                    }
                  }}
                >
                  Скачать в окне
                </button>
                <button
                  type="button"
                  class="btn-secondary mini"
                  onclick={toggleBrowserQueue}
                >
                  {queueActive ? 'Стоп очередь' : 'Очередь в браузере'}
                </button>
                <button
                  type="button"
                  class="btn-secondary mini"
                  disabled={collectingPending}
                  onclick={() => collectFromDownloads(false)}
                >
                  {collectingPending ? 'Поиск...' : 'Проверить'}
                </button>
                <button type="button" class="btn-secondary mini" onclick={dismissPending} title="Скрыть список">
                  ×
                </button>
              </div>
            </div>
            <div class="hint" style="margin-bottom:6px">
              {dragHovering
                ? 'Отпустите файлы (.jar / .zip), чтобы установить в профиль'
                : queueActive
                  ? 'Очередь активна: как только файл сохранится в Загрузки, он установится и откроется следующий.'
                  : 'Встроенное окно сохраняет файлы напрямую в mods/ (Cloudflare достаточно пройти 1 раз за сессию). Также работает авто-сбор из Загрузок и перетаскивание .jar/.zip сюда.'}
            </div>
            <div style="max-height:110px;overflow-y:auto;display:flex;flex-direction:column;gap:4px">
              {#each pendingCf as pf (pf.fileId)}
                <div
                  style={`display:flex;align-items:center;justify-content:space-between;gap:8px;font-size:11.5px;padding:4px 6px;border-radius:5px;background:var(--bg-surface);border:1px solid ${queueCurrentFileId === pf.fileId ? 'var(--accent-primary)' : 'var(--border-subtle)'}`}
                >
                  <span style="min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;color:var(--text-primary)">
                    {pf.modName} <span class="mono" style="color:var(--text-muted)">({pf.fileName})</span>
                  </span>
                  <div style="display:flex;gap:4px;flex-shrink:0">
                    <button
                      type="button"
                      class="btn-secondary mini"
                      onclick={() => {
                        if (instance) {
                          queueCurrentFileId = pf.fileId;
                          api.openCfWebviewDownloader(instance.id, pf.fileId).catch((e) =>
                            onToast(String(e), 'err')
                          );
                        }
                      }}
                    >
                      Окно
                    </button>
                    <button
                      type="button"
                      class="btn-secondary mini"
                      onclick={() => {
                        queueCurrentFileId = pf.fileId;
                        void openPendingUrl(pf.downloadUrl || pf.pageUrl);
                      }}
                    >
                      Браузер
                    </button>
                  </div>
                </div>
              {/each}
            </div>
          </div>
        {/if}

        <div class="seg" style="margin-bottom:10px">
          <button type="button" class:active={contentTab === 'mod'} onclick={() => (contentTab = 'mod')}>
            Моды
          </button>
          <button type="button" class:active={contentTab === 'shader'} onclick={() => (contentTab = 'shader')}>
            Шейдеры
          </button>
          <button type="button" class:active={contentTab === 'resourcepack'} onclick={() => (contentTab = 'resourcepack')}>
            Ресурсы
          </button>
          <button type="button" class:active={contentTab === 'datapack'} onclick={() => (contentTab = 'datapack')}>
            Датапаки
          </button>
          <button type="button" class:active={contentTab === 'modpack'} onclick={() => (contentTab = 'modpack')}>
            Сборки
          </button>
        </div>

        {#if contentTab === 'modpack'}
          <div class="hint" style="padding:6px 4px 12px">
            Сборка — это готовый набор: версия Minecraft, загрузчик, моды и конфиги. Скачанная сборка
            появляется как отдельный профиль, а её моды — во вкладке «Моды» этого профиля.
          </div>
          <div style="display:flex;gap:8px;flex-wrap:wrap">
            <button type="button" class="btn-primary" onclick={() => onOpenCatalogFor('modpack')}>
              {@html ICONS.search}
              <span>Смотреть сборки в каталоге</span>
            </button>
            <button type="button" class="btn-secondary" onclick={onImportArchive}>
              {@html ICONS.upload}
              <span>Импорт .mrpack / .zip</span>
            </button>
          </div>
        {:else}
          <div style="max-height:310px;overflow-y:auto">
            {#if loadingContent}
              <div class="hint" style="padding:14px 4px">Загрузка списка файлов...</div>
            {:else if installed.length === 0}
              <div class="hint" style="padding:14px 4px">
                В этой папке пока пусто. Нажмите «Открыть каталог», чтобы установить контент из Modrinth или CurseForge.
              </div>
            {:else}
              {#each installed as item (item.file)}
                <div class="inst-item" class:off={!item.enabled}>
                  <div style="min-width:0">
                    <div class="nm">{item.title || item.file}</div>
                    <div class="sz">
                      {(item.sizeBytes / 1024).toFixed(0)} KB
                      {#if item.serverSide}
                        • server: {item.serverSide}
                      {/if}
                    </div>
                  </div>
                  <div class="inst-actions">
                    <button type="button" onclick={() => toggleFile(item.file)}>
                      {item.enabled ? 'Выкл' : 'Вкл'}
                    </button>
                    <button type="button" onclick={() => deleteFile(item.file)}>Удалить</button>
                  </div>
                </div>
              {/each}
            {/if}
          </div>
        {/if}
      </div>
    </div>
  </div>
{/if}
