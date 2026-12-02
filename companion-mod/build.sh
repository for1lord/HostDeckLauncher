#!/usr/bin/env bash
# Builds the universal HostDeck companion JAR:
#   * Java 8 bytecode, so it runs on every Minecraft/Java version the launcher supports
#   * a Fabric/Quilt client mod (fabric.mod.json + ClientModInitializer entrypoint)
#   * a JVM agent (Premain-Class), used by the launcher on Vanilla, Forge and NeoForge
#
# Usage: companion-mod/build.sh [path-to-jdk-8-or-newer]
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
build_dir="$root/build"
stub_out="$build_dir/stub-classes"
mod_out="$build_dir/mod-classes"
jar_dest="$(dirname "$root")/src-tauri/resources/hostdeck-companion.jar"
legacy_jar="$(dirname "$root")/src-tauri/resources/hostdeck-companion-fabric.jar"

javac_bin="javac"
jar_bin="jar"
if [[ $# -ge 1 ]]; then
  javac_bin="$1/bin/javac"
  jar_bin="$1/bin/jar"
fi

rm -rf "$build_dir"
mkdir -p "$stub_out" "$mod_out" "$(dirname "$jar_dest")"

# Compile-time only: the real ClientModInitializer is supplied by Fabric/Quilt Loader at runtime,
# so the stub must never end up in the final JAR.
"$javac_bin" --release 8 -d "$stub_out" "$root/compile-only/net/fabricmc/api/ClientModInitializer.java"

"$javac_bin" --release 8 -cp "$stub_out" -d "$mod_out" \
  "$root/src/main/java/dev/hostdeck/companion/HostDeckCompanionCore.java" \
  "$root/src/main/java/dev/hostdeck/companion/HostDeckCompanionAgent.java" \
  "$root/src/main/java/dev/hostdeck/companion/HostDeckCompanionMod.java"

cp "$root/src/main/resources/fabric.mod.json" "$mod_out/fabric.mod.json"

printf '%s\n' \
  'Manifest-Version: 1.0' \
  'Premain-Class: dev.hostdeck.companion.HostDeckCompanionAgent' \
  'Agent-Class: dev.hostdeck.companion.HostDeckCompanionAgent' \
  'Can-Redefine-Classes: false' \
  'Can-Retransform-Classes: false' \
  'Implementation-Title: HostDeck Companion' \
  'Implementation-Version: 0.2.0' \
  > "$build_dir/MANIFEST.MF"

"$jar_bin" --create --file "$jar_dest" --manifest "$build_dir/MANIFEST.MF" -C "$mod_out" .

# Older builds shipped this name. Remove it so a stale Java 17 / HttpClient artifact is never bundled.
rm -f "$legacy_jar"

echo "Built $jar_dest (Java 8+, Fabric/Quilt mod + universal Java agent)"
