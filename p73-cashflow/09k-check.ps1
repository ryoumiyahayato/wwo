$ErrorActionPreference='Stop'
Set-Location -LiteralPath 'D:\programs\WWO\wwo-p73-cashflow'
$d='D:\programs\WWO\p73-cashflow'
$env:TEMP=$d; $env:TMP=$d; $env:RAYON_NUM_THREADS='8'; $env:CARGO_BUILD_JOBS='3'
while (Get-Process cargo,rustc -ErrorAction SilentlyContinue) { Start-Sleep -Seconds 8 }
& ./rust/strategic-host/tools/wwo-cargo.ps1 -Command check -CargoArguments @('--bin','wwo-map-lab') *> (Join-Path $d '09k-check.log')
"check=$LASTEXITCODE" | Set-Content -LiteralPath (Join-Path $d '09k-check-exit.txt')