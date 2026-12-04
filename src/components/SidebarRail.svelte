<script lang="ts">
  import { ICONS } from '../lib/icons';
  import type { NavView } from '../lib/types';

  interface Props {
    activeView: NavView;
    onSelect: (view: NavView) => void;
    runningInstances: number;
    runningServers: number;
    appVersion: string | null;
  }

  let { activeView, onSelect, runningInstances, runningServers, appVersion }: Props = $props();

  interface RailItem {
    id: NavView;
    label: string;
    tip: string;
    icon: string;
  }

  const primaryItems: RailItem[] = [
    { id: 'instances', label: 'Профили', tip: 'Клиентские профили и сборки Minecraft', icon: ICONS.instances },
    { id: 'catalog', label: 'Каталог', tip: 'Поиск и установка модов, сборок, шейдеров и плагинов', icon: ICONS.catalog },
  ];

  const infraItems: RailItem[] = [
    {
      id: 'servers',
      label: 'Серверы',
      tip: 'Встроенные серверы, консоль, моды, бэкапы и сеть (Radmin VPN / ZeroTier / Playit)',
      icon: ICONS.servers,
    },
    { id: 'worlds', label: 'Миры', tip: 'Одиночные миры и миры серверов', icon: ICONS.worlds },
  ];

  const systemItems: RailItem[] = [
    { id: 'settings', label: 'Настройки', tip: 'Настройки лаунчера, Java и папка данных', icon: ICONS.settings },
  ];
</script>

<aside class="rail" aria-label="Основная навигация">
  <div class="brand-badge" title="HostDeck Launcher">HD</div>

  {#each primaryItems as item}
    <button
      type="button"
      class="rail-btn"
      class:active={activeView === item.id}
      onclick={() => onSelect(item.id)}
      data-tip={item.tip}
      title={item.tip}
    >
      {@html item.icon}
      <span>
        {item.label}
        {#if item.id === 'instances' && runningInstances > 0}
          ({runningInstances})
        {/if}
      </span>
    </button>
  {/each}

  <div class="rail-sep" aria-hidden="true"></div>

  {#each infraItems as item}
    <button
      type="button"
      class="rail-btn"
      class:active={activeView === item.id}
      onclick={() => onSelect(item.id)}
      data-tip={item.tip}
      title={item.tip}
    >
      {@html item.icon}
      <span>
        {item.label}
        {#if item.id === 'servers' && runningServers > 0}
          ({runningServers})
        {/if}
      </span>
    </button>
  {/each}

  <div class="rail-sep" aria-hidden="true"></div>

  {#each systemItems as item}
    <button
      type="button"
      class="rail-btn"
      class:active={activeView === item.id}
      onclick={() => onSelect(item.id)}
      data-tip={item.tip}
      title={item.tip}
    >
      {@html item.icon}
      <span>{item.label}</span>
    </button>
  {/each}

  <div class="rail-spacer"></div>
  {#if appVersion}
    <div class="rail-ver">v{appVersion}</div>
  {/if}
</aside>
