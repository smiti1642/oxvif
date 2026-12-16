# Mock fidelity source audit

[English](mock-fidelity-source-audit.md) | [繁體中文](mock-fidelity-source-audit_zh.md)

## Current calibration (2026-11-11)

Source baseline: `001c787`. Use this section as the current work entry; older dated statuses/counts below remain historical evidence. Historical evidence retains its recorded revision; fresh calibration checks are summarized in the follow-up backlog. Scheduling belongs to the [follow-up backlog](post-0.17-backlog.md).

| Category | Disposition and evidence |
| --- | --- |
| Confirmed | W00 reconciles 180 Mock routes with the dispatcher and 226 client Action sites with the source index; 25 of those Actions are declared Unrouted. K27 collision retention and request-aware replay were repaired in [the migration](../replay-storage.md). |
| Remaining | W02 transitive helper/field classification and migration ownership remain partial. The 162 indexed reader occurrences include tests, discovery and canonicalization; they are not 162 bugs or a backlog of identical replacements. |
| Next step / exit criteria | For the next selected service, trace all transitive readers/renderers/state effects and assign each to migration or intentional isolation. Re-run [the checker](check-mock-fidelity-inventory.ps1); preserve the direct index and attach field-specific C01–C12 evidence in the batch card. |

2026-09-11 K27 follow-up: collision retention and request-aware lookup are
implemented; see [storage migration](../replay-storage.md) and
[release evidence](../done/release-0.17-cut.md#evidence). Earlier overwrite reproductions
and containment records below are historical evidence, not the current storage
behavior. The remaining W19 work is not complete.

Initial source baseline: `892aa94`, audited 2026-09-10; the index below includes
subsequent named migrations and B16. Work: W00 and W02.
This is measured project-source indexing, not a schema catalogue.
[Execution checklist](mock-fidelity-execution-checklist.md) · [Operation ledger](mock-fidelity-operation-ledger.md)

| Section | Purpose |
| --- | --- |
| [Current calibration](#current-calibration-2026-11-11) | Delivered scope, remaining work and next step |
| [Results and boundaries](#results-and-boundaries) | What is and is not complete |
| [Action declarations](#action-declarations) | Full URI, method and route correspondence |
| [Reader call sites](#reader-call-sites) | Reproducible direct-call multiset |
| [Migration ownership](#migration-ownership) | Text/subtree/attribute/shared consumers |
| [New findings](#new-findings) | Evidence and outstanding work |
| [Reproduction and handoff](#reproduction-and-handoff) | Commands and next work |

## Results and boundaries

- The 161 literal `const ACTION` declarations in `src/client/*.rs` and
  `src/session.rs` and the 13 scoped overlay calls map to 169 Mock routes.
  `search.GetSearchState` is a Mock SOAP route exercised by raw requests in
  [the recording search tests](../../tests/mock_recording_search.rs).
- The session method is a direct request path, not merely a delegate. The old
  dispatch-test comment said it declared no Action; that statement was wrong.
- 162 direct occurrences of five reader spellings are indexed: 144 before
  top-level test modules and 18 inside those modules. The former span 49
  enclosing symbols, **not** 49 defective operations (recounted after EP2). This includes test-only
  `required_text`, canonicalization, discovery; it is not a count of legacy production bugs.
- W00 source reconciliation is complete for the current literal shapes.
  K06 synthetic alias routing is now repaired in the
  [pipeline checkpoint](mock-fidelity-pipeline-preflight.md#exact-action-routing);
  HTTP extraction, body agreement and replay remain separate work.
  W02 has a complete direct-call index for these five spellings, but is still
  PARTIAL: transitive call paths and per-field classifications are not all closed.
- These scanners are deliberately source-shape tools, not Rust AST parsers.
  Function ownership uses the preceding declaration; test scope uses the current
  top-level test-module convention. Imports/aliases, macros, multiline/generic
  invocation changes, closures and custom readers require manual review. A new
  method need not use a constant named ACTION; inspect request call sites too.
  Compare the index with `rg`, do not mistake equality for normative acceptance.

The [0.17 cut](../done/release-0.17-cut.md) defines R01–R08 selected contracts and their
release gates. These counts do not close those gates, transitive review, W00–W26
programme work or every operation's field/fault semantics. Historical run totals
below remain evidence for their recorded inputs, not a current-candidate rerun.

## Action declarations

Exact strings below come from client/session source, not official WSDL tables.
The checker compares the full URI **and** source method and then reconciles the
unique route-key set with dispatch. Source URI changes cannot be hidden behind
an unchanged last segment. This does not enforce those checks in runtime dispatch.

| Site | Source Action | Route ID |
| --- | --- | --- |
| `src/client/device.rs::device_get_service_capabilities` | `http://www.onvif.org/ver10/device/wsdl/GetServiceCapabilities` | `device.GetServiceCapabilities` |
| `src/client/device.rs::get_capabilities` | `http://www.onvif.org/ver10/device/wsdl/GetCapabilities` | `device.GetCapabilities` |
| `src/client/device.rs::get_services` | `http://www.onvif.org/ver10/device/wsdl/GetServices` | `device.GetServices` |
| `src/client/device.rs::get_system_date_and_time` | `http://www.onvif.org/ver10/device/wsdl/GetSystemDateAndTime` | `device.GetSystemDateAndTime` |
| `src/client/device.rs::set_system_date_and_time` | `http://www.onvif.org/ver10/device/wsdl/SetSystemDateAndTime` | `device.SetSystemDateAndTime` |
| `src/client/device.rs::get_device_info` | `http://www.onvif.org/ver10/device/wsdl/GetDeviceInformation` | `device.GetDeviceInformation` |
| `src/client/device.rs::get_hostname` | `http://www.onvif.org/ver10/device/wsdl/GetHostname` | `device.GetHostname` |
| `src/client/device.rs::set_hostname` | `http://www.onvif.org/ver10/device/wsdl/SetHostname` | `device.SetHostname` |
| `src/client/device.rs::get_ntp` | `http://www.onvif.org/ver10/device/wsdl/GetNTP` | `device.GetNTP` |
| `src/client/device.rs::set_ntp` | `http://www.onvif.org/ver10/device/wsdl/SetNTP` | `device.SetNTP` |
| `src/client/device.rs::system_reboot` | `http://www.onvif.org/ver10/device/wsdl/SystemReboot` | `device.SystemReboot` |
| `src/client/device.rs::get_scopes` | `http://www.onvif.org/ver10/device/wsdl/GetScopes` | `device.GetScopes` |
| `src/client/device.rs::set_scopes` | `http://www.onvif.org/ver10/device/wsdl/SetScopes` | `device.SetScopes` |
| `src/client/device.rs::get_users` | `http://www.onvif.org/ver10/device/wsdl/GetUsers` | `device.GetUsers` |
| `src/client/device.rs::create_users` | `http://www.onvif.org/ver10/device/wsdl/CreateUsers` | `device.CreateUsers` |
| `src/client/device.rs::delete_users` | `http://www.onvif.org/ver10/device/wsdl/DeleteUsers` | `device.DeleteUsers` |
| `src/client/device.rs::set_user` | `http://www.onvif.org/ver10/device/wsdl/SetUser` | `device.SetUser` |
| `src/client/device.rs::get_network_interfaces` | `http://www.onvif.org/ver10/device/wsdl/GetNetworkInterfaces` | `device.GetNetworkInterfaces` |
| `src/client/device.rs::set_network_interfaces` | `http://www.onvif.org/ver10/device/wsdl/SetNetworkInterfaces` | `device.SetNetworkInterfaces` |
| `src/client/device.rs::get_network_protocols` | `http://www.onvif.org/ver10/device/wsdl/GetNetworkProtocols` | `device.GetNetworkProtocols` |
| `src/client/device.rs::get_dns` | `http://www.onvif.org/ver10/device/wsdl/GetDNS` | `device.GetDNS` |
| `src/client/device.rs::set_dns` | `http://www.onvif.org/ver10/device/wsdl/SetDNS` | `device.SetDNS` |
| `src/client/device.rs::get_network_default_gateway` | `http://www.onvif.org/ver10/device/wsdl/GetNetworkDefaultGateway` | `device.GetNetworkDefaultGateway` |
| `src/client/device.rs::set_network_default_gateway` | `http://www.onvif.org/ver10/device/wsdl/SetNetworkDefaultGateway` | `device.SetNetworkDefaultGateway` |
| `src/client/device.rs::send_auxiliary_command` | `http://www.onvif.org/ver10/device/wsdl/SendAuxiliaryCommand` | `device.SendAuxiliaryCommand` |
| `src/client/device.rs::get_system_log` | `http://www.onvif.org/ver10/device/wsdl/GetSystemLog` | `device.GetSystemLog` |
| `src/client/device.rs::get_relay_outputs` | `http://www.onvif.org/ver10/device/wsdl/GetRelayOutputs` | `device.GetRelayOutputs` |
| `src/client/device.rs::set_relay_output_settings` | `http://www.onvif.org/ver10/device/wsdl/SetRelayOutputSettings` | `device.SetRelayOutputSettings` |
| `src/client/device.rs::set_relay_output_state` | `http://www.onvif.org/ver10/device/wsdl/SetRelayOutputState` | `device.SetRelayOutputState` |
| `src/client/device.rs::get_digital_inputs` | `http://www.onvif.org/ver10/deviceio/wsdl/GetDigitalInputs` | `device_io.GetDigitalInputs` |
| `src/client/device.rs::set_network_protocols` | `http://www.onvif.org/ver10/device/wsdl/SetNetworkProtocols` | `device.SetNetworkProtocols` |
| `src/client/device.rs::set_system_factory_default` | `http://www.onvif.org/ver10/device/wsdl/SetSystemFactoryDefault` | `device.SetSystemFactoryDefault` |
| `src/client/device.rs::get_storage_configurations` | `http://www.onvif.org/ver10/device/wsdl/GetStorageConfigurations` | `device.GetStorageConfigurations` |
| `src/client/device.rs::set_storage_configuration` | `http://www.onvif.org/ver10/device/wsdl/SetStorageConfiguration` | `device.SetStorageConfiguration` |
| `src/client/device.rs::get_system_uris` | `http://www.onvif.org/ver10/device/wsdl/GetSystemUris` | `device.GetSystemUris` |
| `src/client/device.rs::start_firmware_upgrade` | `http://www.onvif.org/ver10/device/wsdl/StartFirmwareUpgrade` | `device.StartFirmwareUpgrade` |
| `src/client/device.rs::start_system_restore` | `http://www.onvif.org/ver10/device/wsdl/StartSystemRestore` | `device.StartSystemRestore` |
| `src/client/device.rs::get_discovery_mode` | `http://www.onvif.org/ver10/device/wsdl/GetDiscoveryMode` | `device.GetDiscoveryMode` |
| `src/client/device.rs::set_discovery_mode` | `http://www.onvif.org/ver10/device/wsdl/SetDiscoveryMode` | `device.SetDiscoveryMode` |
| `src/client/events.rs::events_get_service_capabilities` | `http://www.onvif.org/ver10/events/wsdl/EventPortType/GetServiceCapabilitiesRequest` | `events.GetServiceCapabilitiesRequest` |
| `src/client/events.rs::get_event_properties` | `http://www.onvif.org/ver10/events/wsdl/EventPortType/GetEventPropertiesRequest` | `events.GetEventPropertiesRequest` |
| `src/client/events.rs::create_pull_point_subscription` | `http://www.onvif.org/ver10/events/wsdl/EventPortType/CreatePullPointSubscriptionRequest` | `events.CreatePullPointSubscriptionRequest` |
| `src/client/events.rs::pull_messages` | `http://www.onvif.org/ver10/events/wsdl/PullPointSubscription/PullMessagesRequest` | `events.PullMessagesRequest` |
| `src/client/events.rs::renew_subscription` | `http://docs.oasis-open.org/wsn/bw-2/SubscriptionManager/RenewRequest` | `events.RenewRequest` |
| `src/client/events.rs::set_synchronization_point` | `http://www.onvif.org/ver10/events/wsdl/PullPointSubscription/SetSynchronizationPointRequest` | `events.SetSynchronizationPointRequest` |
| `src/client/events.rs::unsubscribe` | `http://docs.oasis-open.org/wsn/bw-2/SubscriptionManager/UnsubscribeRequest` | `events.UnsubscribeRequest` |
| `src/client/events.rs::subscribe` | `http://docs.oasis-open.org/wsn/bw-2/NotificationProducer/SubscribeRequest` | `events.SubscribeRequest` |
| `src/client/imaging.rs::imaging_get_service_capabilities` | `http://www.onvif.org/ver20/imaging/wsdl/GetServiceCapabilities` | `imaging.GetServiceCapabilities` |
| `src/client/imaging.rs::get_imaging_settings` | `http://www.onvif.org/ver20/imaging/wsdl/GetImagingSettings` | `imaging.GetImagingSettings` |
| `src/client/imaging.rs::set_imaging_settings` | `http://www.onvif.org/ver20/imaging/wsdl/SetImagingSettings` | `imaging.SetImagingSettings` |
| `src/client/imaging.rs::get_imaging_options` | `http://www.onvif.org/ver20/imaging/wsdl/GetOptions` | `imaging.GetOptions` |
| `src/client/imaging.rs::imaging_move` | `http://www.onvif.org/ver20/imaging/wsdl/Move` | `imaging.Move` |
| `src/client/imaging.rs::imaging_stop` | `http://www.onvif.org/ver20/imaging/wsdl/Stop` | `imaging.Stop` |
| `src/client/imaging.rs::imaging_get_move_options` | `http://www.onvif.org/ver20/imaging/wsdl/GetMoveOptions` | `imaging.GetMoveOptions` |
| `src/client/imaging.rs::imaging_get_status` | `http://www.onvif.org/ver20/imaging/wsdl/GetStatus` | `imaging.GetStatus` |
| `src/client/media.rs::media_get_service_capabilities` | `http://www.onvif.org/ver10/media/wsdl/GetServiceCapabilities` | `media.GetServiceCapabilities` |
| `src/client/media.rs::get_profiles` | `http://www.onvif.org/ver10/media/wsdl/GetProfiles` | `media.GetProfiles` |
| `src/client/media.rs::media1_stream_uri` | `http://www.onvif.org/ver10/media/wsdl/GetStreamUri` | `media.GetStreamUri` |
| `src/client/media.rs::get_snapshot_uri` | `http://www.onvif.org/ver10/media/wsdl/GetSnapshotUri` | `media.GetSnapshotUri` |
| `src/client/media.rs::media_set_synchronization_point` | `http://www.onvif.org/ver10/media/wsdl/SetSynchronizationPoint` | `media.SetSynchronizationPoint` |
| `src/client/media.rs::create_profile` | `http://www.onvif.org/ver10/media/wsdl/CreateProfile` | `media.CreateProfile` |
| `src/client/media.rs::delete_profile` | `http://www.onvif.org/ver10/media/wsdl/DeleteProfile` | `media.DeleteProfile` |
| `src/client/media.rs::get_profile` | `http://www.onvif.org/ver10/media/wsdl/GetProfile` | `media.GetProfile` |
| `src/client/media.rs::add_video_encoder_configuration` | `http://www.onvif.org/ver10/media/wsdl/AddVideoEncoderConfiguration` | `media.AddVideoEncoderConfiguration` |
| `src/client/media.rs::remove_video_encoder_configuration` | `http://www.onvif.org/ver10/media/wsdl/RemoveVideoEncoderConfiguration` | `media.RemoveVideoEncoderConfiguration` |
| `src/client/media.rs::add_video_source_configuration` | `http://www.onvif.org/ver10/media/wsdl/AddVideoSourceConfiguration` | `media.AddVideoSourceConfiguration` |
| `src/client/media.rs::remove_video_source_configuration` | `http://www.onvif.org/ver10/media/wsdl/RemoveVideoSourceConfiguration` | `media.RemoveVideoSourceConfiguration` |
| `src/client/media.rs::get_video_sources` | `http://www.onvif.org/ver10/media/wsdl/GetVideoSources` | `media.GetVideoSources` |
| `src/client/media.rs::get_video_source_configurations` | `http://www.onvif.org/ver10/media/wsdl/GetVideoSourceConfigurations` | `media.GetVideoSourceConfigurations` |
| `src/client/media.rs::get_video_source_configuration` | `http://www.onvif.org/ver10/media/wsdl/GetVideoSourceConfiguration` | `media.GetVideoSourceConfiguration` |
| `src/client/media.rs::set_video_source_configuration` | `http://www.onvif.org/ver10/media/wsdl/SetVideoSourceConfiguration` | `media.SetVideoSourceConfiguration` |
| `src/client/media.rs::get_video_source_configuration_options` | `http://www.onvif.org/ver10/media/wsdl/GetVideoSourceConfigurationOptions` | `media.GetVideoSourceConfigurationOptions` |
| `src/client/media.rs::get_video_encoder_configurations` | `http://www.onvif.org/ver10/media/wsdl/GetVideoEncoderConfigurations` | `media.GetVideoEncoderConfigurations` |
| `src/client/media.rs::get_video_encoder_configuration` | `http://www.onvif.org/ver10/media/wsdl/GetVideoEncoderConfiguration` | `media.GetVideoEncoderConfiguration` |
| `src/client/media.rs::set_video_encoder_configuration` | `http://www.onvif.org/ver10/media/wsdl/SetVideoEncoderConfiguration` | `media.SetVideoEncoderConfiguration` |
| `src/client/media.rs::get_video_encoder_configuration_options` | `http://www.onvif.org/ver10/media/wsdl/GetVideoEncoderConfigurationOptions` | `media.GetVideoEncoderConfigurationOptions` |
| `src/client/media.rs::get_osds` | `http://www.onvif.org/ver10/media/wsdl/GetOSDs` | `media.GetOSDs` |
| `src/client/media.rs::get_osd` | `http://www.onvif.org/ver10/media/wsdl/GetOSD` | `media.GetOSD` |
| `src/client/media.rs::set_osd` | `http://www.onvif.org/ver10/media/wsdl/SetOSD` | `media.SetOSD` |
| `src/client/media.rs::create_osd` | `http://www.onvif.org/ver10/media/wsdl/CreateOSD` | `media.CreateOSD` |
| `src/client/media.rs::delete_osd` | `http://www.onvif.org/ver10/media/wsdl/DeleteOSD` | `media.DeleteOSD` |
| `src/client/media.rs::get_osd_options` | `http://www.onvif.org/ver10/media/wsdl/GetOSDOptions` | `media.GetOSDOptions` |
| `src/client/media.rs::get_audio_sources` | `http://www.onvif.org/ver10/media/wsdl/GetAudioSources` | `media.GetAudioSources` |
| `src/client/media.rs::get_audio_source_configurations` | `http://www.onvif.org/ver10/media/wsdl/GetAudioSourceConfigurations` | `media.GetAudioSourceConfigurations` |
| `src/client/media.rs::get_audio_encoder_configurations` | `http://www.onvif.org/ver10/media/wsdl/GetAudioEncoderConfigurations` | `media.GetAudioEncoderConfigurations` |
| `src/client/media.rs::get_audio_encoder_configuration` | `http://www.onvif.org/ver10/media/wsdl/GetAudioEncoderConfiguration` | `media.GetAudioEncoderConfiguration` |
| `src/client/media.rs::set_audio_encoder_configuration` | `http://www.onvif.org/ver10/media/wsdl/SetAudioEncoderConfiguration` | `media.SetAudioEncoderConfiguration` |
| `src/client/media.rs::get_audio_encoder_configuration_options` | `http://www.onvif.org/ver10/media/wsdl/GetAudioEncoderConfigurationOptions` | `media.GetAudioEncoderConfigurationOptions` |
| `src/client/media2.rs::media2_get_service_capabilities` | `http://www.onvif.org/ver20/media/wsdl/GetServiceCapabilities` | `media2.GetServiceCapabilities` |
| `src/client/media2.rs::get_profiles_media2` | `http://www.onvif.org/ver20/media/wsdl/GetProfiles` | `media2.GetProfiles` |
| `src/client/media2.rs::media2_stream_uri` | `http://www.onvif.org/ver20/media/wsdl/GetStreamUri` | `media2.GetStreamUri` |
| `src/client/media2.rs::get_snapshot_uri_media2` | `http://www.onvif.org/ver20/media/wsdl/GetSnapshotUri` | `media2.GetSnapshotUri` |
| `src/client/media2.rs::set_synchronization_point_media2` | `http://www.onvif.org/ver20/media/wsdl/SetSynchronizationPoint` | `media2.SetSynchronizationPoint` |
| `src/client/media2.rs::get_video_source_configurations_media2` | `http://www.onvif.org/ver20/media/wsdl/GetVideoSourceConfigurations` | `media2.GetVideoSourceConfigurations` |
| `src/client/media2.rs::set_video_source_configuration_media2` | `http://www.onvif.org/ver20/media/wsdl/SetVideoSourceConfiguration` | `media2.SetVideoSourceConfiguration` |
| `src/client/media2.rs::get_video_source_configuration_options_media2` | `http://www.onvif.org/ver20/media/wsdl/GetVideoSourceConfigurationOptions` | `media2.GetVideoSourceConfigurationOptions` |
| `src/client/media2.rs::get_video_encoder_configurations_media2` | `http://www.onvif.org/ver20/media/wsdl/GetVideoEncoderConfigurations` | `media2.GetVideoEncoderConfigurations` |
| `src/client/media2.rs::get_video_encoder_configuration_media2` | `http://www.onvif.org/ver20/media/wsdl/GetVideoEncoderConfigurations` | `media2.GetVideoEncoderConfigurations` |
| `src/client/media2.rs::set_video_encoder_configuration_media2` | `http://www.onvif.org/ver20/media/wsdl/SetVideoEncoderConfiguration` | `media2.SetVideoEncoderConfiguration` |
| `src/client/media2.rs::get_video_encoder_configuration_options_media2` | `http://www.onvif.org/ver20/media/wsdl/GetVideoEncoderConfigurationOptions` | `media2.GetVideoEncoderConfigurationOptions` |
| `src/client/media2.rs::get_video_encoder_instances_media2` | `http://www.onvif.org/ver20/media/wsdl/GetVideoEncoderInstances` | `media2.GetVideoEncoderInstances` |
| `src/client/media2.rs::create_profile_media2` | `http://www.onvif.org/ver20/media/wsdl/CreateProfile` | `media2.CreateProfile` |
| `src/client/media2.rs::delete_profile_media2` | `http://www.onvif.org/ver20/media/wsdl/DeleteProfile` | `media2.DeleteProfile` |
| `src/client/media2.rs::add_configuration_media2` | `http://www.onvif.org/ver20/media/wsdl/AddConfiguration` | `media2.AddConfiguration` |
| `src/client/media2.rs::remove_configuration_media2` | `http://www.onvif.org/ver20/media/wsdl/RemoveConfiguration` | `media2.RemoveConfiguration` |
| `src/client/media2.rs::get_metadata_configurations_media2` | `http://www.onvif.org/ver20/media/wsdl/GetMetadataConfigurations` | `media2.GetMetadataConfigurations` |
| `src/client/media2.rs::set_metadata_configuration_media2` | `http://www.onvif.org/ver20/media/wsdl/SetMetadataConfiguration` | `media2.SetMetadataConfiguration` |
| `src/client/media2.rs::get_metadata_configuration_options_media2` | `http://www.onvif.org/ver20/media/wsdl/GetMetadataConfigurationOptions` | `media2.GetMetadataConfigurationOptions` |
| `src/client/media2.rs::get_audio_source_configurations_media2` | `http://www.onvif.org/ver20/media/wsdl/GetAudioSourceConfigurations` | `media2.GetAudioSourceConfigurations` |
| `src/client/media2.rs::get_audio_encoder_configurations_media2` | `http://www.onvif.org/ver20/media/wsdl/GetAudioEncoderConfigurations` | `media2.GetAudioEncoderConfigurations` |
| `src/client/media2.rs::get_audio_encoder_configuration_options_media2` | `http://www.onvif.org/ver20/media/wsdl/GetAudioEncoderConfigurationOptions` | `media2.GetAudioEncoderConfigurationOptions` |
| `src/client/media2.rs::set_audio_encoder_configuration_media2` | `http://www.onvif.org/ver20/media/wsdl/SetAudioEncoderConfiguration` | `media2.SetAudioEncoderConfiguration` |
| `src/client/media2.rs::get_audio_output_configurations_media2` | `http://www.onvif.org/ver20/media/wsdl/GetAudioOutputConfigurations` | `media2.GetAudioOutputConfigurations` |
| `src/client/media2.rs::get_audio_decoder_configurations_media2` | `http://www.onvif.org/ver20/media/wsdl/GetAudioDecoderConfigurations` | `media2.GetAudioDecoderConfigurations` |
| `src/client/media2.rs::get_video_source_modes_media2` | `http://www.onvif.org/ver20/media/wsdl/GetVideoSourceModes` | `media2.GetVideoSourceModes` |
| `src/client/media2.rs::set_video_source_mode_media2` | `http://www.onvif.org/ver20/media/wsdl/SetVideoSourceMode` | `media2.SetVideoSourceMode` |
| `src/client/ptz.rs::ptz_get_service_capabilities` | `http://www.onvif.org/ver20/ptz/wsdl/GetServiceCapabilities` | `ptz.GetServiceCapabilities` |
| `src/client/ptz.rs::ptz_absolute_move` | `http://www.onvif.org/ver20/ptz/wsdl/AbsoluteMove` | `ptz.AbsoluteMove` |
| `src/client/ptz.rs::ptz_relative_move` | `http://www.onvif.org/ver20/ptz/wsdl/RelativeMove` | `ptz.RelativeMove` |
| `src/client/ptz.rs::ptz_continuous_move` | `http://www.onvif.org/ver20/ptz/wsdl/ContinuousMove` | `ptz.ContinuousMove` |
| `src/client/ptz.rs::ptz_stop` | `http://www.onvif.org/ver20/ptz/wsdl/Stop` | `ptz.Stop` |
| `src/client/ptz.rs::ptz_get_presets` | `http://www.onvif.org/ver20/ptz/wsdl/GetPresets` | `ptz.GetPresets` |
| `src/client/ptz.rs::ptz_goto_preset` | `http://www.onvif.org/ver20/ptz/wsdl/GotoPreset` | `ptz.GotoPreset` |
| `src/client/ptz.rs::ptz_set_preset` | `http://www.onvif.org/ver20/ptz/wsdl/SetPreset` | `ptz.SetPreset` |
| `src/client/ptz.rs::ptz_remove_preset` | `http://www.onvif.org/ver20/ptz/wsdl/RemovePreset` | `ptz.RemovePreset` |
| `src/client/ptz.rs::ptz_get_status` | `http://www.onvif.org/ver20/ptz/wsdl/GetStatus` | `ptz.GetStatus` |
| `src/client/ptz.rs::ptz_goto_home_position` | `http://www.onvif.org/ver20/ptz/wsdl/GotoHomePosition` | `ptz.GotoHomePosition` |
| `src/client/ptz.rs::ptz_set_home_position` | `http://www.onvif.org/ver20/ptz/wsdl/SetHomePosition` | `ptz.SetHomePosition` |
| `src/client/ptz.rs::ptz_get_configurations` | `http://www.onvif.org/ver20/ptz/wsdl/GetConfigurations` | `ptz.GetConfigurations` |
| `src/client/ptz.rs::ptz_get_configuration` | `http://www.onvif.org/ver20/ptz/wsdl/GetConfiguration` | `ptz.GetConfiguration` |
| `src/client/ptz.rs::ptz_set_configuration` | `http://www.onvif.org/ver20/ptz/wsdl/SetConfiguration` | `ptz.SetConfiguration` |
| `src/client/ptz.rs::ptz_get_configuration_options` | `http://www.onvif.org/ver20/ptz/wsdl/GetConfigurationOptions` | `ptz.GetConfigurationOptions` |
| `src/client/ptz.rs::ptz_get_nodes` | `http://www.onvif.org/ver20/ptz/wsdl/GetNodes` | `ptz.GetNodes` |
| `src/client/ptz.rs::ptz_get_node` | `http://www.onvif.org/ver20/ptz/wsdl/GetNode` | `ptz.GetNode` |
| `src/client/ptz.rs::ptz_get_compatible_configurations` | `http://www.onvif.org/ver20/ptz/wsdl/GetCompatibleConfigurations` | `ptz.GetCompatibleConfigurations` |
| `src/client/ptz.rs::ptz_get_preset_tours` | `http://www.onvif.org/ver20/ptz/wsdl/GetPresetTours` | `ptz.GetPresetTours` |
| `src/client/ptz.rs::ptz_get_preset_tour` | `http://www.onvif.org/ver20/ptz/wsdl/GetPresetTour` | `ptz.GetPresetTour` |
| `src/client/ptz.rs::ptz_get_preset_tour_options` | `http://www.onvif.org/ver20/ptz/wsdl/GetPresetTourOptions` | `ptz.GetPresetTourOptions` |
| `src/client/ptz.rs::ptz_create_preset_tour` | `http://www.onvif.org/ver20/ptz/wsdl/CreatePresetTour` | `ptz.CreatePresetTour` |
| `src/client/ptz.rs::ptz_modify_preset_tour` | `http://www.onvif.org/ver20/ptz/wsdl/ModifyPresetTour` | `ptz.ModifyPresetTour` |
| `src/client/ptz.rs::ptz_operate_preset_tour` | `http://www.onvif.org/ver20/ptz/wsdl/OperatePresetTour` | `ptz.OperatePresetTour` |
| `src/client/ptz.rs::ptz_remove_preset_tour` | `http://www.onvif.org/ver20/ptz/wsdl/RemovePresetTour` | `ptz.RemovePresetTour` |
| `src/client/ptz.rs::ptz_send_auxiliary_command` | `http://www.onvif.org/ver20/ptz/wsdl/SendAuxiliaryCommand` | `ptz.SendAuxiliaryCommand` |
| `src/client/recording.rs::recording_get_service_capabilities` | `http://www.onvif.org/ver10/recording/wsdl/GetServiceCapabilities` | `recording.GetServiceCapabilities` |
| `src/client/recording.rs::search_get_service_capabilities` | `http://www.onvif.org/ver10/search/wsdl/GetServiceCapabilities` | `search.GetServiceCapabilities` |
| `src/client/recording.rs::replay_get_service_capabilities` | `http://www.onvif.org/ver10/replay/wsdl/GetServiceCapabilities` | `replay.GetServiceCapabilities` |
| `src/client/recording.rs::get_recordings` | `http://www.onvif.org/ver10/recording/wsdl/GetRecordings` | `recording.GetRecordings` |
| `src/client/recording.rs::create_recording` | `http://www.onvif.org/ver10/recording/wsdl/CreateRecording` | `recording.CreateRecording` |
| `src/client/recording.rs::delete_recording` | `http://www.onvif.org/ver10/recording/wsdl/DeleteRecording` | `recording.DeleteRecording` |
| `src/client/recording.rs::create_track` | `http://www.onvif.org/ver10/recording/wsdl/CreateTrack` | `recording.CreateTrack` |
| `src/client/recording.rs::delete_track` | `http://www.onvif.org/ver10/recording/wsdl/DeleteTrack` | `recording.DeleteTrack` |
| `src/client/recording.rs::get_recording_jobs` | `http://www.onvif.org/ver10/recording/wsdl/GetRecordingJobs` | `recording.GetRecordingJobs` |
| `src/client/recording.rs::create_recording_job` | `http://www.onvif.org/ver10/recording/wsdl/CreateRecordingJob` | `recording.CreateRecordingJob` |
| `src/client/recording.rs::set_recording_job_mode` | `http://www.onvif.org/ver10/recording/wsdl/SetRecordingJobMode` | `recording.SetRecordingJobMode` |
| `src/client/recording.rs::delete_recording_job` | `http://www.onvif.org/ver10/recording/wsdl/DeleteRecordingJob` | `recording.DeleteRecordingJob` |
| `src/client/recording.rs::get_recording_job_state` | `http://www.onvif.org/ver10/recording/wsdl/GetRecordingJobState` | `recording.GetRecordingJobState` |
| `src/client/recording.rs::find_recordings` | `http://www.onvif.org/ver10/search/wsdl/FindRecordings` | `search.FindRecordings` |
| `src/client/recording.rs::get_recording_search_results` | `http://www.onvif.org/ver10/search/wsdl/GetRecordingSearchResults` | `search.GetRecordingSearchResults` |
| `src/client/recording.rs::end_search_endpoint` | `http://www.onvif.org/ver10/search/wsdl/EndSearch` | `search.EndSearch` |
| `src/client/recording.rs::get_replay_uri` | `http://www.onvif.org/ver10/replay/wsdl/GetReplayUri` | `replay.GetReplayUri` |
| `src/session.rs::get_osd_options` | `http://www.onvif.org/ver10/media/wsdl/GetOSDOptions` | `media.GetOSDOptions` |

### Scoped Media2 overlay calls

These calls use the Media2 namespace and operation name to construct the Action through `ScopedService`.

| Site | Action | Route |
| --- | --- | --- |
| `src/overlays.rs::capabilities` | `http://www.onvif.org/ver20/media/wsdl/GetServiceCapabilities` | `media2.GetServiceCapabilities` |
| `src/overlays/osd.rs::osd_options` | `http://www.onvif.org/ver20/media/wsdl/GetOSDOptions` | `media2.GetOSDOptions` |
| `src/overlays/osd.rs::osds` | `http://www.onvif.org/ver20/media/wsdl/GetOSDs` | `media2.GetOSDs` |
| `src/overlays/osd.rs::osd` | `http://www.onvif.org/ver20/media/wsdl/GetOSDs` | `media2.GetOSDs` |
| `src/overlays/osd.rs::create_osd` | `http://www.onvif.org/ver20/media/wsdl/CreateOSD` | `media2.CreateOSD` |
| `src/overlays/osd.rs::set_osd` | `http://www.onvif.org/ver20/media/wsdl/SetOSD` | `media2.SetOSD` |
| `src/overlays/osd.rs::delete_osd` | `http://www.onvif.org/ver20/media/wsdl/DeleteOSD` | `media2.DeleteOSD` |
| `src/overlays/mask.rs::mask_options` | `http://www.onvif.org/ver20/media/wsdl/GetMaskOptions` | `media2.GetMaskOptions` |
| `src/overlays/mask.rs::masks` | `http://www.onvif.org/ver20/media/wsdl/GetMasks` | `media2.GetMasks` |
| `src/overlays/mask.rs::mask` | `http://www.onvif.org/ver20/media/wsdl/GetMasks` | `media2.GetMasks` |
| `src/overlays/mask.rs::create_mask` | `http://www.onvif.org/ver20/media/wsdl/CreateMask` | `media2.CreateMask` |
| `src/overlays/mask.rs::set_mask` | `http://www.onvif.org/ver20/media/wsdl/SetMask` | `media2.SetMask` |
| `src/overlays/mask.rs::delete_mask` | `http://www.onvif.org/ver20/media/wsdl/DeleteMask` | `media2.DeleteMask` |

### Inline Action literals outside `src/client/`

Typed workflows in `src/events.rs`, `src/media_workflow.rs` and `src/ptz_motion.rs`
pass full Action URIs inline. The checker reads them with `Get-LiteralActionSites`
and skips namespace and value URIs.

| Site | Action | Route |
| --- | --- | --- |
| `src/events.rs::persistent_notification_storage` | `http://www.onvif.org/ver10/events/wsdl/EventPortType/GetServiceCapabilitiesRequest` | `events.GetServiceCapabilitiesRequest` |
| `src/events.rs::create_referenced_pull_point_filtered` | `http://www.onvif.org/ver10/events/wsdl/EventPortType/CreatePullPointSubscriptionRequest` | `events.CreatePullPointSubscriptionRequest` |
| `src/events.rs::pull_referenced_messages` | `http://www.onvif.org/ver10/events/wsdl/PullPointSubscription/PullMessagesRequest` | `events.PullMessagesRequest` |
| `src/events.rs::renew_referenced_pull_point` | `http://docs.oasis-open.org/wsn/bw-2/SubscriptionManager/RenewRequest` | `events.RenewRequest` |
| `src/events.rs::unsubscribe_referenced_pull_point` | `http://docs.oasis-open.org/wsn/bw-2/SubscriptionManager/UnsubscribeRequest` | `events.UnsubscribeRequest` |
| `src/media_workflow.rs::media_compatible_video_encoders` | `http://www.onvif.org/ver10/media/wsdl/GetCompatibleVideoEncoderConfigurations` | `media.GetCompatibleVideoEncoderConfigurations` |
| `src/media_workflow.rs::media_compatible_video_encoders` | `http://www.onvif.org/ver20/media/wsdl/GetVideoEncoderConfigurations` | `media2.GetVideoEncoderConfigurations` |
| `src/ptz_motion.rs::motion_body` | `http://www.onvif.org/ver20/ptz/wsdl/AbsoluteMove` | `ptz.AbsoluteMove` |
| `src/ptz_motion.rs::motion_body` | `http://www.onvif.org/ver20/ptz/wsdl/RelativeMove` | `ptz.RelativeMove` |
| `src/ptz_motion.rs::motion_body` | `http://www.onvif.org/ver20/ptz/wsdl/ContinuousMove` | `ptz.ContinuousMove` |
| `src/ptz_motion.rs::motion_body` | `http://www.onvif.org/ver20/ptz/wsdl/Stop` | `ptz.Stop` |
| `src/ptz_motion.rs::ptz_motion_capabilities` | `http://www.onvif.org/ver20/ptz/wsdl/GetConfigurationOptions` | `ptz.GetConfigurationOptions` |

### Run-time Actions from `DYNAMIC_ACTIONS`

These clients choose the operation at run time (`ScopedService::call`, the audio
operation macro and the referenced event commands), so the site is the source
file, not a method. The checker reads the `DYNAMIC_ACTIONS` table in
`src/mock/dispatch.rs`, which `dynamic_actions_match_their_sources` keeps equal
to each file. Overlay rows are indexed per method above. An Action that table
declares `Unrouted` stays in this index but is left out of route coverage until
the mock routes it.

| Site | Action | Route |
| --- | --- | --- |
| `src/analytics.rs` | `http://www.onvif.org/ver20/analytics/wsdl/GetServiceCapabilities` | `analytics.GetServiceCapabilities` |
| `src/analytics.rs` | `http://www.onvif.org/ver20/analytics/wsdl/GetRules` | `analytics.GetRules` |
| `src/analytics.rs` | `http://www.onvif.org/ver20/analytics/wsdl/GetAnalyticsModules` | `analytics.GetAnalyticsModules` |
| `src/analytics.rs` | `http://www.onvif.org/ver20/analytics/wsdl/GetSupportedRules` | `analytics.GetSupportedRules` |
| `src/analytics.rs` | `http://www.onvif.org/ver20/analytics/wsdl/GetSupportedAnalyticsModules` | `analytics.GetSupportedAnalyticsModules` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver10/media/wsdl/GetAudioSourceConfiguration` | `media.GetAudioSourceConfiguration` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver10/media/wsdl/GetAudioSourceConfigurations` | `media.GetAudioSourceConfigurations` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver10/media/wsdl/GetCompatibleAudioSourceConfigurations` | `media.GetCompatibleAudioSourceConfigurations` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver10/media/wsdl/GetAudioSourceConfigurationOptions` | `media.GetAudioSourceConfigurationOptions` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver10/media/wsdl/SetAudioSourceConfiguration` | `media.SetAudioSourceConfiguration` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver10/media/wsdl/GetAudioOutputConfiguration` | `media.GetAudioOutputConfiguration` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver10/media/wsdl/GetAudioOutputConfigurations` | `media.GetAudioOutputConfigurations` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver10/media/wsdl/GetCompatibleAudioOutputConfigurations` | `media.GetCompatibleAudioOutputConfigurations` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver10/media/wsdl/GetAudioOutputConfigurationOptions` | `media.GetAudioOutputConfigurationOptions` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver10/media/wsdl/SetAudioOutputConfiguration` | `media.SetAudioOutputConfiguration` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver10/media/wsdl/GetAudioDecoderConfiguration` | `media.GetAudioDecoderConfiguration` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver10/media/wsdl/GetAudioDecoderConfigurations` | `media.GetAudioDecoderConfigurations` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver10/media/wsdl/GetCompatibleAudioDecoderConfigurations` | `media.GetCompatibleAudioDecoderConfigurations` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver10/media/wsdl/GetAudioDecoderConfigurationOptions` | `media.GetAudioDecoderConfigurationOptions` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver10/media/wsdl/SetAudioDecoderConfiguration` | `media.SetAudioDecoderConfiguration` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver20/media/wsdl/GetAudioSourceConfigurations` | `media2.GetAudioSourceConfigurations` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver20/media/wsdl/GetAudioSourceConfigurationOptions` | `media2.GetAudioSourceConfigurationOptions` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver20/media/wsdl/SetAudioSourceConfiguration` | `media2.SetAudioSourceConfiguration` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver20/media/wsdl/GetAudioOutputConfigurations` | `media2.GetAudioOutputConfigurations` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver20/media/wsdl/GetAudioOutputConfigurationOptions` | `media2.GetAudioOutputConfigurationOptions` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver20/media/wsdl/SetAudioOutputConfiguration` | `media2.SetAudioOutputConfiguration` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver20/media/wsdl/GetAudioDecoderConfigurations` | `media2.GetAudioDecoderConfigurations` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver20/media/wsdl/GetAudioDecoderConfigurationOptions` | `media2.GetAudioDecoderConfigurationOptions` |
| `src/audio_configuration.rs` | `http://www.onvif.org/ver20/media/wsdl/SetAudioDecoderConfiguration` | `media2.SetAudioDecoderConfiguration` |
| `src/recording/export.rs` | `http://www.onvif.org/ver10/recording/wsdl/ExportRecordedData` | `recording.ExportRecordedData` |
| `src/recording/export.rs` | `http://www.onvif.org/ver10/recording/wsdl/StopExportRecordedData` | `recording.StopExportRecordedData` |
| `src/recording/export.rs` | `http://www.onvif.org/ver10/recording/wsdl/GetExportRecordedDataState` | `recording.GetExportRecordedDataState` |
| `src/recording/timeline.rs` | `http://www.onvif.org/ver10/search/wsdl/GetRecordingSummary` | `search.GetRecordingSummary` |
| `src/recording/timeline.rs` | `http://www.onvif.org/ver10/search/wsdl/GetRecordingInformation` | `search.GetRecordingInformation` |
| `src/recording/timeline.rs` | `http://www.onvif.org/ver10/search/wsdl/GetMediaAttributes` | `search.GetMediaAttributes` |
| `src/recording/timeline.rs` | `http://www.onvif.org/ver10/search/wsdl/FindEvents` | `search.FindEvents` |
| `src/recording/timeline.rs` | `http://www.onvif.org/ver10/search/wsdl/GetEventSearchResults` | `search.GetEventSearchResults` |
| `src/recording/timeline.rs` | `http://www.onvif.org/ver10/search/wsdl/EndSearch` | `search.EndSearch` |
| `src/events.rs` | `http://www.onvif.org/ver10/events/wsdl/PullPointSubscription/SeekRequest` | `events.SeekRequest` |
| `src/events.rs` | `http://www.onvif.org/ver10/events/wsdl/PullPointSubscription/SetSynchronizationPointRequest` | `events.SetSynchronizationPointRequest` |

## Reader call sites

Counts are per symbol/helper/scope, so moving a call or adding another occurrence
changes the multiset. Line numbers are not pinned. Open the file in the site key
and search its symbol. Helper definitions and whole-line comments are excluded.
Inline comments/string examples and unsupported syntax need manual inspection.

| Site | Reader | Scope:occurrences |
| --- | --- | --- |
| `src/mock/canon.rs::canonicalize` | `XmlNode::parse` | `production:1` |
| `src/mock/discovery_responder.rs::build_probe_match_round_trips_through_the_client_parser` | `XmlNode::parse` | `test:1` |
| `src/mock/discovery_responder.rs::probe_response` | `XmlNode::parse` | `production:1` |
| `src/mock/discovery_responder.rs::shared_probe` | `XmlNode::parse` | `production:1` |
| `src/mock/discovery_responder.rs::shared_probe_declines_unsupported_matching_and_preserves_correlation` | `XmlNode::parse` | `test:1` |
| `src/mock/discovery_responder.rs::unicast_probe_round_trip` | `XmlNode::parse` | `test:1` |
| `src/mock/fleet.rs::configured_fleet_capacity_smoke` | `XmlNode::parse` | `test:1` |
| `src/mock/fleet.rs::shared_discovery_reaches_each_member_and_releases_listener` | `XmlNode::parse` | `test:1` |
| `src/mock/request.rs::namespace_attribute_values_are_normalized_once` | `required_text` | `test:1` |
| `src/mock/request.rs::read` | `required_text` | `test:1` |
| `src/mock/services/device.rs::handle_create_users` | `extract_all_tags` | `production:3` |
| `src/mock/services/device.rs::handle_create_users` | `extract_tag` | `production:1` |
| `src/mock/services/device.rs::handle_delete_users` | `extract_all_tags` | `production:1` |
| `src/mock/services/device.rs::handle_delete_users` | `extract_tag` | `production:1` |
| `src/mock/services/device.rs::handle_set_discovery_mode` | `extract_tag` | `production:1` |
| `src/mock/services/device.rs::handle_set_dns` | `extract_all_tags` | `production:1` |
| `src/mock/services/device.rs::handle_set_dns` | `extract_tag` | `production:1` |
| `src/mock/services/device.rs::handle_set_hostname` | `extract_tag` | `production:1` |
| `src/mock/services/device.rs::handle_set_network_default_gateway` | `extract_all_tags` | `production:1` |
| `src/mock/services/device.rs::handle_set_network_interfaces` | `extract_tag` | `production:6` |
| `src/mock/services/device.rs::handle_set_network_protocols` | `extract_all_tags` | `production:3` |
| `src/mock/services/device.rs::handle_set_ntp` | `extract_all_tags` | `production:1` |
| `src/mock/services/device.rs::handle_set_ntp` | `extract_tag` | `production:1` |
| `src/mock/services/device.rs::handle_set_relay_output_settings` | `extract_tag` | `production:4` |
| `src/mock/services/device.rs::handle_set_relay_output_state` | `extract_tag` | `production:2` |
| `src/mock/services/device.rs::handle_set_scopes` | `extract_all_tags` | `production:1` |
| `src/mock/services/device.rs::handle_set_storage_configuration` | `extract_attr` | `production:2` |
| `src/mock/services/device.rs::handle_set_storage_configuration` | `extract_tag` | `production:3` |
| `src/mock/services/device.rs::handle_set_system_date_and_time` | `extract_tag` | `production:2` |
| `src/mock/services/device.rs::handle_set_user` | `extract_tag` | `production:4` |
| `src/mock/services/imaging.rs::handle_set_imaging_settings` | `extract_tag` | `production:11` |
| `src/mock/services/imaging.rs::lookup` | `extract_tag` | `production:1` |
| `src/mock/services/ptz.rs::apply_ptz_configuration` | `extract_attr` | `production:2` |
| `src/mock/services/ptz.rs::apply_ptz_configuration` | `extract_tag` | `production:11` |
| `src/mock/services/ptz.rs::handle_ptz_absolute_move` | `extract_attr` | `production:3` |
| `src/mock/services/ptz.rs::handle_ptz_absolute_move` | `extract_tag` | `production:1` |
| `src/mock/services/ptz.rs::handle_ptz_continuous_move` | `extract_attr` | `production:3` |
| `src/mock/services/ptz.rs::handle_ptz_continuous_move` | `extract_tag` | `production:1` |
| `src/mock/services/ptz.rs::handle_ptz_goto_preset` | `extract_tag` | `production:2` |
| `src/mock/services/ptz.rs::handle_ptz_modify_preset_tour` | `extract_all_tags` | `production:1` |
| `src/mock/services/ptz.rs::handle_ptz_modify_preset_tour` | `extract_attr` | `production:2` |
| `src/mock/services/ptz.rs::handle_ptz_modify_preset_tour` | `extract_tag` | `production:8` |
| `src/mock/services/ptz.rs::handle_ptz_operate_preset_tour` | `extract_tag` | `production:3` |
| `src/mock/services/ptz.rs::handle_ptz_relative_move` | `extract_attr` | `production:3` |
| `src/mock/services/ptz.rs::handle_ptz_relative_move` | `extract_tag` | `production:1` |
| `src/mock/services/ptz.rs::handle_ptz_remove_preset_tour` | `extract_tag` | `production:2` |
| `src/mock/services/ptz.rs::handle_ptz_remove_preset` | `extract_tag` | `production:2` |
| `src/mock/services/ptz.rs::handle_ptz_send_auxiliary_command` | `extract_tag` | `production:2` |
| `src/mock/services/ptz.rs::handle_ptz_set_preset` | `extract_tag` | `production:3` |
| `src/mock/services/ptz.rs::has_pan_tilt` | `extract_attr` | `production:2` |
| `src/mock/services/ptz.rs::min_max` | `extract_tag` | `production:2` |
| `src/mock/services/ptz.rs::pan_tilt_attrs` | `extract_attr` | `production:2` |
| `src/mock/services/ptz.rs::parse_limits` | `extract_tag` | `production:5` |
| `src/mock/services/ptz.rs::resp_ptz_configuration_options` | `extract_tag` | `production:1` |
| `src/mock/services/ptz.rs::resp_ptz_preset_tour` | `extract_tag` | `production:2` |
| `src/mock/services/recording.rs::handle_create_recording_job` | `extract_tag` | `production:5` |
| `src/mock/services/recording.rs::handle_create_recording` | `extract_tag` | `production:9` |
| `src/mock/services/recording.rs::handle_create_track` | `extract_tag` | `production:4` |
| `src/mock/services/recording.rs::handle_delete_recording_job` | `extract_tag` | `production:1` |
| `src/mock/services/recording.rs::handle_delete_recording` | `extract_tag` | `production:1` |
| `src/mock/services/recording.rs::handle_delete_track` | `extract_tag` | `production:2` |
| `src/mock/services/recording.rs::handle_set_recording_job_mode` | `extract_tag` | `production:2` |
| `src/mock/services/recording.rs::resp_replay_uri` | `extract_tag` | `production:1` |
| `src/mock/xml_parse.rs::extract_all` | `extract_all_tags` | `test:1` |
| `src/mock/xml_parse.rs::extract_from_full_soap_security_header` | `extract_tag` | `test:4` |
| `src/mock/xml_parse.rs::extract_missing` | `extract_tag` | `test:1` |
| `src/mock/xml_parse.rs::extract_nested` | `extract_tag` | `test:1` |
| `src/mock/xml_parse.rs::extract_no_namespace` | `extract_tag` | `test:1` |
| `src/mock/xml_parse.rs::extract_nonce_with_encoding_type` | `extract_tag` | `test:1` |
| `src/mock/xml_parse.rs::extract_simple_tag` | `extract_tag` | `test:1` |
| `src/mock/xml_parse.rs::extract_tag_with_attributes` | `extract_tag` | `test:1` |

## Migration ownership

| Owner | Direct consumers / use | Required transitive review |
| --- | --- | --- |
| W08 | `auth::validate_ws_security`: migrated scoped Username/Password/Nonce/Created parsing | AuthResponder, exemption selector and Device user mutations remain shared consumers; no legacy auth reader site remains in this index, but full security semantics remain separate |
| W19 | Legacy `canon::canonicalize` key DOM plus `request::recording_equivalent` replay comparison | Fixture keys, masking, recording, adapter and invalidation remain separate from synthetic routing/fault policy; K27 now retains collision buckets with request-aware selection, while legacy key normalization and broader semantics remain separate |
| W17 | `discovery_responder::probe_response`: DOM | UDP Probe matching, QName scope and input bounds; not the SOAP synthetic entry point |
| W17 / basic Fleet | `discovery_responder::shared_probe`: prevalidated DOM | `serve_many` bounds datagrams and rejects invalid UTF-8; `supported_probe_xml` bounds structure and checks namespaces before DOM construction. Header/body cardinality, Action, MessageID, anonymous ReplyTo and qualified Types are checked; nonempty Scopes or MatchBy are refused. Test readers inspect generated replies; they are not independent schema validation. See [Fleet evidence](mock-fleet-basic-plan.md#local-evidence). |
| W10 | Migrated Media profile/create/delete/binding readers and shared `video_source`, `video_encoder`, `audio_metadata` scoped contracts | Media2 wrappers reuse shared helpers; these completed migrations remain transitive-review context, not remaining legacy-reader sites; broader per-field/model limitations remain in their batch cards |
| W10 | Migrated OS1 scoped OSD candidates, selectors, color/position and TextString | Shared renderer/client XML fixes, source-associated quotas and commit effects; unmodeled extensions remain explicitly refused |
| W10 | `media2::configuration_plan`: scoped repeated Type/Token references shared by create/add/remove | Complete value plan, optional rename and reference counts commit atomically; see [assembly batch](../done/mock-fidelity-profile-assembly.md). VS1/VE1/AM1 separately implement selected nested writers; wider fields and physical compatibility remain open. |
| W11 | PTZ selector scalars, nested operation/config/tour/space fragments and coordinate attributes | Profile-to-node resolution; `min_max`, range/vector readers, per-head slots and repeated tour spots |
| W12 | Imaging source selector and scalar setting reads | Source resolution and nested settings; current parse-failure/default behavior is not the target contract |
| W13 | Device scalar fields, repeated scopes/users/IP entries, storage/network/relay attributes/subtrees | Multi-entry validation, auth state, IO queue, change hooks; audit every field rather than replacing the helper mechanically |
| W14 | Recording configuration/source/job subtrees and token scalars | Track/job lifetime, counters, deletion dependencies; separate Search/Replay dispatch ownership |
| W15 | Event TopicExpression scalar extraction | Namespace context, dialect/filter state, subscription lifetime and queue semantics |
| W04/W23 | Test-only strict/legacy/discovery readers | Keep lexical helper unit tests distinct from independent protocol assertions; do not use legacy extraction to prove corrected wire output |

The work packages above own all indexed entries, and retain migrated shared consumers for context. Per-field meanings and every transitive wrapper remain
W01/W02 work; the index must not be marked as a finished migration.

## New findings

The follow-up [pipeline preflight](mock-fidelity-pipeline-preflight.md) records
selected transitive paths and K17's pre-success replay family invalidation,
owned by W19/W03/W18. It was reproduced and the built-in CreateProfile/DeleteProfile paths
now use explicit committed effects; other mutation/dependency paths remain open. It also
traces the K15 decode/render dependency; output-only escaping is not a complete
fix while legacy input readers store raw entity spelling; profile Names now pair both fixes.
K18 in that preflight also records missing profile read/write invalidation edges
and service identity in replay family keys. The built-in create/list mismatch is repaired;
selected creation/deletion/binding/profile-read edges are tested across services and transports,
while the complete dependency graph remains open.

| ID | Evidence | Disposition |
| --- | --- | --- |
| K31–K33 — selected VS1 paths repaired | Old-code regressions reproduced crop-dependent options ceilings and success on invalid final fields. The batch mutation demonstrated source-selection and full-state refusal assertion sensitivity. | W01/W10/W17–W19: complete scoped candidates commit atomically; sensor-derived options, escaped identities and post-commit replay invalidation. Both transports, 70 external instances and limits are in [VS1](../done/mock-fidelity-video-source.md); scalar attributes, arbitrary imported snapshots and physical routing remain incompletely modeled. |
| K29 — shared escaping corrected | `types::xml_escape` escaped markup but emitted CR/LF/tab literally even for attributes. New wire/value assertions and both-transport profile Name cases failed on the old helper. | W03/W10/W06 shared representation slice: emit numeric character references, preserve ordinary borrowed values and literal Name state/read behavior; raw renderers, token-reader closure, schema field constraints and invalid XML characters remain separate. |
| K30 — empty profile policy corrected | Both transports reproduced committed empty-token state after a client parse failure. Explicit empty Create/read selectors now refuse with Sender/mock:RequestPolicy before effects; lists with empty seeds return Receiver, preserving snapshots and valid individual reads. | W01/W10/W06 bounded mock policy, not a normative xs:string restriction. Raw/client state, hooks, allocation, replay and independent policy-Fault controls are in the profile preflight; other seed and field constraints remain open. |
| K27 — collision storage repaired after containment | The earlier six-pair containment checkpoint is superseded by ten collision pairs checking distinct payload retention, save/load, lookup, reports and both replay transports. | W19 partial: collision buckets preserve distinct requests and key-only ambiguity returns None; equivalent requests still replace. Old overwritten recordings remain unrecoverable; broader QName/HTTP/protocol semantics remain open. See the release evidence linked above. |
| K28 | Recorded request URL credentials survived in `key_canon`; old persisted keys were loaded unchanged. Synthetic assertion failures reproduced both defects. | W19: scrub projected URL pairs for recording/replay/diff and legacy loaded/caller lookup keys; loading does not rewrite disk. K27 subsequently preserves distinct requests after normalization while equivalent requests replace. Raw-envelope redaction is still targeted, not a general secret detector. |
| K24 | Media2 audio vocabulary differs from Media1. | AM1: G711/PCMU, AAC/MP4A-LATM; ONVIF G726 + bitrate. [AM1](../done/mock-fidelity-audio-metadata.md) |
| K25 | AutoStart was inferred from an address or directly writable. | AM1: readonly input validated/ignored; non-streaming defaults false. |
| K26 — selected codec views repaired | VE1 H265 write/read and Media1 top-level refusal are covered; both profile renderers share the same representability guard. | W01/W10/W17: retain codec identity and refuse incompatible Media1 views; no silent conversion or schema weakening. See VE1 evidence and synthetic limits. |
| K34 — rate contract repaired | Public client reproduced 12.5 → 0; invalid rate text also became zero. Shared integer mock storage hid the mismatch. | Approved next-minor `f32` migration, strict present rate parsing, outbound/serde finite guards, shared mock rate, Media1 view refusal and committed replay. See [VE1 evidence](../done/mock-fidelity-video-encoder.md). |
| K35 — selected encoder contract repaired | Eight VE1 routes now use scoped complete candidates/selectors, shared options/write limits and source-configuration capacity; 17 legacy reader calls removed. | [VE1 evidence](../done/mock-fidelity-video-encoder.md): atomic refusal, adaptation, escaped identities, option roundtrips and replay dependencies. Streaming, physical routing and whole-program conformance remain outside this model. |
| K36 / D4 | Metadata public type migration approved 2026-09-11. | AM1: structured multicast and session timeout; corrected wire order, unmodeled fields documented. |
| K37 | AM1 corpus 08 rejected multi-value integer Items; client previously read only the first Items. | AM1: one integer per element, read all Items; corpus 09 passes 148 Xerces instances. |
| K23 | Windows CI run 34471659927 (`2a488be`) failed `line_number_override_is_validated_but_never_changes_agent_or_plain_output`: bytewise JSON comparison included independently measured `meta.elapsed_ms` (0 versus 9). | W22 test-harness repair: require numeric timing, omit only that exact field from JSON equality, keep all other fields, stderr and plain-output checks; add deterministic timing/data/type controls. Do not alter CLI output or hide other metadata. |
| K12 | Source comment at `media::bind_configuration` describes binding a fixed profile as a mock deviation. Official Media1/Media2 §4.1 distinguish deletion from configuration changes. | Correct the comment and preserve legal binding; do not “repair” it by making fixed profiles immutable. References below. |
| K13 — fixed after baseline | `create_profile_in_state` checks uniqueness and inserts under one write lock, skipping occupied generated tokens without overflowing the persisted counter. | Both-service collision regression, boundary/full-state controls and concurrent explicit/generated allocations cover this state slice; PA1 subsequently implements modeled capacity/assembly, while complete CreateProfile semantics remain open. |
| K14 — fixed after baseline | DeleteProfile now uses an explicit committed-outcome predicate; NotFound/Fixed do not notify, Deleted notifies once. | W18 partial; regression checks full state, both services, hook count and public-helper compatibility. Replay remains separate K17. |
| K15 — Name and selected profile-token paths repaired | Both CreateProfile Name readers decode scalar text; Media1 Create/GetProfile and six binding entries use scoped profile identity. Both profile renderers escape Name and token attributes once. | W10; P2 workflow/refusal controls and PTZ1 support selected token paths. K30 closes the empty-token policy; A1 scopes typed adapter identity and representable movement arguments. Recorded keys, other adapter options and nested configuration text remain open. |
| K16 — selected selection/assembly repairs | Media2 profile-list selection is repaired in `c6af85b`; PA1 subsequently adds initial create configurations, optional rename, Type=All/conflict handling and complete value-based binding plans. | Late-invalid-token refusal, selected reads and assembly have state/hook/HTTP controls. Full per-field/output validation and physical compatibility remain W01/W10 work; see the assembly card's limits. |

At the K23 checkpoint, the repair changed the test harness only. Deterministic controls distinguish
timing-only changes from data/command changes and reject invalid timing types.
Broadening the comparison mask and bypassing type validation made both new
controls fail in a full-workspace all-feature no-fail-fast mutation run; restored
formatting, both Clippy modes, 1,181 all-feature and 1,097 default tests passed
(5 ignored, 21 suites each). No CLI production output or public schema changed;
that checkpoint required a subsequent hosted run. Later candidate CI evidence is
tracked in the release cut and does not follow from these historical totals.

K12 reference conclusions were checked against
[Media1 v24.12 §4.1](https://www.onvif.org/specs/2412/ONVIF-Media-Service-Spec-v2412.pdf)
and [Media2 v26.06 §4.1](https://www.onvif.org/specs/2606/ONVIF-Media2-Service-Spec-v2606.pdf)
on 2026-09-10. No schema tables or copies are included here. These references do
not constitute an external hash-pinned schema acceptance run.

Initial checkpoint results: K12's comment is corrected; the fixed-profile Add/Remove
control passes in both services. `tests/mock_fidelity_known_gaps.rs` reproduces
K13 collision in both services, K14 failed-delete notification in both services,
K15 Name-as-markup in both profile renderers, and K16 partial Media2 binding after
a late invalid configuration token. At that checkpoint K13's concurrent race and
K16's other selector/create/name semantics were unverified. All four gap assertions were
perturbed and failed at the intended payload/state assertions, then restored.
The passing baseline is deliberately a record of defects, not four fixes.

K16's binding subcase now uses one locked validation/commit across all requested
slots; the old synthesized XML path has been removed. The original implementation
failed the replacement full-state regression. New in-process/HTTP controls cover
late unknown, wrong-family and empty tokens, complete success visible in both
Media views, fixed-profile changes, repeated removals and one callback observing
both committed slots. Missing mandatory values are checked before state lookup;
this changes error precedence for requests containing multiple distinct errors.
PA1 subsequently adds create/name/All/conflict semantics within its stated model;
this remains short of full binding conformance acceptance.

K13 now has a corrected both-service collision regression and private helper
controls for the counter boundary, duplicate full-state/hook preservation and
concurrent generated/explicit allocations. The duplicate check and insertion
share the write lock; only a Created outcome notifies. The persisted u32 field
remains compatible as a wrapping search hint. That allocation-only repair did not
enforce advertised capacity or repair parsing, rendering, initial bindings or replay;
subsequent P2/PA1 and committed-effect slices address selected parts separately.

Subsequent K14 repair replaces that known-gap expectation with
`rejected_delete_preserves_state_and_hook_but_success_notifies`. The original
implementation failed the refusal control; suppressing all notifications then
failed the successful-delete count in a full all-feature no-fail-fast run.
Restored behavior keeps the public `modify_returning` notification contract.
This conditional notification helper does not implement rollback or change the
callback lock/reentrancy policy at that checkpoint. The subsequent
[state hook snapshot work](mock-fidelity-pipeline-preflight.md#state-hook-snapshot-work)
repairs the selected lock/snapshot defects; other W18/W19 boundaries remain open.

## Reproduction and handoff

```powershell
rtk powershell -NoProfile -File docs/active/check-mock-fidelity-inventory.ps1 -SelfTest
rtk rg -n 'const ACTION|\.call\(' src/client src/session.rs
rtk rg -n 'extract_tag|extract_all_tags|extract_attr|required_text|XmlNode::parse' src/mock
```

The checker now verifies both this source index and the operation ledger.
Its extra controls cover changed/missing/duplicate entries, unsupported Action
expressions, unknown Action families and extra URI segments; reader controls
distinguish the scanner's before/inside-top-level-test-module scopes and preserve
occurrence counts. The `production` label is a source-position convention, not
a compiled-code or behavior classification.

The initial handoff called for K13–K16 reproduction and W01/W02 readiness.
Those reproductions and selected repairs are now recorded above; do not repeat
them as undiscovered gaps. Remaining programme work is the unaccepted field and
transitive paths; current release sequencing follows R01–R08 in the release cut.
This source index itself does not enforce runtime Action acceptance.

Historical verification at the initial checkpoint (Windows, isolated `target/mock-fidelity-build`):
formatting and both workspace/all-target Clippy configurations passed;
workspace all-features tests: 1,146 passed, 4 ignored; workspace default tests:
1,066 passed, 4 ignored. Totals include the four deliberately passing known-gap
reproductions, not four corrected invariants. The checker passed its original
ten and additional six rejection controls; 264 local links/anchors across ten
planning documents resolved. No external schema gate, other native OS run,
real-camera command, publication, merge or installed-binary update occurred.

Programme handoff: W00 DONE for literal source reconciliation; W01 IN-PROGRESS
and W02 PARTIAL. The initial 13 cards and K13–K16 reproductions have subsequent
bounded repairs; remaining contract/design work stays in the programme backlog,
not an automatic prerequisite to the selected 0.17 cut.

RS1 (2026-09-22): [four scoped read selectors](../done/mock-fidelity-read-selectors.md) are complete as a bounded W04 batch across Media/PTZ/Recording. Shared rendering now preserves escaped values and OSD structure; the selected corpus expands to 170 instances / 50 operations and passes local strict Xerces. Full operation, lifecycle, fault and capability coverage remains open.

OS1 (2026-09-23): [bounded OSD CRUD](../done/mock-fidelity-osd-crud.md) adds scoped candidates, atomic per-source quotas, binding refusal and commit-only persistence/replay. Client coordinate/color/persistence XML and quota parsing are corrected. Selected external corpus: 198 instances / 56 operations. Background color, temporary text and arbitrary write extensions refuse explicitly; URI/source-mode and wider W10 work remain open.

EP2 (2026-09-23): [bounded pull-point lifecycle](../done/mock-fidelity-event-lifecycle.md) delivers independent endpoints/filters/queues, atomic allocation, expiry/renew/unsubscribe and preserved public RequestCtx construction. External corpus: 216 XML instances / 59 Actions. Push, property synchronization, complete topic grammar and normative WSNT Fault detail remain separate W15 work.
