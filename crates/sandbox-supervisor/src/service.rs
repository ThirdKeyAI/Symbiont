//! A separate process owns Docker creation and durable recovery. A disconnected
//! caller cannot abandon an in-flight create or extend a container's lifetime.
use crate::{
    protocol::{self, Create, Reply, Request, IMPLEMENTATION, LABEL, VERSION},
    store::{valid_container_id, Phase, Record, Store},
};
use anyhow::Context;
use serde::Deserialize;
use std::{
    collections::{HashMap, HashSet},
    io::Write,
    os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt},
    path::Path,
    process::Stdio,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, BufReader},
    net::{UnixListener, UnixStream},
    process::{Child, Command},
    task::JoinSet,
    time::{sleep_until, timeout},
};

#[cfg(target_os = "linux")]
#[path = "host_worker.rs"]
mod host_worker;
#[cfg(target_os = "linux")]
#[path = "virtual_machine.rs"]
mod virtual_machine;

const MAX_CONNECTIONS: usize = 32;
const CLIENT_WAIT: Duration = Duration::from_secs(5);
const DOCKER_WAIT: Duration = Duration::from_secs(15);
const CREATE_WAIT: Duration = Duration::from_secs(30);
const STREAM_LIMIT: usize = 64 * 1024;
/// How long a creation with no known outcome must stay absent before its
/// lease is released. While the service lives, its client is gone by then
/// (killed at `CREATE_WAIT` at the latest), so this bounds how late a request
/// still held by the daemon may surface. A client that outlived a killed
/// service has no such limit, and nothing bounds the daemon: the released
/// lease stays watched for `RELEASED_WATCH`.
const ABSENCE_GRACE: Duration = Duration::from_secs(60);
/// How long a lease released without a known creation outcome stays watched
/// for a container that surfaces after its record is gone.
const RELEASED_WATCH: Duration = Duration::from_secs(600);

pub(crate) struct State {
    store: Arc<Mutex<Store>>,
    active: Mutex<HashSet<uuid::Uuid>>,
    /// When each unresolved creation was first observed without a container.
    absent: Mutex<HashMap<uuid::Uuid, Instant>>,
    host: Option<Arc<crate::host::HostProfile>>,
    #[cfg(target_os = "linux")]
    delegated: Option<Arc<crate::delegated::Group>>,
}
impl State {
    pub(crate) async fn storage<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Store) -> anyhow::Result<T> + Send + 'static,
    ) -> anyhow::Result<T> {
        let store = self.store.clone();
        tokio::task::spawn_blocking(move || {
            let store = store
                .lock()
                .map_err(|_| anyhow::anyhow!("lease store lock poisoned"))?;
            work(&store)
        })
        .await
        .context("lease storage task failed")?
    }
    async fn write(&self, record: &Record) -> anyhow::Result<()> {
        let record = record.clone();
        self.storage(move |s| s.write(&record)).await
    }
    async fn forget(&self, lease: uuid::Uuid) -> anyhow::Result<()> {
        self.observed(lease);
        self.storage(move |s| s.remove(lease)).await
    }
    /// A container was seen, or the lease is gone: restart its absence clock.
    fn observed(&self, lease: uuid::Uuid) {
        if let Ok(mut absent) = self.absent.lock() {
            absent.remove(&lease);
        }
    }
    /// `now` must have been read before the lookups that found the lease
    /// absent, so that their answers are never older than the clock.
    fn absence_outlasted_grace(&self, lease: uuid::Uuid, now: Instant) -> anyhow::Result<bool> {
        let mut absent = self
            .absent
            .lock()
            .map_err(|_| anyhow::anyhow!("lease registry poisoned"))?;
        Ok(outlasted_grace(&mut absent, lease, now))
    }
}

/// Seconds since the Unix epoch. A released lease is timed by the wall
/// clock because the watch must outlive the service.
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// Whether the watch of a lease released at `since` has ended. A clock that
/// moved backwards keeps the watch.
fn watch_ended(since: u64, now: u64) -> bool {
    now.saturating_sub(since) >= RELEASED_WATCH.as_secs()
}

