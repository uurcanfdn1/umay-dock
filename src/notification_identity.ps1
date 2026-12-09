$ErrorActionPreference = 'Stop'
$dir = $env:UMAY_IDENTITY_DIRECTORY
$identity = $env:UMAY_IDENTITY_METADATA | ConvertFrom-Json
if ($identity.name -notmatch '^Umay\.NotificationIdentity(?:\.Test\.[a-f0-9]+)?$' -or
    !$identity.publisher) {
    throw 'Invalid Umay Dock package identity.'
}
$version = [version]$identity.version
$registered = Get-AppxPackage -Name $identity.name | Where-Object {
    $_.Publisher -eq $identity.publisher
}
$manager = [Windows.Management.Deployment.PackageManager,Windows.Management.Deployment,ContentType=WindowsRuntime]::new()
$here = foreach ($entry in $registered) {
    $package = $manager.FindPackageForUser('', $entry.PackageFullName)
    $external = $package.EffectiveExternalPath
    if (!$external -and $package.EffectiveExternalLocation) {
        $external = $package.EffectiveExternalLocation.Path
    }
    if ($external -and $external.TrimEnd('\') -eq $dir.TrimEnd('\')) {
        $entry
    }
}
$remove = $env:UMAY_IDENTITY_REMOVE -eq '1'
if ((!$remove -and ($here | Where-Object { $_.Version -ge $version })) -or ($remove -and !$here)) {
    exit
}
$parentId = [int]$env:UMAY_IDENTITY_WAIT_PID
if ($parentId) {
    $parent = Get-Process -Id $parentId -ErrorAction SilentlyContinue
    if ($parent -and !$parent.WaitForExit(15000)) { throw 'Umay Dock is still using its package identity.' }
}
if ($remove) {
    foreach ($entry in $here) {
        Remove-AppxPackage -Package $entry.PackageFullName
    }
} else {
    Add-AppxPackage -Path (Join-Path $dir 'Umay.Identity.msix') -ExternalLocation $dir -DeferRegistrationWhenPackagesAreInUse
}
