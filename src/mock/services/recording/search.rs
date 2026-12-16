//! W14 bounded recording search snapshots and cursors, and the Search
//! service's timeline reads over the same recording state.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::time::Instant;

use crate::{
    mock::{
        fault::{Code, Fault, INVALID_ARG_VAL, INVALID_TOKEN, MOCK_REQUEST_POLICY, NO_RECORDING},
        helpers::soap,
        policy::{AckOnlyOperation, AckOnlyPolicy},
        request::{Node, RequestError},
        services::events::lifecycle::duration as whole_duration,
        state::{RecordingEntry, RecordingTrackEntry, SharedState},
    },
    scoped_rpc::{SCHEMA, field},
    types::xml_escape,
};

const NS: &str = "http://www.onvif.org/ver10/search/wsdl";
const MAX_SESSIONS: usize = 32;
const MAX_ROWS: usize = 256;
const MAX_SNAPSHOT_BYTES: usize = 512 * 1024;
const MAX_TOTAL_BYTES: usize = 4 * 1024 * 1024;
const MAX_LEASE: Duration = Duration::from_secs(3600);

pub(crate) struct SearchRuntime {
    instance: u64,
    next: u64,
    entries: BTreeMap<String, Search>,
}

impl Default for SearchRuntime {
    fn default() -> Self {
        Self {
            instance: rand::random(),
            next: 0,
            entries: BTreeMap::new(),
        }
    }
}

/// Which Find opened a search. Its results are read only by the matching
/// Get…SearchResults; `GetSearchState` and `EndSearch` accept either.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Recordings,
    Events,
}

impl Kind {
    fn results(self) -> &'static str {
        match self {
            Kind::Recordings => "GetRecordingSearchResults",
            Kind::Events => "GetEventSearchResults",
        }
    }
}

struct Search {
    kind: Kind,
    rows: Vec<String>,
    bytes: usize,
    cursor: usize,
    lease: Duration,
    expires: Instant,
}

impl Search {
    fn state(&self) -> &'static str {
        if self.cursor == self.rows.len() {
            "Completed"
        } else {
            "Searching"
        }
    }
}

#[cfg(feature = "metamorph")]
pub(crate) fn is_lifecycle(action: &str) -> bool {
    action.rsplit_once('/').is_some_and(|(ns, name)| {
        ns == NS
            && matches!(
                name,
                "FindRecordings"
                    | "GetRecordingSearchResults"
                    | "FindEvents"
                    | "GetEventSearchResults"
                    | "FindPTZPosition"
                    | "GetPTZPositionSearchResults"
                    | "FindMetadata"
                    | "GetMetadataSearchResults"
                    | "GetSearchState"
                    | "EndSearch"
            )
    })
}

pub(crate) fn handle(
    op: &str,
    state: &SharedState,
    operation: &Node,
    policy: &AckOnlyPolicy,
) -> String {
    if op == "EndSearch" && policy.enabled(AckOnlyOperation::SearchEnd) {
        return super::resp_end_search();
    }
    let result = match op {
        "FindRecordings" => find(state, operation),
        "GetRecordingSearchResults" => poll(state, operation, Kind::Recordings),
        "FindEvents" => find_events(state, operation),
        "GetEventSearchResults" => poll(state, operation, Kind::Events),
        "GetSearchState" => get_state(state, operation),
        "EndSearch" => end(state, operation),
        "GetRecordingSummary" => summary(state, operation),
        "GetRecordingInformation" => information(state, operation),
        "GetMediaAttributes" => media_attributes(state, operation),
        _ => unreachable!("fixed W14 operation"),
    };
    result.unwrap_or_else(|fault| fault)
}

