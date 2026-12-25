<script lang="ts">
  import type { CatalogDownloads } from '../lib/catalogDownloads.svelte';
  import type { Account, Instance, NavView, ProgressEvent, ServerEntry } from '../lib/types';
  import TaskPill from './TaskPill.svelte';

  interface Props {
    activeAccount: Account | null;
    activeInstance: Instance | null;
    activeServer: ServerEntry | null;
    activeView: NavView;
    sidePanelCollapsed: boolean;
    progress: ProgressEvent | null;
    downloads: CatalogDownloads;
    onOpenAccounts: () => void;
    onOpenCatalog: () => void;
  }

  let {
    activeAccount,
    activeInstance,
    activeServer,
    activeView,
    sidePanelCollapsed,
    progress,
    downloads,
    onOpenAccounts,
    onOpenCatalog,
  }: Props = $props();

  let isServerSection = $derived(activeView === 'servers');
</script>

<header class="topbar">
  <button
    type="button"
    class="profile-pill"
    class:active={activeView === 'accounts'}
    class:signin={!activeAccount}
    aria-label={activeAccount ? `Аккаунт ${activeAccount.username}. Открыть управление аккаунтами` : 'Войти в аккаунт. Открыть управление аккаунтами'}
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
    <span class="profile-caret" aria-hidden="true">▾</span>
  </button>

  {#if isServerSection}
    {#if sidePanelCollapsed && activeServer}
      <div class="mode-badge server-context" data-tip={activeServer.name}>
        <span style="color:var(--accent-primary)">S{activeServer.id}</span>
        <span>{activeServer.name}</span>
      </div>
    {/if}
  {:else if activeInstance && (activeView !== 'instances' || sidePanelCollapsed)}
    <div class="mode-badge tnum" data-tip="Выбранный клиентский профиль: название, версия Minecraft и загрузчик модов">
      {#if activeInstance.icon}
        <img src={activeInstance.icon} alt="" class="top-inst-ico" />
      {/if}
      <span>{activeInstance.name} • {activeInstance.mcVersion} • {activeInstance.loader}</span>
    </div>
  {/if}

  <div class="topbar-spacer"></div>

  <TaskPill {progress} {downloads} {onOpenCatalog} />
</header>
