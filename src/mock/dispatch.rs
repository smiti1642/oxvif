use crate::mock::effect::Effect;
use crate::mock::helpers::{resp_empty, resp_soap_fault};
use crate::mock::services::{
    analytics, device, events, imaging, media, media2, osd, ptz, recording,
};
use crate::mock::state::SharedState;
use crate::scoped_rpc::MEDIA2;

const MEDIA1: &str = "http://www.onvif.org/ver10/media/wsdl";

#[cfg(any(feature = "metamorph", test))]
pub fn dispatch(action: &str, base: &str, state: &SharedState, body: &str) -> String {
    respond_with_effect(action, base, state, body, &Default::default()).0
}

pub(crate) fn respond_with_effect(
    action: &str,
    base: &str,
    state: &SharedState,
    body: &str,
    policy: &crate::mock::policy::AckOnlyPolicy,
) -> (String, Option<Effect>) {
    respond_at_with_effect(action, base, state, body, policy, None)
}

pub(crate) fn respond_at_with_effect(
    action: &str,
    base: &str,
    state: &SharedState,
    body: &str,
    policy: &crate::mock::policy::AckOnlyPolicy,
    endpoint: Option<&str>,
) -> (String, Option<Effect>) {
    let mut effect = None;
    let Some(route) = Route::resolve(action) else {
        return (unhandled(action), None);
    };
    let request = match crate::mock::request::Request::parse(body) {
        Ok(request) => request,
        Err(error) => return (error.to_fault(), None),
    };
    let operation = match request.operation(route.namespace, route.body_name) {
        Ok(operation) => operation,
        Err(error) => return (error.to_fault(), None),
    };
    let op = route.operation;
    if let Some(refusal) = policy.refusal(action) {
        return (refusal, None);
    }
    let response = match route.service {
        Service::Device => dispatch_device(op, base, state, body),
        Service::DeviceIo => dispatch_device_io(op, state),
        Service::Media => dispatch_media(op, base, state, body, operation, &mut effect),
        Service::Media2 => dispatch_media2(op, base, state, body, operation, &mut effect),
        Service::Ptz => dispatch_ptz(op, state, body, operation),
        Service::Imaging => dispatch_imaging(op, state, body),
        Service::Events => dispatch_events(op, base, state, operation, endpoint, policy),
        Service::Recording => dispatch_recording(op, state, body, operation),
        Service::Search => dispatch_search(op, state, operation, policy),
        Service::Replay => dispatch_replay(op, state, body),
        Service::Analytics => dispatch_analytics(op, operation),
    };

    let xml = response.unwrap_or_else(|| unhandled(action));
    (xml, effect)
}

fn unhandled(action: &str) -> String {
    eprintln!("  [WARN] unhandled action: {action}");
    resp_soap_fault("s:Receiver", &format!("Not implemented: {action}"))
}

enum Service {
    Device,
    DeviceIo,
    Media,
    Media2,
    Ptz,
    Imaging,
    Events,
    Recording,
    Search,
    Replay,
    Analytics,
}

/// One source-derived routing identity, shared by body checking and dispatch.
struct Route<'a> {
    service: Service,
    namespace: &'a str,
    operation: &'a str,
    body_name: &'a str,
}

impl<'a> Route<'a> {
    fn resolve(action: &'a str) -> Option<Self> {
        let (path, operation) = action.rsplit_once('/')?;
        if operation.is_empty() || !operation.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return None;
        }
        let (service, namespace, body_name) = match path {
            "http://www.onvif.org/ver10/device/wsdl" => (Service::Device, path, operation),
            "http://www.onvif.org/ver10/deviceio/wsdl" => (
                Service::DeviceIo,
                "http://www.onvif.org/ver10/deviceIO/wsdl",
                operation,
            ),
            "http://www.onvif.org/ver10/media/wsdl" => (Service::Media, path, operation),
            "http://www.onvif.org/ver20/media/wsdl" => (Service::Media2, path, operation),
            "http://www.onvif.org/ver20/ptz/wsdl" => (Service::Ptz, path, operation),
            "http://www.onvif.org/ver20/imaging/wsdl" => (Service::Imaging, path, operation),
            "http://www.onvif.org/ver10/recording/wsdl" => (Service::Recording, path, operation),
            "http://www.onvif.org/ver10/search/wsdl" => (Service::Search, path, operation),
            "http://www.onvif.org/ver10/replay/wsdl" => (Service::Replay, path, operation),
            "http://www.onvif.org/ver20/analytics/wsdl" => (Service::Analytics, path, operation),
            "http://www.onvif.org/ver10/events/wsdl/EventPortType"
                if matches!(
                    operation,
                    "GetServiceCapabilitiesRequest"
                        | "GetEventPropertiesRequest"
                        | "CreatePullPointSubscriptionRequest"
                ) =>
            {
                (
                    Service::Events,
                    "http://www.onvif.org/ver10/events/wsdl",
                    operation.strip_suffix("Request")?,
                )
            }
            "http://www.onvif.org/ver10/events/wsdl/PullPointSubscription"
                if matches!(
                    operation,
                    "PullMessagesRequest" | "SetSynchronizationPointRequest" | "SeekRequest"
                ) =>
            {
                (
                    Service::Events,
                    "http://www.onvif.org/ver10/events/wsdl",
                    operation.strip_suffix("Request")?,
                )
            }
            "http://docs.oasis-open.org/wsn/bw-2/SubscriptionManager"
                if matches!(operation, "RenewRequest" | "UnsubscribeRequest") =>
            {
                (
                    Service::Events,
                    "http://docs.oasis-open.org/wsn/b-2",
                    operation.strip_suffix("Request")?,
                )
            }
            "http://docs.oasis-open.org/wsn/bw-2/NotificationProducer"
                if operation == "SubscribeRequest" =>
            {
                (
                    Service::Events,
                    "http://docs.oasis-open.org/wsn/b-2",
                    "Subscribe",
                )
            }
            _ => return None,
        };
        Some(Self {
            service,
            namespace,
            operation,
            body_name,
        })
    }
}

fn dispatch_device(op: &str, base: &str, state: &SharedState, body: &str) -> Option<String> {
    Some(match op {
        "GetServiceCapabilities" => device::resp_service_capabilities(),
        "GetSystemDateAndTime" => device::resp_system_date_and_time(state),
        "SetSystemDateAndTime" => device::handle_set_system_date_and_time(state, body),
        "GetCapabilities" => device::resp_capabilities(base),
        "GetServices" => device::resp_services(base),
        "GetDeviceInformation" => device::resp_device_info(state),
        "GetHostname" => device::resp_hostname(state),
        "SetHostname" => device::handle_set_hostname(state, body),
        "GetNTP" => device::resp_ntp(state),
        "SetNTP" => device::handle_set_ntp(state, body),
        "GetDNS" => device::resp_dns(state),
        "SetDNS" => device::handle_set_dns(state, body),
        "GetScopes" => device::resp_scopes(state),
        "SetScopes" => device::handle_set_scopes(state, body),
        "GetUsers" => device::resp_users(state),
        "CreateUsers" => device::handle_create_users(state, body),
        "DeleteUsers" => device::handle_delete_users(state, body),
        "SetUser" => device::handle_set_user(state, body),
        "GetNetworkInterfaces" => device::resp_network_interfaces(state),
        "SetNetworkInterfaces" => device::handle_set_network_interfaces(state, body),
        "GetNetworkProtocols" => device::resp_network_protocols(state),
        "SetNetworkProtocols" => device::handle_set_network_protocols(state, body),
        "GetNetworkDefaultGateway" => device::resp_network_default_gateway(state),
        "SetNetworkDefaultGateway" => device::handle_set_network_default_gateway(state, body),
        "SendAuxiliaryCommand" => device::resp_send_auxiliary_command(),
        "GetSystemLog" => device::resp_system_log(),
        "GetRelayOutputs" => device::resp_relay_outputs(state),
        "SetRelayOutputState" => device::handle_set_relay_output_state(state, body),
        "SetRelayOutputSettings" => device::handle_set_relay_output_settings(state, body),
        "SetSystemFactoryDefault" => resp_empty("tds", "SetSystemFactoryDefaultResponse"),
        "GetStorageConfigurations" => device::resp_storage_configurations(state),
        "SetStorageConfiguration" => device::handle_set_storage_configuration(state, body),
        "GetSystemUris" => device::resp_system_uris(base),
        "StartFirmwareUpgrade" => device::resp_start_firmware_upgrade(base),
        "StartSystemRestore" => device::resp_start_system_restore(base),
        "GetDiscoveryMode" => device::resp_discovery_mode(state),
        "SetDiscoveryMode" => device::handle_set_discovery_mode(state, body),
        "SystemReboot" => device::resp_system_reboot(),
        _ => return None,
    })
}