fn find(state: &SharedState, operation: &Node) -> Result<String, String> {
    shape(operation, NS, &["Scope", "MaxMatches", "KeepAliveTime"])?;
    let scope = operation
        .child(NS, "Scope")
        .map_err(RequestError::to_fault)?
        .ok_or_else(|| RequestError::MissingField.to_fault())?;
    let selection = recording_scope(scope)?;
    let limit = positive(operation, "MaxMatches")?.unwrap_or(MAX_ROWS + 1);
    let lease = lease(operation)?;
    let mut rows = Vec::new();
    let mut bytes = 0;
    {
        let device = state.read();
        for record in device
            .recording
            .recordings
            .iter()
            .filter(|record| selection.is_empty() || selection.contains(&record.token))
            .take(limit)
        {
            if rows.len() == MAX_ROWS {
                return Err(invalid("recording search row limit"));
            }
            let row = render(record, "tt:RecordingInformation")?;
            bytes += row.len();
            if bytes > MAX_SNAPSHOT_BYTES {
                return Err(invalid("recording search snapshot limit"));
            }
            rows.push(row);
        }
    }
    let token = open(state, Kind::Recordings, rows, bytes, lease)?;
    Ok(response("FindRecordings", &field("SearchToken", &token)))
}

fn lease(operation: &Node) -> Result<Duration, String> {
    optional(operation, "KeepAliveTime")?
        .and_then(duration)
        .filter(|lease| !lease.is_zero() && *lease <= MAX_LEASE)
        .ok_or_else(|| invalid("invalid recording search lease"))
}

/// Register a snapshot under a fresh token, within the shared capacity.
fn open(
    state: &SharedState,
    kind: Kind,
    rows: Vec<String>,
    bytes: usize,
    lease: Duration,
) -> Result<String, String> {
    let now = Instant::now();
    let mut searches = state.searches.lock().unwrap();
    searches.entries.retain(|_, item| item.expires > now);
    let used = searches
        .entries
        .values()
        .map(|item| item.bytes)
        .sum::<usize>();
    if searches.entries.len() == MAX_SESSIONS || used + bytes > MAX_TOTAL_BYTES {
        return Err(invalid("recording search capacity reached"));
    }
    let next = searches
        .next
        .checked_add(1)
        .ok_or_else(|| invalid("recording search token limit"))?;
    let token = format!("search_{:016x}_{next:016x}", searches.instance);
    searches.entries.insert(
        token.clone(),
        Search {
            kind,
            rows,
            bytes,
            cursor: 0,
            lease,
            expires: now + lease,
        },
    );
    searches.next = next;
    Ok(token)
}

pub(super) fn recording_scope(scope: &Node) -> Result<BTreeSet<String>, String> {
    shape(scope, SCHEMA, &["IncludedRecordings"])?;
    let mut tokens = BTreeSet::new();
    for (index, (ns, name, node)) in scope.element_children().enumerate() {
        if ns != SCHEMA
            || name != "IncludedRecordings"
            || index >= 128
            || node.expanded_attributes().next().is_some()
        {
            return Err(invalid("unsupported recording search scope"));
        }
        let token = node.scalar_text().map_err(RequestError::to_fault)?;
        identity(token)?;
        if !tokens.insert(token.to_owned()) {
            return Err(invalid("duplicate recording scope token"));
        }
    }
    Ok(tokens)
}

fn poll(state: &SharedState, operation: &Node, kind: Kind) -> Result<String, String> {
    shape(
        operation,
        NS,
        &["SearchToken", "MinResults", "MaxResults", "WaitTime"],
    )?;
    let token = search_token(operation)?;
    let min = positive(operation, "MinResults")?.unwrap_or(0);
    let max = positive(operation, "MaxResults")?.unwrap_or(MAX_ROWS);
    if min > max
        || optional(operation, "WaitTime")?
            .is_some_and(|value| duration(value).is_none_or(|duration| duration > MAX_LEASE))
    {
        return Err(invalid("invalid recording search result bounds"));
    }
    let mut searches = state.searches.lock().unwrap();
    let now = Instant::now();
    let search = live(&mut searches, &token, now)?;
    if search.kind != kind {
        return Err(Fault::new(
            Code::Sender,
            &[INVALID_ARG_VAL, INVALID_TOKEN],
            "Search token belongs to a different kind of search",
        )
        .to_xml());
    }
    let end = search.cursor.saturating_add(max).min(search.rows.len());
    let page = search.rows[search.cursor..end].concat();
    search.cursor = end;
    search.expires = now + search.lease;
    Ok(response(
        kind.results(),
        &format!(
            "<ResultList><tt:SearchState>{}</tt:SearchState>{page}</ResultList>",
            search.state()
        ),
    ))
}

