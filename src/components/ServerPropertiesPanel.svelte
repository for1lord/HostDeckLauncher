<script lang="ts">
  import { untrack } from 'svelte';
  import { api } from '../lib/api';
  import { ICONS } from '../lib/icons';
  import type { ServerEntry } from '../lib/types';

  interface Props {
    server: ServerEntry;
    onRefreshServer: (srv: ServerEntry) => void;
    onToast: (msg: string, kind?: 'ok' | 'err' | 'info') => void;
  }

  let { server, onRefreshServer, onToast }: Props = $props();

  type CatId = 'all' | 'chunks' | 'gameplay' | 'world' | 'network' | 'advanced' | 'custom';

  interface PropField {
    key: string;
    label: string;
    hint: string;
    cat: Exclude<CatId, 'all' | 'custom'>;
    kind: 'bool' | 'range' | 'number' | 'text' | 'select';
    min?: number;
    max?: number;
    step?: number;
    unit?: string;
    placeholder?: string;
    options?: [string, string][];
  }

  const SCHEMA: PropField[] = [
    // --- Чанки и производительность ---
    {
      key: 'view-distance',
      label: 'Макс. дальность прорисовки чанков',
      hint: 'Сколько чанков вокруг игрока сервер отправляет клиенту (2–32). Главная настройка максимального количества видимых чанков.',
      cat: 'chunks',
      kind: 'range',
      min: 2,
      max: 32,
      step: 1,
      unit: ' чанков',
    },
    {
      key: 'simulation-distance',
      label: 'Дальность симуляции (прогрузки) чанков',
      hint: 'Радиус в чанках, где тикают мобы, редстоун, печки и растения (2–32). Значение 6–10 сильно снижает нагрузку на CPU.',
      cat: 'chunks',
      kind: 'range',
      min: 2,
      max: 32,
      step: 1,
      unit: ' чанков',
    },
    {
      key: 'entity-broadcast-range-percentage',
      label: 'Дальность отображения мобов и сущностей',
      hint: 'Масштаб дистанции, на которой игроки видят мобов и вагонетки (100% — стандарт).',
      cat: 'chunks',
      kind: 'range',
      min: 10,
      max: 500,
      step: 10,
      unit: '%',
    },
    {
      key: 'pause-when-empty-seconds',
      label: 'Пауза сервера без игроков (сек)',
      hint: 'Через сколько секунд без игроков ставить тики мира на паузу для экономии CPU (MC 1.21.2+, -1 — отключить).',
      cat: 'chunks',
      kind: 'number',
      min: -1,
      max: 86400,
    },
    {
      key: 'max-tick-time',
      label: 'Таймаут зависшего тика Watchdog (мс)',
      hint: 'Если 1 тик длится дольше (по умолчанию 60000 мс), сервер аварийно завершится. Укажите -1 для тяжёлых модпаков.',
      cat: 'chunks',
      kind: 'number',
      min: -1,
      max: 600000,
    },
    {
      key: 'network-compression-threshold',
      label: 'Порог сжатия сетевых пакетов (байт)',
      hint: 'Пакеты больше этого размера сжимаются (по умолчанию 256; -1 отключает сжатие, 0 сжимает все пакеты).',
      cat: 'chunks',
      kind: 'number',
      min: -1,
      max: 65536,
    },
    {
      key: 'max-chained-neighbor-updates',
      label: 'Лимит цепных обновлений блоков',
      hint: 'Максимум каскадных обновлений соседних блоков за тик до пропуска (защита от лаг-машин, по умолчанию 1000000).',
      cat: 'chunks',
      kind: 'number',
      min: -1,
      max: 10000000,
    },
    {
      key: 'sync-chunk-writes',
      label: 'Синхронная запись чанков на диск',
      hint: 'Повышает надёжность сохранения чанков при сбое питания, но может немного нагружать медленный диск.',
      cat: 'chunks',
      kind: 'bool',
    },
    {
      key: 'use-native-transport',
      label: 'Нативный сетевой транспорт ОС',
      hint: 'Включает ускоренную работу с сетью (epoll/kqueue на Linux). Обычно рекомендуется оставить включённым.',
      cat: 'chunks',
      kind: 'bool',
    },

    // --- Геймплей и правила мира ---
    {
      key: 'gamemode',
      label: 'Режим игры по умолчанию',
      hint: 'Режим, который получает новый игрок при первом входе на сервер.',
      cat: 'gameplay',
      kind: 'select',
      options: [
        ['survival', 'Выживание (survival)'],
        ['creative', 'Творчество (creative)'],
        ['adventure', 'Приключение (adventure)'],
        ['spectator', 'Наблюдатель (spectator)'],
      ],
    },
    {
      key: 'difficulty',
      label: 'Сложность мира',
      hint: 'Управляет уроном мобов, голодом и появлением враждебных существ.',
      cat: 'gameplay',
      kind: 'select',
      options: [
        ['peaceful', 'Мирная (peaceful)'],
        ['easy', 'Лёгкая (easy)'],
        ['normal', 'Нормальная (normal)'],
        ['hard', 'Сложная (hard)'],
      ],
    },
    {
      key: 'spawn-protection',
      label: 'Радиус защиты спавна',
      hint: 'Сколько блоков вокруг точки спавна могут ломать только операторы OP (0 — полностью отключить защиту спавна).',
      cat: 'gameplay',
      kind: 'range',
      min: 0,
      max: 128,
      step: 1,
      unit: ' бл.',
    },
    {
      key: 'player-idle-timeout',
      label: 'Автокик за бездействие AFK (мин)',
      hint: 'Через сколько минут без движения отключать игрока (0 — не кикать).',
      cat: 'gameplay',
      kind: 'number',
      min: 0,
      max: 1440,
    },
    {
      key: 'op-permission-level',
      label: 'Уровень прав операторов (/op)',
      hint: '1 — обход защиты спавна, 2 — командные блоки и читы, 3 — kick/ban/op, 4 — полный доступ включая /stop.',
      cat: 'gameplay',
      kind: 'select',
      options: [
        ['4', '4 — Полный доступ (включая /stop)'],
        ['3', '3 — Управление игроками (/kick, /ban, /op)'],
        ['2', '2 — Игровые команды и /gamemode'],
        ['1', '1 — Только обход защиты спавна'],
      ],
    },
    {
      key: 'function-permission-level',
      label: 'Уровень прав функций датапаков',
      hint: 'Права команд, выполняемых датапаками (по умолчанию 2).',
      cat: 'gameplay',
      kind: 'select',
      options: [
        ['2', '2 — Стандартный (рекомендуется)'],
        ['3', '3 — Расширенный'],
        ['4', '4 — Максимальный'],
        ['1', '1 — Минимальный'],
      ],
    },
    {
      key: 'pvp',
      label: 'PvP (урон между игроками)',
      hint: 'Разрешает игрокам наносить урон друг другу в бою.',
      cat: 'gameplay',
      kind: 'bool',
    },
    {
      key: 'hardcore',
      label: 'Режим Хардкор',
      hint: 'После смерти игрок переводится в режим наблюдателя; сложность фиксируется на максимальной.',
      cat: 'gameplay',
      kind: 'bool',
    },
    {
      key: 'force-gamemode',
      label: 'Принудительный режим игры при входе',
      hint: 'При каждом подключении сбрасывать режим игрока на режим сервера по умолчанию.',
      cat: 'gameplay',
      kind: 'bool',
    },
    {
      key: 'allow-flight',
      label: 'Разрешить полёт (allow-flight)',
      hint: 'Отключает автокик античита за полёт в выживании — обязательно включите для модов с джетпаками и крыльями.',
      cat: 'gameplay',
      kind: 'bool',
    },
    {
      key: 'enable-command-block',
      label: 'Командные блоки',
      hint: 'Разрешает работу командных блоков (Command Blocks) на картах и в датапаках.',
      cat: 'gameplay',
      kind: 'bool',
    },

    // --- Генерация мира и мобы ---
    {
      key: 'level-name',
      label: 'Папка мира (level-name)',
      hint: 'Имя папки мира в каталоге сервера (по умолчанию world). Смена имени создаст или загрузит другой мир.',
      cat: 'world',
      kind: 'text',
      placeholder: 'world',
    },
    {
      key: 'level-seed',
      label: 'Ключ генерации / Seed мира',
      hint: 'Сид для генерации нового мира (для уже созданных чанков сид не перегенерирует ландшафт).',
      cat: 'world',
      kind: 'text',
      placeholder: 'Случайный сид',
    },
    {
      key: 'level-type',
      label: 'Тип генерации мира (level-type)',
      hint: 'Пресет генератора мира (для новых миров).',
      cat: 'world',
      kind: 'select',
      options: [
        ['minecraft:normal', 'Обычный мир (minecraft:normal)'],
        ['minecraft:flat', 'Суперплоский (minecraft:flat)'],
        ['minecraft:large_biomes', 'Большие биомы (minecraft:large_biomes)'],
        ['minecraft:amplified', 'Расширенный / Горы (minecraft:amplified)'],
        ['minecraft:single_biome_surface', 'Один биом (minecraft:single_biome_surface)'],
        ['biomesoplenty', 'Biomes O’ Plenty (biomesoplenty)'],
      ],
    },
    {
      key: 'generator-settings',
      label: 'Настройки генератора (JSON)',
      hint: 'Дополнительные JSON-параметры для плоского или кастомного мира (по умолчанию {}).',
      cat: 'world',
      kind: 'text',
      placeholder: '{}',
    },
    {
      key: 'max-world-size',
      label: 'Макс. радиус границы мира (блоков)',
      hint: 'Расстояние от центра до границы мира (по умолчанию 29999984).',
      cat: 'world',
      kind: 'number',
      min: 1,
      max: 29999984,
    },
    {
      key: 'generate-structures',
      label: 'Генерировать структуры',
      hint: 'Деревни, крепости, храмы, бастионы и города Края в новых чанках.',
      cat: 'world',
      kind: 'bool',
    },
    {
      key: 'allow-nether',
      label: 'Разрешить измерение Незер (Ад)',
      hint: 'Если выключить, порталы в Незер перестанут перемещать игроков.',
      cat: 'world',
      kind: 'bool',
    },
    {
      key: 'spawn-monsters',
      label: 'Спавн враждебных мобов',
      hint: 'Появление зомби, скелетов, криперов и других монстров в темноте.',
      cat: 'world',
      kind: 'bool',
    },
    {
      key: 'spawn-animals',
      label: 'Спавн мирных животных',
      hint: 'Появление овец, коров, свиней, куриц и других животных.',
      cat: 'world',
      kind: 'bool',
    },
    {
      key: 'spawn-npcs',
      label: 'Спавн деревенских жителей (NPC)',
      hint: 'Появление жителей в деревнях.',
      cat: 'world',
      kind: 'bool',
    },

    // --- Сеть, вход и безопасность ---
    {
      key: 'motd',
      label: 'Описание сервера в списке (MOTD)',
      hint: 'Текст под названием сервера в мультиплеере (поддерживаются коды цветов §a, §e, §b, §l).',
      cat: 'network',
      kind: 'text',
      placeholder: 'Добро пожаловать на сервер!',
    },
    {
      key: 'server-port',
      label: 'Порт сервера (TCP / UDP)',
      hint: 'Сетевой порт для подключения игроков (стандартный порт Minecraft — 25565).',
      cat: 'network',
      kind: 'number',
      min: 1024,
      max: 65535,
    },
    {
      key: 'max-players',
      label: 'Максимум игроков (слоты)',
      hint: 'Сколько игроков одновременно могут находиться на сервере.',
      cat: 'network',
      kind: 'number',
      min: 1,
      max: 1000,
    },
    {
      key: 'server-ip',
      label: 'Привязка к IP-адресу (server-ip)',
      hint: 'Оставьте ПУСТЫМ, чтобы сервер принимал подключения по локальной сети и туннелям.',
      cat: 'network',
      kind: 'text',
      placeholder: 'Пусто — все сетевые интерфейсы (рекомендуется)',
    },
    {
      key: 'rate-limit',
      label: 'Лимит пакетов от игрока в сек (rate-limit)',
      hint: 'Ограничение пакетов от одного клиента (0 — без жёсткого лимита, рекомендуется для модов).',
      cat: 'network',
      kind: 'number',
      min: 0,
      max: 100000,
    },
    {
      key: 'online-mode',
      label: 'Проверка лицензии Mojang (online-mode)',
      hint: 'Выключите (false), чтобы игроки с оффлайн-аккаунтов могли заходить на сервер.',
      cat: 'network',
      kind: 'bool',
    },
    {
      key: 'enforce-secure-profile',
      label: 'Криптоподпись чата Mojang (enforce-secure-profile)',
      hint: 'Рекомендуется ВЫКЛЮЧИТЬ для оффлайн-профилей и модов на чат, иначе игроков может не пускать на 1.19+.',
      cat: 'network',
      kind: 'bool',
    },
    {
      key: 'white-list',
      label: 'Белый список игроков (white-list)',
      hint: 'Разрешает вход только игрокам из whitelist.json (и операторам OP).',
      cat: 'network',
      kind: 'bool',
    },
    {
      key: 'enforce-whitelist',
      label: 'Мгновенный кик при удалении из вайтлиста',
      hint: 'Отключать онлайн-игроков сразу после перезагрузки белого списка, если их в нём нет.',
      cat: 'network',
      kind: 'bool',
    },
    {
      key: 'hide-online-players',
      label: 'Скрывать ники онлайн в списке серверов',
      hint: 'Не отправлять список имён игроков при пинге сервера из меню мультиплеера.',
      cat: 'network',
      kind: 'bool',
    },
    {
      key: 'enable-status',
      label: 'Отвечать на пинг в меню мультиплеера',
      hint: 'Если выключить, сервер будет выглядеть оффлайн в списке серверов, но на него всё равно можно будет зайти.',
      cat: 'network',
      kind: 'bool',
    },
    {
      key: 'prevent-proxy-connections',
      label: 'Блокировать VPN / прокси Mojang',
      hint: 'Проверять IP игрока через серверы авторизации.',
      cat: 'network',
      kind: 'bool',
    },
    {
      key: 'accepts-transfers',
      label: 'Разрешить перенос пакетами transfer (1.20.5+)',
      hint: 'Позволяет другим серверам перенаправлять игроков на этот сервер командой /transfer.',
      cat: 'network',
      kind: 'bool',
    },
    {
      key: 'log-ips',
      label: 'Записывать IP-адреса игроков в консоль',
      hint: 'Если выключить, IP-адреса подключающихся игроков будут скрыты в логах сервера.',
      cat: 'network',
      kind: 'bool',
    },

    // --- Ресурспак, RCON и Query ---
    {
      key: 'resource-pack',
      label: 'Ссылка (URL) на ресурспак сервера',
      hint: 'Прямая HTTPS-ссылка на .zip ресурспака, который будет предложен игрокам при входе.',
      cat: 'advanced',
      kind: 'text',
      placeholder: 'https://example.com/pack.zip',
    },
    {
      key: 'resource-pack-sha1',
      label: 'SHA-1 хеш ресурспака',
      hint: '40-символьный SHA-1 для проверки целостности и кэширования ресурспака у клиентов.',
      cat: 'advanced',
      kind: 'text',
      placeholder: 'Необязательно',
    },
    {
      key: 'resource-pack-prompt',
      label: 'Сообщение при загрузке ресурспака',
      hint: 'Текст на экране подтверждения скачивания ресурспака у игрока.',
      cat: 'advanced',
      kind: 'text',
      placeholder: 'Для игры на сервере рекомендуется установить ресурспак',
    },
    {
      key: 'require-resource-pack',
      label: 'Обязательный ресурспак (кик при отказе)',
      hint: 'Если игрок откажется скачать ресурспак сервера, он будет отключён.',
      cat: 'advanced',
      kind: 'bool',
    },
    {
      key: 'enable-query',
      label: 'Мониторинг GameSpy4 Query (enable-query)',
      hint: 'Включает UDP-протокол получения расширенной статистики сервера.',
      cat: 'advanced',
      kind: 'bool',
    },
    {
      key: 'query.port',
      label: 'Порт Query',
      hint: 'UDP-порт для мониторинга Query (обычно совпадает с портом сервера 25565).',
      cat: 'advanced',
      kind: 'number',
      min: 1024,
      max: 65535,
    },
    {
      key: 'enable-rcon',
      label: 'Удалённое управление RCON',
      hint: 'Позволяет отправлять команды на сервер по протоколу RCON (не забудьте задать пароль!).',
      cat: 'advanced',
      kind: 'bool',
    },
    {
      key: 'rcon.port',
      label: 'Порт RCON',
      hint: 'TCP-порт для RCON-клиентов (по умолчанию 25575).',
      cat: 'advanced',
      kind: 'number',
      min: 1024,
      max: 65535,
    },
    {
      key: 'rcon.password',
      label: 'Пароль RCON',
      hint: 'Секретный пароль для подключения по RCON.',
      cat: 'advanced',
      kind: 'text',
      placeholder: 'Задайте надёжный пароль',
    },
    {
      key: 'broadcast-console-to-ops',
      label: 'Показывать команды консоли операторам',
      hint: 'Уведомлять онлайн-операторов в чате о командах, выполненных из консоли.',
      cat: 'advanced',
      kind: 'bool',
    },
    {
      key: 'broadcast-rcon-to-ops',
      label: 'Показывать команды RCON операторам',
      hint: 'Уведомлять онлайн-операторов о командах, выполненных через RCON.',
      cat: 'advanced',
      kind: 'bool',
    },
  ];

  const KNOWN_KEYS = new Set(SCHEMA.map((f) => f.key));
  // A presentation group, not another category or copy of the values.
  const essentialKeys = [
    'max-players', 'gamemode', 'difficulty', 'pvp',
    'white-list', 'server-port', 'view-distance', 'simulation-distance',
  ];
  const essentials = essentialKeys.map(key => SCHEMA.find(field => field.key === key)!);
  const sections = ['essentials', 'chunks', 'gameplay', 'world', 'network', 'advanced'] as const;
  type Section = typeof sections[number];

  const CATEGORIES: { id: CatId; title: string }[] = [
    { id: 'all', title: 'Все разделы' },
    { id: 'chunks', title: 'Чанки и нагрузка' },
    { id: 'gameplay', title: 'Геймплей и правила' },
    { id: 'world', title: 'Мир и спавн мобов' },
    { id: 'network', title: 'Сеть и безопасность' },
    { id: 'advanced', title: 'Ресурспак и RCON' },
    { id: 'custom', title: 'Доп. ключи / Raw' },
  ];

  const SECTION_TITLES: Record<Section, string> = {
    essentials: 'Основные',
    chunks: 'Прорисовка чанков и производительность',
    gameplay: 'Геймплей и правила мира',
    world: 'Генерация мира, измерения и спавн мобов',
    network: 'Сеть, вход игроков и безопасность',
    advanced: 'Ресурспак сервера, RCON и Query',
  };

  let propsMap = $state<Record<string, string>>({});
  let loading = $state(false);
  let saving = $state(false);
  let loadError = $state('');
  let loadRequest = 0;
  let dirty = $state(false);
  let activeCat = $state<CatId>('all');
  let query = $state('');
  let scrollArea = $state<HTMLDivElement>();
  let rawMode = $state(false);
  let rawText = $state('');
  let customKey = $state('');
  let customVal = $state('');

  let loadedServerId: number | null = null;

  $effect(() => {
    const sid = server.id;
    if (sid !== loadedServerId) {
      loadedServerId = sid;
      untrack(() => {
        dirty = false;
        propsMap = {};
        rawText = '';
        loadProps(sid);
      });
    }
  });

  async function loadProps(sid: number) {
    const request = ++loadRequest;
    loading = true;
    loadError = '';
    try {
      const data = await api.getServerProperties(sid);
      if (request !== loadRequest) return;
      propsMap = { ...data };
      syncRawFromMap(propsMap);
      dirty = false;
    } catch (e) {
      if (request === loadRequest) loadError = String(e);
    } finally {
      if (request === loadRequest) loading = false;
    }
  }

  function syncRawFromMap(map: Record<string, string>) {
    rawText = Object.entries(map)
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([k, v]) => `${k}=${v}`)
      .join('\n');
  }

  function applyRawToMap() {
    const next: Record<string, string> = {};
    for (const line of rawText.split('\n')) {
      const trimmed = line.trim();
      if (!trimmed || trimmed.startsWith('#') || trimmed.startsWith('!')) continue;
      const eq = trimmed.indexOf('=');
      if (eq > 0) {
        const k = trimmed.slice(0, eq).trim();
        const v = trimmed.slice(eq + 1);
        if (k) next[k] = v;
      }
    }
    propsMap = next;
  }

  function setProp(key: string, val: string) {
    propsMap = { ...propsMap, [key]: val };
    dirty = true;
  }

  function toggleBool(key: string) {
    const cur = (propsMap[key] ?? 'false').toLowerCase() === 'true';
    setProp(key, cur ? 'false' : 'true');
  }

  function addCustomPair() {
    const k = customKey.trim().replace(/[=\r\n]/g, '');
    if (!k) return;
    setProp(k, customVal);
    customKey = '';
    customVal = '';
  }

  async function saveAll() {
    if (saving || loading || loadError) return;
    saving = true;
    try {
      if (rawMode) {
        applyRawToMap();
      }
      const submitted = propsMap, raw = rawText;
      const updated = await api.saveServerProperties(server.id, submitted);
      if (server.id === updated.id && submitted === propsMap && raw === rawText) {
        dirty = false;
        syncRawFromMap(submitted);
      }
      onRefreshServer(updated);
      onToast(
        updated.status === 'running'
          ? 'server.properties сохранён. Чтобы применить изменения, перезапустите сервер во вкладке «Обзор и ядро».'
          : 'Настройки server.properties сохранены',
        'ok'
      );
    } catch (e) {
      onToast(String(e), 'err');
    } finally {
      saving = false;
    }
  }

  let extraKeys = $derived(
    Object.keys(propsMap)
      .filter((k) => !KNOWN_KEYS.has(k))
      .sort()
  );

  function selectCategory(cat: CatId) {
    activeCat = cat;
    if (scrollArea) scrollArea.scrollTop = 0;
  }

  function fieldsForSection(cat: Section): PropField[] {
    if (activeCat !== 'all' && activeCat !== cat) return [];
    const q = query.trim().toLowerCase();
    const fields = cat === 'essentials' ? essentials : SCHEMA.filter(f =>
      f.cat === cat && (activeCat !== 'all' || !essentialKeys.includes(f.key))
    );
    return fields.filter((f) => {
      if (!q) return true;
      return (
        f.key.toLowerCase().includes(q) ||
        f.label.toLowerCase().includes(q) ||
        f.hint.toLowerCase().includes(q)
      );
    });
  }
