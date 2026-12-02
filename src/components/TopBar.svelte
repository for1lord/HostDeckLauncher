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
  }

  let {
    activeAccount,
    activeInstance,
    activeServer,
    activeView,
    progress,
    onOpenAccounts,
    onHideToTray,
  }: Props = $props();

  let isServerSection = $derived(activeView === 'servers');
</script>

<header class="topbar">
  <button
    type="button"
    class="profile-pill"
    class:active={activeView === 'accounts'}
    onclick={onOpenAccounts}
    data-tip="Активный профиль игрока (Microsoft или оффлайн). Нажмите для управления аккаунтами и скином"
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
      <span style="color:var(--accent-primary);font-weight:800">S{activeServer.id}</span>
      <span>{activeServer.name} • {activeServer.core} {activeServer.mcVersion} • :{activeServer.port}</span>
    </div>
  {:else if activeInstance}
    <div class="mode-badge tnum" data-tip="Выбранный клиентский профиль: название, версия Minecraft и загрузчик модов">
      {#if activeInstance.icon}
        <img src={activeInstance.icon} alt="" class="top-inst-ico" />
      {/if}
      <span>{activeInstance.name} • {activeInstance.mcVersion} • {activeInstance.loader}</span>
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
</header>
