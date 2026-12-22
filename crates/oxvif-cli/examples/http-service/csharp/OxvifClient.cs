using System.Net.Http.Headers;
using System.Net.Http.Json;
using System.Runtime.CompilerServices;
using System.Text.Json;

/// <summary>A small client for `oxvif serve`. Copy it, or generate one from /openapi.json.</summary>
sealed class OxvifClient : IDisposable
{
    static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web)
    {
        PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower,
    };

    readonly HttpClient http;

    public OxvifClient(string url, string token)
    {
        http = new HttpClient { BaseAddress = new Uri(url), Timeout = TimeSpan.FromSeconds(60) };
        http.DefaultRequestHeaders.Authorization = new AuthenticationHeaderValue("Bearer", token);
    }

    public void Dispose() => http.Dispose();

    public async Task<Device[]> DevicesAsync() =>
        (await DataAsync<DeviceList>("/v1/devices")).Devices;

    public async Task<Profile[]> ProfilesAsync(string device) =>
        (await DataAsync<ProfileList>($"/v1/devices/{device}/profiles")).Profiles;

    public async Task<string> StreamUriAsync(string device, string profile) =>
        (await DataAsync<StreamUri>($"/v1/devices/{device}/stream-uri?profile={Uri.EscapeDataString(profile)}")).Uri;

    /// <summary>The bytes of an image: JPEG, PNG or BMP.</summary>
    public async Task<byte[]> SnapshotAsync(string device, string profile)
    {
        using var response = await GetAsync($"/v1/devices/{device}/snapshot?profile={Uri.EscapeDataString(profile)}");
        return await response.Content.ReadAsByteArrayAsync();
    }

    /// <summary>
    /// The events of a camera, as long as the caller reads. A lost connection is replaced
    /// and continues where it stopped; an error that needs somebody to act is thrown.
    /// </summary>
    public async IAsyncEnumerable<CameraEvent> EventsAsync(
        string device, [EnumeratorCancellation] CancellationToken stop = default)
    {
        string? lastId = null;
        while (true)
        {
            await using var events = ReadEventsAsync(device, lastId, stop).GetAsyncEnumerator(stop);
            while (true)
            {
                try
                {
                    if (!await events.MoveNextAsync())
                    {
                        break;
                    }
                }
                catch (Exception lost) when (!stop.IsCancellationRequested && lost is
                    HttpRequestException or IOException or OperationCanceledException
                    or OxvifException { Error.Retryable: true })
                {
                    break;
                }
                lastId = events.Current.Id;
                yield return events.Current;
            }
            await Task.Delay(TimeSpan.FromSeconds(1), stop);
        }
    }

    async IAsyncEnumerable<CameraEvent> ReadEventsAsync(
        string device, string? lastId, [EnumeratorCancellation] CancellationToken stop)
    {
        using var response = await GetAsync($"/v1/devices/{device}/events", lastId, stop);
        using var lines = new StreamReader(await response.Content.ReadAsStreamAsync(stop));
        // The service sends something at least every 15 seconds.
        using var silence = CancellationTokenSource.CreateLinkedTokenSource(stop);
        silence.CancelAfter(TimeSpan.FromSeconds(60));
        string id = "", name = "";
        while (await lines.ReadLineAsync(silence.Token) is { } line)
        {
            silence.CancelAfter(TimeSpan.FromSeconds(60));
            if (line.StartsWith("id: "))
            {
                id = line[4..];
            }
            else if (line.StartsWith("event: "))
            {
                name = line[7..];
            }
            else if (line.StartsWith("data: "))
            {
                yield return new(id, name, JsonSerializer.Deserialize<EventData>(line[6..], Json)!);
            }
        }
    }

    async Task<T> DataAsync<T>(string path)
    {
        using var response = await GetAsync(path);
        return (await response.Content.ReadFromJsonAsync<Answer<T>>(Json))!.Data;
    }

    async Task<HttpResponseMessage> GetAsync(
        string path, string? lastEventId = null, CancellationToken stop = default)
    {
        using var request = new HttpRequestMessage(HttpMethod.Get, path);
        if (lastEventId is not null)
        {
            request.Headers.Add("Last-Event-ID", lastEventId);
        }
        var response = await http.SendAsync(request, HttpCompletionOption.ResponseHeadersRead, stop);
        if (response.IsSuccessStatusCode)
        {
            return response;
        }
        using (response)
        {
            var answer = await response.Content.ReadFromJsonAsync<ErrorAnswer>(Json);
            throw new OxvifException((int)response.StatusCode, answer!.Error);
        }
    }

    sealed record Answer<T>(T Data);
    sealed record ErrorAnswer(ServiceError Error);
    sealed record DeviceList(Device[] Devices);
    sealed record ProfileList(Profile[] Profiles);
    sealed record StreamUri(string Uri);
}

// Fields the service may leave out are nullable.
sealed record Device(string Id, string Name, bool HasCredentials);
sealed record Profile(string Token, string Name, VideoSettings? Video);
sealed record VideoSettings(int? Width, int? Height);
sealed record EventItem(string Kind, string? Name, string? Value);

/// <summary>
/// <c>Name</c> "notification" is what the camera reported. After "event_gap", events can be
/// missing or repeated, and <c>Data.Reason</c> says why; read again what you derived from
/// earlier ones. Skip names that you do not know.
/// </summary>
sealed record CameraEvent(string Id, string Name, EventData Data);
sealed record EventData(
    string? Topic, string? UtcTime, EventItem[]? Source, EventItem[]? Data, string? Reason);

sealed record ServiceError(string Code, string Message, string? Reason, bool Retryable);

/// <summary>
/// An error answer of the service. <c>Error.Reason</c> tells who has to act, for example
/// "device_auth_rejected". It is null when the request itself was wrong. Expect values that
/// are not known yet.
/// </summary>
sealed class OxvifException(int status, ServiceError error)
    : Exception($"{status} {error.Code}: {error.Message}")
{
    public int Status { get; } = status;
    public ServiceError Error { get; } = error;
}