fn get_state(state: &SharedState, operation: &Node) -> Result<String, String> {
    shape(operation, NS, &["SearchToken"])?;
    let token = search_token(operation)?;
    let mut searches = state.searches.lock().unwrap();
    let now = Instant::now();
    let search = live(&mut searches, &token, now)?;
    search.expires = now + search.lease;
    Ok(response("GetSearchState", &field("State", search.state())))
}

fn end(state: &SharedState, operation: &Node) -> Result<String, String> {
    shape(operation, NS, &["SearchToken"])?;
    let token = search_token(operation)?;
    let mut searches = state.searches.lock().unwrap();
    live(&mut searches, &token, Instant::now())?;
    searches.entries.remove(&token);
    // The WSDL requires Endpoint. FindRecordings has no temporal endpoint.
    Ok(super::resp_end_search())
}

fn live<'a>(
    runtime: &'a mut SearchRuntime,
    token: &str,
    now: Instant,
) -> Result<&'a mut Search, String> {
    runtime.entries.retain(|_, search| search.expires > now);
    runtime.entries.get_mut(token).ok_or_else(|| {
        Fault::new(
            Code::Sender,
            &[INVALID_ARG_VAL, INVALID_TOKEN],
            "Unknown or expired recording search token",
        )
        .to_xml()
    })
}

fn search_token(operation: &Node) -> Result<String, String> {
    let token =
        optional(operation, "SearchToken")?.ok_or_else(|| RequestError::MissingField.to_fault())?;
    identity(token)?;
    Ok(token.into())
}

fn positive(operation: &Node, name: &str) -> Result<Option<usize>, String> {
    optional(operation, name)?
        .map(|value| {
            value
                .trim()
                .parse::<i32>()
                .ok()
                .filter(|value| *value > 0)
                .map(|value| value as usize)
                .ok_or_else(|| invalid("invalid recording search count"))
        })
        .transpose()
}

pub(super) fn shape(node: &Node, namespace: &str, fields: &[&str]) -> Result<(), String> {
    if node.expanded_attributes().next().is_some() {
        return Err(RequestError::InvalidAttribute.to_fault());
    }
    node.check_child_sequence(namespace, fields)
        .map_err(RequestError::to_fault)
}

fn optional<'a>(node: &'a Node, name: &str) -> Result<Option<&'a str>, String> {
    node.child(NS, name)
        .map_err(RequestError::to_fault)?
        .map(|node| {
            if node.expanded_attributes().next().is_some() {
                return Err(RequestError::InvalidAttribute.to_fault());
            }
            node.scalar_text().map_err(RequestError::to_fault)
        })
        .transpose()
}

fn identity(value: &str) -> Result<(), String> {
    crate::scoped_rpc::token(value).map_err(|_| invalid("invalid recording search token"))
}

fn duration(value: &str) -> Option<Duration> {
    let value = value.trim();
    if let Some(seconds) = whole_duration(value) {
        return Some(Duration::from_secs(seconds));
    }
    let (seconds, fraction) = value
        .strip_prefix("PT")?
        .strip_suffix('S')?
        .split_once('.')?;
    if seconds.is_empty()
        || fraction.is_empty()
        || fraction.len() > 9
        || !seconds
            .bytes()
            .chain(fraction.bytes())
            .all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    Some(Duration::new(
        seconds.parse().ok()?,
        fraction.parse::<u32>().ok()? * 10u32.pow((9 - fraction.len()) as u32),
    ))
}

