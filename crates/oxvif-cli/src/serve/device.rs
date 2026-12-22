//! Access to cameras: session reuse, limits, and protection of their accounts.

use std::{
    collections::HashMap,
    future::Future,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use oxvif::{OnvifSession, health::HealthReport};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::{Instant, timeout},
};

use super::contract::Failure;
use crate::{
    Application, DeviceFailure, ErrorCode, ExecutionOptions, SecretString,
    application::{ResolvedTarget, build_http_transport},
    device_read,
};

/// How long a request waits for its turn before it is refused as busy.
pub(super) const TURN_TIMEOUT: Duration = Duration::from_secs(5);
/// A session reads the device clock once, when it is created. WS-Security
/// timestamps drift with the device clock from then on.
const SESSION_LIFETIME: Duration = Duration::from_secs(5 * 60);
/// Cameras lock an account after a few wrong passwords, typically for minutes.
const FIRST_PAUSE: Duration = Duration::from_secs(60);
const LONGEST_PAUSE: Duration = Duration::from_secs(15 * 60);

/// Where a session connects and as whom. Any change replaces the session.
#[derive(Clone, Eq, PartialEq)]
pub(super) struct Identity {
    target: String,
    username: Option<String>,
    password: Option<SecretString>,
}

impl Identity {
    fn of(resolved: &ResolvedTarget) -> Self {
        Self {
            target: resolved.target.clone(),
            username: resolved.username.clone(),
            password: resolved.password.clone(),
        }
    }
}

/// Stops sending a login that the camera refused, until the pause ends or the
/// login changes.
#[derive(Default)]
struct RefusedLogin(Option<(Identity, Instant, Duration)>);

impl RefusedLogin {
    fn is_paused(&self, identity: &Identity, now: Instant) -> bool {
        matches!(&self.0, Some((refused, until, _)) if refused == identity && now < *until)
    }

    fn refused(&mut self, identity: &Identity, now: Instant) {
        let pause = match &self.0 {
            Some((refused, _, pause)) if refused == identity => (*pause * 2).min(LONGEST_PAUSE),
            _ => FIRST_PAUSE,
        };
        self.0 = Some((identity.clone(), now + pause, pause));
    }

    fn accepted(&mut self) {
        self.0 = None;
    }
}

#[derive(Clone)]
struct OpenSession {
    identity: Identity,
    session: OnvifSession,
    created: Instant,
}

struct Slot {
    running: Arc<Semaphore>,
    /// Held while a session is created, so that waiting requests share it.
    login: tokio::sync::Mutex<Login>,
    /// The snapshot server of a camera can keep its own accounts.
    image_login: Mutex<RefusedLogin>,
}

#[derive(Default)]
struct Login {
    open: Option<OpenSession>,
    refused: RefusedLogin,
}

/// Every registered camera, reached through one session each.
pub(super) struct Devices {
    application: Arc<Application>,
    options: ExecutionOptions,
    max_per_device: usize,
    running: Arc<Semaphore>,
    /// Places among the running ones for requests about many cameras. They would
    /// otherwise take all of them, and the others would be refused as busy.
    many: Arc<Semaphore>,
    slots: Mutex<HashMap<String, Arc<Slot>>>,
}

impl Devices {
    pub(super) fn new(
        application: Arc<Application>,
        options: ExecutionOptions,
        max_per_device: usize,
        max_concurrent: usize,
    ) -> Self {
        Self {
            application,
            options,
            max_per_device,
            running: Arc::new(Semaphore::new(max_concurrent)),
            many: Arc::new(Semaphore::new((max_concurrent / 2).max(1))),
            slots: Mutex::default(),
        }
    }

