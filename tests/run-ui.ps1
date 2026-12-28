param([switch]$Small)
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
$Target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root "target" }
$App = Join-Path $Target 'debug\linkshare.exe'
if (-not (Test-Path -LiteralPath $App)) { throw "Build the debug application first" }
$SavedDir = $env:LINKSHARE_QA
$SavedSize = $env:LINKSHARE_SMALL
$Dir = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ("LinkShare-qa-" + [Guid]::NewGuid().ToString("N")))
$Report = Join-Path $Dir.FullName "report.txt"
$env:LINKSHARE_QA = $Dir.FullName
$env:LINKSHARE_SMALL = if ($Small) { "1" } else { $null }
$Proc = $null
try {
    $Proc = Start-Process -FilePath $App -WindowStyle Hidden -PassThru -RedirectStandardError (Join-Path $Dir.FullName 'debug.log')
    $Watch = [Diagnostics.Stopwatch]::StartNew()
    while ($Watch.Elapsed.TotalSeconds -lt 115) {
        Start-Sleep -Milliseconds 300
        $Proc.Refresh()
        if ($Proc.HasExited) { throw "Application exited before finishing tests" }
        if (-not (Test-Path -LiteralPath $Report)) { continue }
        $Lines = @(Get-Content -LiteralPath $Report)
        if ($Lines -match "^(FAIL|ERROR)") { throw ($Lines -join [Environment]::NewLine) }
        if ($Lines -contains 'DONE') {
            Write-Output $Lines
            Write-Output $Report
            return
        }
    }
    throw "Time limit reached. See $Report"
} finally {
    if ($Proc -and -not $Proc.HasExited) {
        [void]$Proc.CloseMainWindow()
        if (-not $Proc.WaitForExit(8000)) { $Proc.Kill() }
    }
    $env:LINKSHARE_QA = $SavedDir
    $env:LINKSHARE_SMALL = $SavedSize
}
