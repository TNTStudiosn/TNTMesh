# Run on a disposable Windows runner. A per-user install exercises shell registration.
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$dist = Join-Path $root 'dist'
$testRoot = Join-Path $root ('target/install-test-' + [guid]::NewGuid().ToString('N'))
$installed = Join-Path $testRoot 'Installed'
$portable = Join-Path $testRoot 'Portable'
New-Item -Path $installed, $portable -ItemType Directory -Force | Out-Null

$installer = Join-Path $dist 'TNTMesh-Setup-x64.exe'
$archive = Join-Path $dist 'TNTMesh-Portable-x64.zip'
$sums = Get-Content -LiteralPath (Join-Path $dist 'SHA256SUMS.txt')
foreach ($file in @($installer, $archive)) {
    $actual = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($sums -notcontains "$actual  $(Split-Path -Leaf $file)") { throw "Checksum mismatch for $file" }
}
Expand-Archive -LiteralPath $archive -DestinationPath $portable
$installedFiles = @(
    'TNTMesh.exe', 'msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll', 'LICENSE.txt',
    'THIRD-PARTY.html', 'MANIFOLD-LICENSE.txt', 'CLIPPER2-LICENSE.txt', 'SOURCE.txt'
)
foreach ($file in $installedFiles + @('portable.flag')) {
    if (!(Test-Path -LiteralPath (Join-Path $portable $file) -PathType Leaf)) { throw "Missing portable file $file" }
}
$installKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\TNTStudios.TNTMesh'
$classKey = 'HKCU:\Software\Classes\TNTStudios.TNTMesh.Project\shell\open\command'
if ((Test-Path -LiteralPath $installKey) -or (Test-Path -LiteralPath $classKey)) {
    throw 'Run the install test under an account without an existing TNTMesh installation'
}
$installProcess = Start-Process -WindowStyle Hidden -Wait -PassThru -FilePath $installer -ArgumentList "/S /D=$installed"
if ($installProcess.ExitCode -ne 0) { throw "Install failed ($($installProcess.ExitCode))" }
$uninstaller = Join-Path $installed 'Uninstall.exe'
if (!(Test-Path -LiteralPath $uninstaller -PathType Leaf)) { throw 'Installer did not create the uninstaller' }
try {
    foreach ($file in $installedFiles) {
        if (!(Test-Path -LiteralPath (Join-Path $installed $file) -PathType Leaf)) { throw "Missing installed file $file" }
        $fromInstaller = (Get-FileHash -LiteralPath (Join-Path $installed $file)).Hash
        $fromZip = (Get-FileHash -LiteralPath (Join-Path $portable $file)).Hash
        if ($fromInstaller -ne $fromZip) { throw "Different installed and portable payloads for $file" }
    }
    if (!(Test-Path -LiteralPath $installKey) -or !(Test-Path -LiteralPath $classKey)) {
        throw 'Missing installer registration'
    }
    if ((Get-Item -LiteralPath $classKey).GetValue('') -ne ('"{0}" "%1"' -f (Join-Path $installed 'TNTMesh.exe'))) {
        throw 'The project file association does not quote its paths'
    }
    if ((Get-ItemProperty -LiteralPath $installKey -Name UninstallString).UninstallString -ne ('"{0}"' -f $uninstaller)) {
        throw 'The uninstall command does not quote its path'
    }
    'Keep after uninstall' | Set-Content -LiteralPath (Join-Path $installed 'keep.tntmesh')
} finally {
    $copiedUninstaller = Join-Path $testRoot 'Uninstall.exe'
    Copy-Item -LiteralPath $uninstaller -Destination $copiedUninstaller
    $uninstallProcess = Start-Process -WindowStyle Hidden -Wait -PassThru -FilePath $copiedUninstaller -ArgumentList "/S _?=$installed"
    if ($uninstallProcess.ExitCode -ne 0) { throw "Uninstall failed ($($uninstallProcess.ExitCode))" }
}
if ((Test-Path -LiteralPath (Join-Path $installed 'TNTMesh.exe')) -or
    !(Test-Path -LiteralPath (Join-Path $installed 'keep.tntmesh')) -or
    (Test-Path -LiteralPath $installKey) -or (Test-Path -LiteralPath $classKey)) {
    throw 'Uninstall did not remove program registration and preserve the project'
}
