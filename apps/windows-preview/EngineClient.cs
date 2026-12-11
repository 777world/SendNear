using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json.Nodes;

namespace SendNear.Preview;

/// <summary>Native engine adapter; presentation owns no unmanaged calls.</summary>
internal sealed class EngineClient
{
    private const int ResponseCapacity = 1048576;
    private readonly string root;

    internal EngineClient(string root)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(root);
        if (!Path.IsPathFullyQualified(root)) throw new ArgumentException("App root must be absolute", nameof(root));
        this.root = root;
    }

    [DllImport("sendnear_engine.dll", EntryPoint = "sendnear_app_request", CallingConvention = CallingConvention.Cdecl)]
    private static extern int Native([In] byte[] root, nuint rootLen, [In] byte[] request, nuint requestLen, [Out] byte[] output, nuint capacity);

    [DllImport("sendnear_engine.dll", EntryPoint = "sendnear_progress", CallingConvention = CallingConvention.Cdecl)]
    private static extern int NativeProgress([Out] ulong[] values);

    [DllImport("sendnear_engine.dll", EntryPoint = "sendnear_presence_stop", CallingConvention = CallingConvention.Cdecl)]
    internal static extern int StopPresence();

    internal static int ReadProgress(ulong[] values)
    {
        ArgumentNullException.ThrowIfNull(values);
        if (values.Length != 3) throw new ArgumentException("Three progress values required", nameof(values));
        return NativeProgress(values);
    }

    internal string? ActiveTransferId()
    {
        var transfer = Request(new() { ["op"] = "transfer_active" })["transfer"] as JsonObject;
        return transfer?["can_cancel"]?.GetValue<bool>() == true
            ? transfer["id"]?.GetValue<string>() : null;
    }

    internal bool Cancel(string id) =>
        Request(new() { ["op"] = "transfer_cancel", ["id"] = id })["cancel_requested"]?.GetValue<bool>() == true;

    internal JsonObject Request(JsonObject request)
    {
        ArgumentNullException.ThrowIfNull(request);
        byte[] a = Encoding.UTF8.GetBytes(root);
        byte[] b = Encoding.UTF8.GetBytes(request.ToJsonString());
        byte[] output = new byte[ResponseCapacity];
        int n = Native(a, (nuint)a.Length, b, (nuint)b.Length, output, (nuint)output.Length);
        if (n <= 0 || n > output.Length) throw new IOException("Native engine failed");
        return Decode(Encoding.UTF8.GetString(output, 0, n));
    }

    internal static JsonObject Decode(string response)
    {
        JsonObject envelope = JsonNode.Parse(response) as JsonObject ?? throw new IOException("Invalid engine response");
        string? warning = envelope["warning"]?.GetValue<string>();
        if (envelope["ok"]?.GetValue<bool>() != true)
            throw new IOException((envelope["error"]?.GetValue<string>() ?? "Operation failed") +
                (string.IsNullOrEmpty(warning) ? "" : " · " + warning));
        JsonObject data = envelope["data"] as JsonObject ?? throw new IOException("Missing engine response data");
        if (!string.IsNullOrEmpty(warning))
            data["message"] = (data["message"]?.GetValue<string>() ?? "Transfer completed") + " · " + warning;
        return data;
    }
}