/// Records the first time a lease was seen absent and reports whether that
/// absence has lasted the whole grace period.
fn outlasted_grace(
    absent: &mut HashMap<uuid::Uuid, Instant>,
    lease: uuid::Uuid,
    now: Instant,
) -> bool {
    let first = *absent.entry(lease).or_insert(now);
    now.saturating_duration_since(first) >= ABSENCE_GRACE
}

struct Active {
    state: Arc<State>,
    lease: uuid::Uuid,
}
impl Drop for Active {
    fn drop(&mut self) {
        if let Ok(mut active) = self.state.active.lock() {
            active.remove(&self.lease);
        }
    }
}

/// Run one service under an exclusive private-directory lock. Existing services
/// win startup races; their socket is never replaced by a second process.
pub async fn serve(root: &Path, persistent: bool) -> anyhow::Result<()> {
    serve_configured(root, persistent, None, false).await
}

#[cfg(target_os = "linux")]
pub async fn serve_host(profile: crate::host::HostProfile) -> anyhow::Result<()> {
    let root = profile.state_dir.clone();
    serve_configured(&root, true, Some(Arc::new(profile)), false).await
}

#[cfg(target_os = "linux")]
pub async fn serve_delegated(root: &Path) -> anyhow::Result<()> {
    serve_configured(root, true, None, true).await
}

#[cfg(target_os = "linux")]
pub(crate) async fn reap_host(profile: crate::host::HostProfile) -> anyhow::Result<()> {
    let store = Store::open(&profile.state_dir)?
        .context("host supervisor is still running; refusing concurrent recovery")?;
    let records = store.records()?;
    let state = State {
        store: Arc::new(Mutex::new(store)),
        active: Mutex::new(HashSet::new()),
        absent: Mutex::new(HashMap::new()),
        host: Some(Arc::new(profile)),
        delegated: None,
    };
    for record in records {
        crate::host::reconcile_jail(&state, &record).await?;
    }
    Ok(())
}

