//! Recording export jobs, behind `AckOnlyOperation::RecordingExport`.
//!
//! The mock holds no storage and writes no files, so `ExportRecordedData` is an
//! unmodeled effect: the policy refuses it before dispatch unless selected. Once
//! selected, the request is validated against the recordings and storage
//! configurations in state, and the job is registered already complete — there
//! is no transfer to wait for. `GetExportRecordedDataState` reads that job and
//! `StopExportRecordedData` ends it. The Recording capabilities still advertise
//! no export format, as they did before the route existed.

use std::collections::BTreeMap;

use time::OffsetDateTime;

use super::search::{instant, invalid, no_recording, recording_scope, shape};
use crate::{
    mock::{
        fault::{Code, Fault, INVALID_ARG_VAL, INVALID_TOKEN, NO_CONFIG},
        helpers::soap,
        request::{Node, RequestError},
        state::SharedState,
    },
    scoped_rpc::{SCHEMA, field},
};

const NS: &str = "http://www.onvif.org/ver10/recording/wsdl";
/// Live jobs per device. A job lives until it is stopped.
const MAX_JOBS: usize = 16;

#[derive(Default)]
pub(crate) struct ExportRuntime {
    next: u64,
    /// Operation token to the file names the job reported.
    jobs: BTreeMap<String, Vec<String>>,
}

pub(crate) fn handle(op: &str, state: &SharedState, operation: &Node) -> String {
    let result = match op {
        "ExportRecordedData" => start(state, operation),
        "GetExportRecordedDataState" => status(state, operation, false),
        "StopExportRecordedData" => status(state, operation, true),
        _ => unreachable!("fixed export operation"),
    };
    result.unwrap_or_else(|fault| fault)
}

fn start(state: &SharedState, operation: &Node) -> Result<String, String> {
    shape(
        operation,
        NS,
        &[
            "StartPoint",
            "EndPoint",
            "SearchScope",
            "FileFormat",
            "StorageDestination",
        ],
    )?;
    // The range is validated but narrows nothing: no data is written.
    let start = time(operation, "StartPoint")?;
    let end = time(operation, "EndPoint")?;
    if start.zip(end).is_some_and(|(start, end)| start >= end) {
        return Err(invalid("export start must precede end"));
    }
    let scope = operation
        .child(NS, "SearchScope")
        .map_err(RequestError::to_fault)?
        .ok_or_else(|| RequestError::MissingField.to_fault())?;
    let selection = recording_scope(scope)?;
    let format =
        text(operation, NS, "FileFormat")?.ok_or_else(|| RequestError::MissingField.to_fault())?;
    if format.is_empty() || format.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(invalid("invalid export file format"));
    }
    let destination = operation
        .child(NS, "StorageDestination")
        .map_err(RequestError::to_fault)?
        .ok_or_else(|| RequestError::MissingField.to_fault())?;
    shape(destination, SCHEMA, &["StorageToken", "RelativePath"])?;
    let storage = text(destination, SCHEMA, "StorageToken")?
        .ok_or_else(|| RequestError::MissingField.to_fault())?;
    let directory = text(destination, SCHEMA, "RelativePath")?;

    let recordings: Vec<String> = {
        let device = state.read();
        if !device.storage.iter().any(|s| s.token == storage) {
            return Err(Fault::new(
                Code::Sender,
                &[INVALID_ARG_VAL, NO_CONFIG],
                &format!("Storage configuration not found: {storage}"),
            )
            .to_xml());
        }
        let known = &device.recording.recordings;
        if let Some(token) = selection
            .iter()
            .find(|t| !known.iter().any(|r| &r.token == *t))
        {
            return Err(no_recording(token));
        }
        known
            .iter()
            .filter(|r| selection.is_empty() || selection.contains(&r.token))
            .map(|r| r.token.clone())
            .collect()
    };

    let mut exports = state.exports.lock().unwrap();
    if exports.jobs.len() == MAX_JOBS {
        return Err(invalid("export job capacity reached"));
    }
    exports.next += 1;
    let token = format!("Export_{:03}", exports.next);
    let extension = format.to_ascii_lowercase();
    let files: Vec<String> = recordings
        .iter()
        .map(|recording| {
            let name = format!("{token}_{recording}.{extension}");
            match directory {
                Some(directory) => format!("{}/{name}", directory.trim_end_matches('/')),
                None => name,
            }
        })
        .collect();
    let mut body = field("OperationToken", &token);
    for file in &files {
        body.push_str(&field("FileNames", file));
    }
    exports.jobs.insert(token, files);
    Ok(response("ExportRecordedData", &body))
}

/// The job's progress: complete, since nothing is transferred. `stop` ends it.
fn status(state: &SharedState, operation: &Node, stop: bool) -> Result<String, String> {
    shape(operation, NS, &["OperationToken"])?;
    let token = text(operation, NS, "OperationToken")?
        .ok_or_else(|| RequestError::MissingField.to_fault())?;
    let mut exports = state.exports.lock().unwrap();
    let unknown = || {
        Fault::new(
            Code::Sender,
            &[INVALID_ARG_VAL, INVALID_TOKEN],
            &format!("Export operation not found: {token}"),
        )
        .to_xml()
    };
    let files = if stop {
        exports.jobs.remove(token).ok_or_else(unknown)?
    } else {
        exports.jobs.get(token).cloned().ok_or_else(unknown)?
    };
    let mut status = String::new();
    for file in &files {
        status.push_str(&format!(
            "<tt:FileProgress>{}{}</tt:FileProgress>",
            field("tt:FileName", file),
            field("tt:Progress", "1.0")
        ));
    }
    let op = if stop {
        "StopExportRecordedData"
    } else {
        "GetExportRecordedDataState"
    };
    Ok(response(
        op,
        &format!(
            "{}<FileProgressStatus>{status}</FileProgressStatus>",
            field("Progress", "1.0")
        ),
    ))
}

fn text<'a>(node: &'a Node, namespace: &str, name: &str) -> Result<Option<&'a str>, String> {
    node.child(namespace, name)
        .map_err(RequestError::to_fault)?
        .map(|node| node.scalar_text().map_err(RequestError::to_fault))
        .transpose()
}

fn time(operation: &Node, name: &str) -> Result<Option<OffsetDateTime>, String> {
    text(operation, NS, name)?
        .map(|value| instant(value).ok_or_else(|| invalid("invalid export time")))
        .transpose()
}

fn response(op: &str, fields: &str) -> String {
    soap(
        "",
        &format!("<{op}Response xmlns=\"{NS}\">{fields}</{op}Response>"),
    )
}
