//! Private, durable lease records. No payload argv or worker secrets are stored.
use crate::protocol::{Create, LABEL};
use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    ffi::CString,
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};

const MAX_RECORD: usize = 128 * 1024;
pub const MAX_RECORDS: usize = crate::admission::MAX_WORKERS;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "phase", rename_all = "snake_case", deny_unknown_fields)]
pub enum Phase {
    HostCreating {
        parent: crate::protocol::CgroupIdentity,
    },
    HostCreated {
        parent: crate::protocol::CgroupIdentity,
        cgroup: crate::protocol::CgroupIdentity,
    },
    Creating,
    Created {
        container_id: String,
    },
    /// No acknowledgement proves the daemon finished creation. One absent
    /// lookup is insufficient to delete this tombstone, because the operation
    /// can arrive later; the service releases it only after the daemon has
    /// reported the lease absent for a whole grace period.
    Uncertain,
    /// The lease of an unresolved creation was released at `since` (seconds
    /// since the Unix epoch). The record holds no capacity and no staging,
    /// and `records` does not list it. It stays on disk so that a container
    /// which surfaces later is still removed after the service restarts.
    Released {
        since: u64,
    },
    VmCreating,
    VmCreated {
        pid: u32,
        start_ticks: u64,
        boot_id: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub lease: uuid::Uuid,
    pub name: String,
    pub docker_binary: PathBuf,
    pub docker_environment: HashMap<String, String>,
    pub state: Phase,
    #[serde(default)]
    pub resources: Option<crate::admission::WorkerResources>,
    #[serde(default)]
    pub jail: Option<crate::host::JailLease>,
    #[serde(default)]
    pub staging: Vec<uuid::Uuid>,
    #[serde(default)]
    pub origin: Option<crate::origin::WorkerOrigin>,
}
impl Record {
    pub fn from_request(request: &Create) -> Self {
        Self {
            lease: request.lease,
            name: request.name.clone(),
            docker_binary: request.docker_binary.clone(),
            docker_environment: request.docker_environment.clone(),
            state: Phase::Creating,
            resources: Some(request.resources),
            jail: None,
            staging: request.staging.clone(),
            origin: request.origin.clone(),
        }
    }
    pub fn from_vm(request: &crate::protocol::CreateVm) -> Self {
        // Keep the legacy artifact field names on disk for existing container
        // records; the state variant determines the actual backend.
        Self {
            lease: request.lease,
            name: format!("symbi-{}", request.lease),
            docker_binary: request.binary.clone(),
            docker_environment: HashMap::new(),
            state: Phase::VmCreating,
            resources: Some(crate::admission::WorkerResources::vm(
                request.memory_mib,
                request.vcpus,
            )),
            jail: None,
            staging: Vec::new(),
            origin: request.origin.clone(),
        }
    }
    pub fn validate(&self) -> anyhow::Result<()> {
        match &self.state {
            Phase::HostCreating { parent } | Phase::HostCreated { parent, .. } => {
                parent.validate()?;
                anyhow::ensure!(
                    self.resources.is_some()
                        && self.docker_environment.is_empty()
                        && self.jail.is_none(),
                    "invalid delegated worker record"
                );
                if let Phase::HostCreated { cgroup, .. } = &self.state {
                    cgroup.validate()?;
                    anyhow::ensure!(
                        cgroup.path == parent.path.join(format!("worker-{}", self.lease))
                            && cgroup.boot_id == parent.boot_id,
                        "delegated child identity mismatch"
                    );
                }
            }
            _ => {}
        }
        if matches!(self.state, Phase::Released { .. }) {
            anyhow::ensure!(
                self.resources.is_none() && self.jail.is_none() && self.staging.is_empty(),
                "released lease must hold no capacity"
            );
        }
        if let Some(origin) = &self.origin {
            origin.validate()?;
        }
        crate::protocol::validate_staging_ids(&self.staging)?;
        if let Some(jail) = &self.jail {
            jail.validate()?;
            if !matches!(self.state, Phase::VmCreating | Phase::VmCreated { .. }) {
                anyhow::bail!("jail metadata requires a VM lease");
            }
        }
        if let Some(resources) = self.resources {
            resources.validate()?;
        }
        if self.name != format!("symbi-{}", self.lease) || !self.docker_binary.is_absolute() {
            anyhow::bail!("invalid lease identity or Docker client path");
        }
        crate::protocol::validate_daemon_environment(&self.docker_environment)?;
        if let Phase::Created { container_id } = &self.state {
            if !valid_container_id(container_id) {
                anyhow::bail!("invalid recorded container ID");
            }
        }
        if matches!(self.state, Phase::VmCreating | Phase::VmCreated { .. })
            && !self.docker_environment.is_empty()
        {
            anyhow::bail!("VM lease must not retain ambient environment");
        }
        if let Phase::VmCreated {
            pid,
            start_ticks,
            boot_id,
        } = &self.state
        {
            if *pid <= 1 || *start_ticks == 0 || uuid::Uuid::parse_str(boot_id).is_err() {
                anyhow::bail!("invalid VM process identity");
            }
        }
        Ok(())
    }
    pub fn expected_label(&self) -> (String, String) {
        (LABEL.into(), self.lease.to_string())
    }
}

pub fn valid_container_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub struct Store {
    pub root: PathBuf,
    directory: File,
    _lock: File,
    admission: crate::admission::AdmissionLimits,
}
impl Store {
    pub(crate) fn admission_limits(&self) -> crate::admission::AdmissionLimits {
        self.admission.clone()
    }
    /// The file lock admits one service per private state directory. A caller
    /// finding an existing service must connect to it, never unlink its socket.
    pub fn open(root: &Path) -> anyhow::Result<Option<Self>> {
        crate::protocol::socket_path(root)?;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(root)?;
        let directory = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(root)?;
        validate_private(&directory, true)?;
        let lock = open_at(
            &directory,
            "supervisor.lock",
            libc::O_RDWR | libc::O_CREAT,
            0o600,
        )?;
        validate_private(&lock, false)?;
        // SAFETY: flock borrows this valid open descriptor; the File retains it.
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::WouldBlock {
                return Ok(None);
            }
            return Err(error.into());
        }
        let mut store = Self {
            root: root.to_owned(),
            directory,
            _lock: lock,
            admission: crate::admission::AdmissionLimits::default(),
        };
        store.admission = store.load_admission()?;
        // The exclusive lock proves no other supervisor owns these temporary
        // files. Crashed writers must not leave worker secrets on disk forever.
        for entry in std::fs::read_dir(root)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            if name.starts_with(".environment-") || name.starts_with(".write-") {
                let file = open_at(&store.directory, name, libc::O_RDONLY, 0)?;
                validate_private(&file, false)?;
                unlink_at(&store.directory, name)?;
            }
        }
        store.directory.sync_all()?;
        Ok(Some(store))
    }

    pub fn check_identity(&self) -> anyhow::Result<()> {
        let current = std::fs::symlink_metadata(&self.root)?;
        let held = self.directory.metadata()?;
        if !current.is_dir() || current.dev() != held.dev() || current.ino() != held.ino() {
            anyhow::bail!("supervisor state directory was replaced");
        }
        validate_private(&self.directory, true)
    }

    pub fn records(&self) -> anyhow::Result<Vec<Record>> {
        self.check_identity()?;
        read_records(&self.root, &self.directory)
    }

    /// Released leases that are still watched for a late container.
    pub fn released(&self) -> anyhow::Result<Vec<Record>> {
        self.check_identity()?;
        Ok(read_all(&self.root, &self.directory)?.1)
    }

    /// Replaces the record of an unresolved creation with a watch for a late
    /// container, in one rename. When the watch list is full the record is
    /// removed instead, so capacity is always given back.
    pub fn release(&self, record: &Record, since: u64) -> anyhow::Result<()> {
        if self.released()?.len() >= MAX_RECORDS {
            return self.remove(record.lease);
        }
        self.write(&Record {
            state: Phase::Released { since },
            resources: None,
            jail: None,
            staging: Vec::new(),
            ..record.clone()
        })
    }

    pub fn insert(&self, record: &Record) -> anyhow::Result<()> {
        self.check_identity()?;
        let (records, released) = read_all(&self.root, &self.directory)?;
        if records.len() >= MAX_RECORDS {
            anyhow::bail!("durable lease capacity exhausted");
        }
        // A released lease is still watched under its identity.
        if records
            .iter()
            .chain(&released)
            .any(|r| r.lease == record.lease)
        {
            anyhow::bail!("lease identity already registered");
        }
        let resources = record
            .resources
            .ok_or_else(|| anyhow::anyhow!("new workers require resource admission metadata"))?;
        self.admission
            .admit(records.iter().map(|record| record.resources), resources)?;
        self.write(record)
    }

    fn load_admission(&self) -> anyhow::Result<crate::admission::AdmissionLimits> {
        const NAME: &str = "admission.conf";
        let file = match open_at(&self.directory, NAME, libc::O_RDONLY, 0) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let defaults = crate::admission::AdmissionLimits::default();
                let mut file = open_at(
                    &self.directory,
                    NAME,
                    libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
                    0o600,
                )?;
                file.write_all(&serde_json::to_vec(&defaults)?)?;
                file.sync_all()?;
                self.directory.sync_all()?;
                return Ok(defaults);
            }
            Err(error) => return Err(error.into()),
        };
        validate_private(&file, false)?;
        let mut bytes = Vec::new();
        file.take(4097).read_to_end(&mut bytes)?;
        if bytes.len() > 4096 {
            anyhow::bail!("admission configuration exceeds 4 KiB");
        }
        let limits: crate::admission::AdmissionLimits = serde_json::from_slice(&bytes)?;
        limits.validate()?;
        Ok(limits)
    }

    pub fn write(&self, record: &Record) -> anyhow::Result<()> {
        self.check_identity()?;
        record.validate()?;
        let bytes = serde_json::to_vec(record)?;
        if bytes.len() > MAX_RECORD {
            anyhow::bail!("lease record exceeds size limit");
        }
        let temporary = format!(".write-{}", uuid::Uuid::new_v4());
        let destination = format!("{}.json", record.lease);
        let result = (|| -> anyhow::Result<()> {
            let mut file = open_at(
                &self.directory,
                &temporary,
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
                0o600,
            )?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            let from = CString::new(temporary.as_str())?;
            let to = CString::new(destination)?;
            // SAFETY: both names are NUL-terminated and relative to an owned
            // directory descriptor; rename never follows a destination symlink.
            if unsafe {
                libc::renameat(
                    self.directory.as_raw_fd(),
                    from.as_ptr(),
                    self.directory.as_raw_fd(),
                    to.as_ptr(),
                )
            } != 0
            {
                return Err(std::io::Error::last_os_error().into());
            }
            self.directory.sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            let _ = unlink_at(&self.directory, &temporary);
        }
        result
    }

    pub fn remove(&self, lease: uuid::Uuid) -> anyhow::Result<()> {
        self.check_identity()?;
        unlink_at(&self.directory, &format!("{lease}.json"))?;
        self.directory.sync_all()?;
        Ok(())
    }
}