async fn serve_configured(
    root: &Path,
    persistent: bool,
    host: Option<Arc<crate::host::HostProfile>>,
    delegated: bool,
) -> anyhow::Result<()> {
    #[cfg(not(target_os = "linux"))]
    anyhow::ensure!(!delegated, "delegated workers require Linux");
    #[cfg(target_os = "linux")]
    let delegated = if delegated {
        Some(Arc::new(crate::delegated::service_group()?))
    } else {
        None
    };
    let Some(store) = Store::open(root)? else {
        return Ok(());
    };
    store.records()?; // Malformed durable state prevents new execution.
                      // SAFETY: geteuid has no memory preconditions.
    let client_uid = host
        .as_ref()
        .map_or_else(|| unsafe { libc::geteuid() }, |h| h.client_uid);
    let socket = protocol::socket_path(root)?;
    match std::fs::symlink_metadata(&socket) {
        Ok(metadata) => {
            // SAFETY: geteuid has no memory preconditions.
            if !metadata.file_type().is_socket() || metadata.uid() != client_uid {
                anyhow::bail!("unexpected entry at supervisor socket path");
            }
            std::fs::remove_file(&socket)?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    let listener = UnixListener::bind(&socket)?;
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))?;
    if host.is_some() {
        let name = std::ffi::CString::new(socket.as_os_str().as_encoded_bytes())?;
        // SAFETY: the root-owned directory prevents path replacement.
        if unsafe { libc::chown(name.as_ptr(), client_uid, 0) } != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        std::fs::set_permissions(root, std::fs::Permissions::from_mode(0o711))?;
    }
    let state = Arc::new(State {
        store: Arc::new(Mutex::new(store)),
        active: Mutex::new(HashSet::new()),
        absent: Mutex::new(HashMap::new()),
        host,
        #[cfg(target_os = "linux")]
        delegated,
    });
    let mut clients = JoinSet::new();
    let mut recovery = JoinSet::new();
    let mut reaper = tokio::time::interval(Duration::from_secs(1));
    let mut idle = Instant::now();
    let mut recovery_cursor = 0usize;
    #[cfg(target_os = "linux")]
    if state.host.is_some() || state.delegated.is_some() {
        crate::host::notify("READY=1\nWATCHDOG=1")?;
    }
    loop {
        tokio::select! {
            accepted=listener.accept() => {
                let (mut stream,_)=accepted?;
                // A worker never gets this socket. Peer credentials also prevent
                // a differently owned process from impersonating the runtime.
                // SAFETY: geteuid has no memory preconditions.
                if stream.peer_cred()?.uid()!=client_uid { continue; }
                if clients.len()>=MAX_CONNECTIONS {
                    let _=timeout(CLIENT_WAIT,reply(&mut stream,&Reply::Failed { message:"supervisor connection capacity exhausted".into() })).await;
                    continue;
                }
                idle=Instant::now();
                let state=state.clone();
                clients.spawn(async move { handle(stream,state).await });
            }
            Some(result)=clients.join_next(), if !clients.is_empty() => {
                report_task(result);
            }
            Some(result)=recovery.join_next(), if !recovery.is_empty() => { report_task(result); }
            _=reaper.tick() => {
                #[cfg(target_os = "linux")]
                if state.host.is_some() || state.delegated.is_some() { crate::host::notify("WATCHDOG=1")?; }
                let mut records=state.storage(|s| {
                    if let Err(error) = crate::staging::reap(&s.root) { eprintln!("staging recovery retained unresolved data: {error}"); }
                    s.records()
                }).await?;
                records.sort_by_key(|record| record.lease);
                for _ in 0..records.len() {
                    if recovery.len() >= MAX_CONNECTIONS { break; }
                    recovery_cursor %= records.len();
                    let record = &records[recovery_cursor];
                    recovery_cursor += 1;
                    let inserted=state.active.lock().map_err(|_| anyhow::anyhow!("lease registry poisoned"))?.insert(record.lease);
                    if inserted {
                        let active=Active { state:state.clone(),lease:record.lease };
                        let record=record.clone();
                        recovery.spawn(async move { reconcile(&active.state,&record).await.map(|_| ()) });
                    }
                }
                // A released lease whose creation outcome was unknown stays
                // watched: a container that surfaces for it is removed.
                let late=state.storage(|s| s.released()).await?;
                let watching=!late.is_empty();
                for record in late {
                    if recovery.len() >= MAX_CONNECTIONS { break; }
                    let inserted=state.active.lock().map_err(|_| anyhow::anyhow!("lease registry poisoned"))?.insert(record.lease);
                    if inserted {
                        let active=Active { state:state.clone(),lease:record.lease };
                        recovery.spawn(async move { sweep(&active.state,&record).await });
                    }
                }
                if !persistent && !watching && clients.is_empty() && recovery.is_empty() && records.is_empty() && idle.elapsed()>=Duration::from_secs(3) { break; }
            }
        }
    }
    std::fs::remove_file(socket)?;
    Ok(())
}

fn report_task(result: Result<anyhow::Result<()>, tokio::task::JoinError>) {
    match result {
        Ok(Ok(())) => {}
        Ok(Err(error)) => eprintln!("sandbox supervisor operation failed: {error}"),
        Err(error) => eprintln!("sandbox supervisor task failed: {error}"),
    }
}

async fn reply(writer: &mut (impl AsyncWrite + Unpin), value: &Reply) -> anyhow::Result<()> {
    timeout(CLIENT_WAIT, protocol::write_frame(writer, value))
        .await
        .context("supervisor response timed out")?
}