/// DeviceIO — a separate service and a separate endpoint, sharing one
/// `DeviceState` with the device service the way Media1 and Media2 do.
///
/// The client only reaches one operation here. The relay-output operations
/// DeviceIO *also* binds are answered by [`dispatch_device`] instead, which is
/// correct rather than a shortcut: `deviceio.wsdl` types their messages with
/// the `tds:` elements, so the device service is a conformant place to answer
/// them and is where oxvif addresses them.
fn dispatch_device_io(op: &str, state: &SharedState) -> Option<String> {
    Some(match op {
        "GetDigitalInputs" => device::resp_digital_inputs(state),
        _ => return None,
    })
}

fn dispatch_media(
    op: &str,
    base: &str,
    state: &SharedState,
    body: &str,
    operation: &crate::mock::request::Node,
    effect: &mut Option<Effect>,
) -> Option<String> {
    Some(match op {
        "GetServiceCapabilities" => media::resp_service_capabilities(),
        "GetProfiles" => media::resp_profiles(state),
        "GetProfile" => media::resp_profile(state, operation),
        "CreateProfile" => media::handle_create_profile(state, operation, effect),
        "DeleteProfile" => media::handle_delete_profile(state, operation, effect),
        "GetStreamUri" => media::resp_stream_uri(state, operation),
        "GetSnapshotUri" => media::resp_snapshot_uri(base),
        "SetSynchronizationPoint" => {
            media::handle_set_synchronization_point(state, operation, false)
        }
        "GetVideoSources" => media::resp_video_sources(state, operation),
        "GetVideoSourceConfigurations" => media::resp_video_source_configurations(state, operation),
        "GetVideoSourceConfiguration" => media::resp_video_source_configuration(state, operation),
        "SetVideoSourceConfiguration" => {
            media::handle_set_video_source_configuration(state, operation, effect)
        }
        "GetVideoSourceConfigurationOptions" => {
            media::resp_video_source_configuration_options(state, operation)
        }
        "GetVideoEncoderConfigurations" => {
            media::resp_video_encoder_configurations(state, operation)
        }
        "GetVideoEncoderConfiguration" => media::resp_video_encoder_configuration(state, operation),
        "GetCompatibleVideoEncoderConfigurations" => {
            media::resp_compatible_video_encoder_configurations(state, operation)
        }
        // Was `resp_empty` — success with no write, while the Media2 arm below
        // wrote state. One catalogue, so both must write.
        "SetVideoEncoderConfiguration" => {
            media::handle_set_video_encoder_configuration(state, operation, effect)
        }
        "GetVideoEncoderConfigurationOptions" => {
            media::resp_video_encoder_configuration_options(state, operation)
        }
        // All four were `resp_empty`, which meant a profile could not be
        // assembled on the mock at all — create one, add an encoder, read it
        // back, still empty. Audit §3 items 1.4–1.6.
        "AddVideoEncoderConfiguration" => {
            media::handle_add_video_encoder_configuration(state, body, operation, effect)
        }
        "RemoveVideoEncoderConfiguration" => {
            media::handle_remove_video_encoder_configuration(state, operation, effect)
        }
        "AddVideoSourceConfiguration" => {
            media::handle_add_video_source_configuration(state, body, operation, effect)
        }
        "RemoveVideoSourceConfiguration" => {
            media::handle_remove_video_source_configuration(state, operation, effect)
        }
        "GetAudioSources" => media::resp_audio_sources(state, operation),
        "GetAudioSourceConfigurations" => media::resp_audio_source_configurations(state, operation),
        "GetAudioSourceConfiguration" => media::resp_audio_configuration(state, operation, op),
        "GetCompatibleAudioSourceConfigurations" => {
            media::resp_audio_configuration(state, operation, op)
        }
        "GetAudioOutputConfiguration" => media::resp_audio_configuration(state, operation, op),
        "GetAudioOutputConfigurations" => media::resp_audio_configuration(state, operation, op),
        "GetCompatibleAudioOutputConfigurations" => {
            media::resp_audio_configuration(state, operation, op)
        }
        "GetAudioDecoderConfiguration" => media::resp_audio_configuration(state, operation, op),
        "GetAudioDecoderConfigurations" => media::resp_audio_configuration(state, operation, op),
        "GetCompatibleAudioDecoderConfigurations" => {
            media::resp_audio_configuration(state, operation, op)
        }
        "GetAudioSourceConfigurationOptions" => {
            media::resp_audio_configuration_options(state, operation, op)
        }
        "GetAudioOutputConfigurationOptions" => {
            media::resp_audio_configuration_options(state, operation, op)
        }
        "GetAudioDecoderConfigurationOptions" => {
            media::resp_audio_configuration_options(state, operation, op)
        }
        "SetAudioSourceConfiguration" => {
            media::handle_set_audio_configuration(state, operation, op)
        }
        "SetAudioOutputConfiguration" => {
            media::handle_set_audio_configuration(state, operation, op)
        }
        "SetAudioDecoderConfiguration" => {
            media::handle_set_audio_configuration(state, operation, op)
        }
        "GetAudioEncoderConfiguration" => media::resp_audio_encoder_configuration(state, operation),
        "GetAudioEncoderConfigurations" => {
            media::resp_audio_encoder_configurations(state, operation)
        }
        "SetAudioEncoderConfiguration" => {
            media::handle_set_audio_encoder_configuration(state, operation, effect)
        }
        "GetAudioEncoderConfigurationOptions" => {
            media::resp_audio_encoder_configuration_options(state, operation)
        }
        "GetOSD" => media::resp_osd(state, operation),
        "GetOSDs" => osd::list(state, MEDIA1, operation),
        "SetOSD" => osd::set(state, MEDIA1, operation, effect),
        "CreateOSD" => osd::create(state, MEDIA1, operation, effect),
        "DeleteOSD" => osd::delete(state, MEDIA1, operation, effect),
        "GetOSDOptions" => osd::options(state, MEDIA1, operation),
        _ => return None,
    })
}

