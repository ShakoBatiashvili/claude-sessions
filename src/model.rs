use crate::fmt;
use crate::library::{Library, Snapshot};
use chrono::{DateTime, Utc};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionRow {
    pub id: String,
    pub project_dir: String,
    pub custom_title: Option<String>,
    pub ai_title: Option<String>,
    pub last_prompt: Option<String>,
    pub first_prompt: Option<String>,
    pub cwd: Option<String>,
    pub branch: Option<String>,
    pub entrypoint: Option<String>,
    pub started: Option<String>,
    pub last_active: Option<String>,
    pub prompt_count: i64,
    pub first_uuid: Option<String>,
    pub created: i64,
    pub unreadable: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Running {
    pub pid: i32,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub id: String,
    pub title: String,
    pub description: String,
    pub root: String,
    pub project_root: String,
    pub branch: Option<String>,
    pub worktree: Option<String>,
    pub started: Option<DateTime<Utc>>,
    pub last_active: Option<DateTime<Utc>>,
    pub prompt_count: i64,
    pub last_prompt: Option<String>,
    pub pinned: bool,
    pub archived: bool,
    pub folders: Vec<String>,
    pub running: Option<Running>,
    pub fork_of: Option<String>,
    pub expired: bool,
    pub noise: bool,
    pub unreadable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum View {
    All,
    Pinned,
    Folder(String),
    Project(String),
    Archived,
}

pub struct Filter<'a> {
    pub view: &'a View,
    pub show_noise: bool,
    pub cwd_only: Option<&'a str>,
    folder_set: HashSet<String>,
}

impl<'a> Filter<'a> {
    pub fn new(
        view: &'a View,
        show_noise: bool,
        cwd_only: Option<&'a str>,
        include_sub: bool,
        lib: &Library,
    ) -> Self {
        let mut folder_set = HashSet::new();
        if let View::Folder(fid) = view {
            folder_set.insert(fid.clone());
            if include_sub {
                folder_set.extend(lib.descendants(fid));
            }
        }
        Filter {
            view,
            show_noise,
            cwd_only,
            folder_set,
        }
    }
}

pub struct PromptText {
    pub orig: String,
    pub lower: String,
}

impl PromptText {
    pub fn new(s: &str) -> Self {
        PromptText {
            orig: s.to_string(),
            lower: s.to_lowercase(),
        }
    }
}

/// How well a card's own fields match: title hits count most, then description.
pub fn relevance(c: &Card, query: &str) -> usize {
    let title = c.title.to_lowercase();
    let desc = c.description.to_lowercase();
    query
        .split_whitespace()
        .map(|t| t.to_lowercase())
        .map(|t| {
            if title.contains(&t) {
                3
            } else if desc.contains(&t) {
                1
            } else {
                0
            }
        })
        .sum()
}

pub fn worktree_of(root: &str) -> Option<(String, String)> {
    for marker in ["/.claude-worktrees/", "/.claude/worktrees/"] {
        if let Some(i) = root.find(marker) {
            let name = root[i + marker.len()..].split('/').next().unwrap_or("");
            if !name.is_empty() {
                return Some((root[..i].to_string(), name.to_string()));
            }
        }
    }
    None
}

/// Sessions hidden by default: non-interactive runs, temp/scratch folders, and
/// sessions where you never typed anything.
pub fn is_noise(entrypoint: Option<&str>, root: &str, prompts: i64, home: &str) -> bool {
    if entrypoint.is_some_and(|e| e != "cli") {
        return true;
    }
    let under = |p: &str| root == p || root.starts_with(&format!("{p}/"));
    let claude_app = format!("{home}/Library/Application Support/Claude");
    if under("/private/tmp") || under("/tmp") || under("/private/var/folders") || under(&claude_app)
    {
        return true;
    }
    prompts == 0
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn base_title(r: &SessionRow) -> String {
    r.custom_title
        .clone()
        .or_else(|| r.ai_title.clone())
        .or_else(|| {
            r.first_prompt
                .as_deref()
                .map(|p| fmt::truncate(&one_line(p), 60))
        })
        .unwrap_or_else(|| "Untitled".into())
}

pub fn build_cards(
    rows: &[SessionRow],
    lib: &Library,
    running: &HashMap<String, Running>,
    home: &str,
) -> Vec<Card> {
    let mut earliest: HashMap<&str, &SessionRow> = HashMap::new();
    for r in rows {
        if let Some(u) = r.first_uuid.as_deref() {
            let e = earliest.entry(u).or_insert(r);
            if (r.created, &r.id) < (e.created, &e.id) {
                *e = r;
            }
        }
    }
    let title_of = |r: &SessionRow| {
        lib.title(&r.id)
            .map(String::from)
            .unwrap_or_else(|| base_title(r))
    };
    let mut cards = Vec::with_capacity(rows.len());
    let mut seen = HashSet::new();
    for r in rows {
        seen.insert(r.id.as_str());
        let e = lib.get(&r.id);
        let root = r.cwd.clone().unwrap_or_default();
        let (project_root, worktree) = match worktree_of(&root) {
            Some((p, n)) => (p, Some(n)),
            None => (root.clone(), None),
        };
        let fork_of = r
            .first_uuid
            .as_deref()
            .and_then(|u| earliest.get(u))
            .filter(|o| o.id != r.id)
            .map(|o| title_of(o));
        cards.push(Card {
            id: r.id.clone(),
            title: title_of(r),
            description: r.first_prompt.as_deref().map(one_line).unwrap_or_default(),
            noise: is_noise(r.entrypoint.as_deref(), &root, r.prompt_count, home),
            root,
            project_root,
            branch: r.branch.clone().filter(|b| !b.is_empty() && b != "HEAD"),
            worktree,
            started: r.started.as_deref().and_then(fmt::parse_ts),
            last_active: r.last_active.as_deref().and_then(fmt::parse_ts),
            prompt_count: r.prompt_count,
            last_prompt: r.last_prompt.clone(),
            pinned: e.is_some_and(|e| e.pinned),
            archived: e.is_some_and(|e| e.archived),
            folders: e.map(|e| e.folders.clone()).unwrap_or_default(),
            running: running.get(&r.id).cloned(),
            fork_of,
            expired: false,
            unreadable: r.unreadable,
        });
    }
    for (id, e) in &lib.sessions {
        if seen.contains(id.as_str()) || !e.kept() {
            continue;
        }
        let Some(s) = &e.snapshot else { continue };
        let (project_root, worktree) = match worktree_of(&s.root) {
            Some((p, n)) => (p, Some(n)),
            None => (s.root.clone(), None),
        };
        cards.push(Card {
            id: id.clone(),
            title: e.title.clone().unwrap_or_else(|| s.title.clone()),
            description: s.description.clone(),
            root: s.root.clone(),
            project_root,
            branch: s.branch.clone(),
            worktree,
            started: s.started.as_deref().and_then(fmt::parse_ts),
            last_active: s.last_active.as_deref().and_then(fmt::parse_ts),
            prompt_count: 0,
            last_prompt: None,
            pinned: e.pinned,
            archived: e.archived,
            folders: e.folders.clone(),
            running: None,
            fork_of: None,
            expired: true,
            noise: false,
            unreadable: false,
        });
    }
    cards
}

pub fn snapshot_of(c: &Card) -> Snapshot {
    Snapshot {
        title: c.title.clone(),
        description: fmt::truncate(&c.description, 300),
        root: c.root.clone(),
        branch: c.branch.clone(),
        started: c.started.map(|t| t.to_rfc3339()),
        last_active: c.last_active.map(|t| t.to_rfc3339()),
    }
}

pub fn is_visible(c: &Card, f: &Filter) -> bool {
    if (*f.view == View::Archived) != c.archived {
        return false;
    }
    if c.noise && !f.show_noise && !c.pinned && c.folders.is_empty() {
        return false;
    }
    if let Some(cwd) = f.cwd_only
        && c.root != cwd
        && c.project_root != cwd
    {
        return false;
    }
    match f.view {
        View::All | View::Archived => true,
        View::Pinned => c.pinned,
        View::Folder(_) => c.folders.iter().any(|x| f.folder_set.contains(x)),
        View::Project(p) => &c.project_root == p || &c.root == p,
    }
}

/// Pinned first, then most recently active.
pub fn sort_cards(cards: &[Card], idx: &mut [usize]) {
    idx.sort_by(|&a, &b| {
        let (a, b) = (&cards[a], &cards[b]);
        b.pinned
            .cmp(&a.pinned)
            .then(b.last_active.cmp(&a.last_active))
            .then_with(|| a.id.cmp(&b.id))
    });
}

fn excerpt(p: &PromptText, term: &str) -> String {
    let (text, at) = match p.lower.find(term) {
        Some(i) if p.orig.len() == p.lower.len() && p.orig.is_char_boundary(i) => {
            (p.orig.as_str(), i)
        }
        Some(i) => (p.lower.as_str(), i),
        None => (p.orig.as_str(), 0),
    };
    let mut start = at;
    let mut back = 0;
    while start > 0 && back < 24 {
        start -= 1;
        while !text.is_char_boundary(start) {
            start -= 1;
        }
        back += 1;
    }
    if start > 0 {
        // start on a word: skip the partial word we landed in
        if let Some(sp) = text[start..at].find(char::is_whitespace) {
            start += sp + 1;
        }
    }
    let body = one_line(&text[start..]);
    if start > 0 {
        format!("…{body}")
    } else {
        body
    }
}

/// None: no match. Some(None): matched on the card itself. Some(Some(s)): a
/// term was only found in one of your prompts; s is an excerpt around it.
pub fn search(
    c: &Card,
    prompts: &[PromptText],
    folder_names: &str,
    query: &str,
) -> Option<Option<String>> {
    let terms: Vec<String> = query.split_whitespace().map(|t| t.to_lowercase()).collect();
    if terms.is_empty() {
        return Some(None);
    }
    let fields = format!(
        "{} {} {} {} {} {}",
        c.title,
        c.description,
        c.root,
        c.branch.as_deref().unwrap_or(""),
        c.worktree.as_deref().unwrap_or(""),
        folder_names
    )
    .to_lowercase();
    let mut snippet = None;
    for t in &terms {
        if fields.contains(t.as_str()) {
            continue;
        }
        let hit = prompts.iter().find(|p| p.lower.contains(t.as_str()))?;
        if snippet.is_none() {
            snippet = Some(excerpt(hit, t));
        }
    }
    Some(snippet)
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
