//! Optional, local creator support reminders (carried over from PoseSnap).
//! Independent of settings and engine health; uses atomic persistence and exclusive locks.

use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

const GAP_MS: u64 = 10 * 60 * 1000;
const CLOSE_MS: u64 = 5_000;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Welcome,
    Frequent,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Event {
    Workspace,
    Creation {
        #[serde(rename = "operationId")]
        operation_id: String,
        #[serde(default = "default_count")]
        count: u8,
    },
    Status,
    Claim,
    Dismiss {
        #[serde(rename = "claimId")]
        claim_id: String,
    },
    Disable,
}

fn default_count() -> u8 {
    1
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    pub disabled: bool,
    pub pending: Option<Kind>,
    pub wait_ms: u64,
    pub claim: Option<Claim>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Claim {
    pub id: String,
    pub kind: Kind,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Record {
    version: u8,
    day: String,
    opens: u8,
    creations: u8,
    welcome_shown: bool,
    frequent_shown: bool,
    disabled: bool,
    not_before_ms: u64,
    operations: Vec<String>,
}

impl Record {
    fn new(day: &str) -> Self {
        Self {
            version: 1,
            day: day.into(),
            opens: 0,
            creations: 0,
            welcome_shown: false,
            frequent_shown: false,
            disabled: false,
            not_before_ms: 0,
            operations: vec![],
        }
    }

    fn roll(&mut self, day: &str) -> bool {
        if day <= self.day.as_str() || self.disabled {
            return false;
        }
        let cooldown = self.not_before_ms;
        *self = Self::new(day);
        self.not_before_ms = cooldown;
        true
    }

    fn pending(&self) -> Option<Kind> {
        if self.disabled {
            None
        } else if !self.frequent_shown && (self.opens >= 10 || self.creations >= 10) {
            Some(Kind::Frequent)
        } else if !self.welcome_shown && self.opens >= 3 {
            Some(Kind::Welcome)
        } else {
            None
        }
    }

    fn valid(&self) -> bool {
        self.version == 1
            && self.day.len() == 10
            && self.day.bytes().enumerate().all(|(i, c)| {
                if i == 4 || i == 7 {
                    c == b'-'
                } else {
                    c.is_ascii_digit()
                }
            })
            && self.opens <= 10
            && self.creations <= 10
            && self.operations.len() <= 10
            && self.operations.iter().all(|id| valid_id(id))
    }
}

fn valid_id(id: &str) -> bool {
    (8..=80).contains(&id.len())
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}

#[derive(Default)]
struct Session {
    opened: bool,
    dialog: Option<(String, File, u64)>,
}

pub struct Service {
    directory: PathBuf,
    session: Mutex<Session>,
}

struct Moment {
    day: String,
    ms: u64,
}

impl Service {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            session: Mutex::new(Session::default()),
        }
    }

    pub fn event(&self, event: Event) -> Result<Reply, String> {
        self.at(event, now()?)
    }

    fn at(&self, event: Event, now: Moment) -> Result<Reply, String> {
        let _ = fs::create_dir_all(&self.directory);
        let mut session = self.session.lock().map_err(|_| "Reminder unavailable")?;
        let _lock = exclusive(self.directory.join("engagement.lock"))?;
        let path = self.directory.join("engagement.json");
        let mut record = match fs::metadata(&path) {
            Ok(meta) if meta.len() <= 65_536 => {
                serde_json::from_slice::<Record>(&fs::read(&path).map_err(|_| "Reminder unavailable")?)
                    .ok()
                    .filter(Record::valid)
                    .ok_or("Reminder unavailable")?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Record::new(&now.day),
            _ => return Err("Reminder unavailable".into()),
        };

        let workspace = matches!(&event, Event::Workspace);
        let mut dismissed = false;
        let mut changed = record.roll(&now.day);
        let mut claim = None;

        match event {
            Event::Disable => {
                record.disabled = true;
                record.operations.clear();
                changed = true;
            }
            Event::Workspace if !session.opened => {
                if !record.disabled {
                    record.opens = (record.opens + 1).min(10);
                    changed = true;
                }
            }
            Event::Creation {
                operation_id,
                count,
            } => {
                if !valid_id(&operation_id) || !(1..=10).contains(&count) {
                    return Err("Invalid completion".into());
                }
                if !record.disabled
                    && record.creations < 10
                    && !record.operations.contains(&operation_id)
                {
                    record.creations = (record.creations + count).min(10);
                    record.operations.push(operation_id);
                    changed = true;
                }
            }
            Event::Claim
                if session.opened && session.dialog.is_none() && now.ms >= record.not_before_ms =>
            {
                if let Some(kind) = record.pending() {
                    let dialog = exclusive(self.directory.join("engagement-dialog.lock"))?;
                    let id = format!("{}-{}", std::process::id(), now.ms);
                    match kind {
                        Kind::Welcome => record.welcome_shown = true,
                        Kind::Frequent => record.frequent_shown = true,
                    }
                    record.not_before_ms = now.ms.saturating_add(GAP_MS + CLOSE_MS);
                    claim = Some((
                        Claim {
                            id: id.clone(),
                            kind,
                        },
                        dialog,
                        now.ms,
                    ));
                    changed = true;
                }
            }
            Event::Dismiss { claim_id } => {
                if let Some((id, _, claimed_at)) = &session.dialog {
                    if *id != claim_id || now.ms.saturating_sub(*claimed_at) < CLOSE_MS {
                        return Err("Closing is not available yet".into());
                    }
                    record.not_before_ms = now.ms.saturating_add(GAP_MS);
                    changed = true;
                    dismissed = true;
                } else {
                    return Err("No active reminder".into());
                }
            }
            _ => (),
        }

        if changed {
            let pending = path.with_extension("pending");
            let bytes = serde_json::to_vec(&record).map_err(|_| "Reminder unavailable")?;
            let mut file = File::create(&pending).map_err(|_| "Reminder unavailable")?;
            file.write_all(&bytes)
                .and_then(|_| file.sync_all())
                .map_err(|_| "Reminder unavailable")?;
            drop(file);
            fs::rename(pending, path).map_err(|_| "Reminder unavailable")?;
        }

        if workspace {
            session.opened = true;
        }
        let active_claim = claim.map(|(value, lock, at)| {
            session.dialog = Some((value.id.clone(), lock, at));
            value
        });
        if record.disabled || dismissed {
            session.dialog = None;
        }

        Ok(Reply {
            disabled: record.disabled,
            pending: record.pending(),
            wait_ms: record.not_before_ms.saturating_sub(now.ms),
            claim: active_claim,
        })
    }
}

fn exclusive(path: PathBuf) -> Result<File, String> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    options.open(path).map_err(|_| "Reminder unavailable".into())
}

