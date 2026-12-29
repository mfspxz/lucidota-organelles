//! T068: recover orphaned RUNNING tasks after restart.
//!
//! When the dispatcher restarts, attempts recorded as RUNNING may have lost
//! their worker. Recovery uses **leases**: every RUNNING attempt holds a
//! lease (`lease_holder`, `lease_expires_ms`). A lease that has expired at
//! recovery time means no live worker owns the attempt anymore, so the
//! attempt is cancelled and the task is requeued as attempt N+1. A live lease
//! means hands off.
//!
//! # Atomicity (Row50)
//!
//! Cancelling the orphan and writing its successor is ONE durable step,
//! [`DurableState::recover_pair`]. The previous two-write shape (CAS cancel,
//! then `put_attempt` successor) lost the task if the process died between
//! the writes: the old attempt was Cancelled and no successor existed, so
//! nothing would ever run again. `recover_pair` is a required trait method
//! with no default implementation — a store cannot silently fall back to
//! the sequential pair of writes; it must provide a genuinely atomic pair
//! or not implement the trait.
//!
//! [`FileDurableState`] is the production store: a JSON file mutated under
//! an `fs2` exclusive lock via write-tmp + fsync + rename + directory fsync,
//! so a crash leaves either the whole old state or the whole new state.

use crate::progress::AttemptKey;
use fabric_types::{FabricError, Result, TaskId, TaskState};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Serde default for [`AttemptRecord::outcome_unknown`]: a record written
/// before the field existed carries no verdict information, so its outcome
/// is unknown — the conservative reading.
fn default_outcome_unknown() -> bool {
    true
}

/// Durable record of one attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttemptRecord {
    pub task_id: TaskId,
    pub attempt: u32,
    pub state: TaskState,
    /// Worker (or recovery) holding the lease.
    pub lease_holder: String,
    /// Unix millis at which the lease expires.
    pub lease_expires_ms: u64,
    /// Monotonic version for compare-and-swap.
    pub version: u64,
    /// True when this attempt may have produced effects whose outcome was
    /// never recorded (set on the cancelled record recovery writes: the
    /// worker vanished mid-flight, so "Cancelled" must not be read as
    /// "nothing happened"). Fresh records that have not run yet carry
    /// `false`; records deserialized from pre-field JSON default to `true`.
    #[serde(default = "default_outcome_unknown")]
    pub outcome_unknown: bool,
}

impl AttemptRecord {
    pub fn key(&self) -> AttemptKey {
        // attempt >= 1 is an invariant of the record; validated at write time.
        AttemptKey {
            task_id: self.task_id.clone(),
            attempt: self.attempt,
        }
    }

    /// True when no live worker can own this attempt anymore.
    pub fn lease_expired(&self, now_ms: u64) -> bool {
        self.lease_expires_ms <= now_ms
    }
}

/// Minimal durable-state interface for attempt records.
///
/// CAS contract: `compare_and_swap(record, expected_version)` stores
/// `record` **only if** the stored record's version equals
/// `expected_version`, and `record.version` must equal
/// `expected_version + 1`. Returns `Ok(true)` on swap, `Ok(false)` on
/// version mismatch (a racing recovery or the worker itself settled the
/// attempt first).
pub trait DurableState {
    /// Fetch one attempt record, if present.
    fn get_attempt(&self, task_id: &TaskId, attempt: u32) -> Option<AttemptRecord>;
    /// Blind write of a record (used for brand-new attempts).
    fn put_attempt(&mut self, record: &AttemptRecord) -> Result<()>;
    /// Atomic compare-and-swap (see trait docs for the contract).
    fn compare_and_swap(&mut self, record: &AttemptRecord, expected_version: u64) -> Result<bool>;
    /// Every record currently in RUNNING state, for restart scans.
    fn running_attempts(&self) -> Vec<AttemptRecord>;
    /// Atomically replace the stored record for `cancelled`'s
    /// (task, attempt) — only if its stored version equals
    /// `expected_version` — AND insert `successor`, as a single durable
    /// step. Either both writes land or neither does; a crash or error
    /// mid-call must leave the original record intact and no successor
    /// behind. `cancelled.version` must equal `expected_version + 1`;
    /// `successor` must be the same task at `cancelled.attempt + 1` and
    /// must not already exist. Returns `Ok(true)` when the pair landed,
    /// `Ok(false)` on version mismatch / pre-existing successor (a racing
    /// recovery or the worker settled first). Required, no default: a
    /// sequential CAS-then-put default would reintroduce the two-write
    /// hole this method exists to close.
    fn recover_pair(
        &mut self,
        cancelled: &AttemptRecord,
        successor: &AttemptRecord,
        expected_version: u64,
    ) -> Result<bool>;
}

