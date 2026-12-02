<script lang="ts">
  import { ICONS } from '../lib/icons';
  import type { NavView } from '../lib/types';

  interface Props {
    activeView: NavView;
    onSelect: (view: NavView) => void;
    runningInstances: number;
    runningServers: number;
    appVersion?: string;
  }

  let { activeView, onSelect, runningInstances, runningServers, appVersion = '0.1.4' }: Props = $props();

  const items: { id: NavView; label: string; icon: string }[] = [
    { id: 'instances', label: 'Инстансы', icon: ICONS.instances },
    { id: 'servers', label: 'Серверы', icon: ICONS.servers },
    { id: 'catalog', label: 'Каталог', icon: ICONS.catalog },
    { id: 'worlds', label: 'Миры', icon: ICONS.worlds },
    { id: 'accounts', label: 'Профиль', icon: ICONS.accounts },
    { id: 'network', label: 'Сеть', icon: ICONS.network },
    { id: 'settings', label: 'Настройки', icon: ICONS.settings },
  ];
</script>

<aside class="rail" aria-label="Основная навигация">
  <div class="brand-badge" title="HostDeck Launcher">HD</div>

  {#each items as item}
    <button
      type="button"
      class="rail-btn"
      class:active={activeView === item.id}
      onclick={() => onSelect(item.id)}
      title={item.label}
    >
      {@html item.icon}
      <span>
        {item.label}
        {#if item.id === 'instances' && runningInstances > 0}
          ({runningInstances})
        {:else if item.id === 'servers' && runningServers > 0}
          ({runningServers})
        {/if}
      </span>
    </button>
  {/each}

  <div class="rail-spacer"></div>
  <div class="rail-ver">v{appVersion}</div>
</aside>
