//! Camera events for any number of clients, over one subscription per camera.
//!
//! Cameras allow few subscriptions, often fewer than ten. The service therefore
//! keeps one for each camera that somebody listens to, numbers what arrives, and
//! copies it to every client as server-sent events.

use std::{
    collections::{HashMap, VecDeque},
    convert::Infallible,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    task::{Context, Poll},
    time::Duration,
};

use axum::body::Bytes;
use futures_core::Stream;
use oxvif::events::{
    ManagedEvent, ManagedEventOptions, ManagedEventSubscription, QualifiedNotification,
};
use serde_json::{Value, json};
use tokio::{
    sync::{mpsc, watch},
    task::JoinSet,
    time::{Instant, Interval, MissedTickBehavior, interval, timeout},
};

use super::{
    contract::Failure,
    device::{Devices, Identity, TURN_TIMEOUT},
};
use crate::event_watch::event_data;

/// How long a subscription outlives its last client. A client that reconnects
/// within this time misses nothing.
const LINGER: Duration = Duration::from_secs(5);
/// Lets a client and the proxies on the way notice a dead connection.
const KEEP_ALIVE: Duration = Duration::from_secs(15);
/// How often a running subscription is compared with the registry.
const IDENTITY_CHECK: Duration = Duration::from_secs(10);
/// Unsubscribing gets this long, also when the service stops.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
const FIRST_RETRY: Duration = Duration::from_secs(1);
const LONGEST_RETRY: Duration = Duration::from_secs(60);
/// Kept for clients that reconnect.
const KEPT_RECORDS: usize = 512;
const KEPT_BYTES: usize = 1024 * 1024;
/// A client that is this far behind is disconnected.
const CLIENT_RECORDS: usize = 2 * KEPT_RECORDS;

/// Events of all cameras.
pub(super) struct Events {
    devices: Arc<Devices>,
    /// Part of every event ID, because numbers start again with the service.
    run: u64,
    hubs: Mutex<HashMap<String, Arc<Hub>>>,
    relays: Mutex<JoinSet<()>>,
    stop: watch::Sender<bool>,
}

/// One camera with its clients.
#[derive(Default)]
struct Hub {
    /// Held while subscribing, so that clients that arrive together share it.
    starting: tokio::sync::Mutex<()>,
    feed: Mutex<Feed>,
}

#[derive(Default)]
struct Feed {
    run: u64,
    /// Whether a relay task fills this feed.
    running: bool,
    /// Number of the newest record, or 0.
    last: u64,
    /// The newest records without a hole; the final one has the number `last`.
    kept: VecDeque<Bytes>,
    kept_bytes: usize,
    clients: Vec<mpsc::Sender<Bytes>>,
    gaps: u64,
    idle_since: Option<Instant>,
}

/// The event stream of one client.
pub(super) struct Client {
    records: mpsc::Receiver<Bytes>,
    keep_alive: Interval,
}

impl Stream for Client {
    type Item = Result<Bytes, Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        if let Poll::Ready(record) = self.records.poll_recv(context) {
            return Poll::Ready(record.map(Ok));
        }
        // The first tick is immediate and tells the client that it is connected.
        self.keep_alive
            .poll_tick(context)
            .map(|_| Some(Ok(Bytes::from_static(b":\n\n"))))
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Events {
    pub(super) fn new(devices: Arc<Devices>, run: u64) -> Self {
        Self {
            devices,
            run,
            hubs: Mutex::default(),
            relays: Mutex::default(),
            stop: watch::Sender::new(false),
        }
    }

    /// Connect a client. The first one waits for the camera to accept the
    /// subscription, so a wrong login is an error and not a silent stream.
    pub(super) async fn open(
        &self,
        id: &str,
        last_event_id: Option<&str>,
    ) -> Result<Client, Failure> {
        self.devices.identity(id).await?;
        let hub = lock(&self.hubs).entry(id.to_owned()).or_default().clone();
        let _starting = timeout(TURN_TIMEOUT, hub.starting.lock())
            .await
            .map_err(|_| Failure::busy())?;
        if !lock(&hub.feed).running {
            let (subscription, identity) = subscribe(&self.devices, id).await?;
            let mut relays = lock(&self.relays);
            // Checked under this lock, which `close` takes after stopping.
            if *self.stop.borrow() {
                return Err(Failure::busy());
            }
            while relays.try_join_next().is_some() {}
            let mut feed = lock(&hub.feed);
            feed.start(self.run);
            let client = feed.connect(last_event_id);
            drop(feed);
            relays.spawn(
                Relay {
                    devices: self.devices.clone(),
                    id: id.to_owned(),
                    hub: hub.clone(),
                    stop: self.stop.subscribe(),
                }
                .run(subscription, identity),
            );
            return Ok(client);
        }
        Ok(lock(&hub.feed).connect(last_event_id))
    }

    /// Device ID, connected clients and gaps of every camera that was listened to.
    pub(super) fn usage(&self) -> Vec<(String, usize, u64)> {
        let usage = |(id, hub): (&String, &Arc<Hub>)| {
            let feed = lock(&hub.feed);
            let clients = feed.clients.iter().filter(|client| !client.is_closed());
            (id.clone(), clients.count(), feed.gaps)
        };
        lock(&self.hubs).iter().map(usage).collect()
    }

    /// End all streams and unsubscribe from every camera.
    pub(super) async fn close(&self) {
        self.stop.send_replace(true);
        let mut relays = std::mem::take(&mut *lock(&self.relays));
        while relays.join_next().await.is_some() {}
    }
}

impl Feed {
    fn start(&mut self, run: u64) {
        self.run = run;
        self.running = true;
        self.idle_since = None;
        if self.last > 0 {
            self.publish("event_gap", &json!({"reason": "not_subscribed"}));
        }
    }