/// What recovery decided for one RUNNING record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryAction {
    /// Lease expired: old attempt cancelled, task requeued as `to_attempt`.
    Requeued {
        task_id: TaskId,
        from_attempt: u32,
        to_attempt: u32,
    },
    /// Lease still valid: left alone.
    LeaseLive { task_id: TaskId, attempt: u32 },
    /// Record was settled by a racing worker/recovery between scan and CAS.
    AlreadySettled { task_id: TaskId, attempt: u32 },
    /// Attempt or version counter is exhausted (`u32::MAX` / `u64::MAX`):
    /// recovery refused rather than wrapping. Record left untouched for
    /// operator intervention; other records still recover.
    OverflowRefused { task_id: TaskId, attempt: u32 },
}

/// Scan RUNNING attempts after restart and recover orphans.
///
/// For each RUNNING record with an expired lease, one atomic
/// [`DurableState::recover_pair`] cancels the old attempt (version+1,
/// holder "recovery", `outcome_unknown: true` — the vanished worker may
/// have produced unrecorded effects) and writes attempt N+1 in Ready state
/// with no lease (`lease_holder` empty, `lease_expires_ms` 0); dispatch
/// will lease it. If the pair loses a race, the attempt settled without
/// us: `AlreadySettled`. Counter overflow is refused per-record
/// (`OverflowRefused`), never wrapped and never aborting the whole scan.
pub fn recover_orphans(store: &mut dyn DurableState, now_ms: u64) -> Result<Vec<RecoveryAction>> {
    let mut actions = Vec::new();
    for record in store.running_attempts() {
        if !record.lease_expired(now_ms) {
            actions.push(RecoveryAction::LeaseLive {
                task_id: record.task_id.clone(),
                attempt: record.attempt,
            });
            continue;
        }
        let (Some(next_attempt), Some(next_version)) =
            (record.attempt.checked_add(1), record.version.checked_add(1))
        else {
            actions.push(RecoveryAction::OverflowRefused {
                task_id: record.task_id.clone(),
                attempt: record.attempt,
            });
            continue;
        };
        let cancelled = AttemptRecord {
            state: TaskState::Cancelled,
            lease_holder: "recovery".to_string(),
            version: next_version,
            outcome_unknown: true,
            ..record.clone()
        };
        let successor = AttemptRecord {
            task_id: record.task_id.clone(),
            attempt: next_attempt,
            state: TaskState::Ready,
            lease_holder: String::new(),
            lease_expires_ms: 0,
            version: 0,
            outcome_unknown: false,
        };
        if !store.recover_pair(&cancelled, &successor, record.version)? {
            actions.push(RecoveryAction::AlreadySettled {
                task_id: record.task_id.clone(),
                attempt: record.attempt,
            });
            continue;
        }
        actions.push(RecoveryAction::Requeued {
            task_id: record.task_id.clone(),
            from_attempt: record.attempt,
            to_attempt: next_attempt,
        });
    }
    Ok(actions)
}

// ---------------------------------------------------------------------------
// Shared durable-file primitives (also used by `receipt_store`).
// ---------------------------------------------------------------------------

pub(crate) fn io_err(context: &str, e: std::io::Error) -> FabricError {
    FabricError::TransportFailure(format!("{context}: {e}"))
}

/// Exclusive `fs2` lock on a sibling `.lock` file, released on drop.
/// The lock file is separate from the data file because the data file is
/// replaced by rename; locking the data inode would not exclude anyone
/// after the first rename.
pub(crate) struct FileLock {
    file: File,
}

