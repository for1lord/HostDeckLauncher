# HostDeck Launcher

Открытый Minecraft-лаунчер со встроенным выделенным сервером на **Tauri v2**, **Rust** и **Svelte 5**.

**Версия:** 0.1.2 · **Лицензия:** [MIT](LICENSE)

![Меню HostDeck Launcher](docs/menu.png)

## Скачать (Windows x64)

Готовые сборки в разделе [**Releases v0.1.2**](https://github.com/for1lord/HostDeckLauncher/releases/tag/v0.1.2):

| Формат | Файл | Примечание |
|---|---|---|
| Установщик (NSIS) | `HostDeck-Launcher-0.1.2-windows-x64-setup.exe` | Рекомендуемый вариант |
| Установщик (MSI) | `HostDeck-Launcher-0.1.2-windows-x64.msi` | Пакет Windows Installer |
| Портативная сборка | `HostDeck-Launcher-0.1.2-windows-x64-portable.zip` | Распаковать и запускать без установки |

## Возможности

- **Клиент и загрузчики**: Vanilla, Fabric, Quilt, NeoForge, Forge + автоподбор Temurin JDK (8 / 17 / 21 / 25).
- **Встроенный сервер для сборки**: Paper, Purpur, Vanilla, Fabric, NeoForge, Forge, перенос модов в 1 клик (без клиентских), лимит CPU (Job Object), консоль и ZIP-бэкапы.
- **Каталог и сборки**: Modrinth (моды, сборки, шейдеры, ресурспаки, датапаки) + импорт/экспорт `.mrpack`, CurseForge `.zip` и Prism.
- **Миры и аккаунты**: чтение NBT `level.dat`, перенос мира на сервер, Microsoft OAuth (`--ms-oauth`), оффлайн-профили и загрузка скинов.
- **Трей и диагностика**: работа серверов в фоне и локальный MCP-инспектор ([`mcp-inspector/`](mcp-inspector)).

## Сборка из исходников

```powershell
powershell -ExecutionPolicy Bypass -File companion-mod/build.ps1
npm.cmd install
npm.cmd run check
npm.cmd run tauri build
```
