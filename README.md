# HostDeck Launcher

Открытый Minecraft-лаунчер со встроенным выделенным сервером на **Tauri v2**, **Rust** и **Svelte 5**.

**Версия:** 0.6.27 · **Лицензия:** [MIT](LICENSE)

![Меню HostDeck Launcher](docs/menu.png)

## Возможности

![Возможности HostDeck Launcher](docs/features.png)

Чтобы откатить отдельный мод, остановите игру или сервер и нажмите **Версии** в строке мода: **Профили → Контент → Моды** или **Серверы → Моды, плагины и бэкапы → Моды**. Выберите совместимый релиз из каталога либо свой JAR того же мода. Лаунчер заменит только этот файл и закрепит версию от автообновления. В том же окне можно **снять закрепление**.

## Почему HostDeck Launcher, а не Prism Launcher или Modrinth App

![Почему HostDeck Launcher, а не Prism Launcher или Modrinth App](docs/why-hostdeck.png)

## Сборка из исходников

```powershell
powershell -ExecutionPolicy Bypass -File companion-mod/build.ps1
npm.cmd install
npm.cmd run check
npm.cmd run tauri build
```

Универсальный companion-модуль собирается один раз под Java 8 (`companion-mod/build.ps1` на Windows или `companion-mod/build.sh` на Linux/macOS) и работает на любой версии Minecraft и любом загрузчике. Подробности — в [`companion-mod/README.md`](companion-mod/README.md).

## Обновления лаунчера

Автообновление из GitHub Releases и его ограничения описаны в [docs/launcher-updates.md](docs/launcher-updates.md).

## Скачать (Windows x64)

Готовые сборки в разделе [**Releases v0.6.27**](https://github.com/for1lord/HostDeckLauncher/releases/tag/v0.6.27):

| Формат | Файл | Примечание |
|---|---|---|
| Установщик (NSIS) | `HostDeck-Launcher-0.6.27-windows-x64-setup.exe` | Рекомендуемый вариант |
| Установщик (MSI) | `HostDeck-Launcher-0.6.27-windows-x64.msi` | Пакет Windows Installer |
| Портативная сборка | `HostDeck-Launcher-0.6.27-windows-x64-portable.zip` | Распаковать и запускать без установки |