impl FileLock {
    pub(crate) fn acquire(data_path: &Path) -> Result<Self> {
        let mut lock_os = data_path.as_os_str().to_owned();
        lock_os.push(".lock");
        let file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(PathBuf::from(lock_os))
            .map_err(|e| io_err("open lock file", e))?;
        fs2::FileExt::lock_exclusive(&file).map_err(|e| io_err("lock file", e))?;
        Ok(Self { file })
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = fs2::FileExt::unlock(&self.file);
    }
}

/// Atomically replace `path` with `bytes`: write a tmp file in the same
/// directory, fsync it, rename over `path`, then fsync the directory so
/// the rename itself is durable. A crash leaves the old file or the new
/// file, never a torn one.
pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty());
    let mut tmp_os = path.as_os_str().to_owned();
    tmp_os.push(format!(".tmp.{}", std::process::id()));
    let tmp = PathBuf::from(tmp_os);
    let write_tmp = |tmp: &Path| -> Result<()> {
        let mut f = File::create(tmp).map_err(|e| io_err("create tmp file", e))?;
        f.write_all(bytes)
            .map_err(|e| io_err("write tmp file", e))?;
        f.sync_all().map_err(|e| io_err("fsync tmp file", e))?;
        Ok(())
    };
    if let Err(e) = write_tmp(&tmp)
        .and_then(|()| std::fs::rename(&tmp, path).map_err(|e| io_err("rename tmp file", e)))
    {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    let dir_file = File::open(dir.unwrap_or_else(|| Path::new(".")))
        .map_err(|e| io_err("open parent dir", e))?;
    dir_file
        .sync_all()
        .map_err(|e| io_err("fsync parent dir", e))
}

/// Read `path` if it exists; `Ok(None)` when absent (fresh store).
pub(crate) fn read_if_present(path: &Path) -> Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_err("read durable file", e)),
    }
}

pub(crate) fn ensure_parent_dir(path: &Path) -> Result<()> {
    if let Some(dir) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| io_err("create parent dir", e))?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// FileDurableState: the production DurableState.
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Serialize, Deserialize)]
struct FileState {
    records: Vec<AttemptRecord>,
}

type RecordMap = BTreeMap<(TaskId, u32), AttemptRecord>;

/// File-backed [`DurableState`]: one JSON document holding every attempt
/// record, mutated under an exclusive file lock with atomic
/// tmp+fsync+rename+dir-fsync replacement.
///
/// Every mutation reloads the document under the lock first (so concurrent
/// handles/processes cannot clobber each other), applies the change to a
/// clone, persists the clone, and only then swaps it into the in-memory
/// cache — a failed persist leaves both disk and cache at the prior state.
/// Reads serve the cache, i.e. the state as of open or this handle's last
/// mutation.
#[derive(Debug)]
pub struct FileDurableState {
    path: PathBuf,
    records: RecordMap,
}

impl FileDurableState {
    /// Open (creating parent directories as needed) the store at `path`.
    /// A missing file is an empty store; a corrupt file is an error, never
    /// silently reset.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        ensure_parent_dir(&path)?;
        let _lock = FileLock::acquire(&path)?;
        let records = Self::load(&path)?;
        Ok(Self { path, records })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn load(path: &Path) -> Result<RecordMap> {
        match read_if_present(path)? {
            None => Ok(RecordMap::new()),
            Some(bytes) => {
                let state: FileState = serde_json::from_slice(&bytes).map_err(|e| {
                    FabricError::MalformedOutput(format!("durable state file: {e}"))
                })?;
                Ok(state
                    .records
                    .into_iter()
                    .map(|r| ((r.task_id.clone(), r.attempt), r))
                    .collect())
            }
        }
    }

    fn persist(path: &Path, records: &RecordMap) -> Result<()> {
        let state = FileState {
            records: records.values().cloned().collect(),
        };
        let bytes = serde_json::to_vec_pretty(&state)
            .map_err(|e| FabricError::MalformedOutput(format!("serialize state: {e}")))?;
        atomic_write(path, &bytes)
    }

