
$ErrorActionPreference='Stop'
Set-Location -LiteralPath 'D:\programs\WWO\wwo-p75-integrated'
$env:RAYON_NUM_THREADS='4';$env:CARGO_BUILD_JOBS='3';$env:WWO_DATA_DIR='D:\programs\WWO\p70-data'
$env:WWO_FORMAL_MAP_DATA=$env:WWO_DATA_DIR
$d='D:\programs\WWO\p75-joint-logs';$env:TEMP=$d;$env:TMP=$d
function Ready {
 if(Get-Process cargo,rustc -ErrorAction SilentlyContinue){throw 'External Cargo active'}
 $m=[Threading.Mutex]::new($false,'Local\WWO-Shared-Cargo-v31');try {if(!$m.WaitOne(0)){throw 'Queue still occupied'};$m.ReleaseMutex()}finally{$m.Dispose()}
}
try {
 $deadline=(Get-Date).AddMinutes(18)
 while($true) {
   try { Ready; break } catch { if((Get-Date) -ge $deadline){ throw }; Start-Sleep -Seconds 15 }
 }
 & ./rust/strategic-host/tools/wwo-cargo.ps1 -Command test -CargoArguments @('--lib','--','--test-threads=1','p75_','organization_finance::tests::','org_core::tests::','player_service_tests::','formal_negotiation::tests::dossier_must_be_live_owned_targeted_and_spent_only_once','military_wiring_','warlord_army_contact','tactical_2d_conserves','land_engagement_writes_global','generated_reserve_board','composition_store_cash_and_survivors') 2>&1 | Tee-Object -FilePath (Join-Path $d '19-dossier-joint.log')
 $a=$LASTEXITCODE;"target=$a"|Set-Content -LiteralPath (Join-Path $d 'dossier-integrated-exit.txt');if($a){exit $a}
 Ready
 & ./rust/strategic-host/tools/wwo-cargo.ps1 -Command test -CargoArguments @('--bin','wwo-map-lab','p75_desk_','--','--test-threads=1') 2>&1 | Tee-Object -FilePath (Join-Path $d '20-dossier-ui.log')
 $a=$LASTEXITCODE;"ui=$a"|Add-Content -LiteralPath (Join-Path $d 'dossier-integrated-exit.txt');if($a){exit $a}
 Ready
 & ./rust/strategic-host/tools/wwo-cargo.ps1 -Command test -CargoArguments @('--lib','formal_freight_90_days','--','--ignored','--test-threads=1','--nocapture') 2>&1 | Tee-Object -FilePath (Join-Path $d '21-dossier-90.log')
 $a=$LASTEXITCODE;"formal=$a"|Add-Content -LiteralPath (Join-Path $d 'dossier-integrated-exit.txt');if($a){exit $a}
 Ready
 & ./rust/strategic-host/tools/wwo-cargo.ps1 -Command check -CargoArguments @('--bin','wwo-map-lab') 2>&1 | Tee-Object -FilePath (Join-Path $d '22-dossier-check.log')
 $a=$LASTEXITCODE;"check=$a"|Add-Content -LiteralPath (Join-Path $d 'dossier-integrated-exit.txt');exit $a
} catch { $_|Out-String|Add-Content -LiteralPath (Join-Path $d 'dossier-integrated-exit.txt');exit 122 }
