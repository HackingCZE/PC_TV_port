# The dynamic reservation is a weak wildcard for this path only. Check both IPs on every request.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Net.Http
$owner = Get-Process -Id $env:PCTV_OWNER
$ip = $env:PCTV_LAN
$network = $ip.Substring(0, $ip.LastIndexOf('.') + 1)
$listener = [Net.HttpListener]::new()
$prefixHost = if ($env:PCTV_DYNAMIC -eq '1') { '*' } else { $ip }
$listener.Prefixes.Add(('http://{0}:80/pc-tv/' -f $prefixHost))
$handler = [Net.Http.HttpClientHandler]::new()
$handler.AllowAutoRedirect = $false
$handler.UseCookies = $false
$handler.UseProxy = $false
$client = [Net.Http.HttpClient]::new($handler)
$client.Timeout = [TimeSpan]::FromSeconds(3)
[Net.ServicePointManager]::Expect100Continue = $false

function Send-PhoneRequest($context) {
    $request = $context.Request
    $response = $context.Response
    $response.StatusCode = 403
    $authority = $request.Headers['Host']
    $peer = $request.RemoteEndPoint.Address
    if ($request.LocalEndPoint.Address.ToString() -ne $ip -or
        $peer.AddressFamily -ne [Net.Sockets.AddressFamily]::InterNetwork -or
        !$peer.ToString().StartsWith($network) -or
        $authority -ne $ip) { return }
    # Rebuild the request against the fixed WSL endpoint. No arbitrary destinations or headers.
    $path = $request.RawUrl
    if ($path.StartsWith('/pc-tv/')) {
        $path = $path.Substring('/pc-tv'.Length)
    } else { return }
    if ($path -eq '/pointer/stream' -and $request.IsWebSocketRequest) {
        $origin = $request.Headers['Origin']
        $cookie = $request.Headers['Cookie']
        if ($origin -ne ('http://' + $authority) -or !$cookie) { return }
        $null = [PadBridge]::Connect($context, $env:PCTV_TARGET, $origin, $cookie)
        return $true
    }
    if ($path -cnotmatch '^/([a-z0-9/-]*)(\?[atxy0-9=&-]+)?$' -or
        $request.HttpMethod -notin @('GET','POST') -or
        $request.ContentLength64 -gt 512 -or $request.Headers['Transfer-Encoding']) { return }
    $url = 'http://' + $env:PCTV_TARGET + $path
    $message = [Net.Http.HttpRequestMessage]::new([Net.Http.HttpMethod]::new($request.HttpMethod), $url)
    try {
        $message.Headers.Host = $authority
        foreach ($field in 'Origin','X-PC-TV','Cookie') {
            if ($request.Headers[$field]) {
                if (!$message.Headers.TryAddWithoutValidation($field, [string]$request.Headers[$field])) { return }
            }
        }
        if ($request.ContentLength64 -gt 0) {
            $message.Content = [Net.Http.StreamContent]::new($request.InputStream)
            $message.Content.Headers.ContentLength = $request.ContentLength64
        }
        $reply = $client.SendAsync($message).GetAwaiter().GetResult()
        try {
            $response.StatusCode = [int]$reply.StatusCode
            $response.ContentType = [string]$reply.Content.Headers.ContentType
            foreach ($field in 'Set-Cookie','Cache-Control','X-Frame-Options','Content-Security-Policy','Referrer-Policy','Access-Control-Allow-Origin','X-PC-TV-Clock') {
                if ($reply.Headers.Contains($field)) {
                    foreach ($value in $reply.Headers.GetValues($field)) { $response.AppendHeader($field, $value) }
                }
            }
            $data = $reply.Content.ReadAsByteArrayAsync().GetAwaiter().GetResult()
            $response.ContentLength64 = $data.Length
            $response.OutputStream.Write($data, 0, $data.Length)
        } finally { $reply.Dispose() }
    } finally { $message.Dispose() }
}

try {
    $listener.Start()
    [Console]::WriteLine('ready')
    while (!$owner.HasExited) {
        $pending = $listener.GetContextAsync()
        while (!$pending.Wait(500)) { if ($owner.HasExited) { return } }
        $context = $pending.Result
        $streaming = $false
        try { $streaming = Send-PhoneRequest $context }
        catch {
            [Console]::Error.WriteLine('PC TV HTTP relay failed at line ' + $_.InvocationInfo.ScriptLineNumber)
            try { $context.Response.StatusCode = 502 } catch {}
        } finally { if (!$streaming) { try { $context.Response.Close() } catch {} } }
    }
} finally {
    $listener.Close()
    $client.Dispose()
}
