# Migrating to oxvif 0.20

[English](migration.md) | [繁體中文](migration_zh.md)

This guide is for upgrading to oxvif 0.20 from any release since 0.8. It lists
every source-breaking change from 0.9.0 to 0.20 by the part of the API it
touches, not by release, and names the workarounds that oxvif now makes
unnecessary. The [changelog](../CHANGELOG.md) keeps the release-by-release
record.

Every change carries the release that made it. Coming from 0.12, skip every
change from 0.12 or earlier. oxvif 0.20 needs Rust 1.88 or newer.

| Section | Covers |
| --- | --- |
| [Changes at a glance](#changes-at-a-glance) | Every change, its release and its section |
| [Error handling](#error-handling) | Wildcard arms, new variants, fault fields |
| [Recording search](#recording-search) | Incomplete searches and partial results |
| [HTTP transport and response limits](#http-transport-and-response-limits) | Deadlines, body and XML limits |
| [Logging](#logging) | What `trace` records, and captures |
| [Media configuration](#media-configuration) | Options tokens, audio, metadata, profiles |
| [Media2 frame rates](#media2-frame-rates) | `f32` rates and the discrete list |
| [Network interface configuration](#network-interface-configuration) | The struct-shaped setter |
| [Device service](#device-service) | Digital inputs, security capabilities, discovery mode |
| [PTZ](#ptz) | Configuration writes |
| [Events and discovery](#events-and-discovery) | No break; what to adopt |
| [Optional features](#optional-features) | `health`, `metamorph`, `mock`, the CLI library |
| [You wrote X; now use Y](#you-wrote-x-now-use-y) | Workarounds oxvif now replaces |

## Changes at a glance

| Release | Change | Section |
| --- | --- | --- |
| 0.9.0 | `MediaProfile` gained `video_source_config_token` | [Media configuration](#media-configuration) |
| 0.9.8 | `set_network_interfaces` takes a `&NetworkInterfaceConfig` | [Network interface configuration](#network-interface-configuration) |
| 0.10.0 | `health::Category` gained `Coverage` and is `#[non_exhaustive]` | [Health checks](#health-checks-health) |
| 0.11.0 | `SoapError::Fault` gained `subcode` and `detail` | [Error handling](#error-handling) |
| 0.12.0 | Health report reshaped; older saved JSON does not load | [Health checks](#health-checks-health) |
| 0.13.0 | `HealthReport` gained `captured` | [Health checks](#health-checks-health) |
| 0.14.0 | `get_discovery_mode` returns `Err` instead of `Ok("")` | [Device service](#device-service) |
| 0.14.0 | `FixtureStore::lookup` takes the action first; `ParseStatus::Faulted`; `SweepReport::is_complete()` | [Metamorph](#metamorph-metamorph) |
| 0.15.0 | `OnvifClient::get_digital_inputs` takes a DeviceIO URL | [Device service](#device-service) |
| 0.15.0 | `SecurityCapabilities::username_token` removed | [Device service](#device-service) |
| 0.15.0 | Five options getters require a configuration token | [Media configuration](#media-configuration) |
| 0.15.0 | `AudioEncoderConfiguration` fields; `set_audio_encoder_configuration` body | [Media configuration](#media-configuration) |
| 0.15.0 | `MetadataConfigurationOptions::analytics_supported` removed | [Media configuration](#media-configuration) |
| 0.15.0 | `VideoEncoderOptions2::frame_rate_range` removed; `frame_rates` is `Vec<f32>` | [Media2 frame rates](#media2-frame-rates) |
| 0.15.0 | `ptz_set_configuration` sends a different body and can fail before sending | [PTZ](#ptz) |
| 0.15.0 | Mock state reshaped; the mock faults where it used to guess | [Mock](#mock-mock-and-mock-server) |
| 0.17.0 | `VideoRateControl2::frame_rate_limit` is `f32` | [Media2 frame rates](#media2-frame-rates) |
| 0.17.0 | `MetadataConfiguration` multicast is structured | [Media configuration](#media-configuration) |
| 0.17.0 | Mock fixtures, nested fault subcodes, opt-in receipts | [Mock](#mock-mock-and-mock-server) |
| 0.17.0 | `FixtureStore::lookup` returns `None` for colliding keys | [Metamorph](#metamorph-metamorph) |
| 0.17.0 | CLI discovery list: `g` becomes `gg` | [CLI library](#cli-library-oxvif-cli) |
| 0.18.0 | New error variants | [Error handling](#error-handling) |
| 0.18.0 | `search_recordings` fails unless the search completed | [Recording search](#recording-search) |
| 0.18.0 | HTTP deadline and response limits; complete XML required | [HTTP transport and response limits](#http-transport-and-response-limits) |
| 0.18.0 | `trace` logs record metadata only | [Logging](#logging) |
| 0.18.0 | `ExecutionOptions` gained three fields | [CLI library](#cli-library-oxvif-cli) |
| 0.19.0 | Five error enums are `#[non_exhaustive]` | [Error handling](#error-handling) |
| 0.19.0 | The mock device has more audio entries and an Analytics service | [Mock](#mock-mock-and-mock-server) |
| 0.20.0 | The mock gives stream addresses on its own RTSP server and serves a page | [Mock](#mock-mock-and-mock-server) |
| 0.20.0 | `CommandId` gained `Serve` | [CLI library](#cli-library-oxvif-cli) |

## Error handling

**0.19: end every `match` with a wildcard arm.** `OnvifError`, `SoapError`,
`TransportError`, `HttpTransportBuildError` and `health::ErrorClass` are
`#[non_exhaustive]`. A `match` on one of them outside oxvif must end with `_`,
or it no longer compiles. This is the last break of this kind: later minor
releases can add variants without breaking your code. `if let`, `matches!` and
constructing an error are unaffected. `stream_probe::talkback::InputError`
stays exhaustive.

**0.18: new variants.** Coming from 0.17 or earlier, these are new:

| Enum | New variants | Returned when |
| --- | --- | --- |
| `OnvifError` | `RecordingSearchIncomplete { reason }` | A recording search stops before Completed; see [Recording search](#recording-search) |
| `TransportError` | `Deadline` | The whole SOAP exchange exceeded its deadline |
| `TransportError` | `ResponseTooLarge { limit }` | A response body exceeded the transport's byte limit |
| `SoapError` | `ResourceLimit { resource, limit }` | A response exceeded an XML size, depth or element limit |
| `HttpTransportBuildError` | `InvalidTimeout`, `InvalidResponseLimit` | `HttpTransportOptions` held a zero timeout or byte limit |

The wildcard arm covers them. Name the ones your code should treat
differently. Retrying `ResponseTooLarge` does not help: the device sends the
same response again.

**0.11: `SoapError::Fault` has four fields.** `subcode` and `detail` were added
beside `code` and `reason`. A pattern that names fields needs `..`.

```rust
use oxvif::OnvifError;
use oxvif::soap::SoapError;
use oxvif::transport::TransportError;

fn worth_retrying(err: &OnvifError) -> bool {
    match err {
        OnvifError::Transport(TransportError::Deadline | TransportError::Http(_)) => true,
        // The device would send the same oversized response again.
        OnvifError::Transport(TransportError::ResponseTooLarge { .. }) => false,
        OnvifError::Transport(_) => false,
        OnvifError::Soap(_) => false,
        // Required from 0.19: a minor release may add variants.
        _ => false,
    }
}

fn fault_subcode(err: &OnvifError) -> Option<&str> {
    match err {
        // `..` covers `detail`, and any field added later.
        OnvifError::Soap(SoapError::Fault { subcode, .. }) => subcode.as_deref(),
        _ => None,
    }
}
```

## Recording search

**0.18.** `search_recordings` returns
`Err(OnvifError::RecordingSearchIncomplete { reason })` when the search stops
before the device reports Completed: a limit was reached, the search was
cancelled, or the device reported a state oxvif does not know. It used to
return the records found so far as `Ok`. A failed search call now returns its
own error.

To keep the records found before the search stopped, use
`search_recordings_with_report`:

```rust,no_run
use oxvif::{OnvifSession, RecordingSearchOptions};

async fn list_recordings(session: &OnvifSession) {
    match session
        .search_recordings_with_report(RecordingSearchOptions::default())
        .await
    {
        Ok(report) => {
            let recordings = report.into_recordings();
            println!("{} recordings", recordings.len());
        }
        Err(failure) => {
            // The Display text is safe to log; the report and cause can hold device data.
            eprintln!("{failure}");
            let (partial, _cause) = failure.into_parts();
            println!("{} recordings before the search stopped", partial.recordings().len());
        }
    }
}
```

The report also says whether ending the search on the device succeeded; see
the library guide's
[Search Service methods](../LIBRARY_GUIDE.md#search-service-methods).

## HTTP transport and response limits

**0.18.** The built-in HTTP transport waits at most ten seconds for each HTTP
request and accepts at most 4 MiB of response body. A larger body fails with
`TransportError::ResponseTooLarge`. Every SOAP response, including one from a
`Transport` you implement, must also be one complete XML document of at most
4 MiB, 64 levels and 65,536 elements, without a DTD. A response over a limit
fails with `SoapError::ResourceLimit`. These XML limits are fixed: raising the
transport's byte limit above 4 MiB does not raise them.

To change the timeout or the byte limit, build the transport yourself:

```rust,no_run
use std::sync::Arc;
use std::time::Duration;
use oxvif::OnvifSession;
use oxvif::transport::{HttpTransport, HttpTransportOptions};

async fn connect(url: &str) -> Result<OnvifSession, Box<dyn std::error::Error>> {
    let transport = HttpTransport::from_options(HttpTransportOptions {
        timeout: Duration::from_secs(30),
        ..HttpTransportOptions::default()
    })?
    // A transport you install handles HTTP Digest itself, so give it the
    // credentials as well.
    .with_credentials("admin", "password");
    let session = OnvifSession::builder(url)
        .with_credentials("admin", "password")
        .with_transport(Arc::new(transport))
        .build()
        .await?;
    Ok(session)
}
```

## Logging

**0.18.** At `trace` level oxvif records each SOAP call's operation, duration,
byte counts and error class. It no longer records the request and response. To
see what went over the wire, capture it explicitly: `CapturingTransport` with
the `mock` feature, or `HealthCheck::with_capture` with the `health` feature.
A capture holds whatever the device sent, so review it before sharing it. From
0.19 a capture also blanks the account password that `create_users` and
`set_user` send; a capture of either call made with 0.18.0 or earlier holds it.

oxvif 0.9.4 to 0.17.1 wrote every request and response at `trace` level,
including WS-Security password digests and the plaintext password of accounts
created or changed with `create_users` or `set_user`. If you enabled `trace`
for oxvif on those versions and kept the logs, see
[SECURITY.md](../SECURITY.md) and the library guide's
[Logging and privacy](../LIBRARY_GUIDE.md#logging-and-privacy).

## Media configuration

**0.15: pass a configuration token to the options getters.** The parameter
changed from `Option<&str>` to `&str` on
`get_video_encoder_configuration_options`,
`get_video_source_configuration_options`,
`get_video_encoder_configuration_options_media2`,
`get_video_source_configuration_options_media2` and
`get_audio_encoder_configuration_options_media2`, on both `OnvifClient` and
`OnvifSession`. A device asked without a token answers for its default
channel, which on a camera with several sensors is the wrong answer for every
other lens. Pass the token of the configuration you are about to change:

```rust,no_run
use oxvif::{MediaProfile, OnvifError, OnvifSession};

async fn encoder_options(session: &OnvifSession, profile: &MediaProfile) -> Result<(), OnvifError> {
    let Some(token) = profile.video_encoder_token.as_deref() else {
        return Ok(()); // this profile has no video encoder
    };
    let options = session.get_video_encoder_configuration_options(token).await?;
    println!("{options:?}");
    Ok(())
}
```

The other media changes:

- **0.9.0.** `MediaProfile` gained `video_source_config_token:
  Option<String>`. A struct literal must name it.
- **0.15.** `AudioEncoderConfiguration` gained `multicast:
  Option<MulticastConfiguration>` and `session_timeout: Option<String>`, and
  `channels` is `Option<u32>` instead of a `u32` that read as 1 whenever the
  device sent nothing. The type has no `Default`, so a struct literal must name
  both new fields. For the physical channel count, read `AudioSource::channels`.
- **0.15.** `set_audio_encoder_configuration` sends `Multicast` and
  `SessionTimeout` on Media1 and no longer sends a `Channels` value the device
  never reported. Real cameras receive the new body. Read the configuration
  first and pass `multicast` and `session_timeout` back unchanged.
- **0.15.** `MetadataConfigurationOptions::analytics_supported` is removed. It
  read an element no ONVIF schema declares, so it was always `false`. Use
  `pan_tilt_status_supported` and `zoom_status_supported`.
- **0.17.** `MetadataConfiguration` replaces `multicast_address` and
  `multicast_port` with `multicast: MulticastConfiguration` and
  `session_timeout: String`. Saved JSON in the old flat shape no longer loads.
  Media1 and Media2 audio codec names are not interchangeable. Both are covered
  with examples in [Audio and metadata migration](audio-metadata.md).

## Media2 frame rates

- **0.15.** `VideoEncoderOptions2::frame_rate_range` is removed. No Media2
  schema declares it, so it was always `None`. `frame_rates` is `Vec<f32>`, the
  discrete list of rates the device offers.
- **0.17.** `VideoRateControl2::frame_rate_limit` is `f32`, and so is the mock's
  `VideoEncoderState::frame_rate_limit`. Media2 used to read a rate such as 12.5
  as 0. Integer literals become float literals; do not cast a rate to an
  integer to make the code compile. Media1's `VideoRateControl` is unchanged.

```rust
use oxvif::VideoRateControl2;

let rate = VideoRateControl2 {
    frame_rate_limit: 12.5, // was an integer; write 25.0 for 25
    bitrate_limit: 2048,
};
assert_eq!(rate.frame_rate_limit, 12.5);
```

[Media2 frame-rate migration](media2-frame-rate.md) covers JSON, mock state
and the difference between a missing, an invalid and a zero rate.

## Network interface configuration

**0.9.8.** `set_network_interfaces` takes the interface token and a
`&NetworkInterfaceConfig`, which carries IPv4, IPv6 and the MTU. Before 0.9.8
it took IPv4 settings as separate arguments:

```rust,ignore
// Before 0.9.8
client.set_network_interfaces(&token, true, "192.0.2.10", 24, false).await?;
```

```rust,no_run
use oxvif::{IpStackConfig, ManualAddress, NetworkInterfaceConfig, OnvifError, OnvifSession};

async fn set_static_ipv4(session: &OnvifSession, token: &str) -> Result<bool, OnvifError> {
    let config = NetworkInterfaceConfig {
        enabled: true,
        mtu: None,
        ipv4: Some(IpStackConfig {
            enabled: true,
            from_dhcp: false,
            manual: vec![ManualAddress {
                address: "192.0.2.10".into(),
                prefix_length: 24,
            }],
        }),
        ipv6: None, // `None` leaves the IPv6 block out of the request
    };
    // `true` means the device must reboot to apply the change.
    session.set_network_interfaces(token, &config).await
}
```

The snippet in the 0.9.8 changelog entry does not compile: it names the
fields `v4` and `v6` and puts the token inside the struct. Use the one above.

## Device service

- **0.15.** `OnvifClient::get_digital_inputs` takes the DeviceIO service URL:
  `GetDigitalInputs` is a DeviceIO operation, and it used to go to the device
  service. The URL is the capabilities' `device_io.url`, or the `get_services`
  entry with namespace `http://www.onvif.org/ver10/deviceIO/wsdl`.
  `OnvifSession::get_digital_inputs`
  still takes no argument and returns an error when the device advertises no
  DeviceIO service.
- **0.15.** `SecurityCapabilities::username_token` is removed. The device-level
  `GetCapabilities` answer never contains it, so it was always `false`. Read the
  service-level capability instead; `None` means the device did not say:

  ```rust,no_run
  use oxvif::{OnvifError, OnvifSession};

  async fn username_token(session: &OnvifSession) -> Result<Option<bool>, OnvifError> {
      Ok(session.device_get_service_capabilities().await?.security.username_token)
  }
  ```

- **0.14.** `get_discovery_mode` returns
  `Err(SoapError::MissingField("GetDiscoveryModeResponse/DiscoveryMode"))` when
  the device omits the mode. It used to return `Ok("")`.

## PTZ

- **0.15.** `ptz_set_configuration` sends the ONVIF spelling
  `DefaultAbsolutePantTiltPositionSpace`, and sends `PanTiltLimits` and
  `ZoomLimits`, which it used to drop. Real cameras receive the new body, and
  anything that asserts on the exact request body sees three new elements.
- **0.15.** `ptz_set_configuration` returns `OnvifError::InvalidArgument`
  before sending anything when `pan_tilt_limits` is `Some` with
  `y_range: None`: the schema requires the Y range.

## Events and discovery

Neither API had a source-breaking change from 0.9.0 to 0.20. What you can now
drop is in [You wrote X; now use Y](#you-wrote-x-now-use-y): managed event
subscriptions (0.18) and probing a list of addresses (0.19). Two behaviour
notes:

- `discovery::probe` still returns an empty list on an I/O error. Since 0.16,
  `probe_result` returns the error.
- Before 0.19, `discovery::probe_unicast` reached no IPv6 address: it built an
  invalid socket address, and the probe returned an empty list.

## Optional features

### Health checks (`health`)

- **0.10.** `health::Category` gained `Coverage` and is `#[non_exhaustive]`.
- **0.12.** `ProfileAssessment::profile_s`, `profile_t` and `profile_g` are a
  `ProfileState { verdict, missing, unverified }` instead of a tuple.
  `ProfileVerdict` gained `Inconclusive`, for a profile whose required checks
  could not run. `ProfileVerdict` and the `kind` of `CheckStatus` serialize in
  lowercase, and `CheckResult::elapsed` is `Option<Duration>`. A `HealthReport` saved as JSON by 0.11 or earlier does
  not load: run the check again.
- **0.13.** `HealthReport` gained `captured: Vec<CapturedExchange>`. A struct
  literal must name it. JSON without the field still loads.
- **0.19.** `health::ErrorClass` is `#[non_exhaustive]`; see
  [Error handling](#error-handling).

### Metamorph (`metamorph`)

- **0.14.** `FixtureStore::lookup` takes the SOAP action first:
  `lookup(action, key_canon)`. A key alone cannot tell Media1 from Media2.
- **0.14.** A recorded response holding a SOAP fault is
  `ParseStatus::Faulted`, not `Failed`. `failures()` and `all_parsed()` leave
  faults out; `faulted()` lists them. Code counting `Failed` verdicts sees
  fewer.
- **0.14.** `SweepReport::is_complete()` returns `false` for an empty report.
- **0.17.** `lookup` returns `None` when several fixtures share the action and
  key. When you have the request, use `lookup_request(action, request)`. Back
  up recordings before downgrading: older readers can merge those entries.

### Mock (`mock` and `mock-server`)

Tests that run against the mock meet a stricter device with several channels.
The [mock device reference](mock-server.md) has the details.

- **0.15.** The mock is a two-sensor camera with two PTZ heads. `Profile_4` has
  no PTZ configuration, so every PTZ operation on it faults. A per-channel
  request without a token, an unknown token, and a PTZ request without a
  profile token fault instead of answering for a default channel.
  `SetVideoSourceMode` faults instead of reporting success. `DeviceState`
  changed shape: `video_encoder` is `video_encoders: Vec<VideoEncoderState>`,
  `PtzState` holds `channels` keyed by PTZ node token, and `metadata`,
  `storage` and `recording` are new. Two metadata configurations and three
  storage entries are seeded.
- **0.17.** A raw fixture must identify its operation and field and give
  complete candidates; an incomplete one faults. Selected faults carry a SOAP
  Sender or Receiver code with nested subcodes; the client's `subcode` is the
  first level. An operation whose effect the mock does not model faults with
  `mock:UnmodeledEffect` unless the test opts in with
  `with_acknowledgment_only(AckOnlyOperation::…)`. oxvif does not rewrite or
  repair mock state saved by 0.16 or earlier: review it before reusing it.
- **0.19.** The mock seeds two audio outputs (`AOC_2` added) and two audio
  decoders (`ADC_2` added), and `GetServices` lists ten services, Analytics
  included. Events `Seek` and recording exports answer only when the test
  opts in with `AckOnlyOperation::EventsSeek` or
  `AckOnlyOperation::RecordingExport`.
- **0.20.** No Rust API changed; these are answers a test may have asserted.
  `GetStreamUri` answers `rtsp://<host>:<RTSP port>/mock/stream/<ProfileToken>`
  instead of one fixed address for every token, and faults with `ter:NoProfile`
  for a profile that does not exist. A `MockServer` listens on a second TCP
  port, for RTSP, and answers `GET /` with a settings page instead of `404`.
  The `mock-server` feature also enables `serde_json`, `rtsp-types` and
  `digest_auth`. The example `mock_fleet_serve` is gone; `oxvif serve --mock`
  takes the same manifests, with lowercase device IDs.

### CLI library (`oxvif-cli`)

- **0.17.** In the interactive discovery list, jump to the first match with
  `gg` instead of `g`.
- **0.18.** `ExecutionOptions` gained `soap_auth`, `media_service` and
  `rtsp_probe`. End a struct literal with `..Default::default()`.
- **0.20.** `CommandId` gained `Serve`. A `match` that names every variant
  needs an arm for it.

## You wrote X; now use Y

### Media2 with a Media1 fallback

If you read profiles from Media2 and fell back to Media1 yourself, use
`media_catalogue(MediaSelection::Auto)` and `media_stream_uri`. Auto tries
Media2 when the device advertises it, and Media1 only when Media2 is absent or
reports the operation as unsupported; any other Media2 failure, such as an
authentication error, is returned. From 0.19, `?` converts its error into
`OnvifError`.

```rust,no_run
use oxvif::media_workflow::{MediaSelection, StreamRequest};
use oxvif::{OnvifError, OnvifSession};

async fn first_stream(session: &OnvifSession) -> Result<Option<String>, OnvifError> {
    let catalogue = session.media_catalogue(MediaSelection::Auto).await?;
    // A multi-sensor camera lists every lens's profiles.
    let Some(profile) = catalogue.profiles.first() else {
        return Ok(None);
    };
    let uri = session
        .media_stream_uri(&profile.handle(), StreamRequest::Rtsp)
        .await?;
    Ok(Some(uri.uri().to_string()))
}
```

### Your own event reconnection loop

If you re-created a pull-point subscription whenever polling failed, use
`managed_events_recovering`. It renews the subscription, moves to a
replacement pull point, and tells you where events may be missing.

```rust,no_run
use oxvif::OnvifSession;
use oxvif::events::{ManagedEvent, ManagedEventOptions};

async fn watch(session: &OnvifSession) -> Result<(), Box<dyn std::error::Error>> {
    let mut events = session
        .managed_events_recovering(ManagedEventOptions::default(), None)
        .await?;
    while let Some(item) = events.next().await {
        match item {
            Ok(ManagedEvent::Notification(event) | ManagedEvent::Recovered(event)) => {
                println!("{}", event.to_legacy().topic);
            }
            Ok(ManagedEvent::RecoveryGap { since }) => println!("events after {since} may be missing"),
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let report = events.close().await;
    println!("stopped: {:?}", report.stop);
    Ok(())
}
```

The library guide's
[Event monitoring that survives interruptions](../LIBRARY_GUIDE.md#event-monitoring-that-survives-interruptions)
explains snapshots, gaps and cleanup.

### Probing a subnet one address at a time

If you called `probe_unicast` in a loop, use `probe_unicast_targets`. It sends
at a bounded rate, stops at a total deadline, reaches IPv6 addresses, and
reports the addresses it could not send to or did not reach in time.

```rust,no_run
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;
use oxvif::discovery::{self, UnicastProbeOptions};

async fn scan() -> std::io::Result<()> {
    let targets = (1..=254).map(|host| IpAddr::V4(Ipv4Addr::new(192, 168, 1, host)));
    let options = UnicastProbeOptions::default().with_deadline(Duration::from_secs(15));
    let report = discovery::probe_unicast_targets(targets, &options).await?;
    for found in &report.devices {
        println!("{} answered from {:?}", found.device.endpoint, found.responders);
    }
    println!("{} addresses not probed before the deadline", report.not_probed.len());
    Ok(())
}
```

It probes only the addresses you list; it never derives a subnet from the
local interfaces.
