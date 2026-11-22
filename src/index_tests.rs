use super::*;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

struct Fx {
    root: PathBuf,
}

impl Fx {
    fn new(name: &str) -> Fx {
        let root = std::env::temp_dir().join(format!("cs-index-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("projects/-Users-me-proj")).unwrap();
        Fx { root }
    }
    fn projects(&self) -> PathBuf {
        self.root.join("projects")
    }
    fn file(&self, id: &str) -> PathBuf {
        self.projects()
            .join("-Users-me-proj")
            .join(format!("{id}.jsonl"))
    }
    fn append(&self, id: &str, s: &str) {
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.file(id))
            .unwrap();
        f.write_all(s.as_bytes()).unwrap();
    }
    fn index(&self) -> Index {
        Index::open(&self.root.join("cache/index.db")).unwrap()
    }
}

fn prompt(text: &str, ts: &str) -> String {
    format!(
        "{{\"type\":\"user\",\"uuid\":\"u-{text}\",\"timestamp\":\"{ts}\",\"cwd\":\"/Users/me/proj\",\"gitBranch\":\"main\",\"entrypoint\":\"cli\",\"message\":{{\"content\":\"{text}\"}}}}\n"
    )
}

#[test]
fn indexes_new_session_files() {
    let fx = Fx::new("new");
    fx.append("a", &prompt("one", "2026-11-20T10:00:00Z"));
    fx.append("a", &prompt("two", "2026-11-20T11:00:00Z"));
    fx.append("a", "{\"type\":\"ai-title\",\"aiTitle\":\"Grid work\"}\n");
    let mut ix = fx.index();
    let st = ix.update(&fx.projects()).unwrap();
    assert_eq!((st.files, st.parsed), (1, 1));
    let rows = ix.rows().unwrap();
    assert_eq!(rows.len(), 1);
    let r = &rows[0];
    assert_eq!(r.id, "a");
    assert_eq!(r.project_dir, "-Users-me-proj");
    assert_eq!(r.ai_title.as_deref(), Some("Grid work"));
    assert_eq!(r.prompt_count, 2);
    assert_eq!(r.first_prompt.as_deref(), Some("one"));
    assert_eq!(r.cwd.as_deref(), Some("/Users/me/proj"));
    assert_eq!(r.started.as_deref(), Some("2026-11-20T10:00:00Z"));
    assert_eq!(r.last_active.as_deref(), Some("2026-11-20T11:00:00Z"));
    assert_eq!(r.first_uuid.as_deref(), Some("u-one"));
    let texts: Vec<String> = ix.prompts_for("a").into_iter().map(|p| p.text).collect();
    assert_eq!(texts, vec!["one", "two"]);
}

#[test]
fn reads_only_the_bytes_appended_since_the_last_pass() {
    let fx = Fx::new("append");
    fx.append("a", &prompt("one", "2026-11-20T10:00:00Z"));
    let mut ix = fx.index();
    ix.update(&fx.projects()).unwrap();
    let more = prompt("two", "2026-11-21T09:00:00Z");
    fx.append("a", &more);
    let st = ix.update(&fx.projects()).unwrap();
    assert_eq!(st.parsed, 1);
    assert_eq!(st.bytes, more.len() as u64);
    let r = &ix.rows().unwrap()[0];
    assert_eq!(r.prompt_count, 2);
    assert_eq!(r.first_prompt.as_deref(), Some("one"));
    assert_eq!(r.started.as_deref(), Some("2026-11-20T10:00:00Z"));
    assert_eq!(r.last_active.as_deref(), Some("2026-11-21T09:00:00Z"));
    let texts: Vec<String> = ix.prompts_for("a").into_iter().map(|p| p.text).collect();
    assert_eq!(texts, vec!["one", "two"]);
}

#[test]
fn unchanged_files_are_not_read_again() {
    let fx = Fx::new("unchanged");
    fx.append("a", &prompt("one", "2026-11-20T10:00:00Z"));
    let mut ix = fx.index();
    ix.update(&fx.projects()).unwrap();
    let st = ix.update(&fx.projects()).unwrap();
    assert_eq!((st.files, st.parsed, st.bytes), (1, 0, 0));
}

#[test]
fn a_half_written_line_is_picked_up_once_it_is_complete() {
    let fx = Fx::new("partial");
    let line = prompt("one", "2026-11-20T10:00:00Z");
    fx.append("a", line.trim_end());
    let mut ix = fx.index();
    ix.update(&fx.projects()).unwrap();
    assert_eq!(ix.rows().unwrap()[0].prompt_count, 0);
    fx.append("a", "\n");
    ix.update(&fx.projects()).unwrap();
    assert_eq!(ix.rows().unwrap()[0].prompt_count, 1);
}

#[test]
fn a_rewritten_smaller_file_is_parsed_from_scratch() {
    let fx = Fx::new("rewrite");
    fx.append("a", &prompt("one", "2026-11-20T10:00:00Z"));
    fx.append("a", &prompt("two", "2026-11-20T11:00:00Z"));
    let mut ix = fx.index();
    ix.update(&fx.projects()).unwrap();
    fs::write(fx.file("a"), prompt("x", "2026-11-22T10:00:00Z")).unwrap();
    ix.update(&fx.projects()).unwrap();
    let r = &ix.rows().unwrap()[0];
    assert_eq!(r.prompt_count, 1);
    assert_eq!(r.first_prompt.as_deref(), Some("x"));
    assert_eq!(ix.prompts_for("a").len(), 1);
}

#[test]
fn deleted_files_leave_the_index() {
    let fx = Fx::new("deleted");
    fx.append("a", &prompt("one", "2026-11-20T10:00:00Z"));
    fx.append("b", &prompt("two", "2026-11-20T10:00:00Z"));
    let mut ix = fx.index();
    ix.update(&fx.projects()).unwrap();
    fs::remove_file(fx.file("a")).unwrap();
    let st = ix.update(&fx.projects()).unwrap();
    assert_eq!(st.removed, 1);
    let ids: Vec<String> = ix.rows().unwrap().into_iter().map(|r| r.id).collect();
    assert_eq!(ids, vec!["b"]);
    assert!(ix.prompts_for("a").is_empty());
    assert_eq!(ix.all_prompts().len(), 1);
}

#[test]
fn subagent_folders_are_not_sessions() {
    let fx = Fx::new("nested");
    fx.append("a", &prompt("one", "2026-11-20T10:00:00Z"));
    let sub = fx.projects().join("-Users-me-proj/a/subagents");
    fs::create_dir_all(&sub).unwrap();
    fs::write(
        sub.join("agent-1.jsonl"),
        prompt("sub", "2026-11-20T10:00:00Z"),
    )
    .unwrap();
    let mut ix = fx.index();
    ix.update(&fx.projects()).unwrap();
    assert_eq!(ix.rows().unwrap().len(), 1);
}

#[test]
fn an_unreadable_file_is_flagged_not_fatal() {
    use std::os::unix::fs::PermissionsExt;
    let fx = Fx::new("unreadable");
    fx.append("a", &prompt("one", "2026-11-20T10:00:00Z"));
    fx.append("b", &prompt("two", "2026-11-20T10:00:00Z"));
    fs::set_permissions(fx.file("a"), fs::Permissions::from_mode(0o000)).unwrap();
    let mut ix = fx.index();
    ix.update(&fx.projects()).unwrap();
    let rows = ix.rows().unwrap();
    fs::set_permissions(fx.file("a"), fs::Permissions::from_mode(0o644)).unwrap();
    assert!(rows.iter().find(|r| r.id == "a").unwrap().unreadable);
    assert_eq!(rows.iter().find(|r| r.id == "b").unwrap().prompt_count, 1);
    ix.update(&fx.projects()).unwrap();
    let a = ix
        .rows()
        .unwrap()
        .into_iter()
        .find(|r| r.id == "a")
        .unwrap();
    assert!(!a.unreadable);
    assert_eq!(a.prompt_count, 1);
}

#[test]
fn reopening_keeps_the_index() {
    let fx = Fx::new("reopen");
    fx.append("a", &prompt("one", "2026-11-20T10:00:00Z"));
    fx.index().update(&fx.projects()).unwrap();
    let mut ix = fx.index();
    assert_eq!(ix.rows().unwrap().len(), 1);
    assert_eq!(ix.update(&fx.projects()).unwrap().parsed, 0);
}
