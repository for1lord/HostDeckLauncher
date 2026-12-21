# HostDeck Launcher

[![Latest release](https://img.shields.io/github/v/release/for1lord/HostDeckLauncher)](https://github.com/for1lord/HostDeckLauncher/releases/latest)
[![License: MIT](https://img.shields.io/github/license/for1lord/HostDeckLauncher)](LICENSE)

Открытый Minecraft-лаунчер со встроенным выделенным сервером на **Tauri v2**, **Rust** и **Svelte 5**.

![Меню HostDeck Launcher](docs/menu.png)

## Возможности

![Возможности HostDeck Launcher](docs/features.png)

Во время загрузки нажмите на индикатор задачи в верхней панели. В открывшемся списке можно проверить прогресс, убрать ожидающую загрузку из очереди или перейти в каталог.

В **Настройках** можно изменить масштаб интерфейса от 80 до 150%. В узком окне список профилей или серверов временно сворачивается. Его можно раскрыть стрелкой над списком без изменения сохранённой настройки.

Чтобы откатить отдельный мод, остановите игру или сервер и нажмите **Версии** в строке мода: **Профили → Контент → Моды** или **Серверы → Моды, плагины и бэкапы → Моды**. Выберите совместимый релиз из каталога либо свой JAR того же мода. Лаунчер заменит только этот файл и закрепит версию от автообновления. В том же окне можно **снять закрепление**.

## Почему HostDeck Launcher, а не Prism Launcher или Modrinth App

![Почему HostDeck Launcher, а не Prism Launcher или Modrinth App](docs/why-hostdeck.png)

## Скачать (Windows x64)

Готовые сборки — в разделе [**Releases**](https://github.com/for1lord/HostDeckLauncher/releases/latest).

| Формат | Файл | Примечание |
| --- | --- | --- |
| Установщик (NSIS) | `HostDeck-Launcher-<версия>-windows-x64-setup.exe` | Рекомендуемый вариант |
| Установщик (MSI) | `HostDeck-Launcher-<версия>-windows-x64.msi` | Пакет Windows Installer |
| Портативная сборка | `HostDeck-Launcher-<версия>-windows-x64-portable.zip` | Распаковать и запускать без установки |

> [!NOTE]
> Ключи и цифровая подпись не используются. SHA-256 проверяет целостность загрузки, но не подтверждает авторство. Ограничения автообновления — в [docs/launcher-updates.md](docs/launcher-updates.md).

## Сборка из исходников

Нужны Node.js 22, Rust stable и JDK для companion-модуля.

```powershell
powershell -ExecutionPolicy Bypass -File companion-mod/build.ps1
npm.cmd install
npm.cmd run check
npm.cmd run tauri build
```

Универсальный companion-модуль собирается один раз под Java 8 (`companion-mod/build.ps1` на Windows или `companion-mod/build.sh` на Linux/macOS) и работает на любой версии Minecraft и любом загрузчике. Подробности — в [`companion-mod/README.md`](companion-mod/README.md).

## Обновления лаунчера

Автообновление из GitHub Releases и его ограничения описаны в [docs/launcher-updates.md](docs/launcher-updates.md).

## Остановка серверов и резервные копии

Обычная остановка отправляет Minecraft команду `stop` и ждёт завершения процесса до 60 секунд. Таймаут можно изменить переменной окружения `HOSTDECK_SERVER_STOP_TIMEOUT_SECS` (30–120 секунд). Если сервер не завершился, лаунчер оставляет его работающим. Принудительная остановка доступна отдельно и может привести к потере несохранённых изменений.

Для согласованного снимка мира остановите игру или сервер перед копированием. Лаунчер проверяет содержимое ZIP перед тем, как опубликовать бэкап, и не заменяет существующий архив при ошибке.

## Участие и лицензия

Правила разработки — в [CONTRIBUTING.md](CONTRIBUTING.md). Об уязвимостях — в [SECURITY.md](SECURITY.md), не через публичный issue.

Проект распространяется под лицензией MIT, см. [LICENSE](LICENSE).