async fn handle(stream: UnixStream, state: Arc<State>) -> anyhow::Result<()> {
    let (reader, mut writer) = stream.into_split();
    let mut reader = BufReader::new(reader);
    let request = timeout(CLIENT_WAIT, protocol::read_frame::<Request>(&mut reader)).await??;
    let spec = match request {
        Some(Request::Ping {
            version,
            implementation,
        }) if version == VERSION && implementation == IMPLEMENTATION => {
            reply(
                &mut writer,
                &Reply::Ready {
                    version: VERSION,
                    implementation: IMPLEMENTATION.into(),
                    jailed_vms: state.host.is_some(),
                    delegated_workers: {
                        #[cfg(target_os = "linux")]
                        {
                            state.delegated.is_some()
                        }
                        #[cfg(not(target_os = "linux"))]
                        {
                            false
                        }
                    },
                },
            )
            .await?;
            return Ok(());
        }
        Some(Request::Create(spec)) => spec,
        Some(Request::Inspect {
            version,
            implementation,
            lease,
        }) if version == VERSION && implementation == IMPLEMENTATION => {
            let result = match lease {
                Some(lease) => crate::inspection::usage(state, lease)
                    .await
                    .map(|measurement| Reply::Measurement { measurement }),
                None => crate::inspection::capacity(&state)
                    .await
                    .map(|snapshot| Reply::Capacity { snapshot }),
            };
            reply(
                &mut writer,
                &result.unwrap_or_else(|error| Reply::Failed {
                    message: error.to_string(),
                }),
            )
            .await?;
            return Ok(());
        }
        Some(Request::CreateVm(spec)) => {
            #[cfg(target_os = "linux")]
            return virtual_machine::handle(reader, writer, state, *spec).await;
            #[cfg(not(target_os = "linux"))]
            {
                let _ = spec;
                anyhow::bail!("VM supervision requires Linux");
            }
        }
        Some(Request::CreateHost(spec)) => {
            #[cfg(target_os = "linux")]
            return host_worker::handle(reader, writer, state, *spec).await;
            #[cfg(not(target_os = "linux"))]
            {
                let _ = spec;
                anyhow::bail!("delegated workers require Linux");
            }
        }
        _ => anyhow::bail!("invalid supervisor initial request"),
    };
    if let Err(error) = spec.validate() {
        reply(
            &mut writer,
            &Reply::Failed {
                message: error.to_string(),
            },
        )
        .await?;
        return Ok(());
    }
    let started = Instant::now();
    if state.host.is_some() {
        reply(
            &mut writer,
            &Reply::Failed {
                message: "jailed VM host service accepts only approved Firecracker requests".into(),
            },
        )
        .await?;
        return Ok(());
    }
    let lifetime = started + Duration::from_millis(spec.lifetime_ms);
    let startup = started + Duration::from_millis(spec.startup_ms);
    let mut record = Record::from_request(&spec);
    let inserted = state
        .active
        .lock()
        .map_err(|_| anyhow::anyhow!("lease registry poisoned"))?
        .insert(spec.lease);
    if !inserted {
        anyhow::bail!("lease already active");
    }
    let _active = Active {
        state: state.clone(),
        lease: spec.lease,
    };
    let registration = record.clone();
    if let Err(error) = state
        .storage(move |s| {
            let _pins = crate::staging::pin(&s.root, &registration.staging)?;
            s.insert(&registration)
        })
        .await
    {
        reply(
            &mut writer,
            &Reply::Failed {
                message: error.to_string(),
            },
        )
        .await?;
        return Ok(());
    }
    if reply(&mut writer, &Reply::Registered { lease: spec.lease })
        .await
        .is_err()
    {
        // The create process has not been started, so absence is definitive.
        state.forget(spec.lease).await?;
        return Ok(());
    }
    let root = state
        .storage(|s| {
            s.check_identity()?;
            Ok(s.root.clone())
        })
        .await?;
    let mut creation = tokio::spawn(async move { create_container(&spec, &root).await });
    let mut disconnected = Box::pin(protocol::read_frame::<Request>(&mut reader));
    let mut cancelled = false;
    let created = tokio::select! {
        biased;
        _=&mut disconnected => { cancelled=true; creation.await },
        _=sleep_until(startup.into()) => { cancelled=true; creation.await },
        result=&mut creation => result,
    };
    let id = match created {
        Ok(Ok(id)) => id,
        result => {
            let (rejected, message) = match result {
                Ok(Err(CreateFailure::Rejected(message))) => (true, message),
                Ok(Err(CreateFailure::Unknown(message))) => (false, message),
                Err(e) => (false, format!("creation owner failed: {e}")),
                Ok(Ok(_)) => unreachable!(),
            };
            // A definitive rejection created nothing. Once the daemon confirms
            // that, the lease is released instead of holding admission.
            if rejected && matches!(absent(&record).await, Ok(true)) {
                state.forget(record.lease).await?;
                let _ = reply(
                    &mut writer,
                    &Reply::Failed {
                        message: format!("container creation failed: {message}"),
                    },
                )
                .await;
                let _ = reply(&mut writer, &Reply::Closed {}).await;
                return Ok(());
            }
            record.state = Phase::Uncertain;
            state.write(&record).await?;
            let _ = reply(
                &mut writer,
                &Reply::Failed {
                    message: format!(
                        "container creation failed; durable cleanup retained: {message}"
                    ),
                },
            )
            .await;
            if reconcile(&state, &record).await? {
                let _ = reply(&mut writer, &Reply::Closed {}).await;
            }
            return Ok(());
        }
    };
    record.state = Phase::Created {
        container_id: id.clone(),
    };
    state.write(&record).await?;
    let ready = inspect(&record).await.and_then(|inspection| {
        let inspection = inspection
            .ok_or_else(|| anyhow::anyhow!("created container disappeared before verification"))?;
        let resources = record
            .resources
            .ok_or_else(|| anyhow::anyhow!("container has no admission reservation"))?;
        if inspection.memory_bytes == 0
            || inspection.memory_bytes > resources.memory_bytes
            || inspection.cpu_nanos == 0
            || inspection.cpu_nanos > resources.cpu_nanos
        {
            anyhow::bail!("actual Docker limits exceed the shared admission reservation");
        }
        if inspection.mounts.iter().any(|mount| {
            !matches!(
                mount.get("Type").and_then(|v| v.as_str()),
                Some("bind" | "tmpfs")
            )
        }) {
            anyhow::bail!(
                "Docker image declares an unapproved volume; use explicit bounded mounts"
            );
        }
        Ok(())
    });
    let ready = ready.and_then(|()| {
        if cancelled || Instant::now() >= startup || Instant::now() >= lifetime {
            anyhow::bail!("container initialization cancelled or timed out");
        }
        Ok(())
    });
    match ready {
        Ok(()) => {
            if reply(&mut writer, &Reply::Created { id }).await.is_ok() {
                tokio::select! { biased; _=&mut disconnected=>{}, _=sleep_until(lifetime.into())=>{} }
            }
        }
        Err(error) => {
            let _ = reply(
                &mut writer,
                &Reply::Failed {
                    message: error.to_string(),
                },
            )
            .await;
        }
    }
    if reconcile(&state, &record).await? {
        let _ = reply(&mut writer, &Reply::Closed {}).await;
    }
    Ok(())
}

