use crate::model::Running;
use std::collections::HashMap;
use std::path::Path;

/// True if a process with this pid exists (even one we may not signal).
pub fn alive(pid: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    // SAFETY: signal 0 only checks for existence; nothing is delivered.
    let r = unsafe { libc::kill(pid, 0) };
    r == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

/// Claude Code writes ~/.claude/sessions/<pid>.json for each live session.
/// Files whose process is gone are ignored.
pub fn read_running(dir: &Path) -> HashMap<String, Running> {
    let mut out = HashMap::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for ent in entries.flatten() {
        let p = ent.path();
        if p.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&p) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let pid = v.get("pid").and_then(|x| x.as_i64()).unwrap_or(0);
        let Some(sid) = v.get("sessionId").and_then(|x| x.as_str()) else {
            continue;
        };
        let Ok(pid) = i32::try_from(pid) else {
            continue;
        };
        if !alive(pid) {
            continue;
        }
        let kind = v
            .get("kind")
            .and_then(|x| x.as_str())
            .unwrap_or("interactive")
            .to_string();
        out.insert(sid.to_string(), Running { pid, kind });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_live_processes_count_as_running() {
        let dir = std::env::temp_dir().join(format!("cs-running-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let me = std::process::id();
        std::fs::write(
            dir.join("1.json"),
            format!(r#"{{"pid":{me},"sessionId":"live","kind":"interactive"}}"#),
        )
        .unwrap();
        std::fs::write(
            dir.join("2.json"),
            r#"{"pid":99999999,"sessionId":"dead","kind":"interactive"}"#,
        )
        .unwrap();
        std::fs::write(dir.join("3.json"), r#"{"pid":0,"sessionId":"zero"}"#).unwrap();
        std::fs::write(dir.join("4.json"), "garbage").unwrap();
        std::fs::write(dir.join("5.key"), "x").unwrap();
        let m = read_running(&dir);
        assert_eq!(m.len(), 1);
        assert_eq!(m["live"].pid, me as i32);
        assert_eq!(m["live"].kind, "interactive");
    }

    #[test]
    fn pid_zero_and_negative_are_never_alive() {
        assert!(!alive(0));
        assert!(!alive(-1));
        assert!(alive(std::process::id() as i32));
    }

    #[test]
    fn a_missing_folder_means_nothing_is_running() {
        assert!(read_running(Path::new("/nonexistent/cs")).is_empty());
    }
}
