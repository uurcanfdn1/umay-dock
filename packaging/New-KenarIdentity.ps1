[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$AppDirectory,
    [Parameter(Mandatory)][string]$SdkBin,
    [Parameter(Mandatory)][version]$Version,
    [Parameter(Mandatory)][string]$SignerThumbprint,
    [ValidatePattern('^Kenar\.NotificationIdentity(?:\.Test\.[a-f0-9]+)?$')]
    [string]$PackageName = 'Kenar.NotificationIdentity',
    [switch]$AllowDevelopmentCertificate
)

$ErrorActionPreference = 'Stop'
$exe = (Get-Item -LiteralPath (Join-Path $AppDirectory 'Umay-Dock.exe')).FullName
$mt = (Get-Item -LiteralPath (Join-Path $SdkBin 'mt.exe')).FullName
$makeAppx = (Get-Item -LiteralPath (Join-Path $SdkBin 'makeappx.exe')).FullName
$packagePath = Join-Path (Split-Path -Parent $exe) 'Kenar.Identity.msix'
$signer = Get-Item -LiteralPath "Cert:\CurrentUser\My\$SignerThumbprint"
if (!$signer.HasPrivateKey) { throw 'The signing certificate has no private key.' }
if ($signer.NotAfter -le (Get-Date) -or $signer.NotBefore -gt (Get-Date)) {
    throw 'The signing certificate is outside its validity period.'
}
if (!$AllowDevelopmentCertificate -and ($signer.Subject -eq $signer.Issuer -or $PackageName -ne 'Kenar.NotificationIdentity')) {
    throw 'The public package requires the release identity and a CA-issued signing certificate.'
}
$publisher = $signer.Subject

$stage = Join-Path (Split-Path -Parent $exe) ('identity-build-' + [Guid]::NewGuid().ToString('N'))
try {
    $assetDir = New-Item -ItemType Directory -Path (Join-Path $stage 'Appx\KenarIdentityAssets') -Force
    $appxDir = $assetDir.Parent.FullName
    [xml]$package = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'AppxManifest.xml') -Raw
    [xml]$fusion = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'Kenar.manifest') -Raw
    $package.Package.Identity.Publisher = $publisher
    $package.Package.Identity.Name = $PackageName
    $package.Package.Identity.Version = '{0}.{1}.{2}.{3}' -f $Version.Major, $Version.Minor, [Math]::Max(0, $Version.Build), [Math]::Max(0, $Version.Revision)
    $fusion.assembly.msix.publisher = $publisher
    $fusion.assembly.msix.packageName = $PackageName
    $package.Save((Join-Path $appxDir 'AppxManifest.xml'))
    $fusionPath = Join-Path $stage 'Kenar.manifest'
    $fusion.Save($fusionPath)

    Add-Type -AssemblyName System.Drawing
    $logo = [Drawing.Image]::FromFile((Join-Path $PSScriptRoot '..\assets\kenar-logo.png'))
    try {
        foreach ($size in 44, 50, 150) {
            $image = [Drawing.Bitmap]::new($logo, $size, $size)
            try {
                $image.Save((Join-Path $assetDir.FullName "Kenar$size.png"), [Drawing.Imaging.ImageFormat]::Png)
            } finally { $image.Dispose() }
        }
    } finally { $logo.Dispose() }

    & $makeAppx pack /o /nv /d $appxDir /p $packagePath
    if ($LASTEXITCODE -ne 0) { throw 'The identity MSIX could not be built.' }
    $signTool = (Get-Item -LiteralPath (Join-Path $SdkBin 'signtool.exe')).FullName
    $signArgs = @('sign', '/fd', 'SHA256', '/sha1', $SignerThumbprint)
    if (!$AllowDevelopmentCertificate) {
        $signArgs += @('/tr', 'http://timestamp.digicert.com', '/td', 'SHA256')
    }
    & $signTool @signArgs $packagePath
    if ($LASTEXITCODE -ne 0) { throw 'The identity MSIX could not be signed.' }
    if (!$AllowDevelopmentCertificate) {
        & $signTool verify /pa $packagePath
        if ($LASTEXITCODE -ne 0) { throw 'Windows could not verify the release MSIX signature.' }
    }

    $previous = Join-Path $stage 'Existing.manifest'
    & $mt -nologo "-inputresource:$exe;#1" "-out:$previous" *> $null
    if ($LASTEXITCODE -eq 0) {
        [xml]$existing = Get-Content -LiteralPath $previous -Raw
        $identityNode = $existing.DocumentElement.SelectSingleNode("*[local-name()='msix' and namespace-uri()='urn:schemas-microsoft-com:msix.v1']")
        $newNode = $existing.ImportNode($fusion.assembly.msix, $true)
        if ($identityNode) {
            $existing.DocumentElement.ReplaceChild($newNode, $identityNode) | Out-Null
        } else {
            $existing.DocumentElement.AppendChild($newNode) | Out-Null
        }
        $existing.Save($fusionPath)
    }
    & $mt -nologo -manifest $fusionPath "-outputresource:$exe;#1"
    if ($LASTEXITCODE -ne 0) { throw 'The executable identity could not be embedded.' }

    $externalAssets = New-Item -ItemType Directory -Path (Join-Path $AppDirectory 'KenarIdentityAssets') -Force
    foreach ($file in Get-ChildItem -LiteralPath $assetDir.FullName -File) {
        Copy-Item -LiteralPath $file.FullName -Destination $externalAssets.FullName -Force
    }
    $metadata = [ordered]@{
        name = $PackageName
        publisher = $publisher
        version = [string]$package.Package.Identity.Version
        development = $AllowDevelopmentCertificate.IsPresent
    } | ConvertTo-Json -Compress
    [IO.File]::WriteAllText((Join-Path $AppDirectory 'Kenar.Identity.json'), $metadata)
} finally {
    if (Test-Path -LiteralPath $stage) {
        $stagePath = (Resolve-Path -LiteralPath $stage).Path
        if ($stagePath.StartsWith((Split-Path -Parent $exe) + '\', [StringComparison]::OrdinalIgnoreCase)) {
            Remove-Item -LiteralPath $stagePath -Recurse -Force
        }
    }
}