    fn record(&self, number: u64, name: &str, data: &Value) -> Bytes {
        format!(
            "id: {:016x}-{number}\nevent: {name}\ndata: {data}\n\n",
            self.run
        )
        .into()
    }

    /// Number a record, keep it, and hand it to every client that keeps up.
    fn publish(&mut self, name: &str, data: &Value) {
        self.last += 1;
        self.gaps += u64::from(name == "event_gap");
        let record = self.record(self.last, name, data);
        self.clients
            .retain(|client| client.try_send(record.clone()).is_ok());
        self.kept_bytes += record.len();
        self.kept.push_back(record);
        while self.kept.len() > KEPT_RECORDS || self.kept_bytes > KEPT_BYTES {
            let Some(oldest) = self.kept.pop_front() else {
                break;
            };
            self.kept_bytes -= oldest.len();
        }
    }

    /// Add a client. With the ID of the last event it saw, it first gets what
    /// it missed, or a gap if that is no longer known.
    fn connect(&mut self, last_event_id: Option<&str>) -> Client {
        let (sender, records) = mpsc::channel(CLIENT_RECORDS);
        if let Some(id) = last_event_id {
            let forgotten = self.last - self.kept.len() as u64;
            let seen = id
                .split_once('-')
                .filter(|(run, _)| *run == format!("{:016x}", self.run))
                .and_then(|(_, number)| number.parse().ok())
                .filter(|number| (forgotten..=self.last).contains(number));
            if seen.is_none() {
                let gap = json!({"reason": "replay_incomplete"});
                let _ = sender.try_send(self.record(forgotten, "event_gap", &gap));
            }
            let missed = seen.unwrap_or(forgotten) - forgotten;
            for record in self.kept.iter().skip(missed as usize) {
                let _ = sender.try_send(record.clone());
            }
        }
        self.clients.push(sender);
        let mut keep_alive = interval(KEEP_ALIVE);
        keep_alive.set_missed_tick_behavior(MissedTickBehavior::Delay);
        Client {
            records,
            keep_alive,
        }
    }

    /// Forget clients that left. Stops the feed when there was none for a while.
    fn is_needed(&mut self, now: Instant) -> bool {
        self.clients.retain(|client| !client.is_closed());
        if !self.clients.is_empty() {
            self.idle_since = None;
        } else if now.duration_since(*self.idle_since.get_or_insert(now)) >= LINGER {
            self.running = false;
        }
        self.running
    }

