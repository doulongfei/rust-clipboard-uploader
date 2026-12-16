use crate::{
    capture::Snapshot,
    config::{data_dir, Config},
    upload::Link,
};
use anyhow::{ensure, Context, Result};
use chrono::Local;
use rusqlite::{params, Connection};
use std::path::Path;

pub struct Record {
    pub id: i64,
    pub url: String,
    pub link: Link,
    pub date: String,
    pub thumb: Option<Vec<u8>>,
    pub source: String,
    pub src: String,
    #[cfg(target_os = "macos")]
    pub dimensions: (i64, i64),
}
pub struct Store(pub Connection);
pub struct Restored {
    pub id: String,
    pub shot: Snapshot,
    pub state: String,
    pub automatic: bool,
    pub expires: i64,
}
pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
impl Store {
    pub fn open() -> Result<Self> {
        Self::at(&data_dir().context("数据目录不可用")?.join("history.db"))
    }
    pub fn at(path: &Path) -> Result<Self> {
        let mut db = Connection::open(path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        }
        db.busy_timeout(std::time::Duration::from_millis(120))?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        ensure!(version <= 2, "数据库由更高版本创建");
        if version < 2 {
            let old: bool = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='history')",
                [],
                |r| r.get(0),
            )?;
            if old {
                db.backup(
                    rusqlite::DatabaseName::Main,
                    path.with_extension(format!("v{version}-{}.bak", uuid::Uuid::new_v4())),
                    None,
                )?;
            }
            let tx = db.transaction()?;
            // Keep the original history table and IDs, including rows from v1.
            tx.execute_batch("CREATE TABLE IF NOT EXISTS history(id INTEGER PRIMARY KEY AUTOINCREMENT,url TEXT NOT NULL,src TEXT NOT NULL DEFAULT '',uploaded_at TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS metadata(history_id INTEGER PRIMARY KEY,uid TEXT UNIQUE,source TEXT,width INTEGER,height INTEGER,hash TEXT,ms INTEGER,thumb BLOB,extra TEXT);
 CREATE TABLE IF NOT EXISTS pending(uid TEXT PRIMARY KEY,target TEXT,bytes BLOB,hash TEXT,source TEXT,width INTEGER,height INTEGER,state TEXT,expires INTEGER);
 CREATE TRIGGER IF NOT EXISTS history_cleanup AFTER DELETE ON history BEGIN DELETE FROM metadata WHERE history_id=OLD.id; END;
 PRAGMA user_version=2;")?;
            tx.prepare("SELECT id,url,src,uploaded_at FROM history LIMIT 0")?;
            tx.commit()?;
        }
        db.execute_batch("PRAGMA secure_delete=ON;
        CREATE TABLE IF NOT EXISTS pending_plans(uid TEXT PRIMARY KEY, plan TEXT NOT NULL);
        CREATE TRIGGER IF NOT EXISTS plan_cleanup AFTER DELETE ON pending BEGIN DELETE FROM pending_plans WHERE uid=OLD.uid; END;")?;
        Ok(Self(db))
    }
    pub fn list(&self, offset: usize, limit: usize, search: &str) -> Result<Vec<Record>> {
        let mut q=self.0.prepare("SELECT h.id,h.url,h.uploaded_at,m.thumb,coalesce(m.source,''),h.src,coalesce(m.width,0),coalesce(m.height,0),m.extra FROM history h LEFT JOIN metadata m ON h.id=m.history_id WHERE instr(lower(h.url||' '||h.uploaded_at),lower(?1))>0 ORDER BY h.id DESC LIMIT ?2 OFFSET ?3")?;
        let rows = q.query_map(params![search, limit, offset], |r| {
            Ok(Record {
                link: r
                    .get::<_, Option<String>>(8)?
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_default(),
                id: r.get(0)?,
                url: r.get(1)?,
                date: r.get(2)?,
                thumb: r.get(3)?,
                source: r.get(4)?,
                src: r.get(5)?,
                #[cfg(target_os = "macos")]
                dimensions: (r.get(6)?, r.get(7)?),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn delete(&self, id: Option<i64>) -> Result<()> {
        self.0
            .execute("DELETE FROM history WHERE ?1 IS NULL OR id=?1", [id])?;
        Ok(())
    }
    pub fn prune(&self, c: &Config) -> Result<()> {
        if c.history.retention_days > 0 {
            let cutoff = (Local::now() - chrono::Duration::days(c.history.retention_days as i64))
                .format("%F %T")
                .to_string();
            self.0
                .execute("DELETE FROM history WHERE uploaded_at < ?1", [cutoff])?;
        }
        self.0
            .execute("DELETE FROM pending WHERE expires<=?1", [now()])?;
        Ok(())
    }
    pub fn finish(
        &mut self,
        id: &str,
        s: &Snapshot,
        l: &Link,
        ms: i64,
        history: bool,
    ) -> Result<()> {
        // This operation is local only. Never re-enter the HTTP worker after remote success.
        for attempt in 0..3 {
            match self.commit_result(id, s, l, ms, history) {
                Ok(()) => return Ok(()),
                Err(e) if attempt == 2 => return Err(e),
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(30 << attempt)),
            }
        }
        unreachable!()
    }
    fn commit_result(
        &mut self,
        id: &str,
        s: &Snapshot,
        l: &Link,
        ms: i64,
        history: bool,
    ) -> Result<()> {
        let tx = self.0.transaction()?;
        if history {
            tx.execute(
                "INSERT INTO history(url,src,uploaded_at) VALUES(?1,?2,?3)",
                params![l.url, l.src, Local::now().format("%F %T").to_string()],
            )?;
            tx.execute(
                "INSERT INTO metadata VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                params![
                    tx.last_insert_rowid(),
                    id,
                    s.source,
                    s.width,
                    s.height,
                    s.hash,
                    ms,
                    rusqlite::types::Null,
                    serde_json::to_string(l)?
                ],
            )?;
        }
        tx.execute("DELETE FROM pending WHERE uid=?1", [id])?;
        tx.commit()?;
        Ok(())
    }
    pub fn cache(&self, c: &Config, id: &str, s: &Snapshot) -> Result<()> {
        if c.cache.mode != "disk" {
            return Ok(());
        }
        let used: usize = self.0.query_row(
            "SELECT coalesce(sum(length(bytes)),0) FROM pending",
            [],
            |r| r.get(0),
        )?;
        ensure!(
            used + s.data.len() <= c.cache.disk_limit_mb * 1048576,
            "磁盘队列已满"
        );
        let tx = self.0.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO pending VALUES(?1,?2,?3,?4,?5,?6,?7,'queued',?8)",
            params![
                id,
                c.target(),
                s.data.as_ref(),
                s.hash,
                s.source,
                s.width,
                s.height,
                now() + 86400
            ],
        )?;
        tx.execute(
            "INSERT INTO pending_plans VALUES(?1,?2)",
            params![id, serde_json::to_string(&s.plan)?],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn save_plan(&self, id: &str, plan: &crate::imgbed::Plan) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO pending_plans VALUES(?1,?2)",
            params![id, serde_json::to_string(plan)?],
        )?;
        Ok(())
    }
    pub fn stage(&self, id: &str, state: &str, expiry: i64) -> Result<()> {
        let changed = self.0.execute(
            "UPDATE pending SET state=?2,expires=?3 WHERE uid=?1",
            params![id, state, expiry],
        )?;
        ensure!(changed == 1, "缓存已过期");
        Ok(())
    }
    pub fn forget(&self, id: &str) -> Result<()> {
        self.0.execute("DELETE FROM pending WHERE uid=?1", [id])?;
        Ok(())
    }
    pub fn restore(&self, c: &Config) -> Result<Vec<Restored>> {
        self.prune(c)?;
        let mut result = Vec::new();
        if c.cache.mode != "disk" {
            return Ok(result);
        }
        let mut q=self.0.prepare("SELECT uid,bytes,hash,source,width,height,state,length(bytes),expires,(SELECT plan FROM pending_plans WHERE uid=pending.uid) FROM pending WHERE target IN (?1,?2) ORDER BY rowid")?;
        let mut rows = q.query([c.target(), c.legacy_target()])?;
        let mut left = c.cache.memory_limit_mb * 1048576;
        while let Some(r) = rows.next()? {
            let size: usize = r.get(7)?;
            if size > left || result.len() >= c.upload.queue_capacity {
                break;
            }
            let data: Vec<u8> = r.get(1)?;
            let mut s = Snapshot::new(data, r.get(4)?, r.get(5)?, "恢复");
            if let Some(plan) = r.get::<_, Option<String>>(9)? {
                s.plan = serde_json::from_str(&plan).context("无法恢复上传计划")?;
            }
            ensure!(
                s.hash == r.get::<_, String>(2)?,
                "离线缓存校验失败，已停止恢复"
            );
            let src: String = r.get(3)?;
            result.push(Restored {
                id: r.get(0)?,
                shot: s,
                state: r.get(6)?,
                expires: r.get(8)?,
                automatic: matches!(src.as_str(), "自动" | "目录"),
            });
            left -= size;
        }
        Ok(result)
    }
}
