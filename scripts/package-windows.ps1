param(
    [Parameter(Mandatory)] [string] $Version,
    [Parameter(Mandatory)] [string] $BinaryDir,
    [Parameter(Mandatory)] [string] $DistDir
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$files = @(
    (Join-Path $BinaryDir 'pingtool.exe')
    (Join-Path $BinaryDir 'pingtool-cli.exe')
    (Join-Path $repo 'README.md')
    (Join-Path $repo 'CHANGELOG.md')
)
New-Item -ItemType Directory -Force -Path $DistDir | Out-Null
$name = "pingtool-$Version-windows-x86_64.zip"
$archive = Join-Path $DistDir $name
Compress-Archive -LiteralPath $files -DestinationPath $archive -Force
$digest = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
Set-Content -LiteralPath "$archive.sha256" -Value "$digest  $name`n" -Encoding ascii -NoNewline
