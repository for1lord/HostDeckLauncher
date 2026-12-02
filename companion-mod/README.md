# HostDeck Companion (universal)

Встроенный мониторинг HostDeck Launcher. Один и тот же JAR работает на **всех версиях Minecraft**
и **всех загрузчиках**, которые поддерживает лаунчер.

## Как это устроено

| Загрузчик | Способ подключения | Что запускает монитор |
| --- | --- | --- |
| Fabric, Quilt | обычный клиентский мод в `mods/` | `fabric.mod.json` → `HostDeckCompanionMod#onInitializeClient` |
| Vanilla, Forge, NeoForge | `-javaagent:` в аргументах JVM | `Premain-Class` → `HostDeckCompanionAgent#premain` |

Обе точки входа вызывают `HostDeckCompanionCore.start(...)`, поэтому:

- мод не использует классы Minecraft и API загрузчиков (кроме `ClientModInitializer`), значит не
  зависит от версии игры и не требует отдельной сборки под каждую версию;
- на Forge/NeoForge не нужны `mods.toml` / `neoforge.mods.toml` и отдельные `@Mod`-классы;
- повторный запуск (агент + entrypoint, или два раза подряд) не создаёт второй поток опроса —
  защита через `AtomicBoolean` и JVM-свойство `hostdeck.companion.started`.

## Совместимость

- Байткод Java 8 (`--release 8`), запускается на Java 8 … 25+;
- HTTP-опрос лаунчера на `127.0.0.1:<hostdeck.ipcPort>` (по умолчанию `29485`) через
  `HttpURLConnection` с `Proxy.NO_PROXY` — системный прокси не мешает loopback-запросу;
- `fabric.mod.json` больше не требует конкретную версию Fabric Loader (`"fabricloader": "*"`),
  поэтому мод грузится и на старых сборках (например, Loader 0.14.x для Minecraft 1.14–1.16);
- если endpoint недоступен, поток опроса молча помечает статус `offline` и не роняет игру.

## Сборка

```pwsh
# Windows
pwsh -File companion-mod/build.ps1
```

```bash
# Linux / macOS
companion-mod/build.sh            # javac/jar из PATH
companion-mod/build.sh /path/to/jdk-17
```

Результат: `src-tauri/resources/hostdeck-companion.jar` (он попадает в бандл через
`src-tauri/tauri.conf.json`). Каталог `companion-mod/build/` — временный и в git не хранится.

## Проверка

```bash
# агент (Vanilla/Forge/NeoForge)
java -javaagent:src-tauri/resources/hostdeck-companion.jar -jar client.jar

# в логе Minecraft должно появиться:
# [HostDeck Companion] IPC monitor started by HostDeck Java agent on http://127.0.0.1:29485/
```

На Fabric/Quilt агент не добавляется: мод копируется в `mods/` инстанса, а при выключенном
переключателе мониторинга удаляется вместе с `hostdeck/hostdeck-companion.jar`.