fn now() -> Result<Moment, String> {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "Reminder unavailable")?
        .as_millis() as u64;
    #[cfg(windows)]
    {
        #[repr(C)]
        #[derive(Default)]
        struct SystemTimeLocal {
            year: u16,
            month: u16,
            weekday: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            millis: u16,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetLocalTime(time: *mut SystemTimeLocal);
        }
        let mut time = SystemTimeLocal::default();
        unsafe {
            GetLocalTime(&mut time);
        }
        Ok(Moment {
            day: format!("{:04}-{:02}-{:02}", time.year, time.month, time.day),
            ms,
        })
    }
    #[cfg(not(windows))]
    {
        Ok(Moment {
            day: "2026-01-01".into(),
            ms,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn t(day: &str, ms: u64) -> Moment {
        Moment {
            day: day.into(),
            ms,
        }
    }

    #[test]
    fn welcome_triggers_on_third_open_and_enforces_close_guard() {
        let dir = tempdir().unwrap();
        let s1 = Service::new(dir.path().to_path_buf());
        assert_eq!(s1.at(Event::Workspace, t("2026-11-29", 1000)).unwrap().pending, None);
        let s2 = Service::new(dir.path().to_path_buf());
        assert_eq!(s2.at(Event::Workspace, t("2026-11-29", 2000)).unwrap().pending, None);
        let s3 = Service::new(dir.path().to_path_buf());
        assert_eq!(
            s3.at(Event::Workspace, t("2026-11-29", 3000)).unwrap().pending,
            Some(Kind::Welcome)
        );
        let claimed = s3.at(Event::Claim, t("2026-11-29", 4000)).unwrap();
        let claim = claimed.claim.expect("welcome claim");
        assert_eq!(claim.kind, Kind::Welcome);
        // Too early to dismiss (< 5000ms)
        assert!(s3
            .at(Event::Dismiss { claim_id: claim.id.clone() }, t("2026-11-29", 6000))
            .is_err());
        // After 5000ms dismiss succeeds and sets cooldown
        let done = s3
            .at(Event::Dismiss { claim_id: claim.id }, t("2026-11-29", 9500))
            .unwrap();
        assert_eq!(done.wait_ms, GAP_MS);
    }

    #[test]
    fn frequent_triggers_on_ten_creations_and_disable_persists() {
        let dir = tempdir().unwrap();
        let svc = Service::new(dir.path().to_path_buf());
        svc.at(Event::Workspace, t("2026-11-29", 1000)).unwrap();
        for i in 0..10 {
            svc.at(
                Event::Creation {
                    operation_id: format!("op-cutout-{i:04}"),
                    count: 1,
                },
                t("2026-11-29", 2000 + i as u64 * 10),
            )
            .unwrap();
        }
        let status = svc.at(Event::Status, t("2026-11-29", 5000)).unwrap();
        assert_eq!(status.pending, Some(Kind::Frequent));
        let disabled = svc.at(Event::Disable, t("2026-11-29", 6000)).unwrap();
        assert!(disabled.disabled);
        assert_eq!(disabled.pending, None);
    }
}
