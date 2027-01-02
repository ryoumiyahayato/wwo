$ErrorActionPreference='Stop'
Set-Location -LiteralPath 'D:\programs\WWO\wwo-p73-cashflow'
$d='D:\programs\WWO\p73-cashflow'
$env:TEMP=$d; $env:TMP=$d; $env:WWO_P73_SCRATCH=$d
$env:RAYON_NUM_THREADS='8'; $env:CARGO_BUILD_JOBS='3'
try {
 $deadline=(Get-Date).AddMinutes(20)
 while($true) {
   if(!(Get-Process -Id 25096 -ErrorAction SilentlyContinue) -and !(Get-Process cargo,rustc -ErrorAction SilentlyContinue)){break}
   if((Get-Date) -gt $deadline){throw 'Build queue wait timeout'}
   Start-Sleep -Seconds 15
 }
 $m=[Threading.Mutex]::new($false,'Local\WWO-Shared-Cargo-v31')
 try { if(!$m.WaitOne(0)){throw 'Shared queue busy'}; $m.ReleaseMutex() } finally { $m.Dispose() }
 & ./rust/strategic-host/tools/wwo-cargo.ps1 -Command test -CargoArguments @('--lib','--','p73b_equipment_import_quotes_one_real_lot_against_its_own_cap','p73b_machine_limit_is_one_own_cash_hold_until_actual_delivery','industrial_reinvestment_thirty_days_and_cold_replay','--test-threads=1','--nocapture') *> (Join-Path $d '09j-reservation-pair.log')
 $a=$LASTEXITCODE; "target=$a" | Set-Content -LiteralPath (Join-Path $d '09j-exit.txt'); if($a -ne 0){exit $a}
 $env:WWO_FORMAL_MAP_DATA='D:\programs\WWO\p70-data'
 "START $(Get-Date -Format o), WWO formal-data $env:WWO_FORMAL_MAP_DATA, Rayon $env:RAYON_NUM_THREADS" | Set-Content (Join-Path $d '09j-formal.log')
 & ./rust/strategic-host/tools/wwo-cargo.ps1 -Command test -CargoArguments @('--lib','p73_formal_90days','--','--ignored','--test-threads=1','--nocapture') *>> (Join-Path $d '09j-formal.log')
 $r=$LASTEXITCODE; "formal=$r" | Set-Content (Join-Path $d '09j-formal-exit.txt'); exit $r
} catch { $_ | Out-String | Set-Content -LiteralPath (Join-Path $d '09j-exit.txt'); exit 122 }