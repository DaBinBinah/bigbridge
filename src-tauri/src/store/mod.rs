//! 本机数据库。所有数据只存在这台电脑上。

pub mod choice;
pub mod config;
pub mod expiry;
pub mod keys;
pub mod model_list;
pub mod platforms;
pub mod records;
pub mod tokens;

use std::path::Path;

use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::Connection;

use crate::error::AppResult;

pub type DbPool = Pool<SqliteConnectionManager>;

/// 数据库升级步骤：第 n 项把版本 n 升到 n+1。已发布的步骤不要改，新变化往后追加。
const MIGRATIONS: &[&str] = &["
CREATE TABLE app_config (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE platforms (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    preset     TEXT    NOT NULL DEFAULT '',
    name       TEXT    NOT NULL,
    api_url    TEXT    NOT NULL,
    format     TEXT    NOT NULL DEFAULT 'openai',
    enabled    INTEGER NOT NULL DEFAULT 1,
    sort_order INTEGER NOT NULL DEFAULT 0,
    model      TEXT    NOT NULL DEFAULT '',
    models     TEXT    NOT NULL DEFAULT '[]',
    last_error TEXT    NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE platform_keys (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    platform_id     INTEGER NOT NULL REFERENCES platforms(id) ON DELETE CASCADE,
    api_key         TEXT    NOT NULL,
    label           TEXT    NOT NULL DEFAULT '',
    enabled         INTEGER NOT NULL DEFAULT 1,
    sort_order      INTEGER NOT NULL DEFAULT 0,
    status          TEXT    NOT NULL DEFAULT 'unknown',
    status_reason   TEXT    NOT NULL DEFAULT '',
    cooldown_until  INTEGER,
    cooldown_streak INTEGER NOT NULL DEFAULT 0,
    last_error      TEXT    NOT NULL DEFAULT '',
    last_failed_at  INTEGER NOT NULL DEFAULT 0,
    last_used_at    INTEGER,
    created_at      INTEGER NOT NULL DEFAULT 0,
    UNIQUE (platform_id, api_key)
);
CREATE TABLE request_records (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    ts           INTEGER NOT NULL,
    platform     TEXT    NOT NULL DEFAULT '',
    key_label    TEXT    NOT NULL DEFAULT '',
    model        TEXT    NOT NULL DEFAULT '',
    actual_model TEXT    NOT NULL DEFAULT '',
    result       TEXT    NOT NULL,
    status_code  INTEGER,
    duration_ms  INTEGER NOT NULL DEFAULT 0,
    switches     TEXT    NOT NULL DEFAULT '[]'
);
CREATE TABLE daily_counts (
    day      TEXT PRIMARY KEY,
    requests INTEGER NOT NULL DEFAULT 0,
    switches INTEGER NOT NULL DEFAULT 0
);
", "
ALTER TABLE platforms ADD COLUMN no_usage INTEGER NOT NULL DEFAULT 0;
ALTER TABLE platform_keys ADD COLUMN expiry TEXT NOT NULL DEFAULT '';
ALTER TABLE platform_keys ADD COLUMN reminded INTEGER NOT NULL DEFAULT 0;
ALTER TABLE platform_keys ADD COLUMN expired_noted INTEGER NOT NULL DEFAULT 0;
ALTER TABLE request_records ADD COLUMN tokens INTEGER NOT NULL DEFAULT 0;
ALTER TABLE request_records ADD COLUMN tokens_estimated INTEGER NOT NULL DEFAULT 0;
CREATE TABLE daily_tokens (
    day    TEXT PRIMARY KEY,
    tokens INTEGER NOT NULL DEFAULT 0
);
", "
ALTER TABLE platforms ADD COLUMN own_models TEXT NOT NULL DEFAULT '[]';
ALTER TABLE platforms ADD COLUMN models_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE platforms ADD COLUMN model_ok TEXT NOT NULL DEFAULT '';
ALTER TABLE platforms ADD COLUMN model_note TEXT NOT NULL DEFAULT '';
", "
-- 旧版的“先用这个”改成“用完再换”：把它排到最上面，是某把 Key 就再排到这个平台的第一把
UPDATE platform_keys SET sort_order = (SELECT MIN(k.sort_order) - 1 FROM platform_keys k WHERE k.platform_id = platform_keys.platform_id)
WHERE id = (SELECT json_extract(value, '$.key') FROM app_config WHERE key = 'pinned' AND json_valid(value));
UPDATE platforms SET sort_order = (SELECT MIN(sort_order) - 1 FROM platforms)
WHERE id = (SELECT COALESCE(json_extract(value, '$.platform'), (SELECT platform_id FROM platform_keys WHERE id = json_extract(value, '$.key')))
    FROM app_config WHERE key = 'pinned' AND json_valid(value));
INSERT OR REPLACE INTO app_config(key, value) SELECT 'notice', json_object('kind', 'moved', 'name', name, 'strategy', 'drain') FROM platforms
WHERE id = (SELECT COALESCE(json_extract(value, '$.platform'), (SELECT platform_id FROM platform_keys WHERE id = json_extract(value, '$.key')))
    FROM app_config WHERE key = 'pinned' AND json_valid(value));
INSERT OR REPLACE INTO app_config(key, value) SELECT 'strategy', 'drain' WHERE EXISTS (SELECT 1 FROM app_config WHERE key = 'notice');
DELETE FROM app_config WHERE key IN ('pinned', 'pinLost');
"];

#[cfg(not(test))]
pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

// 测试里可以把钟拨快，模拟过了 0 点或电脑睡醒
#[cfg(test)]
thread_local!(static OFFSET: std::cell::Cell<i64> = const { std::cell::Cell::new(0) });
#[cfg(test)]
pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis() + OFFSET.with(|o| o.get())
}
#[cfg(test)]
pub fn set_clock_offset(ms: i64) {
    OFFSET.with(|o| o.set(ms));
}

/// 打开数据库（没有就新建）并升级到最新版本。
pub fn open(file: &Path) -> AppResult<DbPool> {
    private_file(file)?;
    upgrade(file, MIGRATIONS)?;
    let manager = SqliteConnectionManager::file(file).with_init(|c| {
        c.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA busy_timeout=5000; PRAGMA foreign_keys=ON; PRAGMA synchronous=NORMAL;",
        )
    });
    Ok(Pool::builder().max_size(8).min_idle(Some(1)).build(manager)?)
}

fn version(c: &Connection) -> AppResult<usize> {
    Ok(c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize)
}

/// 数据表有变化时，先备份再升级；没升级成功就把备份放回去。
fn upgrade(file: &Path, steps: &[&str]) -> AppResult<()> {
    let mut c = Connection::open(file)?;
    c.busy_timeout(std::time::Duration::from_secs(5))?;
    let from = version(&c)?;
    if from == 0 || from >= steps.len() {
        // 新装的没有东西可备份；已经最新的不用动
        return migrate(&mut c, steps);
    }
    let backup = file.with_extension("backup.db");
    private_file(&backup)?;
    c.backup("main", &backup, None)?;
    if let Err(e) = migrate(&mut c, steps) {
        tracing::error!("数据升级没成功，放回备份：{e}");
        c.restore("main", &backup, None::<fn(rusqlite::backup::Progress)>)?;
        return crate::error::msg("新版本没能升级你的数据，已经恢复成升级前的样子，Key 和设置都还在。请到官网重新下载安装");
    }
    // 里面有 Key，用完就删，不多留一份
    std::fs::remove_file(&backup)?;
    Ok(())
}

/// Mac 和 Linux：数据库只让自己可读写。SQLite 的临时文件会沿用同样的权限。
#[cfg(unix)]
fn private_file(file: &Path) -> AppResult<()> {
    use std::fs::{OpenOptions, Permissions};
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    OpenOptions::new().create(true).append(true).mode(0o600).open(file)?;
    std::fs::set_permissions(file, Permissions::from_mode(0o600))?;
    Ok(())
}
#[cfg(not(unix))]
fn private_file(_: &Path) -> AppResult<()> {
    Ok(())
}

/// 先读再改再写的几步连着做完，中间不让别的任务插进来。已经在一整批操作里时直接做。
pub fn together<T>(c: &Connection, f: impl FnOnce() -> AppResult<T>) -> AppResult<T> {
    if !c.is_autocommit() {
        return f();
    }
    c.execute_batch("BEGIN IMMEDIATE")?;
    let r = f();
    c.execute_batch(if r.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
    r
}

fn migrate(conn: &mut Connection, steps: &[&str]) -> AppResult<()> {
    let from = version(conn)?;
    if from > steps.len() {
        return crate::error::msg("数据库来自更新版本的大桥，请先升级软件");
    }
    for (i, sql) in steps.iter().enumerate().skip(from) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", i as i64 + 1)?;
        tx.commit()?;
    }
    Ok(())
}

#[cfg(test)]
pub fn test_pool() -> (tempfile::TempDir, DbPool) {
    let dir = tempfile::tempdir().unwrap();
    let pool = open(&dir.path().join("bigbridge.db")).unwrap();
    (dir, pool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrate_runs_only_new_steps_and_rolls_back_on_error() {
        let mut c = Connection::open_in_memory().unwrap();
        migrate(&mut c, &["CREATE TABLE a(x)"]).unwrap();
        migrate(&mut c, &["CREATE TABLE a(x)", "CREATE TABLE b(x)"]).unwrap();
        // 第三步中途出错：整步作废，版本号不变，修好后还能继续
        let bad = ["CREATE TABLE a(x)", "CREATE TABLE b(x)", "CREATE TABLE c(x); 错误"];
        assert!(migrate(&mut c, &bad).is_err());
        migrate(&mut c, &["", "", "CREATE TABLE c(x)"]).unwrap();
        let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, 3);
        assert!(migrate(&mut c, &["", ""]).is_err(), "旧软件不能打开新数据库");
    }

    /// 已经装过旧版的用户：升级后原来的平台和模型都在。
    #[test]
    fn old_database_keeps_its_models() {
        let mut c = Connection::open_in_memory().unwrap();
        migrate(&mut c, &MIGRATIONS[..2]).unwrap();
        c.execute_batch(
            "INSERT INTO platforms(id, name, api_url, model, models) VALUES(1, '甲', 'https://a.com/v1', '333', '[]');
             INSERT INTO platforms(id, name, api_url, model, models) VALUES(2, '乙', 'https://b.com/v1', 'm1', '[\"m1\",\"m2\"]');",
        )
        .unwrap();
        migrate(&mut c, MIGRATIONS).unwrap();
        let p = platforms::list(&c).unwrap();
        assert_eq!((p[0].model.as_str(), p[0].all_models()), ("333", vec!["333"]));
        assert_eq!((p[1].model.as_str(), p[1].all_models()), ("m1", vec!["m1", "m2"]));
        assert!(p.iter().all(|p| p.models_at == 0 && p.model_ok.is_empty() && p.model_note.is_none()));
    }

    /// 旧版的“先用这个”：换成用完再换并排到最上面；Key、有效期、记录、Token 都不丢。
    #[test]
    fn old_first_choice_becomes_top_of_the_list() {
        let old = |config: &str| {
            let mut c = Connection::open_in_memory().unwrap();
            migrate(&mut c, &MIGRATIONS[..3]).unwrap();
            c.execute_batch(&format!(
                "INSERT INTO platforms(id, name, api_url, sort_order) VALUES(1, '甲', 'https://a.com', 0), (2, '乙', 'https://b.com', 1), (3, '丙', 'https://c.com', 2);
                 INSERT INTO platform_keys(id, platform_id, api_key, label, sort_order, expiry)
                 VALUES(10, 1, 'sk-1', '主号', 1, ''), (20, 3, 'sk-2', '主号', 1, 'never'), (21, 3, 'sk-3', '小号', 2, '2099-01-01'), (22, 3, 'sk-4', '小号 2', 3, '');
                 INSERT INTO request_records(ts, platform, result, tokens) VALUES(1, '丙', 'ok', 7);
                 INSERT INTO daily_tokens VALUES('2026-12-29', 123);
                 INSERT INTO app_config VALUES('localKey', 'bb-x'){config};"
            ))
            .unwrap();
            migrate(&mut c, MIGRATIONS).unwrap();
            let one = |sql: &str| c.query_row(sql, [], |r| r.get::<_, String>(0)).unwrap();
            assert_eq!(one("SELECT group_concat(api_key || expiry) FROM (SELECT * FROM platform_keys ORDER BY id)"), "sk-1,sk-2never,sk-32099-01-01,sk-4");
            assert_eq!(one("SELECT (SELECT sum(tokens) FROM daily_tokens) || ' ' || (SELECT sum(tokens) FROM request_records) || ' ' || (SELECT value FROM app_config WHERE key = 'localKey')"), "123 7 bb-x");
            assert_eq!(one("SELECT count(*) || '' FROM app_config WHERE key LIKE 'pin%'"), "0");
            let ps: Vec<String> = platforms::list(&c).unwrap().into_iter().map(|p| p.name).collect();
            let ks: Vec<i64> = keys::list_all(&c).unwrap().into_iter().filter(|k| k.platform_id == 3).map(|k| k.id).collect();
            (choice::strategy(&c).unwrap(), ps.concat(), ks, choice::notice(&c).unwrap().map(|n| (n.kind, n.name, n.strategy)))
        };
        let moved = |name: &str| Some(("moved".to_string(), name.to_string(), "drain".to_string()));
        let (rotate, drain) = ("rotate".to_string(), "drain".to_string());
        let keys = vec![20, 21, 22];
        assert_eq!(old(""), (rotate.clone(), "甲乙丙".into(), keys.clone(), None), "没选过");
        assert_eq!(old(", ('strategy', 'rotate')"), (rotate.clone(), "甲乙丙".into(), keys.clone(), None));
        assert_eq!(old(", ('strategy', 'drain')"), (drain.clone(), "甲乙丙".into(), keys.clone(), None));
        assert_eq!(old(", ('pinned', '{\"platform\":2}'), ('strategy', 'rotate')"), (drain.clone(), "乙甲丙".into(), keys.clone(), moved("乙")));
        assert_eq!(old(", ('pinned', '{\"key\":22}')"), (drain, "丙甲乙".into(), vec![22, 20, 21], moved("丙")), "指定的是 Key");
        assert_eq!(old(", ('pinned', '{\"key\":99}'), ('pinLost', '{}')"), (rotate.clone(), "甲乙丙".into(), keys.clone(), None), "指定的已经不在了");
        assert_eq!(old(", ('pinned', '坏的')"), (rotate, "甲乙丙".into(), keys, None));
    }

    /// 新版本要改数据表：成功就用新的，备份删掉；失败就和升级前一模一样。
    #[test]
    fn upgrade_backs_up_first_and_restores_when_it_fails() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.db");
        let backup = dir.path().join("a.backup.db");
        let old = ["CREATE TABLE a(x)"];
        let good = [old[0], "ALTER TABLE a ADD COLUMN y", "CREATE TABLE b(x)"];
        let bad = [old[0], "ALTER TABLE a ADD COLUMN y; DELETE FROM a", "CREATE TABLE b(x); 错误"];
        let look = || {
            let c = Connection::open(&file).unwrap();
            let rows: i64 = c.query_row("SELECT count(*) FROM a", [], |r| r.get(0)).unwrap();
            let sql: String = c.query_row("SELECT group_concat(sql) FROM sqlite_master", [], |r| r.get(0)).unwrap();
            (version(&c).unwrap(), rows, sql)
        };
        upgrade(&file, &old).unwrap();
        Connection::open(&file).unwrap().execute_batch("PRAGMA journal_mode=WAL; INSERT INTO a VALUES('sk-1')").unwrap();
        let before = look();
        assert!(!backup.exists(), "新装的不用备份");
        // 前一步已经改了表、删了数据，后一步才失败：也要全部恢复
        let e = upgrade(&file, &bad).unwrap_err().to_string();
        assert!(e.contains("已经恢复"), "{e}");
        assert_eq!(look(), before);
        assert!(backup.exists());
        upgrade(&file, &good).unwrap();
        assert_eq!((look().0, look().1), (3, 1));
        assert!(!backup.exists(), "升级成功后不多留一份 Key");
        // 已经最新：不再备份
        upgrade(&file, &good).unwrap();
        assert!(!backup.exists());
        // 旧软件打不开新数据库，也不动它
        assert!(upgrade(&file, &old).is_err());
        assert_eq!(look().0, 3);
    }

    #[cfg(unix)]
    #[test]
    fn database_files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, pool) = test_pool();
        config::set_value(&pool.get().unwrap(), "a", "b").unwrap();
        let mut n = 0;
        for f in std::fs::read_dir(dir.path()).unwrap() {
            let f = f.unwrap();
            assert_eq!(f.metadata().unwrap().permissions().mode() & 0o777, 0o600, "{:?}", f.path());
            n += 1;
        }
        assert!(n >= 2, "应当有数据库和它的临时文件");
    }
}
