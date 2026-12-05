# HostDeck Launcher

Открытый Minecraft-лаунчер со встроенным выделенным сервером на **Tauri v2**, **Rust** и **Svelte 5**.

**Версия:** 0.4.5 · **Лицензия:** [MIT](LICENSE)

![Меню HostDeck Launcher](docs/menu.png)

## Возможности

![Возможности HostDeck Launcher](docs/features.png)

**Каталог Modrinth и CurseForge.** Выберите тип контента и тему из категорий площадки. Поиск обновляется при вводе; Enter запускает его сразу. «Все категории» снимает только фильтр темы. Результаты можно смотреть списком или плитками, по 12, 24 или 48 проектов на странице. Нажмите на иконку или название проекта, чтобы прочитать полное описание в лаунчере. Кнопка «Назад к результатам» сохраняет фильтры и возвращает на прежнее место в выдаче.

Для дополнений каталог подставляет версию Minecraft и подходящий загрузчик выбранного профиля или сервера. Эти фильтры можно снять. Для сборок изначально доступны все версии и загрузчики: при установке создаётся новый профиль.

**Установленные моды.** В профиле откройте «Контент» и нажмите на иконку или название мода. Описание откроется в лаунчере; «Назад к контенту профиля» вернёт вас к тому же файлу. Если у импортированного файла нет ID проекта, лаунчер ищет точное совпадение по SHA-1 на Modrinth, а не по названию.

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

Готовые сборки в разделе [**Releases v0.4.5**](https://github.com/for1lord/HostDeckLauncher/releases/tag/v0.4.5):

| Формат | Файл | Примечание |
|---|---|---|
| Установщик (NSIS) | `HostDeck-Launcher-0.4.5-windows-x64-setup.exe` | Рекомендуемый вариант |
| Установщик (MSI) | `HostDeck-Launcher-0.4.5-windows-x64.msi` | Пакет Windows Installer |
| Портативная сборка | `HostDeck-Launcher-0.4.5-windows-x64-portable.zip` | Распаковать и запускать без установки |
