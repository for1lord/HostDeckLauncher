<script lang="ts">
  import { ICONS } from '../lib/icons';
  import type { Account, Instance, NavView, ProgressEvent, ServerEntry } from '../lib/types';

  interface Props {
    activeAccount: Account | null;
    activeInstance: Instance | null;
    activeServer: ServerEntry | null;
    activeView: NavView;
    progress: ProgressEvent | null;
    onOpenAccounts: () => void;
    onHideToTray: () => void;
    onPrimaryAction: () => void;
  }

  let {
    activeAccount,
    activeInstance,
    activeServer,
    activeView,
    progress,
    onOpenAccounts,
    onHideToTray,
    onPrimaryAction,
  }: Props = $props();

  let primaryLabel = $derived.by(() => {
    if (activeView === 'servers' && activeServer) {
      return activeServer.status === 'running' ? 'Остановить сервер' : 'Запустить сервер';
    }
    if (activeInstance) {
      if (activeInstance.status === 'running') return 'Игра запущена';
      if (activeInstance.status === 'preparing') return 'Подготовка...';
      return 'Играть';
    }
    return 'Создать профиль';
  });

  let primaryDisabled = $derived.by(() => {
    if (activeView === 'servers' && activeServer) {
      return activeServer.status === 'starting' || activeServer.status === 'stopping';
    }
    if (activeInstance) {
      return activeInstance.status === 'running' || activeInstance.status === 'preparing';
    }
    return false;
  });
</script>

<header class="topbar">
  <button
    type="button"
    class="profile-pill"
    onclick={onOpenAccounts}
    data-tip="Активный профиль игрока (Microsoft или оффлайн). Нажмите для смены или загрузки скина"
  >
    <span class="profile-avatar">
      {#if activeAccount}
        {activeAccount.username.slice(0, 1).toUpperCase()}
      {:else}
        ?
      {/if}
    </span>
    <span class="profile-name">
      {activeAccount ? activeAccount.username : 'Войти в аккаунт'}
    </span>
    {#if activeAccount}
      <span class="profile-kind" class:msa={activeAccount.kind === 'microsoft'}>
        {activeAccount.kind === 'microsoft' ? 'MSA' : 'OFF'}
      </span>
    {/if}
  </button>

  {#if activeView === 'servers' && activeServer}
    <div class="mode-badge tnum" data-tip="Ядро, версия Minecraft и сетевой порт выбранного сервера">
      {activeServer.core} • {activeServer.mcVersion} • :{activeServer.port}
    </div>
  {:else if activeInstance}
    <div class="mode-badge tnum" data-tip="Версия Minecraft, загрузчик модов и привязанный локальный сервер">
      {activeInstance.mcVersion} • {activeInstance.loader}
      {#if activeInstance.companionServerId}
        • Сервер #{activeInstance.companionServerId}
      {/if}
    </div>
  {/if}

  <div class="topbar-spacer"></div>

  {#if progress && !progress.done}
    <div class="task-pill" title={progress.label}>
      <span class="task-pill-txt">{progress.label}</span>
      <span class="task-pill-pct tnum">{Math.round(progress.pct)}%</span>
    </div>
  {/if}

  <button
    type="button"
    class="btn-secondary"
    onclick={onHideToTray}
    data-tip="Скрывает окно в трей — запущенные серверы продолжат работать в фоне"
  >
    {@html ICONS.tray}
    <span>В трей</span>
  </button>

  <button
    type="button"
    class="btn-primary"
    disabled={primaryDisabled}
    onclick={onPrimaryAction}
  >
    {@html activeView === 'servers' && activeServer?.status === 'running' ? ICONS.stop : ICONS.play}
    <span>{primaryLabel}</span>
  </button>
</header>
