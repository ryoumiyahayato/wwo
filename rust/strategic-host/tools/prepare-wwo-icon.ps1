# This helper handles only the explicitly authorized numbered-build icon input.
# It does not create releases, modify draft visibility, cache, or publish files.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Assert-WwoHistoryIconDraft($Release, [string] $ReleaseId, [string] $AssetId) {
    if ($Release.draft -isnot [bool] -or !$Release.draft -or [string]$Release.id -cne $ReleaseId) {
        throw 'The authorized icon release is not the requested unpublished draft.'
    }
    $matches = @($Release.assets | Where-Object { [string]$_.id -ceq $AssetId })
    if ($matches.Count -ne 1 -or $matches[0].state -cne 'uploaded' -or $matches[0].size -ne 73613) {
        throw 'The requested icon asset is not the expected single uploaded draft member.'
    }
}

function Assert-WwoHistoryIconPayload([string] $Path) {
    if (!(Test-Path -LiteralPath $Path -PathType Leaf) -or (Get-Item -LiteralPath $Path).Length -ne 73613) {
        throw 'The authorized historical icon is missing or has the wrong length.'
    }
    if ((Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash -ne '61025E662C22F84BB07A2AC1232621C8D69227A6D60B7ABE00CEAE8E0BE9E6BF') {
        throw 'The authorized historical icon SHA-256 does not match.'
    }
}

function Read-WwoIconDraft([string] $Endpoint) {
    # Release titles, descriptions, names, IDs and temporary URLs are never logged.
    $json = & gh api $Endpoint 2>$null
    if ($LASTEXITCODE) { throw 'Cannot read the authorized draft with this workflow credential.' }
    try { return ($json | ConvertFrom-Json -ErrorAction Stop) }
    catch { throw 'Invalid response from the authorized draft lookup.' }
}

function Save-WwoIconDraftAsset([string] $Endpoint, [string] $Destination) {
    # Use native byte streams, not PowerShell text redirection. Limit reads even
    # if the server unexpectedly returns something other than the asserted asset.
    $psi = [Diagnostics.ProcessStartInfo]::new()
    $psi.FileName = (Get-Command gh -CommandType Application | Select-Object -First 1).Source
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    foreach ($arg in @('api', '--method', 'GET', '-H', 'Accept: application/octet-stream', $Endpoint)) {
        $psi.ArgumentList.Add($arg)
    }
    $stream = [IO.File]::Open($Destination, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
    $process = $null
    try {
        $process = [Diagnostics.Process]::Start($psi)
        $stderr = $process.StandardError.ReadToEndAsync()
        $buffer = [byte[]]::new(8192)
        $length = 0
        while (($count = $process.StandardOutput.BaseStream.Read($buffer, 0, $buffer.Length)) -gt 0) {
            $length += $count
            if ($length -gt 73613) { throw 'The authorized icon response is too large.' }
            $stream.Write($buffer, 0, $count)
        }
        $process.WaitForExit()
        $null = $stderr.GetAwaiter().GetResult()
        if ($process.ExitCode -ne 0 -or $length -ne 73613) { throw 'The authorized icon download was incomplete.' }
    } finally {
        if ($null -ne $process) {
            if (!$process.HasExited) { $process.Kill(); $process.WaitForExit() }
            $process.Dispose()
        }
        $stream.Dispose()
    }
}

function Invoke-WwoOfficialIconInput {
    if ($env:GITHUB_EVENT_NAME -ne 'workflow_dispatch' -or $env:GITHUB_REF -ne 'refs/heads/main' -or
        $env:WWO_OFFICIAL_RELEASE -ne 'true' -or $env:WWO_CHECKS_PASSED -ne 'true' -or
        $env:GITHUB_REPOSITORY -notmatch '^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$' -or
        !$env:RUNNER_TEMP -or !$env:GITHUB_ENV) {
        throw 'The internal icon input may only be prepared in the authorized numbered main workflow after validation.'
    }

    $releaseId = $env:WWO_ICON_DRAFT_RELEASE_ID
    $assetId = $env:WWO_ICON_DRAFT_ASSET_ID
    # Secrets are optional only when the source checkout has an independently
    # authorized matching icon. Never substitute a different visual asset.
    if (!$releaseId -and !$assetId) {
        $source = Join-Path $env:GITHUB_WORKSPACE 'assets/icons/WWO-Sphere.ico'
        Assert-WwoHistoryIconPayload $source
        $inputPath = (Resolve-Path -LiteralPath $source).Path
    } else {
        if ($releaseId -notmatch '^[1-9][0-9]{0,18}$' -or $assetId -notmatch '^[1-9][0-9]{0,18}$') {
            throw 'Configure both numeric internal icon draft and asset identifiers as repository secrets.'
        }
        $endpoint = "repos/$($env:GITHUB_REPOSITORY)/releases/$releaseId"
        $assetEndpoint = "repos/$($env:GITHUB_REPOSITORY)/releases/assets/$assetId"
        Assert-WwoHistoryIconDraft (Read-WwoIconDraft $endpoint) $releaseId $assetId
        $inputPath = Join-Path $env:RUNNER_TEMP ('wwo-original-icon-' + [Guid]::NewGuid().ToString('N') + '.ico')
        try {
            Save-WwoIconDraftAsset $assetEndpoint $inputPath
            Assert-WwoHistoryIconPayload $inputPath
            # Recheck identity and draft visibility after download, without
            # printing metadata or copying the unencrypted icon to an artifact.
            Assert-WwoHistoryIconDraft (Read-WwoIconDraft $endpoint) $releaseId $assetId
        } catch {
            if (Test-Path -LiteralPath $inputPath -PathType Leaf) {
                Remove-Item -LiteralPath $inputPath -Force
            }
            throw
        }
    }
    "WWO_ICON_FILE=$inputPath" >> $env:GITHUB_ENV
    Write-Output 'Verified the authorized historical icon input for the numbered build (no publication).'
}

if ($MyInvocation.InvocationName -ne '.') { Invoke-WwoOfficialIconInput }
