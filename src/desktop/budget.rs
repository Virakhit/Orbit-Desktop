//! Fixed-destination task inference reservations. Only UTC day and aggregate
//! count survive exit. No release on timeout: a call might have been billed.
use super::Fallible;
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Daily {
    day: u64,
    count: u32,
}
struct Budget {
    file: PathBuf,
    session: u32,
    limit: u32,
}
static ACTIVE: Mutex<Option<Budget>> = Mutex::new(None);
const ERROR: &str = "Cannot verify daily usage. Check OrbitDesktop storage before sending.";
const LIMIT: &str = "Request limit reached. Review usage and limits in Settings before continuing.";
fn today() -> Fallible<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| ERROR)?
        .as_secs()
        / 86400)
}
impl Budget {
    fn next(&self, mut d: Daily, day: u64) -> Fallible<Daily> {
        if d.day > day {
            return Err(ERROR);
        }
        if d.day != day {
            d = Daily { day, count: 0 }
        }
        if self.session >= self.limit || d.count >= self.limit * 3 {
            return Err(LIMIT);
        }
        d.count += 1;
        Ok(d)
    }
    fn reserve(&mut self) -> Fallible<()> {
        let d = match std::fs::read(&self.file) {
            Ok(v) => serde_json::from_slice(&v).map_err(|_| ERROR)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Daily::default(),
            Err(_) => return Err(ERROR),
        };
        let next = self.next(d, today()?)?;
        std::fs::create_dir_all(self.file.parent().ok_or(ERROR)?).map_err(|_| ERROR)?;
        std::fs::write(&self.file, serde_json::to_vec(&next).map_err(|_| ERROR)?)
            .map_err(|_| ERROR)?;
        self.session += 1;
        Ok(())
    }
}
pub fn begin(limit: u32) -> Fallible<()> {
    if !matches!(limit, 12 | 36 | 72) {
        return Err(ERROR);
    }
    let file = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(ERROR)?)
        .join("OrbitDesktop")
        .join("daily.json");
    *ACTIVE.lock().map_err(|_| ERROR)? = Some(Budget {
        file,
        limit,
        session: 0,
    });
    Ok(())
}
pub fn reserve() -> Fallible<()> {
    if let Some(b) = ACTIVE.lock().map_err(|_| ERROR)?.as_mut() {
        b.reserve()?
    }
    Ok(())
}
#[test]
fn resets_day_only_and_refuses_clock_rollback() {
    let mut b = Budget {
        file: PathBuf::new(),
        session: 0,
        limit: 12,
    };
    assert!(b.next(Daily { day: 4, count: 36 }, 4).is_err());
    assert!(b.next(Daily { day: 4, count: 1 }, 3).is_err());
    assert_eq!(b.next(Daily { day: 4, count: 36 }, 5).unwrap().count, 1);
    b.session = 12;
    assert!(b.next(Daily::default(), 6).is_err());
}
