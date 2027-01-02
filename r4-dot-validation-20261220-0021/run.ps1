$ErrorActionPreference='Stop'
$w='D:\programs\WWO\r4-dot-local'
$p='D:\programs\WWO\r4-dot-validation-20261220-0021'
$sha='e7f677899cdf73e1c7b2f2ca4d7364e43040ab9c'
$wrapper=Join-Path $w 'rust\strategic-host\tools\wwo-cargo.ps1'
$env:WWO_DATA_DIR=Join-Path $w 'data'
$env:CARGO_BUILD_JOBS='4'
$env:RAYON_NUM_THREADS='4'
function SetPhase([string]$phase) { Set-Content -LiteralPath "$p\phase.txt" -Value $phase -Encoding ascii }
function WaitIdle {
    $streak=0
    $until=[datetime]::UtcNow.AddMinutes(75)
    do {
        if ([datetime]::UtcNow -ge $until) { throw 'Other Cargo work did not become idle before timeout' }
        if (@(Get-Process cargo,rustc -ErrorAction SilentlyContinue).Count -eq 0) { $streak++ } else { $streak=0 }
        if ($streak -lt 3) { Start-Sleep -Seconds 5 }
    } until ($streak -ge 3)
}
function VerifyTree {
    if ((git -C $w rev-parse HEAD) -ne $sha -or (git -C $w branch --show-current) -ne 'parts/v2-systems-bundle-r4' -or @(git -C $w status --porcelain).Count) { throw 'R4 HEAD or worktree changed' }
}
try {
    VerifyTree
    SetPhase 'waiting:check:external-cargo'
    WaitIdle
    VerifyTree
    SetPhase 'check:running'
    & $wrapper -Command check -CargoArguments @('--offline','--lib') *> "$p\check.log"
    $rc=$LASTEXITCODE
    Set-Content -LiteralPath "$p\check.exit" -Value $rc -Encoding ascii
    if ($rc -ne 0) { SetPhase "check:exit:$rc"; exit $rc }
    $baseline='D:\programs\WWO\r3-dot-validation-20261220-0007\check.log'
    $before=@(Select-String -Path $baseline -Pattern '^warning: (?!.*generated \d+ warnings)' | ForEach-Object { $_.Line } | Sort-Object)
    $after=@(Select-String -Path "$p\check.log" -Pattern '^warning: (?!.*generated \d+ warnings)' | ForEach-Object { $_.Line } | Sort-Object)
    "baseline=$($before.Count); candidate=$($after.Count)" | Set-Content -LiteralPath "$p\warnings.txt" -Encoding ascii
    if ($before.Count -ne 21 -or $after.Count -ne 21 -or (Compare-Object $before $after)) { throw 'Official host warning set differs from baseline' }
    SetPhase 'waiting:test:external-cargo'
    WaitIdle
    VerifyTree
    SetPhase 'test:running'
    $filters=@('--offline','--lib','--','--test-threads=1','tech_v2::','gov_amendments::','character_v2::','events_v2::','transport_v2::','intel_v2::','media_v2::','org_v2::','diplomacy_v2::','culture_v2::','v2_bundle::','r4_market_acceptance::')
    & $wrapper -Command test -CargoArguments $filters *> "$p\test.log"
    $rc=$LASTEXITCODE
    Set-Content -LiteralPath "$p\test.exit" -Value $rc -Encoding ascii
    SetPhase "test:exit:$rc"
    exit $rc
} catch {
    $_ | Out-String | Set-Content -LiteralPath "$p\controller-error.txt" -Encoding utf8
    SetPhase 'controller:error'
    exit 1
}