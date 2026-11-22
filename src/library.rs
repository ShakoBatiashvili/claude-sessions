use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Folder {
    pub name: String,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub order: i64,
    #[serde(default)]
    pub collapsed: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub root: String,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub started: Option<String>,
    #[serde(default)]
    pub last_active: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub folders: Vec<String>,
    #[serde(default)]
    pub snapshot: Option<Snapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Library {
    pub version: u32,
    #[serde(default)]
    pub folders: BTreeMap<String, Folder>,
    #[serde(default)]
    pub sessions: BTreeMap<String, Entry>,
}

impl Default for Library {
    fn default() -> Self {
        Library {
            version: 1,
            folders: BTreeMap::new(),
            sessions: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Dir {
    Up,
    Down,
}

impl Entry {
    /// Pinned or filed sessions survive Claude's cleanup as expired cards.
    pub fn kept(&self) -> bool {
        self.pinned || !self.folders.is_empty()
    }

    fn is_empty(&self) -> bool {
        self.title.is_none() && !self.pinned && !self.archived && self.folders.is_empty()
    }
}

fn new_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    format!("f_{:x}{:x}", nanos, COUNTER.fetch_add(1, Ordering::Relaxed))
}

impl Library {
    pub fn load(path: &Path) -> Result<Library, String> {
        match std::fs::read_to_string(path) {
            Ok(s) => serde_json::from_str(&s).map_err(|e| {
                format!(
                    "{} is not valid ({e}). Fix it or move it away; cs will not overwrite it.",
                    path.display()
                )
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Library::default()),
            Err(e) => Err(format!("can't read {}: {e}", path.display())),
        }
    }

    /// Writes atomically: a temp file next to the target, then rename.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("can't create {}: {e}", dir.display()))?;
        }
        let tmp = path.with_extension("json.tmp");
        let body = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, body + "\n")
            .map_err(|e| format!("can't write {}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("can't replace {}: {e}", path.display()))
    }

    fn entry(&mut self, id: &str) -> &mut Entry {
        self.sessions.entry(id.to_string()).or_default()
    }

    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.sessions.get(id)
    }

    pub fn is_pinned(&self, id: &str) -> bool {
        self.get(id).is_some_and(|e| e.pinned)
    }

    pub fn title(&self, id: &str) -> Option<&str> {
        self.get(id).and_then(|e| e.title.as_deref())
    }

    pub fn toggle_pin(&mut self, id: &str) -> bool {
        let e = self.entry(id);
        e.pinned = !e.pinned;
        e.pinned
    }

    pub fn toggle_archive(&mut self, id: &str) -> bool {
        let e = self.entry(id);
        e.archived = !e.archived;
        e.archived
    }

    pub fn set_title(&mut self, id: &str, title: Option<&str>) {
        let t = title
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(String::from);
        self.entry(id).title = t;
    }

    pub fn create_folder(&mut self, name: &str, parent: Option<&str>) -> String {
        let order = self
            .children(parent)
            .iter()
            .filter_map(|f| self.folders.get(f))
            .map(|f| f.order)
            .max()
            .map_or(0, |o| o + 1);
        let id = new_id();
        self.folders.insert(
            id.clone(),
            Folder {
                name: name.trim().to_string(),
                parent: parent.map(String::from),
                order,
                collapsed: false,
            },
        );
        id
    }

    pub fn rename_folder(&mut self, fid: &str, name: &str) {
        let name = name.trim();
        if let (Some(f), false) = (self.folders.get_mut(fid), name.is_empty()) {
            f.name = name.to_string();
        }
    }

    /// Removes a folder. Its subfolders move up to its parent; sessions are untouched
    /// apart from losing membership in this one folder.
    pub fn delete_folder(&mut self, fid: &str) {
        let Some(folder) = self.folders.remove(fid) else {
            return;
        };
        let mut next = self
            .children(folder.parent.as_deref())
            .iter()
            .filter_map(|f| self.folders.get(f))
            .map(|f| f.order)
            .max()
            .map_or(0, |o| o + 1);
        let kids: Vec<String> = self
            .folders
            .iter()
            .filter(|(_, f)| f.parent.as_deref() == Some(fid))
            .map(|(k, _)| k.clone())
            .collect();
        for k in kids {
            if let Some(f) = self.folders.get_mut(&k) {
                f.parent = folder.parent.clone();
                f.order = next;
                next += 1;
            }
        }
        for e in self.sessions.values_mut() {
            e.folders.retain(|f| f != fid);
        }
    }

    pub fn move_folder(&mut self, fid: &str, dir: Dir) {
        let Some(parent) = self.folders.get(fid).map(|f| f.parent.clone()) else {
            return;
        };
        let sibs = self.children(parent.as_deref());
        let Some(i) = sibs.iter().position(|s| s == fid) else {
            return;
        };
        let j = match dir {
            Dir::Up if i > 0 => i - 1,
            Dir::Down if i + 1 < sibs.len() => i + 1,
            _ => return,
        };
        let mut order: Vec<String> = sibs;
        order.swap(i, j);
        for (n, id) in order.iter().enumerate() {
            if let Some(f) = self.folders.get_mut(id) {
                f.order = n as i64;
            }
        }
    }

    pub fn children(&self, parent: Option<&str>) -> Vec<String> {
        let mut v: Vec<(&String, &Folder)> = self
            .folders
            .iter()
            .filter(|(_, f)| f.parent.as_deref() == parent)
            .collect();
        v.sort_by(|a, b| {
            a.1.order
                .cmp(&b.1.order)
                .then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()))
        });
        v.into_iter().map(|(k, _)| k.clone()).collect()
    }

    pub fn descendants(&self, fid: &str) -> HashSet<String> {
        let mut out = HashSet::new();
        let mut stack = vec![fid.to_string()];
        while let Some(f) = stack.pop() {
            for c in self.children(Some(&f)) {
                if out.insert(c.clone()) {
                    stack.push(c);
                }
            }
        }
        out
    }

    pub fn path(&self, fid: &str) -> String {
        let mut names = Vec::new();
        let mut cur = Some(fid.to_string());
        let mut guard = 0;
        while let Some(id) = cur {
            let Some(f) = self.folders.get(&id) else {
                break;
            };
            names.push(f.name.clone());
            cur = f.parent.clone();
            guard += 1;
            if guard > 64 {
                break;
            }
        }
        names.reverse();
        names.join(" › ")
    }

    pub fn add_to_folder(&mut self, id: &str, fid: &str) {
        let e = self.entry(id);
        if !e.folders.iter().any(|f| f == fid) {
            e.folders.push(fid.to_string());
        }
    }

    pub fn remove_from_folder(&mut self, id: &str, fid: &str) {
        if let Some(e) = self.sessions.get_mut(id) {
            e.folders.retain(|f| f != fid);
        }
    }

    pub fn toggle_folder(&mut self, id: &str, fid: &str) -> bool {
        if self
            .get(id)
            .is_some_and(|e| e.folders.iter().any(|f| f == fid))
        {
            self.remove_from_folder(id, fid);
            false
        } else {
            self.add_to_folder(id, fid);
            true
        }
    }

    pub fn toggle_collapsed(&mut self, fid: &str) {
        if let Some(f) = self.folders.get_mut(fid) {
            f.collapsed = !f.collapsed;
        }
    }

    /// Stores what an expired card needs. Only for pinned or filed sessions.
    pub fn refresh_snapshot(&mut self, id: &str, snap: Snapshot) -> bool {
        match self.sessions.get_mut(id) {
            Some(e) if e.kept() && e.snapshot.as_ref() != Some(&snap) => {
                e.snapshot = Some(snap);
                true
            }
            _ => false,
        }
    }

    pub fn remove_session(&mut self, id: &str) {
        self.sessions.remove(id);
    }

    pub fn prune(&mut self) {
        self.sessions.retain(|_, e| !e.is_empty());
    }
}

#[cfg(test)]
#[path = "library_tests.rs"]
mod tests;
