//! A disposable SQLite cache of what cs needs from each session file.
//! Session files are append-only, so each pass reads only the bytes added since
//! the last one. Delete the file and it is rebuilt.

use crate::model::SessionRow;
use crate::parse::{Parsed, Prompt, parse_reader};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Instant, UNIX_EPOCH};

/// Bump whenever parse rules change, so existing caches rebuild themselves.
const SCHEMA: i64 = 2;
const FIRST_PROMPT_MAX: usize = 600;
const PROMPT_MAX: usize = 20_000;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Stats {
    pub files: usize,
    pub parsed: usize,
    pub bytes: u64,
    pub removed: usize,
    pub ms: u128,
}

pub struct Index {
    conn: Connection,
}

struct FileInfo {
    id: String,
    project_dir: String,
    path: PathBuf,
    size: u64,
    mtime: i64,
    created: i64,
}

struct Job {
    info: FileInfo,
    from: u64,
    reset: bool,
}

fn e<E: std::fmt::Display>(x: E) -> String {
    x.to_string()
}

fn cap(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => s[..i].to_string(),
        None => s.to_string(),
    }
}

fn nanos(t: std::io::Result<std::time::SystemTime>) -> Option<i64> {
    t.ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i64)
}

/// Every <project>/<session>.jsonl, one level deep. Subfolders (subagents,
/// tool results) are skipped. If an id shows up twice, the bigger file wins.
fn list_files(projects: &Path) -> Vec<FileInfo> {
    let mut by_id: HashMap<String, FileInfo> = HashMap::new();
    let Ok(dirs) = std::fs::read_dir(projects) else {
        return vec![];
    };
    for d in dirs.flatten() {
        if !d.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let project_dir = d.file_name().to_string_lossy().into_owned();
        let Ok(files) = std::fs::read_dir(d.path()) else {
            continue;
        };
        for f in files.flatten() {
            let path = f.path();
            if path.extension().and_then(|x| x.to_str()) != Some("jsonl") {
                continue;
            }
            let Ok(meta) = f.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let Some(id) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
                continue;
            };
            let mtime = nanos(meta.modified()).unwrap_or(0);
            let created = nanos(meta.created()).unwrap_or(mtime) / 1_000_000;
            let info = FileInfo {
                id: id.clone(),
                project_dir: project_dir.clone(),
                path,
                size: meta.len(),
                mtime,
                created,
            };
            match by_id.get(&id) {
                Some(old) if old.size >= info.size => {}
                _ => {
                    by_id.insert(id, info);
                }
            }
        }
    }
    by_id.into_values().collect()
}

fn run_job(j: &Job) -> std::io::Result<Parsed> {
    let mut f = File::open(&j.info.path)?;
    f.seek(SeekFrom::Start(j.from))?;
    parse_reader(BufReader::with_capacity(1 << 20, f))
}

fn run_all(jobs: &[Job]) -> Vec<std::io::Result<Parsed>> {
    if jobs.is_empty() {
        return vec![];
    }
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 8)
        .min(jobs.len());
    let next = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<std::io::Result<Parsed>>>> =
        (0..jobs.len()).map(|_| Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= jobs.len() {
                        break;
                    }
                    let r = run_job(&jobs[i]);
                    *slots[i].lock().unwrap() = Some(r);
                }
            });
        }
    });
    slots
        .into_iter()
        .map(|m| m.into_inner().unwrap().unwrap())
        .collect()
}

fn merge(mut row: SessionRow, p: &Parsed) -> SessionRow {
    if p.custom_title.is_some() {
        row.custom_title = p.custom_title.clone();
    }
    if p.ai_title.is_some() {
        row.ai_title = p.ai_title.clone();
    }
    if p.last_prompt.is_some() {
        row.last_prompt = p.last_prompt.clone();
    }
    if row.started.is_none() {
        row.started = p.first_ts.clone();
    }
    if p.last_ts.is_some() {
        row.last_active = p.last_ts.clone();
    }
    if row.cwd.is_none() {
        row.cwd = p.cwd.clone();
    }
    if p.branch.is_some() {
        row.branch = p.branch.clone();
    }
    if row.entrypoint.is_none() {
        row.entrypoint = p.entrypoint.clone();
    }
    if row.first_uuid.is_none() {
        row.first_uuid = p.first_uuid.clone();
    }
    if row.first_prompt.is_none() {
        row.first_prompt = p.prompts.first().map(|x| cap(&x.text, FIRST_PROMPT_MAX));
    }
    row.prompt_count += p.prompts.len() as i64;
    row
}