fn dispatch_media2(
    op: &str,
    base: &str,
    state: &SharedState,
    body: &str,
    operation: &crate::mock::request::Node,
    effect: &mut Option<Effect>,
) -> Option<String> {
    Some(match op {
        "GetServiceCapabilities" => media2::resp_service_capabilities_media2(),
        // All three read and write the *shared* profile list. Until 0.15 they
        // were a string literal, a literal token, and an unconditional empty
        // success respectively — so Media1 and Media2 answered differently for
        // one device and never converged.
        "GetProfiles" => media2::resp_profiles_media2(state, operation),
        "GetOSDs" => osd::list(state, MEDIA2, operation),
        "SetOSD" => osd::set(state, MEDIA2, operation, effect),
        "CreateOSD" => osd::create(state, MEDIA2, operation, effect),
        "DeleteOSD" => osd::delete(state, MEDIA2, operation, effect),
        "GetOSDOptions" => osd::options(state, MEDIA2, operation),
        "GetMasks" | "GetMaskOptions" | "CreateMask" | "SetMask" | "DeleteMask" => {
            crate::mock::services::masks::handle(op, state, body, operation, effect)
        }
        "CreateProfile" => media2::handle_create_profile_media2(state, operation, effect),
        "DeleteProfile" => media2::handle_delete_profile_media2(state, operation, effect),
        // Media2's generic binding covers all five modeled profile slots;
        // Media1 exposes video source/encoder through four separate Actions.
        "AddConfiguration" => {
            media2::handle_add_configuration_media2(state, body, operation, effect)
        }
        "RemoveConfiguration" => {
            media2::handle_remove_configuration_media2(state, body, operation, effect)
        }
        "GetStreamUri" => media2::resp_stream_uri_media2(state, operation),
        "GetSnapshotUri" => media2::resp_snapshot_uri_media2(base),
        "SetSynchronizationPoint" => {
            media::handle_set_synchronization_point(state, operation, true)
        }
        "GetVideoSourceConfigurations" => {
            media2::resp_video_source_configurations_media2(state, operation)
        }
        "SetVideoSourceConfiguration" => {
            media2::handle_set_video_source_configuration_media2(state, operation, effect)
        }
        "GetVideoSourceConfigurationOptions" => {
            media2::resp_video_source_configuration_options_media2(state, operation)
        }
        "GetVideoEncoderConfigurations" => {
            media2::resp_video_encoder_configurations(state, operation)
        }
        "SetVideoEncoderConfiguration" => {
            media2::handle_set_video_encoder_configuration(state, operation, effect)
        }
        "GetVideoEncoderConfigurationOptions" => {
            media2::resp_video_encoder_configuration_options_media2(state, operation)
        }
        "GetVideoEncoderInstances" => media2::resp_video_encoder_instances(state, operation),
        "GetMetadataConfigurations" => media2::resp_metadata_configurations(state, operation),
        "SetMetadataConfiguration" => {
            media2::handle_set_metadata_configuration(state, operation, effect)
        }
        "GetMetadataConfigurationOptions" => {
            media2::resp_metadata_configuration_options(state, operation)
        }
        "GetAudioSourceConfigurations" => {
            media2::resp_audio_source_configurations_media2(state, operation)
        }
        "GetAudioEncoderConfigurations" => {
            media2::resp_audio_encoder_configurations_media2(state, operation)
        }
        "GetAudioEncoderConfigurationOptions" => {
            media2::resp_audio_encoder_configuration_options_media2(state, operation)
        }
        "SetAudioEncoderConfiguration" => {
            media2::handle_set_audio_encoder_configuration_media2(state, operation, effect)
        }
        "GetAudioOutputConfigurations" => {
            media2::resp_audio_output_configurations(state, operation)
        }
        "GetAudioDecoderConfigurations" => {
            media2::resp_audio_decoder_configurations(state, operation)
        }
        "GetAudioSourceConfigurationOptions" => {
            media2::resp_audio_configuration_options_media2(state, operation, op)
        }
        "GetAudioOutputConfigurationOptions" => {
            media2::resp_audio_configuration_options_media2(state, operation, op)
        }
        "GetAudioDecoderConfigurationOptions" => {
            media2::resp_audio_configuration_options_media2(state, operation, op)
        }
        "SetAudioSourceConfiguration" => {
            media2::handle_set_audio_configuration_media2(state, operation, op)
        }
        "SetAudioOutputConfiguration" => {
            media2::handle_set_audio_configuration_media2(state, operation, op)
        }
        "SetAudioDecoderConfiguration" => {
            media2::handle_set_audio_configuration_media2(state, operation, op)
        }
        "GetVideoSourceModes" => media2::resp_video_source_modes(),
        "SetVideoSourceMode" => media2::resp_set_video_source_mode(),
        _ => return None,
    })
}

fn dispatch_ptz(
    op: &str,
    state: &SharedState,
    body: &str,
    operation: &crate::mock::request::Node,
) -> Option<String> {
    Some(match op {
        "GetServiceCapabilities" => ptz::resp_ptz_service_capabilities(),
        // Profile-addressed handlers use the already parsed operation for
        // identity. Other fields retain their separately tracked legacy readers.
        // Before 0.15 these handlers could not distinguish heads (audit §4.1).
        "GetStatus" => ptz::resp_ptz_status(state, operation),
        "GetPresets" => ptz::resp_ptz_presets(state, operation),
        "SetPreset" => ptz::handle_ptz_set_preset(state, body, operation),
        "RemovePreset" => ptz::handle_ptz_remove_preset(state, body, operation),
        "GotoPreset" => ptz::handle_ptz_goto_preset(state, body, operation),
        "AbsoluteMove" => ptz::handle_ptz_absolute_move(state, body, operation),
        "RelativeMove" => ptz::handle_ptz_relative_move(state, body, operation),
        "ContinuousMove" => ptz::handle_ptz_continuous_move(state, body, operation),
        "Stop" => ptz::handle_ptz_stop(state, operation),
        "GotoHomePosition" => ptz::handle_ptz_goto_home_position(state, operation),
        "SetHomePosition" => ptz::handle_ptz_set_home_position(state, operation),
        "GetNodes" => ptz::resp_ptz_nodes(state),
        "GetNode" => ptz::resp_ptz_node(state, operation),
        "GetConfigurations" => ptz::resp_ptz_configurations(state),
        "GetCompatibleConfigurations" => ptz::resp_ptz_compatible_configurations(state, operation),
        "GetConfiguration" => ptz::resp_ptz_configuration(state, operation),
        "SetConfiguration" => ptz::handle_ptz_set_configuration(state, body),
        "GetConfigurationOptions" => ptz::resp_ptz_configuration_options(state, body),
        "GetPresetTours" => ptz::resp_ptz_preset_tours(state, operation),
        "GetPresetTour" => ptz::resp_ptz_preset_tour(state, body, operation),
        "GetPresetTourOptions" => ptz::resp_ptz_preset_tour_options(state, operation),
        "CreatePresetTour" => ptz::handle_ptz_create_preset_tour(state, operation),
        "ModifyPresetTour" => ptz::handle_ptz_modify_preset_tour(state, body, operation),
        "OperatePresetTour" => ptz::handle_ptz_operate_preset_tour(state, body, operation),
        "RemovePresetTour" => ptz::handle_ptz_remove_preset_tour(state, body, operation),
        "SendAuxiliaryCommand" => ptz::handle_ptz_send_auxiliary_command(body),
        _ => return None,
    })
}

fn dispatch_imaging(op: &str, state: &SharedState, body: &str) -> Option<String> {
    Some(match op {
        "GetServiceCapabilities" => imaging::resp_imaging_service_capabilities(),
        "GetImagingSettings" => imaging::resp_imaging_settings(state, body),
        "SetImagingSettings" => imaging::handle_set_imaging_settings(state, body),
        "GetOptions" => imaging::resp_imaging_options(state, body),
        "GetStatus" => imaging::resp_imaging_status(state, body),
        "GetMoveOptions" => imaging::resp_imaging_move_options(state, body),
        "Move" => imaging::handle_imaging_move(state, body),
        "Stop" => imaging::handle_imaging_stop(state, body),
        _ => return None,
    })
}

