// A local Java Edition reference, not a live Brigadier tree or an allowlist.
// Unknown commands and free-form arguments still go through the normal console.
export interface CommandWord {
  word: string;
  description: string;
  args?: string;
  next?: CommandWord[];
}

const word = (value: string, description: string, args?: string, next?: CommandWord[]): CommandWord =>
  ({ word: value, description, args, next });
const modes = [
  word('survival', 'Выживание'), word('creative', 'Творчество'),
  word('adventure', 'Приключение'), word('spectator', 'Наблюдатель'),
];
const players = [word('@a', 'Все игроки'), word('@p', 'Ближайший игрок'), word('@r', 'Случайный игрок')];
const bools = [word('true', 'Включить'), word('false', 'Выключить')];
const rule = (key: string, description: string) => word(key, description, '[true|false]', bools);

const commands = [
  word('help', 'Справка по командам сервера', '[команда]'),
  word('list', 'Список игроков онлайн'),
  word('say', 'Написать всем от имени сервера', '<сообщение>'),
  word('gamemode', 'Изменить режим игры у игрока', '<режим> <игрок>',
    modes.map(mode => ({ ...mode, args: '<игрок>', next: players }))),
  word('defaultgamemode', 'Режим игры по умолчанию', '<режим>', modes),
  word('difficulty', 'Узнать или изменить сложность', '[сложность]', [
    word('peaceful', 'Мирная'), word('easy', 'Лёгкая'), word('normal', 'Нормальная'), word('hard', 'Сложная'),
  ]),
  word('time', 'Управлять временем мира', '<действие> <значение>', [
    word('set', 'Задать время', '<время>', [
      word('day', 'День'), word('night', 'Ночь'), word('noon', 'Полдень'), word('midnight', 'Полночь'),
    ]),
    word('add', 'Прибавить время', '<время>'),
    word('query', 'Узнать время', '<значение>', [
      word('daytime', 'Время суток в тиках'), word('gametime', 'Возраст мира в тиках'), word('day', 'Номер дня'),
    ]),
  ]),
  word('weather', 'Изменить погоду', '<тип> [длительность]', [
    word('clear', 'Ясно', '[длительность]'), word('rain', 'Дождь', '[длительность]'), word('thunder', 'Гроза', '[длительность]'),
  ]),
  word('gamerule', 'Посмотреть или изменить игровое правило', '<правило> [значение]', [
    rule('keepInventory', 'Сохранение инвентаря после смерти'), rule('doDaylightCycle', 'Смена дня и ночи'),
    rule('doWeatherCycle', 'Смена погоды'), rule('doMobSpawning', 'Естественное появление мобов'),
    rule('mobGriefing', 'Изменение блоков мобами'), rule('doFireTick', 'Распространение огня'),
  ]),
  word('whitelist', 'Управлять белым списком', '<действие> [ник]', [
    word('list', 'Показать белый список'), word('add', 'Добавить игрока', '<ник>'), word('remove', 'Убрать игрока', '<ник>'),
    word('on', 'Включить белый список'), word('off', 'Выключить белый список'), word('reload', 'Перечитать список из файла'),
  ]),
  word('op', 'Выдать права оператора', '<ник>'),
  word('deop', 'Снять права оператора', '<ник>'),
  word('kick', 'Отключить игрока', '<ник> [причина]'),
  word('ban', 'Заблокировать игрока', '<ник> [причина]'),
  word('pardon', 'Снять блокировку', '<ник>'),
  word('tp', 'Телепортировать игрока', '<игрок> <цель или координаты>',
    players.map(player => ({ ...player, args: '<цель или координаты>' }))),
  word('give', 'Выдать предмет', '<игрок> <предмет> [количество]',
    players.map(player => ({ ...player, args: '<предмет> [количество]' }))),
  word('seed', 'Показать сид мира'),
  word('save-all', 'Сохранить мир на диск', '[flush]', [word('flush', 'Дождаться записи чанков')]),
  word('stop', 'Сохранить мир и остановить сервер'),
];
const paperCommands = [
  ...commands,
  word('tps', 'Частота тиков сервера'), word('mspt', 'Время обработки тика'),
  word('plugins', 'Список плагинов'), word('version', 'Версия ядра или плагина', '[плагин]'),
];
export const hasPaperCommands = (core: string) => ['paper', 'purpur', 'paperclip'].includes(core.toLowerCase());

export function consoleCompletions(text: string, caret: number, core: string, discovered: CommandWord[] = []) {
  const trimmed = text.trimStart();
  const start = text.length - trimmed.length + (trimmed.startsWith('/') ? 1 : 0);
  const empty = { items: [] as CommandWord[], from: caret, to: caret, usage: '', prefix: '' };
  if (!trimmed || caret < start || trimmed.startsWith('//')) return empty;

  // Resolve only complete words before the caret. Replace the current word,
  // never the slash, preceding whitespace, or arguments to its right.
  const tokens = text.slice(start, caret).split(/\s+/);
  const prefix = tokens.pop()!;
  const suffix = text.slice(caret).match(/^\S+/)?.[0] ?? '';
  const builtins = hasPaperCommands(core) ? paperCommands : commands;
  const known = new Set(builtins.map(c => c.word.toLowerCase()));
  let choices = [...builtins, ...discovered.filter(c => !known.has(c.word.toLowerCase()))];
  let usage = '';
  const path: string[] = [];
  for (const token of tokens) {
    const parent = choices.find(c => c.word.toLowerCase() === token.toLowerCase());
    if (!parent) return { ...empty, usage };
    path.push(parent.word);
    usage = parent.args ? `${path.join(' ')} ${parent.args}` : '';
    choices = parent.next ?? [];
  }
  return {
    items: choices.filter(c => c.word.toLowerCase().startsWith(prefix.toLowerCase())),
    from: caret - prefix.length,
    to: caret + suffix.length,
    usage,
    prefix,
  };
}

export function consoleText(raw: string) {
  // Ordinary /commands are written to server stdin without the chat slash.
  // Don't reinterpret plugin-specific //commands or slashes inside arguments.
  return raw.trim().replace(/^\/(?!\/)/, '').trimStart();
}
