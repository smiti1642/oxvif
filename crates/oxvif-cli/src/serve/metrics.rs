//! Counters for a monitoring system, in the Prometheus text format.
//!
//! Labels hold registered device IDs and codes of this service only. Addresses,
//! error texts and paths as they were requested can contain secrets, and every new
//! value would be another time series.

use std::{
    collections::BTreeMap,
    fmt::{Display, Write},
    sync::{Mutex, PoisonError},
    time::Duration,
};

#[derive(Default)]
pub(super) struct Metrics(Mutex<Counters>);

#[derive(Default)]
struct Counters {
    /// By route pattern and status.
    requests: BTreeMap<(String, u16), u64>,
    /// By route pattern: total seconds and number.
    durations: BTreeMap<String, (f64, u64)>,
    /// By device ID and result.
    devices: BTreeMap<(String, &'static str), u64>,
}

/// Values that are not counted here but read when somebody asks.
pub(super) struct Gauges {
    pub(super) running: usize,
    /// Device ID, connected clients, and gaps so far.
    pub(super) events: Vec<(String, usize, u64)>,
}

impl Metrics {
    pub(super) fn request(&self, endpoint: &str, status: u16, elapsed: Duration) {
        let mut counters = self.lock();
        *counters
            .requests
            .entry((endpoint.to_owned(), status))
            .or_default() += 1;
        let (seconds, count) = counters.durations.entry(endpoint.to_owned()).or_default();
        *seconds += elapsed.as_secs_f64();
        *count += 1;
    }

    /// Count an attempt to use a registered camera.
    pub(super) fn device(&self, id: &str, reason: Option<&'static str>) {
        *self
            .lock()
            .devices
            .entry((id.to_owned(), reason.unwrap_or("ok")))
            .or_default() += 1;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Counters> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn render(&self, mut gauges: Gauges) -> String {
        let mut page = Page(String::new());
        let counters = self.lock();
        page.family("oxvif_info", "gauge", "Version of the service.");
        page.sample("oxvif_info", &[("version", &env!("CARGO_PKG_VERSION"))], 1);

        let name = "oxvif_http_requests_total";
        page.family(name, "counter", "Answered HTTP requests.");
        for ((endpoint, status), count) in &counters.requests {
            page.sample(name, &[("endpoint", endpoint), ("status", status)], count);
        }
        let name = "oxvif_http_request_duration_seconds";
        page.family(name, "summary", "Time until the answer started.");
        for (endpoint, (seconds, count)) in &counters.durations {
            let labels: [(_, &dyn Display); 1] = [("endpoint", endpoint)];
            page.sample(&format!("{name}_sum"), &labels, seconds);
            page.sample(&format!("{name}_count"), &labels, count);
        }
        let name = "oxvif_device_requests_total";
        let help = "Requests that needed a camera. The result is ok or the reason of the error.";
        page.family(name, "counter", help);
        for ((id, result), count) in &counters.devices {
            page.sample(name, &[("device_id", id), ("result", result)], count);
        }
        let name = "oxvif_device_requests_running";
        page.family(name, "gauge", "Requests that use a camera now.");
        page.sample(name, &[], gauges.running);

        gauges.events.sort();
        let name = "oxvif_event_clients";
        page.family(name, "gauge", "Connected clients of an event stream.");
        for (id, clients, _) in &gauges.events {
            page.sample(name, &[("device_id", id)], clients);
        }
        let name = "oxvif_event_gaps_total";
        page.family(name, "counter", "Times that events may have been missed.");
        for (id, _, gaps) in &gauges.events {
            page.sample(name, &[("device_id", id)], gaps);
        }
        page.0
    }
}

struct Page(String);

impl Page {
    fn family(&mut self, name: &str, kind: &str, help: &str) {
        let _ = write!(self.0, "# HELP {name} {help}\n# TYPE {name} {kind}\n");
    }

    /// Label values need no escaping: IDs, codes and patterns have no quote,
    /// backslash or line break.
    fn sample(&mut self, name: &str, labels: &[(&str, &dyn Display)], value: impl Display) {
        self.0.push_str(name);
        for (index, (label, value)) in labels.iter().enumerate() {
            let start = if index == 0 { '{' } else { ',' };
            let _ = write!(self.0, "{start}{label}=\"{value}\"");
        }
        if !labels.is_empty() {
            self.0.push('}');
        }
        let _ = writeln!(self.0, " {value}");
    }
}