/// Why a creation attempt returned no container ID.
#[derive(Debug)]
enum CreateFailure {
    /// The client never started, or the daemon answered the request with a
    /// refusal. Nothing was created and nothing can appear later.
    Rejected(String),
    /// No answer proves the outcome; the container may still appear.
    Unknown(String),
}

/// True when the Docker client reports the daemon's own refusal, or that it
/// never reached a daemon. A failure in transit, after which the daemon may
/// still act on a request it received, never matches.
fn daemon_rejected(stderr: &str) -> bool {
    const IN_TRANSIT: [&str; 6] = [
        "deadline exceeded",
        "context canceled",
        "connection reset",
        "broken pipe",
        "i/o timeout",
        "EOF",
    ];
    (stderr.contains("Error response from daemon")
        || stderr.contains("Cannot connect to the Docker daemon"))
        && !IN_TRANSIT.iter().any(|marker| stderr.contains(marker))
}

fn environment_file(spec: &Create, root: &Path) -> anyhow::Result<tempfile::NamedTempFile> {
    let mut file = tempfile::Builder::new()
        .prefix(".environment-")
        .tempfile_in(root)?;
    file.as_file()
        .set_permissions(std::fs::Permissions::from_mode(0o600))?;
    for (key, value) in &spec.environment {
        writeln!(file, "{key}={value}")?;
    }
    file.flush()?;
    Ok(file)
}