    fn end(&mut self) {
        self.running = false;
        self.clients.clear();
    }
}

/// Copies one camera's events into its hub until nobody needs them.
struct Relay {
    devices: Arc<Devices>,
    id: String,
    hub: Arc<Hub>,
    stop: watch::Receiver<bool>,
}

/// Why a relay has no subscription at the moment.
struct Retry {
    at: Instant,
    pause: Duration,
}

impl Relay {
    async fn run(self, subscription: ManagedEventSubscription, mut identity: Identity) {
        let mut current = Some(subscription);
        let mut retry = Retry {
            at: Instant::now(),
            pause: FIRST_RETRY,
        };
        let mut since = Instant::now();
        let mut checked = Instant::now();
        let mut tick = interval(Duration::from_secs(1));
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut stop = self.stop.clone();
        let mut stopped = std::pin::pin!(async move {
            let _ = stop.wait_for(|stop| *stop).await;
        });
        loop {
            let received = async {
                match &mut current {
                    Some(subscription) => subscription.next().await,
                    None => std::future::pending().await,
                }
            };
            let lost = tokio::select! {
                biased;
                () = &mut stopped => break,
                _ = tick.tick() => {
                    let now = Instant::now();
                    if !lock(&self.hub.feed).is_needed(now) {
                        // The feed can already belong to a new relay.
                        return close(current).await;
                    }
                    if now.duration_since(checked) < IDENTITY_CHECK {
                        None
                    } else {
                        checked = now;
                        match self.devices.identity(&self.id).await {
                            Err(Failure::DeviceNotFound) => break,
                            Ok(new) if new != identity && current.is_some() => {
                                Some("device_changed")
                            }
                            // An unreadable credential does not end a
                            // subscription that works.
                            _ => None,
                        }
                    }
                }
                item = received => match item {
                    Some(Ok(event)) => {
                        self.publish(event);
                        None
                    }
                    _ => Some("subscription_lost"),
                },
            };
            if let Some(reason) = lost {
                lock(&self.hub.feed).publish("event_gap", &json!({"reason": reason}));
                close(current.take()).await;
                if reason == "device_changed" || since.elapsed() > LONGEST_RETRY {
                    retry.pause = FIRST_RETRY;
                }
                retry.at = Instant::now() + retry.pause;
            }
            if current.is_none() && Instant::now() >= retry.at {
                let subscribed = tokio::select! {
                    biased;
                    () = &mut stopped => break,
                    subscribed = subscribe(&self.devices, &self.id) => subscribed,
                };
                retry.pause = (retry.pause * 2).min(LONGEST_RETRY);
                match subscribed {
                    Ok((subscription, new)) => {
                        current = Some(subscription);
                        identity = new;
                        since = Instant::now();
                        lock(&self.hub.feed).publish("event_resumed", &json!({}));
                    }
                    Err(Failure::DeviceNotFound) => break,
                    Err(_) => retry.at = Instant::now() + retry.pause,
                }
            }
        }
        lock(&self.hub.feed).end();
        close(current).await;
    }

