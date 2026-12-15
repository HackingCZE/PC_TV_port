# Read the Windows radios from WSL. Return display names and status only.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$adapters = @(Get-NetAdapter -Physical)
$wifi = $adapters | Where-Object { $_.NdisPhysicalMedium -eq 9 -or $_.NdisPhysicalMedium -eq 1 } | Select-Object -First 1
$result = [ordered]@{
    wifi = [string]$wifi.InterfaceDescription
    associated = $wifi.Status -eq 'Up'
    ssid = ''
    bars = 0
    ethernet = [string]($adapters | Where-Object { $_.Status -eq 'Up' -and $_.PhysicalMediaType -eq '802.3' } | Select-Object -First 1 -ExpandProperty LinkSpeed)
    bluetooth = ''
    paired = @()
}
if ($result.associated) {
    try {
        $profiles = [Windows.Networking.Connectivity.NetworkInformation, Windows.Networking.Connectivity, ContentType=WindowsRuntime]::GetConnectionProfiles()
        $profile = $profiles | Where-Object IsWlanConnectionProfile | Select-Object -First 1
        $result.ssid = $profile.WlanConnectionProfileDetails.GetConnectedSsid()
        $result.bars = [int]$profile.GetSignalBars()
    } catch { } # Windows can restrict access to the SSID.
}
if ($wifiOnly) {
    $result | ConvertTo-Json -Depth 4 -Compress
    return
}
$radio = Get-PnpDevice -Class Bluetooth -PresentOnly -ErrorAction SilentlyContinue |
    Where-Object { $_.InstanceId -like 'USB*' -and $_.Status -eq 'OK' } | Select-Object -First 1
$result.bluetooth = [string]$radio.FriendlyName
try {
    Add-Type -AssemblyName System.Runtime.WindowsRuntime
    $null = [Windows.Devices.Enumeration.DeviceInformation, Windows.Devices.Enumeration, ContentType=WindowsRuntime]
    $null = [Windows.Devices.Enumeration.DeviceInformationCollection, Windows.Devices.Enumeration, ContentType=WindowsRuntime]
    $null = [Windows.Devices.Bluetooth.BluetoothDevice, Windows.Devices.Bluetooth, ContentType=WindowsRuntime]
    $null = [Windows.Devices.Bluetooth.BluetoothLEDevice, Windows.Devices.Bluetooth, ContentType=WindowsRuntime]
    $asTask = [System.WindowsRuntimeSystemExtensions].GetMethods() |
        Where-Object { $_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Length -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' } |
        Select-Object -First 1
    $selectors = @([Windows.Devices.Bluetooth.BluetoothDevice]::GetDeviceSelectorFromPairingState($true),
                   [Windows.Devices.Bluetooth.BluetoothLEDevice]::GetDeviceSelectorFromPairingState($true))
    foreach ($selector in $selectors) {
        $operation = [Windows.Devices.Enumeration.DeviceInformation]::FindAllAsync($selector, [string[]]@('System.Devices.Aep.IsConnected'), [Windows.Devices.Enumeration.DeviceInformationKind]::AssociationEndpoint)
        $task = $asTask.MakeGenericMethod([Windows.Devices.Enumeration.DeviceInformationCollection]).Invoke($null, @($operation))
        if ($task.Wait(2000)) {
            foreach ($device in $task.Result) {
                if ($device.Name) {
                    $result.paired += @{ name = $device.Name; connected = [bool]$device.Properties['System.Devices.Aep.IsConnected'] }
                }
            }
        }
    }
} catch { $result.paired = $null }
$result | ConvertTo-Json -Depth 4 -Compress