    /// Run a registry or credential operation, which may block on a lock file
    /// or on the operating system.
    pub(super) async fn application<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&Application) -> Result<T, crate::AppError> + Send + 'static,
    ) -> Result<T, Failure> {
        let application = self.application.clone();
        tokio::task::spawn_blocking(move || operation(&application))
            .await
            .map_err(|_| Failure::Service(ErrorCode::Internal))?
            .map_err(Into::into)
    }

    /// Wait for a turn on one registered device. Its address and login are read
    /// again for every request, so changes need no restart.
    pub(super) async fn turn(&self, id: &str) -> Result<Turn<'_>, Failure> {
        self.turn_within(id, TURN_TIMEOUT).await
    }

    /// Wait for a turn as long as it takes, for one of many cameras in one request.
    pub(super) async fn patient_turn(&self, id: &str) -> Result<Turn<'_>, Failure> {
        let place = self.many.clone().acquire_owned().await;
        let mut turn = self.turn_within(id, Duration::MAX).await?;
        turn.permits.extend(place);
        Ok(turn)
    }

    pub(super) fn free_places(&self) -> usize {
        self.running.available_permits()
    }

    async fn turn_within(&self, id: &str, patience: Duration) -> Result<Turn<'_>, Failure> {
        let resolved = self.resolve(id).await?;
        let slot = self
            .slots()
            .entry(id.to_owned())
            .or_insert_with(|| {
                Arc::new(Slot {
                    running: Arc::new(Semaphore::new(self.max_per_device)),
                    login: tokio::sync::Mutex::default(),
                    image_login: Mutex::default(),
                })
            })
            .clone();
        // The device limit comes first: requests that queue for one slow camera
        // must not hold the places of the others.
        let permits = timeout(patience, async {
            let device = slot.running.clone().acquire_owned().await;
            (device, self.running.clone().acquire_owned().await)
        })
        .await
        .map_err(|_| Failure::busy())?;
        let (Ok(device), Ok(global)) = permits else {
            return Err(Failure::busy());
        };
        Ok(Turn {
            devices: self,
            identity: Identity::of(&resolved),
            resolved,
            slot,
            permits: vec![device, global],
        })
    }

    /// Drop all sessions and login pauses. A simulated camera can be told to refuse
    /// a login, and the pause after that must not reach the next test.
    pub(super) fn forget_all(&self) {
        self.slots().clear();
    }

    /// Address and login of a registered device as they are now.
    pub(super) async fn identity(&self, id: &str) -> Result<Identity, Failure> {
        Ok(Identity::of(&self.resolve(id).await?))
    }

    async fn resolve(&self, id: &str) -> Result<ResolvedTarget, Failure> {
        let requested = id.to_owned();
        let resolved = self
            .application(move |application| application.resolve_device(&requested))
            .await;
        if matches!(resolved, Err(Failure::DeviceNotFound)) {
            self.slots().remove(id);
        }
        resolved
    }

    fn slots(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Slot>>> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Permission to talk to one device for the length of one request.
pub(super) struct Turn<'a> {
    devices: &'a Devices,
    identity: Identity,
    resolved: ResolvedTarget,
    slot: Arc<Slot>,
    permits: Vec<OwnedSemaphorePermit>,
}