async fn create_container(spec: &Create, root: &Path) -> Result<String, CreateFailure> {
    let mut command = daemon_command(&Record::from_request(spec));
    let mut arguments = spec.arguments.clone();
    arguments.splice(4..4, ["--label".into(), format!("{LABEL}={}", spec.lease)]);
    // The independent process owns this file for the entire client request.
    // Values are never exposed in process argv or persisted in lease records.
    let environment = if spec.environment.is_empty() {
        None
    } else {
        // Nothing has reached the daemon yet, so this failure is definitive.
        let file = environment_file(spec, root).map_err(|e| {
            CreateFailure::Rejected(format!("container environment staging failed: {e}"))
        })?;
        arguments.splice(
            4..4,
            [
                "--env-file".into(),
                file.path().to_string_lossy().into_owned(),
            ],
        );
        Some(file)
    };
    command.args(arguments);
    // Caller expiry never drops this request. A hard client failure instead
    // leaves an uncertain record for the service's durable reconciliation loop.
    let child = command
        .spawn()
        .map_err(|e| CreateFailure::Rejected(format!("Docker client did not start: {e}")))?;
    let output = match timeout(CREATE_WAIT, finish(child)).await {
        Ok(Ok(output)) => output,
        Ok(Err(e)) => {
            return Err(CreateFailure::Unknown(format!(
                "Docker create client failed: {e}"
            )))
        }
        Err(_) => {
            return Err(CreateFailure::Unknown(
                "Docker create client timed out".into(),
            ))
        }
    };
    drop(environment);
    let id = output.stdout.trim();
    if output.success && valid_container_id(id) {
        return Ok(id.into());
    }
    let message = format!("Docker create failed: {}", output.stderr);
    Err(
        if !output.success && !valid_container_id(id) && daemon_rejected(&output.stderr) {
            CreateFailure::Rejected(message)
        } else {
            CreateFailure::Unknown(message)
        },
    )
}

/// True only when the daemon confirms that no container carries this lease,
/// by its reserved name and by its ownership label.
async fn absent(record: &Record) -> anyhow::Result<bool> {
    Ok(inspect(record).await?.is_none() && label_absent(record).await?)
}

async fn label_absent(record: &Record) -> anyhow::Result<bool> {
    let (label, value) = record.expected_label();
    let filter = format!("label={label}={value}");
    let mut command = daemon_command(record);
    command.args(["ps", "--all", "--quiet", "--no-trunc", "--filter", &filter]);
    let output = timeout(DOCKER_WAIT, collect(command))
        .await
        .context("Docker lease lookup timed out")??;
    if !output.success {
        anyhow::bail!("Docker lease lookup failed: {}", output.stderr);
    }
    Ok(output.stdout.trim().is_empty())
}

#[derive(Deserialize)]
struct Inspection {
    id: String,
    labels: std::collections::HashMap<String, String>,
    mounts: Vec<serde_json::Value>,
    memory_bytes: u64,
    cpu_nanos: u64,
}

async fn inspect(record: &Record) -> anyhow::Result<Option<Inspection>> {
    let target = match &record.state {
        Phase::Created { container_id } => container_id.as_str(),
        _ => record.name.as_str(),
    };
    let mut command = daemon_command(record);
    command.args([
        "inspect",
        "--type",
        "container",
        "--format",
        r#"{"id":"{{.Id}}","labels":{{json .Config.Labels}},"mounts":{{json .Mounts}},"memory_bytes":{{.HostConfig.Memory}},"cpu_nanos":{{.HostConfig.NanoCpus}}}"#,
        target,
    ]);
    let output = timeout(DOCKER_WAIT, collect(command))
        .await
        .context("Docker inspection timed out")??;
    if !output.success {
        if output.stderr.contains("No such container") || output.stderr.contains("No such object") {
            return Ok(None);
        }
        anyhow::bail!("Docker inspection failed: {}", output.stderr);
    }
    let inspection: Inspection =
        serde_json::from_str(output.stdout.trim()).context("invalid Docker inspection")?;
    let (label, value) = record.expected_label();
    if !valid_container_id(&inspection.id) || inspection.labels.get(&label) != Some(&value) {
        anyhow::bail!("container ownership does not match the durable lease");
    }
    if let Phase::Created { container_id } = &record.state {
        if &inspection.id != container_id {
            anyhow::bail!("container identity changed");
        }
    }
    Ok(Some(inspection))
}

