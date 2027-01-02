param([switch] $Plan, [string] $PublishGame)

$ErrorActionPreference = 'Stop'
if (!$Plan -and !$PublishGame -and $env:WWO_BUILD_ALLOCATION -eq 'local') {
    $directory = Split-Path -Parent $env:WWO_BUILD_RECEIPT
    if (!$directory -or $directory -ne $env:CARGO_TARGET_DIR -or
        (Split-Path -Leaf $directory) -eq '.wwo-historical-population-v31-target') {
        throw 'Missing isolated Cargo directory.'
    }
    # wwo-cargo holds the WWO build mutex throughout this allocation.
    $sequence = Join-Path $directory 'wwo-local-build-number'
    $number = 1L
    if (Test-Path -LiteralPath $sequence -PathType Leaf) {
        $number = 1L + [long]([IO.File]::ReadAllText($sequence))
    }
    if ($number -lt 1) { throw 'Invalid local build number.' }
    [IO.File]::WriteAllText($sequence, "$number")
    Write-Output $number
    exit 0
}
# Only a manually authorized main release can plan or publish a game number.
if ((!$Plan -and !$PublishGame) -or ($Plan -and $PublishGame) -or
    $env:GITHUB_ACTIONS -ne 'true' -or $env:GITHUB_EVENT_NAME -ne 'workflow_dispatch' -or
    $env:GITHUB_REF -ne 'refs/heads/main' -or $env:WWO_OFFICIAL_RELEASE -ne 'true' -or
    $env:GITHUB_REPOSITORY -ne 'ryoumiyahayato/wwo') {
    throw 'Official numbers are reserved for the manual Windows release workflow on main.'
}
. (Join-Path $PSScriptRoot 'wwo-build-context.ps1')
$version = Get-WwoGameVersion (Split-Path -Parent $PSScriptRoot)
$repo = 'repos/ryoumiyahayato/wwo/git'
# A new game series starts with no ref. Never rewrite a previous sequence.
$branch = "heads/wwo-build-sequence-$version"
$ref = "refs/$branch"

function Invoke-SequenceApi([string[]] $Arguments) {
    for ($retry = 0; $retry -lt 3; $retry++) {
        $response = & gh api @Arguments 2>&1
        if (!$LASTEXITCODE) { return $response }
        $detail = $response -join [Environment]::NewLine
        if ($detail -notmatch 'timeout|timed out|unexpected EOF|connection|HTTP 50[0234]') { break }
        if ($retry -lt 2) { Start-Sleep -Milliseconds (300 * ($retry + 1)) }
    }
    throw "Could not access the shared WWO build sequence. $detail"
}

function Read-SequenceHead {
    $refs = Invoke-SequenceApi @("$repo/matching-refs/$branch")
    ($refs | ConvertFrom-Json | Where-Object { $_.ref -eq $ref }).object.sha
}

$head = Read-SequenceHead
$number = 1
if ($head) {
    $parent = $head
    $base = Invoke-SequenceApi @("$repo/commits/$parent") | ConvertFrom-Json
    $series = [regex]::Escape($version)
    if (($base.message -split "`n", 2)[0] -notmatch "^WWO $series Build ([0-9]{3,})$") {
        throw 'The WWO game series has an invalid head.'
    }
    $number = [int]$Matches[1] + 1
    if ($number -lt 2 -or $number -gt 65535) { throw 'Invalid Windows release number.' }
    $tree = $base.tree.sha
} else {
    $parent = $env:GITHUB_SHA
}
# An authorization can limit the next number, never select or override it.
$digits = '{0:D3}' -f $number
if ($env:WWO_EXPECTED_BUILD -and $env:WWO_EXPECTED_BUILD -cne $digits) {
    throw "The next WWO build is $digits, outside this authorization."
}
# A failed build or test has not consumed the proposed number.
if ($Plan) { return $number }

$game = [Diagnostics.FileVersionInfo]::GetVersionInfo((Get-Item -LiteralPath $PublishGame).FullName)
$label = "WWO 1900 — $version · Build $digits"
if ("$($game.ProductMajorPart).$($game.ProductMinorPart)" -ne $version -or
    $game.ProductPrivatePart -ne $number -or $game.ProductVersion -cne $label -or $game.FileVersion -cne $label) {
    throw 'The staged game no longer matches the next release. Do not publish this binary.'
}
if (!$head) { $tree = Invoke-SequenceApi @("$repo/commits/$parent", '--jq', '.tree.sha') }
$source = $env:GITHUB_SHA
$short = $source.Substring(0, 9)
$reservation = "$env:GITHUB_RUN_ID-$env:GITHUB_RUN_ATTEMPT"
$message = "WWO $version Build $digits`n`nSource $short ($source)`nRun $reservation"
$candidate = Invoke-SequenceApi @('--method', 'POST', "$repo/commits", '-f', "message=$message",
    '-f', "tree=$tree", '-f', "parents[]=$parent", '--jq', '.sha')
# Refuse a racing reservation. Never re-number an already linked program.
if ($head) {
    $null = & gh api --method PATCH "$repo/refs/$branch" -f "sha=$candidate" -F 'force=false'
} else {
    $null = & gh api --method POST "$repo/refs" -f "ref=$ref" -f "sha=$candidate"
}
if ($LASTEXITCODE -or (Read-SequenceHead) -ne $candidate) {
    throw 'The release number could not be confirmed on GitHub. Do not distribute the game.'
}
