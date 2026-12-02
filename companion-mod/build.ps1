$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$stubOut = Join-Path $root "build\stub-classes"
$modOut = Join-Path $root "build\mod-classes"
$jarDest = Join-Path (Split-Path -Parent $root) "src-tauri\resources\hostdeck-companion-fabric.jar"

Remove-Item -Recurse -Force (Join-Path $root "build") -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $stubOut, $modOut, (Split-Path -Parent $jarDest) | Out-Null

# 1. Compile Fabric ClientModInitializer stub (compile-time only)
javac --release 17 -d $stubOut (Join-Path $root "compile-only\net\fabricmc\api\ClientModInitializer.java")

# 2. Compile companion mod bytecode against Java 17 + stub classpath
javac --release 17 -cp $stubOut -d $modOut (Join-Path $root "src\main\java\dev\hostdeck\companion\HostDeckCompanionMod.java")

# 3. Copy mod resources into jar root
Copy-Item (Join-Path $root "src\main\resources\fabric.mod.json") (Join-Path $modOut "fabric.mod.json")

# 4. Pack clean JAR without stub interface
jar --create --file $jarDest -C $modOut .
Write-Host "Built $jarDest"