/// Unknown creation is resolved after its owned container is observed and
/// removed. A missing name alone never clears a potentially delayed request:
/// the lease is released only after the daemon has confirmed, by name and by
/// label, that nothing carries it for the whole of `ABSENCE_GRACE`. The grace
/// is a timing assumption about the daemon, not a guarantee, so the released
/// lease stays watched and `sweep` removes a container that surfaces later.
async fn reconcile(state: &State, record: &Record) -> anyhow::Result<bool> {
    if matches!(
        record.state,
        Phase::HostCreating { .. } | Phase::HostCreated { .. }
    ) {
        #[cfg(target_os = "linux")]
        return host_worker::reconcile(state, record).await;
        #[cfg(not(target_os = "linux"))]
        anyhow::bail!("delegated recovery requires Linux");
    }
    if matches!(record.state, Phase::VmCreating | Phase::VmCreated { .. }) {
        #[cfg(target_os = "linux")]
        return virtual_machine::reconcile(state, record).await;
        #[cfg(not(target_os = "linux"))]
        anyhow::bail!("VM recovery requires Linux");
    }
    // Read before the lookups: a container that surfaces after an answer
    // was given must not be covered by a clock that is read later.
    let now = Instant::now();
    if let Some(inspection) = inspect(record).await? {
        remove_container(record, &inspection.id).await?;
        state.forget(record.lease).await?;
        return Ok(true);
    }
    if matches!(record.state, Phase::Created { .. }) {
        state.forget(record.lease).await?;
        return Ok(true);
    }
    if matches!(record.state, Phase::Creating | Phase::Uncertain) {
        if !label_absent(record).await? {
            state.observed(record.lease);
            return Ok(false);
        }
        if state.absence_outlasted_grace(record.lease, now)? {
            state.observed(record.lease);
            let record = record.clone();
            state
                .storage(move |s| s.release(&record, unix_now()))
                .await?;
            return Ok(true);
        }
    }
    Ok(false)
}

async fn remove_container(record: &Record, id: &str) -> anyhow::Result<()> {
    let mut command = daemon_command(record);
    command.args(["rm", "--force", "--volumes", id]);
    let output = timeout(DOCKER_WAIT, collect(command))
        .await
        .context("Docker container removal timed out")??;
    if !output.success && !output.stderr.contains("No such container") {
        anyhow::bail!("Docker container removal failed: {}", output.stderr);
    }
    Ok(())
}

/// Removes the container of a lease that was released without a known
/// creation outcome, if the delayed request produced one after all. Nobody
/// was ever told its ID, so it cannot have been started by the runtime. The
/// watch ends when a container was removed (one lease has one create
/// request, so nothing else can surface) or when its time is up.
async fn sweep(state: &State, record: &Record) -> anyhow::Result<()> {
    let Phase::Released { since } = record.state else {
        return Ok(());
    };
    // Read before the lookup, so its answer is never older than the clock.
    let ended = watch_ended(since, unix_now());
    let found = inspect(record).await?;
    if let Some(inspection) = &found {
        remove_container(record, &inspection.id).await?;
    }
    if found.is_some() || ended {
        state.forget(record.lease).await?;
    }
    Ok(())
}

