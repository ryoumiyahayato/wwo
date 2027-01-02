param([string[]]$tags=@('a','j'))
$ErrorActionPreference='Stop';$env:RAYON_NUM_THREADS='8';$env:CARGO_BUILD_JOBS='3'
$d='D:\programs\WWO\p73-pair-2250';$env:TEMP=$d;$env:TMP=$d;$env:WWO_P73_SCRATCH=$d;$env:WWO_FORMAL_MAP_DATA='D:\programs\WWO\p70-data'
try{
foreach($tag in $tags){
 if($tag -notin 'a','j'){throw 'bad tag'}
 Set-Location -LiteralPath "D:\programs\WWO\wwo-p73-pair2250-$tag"
 "QUEUE $(Get-Date -Format o) WWO formal-data $env:WWO_FORMAL_MAP_DATA, Rayon $env:RAYON_NUM_THREADS" | Set-Content "$d\$tag.log"
 $deadline=(Get-Date).AddMinutes(30)
 while(Get-Process cargo,rustc -ErrorAction SilentlyContinue){ if((Get-date) -gt $deadline){throw 'cargo wait timeout'};Start-Sleep -Seconds 5 }
 "START $(Get-Date -Format o)" | Add-Content "$d\$tag.log"
 & ./rust/strategic-host/tools/wwo-cargo.ps1 -Command test -CargoArguments @('--lib','p73_pair_only_20days','--','--ignored','--test-threads=1','--nocapture') *>> "$d\$tag.log"
 $result=$LASTEXITCODE;"$result at $(Get-Date -Format o)"|set-content "$d\$tag.exit"; if($result -ne 0){exit $result}
}
} catch {$_ |Out-String|Set-Content "$d\runner.err"; exit 100}

