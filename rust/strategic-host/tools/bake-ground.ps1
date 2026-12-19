# Standalone standard-library tool. Reuse the HUD encoder without building the game.
$ErrorActionPreference = 'Stop'
$dir = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid().ToString('N')))
$exe = Join-Path $dir.FullName 'bake-ground.exe'
try {
    & rustc --edition=2021 -O -C link-arg=/DEBUG:NONE (Join-Path $PSScriptRoot 'bake-ground.rs') -o $exe
    if ($LASTEXITCODE) { throw "rustc failed ($LASTEXITCODE)" }
    & $exe (Join-Path $PSScriptRoot '../src/terrain/ground.bc7')
    if ($LASTEXITCODE) { throw "Ground bake failed ($LASTEXITCODE)" }
} finally {
    if (Test-Path -LiteralPath $exe) { Remove-Item -LiteralPath $exe }
    [IO.Directory]::Delete($dir.FullName)
}
