[CmdletBinding()]
param(
    [string] $Compiler,
    [string] $Tag,
    [switch] $PortableOnly
)

$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
Push-Location -LiteralPath $root
try {
    $application = (cargo metadata --no-deps --locked --format-version 1 | ConvertFrom-Json).packages |
        Where-Object name -eq 'tntmesh-app'
    if ($LASTEXITCODE -ne 0 -or !$application) { throw 'Cargo metadata is unavailable' }
    $version = $application.version
    if ($version -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$') { throw 'Unexpected application version' }
    if ($Tag -and $Tag -ne "v$version") { throw "Tag $Tag must match application version v$version" }
    $windowsVersion = ($version -split '-', 2)[0] + '.0'
    $revision = (git rev-parse HEAD)
    if ($LASTEXITCODE -ne 0 -or $revision -notmatch '^[0-9a-f]{40}$') { throw 'Unable to identify source revision' }
    if ($Tag) {
        $tagCommit = git rev-list -n 1 $Tag
        if ($LASTEXITCODE -ne 0 -or $tagCommit -ne $revision -or (git status --porcelain)) {
            throw 'Package the tagged revision from a clean worktree'
        }
    }

    $target = Join-Path $root 'target/release'
    $app = Join-Path $target 'TNTMesh.exe'
    if (!(Test-Path -LiteralPath $app -PathType Leaf)) { throw 'Build TNTMesh with cargo build --locked --release first' }

    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
    $vsInstall = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    $redistributable = Get-ChildItem -LiteralPath (Join-Path $vsInstall 'VC/Redist/MSVC') -Directory |
        Where-Object Name -Match '^\d+\.\d+\.\d+$' |
        Sort-Object { [version]$_.Name } -Descending |
        ForEach-Object { Get-ChildItem -Path (Join-Path $_.FullName 'x64/Microsoft.VC*.CRT') -Directory } |
        Select-Object -First 1
    if (!$redistributable) { throw 'Visual C++ x64 redistributable files are missing from Visual Studio' }

    $native = Get-ChildItem -LiteralPath (Join-Path $target 'build') -Directory -Filter 'manifold-csg-sys-*' |
        ForEach-Object { Join-Path $_.FullName 'out' } |
        Where-Object {
            (Test-Path -LiteralPath (Join-Path $_ 'manifold-src/LICENSE')) -and
            (Test-Path -LiteralPath (Join-Path $_ 'build/_deps/clipper2-src/LICENSE'))
        } | Select-Object -First 1
    if (!$native) { throw 'Manifold and Clipper2 license files are missing from the native build' }

    $staging = Join-Path $root ('target/package-' + [guid]::NewGuid().ToString('N'))
    $distribution = Join-Path $root 'dist'
    New-Item -ItemType Directory -Path $staging, $distribution -Force | Out-Null
    Copy-Item -LiteralPath $app -Destination $staging
    foreach ($dll in @('msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll')) {
        Copy-Item -LiteralPath (Join-Path $redistributable.FullName $dll) -Destination $staging
    }
    Copy-Item -LiteralPath 'LICENSE' -Destination (Join-Path $staging 'LICENSE.txt')
    Copy-Item -LiteralPath (Join-Path $native 'manifold-src/LICENSE') -Destination (Join-Path $staging 'MANIFOLD-LICENSE.txt')
    Copy-Item -LiteralPath (Join-Path $native 'build/_deps/clipper2-src/LICENSE') -Destination (Join-Path $staging 'CLIPPER2-LICENSE.txt')
    cargo about generate --locked -o (Join-Path $staging 'THIRD-PARTY.html') 'installers/third-party.hbs'
    if ($LASTEXITCODE -ne 0) { throw 'Generating third-party notices failed' }
    @(
        "TNTMesh $version",
        "Source: https://github.com/TNTStudiosn/TNTMesh/tree/$revision",
        "Download source: https://github.com/TNTStudiosn/TNTMesh/archive/$revision.tar.gz",
        "The development guide describes the Windows build."
    ) | Set-Content -Encoding utf8 -LiteralPath (Join-Path $staging 'SOURCE.txt')

    $outputs = @()
    if (!$PortableOnly) {
        if (!$Compiler) {
            $Compiler = (Get-Command makensis.exe -ErrorAction SilentlyContinue).Source
        }
        if (!$Compiler) {
            $Compiler = Join-Path ${env:ProgramFiles(x86)} 'NSIS/makensis.exe'
        }
        if (!(Test-Path -LiteralPath $Compiler -PathType Leaf)) { throw 'Install NSIS 3 or specify -Compiler' }
        $installer = Join-Path $distribution 'TNTMesh-Setup-x64.exe'
        & $Compiler /V2 /WX "/DVersion=$version" "/DWindowsVersion=$windowsVersion" "/DOutputExe=$installer" "/DPayload=$staging" (Join-Path $root 'installers/TNTMesh.nsi')
        if ($LASTEXITCODE -ne 0) { throw 'NSIS did not produce the installer' }
        $outputs += $installer
    }

    'Store TNTMesh preferences beside this executable.' |
        Set-Content -Encoding utf8 -LiteralPath (Join-Path $staging 'portable.flag')
    $zip = Join-Path $distribution 'TNTMesh-Portable-x64.zip'
    $files = Get-ChildItem -LiteralPath $staging -File | Select-Object -ExpandProperty FullName
    Compress-Archive -LiteralPath $files -DestinationPath $zip -CompressionLevel Optimal -Force
    $outputs += $zip
    $outputs | ForEach-Object {
        $entry = Get-FileHash -LiteralPath $_ -Algorithm SHA256
        '{0}  {1}' -f $entry.Hash.ToLowerInvariant(), (Split-Path -Leaf $_)
    } | Set-Content -Encoding ascii -LiteralPath (Join-Path $distribution 'SHA256SUMS.txt')
    Get-Item -LiteralPath $outputs
} finally {
    Pop-Location
}
