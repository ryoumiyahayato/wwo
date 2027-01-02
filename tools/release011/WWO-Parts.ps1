#requires -Version 5.1
[CmdletBinding()]
param(
    [ValidateSet('Join', 'Verify', 'Split')]
    [string]$Mode = 'Join',
    [string]$Directory = $PSScriptRoot
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$zipName = 'WWO-0.11-Build001-Windows-x64.zip'
$limit = 1932735283L  # floor(1.8 GiB)
$buffer = [byte[]]::new(1MB)

function Assert-LocalDirectory([string]$Path) {
    if ($Path -notmatch '^[A-Za-z]:[\\/]' -or $Path.Substring(2).Contains(':')) {
        throw '请指定本机盘符开头的绝对目录。'
    }
    foreach ($segment in $Path.Substring(3) -split '[\\/]') {
        if ($segment -match '[. ]$') { throw "目录含有不安全的路径段 $segment" }
    }
    $full = [IO.Path]::GetFullPath($Path)
    $current = [IO.Path]::GetPathRoot($full)
    foreach ($name in @('') + ($full.Substring($current.Length) -split '[\\/]')) {
        $current = [IO.Path]::Combine($current, $name)
        $attributes = [IO.File]::GetAttributes($current)
        if (($attributes -band [IO.FileAttributes]::ReparsePoint) -or
            !($attributes -band [IO.FileAttributes]::Directory)) {
            throw "拒绝重解析点或无效目录 $current"
        }
    }
    return $full
}

function Get-PartPath([string]$Name) {
    # Only callers generate leaf names. Never use text from the checksum file as a path.
    return [IO.Path]::Combine($root, $Name)
}

function Open-PartInput([string]$Path) {
    $attributes = [IO.File]::GetAttributes($Path)
    if ($attributes -band ([IO.FileAttributes]::Directory -bor [IO.FileAttributes]::ReparsePoint)) {
        throw "拒绝目录或重解析点 $Path"
    }
    return [IO.File]::Open($Path, 'Open', 'Read', 'Read')
}

function Read-ChecksumLines([string]$Path) {
    $stream = Open-PartInput $Path
    try {
        if (!$stream.Length -or $stream.Length -gt 128KB) { throw "摘要文件长度无效 $Path" }
        $reader = [IO.StreamReader]::new($stream, [Text.Encoding]::ASCII, $false)
        try {
            while ($null -ne ($line = $reader.ReadLine())) { $line }
        } finally { $reader.Dispose() }
    } finally { $stream.Dispose() }
}

function Get-ExpectedDigest([string]$Line, [string]$Name) {
    $entry = [regex]::Match($Line, '^([a-fA-F0-9]{64})  ' + [regex]::Escape($Name) + '$')
    if (!$entry.Success) {
        throw "缺卷、顺序或摘要格式错误 $Name"
    }
    return $entry.Groups[1].Value.ToLowerInvariant()
}

function Get-DigestText([byte[]]$Bytes) {
    return [BitConverter]::ToString($Bytes).Replace('-', '').ToLowerInvariant()
}

function Complete-Digest([Security.Cryptography.HashAlgorithm]$Algorithm) {
    [void]$Algorithm.TransformFinalBlock([byte[]]::new(0), 0, 0)
    return Get-DigestText $Algorithm.Hash
}

function Copy-Volume([IO.Stream]$Source, [IO.Stream]$Target, [long]$Length,
                     [Security.Cryptography.HashAlgorithm]$Whole) {
    $hash = [Security.Cryptography.SHA256]::Create()
    try {
        while ($Length -gt 0) {
            $n = $Source.Read($buffer, 0, [int][Math]::Min($Length, [long]$buffer.Length))
            if (!$n) { throw '文件提前结束。' }
            [void]$hash.TransformBlock($buffer, 0, $n, $buffer, 0)
            [void]$Whole.TransformBlock($buffer, 0, $n, $buffer, 0)
            $Target.Write($buffer, 0, $n)
            $Length -= $n
        }
        return Complete-Digest $hash
    } finally { $hash.Dispose() }
}

function Confirm-WrittenDigest([IO.FileStream]$File, [string]$Expected) {
    $File.Flush($true)
    $File.Position = 0
    $hash = [Security.Cryptography.SHA256]::Create()
    try {
        if ((Get-DigestText $hash.ComputeHash($File)) -cne $Expected) {
            throw "写入后回读校验失败 $($File.Name)"
        }
    } finally { $hash.Dispose() }
}

function New-StageFile([string]$Name) {
    $path = Get-PartPath ('.wwo-' + [Guid]::NewGuid().ToString('N') + '.tmp')
    $file = [IO.File]::Open($path, 'CreateNew', 'ReadWrite', 'None')
    $staged.Add($Name, $path)
    return $file
}

function Split-Archive {
    $source = Open-PartInput $zip
    try {
        if (!$source.Length -or $source.Length -gt $limit * 999) { throw 'ZIP 长度超出分卷范围。' }
        $lines = [Collections.Generic.List[string]]::new()
        $lines.Add("$expected  $zipName")
        for ($i = 1; $source.Position -lt $source.Length; $i++) {
            $name = '{0}.part{1:D3}' -f $zipName, $i
            $length = [Math]::Min($limit, $source.Length - $source.Position)
            $file = New-StageFile $name
            try {
                $digest = Copy-Volume $source $file $length $whole
                Confirm-WrittenDigest $file $digest
            } finally { $file.Dispose() }
            $lines.Add("$digest  $name")
        }
        if ((Complete-Digest $whole) -cne $expected) { throw '源 ZIP 与发行摘要不符。' }
        $file = New-StageFile $manifestName
        try {
            $bytes = [Text.Encoding]::ASCII.GetBytes(($lines -join [Environment]::NewLine) + [Environment]::NewLine)
            $file.Write($bytes, 0, $bytes.Length)
            $file.Flush($true)
        } finally { $file.Dispose() }
    } finally { $source.Dispose() }
}

function Read-Volumes([IO.Stream]$Target) {
    $lines = @(Read-ChecksumLines (Get-PartPath $manifestName))
    if ($lines.Count -lt 2 -or $lines.Count -gt 1000 -or
        (Get-ExpectedDigest $lines[0] $zipName) -cne $expected) {
        throw '分卷清单与发行摘要不符。'
    }
    if ($volumes.Count -ne $lines.Count - 1) { throw '卷数不符，请检查下载目录。' }
    for ($i = 1; $i -lt $lines.Count; $i++) {
        $name = '{0}.part{1:D3}' -f $zipName, $i
        $digest = Get-ExpectedDigest $lines[$i] $name
        $source = Open-PartInput (Get-PartPath $name)
        try {
            if (!$source.Length -or $source.Length -gt $limit -or
                ($i -lt $lines.Count - 1 -and $source.Length -ne $limit)) {
                throw "分卷大小异常 $name"
            }
            if ((Copy-Volume $source $Target $source.Length $whole) -cne $digest) {
                throw "分卷校验失败 $name"
            }
            Write-Host "已校验 $name"
        } finally { $source.Dispose() }
    }
    if ((Complete-Digest $whole) -cne $expected) { throw '分卷合并后的 ZIP 摘要不符。' }
}

$root = Assert-LocalDirectory $Directory
$zip = Get-PartPath $zipName
$manifestName = "$zipName.parts.sha256"
$checksums = @(Read-ChecksumLines "$zip.sha256")
if ($checksums.Count -ne 1) { throw '发行摘要文件应仅含一行。' }
$expected = Get-ExpectedDigest $checksums[0] $zipName
$existing = [IO.Directory]::GetFileSystemEntries($root, "$zipName*")
$volumes = @($existing | Where-Object { [IO.Path]::GetFileName($_) -match ('^' + [regex]::Escape($zipName) + '\.part[0-9]+$') })
if ($Mode -eq 'Join' -and $existing -contains $zip) { throw "拒绝覆盖 $zip" }
if ($Mode -eq 'Split' -and ($volumes.Count -or $existing -contains (Get-PartPath $manifestName))) {
    throw '目录已有分卷或分卷清单，拒绝覆盖。'
}

$whole = [Security.Cryptography.SHA256]::Create()
$staged = [ordered]@{}
try {
    switch ($Mode) {
        'Split' { Split-Archive }
        'Verify' { Read-Volumes ([IO.Stream]::Null) }
        'Join' {
            $file = New-StageFile $zipName
            try {
                Read-Volumes $file
                Confirm-WrittenDigest $file $expected
            } finally { $file.Dispose() }
        }
    }
    # File.Move never overwrites. Publish the split manifest last.
    foreach ($name in @($staged.Keys)) {
        [void](Assert-LocalDirectory $root)
        [IO.File]::Move($staged[$name], (Get-PartPath $name))
        $staged.Remove($name)
    }
    Write-Host "完成 $Mode  $zipName  SHA-256 $expected"
} finally {
    $whole.Dispose()
    foreach ($path in $staged.Values) {
        [void](Assert-LocalDirectory $root)
        [IO.File]::Delete($path)
    }
}
