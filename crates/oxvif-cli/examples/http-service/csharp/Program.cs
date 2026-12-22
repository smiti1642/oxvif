// Print the stream address of every profile of every camera, or with a third argument the
// events of that camera until Ctrl+C.
//
//     dotnet run -- URL TOKEN_FILE [DEVICE]

using var client = new OxvifClient(args[0], File.ReadAllText(args[1]).Trim());
if (args.Length > 2)
{
    await foreach (var (_, name, data) in client.EventsAsync(args[2]))
    {
        if (name == "notification")
        {
            var values = data.Data!.Select(item => $"{item.Name}={item.Value}");
            Console.WriteLine($"{data.UtcTime} {data.Topic} {string.Join(' ', values)}");
        }
        else if (name == "event_gap")
        {
            Console.WriteLine($"Events may be missing or repeated: {data.Reason}");
        }
    }
}
foreach (var device in await client.DevicesAsync())
{
    Console.WriteLine($"{device.Id} ({device.Name})");
    try
    {
        foreach (var profile in await client.ProfilesAsync(device.Id))
        {
            var uri = await client.StreamUriAsync(device.Id, profile.Token);
            var size = $"{profile.Video?.Width?.ToString() ?? "?"}x{profile.Video?.Height?.ToString() ?? "?"}";
            Console.WriteLine($"  {profile.Token}: {size} {uri}");
        }
    }
    catch (OxvifException failure)
    {
        // One camera that fails does not end the list.
        Console.WriteLine(failure.Error switch
        {
            { Reason: "device_auth_rejected" } => "  The camera refuses its stored login.",
            { Retryable: true } => $"  Not available now: {failure.Message}",
            _ => $"  {failure.Message}",
        });
    }
}
