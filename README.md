# HostDeck Launcher

Открытый Minecraft-лаунчер со встроенным выделенным сервером на **Tauri v2**, **Rust** и **Svelte 5**.

**Версия:** 0.3.5 · **Лицензия:** [MIT](LICENSE)

![Меню HostDeck Launcher](docs/menu.png)

## Возможности

![Возможности HostDeck Launcher](docs/features.png)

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

## Проверка интерфейса

```sh
npm ci
npx playwright install chromium
npm run check
npm run test:ui
```

Тесты открывают настоящий интерфейс в Chromium, подменяя только ответы и события Tauri. Ключ CurseForge, аккаунт Minecraft и игровые файлы не нужны. Проверяются в том числе запоздалые ответы каталога, параметры установки, смена профиля/сервера, ошибки чтения, клавиатурный фокус и минимальный размер окна. Реальное скачивание и запуск игры проверяются отдельно в десктопном приложении.

## Скачать (Windows x64)

Готовые сборки в разделе [**Releases v0.3.5**](https://github.com/for1lord/HostDeckLauncher/releases/tag/v0.3.5):

| Формат | Файл | Примечание |
|---|---|---|
| Установщик (NSIS) | `HostDeck-Launcher-0.3.5-windows-x64-setup.exe` | Рекомендуемый вариант |
| Установщик (MSI) | `HostDeck-Launcher-0.3.5-windows-x64.msi` | Пакет Windows Installer |
| Портативная сборка | `HostDeck-Launcher-0.3.5-windows-x64-portable.zip` | Распаковать и запускать без установки |
