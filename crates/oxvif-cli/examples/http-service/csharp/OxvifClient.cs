using System.Net.Http.Headers;
using System.Net.Http.Json;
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

    async Task<T> DataAsync<T>(string path)
    {
        using var response = await GetAsync(path);
        return (await response.Content.ReadFromJsonAsync<Answer<T>>(Json))!.Data;
    }

    async Task<HttpResponseMessage> GetAsync(string path)
    {
        var response = await http.GetAsync(path);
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
