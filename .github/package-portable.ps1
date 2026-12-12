[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$LauncherExe,
    [Parameter(Mandatory)][string]$OutputZip
)

$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
$manifest = Join-Path $repoRoot 'src-tauri/Cargo.toml'

# The MSVC build links the loader statically, but already-deployed updater
# versions require the DLL in the archive. Ship the x64 loader from the exact
# WebView2 dependency resolved by Cargo.lock, not a separately downloaded DLL.
$metadataJson = cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc --manifest-path $manifest
if ($LASTEXITCODE -ne 0) { throw 'Could not resolve the locked WebView2 dependency' }
$metadata = $metadataJson | ConvertFrom-Json
$loaders = @($metadata.packages | Where-Object name -eq 'webview2-com-sys')
if ($loaders.Count -ne 1) { throw 'Expected exactly one locked webview2-com-sys package' }
$loaderDir = Split-Path -Parent $loaders[0].manifest_path
$files = [ordered]@{
    'hostdeck-launcher.exe' = $LauncherExe
    'WebView2Loader.dll' = Join-Path $loaderDir 'x64/WebView2Loader.dll'
    'resources/hostdeck-companion.jar' = Join-Path $repoRoot 'src-tauri/resources/hostdeck-companion.jar'
}

$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputZip)
if (Test-Path -LiteralPath $output) { throw "Portable ZIP already exists: $output" }
foreach ($key in $files.Keys) {
    $item = Get-Item -LiteralPath $files[$key]
    if ($item.PSIsContainer -or $item.Length -eq 0 -or $item.Length -gt 128MB) {
        throw "Invalid portable file: $($files[$key])"
    }
}

# Add entries with exactly the names expected by the updater on Windows.
$temporaryZip = "$output.$([guid]::NewGuid().ToString('N')).tmp"
try {
    $zip = [IO.Compression.ZipFile]::Open($temporaryZip, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($key in $files.Keys) {
            $source = (Resolve-Path -LiteralPath $files[$key]).ProviderPath
            [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $source, $key) | Out-Null
        }
    } finally {
        $zip.Dispose()
    }
    [IO.File]::Move($temporaryZip, $output)
} finally {
    if (Test-Path -LiteralPath $temporaryZip) { Remove-Item -LiteralPath $temporaryZip }
}