impl Turn<'_> {
    pub(super) fn options(&self) -> &ExecutionOptions {
        &self.devices.options
    }

    pub(super) fn identity(&self) -> &Identity {
        &self.identity
    }

    /// Read from the device, with a new session if the one at hand is refused:
    /// it may hold an outdated clock offset or an outdated login.
    pub(super) async fn read<T, F>(
        &self,
        operation: impl Fn(OnvifSession) -> F,
    ) -> Result<T, Failure>
    where
        F: Future<Output = Result<T, Failure>>,
    {
        let (session, reused) = self.session(None).await?;
        let result = self.bounded(operation(session.session.clone())).await;
        if reused && result.as_ref().is_err_and(Failure::is_auth_rejected) {
            let (session, _) = self.session(Some(session.created)).await?;
            return self.bounded(operation(session.session)).await;
        }
        result
    }

    /// Run the health check. The login is confirmed first, because the check
    /// would send a wrong one dozens of times.
    pub(super) async fn health(&self) -> Result<HealthReport, Failure> {
        if self.identity.password.is_some() {
            self.read(|session| async move { Ok(session.get_device_info().await?) })
                .await?;
        } else {
            self.session(None).await?;
        }
        let check = device_read::health_check(&self.resolved, self.options(), self.transport()?);
        self.bounded(async { Ok(check.run().await) }).await
    }

    /// Download a snapshot image, returning its bytes and signature name.
    pub(super) async fn image(&self, uri: &str) -> Result<(Vec<u8>, &'static str), Failure> {
        let has_login = self.identity.password.is_some();
        if has_login && self.image_login().is_paused(&self.identity, Instant::now()) {
            return Err(Failure::auth_rejected());
        }
        let result = device_read::snapshot_image(uri, &self.resolved, self.options())
            .await
            .map_err(|error| Failure::from(DeviceFailure::from(&error)));
        match &result {
            Ok(_) => self.image_login().accepted(),
            Err(failure) if has_login && failure.is_auth_rejected() => {
                self.image_login().refused(&self.identity, Instant::now());
            }
            Err(_) => {}
        }
        result
    }

    /// Return the shared session, or replace it when it is missing, expired,
    /// for another login, or the `refused` one. The flag tells whether the
    /// session existed before this call.
    async fn session(&self, refused: Option<Instant>) -> Result<(OpenSession, bool), Failure> {
        let mut login = self.slot.login.lock().await;
        if let Some(open) = &login.open
            && open.identity == self.identity
            && open.created.elapsed() < SESSION_LIFETIME
            && refused != Some(open.created)
        {
            return Ok((open.clone(), true));
        }
        login.open = None;
        if login.refused.is_paused(&self.identity, Instant::now()) {
            return Err(Failure::auth_rejected());
        }
        match self.connect().await {
            Ok(session) => {
                login.refused.accepted();
                let open = OpenSession {
                    identity: self.identity.clone(),
                    session,
                    created: Instant::now(),
                };
                login.open = Some(open.clone());
                Ok((open, false))
            }
            Err(failure) => {
                if failure.is_auth_rejected() && self.identity.password.is_some() {
                    login.refused.refused(&self.identity, Instant::now());
                }
                Err(failure)
            }
        }
    }

    /// Open a session and confirm its login with one read. Many cameras answer
    /// the first requests of a session without checking it, and a later refusal
    /// could then mean either a wrong password or a missing permission.
    async fn connect(&self) -> Result<OnvifSession, Failure> {
        let builder =
            device_read::session_builder(&self.resolved, self.options(), self.transport()?);
        self.bounded(async {
            let session = builder.build().await?;
            if self.identity.password.is_some() {
                session.get_device_info().await?;
            }
            Ok(session)
        })
        .await
    }

    fn transport(&self) -> Result<Arc<dyn oxvif::transport::Transport>, Failure> {
        Ok(build_http_transport(
            self.options(),
            self.resolved.username.as_deref(),
            self.resolved.password(),
        )?)
    }

    fn image_login(&self) -> std::sync::MutexGuard<'_, RefusedLogin> {
        self.slot
            .image_login
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    async fn bounded<T>(
        &self,
        operation: impl Future<Output = Result<T, Failure>>,
    ) -> Result<T, Failure> {
        timeout(self.options().timeout, operation)
            .await
            .unwrap_or_else(|elapsed| Err(DeviceFailure::from(elapsed).into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(password: &str) -> Identity {
        Identity {
            target: "http://192.0.2.1/onvif".into(),
            username: Some("viewer".into()),
            password: Some(SecretString::new(password).unwrap()),
        }
    }

    #[test]
    fn a_refused_login_pauses_longer_each_time_and_a_new_one_never_waits() {
        let start = Instant::now();
        let (wrong, corrected) = (identity("wrong-71"), identity("right-72"));
        let mut login = RefusedLogin::default();
        assert!(!login.is_paused(&wrong, start));

        let mut now = start;
        for seconds in [60, 120, 240, 480, 900, 900] {
            login.refused(&wrong, now);
            assert!(login.is_paused(&wrong, now + Duration::from_secs(seconds - 1)));
            assert!(!login.is_paused(&corrected, now));
            now += Duration::from_secs(seconds);
            assert!(!login.is_paused(&wrong, now), "{seconds}");
        }

        login.refused(&corrected, now);
        assert!(login.is_paused(&corrected, now + Duration::from_secs(59)));
        assert!(!login.is_paused(&corrected, now + Duration::from_secs(60)));
        login.accepted();
        assert!(!login.is_paused(&corrected, now));
    }
}
