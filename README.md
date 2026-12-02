# HostDeck Launcher

Открытый Minecraft-лаунчер со встроенным выделенным сервером на **Tauri v2**, **Rust** и **Svelte 5**.

**Версия:** 0.1.7 · **Лицензия:** [MIT](LICENSE)

![Меню HostDeck Launcher](docs/menu.png)

## Скачать (Windows x64)

Готовые сборки в разделе [**Releases v0.1.7**](https://github.com/for1lord/HostDeckLauncher/releases/tag/v0.1.7):

| Формат | Файл | Примечание |
|---|---|---|
| Установщик (NSIS) | `HostDeck-Launcher-0.1.7-windows-x64-setup.exe` | Рекомендуемый вариант |
| Установщик (MSI) | `HostDeck-Launcher-0.1.7-windows-x64.msi` | Пакет Windows Installer |
| Портативная сборка | `HostDeck-Launcher-0.1.7-windows-x64-portable.zip` | Распаковать и запускать без установки |

## Возможности

- **Клиент и загрузчики**: Vanilla, Fabric, Quilt, NeoForge, Forge + автоподбор Temurin JDK (8 / 17 / 21 / 25).
- **Встроенный мониторинг**: единый Java 8 companion для всех версий Minecraft — мод на Fabric/Quilt и Java-агент на Vanilla/Forge/NeoForge.
- **Встроенный сервер для сборки**: Paper, Purpur, Vanilla, Fabric, NeoForge, Forge, перенос модов в 1 клик (без клиентских), лимит CPU (Job Object), консоль и ZIP-бэкапы.
- **Каталог и сборки**: Modrinth (моды, сборки, шейдеры, ресурспаки, датапаки) + импорт/экспорт `.mrpack`, CurseForge `.zip` и Prism.
- **Миры и аккаунты**: чтение NBT `level.dat`, перенос мира на сервер, Microsoft OAuth (`--ms-oauth`), оффлайн-профили и загрузка скинов.
- **Трей и диагностика**: сворачивание в трей, работа серверов в фоне и локальный HTTP `/diag`.

## Почему HostDeck Launcher, а не Prism Launcher или Modrinth App

- **Выделенный сервер из вашей сборки в 1 клик**: в отличие от Prism и Modrinth App, HostDeck сам ставит сервер (`Paper`, `Purpur`, `Vanilla`, `Fabric`, `NeoForge`, `Forge`), переносит моды без клиентских (пропуская `Sodium`, шейдеры и HUD), переносит одиночный мир и запускает игру сразу на сервер через QuickPlay.
- **Контроль ресурсов ПК**: жёсткий лимит CPU средствами Windows Job Object не даёт серверу или генерации чанков повесить компьютер, а при сворачивании в трей серверы продолжают работать в фоне.
- **Сеть и плагины из коробки**: встроенная проверка TCP/UDP-портов, автоопределение LAN/WAN IP и активных туннелей (`Playit.gg`, `ZeroTier`, `Radmin VPN`), а каталог Modrinth умеет ставить не только моды, но и плагины в `plugins/` для `Paper`/`Purpur`.
- **Лёгкий и открытый (MIT)**: ядро и многопоточные загрузки написаны на **Rust**, интерфейс на **Svelte 5** и нативном WebView2 — без тяжеловесного Electron, рекламы и жёсткой привязки к одному лаунчеру (импорт `.mrpack`, `CurseForge .zip` и `Prism`).
- **Свободный вход и миры**: официальный Microsoft OAuth в изолированном процессе и оффлайн-профили, смена скина и встроенный менеджер миров (чтение NBT `level.dat` и ZIP-бэкапы).

## Сборка из исходников

```powershell
powershell -ExecutionPolicy Bypass -File companion-mod/build.ps1
npm.cmd install
npm.cmd run check
npm.cmd run tauri build
```

Мониторинг собирается один раз под Java 8 и дальше работает на любой версии Minecraft:
`companion-mod/build.ps1` (Windows) или `companion-mod/build.sh` (Linux/macOS).
Подробности — в [`companion-mod/README.md`](companion-mod/README.md).