const COLS: &str = "id, project_dir, custom_title, ai_title, last_prompt, first_prompt, cwd, branch, entrypoint, started, last_active, prompt_count, first_uuid, created, unreadable";

fn read_row(r: &rusqlite::Row) -> rusqlite::Result<SessionRow> {
    Ok(SessionRow {
        id: r.get(0)?,
        project_dir: r.get(1)?,
        custom_title: r.get(2)?,
        ai_title: r.get(3)?,
        last_prompt: r.get(4)?,
        first_prompt: r.get(5)?,
        cwd: r.get(6)?,
        branch: r.get(7)?,
        entrypoint: r.get(8)?,
        started: r.get(9)?,
        last_active: r.get(10)?,
        prompt_count: r.get(11)?,
        first_uuid: r.get(12)?,
        created: r.get(13)?,
        unreadable: r.get::<_, i64>(14)? != 0,
    })
}

impl Index {
    pub fn open(path: &Path) -> Result<Index, String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(e)?;
        }
        let conn = Connection::open(path).map_err(e)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(e)?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")
            .map_err(e)?;
        let v: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(e)?;
        if v != SCHEMA {
            conn.execute_batch(&format!(
                "DROP TABLE IF EXISTS sessions; DROP TABLE IF EXISTS prompts;
                 CREATE TABLE sessions(
                   id TEXT PRIMARY KEY, project_dir TEXT NOT NULL, path TEXT NOT NULL,
                   size INTEGER NOT NULL, mtime INTEGER NOT NULL, offset INTEGER NOT NULL, created INTEGER NOT NULL,
                   custom_title TEXT, ai_title TEXT, last_prompt TEXT, first_prompt TEXT, cwd TEXT, branch TEXT,
                   entrypoint TEXT, started TEXT, last_active TEXT, prompt_count INTEGER NOT NULL DEFAULT 0,
                   first_uuid TEXT, unreadable INTEGER NOT NULL DEFAULT 0);
                 CREATE TABLE prompts(session_id TEXT NOT NULL, seq INTEGER NOT NULL, ts TEXT, text TEXT NOT NULL,
                   PRIMARY KEY(session_id, seq)) WITHOUT ROWID;
                 PRAGMA user_version = {SCHEMA};"
            ))
            .map_err(e)?;
        }
        Ok(Index { conn })
    }

    pub fn update(&mut self, projects: &Path) -> Result<Stats, String> {
        let t0 = Instant::now();
        let files = list_files(projects);
        let mut known: HashMap<String, (String, i64, i64, i64)> = HashMap::new();
        {
            let mut st = self
                .conn
                .prepare("SELECT id, path, size, mtime, offset FROM sessions")
                .map_err(e)?;
            let it = st
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?),
                    ))
                })
                .map_err(e)?;
            for x in it {
                let (id, v) = x.map_err(e)?;
                known.insert(id, v);
            }
        }
        let present: HashSet<String> = files.iter().map(|f| f.id.clone()).collect();
        let mut jobs = Vec::new();
        for info in files {
            let path = info.path.to_string_lossy().into_owned();
            match known.get(&info.id) {
                None => jobs.push(Job {
                    info,
                    from: 0,
                    reset: true,
                }),
                Some((p, size, mtime, offset)) => {
                    if *p != path || (info.size as i64) < *offset {
                        jobs.push(Job {
                            info,
                            from: 0,
                            reset: true,
                        });
                    } else if info.size as i64 == *size && info.mtime == *mtime {
                        continue;
                    } else {
                        let from = *offset as u64;
                        jobs.push(Job {
                            info,
                            from,
                            reset: false,
                        });
                    }
                }
            }
        }
        jobs.sort_by_key(|j| std::cmp::Reverse(j.info.size.saturating_sub(j.from)));
        let results = run_all(&jobs);

        let mut stats = Stats {
            files: present.len(),
            ..Default::default()
        };
        let tx = self.conn.transaction().map_err(e)?;
        for (job, res) in jobs.iter().zip(results) {
            let info = &job.info;
            let prev: Option<SessionRow> = if job.reset {
                None
            } else {
                tx.query_row(
                    &format!("SELECT {COLS} FROM sessions WHERE id = ?1"),
                    [&info.id],
                    read_row,
                )
                .optional()
                .map_err(e)?
            };
            let base = prev.unwrap_or_else(|| SessionRow {
                id: info.id.clone(),
                project_dir: info.project_dir.clone(),
                created: info.created,
                ..Default::default()
            });
            let (row, size, offset) = match res {
                Ok(p) => {
                    if job.reset {
                        tx.execute("DELETE FROM prompts WHERE session_id = ?1", [&info.id])
                            .map_err(e)?;
                    }
                    let mut ins = tx.prepare_cached("INSERT OR REPLACE INTO prompts(session_id, seq, ts, text) VALUES (?1, ?2, ?3, ?4)").map_err(e)?;
                    for (i, pr) in p.prompts.iter().enumerate() {
                        ins.execute(params![
                            info.id,
                            base.prompt_count + i as i64,
                            pr.ts,
                            cap(&pr.text, PROMPT_MAX)
                        ])
                        .map_err(e)?;
                    }
                    stats.parsed += 1;
                    stats.bytes += p.consumed;
                    let offset = job.from + p.consumed;
                    let mut row = merge(base, &p);
                    row.unreadable = false;
                    (row, info.size as i64, offset as i64)
                }
                Err(_) => {
                    let mut row = base;
                    row.unreadable = true;
                    // size -1 makes the next pass try again
                    (row, -1, if job.reset { 0 } else { job.from as i64 })
                }
            };
            tx.execute(
                "INSERT OR REPLACE INTO sessions(id, project_dir, path, size, mtime, offset, created, custom_title, ai_title,
                   last_prompt, first_prompt, cwd, branch, entrypoint, started, last_active, prompt_count, first_uuid, unreadable)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
                params![
                    row.id,
                    info.project_dir,
                    info.path.to_string_lossy(),
                    size,
                    info.mtime,
                    offset,
                    row.created,
                    row.custom_title,
                    row.ai_title,
                    row.last_prompt,
                    row.first_prompt,
                    row.cwd,
                    row.branch,
                    row.entrypoint,
                    row.started,
                    row.last_active,
                    row.prompt_count,
                    row.first_uuid,
                    row.unreadable as i64
                ],
            )
            .map_err(e)?;
        }
        for id in known.keys().filter(|id| !present.contains(*id)) {
            tx.execute("DELETE FROM sessions WHERE id = ?1", [id])
                .map_err(e)?;
            tx.execute("DELETE FROM prompts WHERE session_id = ?1", [id])
                .map_err(e)?;
            stats.removed += 1;
        }
        tx.commit().map_err(e)?;
        stats.ms = t0.elapsed().as_millis();
        Ok(stats)
    }

    pub fn rows(&self) -> Result<Vec<SessionRow>, String> {
        let mut st = self
            .conn
            .prepare(&format!("SELECT {COLS} FROM sessions"))
            .map_err(e)?;
        let rows = st
            .query_map([], read_row)
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows)
    }

    pub fn prompts_for(&self, id: &str) -> Vec<Prompt> {
        let Ok(mut st) = self
            .conn
            .prepare("SELECT ts, text FROM prompts WHERE session_id = ?1 ORDER BY seq")
        else {
            return vec![];
        };
        st.query_map([id], |r| {
            Ok(Prompt {
                ts: r.get(0)?,
                text: r.get(1)?,
            })
        })
        .map(|it| it.flatten().collect())
        .unwrap_or_default()
    }

    pub fn all_prompts(&self) -> HashMap<String, Vec<String>> {
        let mut out: HashMap<String, Vec<String>> = HashMap::new();
        let Ok(mut st) = self
            .conn
            .prepare("SELECT session_id, text FROM prompts ORDER BY session_id, seq")
        else {
            return out;
        };
        if let Ok(it) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
            for (id, text) in it.flatten() {
                out.entry(id).or_default().push(text);
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "index_tests.rs"]
mod tests;
