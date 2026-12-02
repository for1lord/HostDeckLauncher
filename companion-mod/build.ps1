$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$buildDir = Join-Path $root "build"
$stubOut = Join-Path $buildDir "stub-classes"
$modOut = Join-Path $buildDir "mod-classes"
$manifest = Join-Path $buildDir "MANIFEST.MF"
$jarDest = Join-Path (Split-Path -Parent $root) "src-tauri\resources\hostdeck-companion.jar"
$legacyJar = Join-Path (Split-Path -Parent $root) "src-tauri\resources\hostdeck-companion-fabric.jar"

Remove-Item -Recurse -Force $buildDir -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $stubOut, $modOut, (Split-Path -Parent $jarDest) | Out-Null

# Compile-time only: the real ClientModInitializer is supplied by Fabric/Quilt Loader at runtime.
# The stub must never be packed into the final JAR.
javac --release 8 -d $stubOut (Join-Path $root "compile-only\net\fabricmc\api\ClientModInitializer.java")

# One Java 8 bytecode artifact for every Minecraft version and loader.
# HostDeckCompanionAgent only needs the JVM; HostDeckCompanionMod is the optional Fabric/Quilt entrypoint.
$sources = @(
    (Join-Path $root "src\main\java\dev\hostdeck\companion\HostDeckCompanionCore.java"),
    (Join-Path $root "src\main\java\dev\hostdeck\companion\HostDeckCompanionAgent.java"),
    (Join-Path $root "src\main\java\dev\hostdeck\companion\HostDeckCompanionMod.java")
)
javac --release 8 -cp $stubOut -d $modOut $sources

# Copy mod resources into JAR root.
Copy-Item (Join-Path $root "src\main\resources\fabric.mod.json") (Join-Path $modOut "fabric.mod.json")

@"
Manifest-Version: 1.0
Premain-Class: dev.hostdeck.companion.HostDeckCompanionAgent
Agent-Class: dev.hostdeck.companion.HostDeckCompanionAgent
Can-Redefine-Classes: false
Can-Retransform-Classes: false
Implementation-Title: HostDeck Companion
Implementation-Version: 0.2.0
"@ | Set-Content -Path $manifest -Encoding Ascii

jar --create --file $jarDest --manifest $manifest -C $modOut .

# Older builds shipped this name. Remove it so a stale Java 17 / HttpClient artifact is never bundled.
Remove-Item -Force $legacyJar -ErrorAction SilentlyContinue

Write-Host "Built $jarDest (Java 8+, Fabric/Quilt mod + universal Java agent)"