    fn publish(&self, event: ManagedEvent) {
        let gap = |since: &str| {
            let mut gap = json!({"reason": "subscription_recovery"});
            if !since.is_empty() {
                gap["since"] = since.into();
            }
            gap
        };
        let (name, data) = match event {
            ManagedEvent::Notification(event) => ("notification", notification("live", &event)),
            ManagedEvent::Recovered(event) => ("notification", notification("recovered", &event)),
            ManagedEvent::Snapshot(event) => ("notification", notification("snapshot", &event)),
            ManagedEvent::RecoveryResumed { through } => (
                "event_resumed",
                through.map_or_else(|| json!({}), |through| json!({"through": through})),
            ),
            ManagedEvent::RecoveryGap { since } => ("event_gap", gap(&since)),
            _ => ("event_gap", gap("")),
        };
        lock(&self.hub.feed).publish(name, &data);
    }
}

fn notification(delivery: &str, event: &QualifiedNotification) -> Value {
    let mut data = event_data(event);
    if let Some(fields) = data.as_object_mut() {
        fields.retain(|_, value| !value.is_null());
        fields.insert("delivery".to_owned(), delivery.into());
    }
    data
}

/// Subscribe with the shared session of the camera. The request limits apply to
/// this step only; waiting for events does not hold a place.
async fn subscribe(
    devices: &Devices,
    id: &str,
) -> Result<(ManagedEventSubscription, Identity), Failure> {
    let turn = devices.turn(id).await?;
    let timeout = turn.options().timeout;
    let options = ManagedEventOptions {
        pull_wait: (timeout / 2).min(Duration::from_secs(15)),
        request_timeout: timeout,
        max_recoveries: 10,
        ..ManagedEventOptions::default()
    };
    let subscription = turn
        .read(|session| {
            let options = options.clone();
            async move {
                session
                    .managed_events_recovering(options, None)
                    .await
                    .map_err(|error| error.cause.into())
            }
        })
        .await?;
    Ok((subscription, turn.identity().clone()))
}

/// Unsubscribe. A camera that does not answer drops the subscription by itself
/// when its lease ends, after a minute at most.
async fn close(subscription: Option<ManagedEventSubscription>) {
    if let Some(mut subscription) = subscription {
        let _ = timeout(CLOSE_TIMEOUT, subscription.close()).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed() -> Feed {
        let mut feed = Feed::default();
        feed.start(0xab);
        feed
    }

    fn publish(feed: &mut Feed, count: usize) {
        for _ in 0..count {
            feed.publish("notification", &json!({}));
        }
    }

    /// Event names and numbers that are waiting for a client.
    fn waiting(client: &mut Client) -> Vec<(String, u64)> {
        let mut waiting = Vec::new();
        while let Ok(record) = client.records.try_recv() {
            let text = String::from_utf8(record.to_vec()).unwrap();
            let (id, rest) = text.split_once("\nevent: ").unwrap();
            let number = id.strip_prefix("id: 00000000000000ab-").unwrap();
            let name = rest.split_once('\n').unwrap().0.to_owned();
            waiting.push((name, number.parse().unwrap()));
        }
        waiting
    }

    fn notifications(numbers: std::ops::RangeInclusive<u64>) -> Vec<(String, u64)> {
        numbers
            .map(|number| ("notification".into(), number))
            .collect()
    }

    fn gap(number: u64) -> Vec<(String, u64)> {
        vec![("event_gap".into(), number)]
    }

    #[tokio::test]
    async fn a_client_continues_where_it_stopped() {
        let mut feed = feed();
        publish(&mut feed, 5);
        assert_eq!(waiting(&mut feed.connect(None)), []);
        let mut client = feed.connect(Some("00000000000000ab-3"));
        publish(&mut feed, 1);
        assert_eq!(waiting(&mut client), notifications(4..=6));
        let mut current = feed.connect(Some("00000000000000ab-6"));
        assert_eq!(waiting(&mut current), []);
    }

    #[tokio::test]
    async fn what_is_no_longer_known_is_a_gap() {
        let mut feed = feed();
        publish(&mut feed, KEPT_RECORDS + 10);
        let last = feed.last;
        for unknown in [
            "00000000000000ab-9",
            "00000000000000ac-500",
            "00000000000000ab-99999",
            "00000000000000ab",
            "x",
            "",
        ] {
            let mut client = feed.connect(Some(unknown));
            let expected = [gap(10), notifications(11..=last)].concat();
            assert_eq!(waiting(&mut client), expected, "{unknown}");
        }
        // The gap record moves the client on, so it does not repeat.
        let mut client = feed.connect(Some("00000000000000ab-10"));
        assert_eq!(waiting(&mut client), notifications(11..=last));

        let large = json!({"text": "x".repeat(KEPT_BYTES / 2)});
        for _ in 0..3 {
            feed.publish("notification", &large);
        }
        assert!(feed.kept_bytes <= KEPT_BYTES && feed.kept.len() == 1);
    }

    #[tokio::test]
    async fn a_slow_client_is_dropped_and_the_others_miss_nothing() {
        let mut feed = feed();
        let (mut slow, mut quick) = (feed.connect(None), feed.connect(None));
        let mut received = Vec::new();
        for _ in 0..CLIENT_RECORDS + 7 {
            publish(&mut feed, 1);
            received.extend(waiting(&mut quick));
        }
        let all = notifications(1..=CLIENT_RECORDS as u64 + 7);
        assert_eq!(received, all);
        assert_eq!(waiting(&mut slow), all[..CLIENT_RECORDS]);
        assert_eq!(
            slow.records.try_recv(),
            Err(mpsc::error::TryRecvError::Disconnected)
        );
        assert_eq!(feed.clients.len(), 1);
    }

    #[tokio::test]
    async fn a_feed_lingers_and_a_later_start_is_a_gap() {
        let mut feed = feed();
        let client = feed.connect(None);
        let now = Instant::now();
        assert!(feed.is_needed(now + 2 * LINGER));
        publish(&mut feed, 1);
        drop(client);
        assert!(feed.is_needed(now + 3 * LINGER));
        assert!(feed.is_needed(now + 4 * LINGER - Duration::from_millis(1)));
        assert!(!feed.is_needed(now + 4 * LINGER));

        feed.start(0xab);
        assert_eq!(waiting(&mut feed.connect(None)), []);
        let mut client = feed.connect(Some("00000000000000ab-1"));
        assert_eq!(waiting(&mut client), gap(2));
    }
}
