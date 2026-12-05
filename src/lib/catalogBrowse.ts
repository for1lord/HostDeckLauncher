// Translations are display aliases, never a list of allowed categories. New
// provider tags remain selectable by their original IDs without a launcher update.
const aliases = new Map(Object.entries({
  categories: 'Темы', features: 'Особенности', resolutions: 'Разрешение', performance: 'Производительность',
  adventure: 'Приключения', cursed: 'Необычные', decoration: 'Декор', economy: 'Экономика', equipment: 'Снаряжение',
  food: 'Еда', 'game-mechanics': 'Игровая механика', library: 'Библиотеки', magic: 'Магия', management: 'Управление',
  minigame: 'Мини-игры', mobs: 'Мобы', optimization: 'Оптимизация', social: 'Общение', storage: 'Хранение',
  technology: 'Технологии', transportation: 'Транспорт', utility: 'Инструменты', worldgen: 'Генерация мира',
  'world-gen': 'Генерация мира', multiplayer: 'Мультиплеер', quests: 'Задания', lightweight: 'Лёгкие',
  'vanilla-like': 'В стиле Vanilla', challenging: 'Сложные', combat: 'Сражения', themed: 'Тематические',
  fabric: 'Fabric', forge: 'Forge', neoforge: 'NeoForge', quilt: 'Quilt', paper: 'Paper', spigot: 'Spigot',
}));
export function categoryTitle(name: string) {
  return aliases.get(name.toLowerCase().replace(/[ _]+/g, '-')) ?? name;
}

export const isModLoader = (loader: string) => ['fabric', 'forge', 'neoforge', 'quilt'].includes(loader.toLowerCase());
export const isPluginCore = (core: string) => ['paper', 'purpur', 'spigot', 'folia'].includes(core.toLowerCase());

// Keep all nearby pages visible without rendering thousands of buttons.
export function pageLinks(current: number, last: number) {
  if (last <= 7) return Array.from({ length: last }, (_, i) => i + 1);
  const start = Math.max(2, Math.min(current - 1, last - 3));
  return [1, start, start + 1, start + 2, last];
}

export type CatalogLayout = 'list' | 'grid';
export function readCatalogLayout(): CatalogLayout {
  try { return localStorage.getItem('hostdeck.catalog.layout') === 'grid' ? 'grid' : 'list'; }
  catch { return 'list'; }
}
export function saveCatalogLayout(layout: CatalogLayout) {
  try { localStorage.setItem('hostdeck.catalog.layout', layout); } catch { /* storage is optional */ }
}