/// Live lease records. Released leases hold nothing and are left out.
pub(crate) fn read_records(root: &Path, directory: &File) -> anyhow::Result<Vec<Record>> {
    Ok(read_all(root, directory)?.0)
}

/// Live records and released ones, each bounded by `MAX_RECORDS`.
fn read_all(root: &Path, directory: &File) -> anyhow::Result<(Vec<Record>, Vec<Record>)> {
    let mut records = Vec::new();
    let mut released = Vec::new();
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let filename = entry.file_name();
        let Some(name) = filename.to_str() else {
            continue;
        };
        let Some(id) = name.strip_suffix(".json") else {
            continue;
        };
        let lease = uuid::Uuid::parse_str(id).context("invalid file in lease store")?;
        if id != lease.to_string() {
            anyhow::bail!("non-canonical lease filename");
        }
        let Some(file) = open_record_file(directory, name)? else {
            continue;
        };
        let Some(file) = current_record_file(directory, name, file)? else {
            continue;
        };
        let mut bytes = Vec::new();
        file.take((MAX_RECORD + 1) as u64).read_to_end(&mut bytes)?;
        if bytes.len() > MAX_RECORD {
            anyhow::bail!("lease record exceeds size limit");
        }
        let record: Record =
            serde_json::from_slice(&bytes).context("invalid durable lease record")?;
        record.validate()?;
        if record.lease != lease {
            anyhow::bail!("lease record identity mismatch");
        }
        if matches!(record.state, Phase::Released { .. }) {
            released.push(record);
        } else {
            records.push(record);
        }
        if records.len() > MAX_RECORDS || released.len() > MAX_RECORDS {
            anyhow::bail!("lease store capacity exceeded");
        }
    }
    Ok((records, released))
}

