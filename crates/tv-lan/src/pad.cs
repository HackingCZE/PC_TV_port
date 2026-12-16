// HTTP.sys owns port 80. Relay only the touchpad socket to the fixed WSL endpoint.
using System;
using System.Net;
using System.Net.WebSockets;
using System.Threading;
using System.Threading.Tasks;

public static class PadBridge {
    static readonly SemaphoreSlim slots = new SemaphoreSlim(16);

    static async Task Copy(WebSocket from, WebSocket to, int size, CancellationToken token) {
        var buffer = new ArraySegment<byte>(new byte[size]);
        while (true) {
            var frame = await from.ReceiveAsync(buffer, token);
            if (frame.MessageType != WebSocketMessageType.Binary ||
                frame.Count != size || !frame.EndOfMessage) return;
            await to.SendAsync(buffer, WebSocketMessageType.Binary, true, token);
        }
    }

    public static async Task Connect(HttpListenerContext context, string target, string origin, string cookie) {
        if (!slots.Wait(0)) { context.Response.StatusCode = 429; context.Response.Close(); return; }
        using (var upstream = new ClientWebSocket())
        using (var timeout = new CancellationTokenSource(3000)) {
            try {
                upstream.Options.Proxy = null;
                upstream.Options.SetRequestHeader("Origin", origin);
                upstream.Options.SetRequestHeader("Cookie", cookie);
                await upstream.ConnectAsync(new Uri("ws://" + target + "/pointer/stream"), timeout.Token);
                timeout.CancelAfter(Timeout.Infinite);
                var accepted = await context.AcceptWebSocketAsync(null);
                using (var phone = accepted.WebSocket) {
                    var input = Copy(phone, upstream, 5, timeout.Token);
                    var ack = Copy(upstream, phone, 1, timeout.Token);
                    await Task.WhenAny(input, ack);
                    timeout.Cancel();
                    await Task.WhenAll(input, ack);
                }
            } catch (Exception) {
                try { context.Response.StatusCode = 403; context.Response.Close(); } catch (Exception) {}
            } finally { slots.Release(); }
        }
    }
}