/// `tt:RecordingInformation` under `element`: `tt:RecordingInformation` in a
/// FindRecordings result list, `RecordingInformation` (the Search namespace,
/// the response's default) in GetRecordingInformation. One renderer, so the
/// two never disagree about a recording.
fn render(record: &RecordingEntry, element: &str) -> Result<String, String> {
    let fields = [
        ("tt:SourceId", &record.source_id),
        ("tt:Name", &record.source_name),
        ("tt:Location", &record.location),
        ("tt:Description", &record.description),
        ("tt:Address", &record.address),
        ("tt:RecordingToken", &record.token),
        ("tt:Content", &record.content),
        ("tt:RecordingStatus", &record.status),
        ("tt:EarliestRecording", &record.earliest),
        ("tt:LatestRecording", &record.latest),
    ];
    if fields.iter().any(|(_, value)| {
        value.len() > 8192
            || value.chars().any(|ch| {
                ch.is_control() && !matches!(ch, '\r' | '\n' | '\t')
                    || matches!(ch, '\u{fffe}' | '\u{ffff}')
            })
    }) {
        return Err(invalid("invalid recording search snapshot value"));
    }
    let mut result = format!("<{element}>");
    result.push_str(&field("tt:RecordingToken", &record.token));
    result.push_str("<tt:Source>");
    for (name, value) in fields.iter().take(5) {
        result.push_str(&field(name, value));
    }
    result.push_str("</tt:Source>");
    for (name, value) in fields.iter().skip(8).filter(|(_, value)| !value.is_empty()) {
        result.push_str(&field(name, value));
    }
    result.push_str(&field("tt:Content", &record.content));
    // `TrackInformation` requires DataFrom and DataTo. A recording without a
    // stored range has nothing to put there, so its tracks are left out.
    if range(record).is_some() {
        for track in &record.tracks {
            result.push_str(&format!(
                "<tt:Track>{}</tt:Track>",
                track_information(record, track)
            ));
        }
    }
    result.push_str(&field("tt:RecordingStatus", &record.status));
    result.push_str(&format!("</{element}>"));
    Ok(result)
}

/// The members of `tt:TrackInformation`. The mock stores one range per
/// recording, so every track reports the recording's range.
fn track_information(record: &RecordingEntry, track: &RecordingTrackEntry) -> String {
    [
        ("tt:TrackToken", &track.token),
        ("tt:TrackType", &track.track_type),
        ("tt:Description", &track.description),
        ("tt:DataFrom", &record.earliest),
        ("tt:DataTo", &record.latest),
    ]
    .iter()
    .map(|(name, value)| field(name, value))
    .collect()
}

// ── Timeline reads (GetRecordingSummary, GetRecordingInformation, GetMediaAttributes)

/// A recording's stored time range, when both ends parse as date-times. A
/// recording created through `CreateRecording` has none until data exists.
fn range(record: &RecordingEntry) -> Option<(OffsetDateTime, OffsetDateTime)> {
    Some((instant(&record.earliest)?, instant(&record.latest)?))
}

pub(super) fn instant(value: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(value.trim(), &Rfc3339).ok()
}

fn requested_time(operation: &Node, name: &str) -> Result<OffsetDateTime, String> {
    let value = optional(operation, name)?.ok_or_else(|| RequestError::MissingField.to_fault())?;
    instant(value).ok_or_else(|| invalid("invalid recording search time"))
}

pub(super) fn no_recording(token: &str) -> String {
    Fault::new(
        Code::Sender,
        &[INVALID_ARG_VAL, NO_RECORDING],
        &format!("Recording not found: {token}"),
    )
    .to_xml()
}

fn summary(state: &SharedState, operation: &Node) -> Result<String, String> {
    shape(operation, NS, &[])?;
    let device = state.read();
    let recordings = &device.recording.recordings;
    let ranges: Vec<_> = recordings
        .iter()
        .filter_map(|r| range(r).map(|span| (span, r)))
        .collect();
    let from = ranges.iter().min_by_key(|((from, _), _)| *from);
    let until = ranges.iter().max_by_key(|((_, until), _)| *until);
    let (Some((_, first)), Some((_, last))) = (from, until) else {
        // DataFrom and DataUntil are required, and there is no data to bound.
        return Err(
            Fault::new(Code::Receiver, &[], "No recorded data on the mock device").to_xml(),
        );
    };
    Ok(response(
        "GetRecordingSummary",
        &format!(
            "<Summary>{}{}{}</Summary>",
            field("tt:DataFrom", &first.earliest),
            field("tt:DataUntil", &last.latest),
            field("tt:NumberRecordings", &recordings.len().to_string()),
        ),
    ))
}

