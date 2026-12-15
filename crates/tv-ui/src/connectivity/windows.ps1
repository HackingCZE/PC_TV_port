# Windows owns the physical adapters in WSL. Only JSON data comes from stdin.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
[Console]::InputEncoding = [Text.UTF8Encoding]::new($false)
$request = [Console]::In.ReadToEnd() | ConvertFrom-Json
$result = [ordered]@{ adapter = ''; detail = ''; status = ''; items = @() }
function Finish {
    if ($request.join) { exit 1 }
    $result | ConvertTo-Json -Depth 4 -Compress
    exit 0
}

if ($request.tab -eq 2) {
    $ports = @(Get-NetAdapter -Physical | Where-Object { $_.NdisPhysicalMedium -eq 14 -or $_.PhysicalMediaType -eq '802.3' })
    foreach ($port in $ports) {
        $up = $port.Status -eq 'Up'
        $ip = Get-NetIPAddress -InterfaceIndex $port.ifIndex -AddressFamily IPv4 -ErrorAction SilentlyContinue | Select-Object -First 1
        $result.items += @{ name=$port.Name; id=[string]$port.InterfaceGuid; connected=$up
            detail=if ($up) { "$($port.LinkSpeed)  $($ip.IPAddress)" } else { '' } }
        if (!$result.adapter -or $up) {
            $result.adapter = $port.InterfaceDescription
            $result.status = if ($up) { 'connected' } else { 'cable' }
        }
    }
    Finish
}

Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Devices.Enumeration.DeviceInformation, Windows.Devices.Enumeration, ContentType=WindowsRuntime]
$null = [Windows.Devices.Enumeration.DeviceInformationCollection, Windows.Devices.Enumeration, ContentType=WindowsRuntime]
$asTask = [System.WindowsRuntimeSystemExtensions].GetMethods() |
    Where-Object { $_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Length -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' } |
    Select-Object -First 1
function Wait-Operation($operation, $type, $timeout = 6000) {
    $task = $asTask.MakeGenericMethod($type).Invoke($null, @($operation))
    if (!$task.Wait($timeout)) { throw 'Operation timed out' }
    return $task.Result
}

if ($request.tab -eq 0) {
    $wifi = Get-NetAdapter -Physical | Where-Object { $_.NdisPhysicalMedium -in 1,9 -or $_.PhysicalMediaType -match '802\.11' } | Select-Object -First 1
    if (!$wifi) { Finish }
    $result.adapter = $wifi.InterfaceDescription
    if ($wifi.Status -eq 'Disabled') { $result.status = 'off'; Finish }
    $result.status = if ($wifi.Status -eq 'Up') { 'connected' } else { 'disconnected' }
    try {
        $null = [Windows.Devices.WiFi.WiFiAdapter, Windows.Devices.WiFi, ContentType=WindowsRuntime]
        $null = [Windows.Devices.WiFi.WiFiConnectionResult, Windows.Devices.WiFi, ContentType=WindowsRuntime]
        $selector = [Windows.Devices.WiFi.WiFiAdapter]::GetDeviceSelector()
        $interfaces = Wait-Operation ([Windows.Devices.Enumeration.DeviceInformation]::FindAllAsync($selector)) ([Windows.Devices.Enumeration.DeviceInformationCollection])
        if (!$interfaces) { throw 'No Wi-Fi access' }
        foreach ($interface in $interfaces) {
            $adapter = Wait-Operation ([Windows.Devices.WiFi.WiFiAdapter]::FromIdAsync($interface.Id)) ([Windows.Devices.WiFi.WiFiAdapter])
            if ($request.scan -or !$adapter.NetworkReport.AvailableNetworks.Count) {
                $scan = [System.WindowsRuntimeSystemExtensions]::AsTask($adapter.ScanAsync())
                if (!$scan.Wait(8000)) { throw 'Scan timeout' }
            }
            $current = $adapter.NetworkAdapter.NetworkAdapterId
            $profiles = [Windows.Networking.Connectivity.NetworkInformation, Windows.Networking.Connectivity, ContentType=WindowsRuntime]::GetConnectionProfiles()
            $ssid = ''
            foreach ($profile in $profiles) {
                if ($profile.IsWlanConnectionProfile -and $profile.NetworkAdapter.NetworkAdapterId -eq $current) {
                    $ssid = $profile.WlanConnectionProfileDetails.GetConnectedSsid()
                    $result.detail = $ssid
                }
            }
            foreach ($network in $adapter.NetworkReport.AvailableNetworks) {
                if (!$network.Ssid) { continue }
                $id = "$current/$($network.Bssid)"
                if ($request.join -and $request.id -eq $id -and $request.name -ceq $network.Ssid) {
                    $kind = [Windows.Devices.WiFi.WiFiReconnectionKind]::Automatic
                    if ($request.password) {
                        $credential = [Windows.Security.Credentials.PasswordCredential, Windows.Security.Credentials, ContentType=WindowsRuntime]::new()
                        $credential.Password = $request.password
                        $op = $adapter.ConnectAsync($network, $kind, $credential)
                    } else { $op = $adapter.ConnectAsync($network, $kind) }
                    $response = Wait-Operation $op ([Windows.Devices.WiFi.WiFiConnectionResult]) 30000
                    if ($response.ConnectionStatus -eq 'Success') { exit 0 }
                    exit 1
                }
                $auth = [string]$network.SecuritySettings.NetworkAuthenticationType
                $result.items += @{ name=$network.Ssid; id=$id; connected=$network.Ssid -ceq $ssid
                    detail="$($network.SignalBars)/5"; security=$auth }
            }
        }
    } catch { $result.status='access' }
    if ($request.join) { exit 1 }
    Finish
}

$null = [Windows.Devices.Bluetooth.BluetoothAdapter, Windows.Devices.Bluetooth, ContentType=WindowsRuntime]
$null = [Windows.Devices.Bluetooth.BluetoothDevice, Windows.Devices.Bluetooth, ContentType=WindowsRuntime]
$null = [Windows.Devices.Bluetooth.BluetoothLEDevice, Windows.Devices.Bluetooth, ContentType=WindowsRuntime]
$null = [Windows.Devices.Radios.Radio, Windows.Devices.Radios, ContentType=WindowsRuntime]
try {
    $adapter = Wait-Operation ([Windows.Devices.Bluetooth.BluetoothAdapter]::GetDefaultAsync()) ([Windows.Devices.Bluetooth.BluetoothAdapter])
    if (!$adapter) {
        $pnp = Get-PnpDevice -Class Bluetooth -PresentOnly -ErrorAction SilentlyContinue |
            Where-Object { $_.InstanceId -notmatch '^(BTH|SWD|ROOT)' } | Select-Object -First 1
        if ($pnp) {
            $result.adapter = [string]$pnp.FriendlyName
            $result.status = if ($pnp.Status -eq 'OK') { 'bt_access' } else { 'off' }
        }
        Finish
    }
    $result.adapter = 'Bluetooth'
    $radio = Wait-Operation ($adapter.GetRadioAsync()) ([Windows.Devices.Radios.Radio])
    if ($radio.Name) { $result.adapter = $radio.Name }
    if ($radio.State -eq 'Off') { $result.status='off'; Finish }
    $result.status = 'on'
    foreach ($paired in @($true,$false)) {
        $selectors = @([Windows.Devices.Bluetooth.BluetoothDevice]::GetDeviceSelectorFromPairingState($paired),
                       [Windows.Devices.Bluetooth.BluetoothLEDevice]::GetDeviceSelectorFromPairingState($paired))
        foreach ($selector in $selectors) {
            $operation = [Windows.Devices.Enumeration.DeviceInformation]::FindAllAsync($selector, [string[]]@('System.Devices.Aep.IsConnected'), [Windows.Devices.Enumeration.DeviceInformationKind]::AssociationEndpoint)
            $items = Wait-Operation $operation ([Windows.Devices.Enumeration.DeviceInformationCollection]) 10000
            foreach ($device in $items) {
                if (!$device.Name) { continue }
                if ($request.join -and $request.id -eq $device.Id) {
                    if ($device.Pairing.IsPaired) { exit 1 }
                    $null = [Windows.Devices.Enumeration.DevicePairingResult, Windows.Devices.Enumeration, ContentType=WindowsRuntime]
                    $pair = Wait-Operation ($device.Pairing.PairAsync()) ([Windows.Devices.Enumeration.DevicePairingResult]) 60000
                    if ($pair.Status -in 'Paired','AlreadyPaired') { exit 0 }
                    exit 1
                }
                $result.items += @{ name=$device.Name; id=$device.Id; paired=$device.Pairing.IsPaired
                    connected=[bool]$device.Properties['System.Devices.Aep.IsConnected'] }
            }
        }
    }
} catch { $result.status='bt_access' }
if ($request.join) { exit 1 }
Finish