    /// Run `apply` against a freshly reloaded clone under the lock;
    /// persist + swap cache only when `apply` returns `Ok(true)`.
    /// `Ok(false)` means "refused / lost race": nothing is written.
    fn mutate(&mut self, apply: impl FnOnce(&mut RecordMap) -> Result<bool>) -> Result<bool> {
        let _lock = FileLock::acquire(&self.path)?;
        let mut next = Self::load(&self.path)?;
        if !apply(&mut next)? {
            self.records = next;
            return Ok(false);
        }
        Self::persist(&self.path, &next)?;
        self.records = next;
        Ok(true)
    }
}

impl DurableState for FileDurableState {
    fn get_attempt(&self, task_id: &TaskId, attempt: u32) -> Option<AttemptRecord> {
        self.records.get(&(task_id.clone(), attempt)).cloned()
    }

    fn put_attempt(&mut self, record: &AttemptRecord) -> Result<()> {
        let record = record.clone();
        self.mutate(|map| {
            map.insert((record.task_id.clone(), record.attempt), record);
            Ok(true)
        })?;
        Ok(())
    }

    fn compare_and_swap(&mut self, record: &AttemptRecord, expected_version: u64) -> Result<bool> {
        let Some(want_version) = expected_version.checked_add(1) else {
            return Ok(false);
        };
        if record.version != want_version {
            return Ok(false);
        }
        let record = record.clone();
        self.mutate(|map| {
            let key = (record.task_id.clone(), record.attempt);
            match map.get(&key) {
                Some(cur) if cur.version == expected_version => {
                    map.insert(key, record);
                    Ok(true)
                }
                _ => Ok(false),
            }
        })
    }

    fn running_attempts(&self) -> Vec<AttemptRecord> {
        self.records
            .values()
            .filter(|r| r.state == TaskState::Running)
            .cloned()
            .collect()
    }

