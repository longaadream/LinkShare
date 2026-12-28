param([switch]$Offline,[switch]$DebugBuild)
$ErrorActionPreference = "Stop"
Push-Location -LiteralPath $PSScriptRoot
try {
    $Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $PSScriptRoot 'target' }
    $Mode = if ($DebugBuild) { 'debug' } else { 'release' }
    if (-not ((rustc.exe -vV) -match 'host: x86_64-pc-windows-gnu')) {
        throw "Select the x86_64-pc-windows-gnu Rust toolchain and add MinGW64 windres and gcc to PATH."
    }
    $Gateway = (Get-FileHash -Algorithm SHA256 -LiteralPath 'vendor\pcap2socks.exe').Hash
    if ($Gateway -ne 'DE84F4A32C8C9D4888197345D52BA793E4BDF510614852E76F336F627E43DEF3') {
        throw "Unexpected pcap2socks 0.6.2 binary."
    }
    $Arguments = @('build','--locked','--bin','linkshare')
    if (-not $DebugBuild) { $Arguments += '--release' }
    if ($Offline) { $Arguments += '--offline' }
    cargo.exe @Arguments
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    $Bin = Join-Path $Target $Mode
    $Loader = Get-ChildItem -LiteralPath (Join-Path $Bin 'build') -Filter 'WebView2Loader.dll' -File -Recurse |
        Where-Object { $_.Directory.Name -eq 'x64' -and (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash -eq '86545B66CDB0603BC26B626FB9AD610CB6E71F28D468F5EA66DF23B03DDA96D5' } |
        Select-Object -First 1
    if (-not $Loader) { throw "Missing the matching WebView2 SDK 1.0.3800.47 x64 loader" }
    Copy-Item -LiteralPath $Loader.FullName -Destination (Join-Path $Bin 'WebView2Loader.dll') -Force
    Write-Output (Join-Path $Bin 'linkshare.exe')
} finally {
    Pop-Location
}
