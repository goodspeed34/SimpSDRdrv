# Run from PowerShell with Rustup and MSYS2 UCRT64 installed.
param([string]$Msys = 'C:\msys64')

$ErrorActionPreference = 'Stop'
$oldPath = $env:Path
$oldPkg = $env:PKG_CONFIG_PATH
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $bin = Join-Path $Msys 'ucrt64\bin'
    $env:Path = "$bin;$Msys\usr\bin;$oldPath"
    $env:PKG_CONFIG_PATH = Join-Path $Msys 'ucrt64\lib\pkgconfig'
    $messages = cargo +stable-gnu build --locked --release --message-format=json-render-diagnostics
    if ($LASTEXITCODE) { throw 'Cargo build failed' }
    $events = $messages | ForEach-Object { ConvertFrom-Json -InputObject $_ }
    $exe = ($events | Where-Object { $_.executable -and $_.target.name -eq 'SimpSDRdrv' }).executable
    $web = ($events | Where-Object {
        $_.reason -eq 'build-script-executed' -and $_.package_id -match 'webview2-com-sys'
    }).out_dir
    $dist = New-Item -ItemType Directory -Force target\dist\SimpSDRdrv
    Copy-Item -LiteralPath $exe -Destination $dist
    Copy-Item -LiteralPath (Join-Path $web 'x64\WebView2Loader.dll') -Destination $dist
    foreach ($dll in 'libfftw3f-3', 'libFLAC', 'libhidapi-0', 'libportaudio', 'libogg-0', 'libwinpthread-1') {
        Copy-Item -LiteralPath (Join-Path $bin "$dll.dll") -Destination $dist
    }
    # Exclude the local WebView2 profile created on first launch.
    Compress-Archive -Path "$dist\*.exe", "$dist\*.dll" -DestinationPath target\dist\SimpSDRdrv-win-x64.zip -Force
    Write-Output (Join-Path $dist 'SimpSDRdrv.exe')
} finally {
    Pop-Location
    $env:Path = $oldPath
    $env:PKG_CONFIG_PATH = $oldPkg
}
