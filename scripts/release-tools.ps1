# Fetch the Windows x64 release utilities at their reviewed versions.
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$toolsPath = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../target/release-tools'))
New-Item -ItemType Directory -Path $toolsPath -Force | Out-Null

$tools = @(
    @{
        Name = 'cargo-deny'
        Version = '0.22.2'
        Sha256 = 'da696b3647f5a661d599807cadb13ed120e56fb421ee3ef113082c274194572c'
    },
    @{
        Name = 'cargo-about'
        Version = '0.9.3'
        Sha256 = '9e2942533ef1c592c4a70bdb384cae1550a3f5fc9ae40379b6662e3d2f16fe02'
    }
)

foreach ($tool in $tools) {
    $name = $tool.Name
    $version = $tool.Version
    $folder = "$name-$version-x86_64-pc-windows-msvc"
    $archive = Join-Path $toolsPath "$folder.tar.gz"
    $url = "https://github.com/EmbarkStudios/$name/releases/download/$version/$folder.tar.gz"
    if (!(Test-Path -LiteralPath $archive -PathType Leaf)) {
        Invoke-WebRequest -Uri $url -OutFile $archive
    }
    if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $tool.Sha256) {
        throw "Incorrect SHA-256 for $archive"
    }
    tar -xf $archive -C $toolsPath
    if ($LASTEXITCODE -ne 0) { throw "Extracting $folder failed" }
    $binaryPath = Join-Path $toolsPath $folder
    if (!(Test-Path -LiteralPath (Join-Path $binaryPath "$name.exe") -PathType Leaf)) {
        throw "Missing $name executable after extraction"
    }
    if ($env:GITHUB_PATH) {
        Add-Content -LiteralPath $env:GITHUB_PATH -Value $binaryPath -Encoding utf8
    }
    Write-Output $binaryPath
}

$installerArchive = Join-Path $toolsPath 'nsis-portable.zip'
if (!(Test-Path -LiteralPath $installerArchive -PathType Leaf)) {
    curl.exe --fail --location --silent --show-error --user-agent 'Windows Package Manager Client' --output $installerArchive 'https://sourceforge.net/projects/nsis/files/NSIS%203/3.12/nsis-3.12.zip/download'
    if ($LASTEXITCODE -ne 0) { throw 'Unable to download NSIS 3.12' }
}
if ((Get-FileHash -LiteralPath $installerArchive -Algorithm SHA256).Hash -ne '56581f90db321581c5381193d796fffcf2d24b2f8fed2160a6c6a3baa67f2c4f') {
    throw 'Incorrect SHA-256 for NSIS 3.12'
}
Expand-Archive -LiteralPath $installerArchive -DestinationPath $toolsPath -Force
$nsisPath = Join-Path $toolsPath 'nsis-3.12'
if (!(Test-Path -LiteralPath (Join-Path $nsisPath 'makensis.exe') -PathType Leaf)) {
    throw 'Missing makensis after extraction'
}
if ($env:GITHUB_PATH) {
    Add-Content -LiteralPath $env:GITHUB_PATH -Value $nsisPath -Encoding utf8
}
Write-Output $nsisPath