fn dispatch_events(
    op: &str,
    base: &str,
    state: &SharedState,
    operation: &crate::mock::request::Node,
    endpoint: Option<&str>,
    policy: &crate::mock::policy::AckOnlyPolicy,
) -> Option<String> {
    Some(match op {
        "GetServiceCapabilitiesRequest" => events::resp_event_service_capabilities(),
        "GetEventPropertiesRequest" => events::resp_event_properties(),
        "CreatePullPointSubscriptionRequest" => events::lifecycle::create(base, state, operation),
        "PullMessagesRequest" => events::lifecycle::pull(base, state, operation, endpoint),
        "SubscribeRequest" => events::resp_subscribe(base),
        "RenewRequest" => events::lifecycle::renew(base, state, operation, endpoint, policy),
        "UnsubscribeRequest" => {
            events::lifecycle::unsubscribe(base, state, operation, endpoint, policy)
        }
        "SetSynchronizationPointRequest" => resp_empty("tev", "SetSynchronizationPointResponse"),
        "SeekRequest" => resp_empty("tev", "SeekResponse"),
        _ => return None,
    })
}

// Recording, Search and Replay are three separate ONVIF services that happen to
// share `src/mock/services/recording.rs`. They must NOT share a dispatcher:
// `op` is the last path segment of the action URI, so all three define a
// distinct `GetServiceCapabilities` that arrives here as the same string. Until
// 0.15 they were one match block, which is exactly why that operation could not
// be added for any of them.
// Every arm below was a static fixture until 0.15: `CreateRecording` answered
// `Rec_new` and `GetRecordings` never listed it, `DeleteRecording` removed
// nothing, and `GetRecordingJobState` gave the same answer for every job token.
// Audit §4.2 — the same shape as the reported Media2 `CreateProfile` bug, in a
// different service.
fn dispatch_recording(
    op: &str,
    state: &SharedState,
    body: &str,
    operation: &crate::mock::request::Node,
) -> Option<String> {
    Some(match op {
        "GetServiceCapabilities" => recording::resp_recording_service_capabilities(),
        "GetRecordings" => recording::resp_recordings(state),
        "CreateRecording" => recording::handle_create_recording(state, body),
        "DeleteRecording" => recording::handle_delete_recording(state, body),
        "CreateTrack" => recording::handle_create_track(state, body),
        "DeleteTrack" => recording::handle_delete_track(state, body),
        "GetRecordingJobs" => recording::resp_recording_jobs(state),
        "CreateRecordingJob" => recording::handle_create_recording_job(state, body),
        "SetRecordingJobMode" => recording::handle_set_recording_job_mode(state, body),
        "DeleteRecordingJob" => recording::handle_delete_recording_job(state, body),
        "GetRecordingJobState" => recording::resp_recording_job_state(state, operation),
        "ExportRecordedData" | "GetExportRecordedDataState" | "StopExportRecordedData" => {
            recording::export::handle(op, state, operation)
        }
        _ => return None,
    })
}

fn dispatch_search(
    op: &str,
    state: &SharedState,
    operation: &crate::mock::request::Node,
    policy: &crate::mock::policy::AckOnlyPolicy,
) -> Option<String> {
    Some(match op {
        "GetServiceCapabilities" => recording::resp_search_service_capabilities(),
        "FindRecordings"
        | "GetRecordingSearchResults"
        | "FindEvents"
        | "GetEventSearchResults"
        | "GetSearchState"
        | "EndSearch"
        | "GetRecordingSummary"
        | "GetRecordingInformation"
        | "GetMediaAttributes" => recording::search::handle(op, state, operation, policy),
        _ => return None,
    })
}

fn dispatch_replay(op: &str, state: &SharedState, body: &str) -> Option<String> {
    Some(match op {
        "GetServiceCapabilities" => recording::resp_replay_service_capabilities(),
        "GetReplayUri" => recording::resp_replay_uri(state, body),
        _ => return None,
    })
}

