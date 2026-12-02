# HostDeck Launcher

Clean-room, MIT-licensed Minecraft Launcher with a built-in dedicated server manager, built with **Tauri v2** (Rust), **Svelte 5**, **TypeScript**, and the **HostDeck Wootility UI** design system.

## Key Features
- **Client Profiles & Loaders**: Create Vanilla, Fabric, Quilt, NeoForge, and Forge instances with automatic Mojang meta resolution, asset/library SHA-1 verification, and automatic Adoptium Temurin JDK (8/17/21/25) provisioning.
- **Built-in Dedicated Server & Companion Sync**: Run Paper, Purpur, Vanilla, Fabric, NeoForge, or Forge servers directly inside the launcher with Windows Job Object (`JOBOBJECT_CPU_RATE_CONTROL_INFORMATION`) / Linux throttling, live `server.properties` editing (`\uXXXX` Cyrillic escaping), live stdin console, 60s CPU chart, and ZIP backups. Synchronize any client profile to a 1-click companion server (automatically skipping client-only mods such as Sodium/Iris).
- **Modrinth Catalog & Content Manager**: Search Mods, Modpacks, Shaders, Resourcepacks, and Datapacks with `server_side` filtering, automatic required dependency installation, and per-file Enable/Disable/Delete controls.
- **Import / Export & Worlds Manager**: Import `.mrpack`, CurseForge `.zip`, and Prism `mmc-pack.json` packs, export `.mrpack`, inspect `level.dat` (NBT) saves with icons and seeds, create world backups, and transfer singleplayer saves to a built-in server.
- **Accounts & Skins**: Microsoft Live desktop WebView OAuth (`client_id=00000000402b5328`), optional custom Azure Device Code Flow, offline UUIDv3 profiles, and Mojang skin upload (`classic` / `slim`).
- **System Tray & Companion Mod IPC**: Close/minimize to tray keeping servers online, plus optional clean-room Fabric companion mod (`companion-mod/`) polling `127.0.0.1:<companionIpcPort>`.

## Development & Build
```powershell
powershell -ExecutionPolicy Bypass -File companion-mod/build.ps1
npm.cmd install
npm.cmd run check
npm.cmd run tauri build
```