</script>

<div class="props-wrap">
  <div class="card props-toolbar">
    <div style="display:flex;align-items:center;gap:10px;flex-wrap:wrap;flex:1;min-width:220px">
      <div style="position:relative;flex:1;min-width:200px;max-width:340px">
        <input
          class="inp"
          placeholder="Поиск настройки (чанки, view-distance, pvp, мобы, вайтлист...)"
          bind:value={query}
        />
      </div>

      <button
        type="button"
        class="btn-secondary mini"
        onclick={() => {
          if (!rawMode) syncRawFromMap(propsMap);
          else applyRawToMap();
          rawMode = !rawMode;
        }}
      >
        {rawMode ? 'Визуальная форма' : 'Текст файла (raw)'}
      </button>

      <button type="button" class="btn-secondary mini" disabled={loading || saving} onclick={() => loadProps(server.id)}>
        {@html ICONS.sync}
        <span>Перечитать</span>
      </button>
    </div>

    <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap">
      <button type="button" class="btn-primary" disabled={saving || loading || Boolean(loadError)} onclick={saveAll}>
        <span>{saving ? 'Сохранение...' : dirty ? 'Сохранить настройки*' : 'Сохранить настройки'}</span>
      </button>
    </div>
  </div>

  {#if !rawMode}
    <div class="seg" style="flex-shrink:0">
      {#each CATEGORIES as cat}
        <button type="button" class:active={activeCat === cat.id} aria-pressed={activeCat === cat.id} onclick={() => selectCategory(cat.id)}>
          {cat.title}
        </button>
      {/each}
    </div>
  {/if}

  {#if loading}
    <div class="empty">Загрузка server.properties...</div>
  {:else if loadError}
    <div class="empty" role="alert">Не удалось прочитать server.properties: {loadError}. Нажмите «Перечитать», чтобы повторить.</div>
  {:else if rawMode}
    <div class="card" style="flex:1;display:flex;flex-direction:column;gap:8px;min-height:0">
      <h3>
        <span>Прямое редактирование server.properties</span>
        <span class="hint mono">Формат: ключ=значение</span>
      </h3>
      <textarea
        class="inp mono"
        style="flex:1;min-height:0;resize:none;line-height:1.5"
        bind:value={rawText}
        oninput={() => (dirty = true)}
      ></textarea>
    </div>
  {:else}
    <div class="props-scroll" bind:this={scrollArea}>
      {#each sections as sec}
        {@const items = fieldsForSection(sec)}
        {#if items.length > 0}
          <div class="card">
            <h3>
              <span>{SECTION_TITLES[sec]}</span>
              <span class="hint mono">{items.length} парам.</span>
            </h3>

            <div class="props-grid">
              {#each items as f (f.key)}
                <div class="prop-item" data-tip={f.hint}>
                  {#if f.kind === 'bool'}
                    <div style="display:flex;align-items:flex-start;justify-content:space-between;gap:12px">
                      <div style="min-width:0">
                        <div class="prop-label">{f.label}</div>
                        <div class="prop-key mono">{f.key}</div>
                        <div class="prop-hint">{f.hint}</div>
                      </div>
                      <button
                        type="button"
                        aria-label={f.label}
                        aria-pressed={(propsMap[f.key] ?? 'false').toLowerCase() === 'true'}
                        class="switch"
                        style="margin-top:2px"
                        class:on={(propsMap[f.key] ?? 'false').toLowerCase() === 'true'}
                        onclick={() => toggleBool(f.key)}
                      ></button>
                    </div>
                  {:else if f.kind === 'range'}
                    {@const numVal = Number(propsMap[f.key] ?? f.min ?? 10)}
                    <div class="prop-head">
                      <div>
                        <div class="prop-label">{f.label}</div>
                        <div class="prop-key mono">{f.key}</div>
                      </div>
                      <div style="display:flex;align-items:center;gap:6px">
                        <input
                          type="number"
                          aria-label={f.label}
                          class="inp mono"
                          style="width:74px;padding:4px 7px;height:28px;text-align:right"
                          min={f.min}
                          max={f.max}
                          step={f.step ?? 1}
                          value={Number.isFinite(numVal) ? numVal : f.min ?? 10}
                          oninput={(e) => setProp(f.key, (e.currentTarget as HTMLInputElement).value)}
                        />
                        {#if f.unit}
                          <span class="val mono" style="color:var(--accent-primary);font-size:11.5px;font-weight:700">{f.unit}</span>
                        {/if}
                      </div>
                    </div>
                    <div class="slider-row" style="margin-top:6px">
                      <input
                        type="range"
                        aria-label={f.label}
                        min={f.min}
                        max={f.max}
                        step={f.step ?? 1}
                        value={Number.isFinite(numVal) ? numVal : f.min ?? 10}
                        oninput={(e) => setProp(f.key, (e.currentTarget as HTMLInputElement).value)}
                      />
                    </div>
                    <div class="prop-hint" style="margin-top:4px">{f.hint}</div>
                  {:else if f.kind === 'select' && f.options}
                    {@const curVal = propsMap[f.key] ?? f.options[0][0]}
                    <div class="prop-label">{f.label}</div>
                    <div class="prop-key mono" style="margin-bottom:6px">{f.key}</div>
                    <select
                      aria-label={f.label}
                      class="inp"
                      value={curVal}
                      onchange={(e) => setProp(f.key, (e.currentTarget as HTMLSelectElement).value)}
                    >
                      {#if !f.options.some(([v]) => v === curVal)}
                        <option value={curVal}>{curVal}</option>
                      {/if}
                      {#each f.options as [optVal, optLabel]}
                        <option value={optVal}>{optLabel}</option>
                      {/each}
                    </select>
                    <div class="prop-hint" style="margin-top:5px">{f.hint}</div>
                  {:else if f.kind === 'number'}
                    <div class="prop-label">{f.label}</div>
                    <div class="prop-key mono" style="margin-bottom:6px">{f.key}</div>
                    <input
                      aria-label={f.label}
                      type="number"
                      class="inp mono"
                      min={f.min}
                      max={f.max}
                      value={propsMap[f.key] ?? '0'}
                      oninput={(e) => setProp(f.key, (e.currentTarget as HTMLInputElement).value)}
                    />
                    <div class="prop-hint" style="margin-top:5px">{f.hint}</div>
                  {:else}
                    <div class="prop-label">{f.label}</div>
                    <div class="prop-key mono" style="margin-bottom:6px">{f.key}</div>
                    <input
                      type="text"
                      class="inp"
                      placeholder={f.placeholder ?? ''}
                      value={propsMap[f.key] ?? ''}
                      oninput={(e) => setProp(f.key, (e.currentTarget as HTMLInputElement).value)}
                    />
                    <div class="prop-hint" style="margin-top:5px">{f.hint}</div>
                  {/if}
                </div>
              {/each}
            </div>
          </div>
        {/if}
      {/each}

      {#if activeCat === 'all' || activeCat === 'custom'}
        <div class="card">
          <h3>
            <span>Дополнительные и нестандартные параметры ({extraKeys.length})</span>
            <span class="hint">Параметры ядер Paper / Purpur / Forge или модов</span>
          </h3>

          {#if extraKeys.length > 0}
            <div class="props-grid" style="margin-bottom:12px">
              {#each extraKeys as ek (ek)}
                <div class="prop-item">
                  <div class="prop-label mono">{ek}</div>
                  <input
                    type="text"
                    class="inp mono"
                    style="margin-top:6px"
                    value={propsMap[ek] ?? ''}
                    oninput={(e) => setProp(ek, (e.currentTarget as HTMLInputElement).value)}
                  />
                </div>
              {/each}
            </div>
          {/if}

          <div style="display:flex;gap:8px;align-items:end;flex-wrap:wrap">
            <div class="field" style="margin-bottom:0;flex:1;min-width:180px">
              <label for="newPropKey">Новый ключ server.properties</label>
              <input id="newPropKey" class="inp mono" placeholder="например, simulation-distance" bind:value={customKey} />
            </div>
            <div class="field" style="margin-bottom:0;flex:1;min-width:180px">
              <label for="newPropVal">Значение</label>
              <input id="newPropVal" class="inp mono" placeholder="значение" bind:value={customVal} />
            </div>
            <button type="button" class="btn-secondary" onclick={addCustomPair}>
              {@html ICONS.plus}
              <span>Добавить параметр</span>
            </button>
          </div>
        </div>
      {/if}
    </div>
  {/if}
</div>
