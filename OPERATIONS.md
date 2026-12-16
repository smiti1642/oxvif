# Implemented ONVIF operations

**English** | [繁體中文](OPERATIONS_zh.md)

Per-service coverage tables for [oxvif](README.md) — which ONVIF operations the
crate implements. The method signatures and usage examples live in the
[library and feature guide](LIBRARY_GUIDE.md) and on
[docs.rs](https://docs.rs/oxvif).

Every row below is implemented (`✓`). These tables are **oxvif's coverage, not
the full ONVIF surface** — an operation that does not appear here is not
implemented. For the protocol-side catalogue of every operation each service
defines, see
[`docs/reference/`](https://github.com/smiti1642/oxvif/tree/master/docs/reference)
— an absolute link because `docs/` is excluded from the published crate, so a
relative one is dead for anyone reading this from the registry tarball.

## Service index

| Service | Coverage table |
| --- | --- |
| Device | [Device Service](#device-service) |
| Device I/O | [DeviceIO Service](#deviceio-service) |
| Media1 | [Media Service](#media-service-media1) |
| Media2 | [Media2 Service](#media2-service) |
| Analytics | [Analytics Service](#analytics-service) |
| PTZ | [PTZ Service](#ptz-service) |
| Imaging | [Imaging Service](#imaging-service) |
| Events | [Events Service](#events-service) |
| Recording | [Recording Service](#recording-service) |
| Search | [Search Service](#search-service) |
| Replay | [Replay Service](#replay-service) |
| Discovery | [WS-Discovery](#ws-discovery) |

### Device Service

| Operation | Status |
|-----------|--------|
| `GetCapabilities` | ✓ |
| `GetServices` | ✓ |
| `GetServiceCapabilities` | ✓ |
| `GetDeviceInformation` | ✓ |
| `GetSystemDateAndTime` / `SetSystemDateAndTime` | ✓ |
| `GetHostname` / `SetHostname` | ✓ |
| `GetNTP` / `SetNTP` | ✓ |
| `SystemReboot` | ✓ |
| `GetScopes` / `SetScopes` | ✓ |
| `GetUsers` / `CreateUsers` / `DeleteUsers` / `SetUser` | ✓ |
| `GetNetworkInterfaces` / `SetNetworkInterfaces` | ✓ |
| `GetNetworkProtocols` / `SetNetworkProtocols` | ✓ |
| `GetDNS` / `SetDNS` | ✓ |
| `GetNetworkDefaultGateway` / `SetNetworkDefaultGateway` | ✓ |
| `GetDiscoveryMode` / `SetDiscoveryMode` | ✓ |
| `SendAuxiliaryCommand` | ✓ |
| `GetSystemLog` | ✓ |
| `GetSystemUris` | ✓ |
| `SetSystemFactoryDefault` | ✓ |
| `StartFirmwareUpgrade` | ✓ |
| `StartSystemRestore` | ✓ |
| `GetRelayOutputs` / `SetRelayOutputState` / `SetRelayOutputSettings` | ✓ |
| `GetStorageConfigurations` / `SetStorageConfiguration` | ✓ |

`GetRelayOutputs` / `SetRelayOutputState` / `SetRelayOutputSettings` are listed
here and not under DeviceIO on purpose: `deviceio.wsdl` types those three
messages with the **device service's** elements and binds them in both
portTypes, so the device endpoint is a conformant place to send them.
`GetDigitalInputs` is not like them — see below.

### DeviceIO Service

| Operation | Status |
|-----------|--------|
| `GetDigitalInputs` | ✓ |

A separate endpoint, discovered from `Capabilities.device_io` or
`OnvifService::is_device_io()`, and passed to `get_digital_inputs`. It had no
row in this file at all until 0.15.0, while the crate had implemented it since
0.9.9 — against the device service, which does not declare it.

### Media Service (Media1)

| Operation | Status |
|-----------|--------|
| `GetServiceCapabilities` | ✓ |
| `GetProfiles` / `GetProfile` | ✓ |
| `CreateProfile` / `DeleteProfile` | ✓ |
| `AddVideoEncoderConfiguration` / `RemoveVideoEncoderConfiguration` | ✓ |
| `AddVideoSourceConfiguration` / `RemoveVideoSourceConfiguration` | ✓ |
| `GetStreamUri` | ✓ |
| `GetSnapshotUri` | ✓ |
| `SetSynchronizationPoint` | ✓ |
| `GetVideoSources` | ✓ |
| `GetVideoSourceConfigurations` / `GetVideoSourceConfiguration` | ✓ |
| `SetVideoSourceConfiguration` | ✓ |
| `GetVideoSourceConfigurationOptions` | ✓ |
| `GetVideoEncoderConfigurations` / `GetVideoEncoderConfiguration` | ✓ |
| `GetCompatibleVideoEncoderConfigurations` | ✓ via `media_compatible_video_encoders` |
| `SetVideoEncoderConfiguration` | ✓ |
| `GetVideoEncoderConfigurationOptions` | ✓ |
| `GetAudioSources` | ✓ |
| `GetAudioSourceConfigurations` | ✓ |
| `GetAudioOutputConfigurations` / `GetAudioDecoderConfigurations` | ✓ via `audio_configurations` |
| `GetAudio{Source,Output,Decoder}Configuration` / `GetCompatibleAudio{Source,Output,Decoder}Configurations` / `SetAudio{Source,Output,Decoder}Configuration` / `GetAudio{Source,Output,Decoder}ConfigurationOptions` | ✓ via `audio_configurations` |
| `GetAudioEncoderConfigurations` / `GetAudioEncoderConfiguration` | ✓ |
| `SetAudioEncoderConfiguration` | ✓ |
| `GetAudioEncoderConfigurationOptions` | ✓ |
| `GetOSDs` / `GetOSD` | ✓ |
| `GetOSDOptions` | ✓ |
| `CreateOSD` / `SetOSD` / `DeleteOSD` | ✓ |

### Media2 Service

| Operation | Status |
|-----------|--------|
| `GetServiceCapabilities` | ✓ |
| `GetProfiles` | ✓ |
| `CreateProfile` / `DeleteProfile` | ✓ |
| `GetStreamUri` / `GetSnapshotUri` | ✓ |
| `SetSynchronizationPoint` | ✓ |
| `GetVideoSourceConfigurations` / `SetVideoSourceConfiguration` | ✓ |
| `GetVideoSourceConfigurationOptions` | ✓ |
| `GetVideoEncoderConfigurations` / `GetVideoEncoderConfiguration` | ✓ |
| `SetVideoEncoderConfiguration` | ✓ |
| `GetVideoEncoderConfigurationOptions` | ✓ |
| `GetVideoEncoderInstances` | ✓ |
| `AddConfiguration` / `RemoveConfiguration` | ✓ |
| `GetMetadataConfigurations` / `SetMetadataConfiguration` | ✓ |
| `GetMetadataConfigurationOptions` | ✓ |
| `GetAudioSourceConfigurations` | ✓ |
| `GetAudioEncoderConfigurations` / `SetAudioEncoderConfiguration` | ✓ |
| `GetAudioEncoderConfigurationOptions` | ✓ |
| `GetAudioOutputConfigurations` | ✓ |
| `GetAudioDecoderConfigurations` | ✓ |
| `SetAudio{Source,Output,Decoder}Configuration` / `GetAudio{Source,Output,Decoder}ConfigurationOptions` | ✓ via `audio_configurations` |
| `GetVideoSourceModes` / `SetVideoSourceMode` | ✓ |
| `GetOSDs` / `GetOSDOptions` / `DeleteOSD` | ✓ via `media2_overlays` |
| `CreateOSD` / `SetOSD` | ✓ text OSD via `media2_overlays` |
| `GetMasks` / `GetMaskOptions` / `CreateMask` / `SetMask` / `DeleteMask` | ✓ via `media2_overlays` |

### Analytics Service

| Operation | Status |
|-----------|--------|
| `GetServiceCapabilities` / `GetRules` / `GetAnalyticsModules` | ✓ via `analytics` |
| `GetSupportedRules` / `GetSupportedAnalyticsModules` | ✓ via `analytics` |

### PTZ Service

| Operation | Status |
|-----------|--------|
| `GetServiceCapabilities` | ✓ |
| `AbsoluteMove` / `RelativeMove` / `ContinuousMove` | ✓ |
| `Stop` | ✓ |
| `GetPresets` / `GotoPreset` | ✓ |
| `SetPreset` / `RemovePreset` | ✓ |
| `GetStatus` | ✓ |
| `GetConfigurations` / `GetConfiguration` | ✓ |
| `SetConfiguration` / `GetConfigurationOptions` | ✓ |
| `GetNodes` / `GetNode` | ✓ |
| `GetCompatibleConfigurations` | ✓ |
| `GetPresetTours` / `GetPresetTour` | ✓ |
| `GetPresetTourOptions` | ✓ |
| `CreatePresetTour` / `ModifyPresetTour` | ✓ |
| `OperatePresetTour` / `RemovePresetTour` | ✓ |
| `SendAuxiliaryCommand` | ✓ |
| `GotoHomePosition` / `SetHomePosition` | ✓ |

### Imaging Service

| Operation | Status |
|-----------|--------|
| `GetServiceCapabilities` | ✓ |
| `GetImagingSettings` / `SetImagingSettings` | ✓ |
| `GetOptions` | ✓ |
| `Move` / `Stop` / `GetMoveOptions` / `GetStatus` | ✓ |

### Events Service

| Operation | Status |
|-----------|--------|
| `GetServiceCapabilities` | ✓ |
| `GetEventProperties` | ✓ |
| `CreatePullPointSubscription` | ✓ |
| `PullMessages` | ✓ |
| `Renew` | ✓ |
| `Unsubscribe` | ✓ |
| `Seek` | ✓ via `seek_referenced_pull_point` |
| `event_stream` (continuous poll stream) | ✓ |
| WS-BaseNotification push (`subscribe` + `notification_listener`) | ✓ |
| `SetSynchronizationPoint` | ✓ |

### Recording Service

| Operation | Status |
|-----------|--------|
| `GetServiceCapabilities` | ✓ |
| `GetRecordings` | ✓ |
| `CreateRecording` / `DeleteRecording` | ✓ |
| `CreateTrack` / `DeleteTrack` | ✓ |
| `GetRecordingJobs` | ✓ |
| `CreateRecordingJob` / `SetRecordingJobMode` / `DeleteRecordingJob` | ✓ |
| `GetRecordingJobState` | ✓ |

### Search Service

| Operation | Status |
|-----------|--------|
| `GetServiceCapabilities` | ✓ |
| `FindRecordings` | ✓ |
| `GetRecordingSearchResults` | ✓ |
| `EndSearch` | ✓ |

`recording_search` / `search_recordings_with_report` compose these existing RPCs
into a bounded owner with explicit completion, partial results and independent
cleanup evidence. The Vec helper now fails on incomplete results. These helpers
add no protocol operations; see the [library guide](LIBRARY_GUIDE.md#search-service-methods)
for limits, cancellation and migration.

`recording_timeline` adds `GetRecordingSummary`, `GetRecordingInformation`,
`GetMediaAttributes`, `FindEvents` and `GetEventSearchResults` with owned
`EndSearch` cleanup. `recording_exports` adds `ExportRecordedData`,
`GetExportRecordedDataState` and `StopExportRecordedData`.

### Replay Service

| Operation | Status |
|-----------|--------|
| `GetServiceCapabilities` | ✓ |
| `GetReplayUri` | ✓ |

### WS-Discovery

| Operation | Status |
|-----------|--------|
| UDP multicast `Probe` | ✓ |
| Unicast `Probe` to one address (`probe_unicast`, `probe_unicast_result`) | ✓ |
| Unicast `Probe` to a caller-listed set of addresses (`probe_unicast_targets`) | ✓ |
| `Hello` / `Bye` passive listening (`listen`) | ✓ |