fn information(state: &SharedState, operation: &Node) -> Result<String, String> {
    shape(operation, NS, &["RecordingToken"])?;
    let token = optional(operation, "RecordingToken")?
        .ok_or_else(|| RequestError::MissingField.to_fault())?;
    identity(token)?;
    let device = state.read();
    let record = device
        .recording
        .recordings
        .iter()
        .find(|r| r.token == token)
        .ok_or_else(|| no_recording(token))?;
    Ok(response(
        "GetRecordingInformation",
        &render(record, "RecordingInformation")?,
    ))
}

fn media_attributes(state: &SharedState, operation: &Node) -> Result<String, String> {
    shape(operation, NS, &["RecordingTokens", "Time"])?;
    let at = requested_time(operation, "Time")?;
    let mut tokens = Vec::new();
    for (_, _, node) in operation
        .element_children()
        .filter(|(ns, name, _)| *ns == NS && *name == "RecordingTokens")
    {
        let token = node.scalar_text().map_err(RequestError::to_fault)?;
        identity(token)?;
        tokens.push(token);
    }
    if tokens.len() > 128 {
        return Err(invalid("media attributes scope exceeds 128 recordings"));
    }
    let device = state.read();
    let recordings = &device.recording.recordings;
    if let Some(token) = tokens
        .iter()
        .find(|t| !recordings.iter().any(|r| r.token == **t))
    {
        return Err(no_recording(token));
    }
    let mut body = String::new();
    for record in recordings
        .iter()
        .filter(|r| tokens.is_empty() || tokens.contains(&r.token.as_str()))
    {
        // A recording without data at `at` has no attributes to report.
        if range(record).is_none_or(|(from, until)| at < from || at > until) {
            continue;
        }
        body.push_str("<MediaAttributes>");
        body.push_str(&field("tt:RecordingToken", &record.token));
        for track in &record.tracks {
            // `TrackAttributes` stops at `TrackInformation`: the mock stores no
            // codec, resolution or bitrate per track, so the optional
            // Video/Audio/MetadataAttributes are omitted rather than invented.
            body.push_str(&format!(
                "<tt:TrackAttributes><tt:TrackInformation>{}</tt:TrackInformation></tt:TrackAttributes>",
                track_information(record, track)
            ));
        }
        body.push_str(&field("tt:From", &record.earliest));
        body.push_str(&field("tt:Until", &record.latest));
        body.push_str("</MediaAttributes>");
    }
    Ok(response("GetMediaAttributes", &body))
}

// ── Event search ─────────────────────────────────────────────────────────────

const TOPICS: &str = "http://www.onvif.org/ver10/topics";
const WSNT: &str = "http://docs.oasis-open.org/wsn/b-2";
const CONCRETE_SET: &str = "http://www.onvif.org/ver10/tev/topicExpression/ConcreteSet";

