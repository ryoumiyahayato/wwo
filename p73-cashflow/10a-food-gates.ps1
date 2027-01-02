$ErrorActionPreference='Stop'
Set-Location -LiteralPath 'D:\programs\WWO\wwo-p73-cashflow'
$d='D:\programs\WWO\p73-cashflow'
$env:TEMP=$d; $env:TMP=$d; $env:WWO_P73_SCRATCH=$d; $env:WWO_P73_FOOD_TRACE='1'
$env:WWO_FORMAL_MAP_DATA='D:\programs\WWO\p70-data'; $env:RAYON_NUM_THREADS='8'; $env:CARGO_BUILD_JOBS='3'
while(Get-Process cargo,rustc -ErrorAction SilentlyContinue){Start-Sleep -Seconds 10}
& ./rust/strategic-host/tools/wwo-cargo.ps1 -Command test -CargoArguments @('--lib','p73_formal_90days','--','--ignored','--test-threads=1','--nocapture') *> (Join-Path $d '10a-food-gates.log')
"formal=$LASTEXITCODE" | Set-Content -LiteralPath (Join-Path $d '10a-exit.txt')