fn dispatch_analytics(op: &str, operation: &crate::mock::request::Node) -> Option<String> {
    Some(match op {
        "GetServiceCapabilities" => analytics::resp_service_capabilities(),
        "GetRules" => analytics::handle(op, operation),
        "GetAnalyticsModules" => analytics::handle(op, operation),
        "GetSupportedRules" => analytics::handle(op, operation),
        "GetSupportedAnalyticsModules" => analytics::handle(op, operation),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::state::MockState;
    use std::collections::BTreeSet;

    /// Every service's `GetServiceCapabilities` action URI. The `op` segment is
    /// identical across all ten — that is the whole reason routing has to key
    /// on the namespace prefix and not on `op`.
    const CAPS: &[(&str, &str)] = &[
        (
            "device",
            "http://www.onvif.org/ver10/device/wsdl/GetServiceCapabilities",
        ),
        (
            "media",
            "http://www.onvif.org/ver10/media/wsdl/GetServiceCapabilities",
        ),
        (
            "media2",
            "http://www.onvif.org/ver20/media/wsdl/GetServiceCapabilities",
        ),
        (
            "ptz",
            "http://www.onvif.org/ver20/ptz/wsdl/GetServiceCapabilities",
        ),
        (
            "imaging",
            "http://www.onvif.org/ver20/imaging/wsdl/GetServiceCapabilities",
        ),
        // Events is the odd one out twice over: its action URI carries a
        // portType segment *and* a `Request` suffix, so `op` here is
        // `GetServiceCapabilitiesRequest`, not `GetServiceCapabilities`.
        (
            "events",
            "http://www.onvif.org/ver10/events/wsdl/EventPortType/GetServiceCapabilitiesRequest",
        ),
        (
            "recording",
            "http://www.onvif.org/ver10/recording/wsdl/GetServiceCapabilities",
        ),
        (
            "search",
            "http://www.onvif.org/ver10/search/wsdl/GetServiceCapabilities",
        ),
        (
            "replay",
            "http://www.onvif.org/ver10/replay/wsdl/GetServiceCapabilities",
        ),
        (
            "analytics",
            "http://www.onvif.org/ver20/analytics/wsdl/GetServiceCapabilities",
        ),
    ];

    fn call(action: &str) -> String {
        let state = MockState::new();
        dispatch(action, "http://mock", &state, &empty_operation(action))
    }

    // Source routing probes need an identified XML operation, not an empty
    // string that only exercises the shared malformed-request fault.
    fn empty_operation(action: &str) -> String {
        let route = Route::resolve(action).expect("source Action route");
        format!("<{} xmlns='{}'/>", route.body_name, route.namespace)
    }

    /// Every client service module, included at compile time. The test below
    /// reads the action URIs out of these rather than restating them, so the
    /// list cannot drift: a client method added without a mock handler fails
    /// here without anyone remembering to update anything.
    ///
    /// Include `src/session.rs` as well: its `get_osd_options` wrapper constructs
    /// a request directly. It currently repeats a client URI, but a future new
    /// Action at that seam must not be invisible to this sweep.
    ///
    /// The typed workflows outside `src/client/` that name full action URIs are
    /// here too; `every_action_naming_source_is_swept` fails when a source that
    /// names one is missing from this list.
    const CLIENT_SOURCES: &[(&str, &str)] = &[
        ("device", include_str!("../client/device.rs")),
        ("events", include_str!("../client/events.rs")),
        ("imaging", include_str!("../client/imaging.rs")),
        ("media", include_str!("../client/media.rs")),
        ("media2", include_str!("../client/media2.rs")),
        ("ptz", include_str!("../client/ptz.rs")),
        ("recording", include_str!("../client/recording.rs")),
        ("session", include_str!("../session.rs")),
        ("event_references", include_str!("../events.rs")),
        ("media_workflow", include_str!("../media_workflow.rs")),
        ("ptz_motion", include_str!("../ptz_motion.rs")),
    ];

    /// Actions a `CLIENT_SOURCES` file names that the mock does not route yet.
    /// Both directions are asserted: routing one turns the test red until it
    /// is removed from here.
    const UNROUTED_CLIENT_ACTIONS: &[&str] = &[];

    /// Extract every quoted ONVIF / OASIS URI from a Rust source.
    ///
    /// Anchored on the opening quote *plus* the scheme and host rather than
    /// splitting the file on `"`: the client modules are full of XML bodies
    /// containing `\"`, which throws off any quote-parity scheme. A URI never
    /// contains an escaped quote, so reading to the next `"` is exact.
    fn action_uris(src: &str) -> Vec<&str> {
        const STARTS: [&str; 2] = ["\"http://www.onvif.org/", "\"http://docs.oasis-open.org/"];
        let mut out = Vec::new();
        for start in STARTS {
            let mut rest = src;
            while let Some(i) = rest.find(start) {
                let after = &rest[i + 1..]; // past the opening quote
                let Some(end) = after.find('"') else { break };
                out.push(&after[..end]);
                rest = &after[end..];
            }
        }
        out
    }

    /// An action URI ends in an operation name under a WSDL or WS-BaseNotification
    /// binding path; a bare namespace does not. `…/wsdl`, `…/ConcreteSet\`, and
    /// value URIs such as `…/topicExpression/ConcreteSet` and
    /// `…/colorspace/YCbCr` are all rejected by this.
    fn is_action(uri: &str) -> bool {
        let tail = uri.rsplit('/').next().unwrap_or("");
        (uri.contains("/wsdl/") || uri.contains("/wsn/bw-2/"))
            && tail.starts_with(|c: char| c.is_ascii_uppercase())
            && tail.chars().all(|c| c.is_ascii_alphanumeric())
    }

    /// Clients that assemble the action at run time, so `action_uris` finds no
    /// literal to check: `ScopedService::call` joins a namespace and an
    /// operation name, and the referenced event commands build
    /// `…/PullPointSubscription/{op}Request`. Their actions are listed by hand
    /// in `DYNAMIC_ACTIONS`; `dynamic_actions_match_their_sources` keeps that
    /// list in step with these files.
    const DYNAMIC_SOURCES: &[(&str, &str)] = &[
        ("analytics.rs", include_str!("../analytics.rs")),
        (
            "audio_configuration.rs",
            include_str!("../audio_configuration.rs"),
        ),
        ("events.rs", include_str!("../events.rs")),
        ("overlays.rs", include_str!("../overlays.rs")),
        ("overlays/mask.rs", include_str!("../overlays/mask.rs")),
        ("overlays/osd.rs", include_str!("../overlays/osd.rs")),
        (
            "recording/export.rs",
            include_str!("../recording/export.rs"),
        ),
        (
            "recording/timeline.rs",
            include_str!("../recording/timeline.rs"),
        ),
    ];

    /// Whether the mock is expected to route a `DYNAMIC_ACTIONS` entry.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Routing {
        Routed,
        /// Sent by a client, not modelled by the mock yet. Asserted like
        /// `Routed`: wiring a handler up turns the test red until the row says
        /// `Routed`.
        ///
        /// **No row uses this today**: the last five, the Analytics reads,
        /// were routed after 0.18.0. Kept so a gap found later is declared
        /// here with both arms asserted, rather than left silent.
        #[allow(dead_code)]
        Unrouted,
    }
    use Routing::{Routed, Unrouted};

    const NS_ANALYTICS: &str = "http://www.onvif.org/ver20/analytics/wsdl";
    const NS_MEDIA1: &str = "http://www.onvif.org/ver10/media/wsdl";
    const NS_MEDIA2: &str = "http://www.onvif.org/ver20/media/wsdl";
    const NS_RECORDING: &str = "http://www.onvif.org/ver10/recording/wsdl";
    const NS_SEARCH: &str = "http://www.onvif.org/ver10/search/wsdl";
    const NS_PULL_POINT: &str = "http://www.onvif.org/ver10/events/wsdl/PullPointSubscription";

    /// Every action the `DYNAMIC_SOURCES` clients can send, as
    /// `(source, namespace, action tail, routing)`. `source` is the
    /// `DYNAMIC_SOURCES` key; `docs/active/check-mock-fidelity-inventory.ps1`
    /// reads this table as the run-time part of its client Action inventory.
    ///
    /// `dynamic_actions_match_their_sources` compares operation *names* per
    /// source. Which namespaces an operation is sent on (Media1, Media2 or both,
    /// per `MediaService` binding) is read from the client code by hand.
    #[rustfmt::skip]
    const DYNAMIC_ACTIONS: &[(&str, &str, &str, Routing)] = &[
        // analytics: the mock has no Analytics service at all.
        ("analytics.rs", NS_ANALYTICS, "GetServiceCapabilities", Routed),
        ("analytics.rs", NS_ANALYTICS, "GetRules", Routed),
        ("analytics.rs", NS_ANALYTICS, "GetAnalyticsModules", Routed),
        ("analytics.rs", NS_ANALYTICS, "GetSupportedRules", Routed),
        ("analytics.rs", NS_ANALYTICS, "GetSupportedAnalyticsModules", Routed),
        // audio_configuration on Media1: get, list, compatible list, options
        // and set for each family.
        ("audio_configuration.rs", NS_MEDIA1, "GetAudioSourceConfiguration", Routed),
        ("audio_configuration.rs", NS_MEDIA1, "GetAudioSourceConfigurations", Routed),
        ("audio_configuration.rs", NS_MEDIA1, "GetCompatibleAudioSourceConfigurations", Routed),
        ("audio_configuration.rs", NS_MEDIA1, "GetAudioSourceConfigurationOptions", Routed),
        ("audio_configuration.rs", NS_MEDIA1, "SetAudioSourceConfiguration", Routed),
        ("audio_configuration.rs", NS_MEDIA1, "GetAudioOutputConfiguration", Routed),
        ("audio_configuration.rs", NS_MEDIA1, "GetAudioOutputConfigurations", Routed),
        ("audio_configuration.rs", NS_MEDIA1, "GetCompatibleAudioOutputConfigurations", Routed),
        ("audio_configuration.rs", NS_MEDIA1, "GetAudioOutputConfigurationOptions", Routed),
        ("audio_configuration.rs", NS_MEDIA1, "SetAudioOutputConfiguration", Routed),
        ("audio_configuration.rs", NS_MEDIA1, "GetAudioDecoderConfiguration", Routed),
        ("audio_configuration.rs", NS_MEDIA1, "GetAudioDecoderConfigurations", Routed),
        ("audio_configuration.rs", NS_MEDIA1, "GetCompatibleAudioDecoderConfigurations", Routed),
        ("audio_configuration.rs", NS_MEDIA1, "GetAudioDecoderConfigurationOptions", Routed),
        ("audio_configuration.rs", NS_MEDIA1, "SetAudioDecoderConfiguration", Routed),
        // audio_configuration on Media2: get goes through the plural list,
        // and there is no compatible list.
        ("audio_configuration.rs", NS_MEDIA2, "GetAudioSourceConfigurations", Routed),
        ("audio_configuration.rs", NS_MEDIA2, "GetAudioSourceConfigurationOptions", Routed),
        ("audio_configuration.rs", NS_MEDIA2, "SetAudioSourceConfiguration", Routed),
        ("audio_configuration.rs", NS_MEDIA2, "GetAudioOutputConfigurations", Routed),
        ("audio_configuration.rs", NS_MEDIA2, "GetAudioOutputConfigurationOptions", Routed),
        ("audio_configuration.rs", NS_MEDIA2, "SetAudioOutputConfiguration", Routed),
        ("audio_configuration.rs", NS_MEDIA2, "GetAudioDecoderConfigurations", Routed),
        ("audio_configuration.rs", NS_MEDIA2, "GetAudioDecoderConfigurationOptions", Routed),
        ("audio_configuration.rs", NS_MEDIA2, "SetAudioDecoderConfiguration", Routed),
        // overlays: Media2 OSD and privacy masks.
        ("overlays.rs", NS_MEDIA2, "GetServiceCapabilities", Routed),
        ("overlays/osd.rs", NS_MEDIA2, "GetOSDs", Routed),
        ("overlays/osd.rs", NS_MEDIA2, "GetOSDOptions", Routed),
        ("overlays/osd.rs", NS_MEDIA2, "CreateOSD", Routed),
        ("overlays/osd.rs", NS_MEDIA2, "SetOSD", Routed),
        ("overlays/osd.rs", NS_MEDIA2, "DeleteOSD", Routed),
        ("overlays/mask.rs", NS_MEDIA2, "GetMasks", Routed),
        ("overlays/mask.rs", NS_MEDIA2, "GetMaskOptions", Routed),
        ("overlays/mask.rs", NS_MEDIA2, "CreateMask", Routed),
        ("overlays/mask.rs", NS_MEDIA2, "SetMask", Routed),
        ("overlays/mask.rs", NS_MEDIA2, "DeleteMask", Routed),
        // recording::export
        ("recording/export.rs", NS_RECORDING, "ExportRecordedData", Routed),
        ("recording/export.rs", NS_RECORDING, "StopExportRecordedData", Routed),
        ("recording/export.rs", NS_RECORDING, "GetExportRecordedDataState", Routed),
        // recording::timeline
        ("recording/timeline.rs", NS_SEARCH, "GetRecordingSummary", Routed),
        ("recording/timeline.rs", NS_SEARCH, "GetRecordingInformation", Routed),
        ("recording/timeline.rs", NS_SEARCH, "GetMediaAttributes", Routed),
        ("recording/timeline.rs", NS_SEARCH, "FindEvents", Routed),
        ("recording/timeline.rs", NS_SEARCH, "GetEventSearchResults", Routed),
        ("recording/timeline.rs", NS_SEARCH, "EndSearch", Routed),
        // events: commands addressed to a referenced pull point.
        ("events.rs", NS_PULL_POINT, "SeekRequest", Routed),
        ("events.rs", NS_PULL_POINT, "SetSynchronizationPointRequest", Routed),
    ];

    /// `src` without its test module and comment lines, so a scan sees only
    /// what the shipped code sends.
    fn shipped_code(src: &str) -> String {
        src.split("\n#[cfg(test)]")
            .next()
            .unwrap_or(src)
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Operation names a source sends at run time: every `"Op", "OpResponse"`
    /// pair, plus each `audio_operations!` family expanded through the macro's
    /// `concat!("Prefix", $family, "Suffix")` templates.
    fn dynamic_operations(src: &str) -> BTreeSet<String> {
        let src = shipped_code(src);
        let is_name = |name: &str| {
            name.starts_with(|c: char| c.is_ascii_uppercase())
                && name.chars().all(|c| c.is_ascii_alphanumeric())
        };
        let mut out = BTreeSet::new();
        for (end, _) in src.match_indices("Response\"") {
            let head = &src[..end];
            let Some(open) = head.rfind('"') else {
                continue;
            };
            let name = &head[open + 1..];
            let Some(before) = head[..open].trim_end().strip_suffix(',') else {
                continue;
            };
            if is_name(name) && before.trim_end().ends_with(&format!("\"{name}\"")) {
                out.insert(name.to_owned());
            }
        }
        let families: Vec<&str> = src
            .match_indices("audio_operations!(\"")
            .filter_map(|(i, m)| src[i + m.len()..].split_once('"').map(|(f, _)| f))
            .collect();
        for (i, m) in src.match_indices("concat!(\"") {
            let Some((prefix, rest)) = src[i + m.len()..].split_once("\", $family, \"") else {
                continue;
            };
            let Some((suffix, _)) = rest.split_once('"') else {
                continue;
            };
            if is_name(prefix) && is_name(suffix) && !suffix.ends_with("Response") {
                for family in &families {
                    out.insert(format!("{prefix}{family}{suffix}"));
                }
            }
        }
        out
    }

    /// The mock must answer **every** action `OnvifClient` is capable of
    /// sending. `CLAUDE.md` step 5a asks for a handler per new action, and until
    /// now nothing enforced it — a missing arm only showed up as a `[WARN]` on
    /// stderr of whichever test happened to call it, or not at all.
    ///
    /// Only routing is asserted, not the payload: an empty body makes several
    /// operations fault (the per-channel `Get…Options` now *require* a
    /// `ConfigurationToken`), and a fault means the action was routed and the
    /// handler had an opinion. The one thing that must never happen is falling
    /// through to `Not implemented` — except for the actions declared in
    /// `UNROUTED_CLIENT_ACTIONS`, which must.
    #[test]
    fn mock_handles_every_action_the_client_can_send() {
        let state = MockState::new();
        let mut checked = 0usize;
        let mut unhandled = Vec::new();
        let mut declared_seen = BTreeSet::new();

        for (service, src) in CLIENT_SOURCES {
            for uri in action_uris(src) {
                if !is_action(uri) {
                    continue;
                }
                checked += 1;
                let falls_through = dispatch(uri, "http://mock", &state, &empty_operation(uri))
                    .contains("Not implemented");
                if UNROUTED_CLIENT_ACTIONS.contains(&uri) {
                    declared_seen.insert(uri);
                    if !falls_through {
                        unhandled.push(format!(
                            "{service}: {uri} is routed now; remove it from \
                             UNROUTED_CLIENT_ACTIONS"
                        ));
                    }
                } else if falls_through {
                    unhandled.push(format!("{service}: {uri}"));
                }
            }
        }
        assert_eq!(
            declared_seen.len(),
            UNROUTED_CLIENT_ACTIONS.len(),
            "UNROUTED_CLIENT_ACTIONS names an action no client source sends"
        );

        // Guard on the guard: an extractor that finds nothing makes the
        // assertion below vacuously true. 157 actions at 0.15.0.
        assert!(
            checked >= 150,
            "extracted only {checked} action URIs from the client sources — \
             `action_uris` is broken, which would make this test pass for the \
             wrong reason"
        );
        assert!(
            unhandled.is_empty(),
            "the mock does not route {} action(s) the client can send:\n  {}",
            unhandled.len(),
            unhandled.join("\n  "),
        );
    }

    /// The run-time clients get the same routing check, against a declared
    /// expectation. 0.18.0 shipped 34 of their actions with no mock handler and
    /// no test noticed, because nothing scanned these files.
    #[test]
    fn dynamic_actions_are_routed_as_declared() {
        let state = MockState::new();
        let mut wrong = Vec::new();
        for &(_, namespace, tail, routing) in DYNAMIC_ACTIONS {
            let action = format!("{namespace}/{tail}");
            let body = Route::resolve(&action)
                .map(|_| empty_operation(&action))
                .unwrap_or_default();
            let falls_through =
                dispatch(&action, "http://mock", &state, &body).contains("Not implemented");
            match (routing, falls_through) {
                (Routed, true) => wrong.push(format!("{action} is not routed")),
                (Unrouted, false) => wrong.push(format!(
                    "{action} is routed now; mark its DYNAMIC_ACTIONS row Routed"
                )),
                _ => {}
            }
        }
        assert!(wrong.is_empty(), "\n  {}", wrong.join("\n  "));
    }

    /// `DYNAMIC_ACTIONS` names exactly the operations each source sends, so a new
    /// run-time operation cannot skip the routing check above.
    #[test]
    fn dynamic_actions_match_their_sources() {
        let mut wrong = Vec::new();
        for &(source, _, _, _) in DYNAMIC_ACTIONS {
            if !DYNAMIC_SOURCES.iter().any(|(name, _)| *name == source) {
                wrong.push(format!("row names unknown source {source}"));
            }
        }
        for (source, text) in DYNAMIC_SOURCES {
            let sent = dynamic_operations(text);
            let listed: BTreeSet<String> = DYNAMIC_ACTIONS
                .iter()
                .filter(|row| row.0 == *source)
                .map(|row| row.2.strip_suffix("Request").unwrap_or(row.2).to_owned())
                .collect();
            for name in sent.difference(&listed) {
                wrong.push(format!("{source} sends {name}; add it to DYNAMIC_ACTIONS"));
            }
            for name in listed.difference(&sent) {
                wrong.push(format!(
                    "DYNAMIC_ACTIONS lists {name} for {source}, which never sends it"
                ));
            }
        }
        assert!(wrong.is_empty(), "\n  {}", wrong.join("\n  "));
    }

    /// Every source outside the mock that names an action URI or a run-time
    /// operation must be in `CLIENT_SOURCES` or `DYNAMIC_SOURCES`, or the tests
    /// above cannot see it. `health`, `metamorph` and `fixtures.rs` are skipped:
    /// they wrap a transport and relay the caller's action rather than
    /// originating one.
    #[test]
    fn every_action_naming_source_is_swept() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut dirs = vec![root.clone()];
        let mut read = Vec::new();
        let mut missing = Vec::new();
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                let rel = path
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                if path.is_dir() {
                    if !matches!(rel.as_str(), "mock" | "tests" | "health" | "metamorph") {
                        dirs.push(path);
                    }
                    continue;
                }
                if path.extension().is_none_or(|ext| ext != "rs") || rel == "fixtures.rs" {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                let code = shipped_code(&text);
                let listed = |sources: &[(&str, &str)]| sources.iter().any(|(_, s)| *s == text);
                if action_uris(&code).into_iter().any(is_action) && !listed(CLIENT_SOURCES) {
                    missing.push(format!("{rel} names action URIs; add it to CLIENT_SOURCES"));
                }
                if !dynamic_operations(&text).is_empty() && !listed(DYNAMIC_SOURCES) {
                    missing.push(format!(
                        "{rel} sends run-time operations; add it to DYNAMIC_SOURCES and \
                         its actions to DYNAMIC_ACTIONS"
                    ));
                }
                read.push(text);
            }
        }
        for (name, src) in CLIENT_SOURCES.iter().chain(DYNAMIC_SOURCES) {
            assert!(
                read.iter().any(|text| text == src),
                "the walk never reached the {name} source; the sweep is not \
                 looking where the sources are"
            );
        }
        assert!(missing.is_empty(), "\n  {}", missing.join("\n  "));
    }

    #[test]
    fn action_aliases_never_reach_a_service_handler() {
        use crate::soap::{SoapError, find_response, parse_soap_body};
        let state = MockState::new();
        let before = serde_json::to_value(&*state.read()).unwrap();
        let actions: std::collections::BTreeSet<_> = CLIENT_SOURCES
            .iter()
            .flat_map(|(_, source)| action_uris(source))
            .filter(|uri| is_action(uri))
            .collect();
        assert!(actions.len() >= 150, "source sweep must not become vacuous");
        for action in actions {
            let (path, op) = action.rsplit_once('/').unwrap();
            for alias in [
                format!("{path}/alias-941/{op}"),
                format!("https://invalid.example/{action}"),
                action.replacen("http://", "https://", 1),
                format!("{action}?alias=941"),
                format!("{action}/"),
            ] {
                let (xml, effect) =
                    respond_with_effect(&alias, "http://mock", &state, "", &Default::default());
                assert_eq!(
                    find_response(&parse_soap_body(&xml).unwrap(), "unused").unwrap_err(),
                    SoapError::Fault {
                        code: "s:Receiver".into(),
                        reason: format!("Not implemented: {alias}"),
                        subcode: None,
                        detail: None,
                    },
                    "alias must not reach the handler for {action}"
                );
                assert_eq!(effect, None);
                assert_eq!(serde_json::to_value(&*state.read()).unwrap(), before);
            }
        }
    }

    /// Attribute names in the first start-tag of `xml`, in order.
    ///
    /// Deliberately crude — it only has to see the `<s:Envelope …>` tag, which
    /// is where every namespace declaration lives.
    fn envelope_attrs(xml: &str) -> Vec<&str> {
        let Some(start) = xml.find("<s:Envelope") else {
            return Vec::new();
        };
        let rest = &xml[start..];
        let Some(end) = rest.find('>') else {
            return Vec::new();
        };
        rest[..end]
            .split_whitespace()
            .filter_map(|tok| tok.split('=').next())
            .filter(|t| t.contains(':') || t.starts_with("xmlns"))
            .collect()
    }

    /// **No response may declare the same attribute twice.**
    ///
    /// XML 1.0 §3.1 forbids a repeated attribute name in a start-tag, so a
    /// duplicate makes the whole document not well-formed and a strict parser
    /// rejects it outright — which is what an external ONVIF client is, and
    /// how the Media2 profile bug reached this project in the first place.
    ///
    /// Two handlers passed `xmlns:tt` as their `extra_ns` when
    /// [`soap`](crate::mock::helpers::soap) already emits it, so
    /// `GetStorageConfigurations` and `GetSystemUris` shipped
    /// `<s:Envelope … xmlns:tt="…" … xmlns:tt="…">`. **Nothing failed**:
    /// quick-xml takes the first declaration and moves on, so oxvif's own
    /// parser — and therefore every test in this crate — was blind to it.
    /// Found by feeding a captured response to Python's `minidom`, which
    /// refuses it.
    #[test]
    fn no_response_declares_an_attribute_twice() {
        let state = MockState::new();
        let mut checked = 0usize;
        let mut dupes = Vec::new();

        for (service, src) in CLIENT_SOURCES {
            for uri in action_uris(src) {
                if !is_action(uri) {
                    continue;
                }
                checked += 1;
                let out = dispatch(uri, "http://mock", &state, &empty_operation(uri));
                let attrs = envelope_attrs(&out);
                for (i, a) in attrs.iter().enumerate() {
                    if attrs[..i].contains(a) {
                        dupes.push(format!("{service}: {uri} declares {a} twice"));
                        break;
                    }
                }
            }
        }

        assert!(
            checked >= 150,
            "extracted only {checked} action URIs — the sweep is broken, which \
             would make this test pass for the wrong reason"
        );
        assert!(
            dupes.is_empty(),
            "{} response(s) are not well-formed XML:\n  {}",
            dupes.len(),
            dupes.join("\n  "),
        );
    }

    /// **Every element prefix a response uses must be declared on the envelope.**
    ///
    /// An undeclared prefix is a namespace-well-formedness error: a conforming
    /// parser rejects the document. `find_response` matches on *local* name and
    /// quick-xml does not enforce prefix binding, so every test in this crate
    /// was blind to it — but an external ONVIF client resolves prefixes and
    /// sees a hard parse error.
    ///
    /// [`resp_empty`](crate::mock::helpers::resp_empty) emitted
    /// `<tds:SetHostnameResponse/>` in an envelope declaring only `s` and `tt`.
    /// 53 call sites across nine prefixes — about a third of the operations the
    /// mock answers — were affected. Found by feeding a captured response to a
    /// strict parser while writing `docs/mock-server.md`.
    #[test]
    fn every_response_binds_the_prefixes_it_uses() {
        let state = MockState::new();
        let mut checked = 0usize;
        let mut unbound = Vec::new();

        for (service, src) in CLIENT_SOURCES {
            for uri in action_uris(src) {
                if !is_action(uri) {
                    continue;
                }
                checked += 1;
                let out = dispatch(uri, "http://mock", &state, &empty_operation(uri));
                // Every `xmlns:` declaration **anywhere** in the document, not
                // just on the envelope: a prefix may legally be declared on
                // the element that uses it, and the event-properties response
                // does exactly that (`<tns1:VideoSource xmlns:tns1="…">`).
                //
                // This deliberately ignores scoping — a prefix declared on a
                // sibling counts as declared here. The question being asked is
                // "declared nowhere at all", which is the shape of the real
                // bug; proper scope tracking would need a real parser.
                let declared: Vec<&str> = out
                    .match_indices("xmlns:")
                    .filter_map(|(i, _)| {
                        out[i + 6..]
                            .split('=')
                            .next()
                            .filter(|p| !p.is_empty() && !p.contains(char::is_whitespace))
                    })
                    .collect();
                // Element prefixes actually used, anywhere in the document.
                for cap in out.split('<').skip(1) {
                    let name = cap
                        .trim_start_matches('/')
                        .split([' ', '>', '/', '\n'])
                        .next()
                        .unwrap_or("");
                    let Some((prefix, _)) = name.split_once(':') else {
                        continue;
                    };
                    if prefix.is_empty() || prefix.starts_with('?') || prefix.starts_with('!') {
                        continue;
                    }
                    if !declared.contains(&prefix) {
                        unbound.push(format!("{service}: {uri} uses undeclared `{prefix}:`"));
                        break;
                    }
                }
            }
        }

        assert!(
            checked >= 150,
            "extracted only {checked} action URIs — the sweep is broken, which \
             would make this test pass for the wrong reason"
        );
        assert!(
            unbound.is_empty(),
            "{} response(s) use a namespace prefix they never declare:\n  {}",
            unbound.len(),
            unbound.join("\n  "),
        );
    }

    /// All ten answer, and none of them falls through to the
    /// "Not implemented" fault. This is the test that would have failed before
    /// recording/search/replay were split into three dispatchers.
    #[test]
    fn every_service_answers_get_service_capabilities() {
        for (name, action) in CAPS {
            let out = call(action);
            assert!(
                !out.contains("Not implemented"),
                "{name}: unhandled action, got {out}"
            );
            assert!(
                out.contains("GetServiceCapabilitiesResponse"),
                "{name}: no response element, got {out}"
            );
        }
    }

    /// Recording, Search and Replay share `services/recording.rs` and used to
    /// share a dispatcher. Assert each returns *its own* capability type, not
    /// whichever one the shared match arm happened to list first.
    #[test]
    fn recording_search_replay_are_not_confused_with_each_other() {
        let recording = call(CAPS[6].1);
        let search = call(CAPS[7].1);
        let replay = call(CAPS[8].1);

        assert!(recording.contains("<trc:Capabilities"), "got {recording}");
        assert!(search.contains("<tse:Capabilities"), "got {search}");
        assert!(replay.contains("<trp:Capabilities"), "got {replay}");

        // ...and specifically not each other's.
        assert!(!recording.contains("tse:") && !recording.contains("trp:"));
        assert!(!search.contains("trc:") && !search.contains("trp:"));
        assert!(!replay.contains("trc:") && !replay.contains("tse:"));
    }

    /// Attribute names that are one plausible letter away from wrong. Each was
    /// verified against the published schema during the 0.15 Stage 0 pass; a
    /// typo here parses as "attribute absent" forever without failing anything
    /// else, which is why it is asserted as a literal string.
    #[test]
    fn capability_attribute_spelling_matches_the_schema() {
        let imaging = call(CAPS[4].1);
        assert!(
            imaging.contains("AdaptablePreset="),
            "timg:Capabilities uses AdaptablePreset (singular, 'Adaptable'), got {imaging}"
        );
        assert!(
            !imaging.contains("AdaptivePreset"),
            "AdaptivePresets is the wrong spelling, got {imaging}"
        );

        let media2 = call(CAPS[2].1);
        assert!(
            media2.contains("<tr2:Capabilities "),
            "the response element is Capabilities even though the type is Capabilities2, got {media2}"
        );
        assert!(
            media2.contains(r#"WebRTC="0""#),
            "tr2 WebRTC is an xs:int session count, not a bool, got {media2}"
        );

        let device = call(CAPS[0].1);
        for dotted in ["TLS1.2=", "X.509Token="] {
            assert!(
                device.contains(dotted),
                "tds:SecurityCapabilities attribute {dotted} carries a literal dot, got {device}"
            );
        }

        let ptz = call(CAPS[3].1);
        assert!(
            ptz.contains(r#"MoveAndTrack="PresetToken PTZVector""#),
            "tptz MoveAndTrack is a whitespace-separated tt:StringList, got {ptz}"
        );
    }

    /// The mock deliberately omits some optional attributes rather than sending
    /// them as `false`, so that a parser conflating "absent" with "said no" has
    /// something to fail against. Pin the omissions, or a later well-meaning
    /// edit fills them in and silently removes the only coverage of that path.
    #[test]
    fn optional_attributes_are_deliberately_omitted() {
        let recording = call(CAPS[6].1);
        assert!(
            !recording.contains("OnboardStorage"),
            "OnboardStorage must stay absent: it is the only capability attribute \
             with a schema default, and that default is true. got {recording}"
        );

        let events = call(CAPS[5].1);
        assert!(
            !events.contains("EventBrokerProtocols"),
            "a device with MaxEventBrokers=0 should not advertise a protocol list, got {events}"
        );
        assert!(
            !events.contains("WSPullPointSupport"),
            "WSPullPointSupport belongs to the device-level tt:EventCapabilities, \
             not to tev:Capabilities. got {events}"
        );

        let ptz = call(CAPS[3].1);
        assert!(
            !ptz.contains("EFlip") && !ptz.contains("Reverse"),
            "EFlip/Reverse are the omitted-attribute case for PTZ, got {ptz}"
        );
    }

    /// The device-level `GetCapabilities` and the Device service's
    /// `GetServiceCapabilities` are different operations returning different
    /// shapes. Assert the mock did not start answering one with the other.
    #[test]
    fn device_service_capabilities_is_not_device_capabilities() {
        let service = call(CAPS[0].1);
        assert!(service.contains("<tds:Misc "), "got {service}");
        assert!(
            !service.contains("XAddr"),
            "GetServiceCapabilities carries no service URLs; XAddr belongs to \
             GetCapabilities. got {service}"
        );

        let device_caps = call("http://www.onvif.org/ver10/device/wsdl/GetCapabilities");
        assert!(device_caps.contains("XAddr"), "got {device_caps}");
        assert!(!device_caps.contains("<tds:Misc "), "got {device_caps}");
    }
}
