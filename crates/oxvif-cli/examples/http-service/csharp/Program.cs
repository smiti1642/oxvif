// Print the stream address of every profile of every camera.
//
//     dotnet run -- URL TOKEN_FILE

using var client = new OxvifClient(args[0], File.ReadAllText(args[1]).Trim());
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
