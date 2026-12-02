export interface JvmPreset {
  id: string;
  label: string;
  hint: string;
  args: string;
}

export const CLIENT_JVM_PRESETS: JvmPreset[] = [
  {
    id: 'default',
    label: 'По умолчанию (G1GC)',
    hint: 'Стандартные сбалансированные настройки JVM',
    args: '-XX:+UseG1GC -XX:+UnlockExperimentalVMOptions -XX:G1NewSizePercent=20 -XX:G1ReservePercent=20 -XX:MaxGCPauseMillis=50',
  },
  {
    id: 'lowpc',
    label: 'Слабый ПК (экономия ОЗУ)',
    hint: 'Снижает задержки GC и пиковое потребление памяти',
    args: '-XX:+UseG1GC -XX:+ParallelRefProcEnabled -XX:MaxGCPauseMillis=100 -XX:+UnlockExperimentalVMOptions -XX:G1NewSizePercent=15 -XX:G1MaxNewSizePercent=35',
  },
  {
    id: 'zgc',
    label: 'Generational ZGC (Java 21+)',
    hint: 'Минимальные микрофризы на больших сборках под Java 21+',
    args: '-XX:+UseZGC -XX:+ZGenerational -XX:+AlwaysPreTouch',
  },
  {
    id: 'custom',
    label: 'Пользовательские флаги',
    hint: 'Ручное редактирование строки аргументов ниже',
    args: '',
  },
];

export const SERVER_JVM_PRESETS: JvmPreset[] = [
  {
    id: 'auto',
    label: 'Стандартные (без доп. флагов)',
    hint: 'Запуск только с Xmx/Xms и кодировкой UTF-8',
    args: '',
  },
  {
    id: 'aikar',
    label: "Aikar's Flags (рекомендуется для серверов)",
    hint: 'Проверенный пресет G1GC для стабильного TPS без лагов чанков',
    args: '-XX:+UseG1GC -XX:+ParallelRefProcEnabled -XX:MaxGCPauseMillis=200 -XX:+UnlockExperimentalVMOptions -XX:+DisableExplicitGC -XX:+AlwaysPreTouch -XX:G1NewSizePercent=30 -XX:G1MaxNewSizePercent=40 -XX:G1HeapRegionSize=8M -XX:G1ReservePercent=20 -XX:G1HeapWastePercent=5 -XX:G1MixedGCCountTarget=4 -XX:InitiatingHeapOccupancyPercent=15 -XX:G1MixedGCLiveThresholdPercent=90 -XX:G1RSetUpdatingPauseTimePercent=5 -XX:SurvivorRatio=32 -XX:+PerfDisableSharedMem -XX:MaxTenuringThreshold=1',
  },
  {
    id: 'zgc',
    label: 'Generational ZGC (Java 21+)',
    hint: 'Ультранизкие паузы сборки мусора для серверов с 6+ GB RAM',
    args: '-XX:+UseZGC -XX:+ZGenerational -XX:+AlwaysPreTouch -XX:+DisableExplicitGC',
  },
  {
    id: 'custom',
    label: 'Пользовательские флаги',
    hint: 'Свои аргументы перед -jar server.jar',
    args: '',
  },
];

export function detectJvmPresetId(args: string | undefined | null, presets: JvmPreset[]): string {
  const norm = (args ?? '').trim().replace(/\s+/g, ' ');
  if (!norm && presets.some((p) => p.id === 'auto')) return 'auto';
  const match = presets.find((p) => p.id !== 'custom' && p.args.trim() === norm);
  return match ? match.id : 'custom';
}
