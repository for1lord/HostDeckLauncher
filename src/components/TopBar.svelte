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

  let isServerSection = $derived(
    activeView === 'servers' || activeView === 'server-console' || activeView === 'server-settings'
  );

  let primaryLabel = $derived.by(() => {
    if (isServerSection) {
      if (!activeServer) return 'Создать сервер';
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
    if (isServerSection && activeServer) {
      return activeServer.status === 'starting' || activeServer.status === 'stopping';
    }
    if (!isServerSection && activeInstance) {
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

  {#if isServerSection && activeServer}
    <div class="mode-badge tnum" data-tip="Выбранный встроенный сервер: ядро, версия Minecraft и сетевой порт">
      S{activeServer.id} • {activeServer.name} • {activeServer.core} {activeServer.mcVersion} • :{activeServer.port}
    </div>
  {:else if activeInstance}
    <div class="mode-badge tnum" data-tip="Выбранный клиентский профиль: название, версия Minecraft и загрузчик модов">
      {activeInstance.name} • {activeInstance.mcVersion} • {activeInstance.loader}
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
    class={isServerSection && activeServer?.status === 'running' ? 'btn-danger' : 'btn-primary'}
    disabled={primaryDisabled}
    onclick={onPrimaryAction}
  >
    {@html isServerSection && activeServer?.status === 'running' ? ICONS.stop : ICONS.play}
    <span>{primaryLabel}</span>
  </button>
</header>
