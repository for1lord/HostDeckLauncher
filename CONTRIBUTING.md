# Как помочь проекту

## Требования

- Node.js 22.
- Rust stable.
- JDK 21 для сборки companion-модуля (сам модуль работает на Java 8).

## Подготовка

```powershell
npm.cmd ci
npm.cmd run check
```

Для UI-тестов установите браузеры Playwright:

```powershell
npx.cmd playwright install
npm.cmd run test:ui
```

## Проверки перед PR

- `npm.cmd run check`
- `npm.cmd run test:ui`
- `cargo fmt --check` в `src-tauri`
- `cargo clippy -- -D warnings` в `src-tauri`
- `cargo test` в `src-tauri`

## Companion-модуль

Собирается скриптом `companion-mod/build.ps1` на Windows или `companion-mod/build.sh` на Linux/macOS. Один JAR работает на всех версиях Minecraft и всех загрузчиках. Подробности — в `companion-mod/README.md`.

## Коммиты и PR

- Conventional Commits: `fix:`, `feat:`, `docs:`, `ci:`, `chore:`.
- Один PR — одна задача. Опишите проблему, способ проверки и версию Windows.
- Не коммитьте `.env`, ключи, токены и журналы с секретами.
- Не смешивайте переформатирование и смысловые правки.

## Документация

README — короткий вход для пользователя. Подробности — в `docs/` и `companion-mod/README.md`.

## Лицензия

Отправляя PR, вы соглашаетесь на распространение кода под MIT.
