# Undoes setup-winusb.ps1: removes the WinUSB package from the Tartarus Pro's
# interfaces 0 and 2 (the Tartarus V2's 0, 1 and 2, the V2 Pro's 1 and 2; Windows puts its normal
# keyboard/mouse drivers back) and removes the package's certificate. Must run
# as administrator.
param([string]$LogPath = "$env:TEMP\tartarus-winusb-remove.log")
$ErrorActionPreference = 'Continue'
Start-Transcript -Path $LogPath -Force | Out-Null

# Find the installed copies (oemNN.inf) by their content: pnputil's own
# listing is translated into the Windows display language, so its labels
# can't be relied on.
$marker = 'Tartarus Pro wheel + control (WinUSB)'
$published = @(Get-ChildItem (Join-Path $env:windir 'INF') -Filter 'oem*.inf' -ErrorAction SilentlyContinue |
    Where-Object { Select-String -LiteralPath $_.FullName -SimpleMatch -Quiet $marker } |
    ForEach-Object { $_.Name })
if ($published.Count -eq 0) { Write-Host "No WinUSB driver package of open-tartarus-driver is installed." }
foreach ($oem in $published) {
    Write-Host "Removing driver package $oem..."
    pnputil /delete-driver $oem /uninstall /force
}

# Reinstall the interfaces so Windows picks their normal drivers again.
Get-PnpDevice -PresentOnly | Where-Object { $_.InstanceId -match '^USB\\VID_1532&PID_(0244&MI_0[02]|022B&MI_0[012]|02EB&MI_0[12])\\' } | ForEach-Object {
    Write-Host "Reinstalling $($_.InstanceId)..."
    pnputil /remove-device "$($_.InstanceId)"
}
pnputil /scan-devices

foreach ($store in 'Root', 'TrustedPublisher', 'My') {
    Get-ChildItem "Cert:\LocalMachine\$store" | Where-Object Subject -like 'CN=open-tartarus-driver WinUSB package*' | ForEach-Object {
        Write-Host "Removing certificate from LocalMachine\$store"
        Remove-Item $_.PSPath -DeleteKey -ErrorAction SilentlyContinue
        Remove-Item $_.PSPath -ErrorAction SilentlyContinue
    }
}
Write-Host "Done." -ForegroundColor Green
Stop-Transcript | Out-Null
exit 0