    fn recover_pair(
        &mut self,
        cancelled: &AttemptRecord,
        successor: &AttemptRecord,
        expected_version: u64,
    ) -> Result<bool> {
        // Shape validation: refuse malformed pairs before touching disk.
        let shape_ok = expected_version.checked_add(1) == Some(cancelled.version)
            && successor.task_id == cancelled.task_id
            && cancelled.attempt.checked_add(1) == Some(successor.attempt);
        if !shape_ok {
            return Err(FabricError::InvalidInput {
                field: "recover_pair",
                reason: "cancelled.version must be expected_version+1 and successor \
                         must be the same task at cancelled.attempt+1"
                    .to_string(),
            });
        }
        let cancelled = cancelled.clone();
        let successor = successor.clone();
        // One clone, one atomic file replacement: both records land or
        // neither does. There is no intermediate durable state.
        self.mutate(|map| {
            let cur_key = (cancelled.task_id.clone(), cancelled.attempt);
            let next_key = (successor.task_id.clone(), successor.attempt);
            match map.get(&cur_key) {
                Some(cur) if cur.version == expected_version && !map.contains_key(&next_key) => {
                    map.insert(cur_key, cancelled);
                    map.insert(next_key, successor);
                    Ok(true)
                }
                _ => Ok(false),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// In-memory DurableState for tests.
    #[derive(Default)]
    struct MemStore {
        map: HashMap<(TaskId, u32), AttemptRecord>,
    }

    impl DurableState for MemStore {
        fn get_attempt(&self, task_id: &TaskId, attempt: u32) -> Option<AttemptRecord> {
            self.map.get(&(task_id.clone(), attempt)).cloned()
        }
        fn put_attempt(&mut self, record: &AttemptRecord) -> Result<()> {
            self.map
                .insert((record.task_id.clone(), record.attempt), record.clone());
            Ok(())
        }
        fn compare_and_swap(
            &mut self,
            record: &AttemptRecord,
            expected_version: u64,
        ) -> Result<bool> {
            let key = (record.task_id.clone(), record.attempt);
            match self.map.get(&key) {
                Some(cur)
                    if cur.version == expected_version
                        && expected_version.checked_add(1) == Some(record.version) =>
                {
                    self.map.insert(key, record.clone());
                    Ok(true)
                }
                _ => Ok(false),
            }
        }
        fn running_attempts(&self) -> Vec<AttemptRecord> {
            self.map
                .values()
                .filter(|r| r.state == TaskState::Running)
                .cloned()
                .collect()
        }
        fn recover_pair(
            &mut self,
            cancelled: &AttemptRecord,
            successor: &AttemptRecord,
            expected_version: u64,
        ) -> Result<bool> {
            let cur_key = (cancelled.task_id.clone(), cancelled.attempt);
            let next_key = (successor.task_id.clone(), successor.attempt);
            match self.map.get(&cur_key) {
                Some(cur)
                    if cur.version == expected_version && !self.map.contains_key(&next_key) =>
                {
                    self.map.insert(cur_key, cancelled.clone());
                    self.map.insert(next_key, successor.clone());
                    Ok(true)
                }
                _ => Ok(false),
            }
        }
    }

    fn running(id: &str, attempt: u32, lease_expires_ms: u64) -> AttemptRecord {
        AttemptRecord {
            task_id: TaskId::new(id).unwrap(),
            attempt,
            state: TaskState::Running,
            lease_holder: "worker-7".to_string(),
            lease_expires_ms,
            version: 3,
            outcome_unknown: false,
        }
    }

    fn temp_store_path(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fabric-dispatch-orphan-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        dir.join("attempts.json")
    }

    #[test]
    fn expired_lease_is_requeued_as_next_attempt() {
        let mut s = MemStore::default();
        s.put_attempt(&running("T001", 1, 100)).unwrap();
        let actions = recover_orphans(&mut s, 10_000).unwrap();
        assert_eq!(
            actions,
            vec![RecoveryAction::Requeued {
                task_id: TaskId::new("T001").unwrap(),
                from_attempt: 1,
                to_attempt: 2,
            }]
        );
        let old = s.get_attempt(&TaskId::new("T001").unwrap(), 1).unwrap();
        assert_eq!(old.state, TaskState::Cancelled);
        assert_eq!(old.version, 4);
        // The vanished worker may have produced unrecorded effects.
        assert!(old.outcome_unknown);
        let next = s.get_attempt(&TaskId::new("T001").unwrap(), 2).unwrap();
        assert_eq!(next.state, TaskState::Ready);
        assert_eq!(next.attempt, 2);
        assert!(!next.outcome_unknown);
    }

    #[test]
    fn live_lease_is_left_alone() {
        let mut s = MemStore::default();
        s.put_attempt(&running("T002", 1, 99_999)).unwrap();
        let actions = recover_orphans(&mut s, 10_000).unwrap();
        assert_eq!(
            actions,
            vec![RecoveryAction::LeaseLive {
                task_id: TaskId::new("T002").unwrap(),
                attempt: 1,
            }]
        );
        let r = s.get_attempt(&TaskId::new("T002").unwrap(), 1).unwrap();
        assert_eq!(r.state, TaskState::Running);
        assert_eq!(r.version, 3); // untouched
    }

    #[test]
    fn cas_race_yields_already_settled() {
        struct RacingStore(MemStore);
        impl DurableState for RacingStore {
            fn get_attempt(&self, t: &TaskId, a: u32) -> Option<AttemptRecord> {
                self.0.get_attempt(t, a)
            }
            fn put_attempt(&mut self, r: &AttemptRecord) -> Result<()> {
                self.0.put_attempt(r)
            }
            fn compare_and_swap(&mut self, _: &AttemptRecord, _: u64) -> Result<bool> {
                Ok(false) // someone else won the race
            }
            fn running_attempts(&self) -> Vec<AttemptRecord> {
                self.0.running_attempts()
            }
            fn recover_pair(
                &mut self,
                _: &AttemptRecord,
                _: &AttemptRecord,
                _: u64,
            ) -> Result<bool> {
                Ok(false) // someone else won the race
            }
        }
        let mut s = RacingStore(MemStore::default());
        s.put_attempt(&running("T003", 1, 100)).unwrap();
        let actions = recover_orphans(&mut s, 10_000).unwrap();
        assert_eq!(
            actions,
            vec![RecoveryAction::AlreadySettled {
                task_id: TaskId::new("T003").unwrap(),
                attempt: 1,
            }]
        );
        // No phantom requeue was written.
        assert!(s.get_attempt(&TaskId::new("T003").unwrap(), 2).is_none());
    }

    #[test]
    fn empty_store_recovers_nothing() {
        let mut s = MemStore::default();
        assert_eq!(recover_orphans(&mut s, 10_000).unwrap(), vec![]);
    }

    #[test]
    fn lease_boundary_is_expired() {
        let r = running("T004", 1, 10_000);
        assert!(r.lease_expired(10_000));
        assert!(!r.lease_expired(9_999));
    }

    /// Crash simulation: the atomic pair write fails before landing.
    /// The original RUNNING record must survive intact and no successor
    /// may exist — the task is recoverable on the next restart instead of
    /// being lost between a cancel and a requeue.
    #[test]
    fn failing_pair_write_leaves_original_intact_and_no_successor() {
        struct CrashStore(MemStore);
        impl DurableState for CrashStore {
            fn get_attempt(&self, t: &TaskId, a: u32) -> Option<AttemptRecord> {
                self.0.get_attempt(t, a)
            }
            fn put_attempt(&mut self, r: &AttemptRecord) -> Result<()> {
                self.0.put_attempt(r)
            }
            fn compare_and_swap(&mut self, r: &AttemptRecord, v: u64) -> Result<bool> {
                self.0.compare_and_swap(r, v)
            }
            fn running_attempts(&self) -> Vec<AttemptRecord> {
                self.0.running_attempts()
            }
            fn recover_pair(
                &mut self,
                _: &AttemptRecord,
                _: &AttemptRecord,
                _: u64,
            ) -> Result<bool> {
                Err(FabricError::TransportFailure(
                    "simulated crash before pair landed".to_string(),
                ))
            }
        }
        let mut s = CrashStore(MemStore::default());
        let original = running("T005", 1, 100);
        s.put_attempt(&original).unwrap();
        assert!(recover_orphans(&mut s, 10_000).is_err());
        assert_eq!(
            s.get_attempt(&TaskId::new("T005").unwrap(), 1),
            Some(original)
        );
        assert!(s.get_attempt(&TaskId::new("T005").unwrap(), 2).is_none());
    }

    #[test]
    fn attempt_and_version_overflow_are_refused_not_wrapped() {
        let mut s = MemStore::default();
        let mut max_attempt = running("T006", u32::MAX, 100);
        max_attempt.version = 3;
        let mut max_version = running("T007", 1, 100);
        max_version.version = u64::MAX;
        s.put_attempt(&max_attempt).unwrap();
        s.put_attempt(&max_version).unwrap();
        // A healthy orphan alongside proves refusal is per-record.
        s.put_attempt(&running("T008", 1, 100)).unwrap();

        let actions = recover_orphans(&mut s, 10_000).unwrap();
        assert!(actions.contains(&RecoveryAction::OverflowRefused {
            task_id: TaskId::new("T006").unwrap(),
            attempt: u32::MAX,
        }));
        assert!(actions.contains(&RecoveryAction::OverflowRefused {
            task_id: TaskId::new("T007").unwrap(),
            attempt: 1,
        }));
        assert!(actions.contains(&RecoveryAction::Requeued {
            task_id: TaskId::new("T008").unwrap(),
            from_attempt: 1,
            to_attempt: 2,
        }));
        // Refused records untouched: still RUNNING at original version.
        assert_eq!(
            s.get_attempt(&TaskId::new("T006").unwrap(), u32::MAX),
            Some(max_attempt)
        );
        assert_eq!(
            s.get_attempt(&TaskId::new("T007").unwrap(), 1),
            Some(max_version)
        );
        assert!(s.get_attempt(&TaskId::new("T007").unwrap(), 2).is_none());
    }

    #[test]
    fn legacy_record_without_outcome_field_defaults_unknown() {
        let legacy = r#"{"task_id":"T009","attempt":1,"state":"RUNNING",
            "lease_holder":"worker-7","lease_expires_ms":100,"version":3}"#;
        let r: AttemptRecord = serde_json::from_str(legacy).unwrap();
        assert!(r.outcome_unknown);
        // Explicit false round-trips as false.
        let mut fresh = running("T009", 1, 100);
        fresh.outcome_unknown = false;
        let back: AttemptRecord =
            serde_json::from_str(&serde_json::to_string(&fresh).unwrap()).unwrap();
        assert!(!back.outcome_unknown);
    }

    #[test]
    fn file_store_restart_recovery_requeues_exactly_once() {
        let path = temp_store_path("restart");
        {
            let mut s = FileDurableState::open(&path).unwrap();
            s.put_attempt(&running("T010", 1, 100)).unwrap();
        } // process "dies" with the attempt RUNNING
        {
            let mut s = FileDurableState::open(&path).unwrap();
            let actions = recover_orphans(&mut s, 10_000).unwrap();
            assert_eq!(
                actions,
                vec![RecoveryAction::Requeued {
                    task_id: TaskId::new("T010").unwrap(),
                    from_attempt: 1,
                    to_attempt: 2,
                }]
            );
        }
        {
            // Second restart: nothing RUNNING remains, no second requeue.
            let mut s = FileDurableState::open(&path).unwrap();
            assert_eq!(recover_orphans(&mut s, 10_000).unwrap(), vec![]);
            let old = s.get_attempt(&TaskId::new("T010").unwrap(), 1).unwrap();
            assert_eq!(old.state, TaskState::Cancelled);
            assert!(old.outcome_unknown);
            let next = s.get_attempt(&TaskId::new("T010").unwrap(), 2).unwrap();
            assert_eq!(next.state, TaskState::Ready);
            assert!(s.get_attempt(&TaskId::new("T010").unwrap(), 3).is_none());
        }
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn file_store_cas_and_pair_refusals_write_nothing() {
        let path = temp_store_path("refusals");
        let mut s = FileDurableState::open(&path).unwrap();
        s.put_attempt(&running("T011", 1, 100)).unwrap();

        // CAS with wrong expected version: refused, record untouched.
        let mut bumped = running("T011", 1, 100);
        bumped.version = 99;
        assert!(!s.compare_and_swap(&bumped, 98).unwrap());
        assert_eq!(
            s.get_attempt(&TaskId::new("T011").unwrap(), 1)
                .unwrap()
                .version,
            3
        );

        // Pair with malformed shape: error, nothing written.
        let cancelled = AttemptRecord {
            state: TaskState::Cancelled,
            version: 4,
            outcome_unknown: true,
            ..running("T011", 1, 100)
        };
        let wrong_successor = AttemptRecord {
            attempt: 3, // must be 2
            ..running("T011", 3, 0)
        };
        assert!(s.recover_pair(&cancelled, &wrong_successor, 3).is_err());
        assert_eq!(
            s.get_attempt(&TaskId::new("T011").unwrap(), 1)
                .unwrap()
                .state,
            TaskState::Running
        );
        assert!(s.get_attempt(&TaskId::new("T011").unwrap(), 3).is_none());

        // Pair against a stale expected version: Ok(false), nothing written.
        let successor = AttemptRecord {
            state: TaskState::Ready,
            version: 0,
            ..running("T011", 2, 0)
        };
        let stale_cancelled = AttemptRecord {
            version: 3, // shape-valid for expected 2, but stored version is 3
            ..cancelled.clone()
        };
        assert!(!s.recover_pair(&stale_cancelled, &successor, 2).unwrap());
        assert!(s.get_attempt(&TaskId::new("T011").unwrap(), 2).is_none());

        // Correct pair lands both, durably.
        assert!(s.recover_pair(&cancelled, &successor, 3).unwrap());
        drop(s);
        let s = FileDurableState::open(&path).unwrap();
        assert_eq!(
            s.get_attempt(&TaskId::new("T011").unwrap(), 1)
                .unwrap()
                .state,
            TaskState::Cancelled
        );
        assert_eq!(
            s.get_attempt(&TaskId::new("T011").unwrap(), 2)
                .unwrap()
                .state,
            TaskState::Ready
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
