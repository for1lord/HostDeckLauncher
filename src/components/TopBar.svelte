<script lang="ts">
  import type { CatalogDownloads } from '../lib/catalogDownloads.svelte';
  import { ICONS } from '../lib/icons';
  import type { Account, Instance, NavView, ProgressEvent, ServerEntry } from '../lib/types';
  import TaskPill from './TaskPill.svelte';

  interface Props {
    accounts: Account[];
    activeAccount: Account | null;
    activeInstance: Instance | null;
    activeServer: ServerEntry | null;
    activeView: NavView;
    sidePanelCollapsed: boolean;
    progress: ProgressEvent | null;
    downloads: CatalogDownloads;
    onOpenAccounts: () => void;
    onSelectAccount: (id: string) => void;
    onCreateAccount: () => void;
    onOpenCatalog: () => void;
  }

  let {
    accounts,
    activeAccount,
    activeInstance,
    activeServer,
    activeView,
    sidePanelCollapsed,
    progress,
    downloads,
    onOpenAccounts,
    onSelectAccount,
    onCreateAccount,
    onOpenCatalog,
  }: Props = $props();

  let isServerSection = $derived(activeView === 'servers');
  let accountMenuOpen = $state(false);
</script>

<svelte:window
  onpointerdown={(e) => {
    const target = e.target as HTMLElement | null;
    if (!target?.closest('.account-menu-wrap')) accountMenuOpen = false;
  }}
  onkeydown={(e) => { if (e.key === 'Escape') accountMenuOpen = false; }}
/>

<header class="topbar">
  <div class="account-menu-wrap">
    <button
      type="button"
      class="profile-pill"
      class:active={accountMenuOpen || activeView === 'accounts'}
      class:signin={!activeAccount}
      aria-haspopup="menu"
      aria-expanded={accountMenuOpen}
      aria-label={activeAccount ? `Аккаунт ${activeAccount.username}. Открыть меню профилей игрока` : 'Войти в аккаунт. Открыть меню профилей игрока'}
      onclick={() => (accountMenuOpen = !accountMenuOpen)}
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

    {#if accountMenuOpen}
      <div class="more-menu account-menu" role="menu" aria-label="Профили игрока">
        <div class="account-menu-head">
          <span>Профили игрока</span>
          <button
            type="button"
            class="account-add"
            aria-label="Создать профиль игрока"
            data-tip="Создать профиль игрока"
            onclick={() => { accountMenuOpen = false; onCreateAccount(); }}
          >
            {@html ICONS.plus}
          </button>
        </div>
        {#each accounts as acc (acc.id)}
          <button
            type="button"
            role="menuitemradio"
            aria-checked={acc.active}
            class="account-item"
            class:active={acc.active}
            onclick={() => { accountMenuOpen = false; if (!acc.active) onSelectAccount(acc.id); }}
          >
            <span class="profile-avatar" aria-hidden="true">{acc.username.slice(0, 1).toUpperCase()}</span>
            <span class="account-name">{acc.username}</span>
            <span class="profile-kind" class:msa={acc.kind === 'microsoft'}>
              {acc.kind === 'microsoft' ? 'MSA' : 'OFF'}
            </span>
            {#if acc.active}<span class="account-check" aria-hidden="true">✓</span>{/if}
          </button>
        {:else}
          <p class="hint" style="padding:6px 8px">Профилей пока нет. Нажмите +, чтобы создать.</p>
        {/each}
        <div class="more-sep"></div>
        <button
          type="button"
          role="menuitem"
          onclick={() => { accountMenuOpen = false; onOpenAccounts(); }}
        >
          Управление аккаунтами и скином
        </button>
      </div>
    {/if}
  </div>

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
