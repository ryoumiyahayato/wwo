function Get-WwoGameVersion([string] $HostRoot) {
    # Read only the game package, never the character or simulation crate versions.
    $manifest = Join-Path $HostRoot 'Cargo.toml'
    $package = (Get-Content -LiteralPath $manifest -Raw -Encoding UTF8) -split '(?m)^\[package\]\s*$', 2
    if ($package.Count -ne 2) { throw 'Missing WWO game package.' }
    $section = ($package[1] -split '(?m)^\[', 2)[0]
    if ($section -notmatch '(?m)^version\s*=\s*"([0-9]+\.[0-9]+)\.[0-9]+"\s*$') {
        throw 'Expected a three-part WWO package version.'
    }
    $Matches[1]
}

function Set-WwoBuildContext([string] $HostRoot, [string] $Target, [switch] $Validation,
        [switch] $IsolatedLocal, [switch] $OfficialRelease) {
    $commit = & git -C $HostRoot rev-parse --verify HEAD
    if ($LASTEXITCODE) { throw 'Cannot identify the WWO build source commit.' }
    $changes = & git -C $HostRoot status --porcelain=v1 --untracked-files=normal
    if ($LASTEXITCODE) { throw 'Cannot identify modifications to the WWO build source.' }
    $dirty = if ($changes) { 'dirty' } else { 'clean' }
    $env:WWO_BUILD_SOURCE = "$commit|$dirty"
    $env:WWO_RELEASE_NUMBER = $null
    $env:WWO_BUILD_RECEIPT = $null
    $env:WWO_BUILD_ALLOCATION = 'development'
    if ($Validation -or $OfficialRelease) {
        # Only the Windows delivery build inherits these settings. Keep file!()
        # and panic locations useful without embedding the runner's local paths.
        $env:WWO_ISOLATED_LOCAL_ROOT = $null
        $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
        $rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $HOME '.rustup' }
        $root = Split-Path -Parent (Split-Path -Parent $HostRoot)
        $flags = @(
            if ($env:CARGO_ENCODED_RUSTFLAGS) { $env:CARGO_ENCODED_RUSTFLAGS }
            elseif ($env:RUSTFLAGS) { $env:RUSTFLAGS.Trim() -split '\s+' }
            "--remap-path-prefix=$root=wwo"
            "--remap-path-prefix=$Target=build"
            "--remap-path-prefix=$cargoHome=deps"
            "--remap-path-prefix=$rustupHome=toolchain"
            if ($env:RUNNER_TEMP) { "--remap-path-prefix=$env:RUNNER_TEMP=temp" }
            '-Clink-arg=/DEBUG:NONE'
        )
        $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    }
    if ($OfficialRelease) {
        if ($Validation -or $IsolatedLocal -or $dirty -ne 'clean' -or $commit -ne $env:GITHUB_SHA) {
            throw 'An official release requires the unmodified main dispatch commit.'
        }
        $env:WWO_BUILD_ALLOCATION = 'release'
        $env:WWO_RELEASE_NUMBER = & (Join-Path $HostRoot 'tools/allocate-wwo-build.ps1') -Plan
        return
    }
    if ($Validation) {
        $env:WWO_BUILD_ALLOCATION = 'validation'
        return
    }
    if (!$IsolatedLocal) { return }
    # The rustc wrapper only numbers isolated previews in their own target directory.
    $env:WWO_BUILD_ALLOCATION = 'local'
    $env:WWO_BUILD_SHELL = (Get-Process -Id $PID).Path
    $env:WWO_BUILD_ALLOCATOR = Join-Path $HostRoot 'tools/allocate-wwo-build.ps1'
    $env:WWO_BUILD_RECEIPT = Join-Path $Target ('.wwo-build-' + [Guid]::NewGuid().ToString('N'))
    $source = Join-Path $HostRoot 'tools/wwo-build-rustc.rs'
    $wrapper = Join-Path $Target 'wwo-build-rustc.exe'
    if (!(Test-Path -LiteralPath $wrapper -PathType Leaf) -or
        (Get-Item -LiteralPath $wrapper).LastWriteTimeUtc -lt (Get-Item -LiteralPath $source).LastWriteTimeUtc) {
        New-Item -ItemType Directory -Path $Target -Force | Out-Null
        & rustc --edition=2021 -C debuginfo=0 $source -o $wrapper
        if ($LASTEXITCODE) { throw 'Cannot build the WWO compiler wrapper.' }
    }
    $env:RUSTC_WORKSPACE_WRAPPER = $wrapper
}
