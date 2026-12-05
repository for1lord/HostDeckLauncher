# HostDeck Launcher

Открытый Minecraft-лаунчер со встроенным выделенным сервером на **Tauri v2**, **Rust** и **Svelte 5**.

**Версия:** 0.4.6 · **Лицензия:** [MIT](LICENSE)

![Меню HostDeck Launcher](docs/menu.png)

## Возможности

![Возможности HostDeck Launcher](docs/features.png)

В каталоге нажмите **ПКМ по названию**, чтобы скопировать ссылку на страницу проекта. В контенте профиля это работает для распознанных файлов. Обычный клик по названию или значку открывает описание внутри лаунчера.

Файл `.mrpack`, ZIP-сборку CurseForge или Prism можно перетащить в любое место окна. Ссылка из браузера на сборку Modrinth или CurseForge тоже подойдёт. Каждая сборка создаёт **новый профиль**; выбирать или очищать существующий не нужно.

В **Каталог → Загрузки** видны активная установка и очередь. Можно выбирать следующие моды, версии и цели, не дожидаясь окончания загрузки. Задания выполняются по одному в порядке добавления; ошибочное не блокирует следующие, а ожидающее можно убрать. Очередь сохраняется при переходах между вкладками, но не после выхода из лаунчера.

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

## Скачать (Windows x64)

Готовые сборки в разделе [**Releases v0.4.6**](https://github.com/for1lord/HostDeckLauncher/releases/tag/v0.4.6):

| Формат | Файл | Примечание |
|---|---|---|
| Установщик (NSIS) | `HostDeck-Launcher-0.4.6-windows-x64-setup.exe` | Рекомендуемый вариант |
| Установщик (MSI) | `HostDeck-Launcher-0.4.6-windows-x64.msi` | Пакет Windows Installer |
| Портативная сборка | `HostDeck-Launcher-0.4.6-windows-x64-portable.zip` | Распаковать и запускать без установки |