pub(crate) fn daemon_command(record: &Record) -> Command {
    let mut command = Command::new(&record.docker_binary);
    command
        .env_clear()
        .envs(&record.docker_environment)
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}
pub(crate) struct Output {
    pub(crate) success: bool,
    pub(crate) stdout: String,
    stderr: String,
}
async fn read_limited(mut reader: impl AsyncRead + Unpin) -> anyhow::Result<String> {
    let mut bytes = Vec::new();
    let mut buffer = [0; 8192];
    loop {
        let count = reader.read(&mut buffer).await?;
        if count == 0 {
            return Ok(String::from_utf8_lossy(&bytes).into_owned());
        }
        if bytes.len().saturating_add(count) > STREAM_LIMIT {
            anyhow::bail!("Docker control output exceeded 64 KiB");
        }
        bytes.extend_from_slice(&buffer[..count]);
    }
}
pub(crate) async fn collect(mut command: Command) -> anyhow::Result<Output> {
    finish(command.spawn()?).await
}
async fn finish(mut child: Child) -> anyhow::Result<Output> {
    let stdout = child
        .stdout
        .take()
        .context("missing Docker control stdout")?;
    let stderr = child
        .stderr
        .take()
        .context("missing Docker control stderr")?;
    let (stdout, stderr) = tokio::try_join!(read_limited(stdout), read_limited(stderr))?;
    let status = child.wait().await?;
    Ok(Output {
        success: status.success(),
        stdout,
        stderr,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(docker_binary: &str) -> Create {
        let lease = uuid::Uuid::new_v4();
        let name = format!("symbi-{lease}");
        Create {
            origin: None,
            staging: Vec::new(),
            version: VERSION,
            implementation: IMPLEMENTATION.into(),
            lease,
            name: name.clone(),
            docker_binary: docker_binary.into(),
            docker_environment: HashMap::new(),
            environment: HashMap::new(),
            arguments: vec![
                "create".into(),
                "--interactive".into(),
                "--name".into(),
                name,
            ],
            startup_ms: 1000,
            lifetime_ms: 2000,
            resources: crate::admission::WorkerResources::vm(64, 1),
        }
    }

    // Forking briefly duplicates every descriptor in the process, including the
    // flock()ed files of the staging and store tests running beside this one.
    // Run alone: cargo test -p symbi-sandbox-supervisor -- --ignored
    #[tokio::test]
    #[ignore = "spawns a process; disturbs lock tests in the same binary"]
    async fn create_that_cannot_start_or_is_refused_is_a_definitive_rejection() {
        let root = tempfile::tempdir().unwrap();
        let missing = root.path().join("missing-docker");
        assert!(matches!(
            create_container(&request(missing.to_str().unwrap()), root.path()).await,
            Err(CreateFailure::Rejected(_))
        ));
        // A client that exits non-zero without the daemon's refusal on stderr
        // proves nothing about the request.
        assert!(matches!(
            create_container(&request("/bin/false"), root.path()).await,
            Err(CreateFailure::Unknown(_))
        ));
    }

    #[test]
    fn only_a_daemon_answer_or_a_failed_connection_is_definitive() {
        for stderr in [
            "Unable to find image 'missing:latest' locally\ndocker: Error response from daemon: pull access denied for missing",
            "Error response from daemon: No such image: missing:latest",
            "Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?",
        ] {
            assert!(daemon_rejected(stderr), "{stderr}");
        }
        for stderr in [
            "",
            "error during connect: Post \"http://docker/containers/create\": EOF",
            "Error response from daemon: context deadline exceeded",
            "read unix @->/var/run/docker.sock: read: connection reset by peer",
        ] {
            assert!(!daemon_rejected(stderr), "{stderr}");
        }
    }

    #[test]
    fn unresolved_creation_is_released_only_after_the_whole_grace_period() {
        let (mut absent, lease, start) = (HashMap::new(), uuid::Uuid::new_v4(), Instant::now());
        assert!(!outlasted_grace(&mut absent, lease, start));
        assert!(!outlasted_grace(
            &mut absent,
            lease,
            start + ABSENCE_GRACE - Duration::from_secs(1)
        ));
        assert!(outlasted_grace(&mut absent, lease, start + ABSENCE_GRACE));
        // Seeing a container restarts the clock.
        absent.remove(&lease);
        assert!(!outlasted_grace(&mut absent, lease, start + ABSENCE_GRACE));
    }

    #[test]
    fn released_lease_watch_ends_by_the_wall_clock_and_survives_a_clock_step_back() {
        let watch = RELEASED_WATCH.as_secs();
        assert!(!watch_ended(1_000, 1_000 + watch - 1));
        assert!(watch_ended(1_000, 1_000 + watch));
        assert!(!watch_ended(1_000, 10));
    }
}
