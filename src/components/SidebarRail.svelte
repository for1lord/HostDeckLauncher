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

  let { activeView, onSelect, runningInstances, runningServers, appVersion = '0.1.5' }: Props = $props();

  interface RailItem {
    id: NavView;
    label: string;
    tip: string;
    icon: string;
  }

  const clientItems: RailItem[] = [
    { id: 'instances', label: 'Инстансы', tip: 'Клиентские профили и сборки Minecraft', icon: ICONS.instances },
    { id: 'catalog', label: 'Каталог', tip: 'Каталог модов, сборок, шейдеров и плагинов', icon: ICONS.catalog },
  ];

  const serverItems: RailItem[] = [
    { id: 'servers', label: 'Серверы', tip: 'Обзор серверов, ресурсы CPU/RAM, ядро и бэкапы', icon: ICONS.servers },
    { id: 'server-console', label: 'Консоль', tip: 'Отдельная консоль сервера и ввод команд', icon: ICONS.terminal },
    { id: 'server-settings', label: 'Конфиг', tip: 'Полные настройки сервера (server.properties): чанки, мир, правила, сеть', icon: ICONS.sliders },
  ];

  const systemItems: RailItem[] = [
    { id: 'worlds', label: 'Миры', tip: 'Менеджер одиночных миров и миров серверов', icon: ICONS.worlds },
    { id: 'accounts', label: 'Профиль', tip: 'Аккаунты игроков и загрузка скинов', icon: ICONS.accounts },
    { id: 'network', label: 'Сеть', tip: 'LAN / WAN адреса, туннели и проверка портов', icon: ICONS.network },
    { id: 'settings', label: 'Лаунчер', tip: 'Настройки лаунчера, Java и папка данных', icon: ICONS.settings },
  ];
</script>

<aside class="rail" aria-label="Основная навигация">
  <div class="brand-badge" title="HostDeck Launcher">HD</div>

  {#each clientItems as item}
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

  {#each serverItems as item}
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
  <div class="rail-ver">v{appVersion}</div>
</aside>
