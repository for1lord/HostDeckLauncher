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
  const groups: RailItem[][] = [primaryItems, infraItems, systemItems];
  let counts = $derived<Partial<Record<NavView, number>>>({ instances: runningInstances, servers: runningServers });
</script>

<aside class="rail" aria-label="Основная навигация">
  <div class="brand-badge" data-tip="HostDeck Launcher">HD</div>

  {#each groups as group, index}
    {#if index > 0}<div class="rail-sep" aria-hidden="true"></div>{/if}
    {#each group as item (item.id)}
      {@const count = counts[item.id] ?? 0}
      <button
        type="button"
        class="rail-btn"
        class:active={activeView === item.id}
        aria-label={count > 0 ? `${item.label}, запущено: ${count}` : item.label}
        aria-current={activeView === item.id ? 'page' : undefined}
        onclick={() => onSelect(item.id)}
        data-tip={item.tip}
      >
        <span class="rail-ico">
          {@html item.icon}
          {#if count > 0}<span class="rail-count" aria-hidden="true">{count}</span>{/if}
        </span>
        <span class="rail-label">{item.label}</span>
      </button>
    {/each}
  {/each}

  <div class="rail-spacer"></div>
  {#if appVersion}
    <div class="rail-ver">v{appVersion}</div>
  {/if}
</aside>