fn open_record_file(directory: &File, name: &str) -> std::io::Result<Option<File>> {
    match open_at(directory, name, libc::O_RDONLY, 0) {
        Ok(file) => Ok(Some(file)),
        // Staging readers do not hold the supervisor's lease-store lock. A
        // completed worker may disappear after directory enumeration.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn current_record_file(
    directory: &File,
    name: &str,
    mut file: File,
) -> anyhow::Result<Option<File>> {
    for _ in 0..3 {
        match validate_private(&file, false) {
            Ok(()) => return Ok(Some(file)),
            Err(error) => {
                if file.metadata()?.nlink() != 0 {
                    return Err(error);
                }
                // An atomic state update also unlinks the opened inode. Reopen
                // the current record instead of treating that live worker as
                // absent and releasing its staging reservation.
                let Some(current) = open_record_file(directory, name)? else {
                    return Ok(None);
                };
                file = current;
            }
        }
    }
    anyhow::bail!("lease record changed repeatedly during inspection; retry")
}

pub(crate) fn validate_private(file: &File, directory: bool) -> anyhow::Result<()> {
    let metadata = file.metadata()?;
    // SAFETY: geteuid has no arguments or memory preconditions.
    let uid = unsafe { libc::geteuid() };
    if metadata.uid() != uid
        // A root-managed service permits traversal to its client-owned socket;
        // directory listing and all lease-file access remain private to root.
        || metadata.mode() & if directory && uid == 0 { 0o066 } else { 0o077 } != 0
        || (directory && !metadata.is_dir())
        || (!directory && (!metadata.is_file() || metadata.nlink() != 1))
    {
        anyhow::bail!("supervisor storage must be private and owned by the runtime user (mode {:o}, owner {}, effective user {}, links {}, directory {})", metadata.mode(), metadata.uid(), uid, metadata.nlink(), directory);
    }
    Ok(())
}

pub(crate) fn open_at(
    directory: &File,
    name: &str,
    flags: i32,
    mode: libc::mode_t,
) -> std::io::Result<File> {
    let name = CString::new(name)?;
    // SAFETY: the valid directory descriptor and NUL-terminated relative name
    // are borrowed for this call. A successful returned descriptor is owned.
    let fd = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            // openat is variadic, so the mode must arrive already promoted to
            // an int. mode_t is narrower than that on Darwin.
            mode as libc::c_uint,
        )
    };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: openat returned a fresh descriptor, transferred exactly once.
    Ok(unsafe { File::from_raw_fd(fd) })
}
fn unlink_at(directory: &File, name: &str) -> std::io::Result<()> {
    let name = CString::new(name)?;
    // SAFETY: descriptor and NUL-terminated name stay live through this call.
    if unsafe { libc::unlinkat(directory.as_raw_fd(), name.as_ptr(), 0) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    fn record() -> Record {
        let lease = uuid::Uuid::new_v4();
        Record {
            origin: None,
            lease,
            name: format!("symbi-{lease}"),
            docker_binary: "/usr/bin/docker".into(),
            docker_environment: HashMap::new(),
            state: Phase::Creating,
            resources: Some(crate::admission::WorkerResources::vm(64, 1)),
            jail: None,
            staging: Vec::new(),
        }
    }

    #[test]
    fn durable_reload_lock_and_identity_validation() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let store = Store::open(dir.path()).unwrap().unwrap();
        assert!(Store::open(dir.path()).unwrap().is_none());
        let mut record = record();
        record.origin = Some(crate::origin::WorkerOrigin {
            agent_id: uuid::Uuid::new_v4(),
            run_id: uuid::Uuid::new_v4(),
            public_key: "a".repeat(64),
            dispatch_id: uuid::Uuid::new_v4(),
            call_fingerprint: format!("sha256:{}", "b".repeat(64)),
            tool_name: "calculate".into(),
            iteration: 1,
        });
        store.insert(&record).unwrap();
        assert!(store.insert(&record).is_err());
        record.state = Phase::Created {
            container_id: "a".repeat(64),
        };
        store.write(&record).unwrap();
        drop(store);
        let store = Store::open(dir.path()).unwrap().unwrap();
        assert_eq!(store.records().unwrap()[0].origin, record.origin);
        let mut legacy = serde_json::to_value(&record).unwrap();
        legacy.as_object_mut().unwrap().remove("origin");
        let legacy: Record = serde_json::from_value(legacy).unwrap();
        assert!(legacy.origin.is_none());
        legacy.validate().unwrap();
        assert!(
            matches!(&store.records().unwrap()[0].state, Phase::Created { container_id } if container_id == &"a".repeat(64))
        );
        store.remove(record.lease).unwrap();
        assert!(store.records().unwrap().is_empty());
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(store.check_identity().is_err());
    }

    #[test]
    fn released_lease_survives_reopen_and_holds_no_capacity() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("state");
        let store = Store::open(&root).unwrap().unwrap();
        let record = record();
        store.insert(&record).unwrap();
        store.release(&record, 1_000).unwrap();
        assert!(store.records().unwrap().is_empty());
        drop(store);

        let store = Store::open(&root).unwrap().unwrap();
        let released = store.released().unwrap();
        assert_eq!(released.len(), 1);
        assert_eq!(released[0].lease, record.lease);
        assert!(matches!(
            released[0].state,
            Phase::Released { since: 1_000 }
        ));
        assert!(released[0].resources.is_none() && released[0].staging.is_empty());
        // The watch does not block a new lease, and removal ends it.
        let mut next = record.clone();
        next.lease = uuid::Uuid::new_v4();
        next.name = format!("symbi-{}", next.lease);
        store.insert(&next).unwrap();
        assert!(store.insert(&record).is_err());
        store.remove(record.lease).unwrap();
        assert!(store.released().unwrap().is_empty());
    }

    #[test]
    fn rejects_symlinks_hardlinks_and_malformed_records() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let alias = dir.path().join("alias");
        symlink(dir.path(), &alias).unwrap();
        assert!(Store::open(&alias).is_err());
        let store = Store::open(dir.path()).unwrap().unwrap();
        let record = record();
        let path = dir.path().join(format!("{}.json", record.lease));
        let target = tempfile::NamedTempFile::new().unwrap();
        symlink(target.path(), &path).unwrap();
        assert!(store.records().is_err());
        std::fs::remove_file(&path).unwrap();
        std::fs::hard_link(target.path(), &path).unwrap();
        assert!(store.records().is_err());
        std::fs::remove_file(&path).unwrap();
        store.insert(&record).unwrap();
        std::fs::write(&path, b"truncated").unwrap();
        assert!(store.records().is_err());
    }

    #[test]
    fn concurrent_record_replacement_is_reopened_and_completed_records_are_absent() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let store = Store::open(dir.path()).unwrap().unwrap();
        let mut record = record();
        store.insert(&record).unwrap();
        let name = format!("{}.json", record.lease);
        let previous = open_record_file(&store.directory, &name).unwrap().unwrap();
        record.state = Phase::Uncertain;
        store.write(&record).unwrap();
        assert_eq!(previous.metadata().unwrap().nlink(), 0);
        let current = current_record_file(&store.directory, &name, previous)
            .unwrap()
            .unwrap();
        let loaded: Record = serde_json::from_reader(&current).unwrap();
        assert!(matches!(loaded.state, Phase::Uncertain));
        store.remove(record.lease).unwrap();
        assert!(current_record_file(&store.directory, &name, current)
            .unwrap()
            .is_none());
        assert!(open_record_file(&store.directory, &name).unwrap().is_none());
    }

    #[test]
    fn recovery_removes_private_temporary_secrets_but_preserves_leases() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let store = Store::open(dir.path()).unwrap().unwrap();
        let record = record();
        store.insert(&record).unwrap();
        let path = dir.path().join(".environment-stale");
        std::fs::write(&path, b"synthetic-secret").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        drop(store);
        let store = Store::open(dir.path()).unwrap().unwrap();
        assert!(!path.exists());
        assert_eq!(store.records().unwrap().len(), 1);
    }

    #[test]
    fn durable_records_exclude_payload_and_worker_environment() {
        let record = record();
        let request = Create {
            origin: None,
            staging: Vec::new(),
            version: crate::protocol::VERSION,
            implementation: crate::protocol::IMPLEMENTATION.into(),
            lease: record.lease,
            name: record.name,
            docker_binary: record.docker_binary,
            docker_environment: record.docker_environment,
            arguments: vec!["synthetic-payload-secret".into()],
            environment: HashMap::from([("SECRET".into(), "synthetic-worker-secret".into())]),
            lifetime_ms: 1000,
            startup_ms: 1000,
            resources: crate::admission::WorkerResources::vm(64, 1),
        };
        let serialized = serde_json::to_string(&Record::from_request(&request)).unwrap();
        assert!(!serialized.contains("synthetic"));
        assert!(!serialized.contains("SECRET"));
    }

    #[test]
    fn admission_survives_restart_and_keeps_uncertain_or_legacy_capacity() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let mut store = Store::open(dir.path()).unwrap().unwrap();
        let limits = crate::admission::AdmissionLimits {
            max_workers: 1,
            memory_bytes: 64 * 1024 * 1024,
            cpu_nanos: 1_000_000_000,
        };
        std::fs::write(
            dir.path().join("admission.conf"),
            serde_json::to_vec(&limits).unwrap(),
        )
        .unwrap();
        store.admission = store.load_admission().unwrap();
        let mut first = record();
        store.insert(&first).unwrap();
        assert!(store.insert(&record()).is_err());
        first.state = Phase::Uncertain;
        store.write(&first).unwrap();
        drop(store);
        let store = Store::open(dir.path()).unwrap().unwrap();
        assert!(store.insert(&record()).is_err());
        store.remove(first.lease).unwrap();
        let second = record();
        store.insert(&second).unwrap();
        store.remove(second.lease).unwrap();
        first.resources = None; // An older lease cannot silently count as zero.
        store.write(&first).unwrap();
        assert!(store.insert(&record()).is_err());
    }

    #[test]
    fn admission_configuration_rejects_unsafe_files_and_invalid_limits() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let store = Store::open(dir.path()).unwrap().unwrap();
        let path = dir.path().join("admission.conf");
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        std::fs::write(
            &path,
            br#"{"max_workers":0,"memory_bytes":1,"cpu_nanos":1}"#,
        )
        .unwrap();
        assert!(store.load_admission().is_err());
        std::fs::remove_file(&path).unwrap();
        let target = tempfile::NamedTempFile::new().unwrap();
        symlink(target.path(), &path).unwrap();
        assert!(store.load_admission().is_err());
    }
}
