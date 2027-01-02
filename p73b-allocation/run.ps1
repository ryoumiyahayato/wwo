$ErrorActionPreference='Stop'; $d='D:\programs\WWO\p73b-allocation';Set-Location -LiteralPath 'D:\programs\WWO\wwo-p73-b-allocation'
$env:RAYON_NUM_THREADS='8';$env:CARGO_BUILD_JOBS='3';$env:TEMP=$d;$env:TMP=$d;$env:WWO_P73_SCRATCH=$d;$env:WWO_FORMAL_MAP_DATA='D:\programs\WWO\p70-data'
function Invoke-One($name,$verb,$cargoargs){
 "QUEUED $(get-date -format o)"|set-content "$d\$name.log";while(Get-Process cargo,rustc -ErrorAction SilentlyContinue){Start-Sleep 5}
 "START $(get-date -format o)"|add-content "$d\$name.log";
 try { & ./rust/strategic-host/tools/wwo-cargo.ps1 -Command $verb -CargoArguments $cargoargs *>> "$d\$name.log"; $val=$LASTEXITCODE }
 catch { $_ |Out-String|add-content "$d\$name.log"; $val=122 }
 "$val $(get-date -format o)"|set-content "$d\$name.exit";if($val -ne 0){exit $val}
}
Invoke-One '01-tests' 'test' @('--lib','--','p73b_shift_funding_is_order_independent_and_buys_real_batches','p73b_staple_budget_protects_both_sources_and_keeps_seller_cash_separate','p73b_backing_is_one_stock_not_recharged_by_turnover','p73b_reorder_is_local_spend_once_and_atomic','paid_cloth_restock_reaches_the_correct_local_warehouse','--test-threads=1','--nocapture')
Invoke-One '02-formal' 'test' @('--lib','p73_formal_90days','--','--ignored','--test-threads=1','--nocapture')
Invoke-One '03-check' 'check' @('--bin','wwo-map-lab')

