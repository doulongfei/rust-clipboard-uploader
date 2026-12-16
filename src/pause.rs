// Keep this outside the editable YAML so an old draft cannot undo a pause.
use crate::config::atomic_write;
use anyhow::{ensure, Result};
use std::{fs, io::ErrorKind, path::Path, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pause {
    Off,
    Manual,
    Until(i64),
}
impl Pause {
    pub fn load(path: &Path, now: i64) -> Result<Self> {
        match fs::read_to_string(path) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::Off),
            Err(e) => Err(e.into()),
            Ok(v) if v == "manual" => Ok(Self::Manual),
            Ok(v) => {
                let end: i64 = v.parse()?;
                ensure!(end > 0, "无效暂停时间");
                Ok(if end > now {
                    Self::Until(end)
                } else {
                    Self::Off
                })
            }
        }
    }
    pub fn save(self, path: &Path) -> Result<()> {
        match self {
            Self::Off => match fs::remove_file(path) {
                Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
                _ => Ok(()),
            },
            Self::Manual => atomic_write(path, b"manual"),
            Self::Until(t) => atomic_write(path, t.to_string().as_bytes()),
        }
    }
    pub fn remaining(self, now: i64) -> Option<Duration> {
        match self {
            Self::Until(end) => Some(Duration::from_secs(
                end.saturating_sub(now).clamp(0, 60) as u64
            )),
            _ => None,
        }
    }
}