/// The mock keeps no event history, so the events it finds are derived from
/// each recording's stored range: `RecordingHistory/Recording/State` turns on
/// at `earliest`, and off at `latest` unless the recording is still running.
/// That is the one recorded event the state can vouch for; anything else would
/// be invented.
fn find_events(state: &SharedState, operation: &Node) -> Result<String, String> {
    shape(
        operation,
        NS,
        &[
            "StartPoint",
            "EndPoint",
            "Scope",
            "SearchFilter",
            "IncludeStartState",
            "MaxMatches",
            "KeepAliveTime",
        ],
    )?;
    let start_wire =
        optional(operation, "StartPoint")?.ok_or_else(|| RequestError::MissingField.to_fault())?;
    let start = instant(start_wire).ok_or_else(|| invalid("invalid recording search time"))?;
    let end = optional(operation, "EndPoint")?
        .map(|value| instant(value).ok_or_else(|| invalid("invalid recording search time")))
        .transpose()?;
    let scope = operation
        .child(NS, "Scope")
        .map_err(RequestError::to_fault)?
        .ok_or_else(|| RequestError::MissingField.to_fault())?;
    let selection = recording_scope(scope)?;
    let filter = operation
        .child(NS, "SearchFilter")
        .map_err(RequestError::to_fault)?
        .ok_or_else(|| RequestError::MissingField.to_fault())?;
    if filter.element_children().next().is_some() {
        // Matching a topic expression needs a topic set the mock does not hold.
        return Err(invalid("unsupported event search filter"));
    }
    let include_start = match optional(operation, "IncludeStartState")?
        .ok_or_else(|| RequestError::MissingField.to_fault())?
        .trim()
    {
        "true" | "1" => true,
        "false" | "0" => false,
        _ => return Err(invalid("invalid event search start-state flag")),
    };
    let limit = positive(operation, "MaxMatches")?.unwrap_or(MAX_ROWS + 1);
    let lease = lease(operation)?;
    // An EndPoint before StartPoint asks for a backward search.
    let backward = end.is_some_and(|end| end < start);
    let within = |at: OffsetDateTime| match end {
        Some(end) if backward => end <= at && at <= start,
        Some(end) => start <= at && at <= end,
        None => start <= at,
    };
    let mut virtual_rows = Vec::new();
    let mut events = Vec::new();
    {
        let device = state.read();
        for record in device
            .recording
            .recordings
            .iter()
            .filter(|r| selection.is_empty() || selection.contains(&r.token))
        {
            let Some((from, until)) = range(record) else {
                continue;
            };
            let running = record.status == "Recording";
            if include_start {
                let on = from <= start && (running || start < until);
                virtual_rows.push(event_row(record, start_wire, on, true));
            }
            if within(from) {
                events.push((from, event_row(record, &record.earliest, true, false)));
            }
            if !running && within(until) {
                events.push((until, event_row(record, &record.latest, false, false)));
            }
        }
    }
    events.sort_by_key(|(at, _)| *at);
    if backward {
        events.reverse();
    }
    let mut rows = Vec::new();
    let mut bytes = 0;
    for row in virtual_rows
        .into_iter()
        .chain(events.into_iter().map(|(_, row)| row))
        .take(limit)
    {
        if rows.len() == MAX_ROWS {
            return Err(invalid("recording search row limit"));
        }
        bytes += row.len();
        if bytes > MAX_SNAPSHOT_BYTES {
            return Err(invalid("recording search snapshot limit"));
        }
        rows.push(row);
    }
    let token = open(state, Kind::Events, rows, bytes, lease)?;
    Ok(response("FindEvents", &field("SearchToken", &token)))
}

fn event_row(record: &RecordingEntry, at: &str, on: bool, start_state: bool) -> String {
    let token = xml_escape(&record.token);
    let at = xml_escape(at);
    let operation = if start_state {
        "Initialized"
    } else {
        "Changed"
    };
    format!(
        "<tt:Result><tt:RecordingToken>{token}</tt:RecordingToken><tt:TrackToken></tt:TrackToken>\
         <tt:Time>{at}</tt:Time><tt:Event xmlns:wsnt=\"{WSNT}\" xmlns:tns1=\"{TOPICS}\">\
         <wsnt:Topic Dialect=\"{CONCRETE_SET}\">tns1:RecordingHistory/Recording/State</wsnt:Topic>\
         <wsnt:Message><tt:Message UtcTime=\"{at}\" PropertyOperation=\"{operation}\">\
         <tt:Source><tt:SimpleItem Name=\"RecordingToken\" Value=\"{token}\"/></tt:Source>\
         <tt:Data><tt:SimpleItem Name=\"IsRecording\" Value=\"{on}\"/></tt:Data>\
         </tt:Message></wsnt:Message></tt:Event>\
         <tt:StartStateEvent>{start_state}</tt:StartStateEvent></tt:Result>"
    )
}

fn response(op: &str, fields: &str) -> String {
    soap(
        "",
        &format!("<{op}Response xmlns=\"{NS}\">{fields}</{op}Response>"),
    )
}

pub(super) fn invalid(reason: &str) -> String {
    Fault::new(Code::Sender, &[MOCK_REQUEST_POLICY], reason).to_xml()
}
