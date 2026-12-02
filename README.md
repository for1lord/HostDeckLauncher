# HostDeck Launcher

Открытый лаунчер Minecraft (лицензия **MIT**) со встроенным менеджером выделенных серверов, созданный с нуля на **Tauri v2** (Rust), **Svelte 5**, **TypeScript** и в визуальной системе **HostDeck Wootility UI**.

## Скачать готовую сборку (Windows x64)
Готовые файлы доступны в разделе [Releases (v0.1.1)](https://github.com/for1lord/HostDeckLauncher/releases/tag/v0.1.1):
- **NSIS-установщик**: `HostDeck-Launcher-0.1.1-windows-x64-setup.exe` (включает `WebView2Loader.dll`)
- **MSI-установщик**: `HostDeck-Launcher-0.1.1-windows-x64.msi`
- **Портативный архив**: `HostDeck-Launcher-0.1.1-windows-x64-portable.zip` (при переносе держите `hostdeck-launcher.exe`, `WebView2Loader.dll` и папку `resources/hostdeck-companion-fabric.jar` рядом друг с другом).

## Основные возможности
- **Профили клиента и загрузчики**: создание инстансов **Vanilla, Fabric, Quilt, NeoForge, Forge** с автоматическим разрешением метаданных Mojang, проверкой SHA-1 для ассетов/библиотек и автоустановкой **Eclipse Adoptium Temurin JDK (8 / 17 / 21 / 25)**.
- **Встроенный сервер и «Сервер-спутник»**: запуск серверов **Paper, Purpur, Vanilla, Fabric, NeoForge, Forge** прямо из лаунчера, ограничение CPU на Windows через `JOBOBJECT_CPU_RATE_CONTROL_INFORMATION` (и троттлинг на Linux), редактор `server.properties` (с экранированием кириллицы `\uXXXX`), живая консоль ввода команд, график нагрузки CPU за 60 секунд и ZIP-бэкапы. Синхронизация клиентского инстанса со спутником в 1 клик с автоматическим пропуском клиентских модов (Sodium, Iris и т.п.).
- **Каталог Modrinth и управление контентом**: поиск модов, сборок, шейдеров, ресурспаков и датапаков, фильтр `server_side`, автоустановка обязательных зависимостей и быстрое включение/отключение файлов (`.disabled`).
- **Импорт/экспорт сборок и менеджер миров**: импорт `.mrpack`, CurseForge `.zip` и Prism `mmc-pack.json`, экспорт `.mrpack`, чтение NBT `level.dat` (превью `icon.png`, режим игры, seed, размер), бэкапы миров и перенос одиночного мира на встроенный сервер.
- **Аккаунты и скины**: вход через официальный Microsoft Live WebView OAuth (`client_id=00000000402b5328`), опциональный Azure Device Code Flow, оффлайн-профили с детерминированным UUIDv3, предпросмотр и загрузка PNG-скинов (`classic` / `slim`).
- **Системный трей и мод-спутник**: сворачивание в трей с сохранением работы серверов в фоне и локальный HTTP IPC (`127.0.0.1:<companionIpcPort>`) для встроенного Fabric-мода (`companion-mod/`).

## Структура репозитория
- `src/` — интерфейс на Svelte 5 + TypeScript (Wootility UI)
- `src-tauri/` — бэкенд на Rust и конфигурация Tauri v2 (`--ms-oauth` изоляция, `/diag` телеметрия, NSIS хук для `WebView2Loader.dll`)
- `companion-mod/` — исходники и скрипт сборки клиентского Fabric-мода (`hostdeck-companion-fabric.jar`)
- `mcp-inspector/` — локальный MCP-сервер и однофайловый MCP App (`hostdeck-launcher-mcp.exe` + `@modelcontextprotocol/ext-apps`) для диагностики WebView2, процессов и DOM прямо внутри IDE

## Сборка из исходников (Windows)
Требуются Rust (MSVC или `x86_64-pc-windows-gnullvm`), Node.js LTS и JDK 17+:

```powershell
powershell -ExecutionPolicy Bypass -File companion-mod/build.ps1
npm.cmd install
npm.cmd run check
cd src-tauri; cargo test --no-fail-fast; cd ..
npm.cmd run tauri build
```

## Лицензия
[MIT](LICENSE)
