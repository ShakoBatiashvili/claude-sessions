//! UI state and input handling. Drawing lives in ui.rs.

use crate::actions;
use crate::fmt;
use crate::index::Index;
use crate::library::{Dir, Library};
use crate::model::{self, Card, Filter, PromptText, Running, SessionRow, View};
use crate::parse::Prompt;
use chrono::{DateTime, Utc};
use ratatui::crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::{Position, Rect};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const CARD_W: u16 = 34;

/// Latest activity in a project, and its worktrees (root -> name).
type ProjectGroup = (Option<DateTime<Utc>>, BTreeMap<String, String>);
pub const CARD_H: u16 = 7;

#[derive(Debug, Clone, PartialEq)]
pub enum Launch {
    Resume {
        dir: String,
        id: String,
        title: String,
    },
    Attach {
        id: String,
        title: String,
    },
    New {
        dir: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Quit,
    Launch(Launch),
    Switched(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Sidebar,
    Grid,
    Search,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SideKind {
    View(View),
    Header,
    Hint,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SideItem {
    pub kind: SideKind,
    pub label: String,
    pub depth: usize,
    pub count: usize,
    /// Some(collapsed) for folders that have subfolders.
    pub fold: Option<bool>,
}

impl SideItem {
    fn view(v: View, label: &str, depth: usize, fold: Option<bool>) -> SideItem {
        SideItem {
            kind: SideKind::View(v),
            label: label.to_string(),
            depth,
            count: 0,
            fold,
        }
    }
    fn other(kind: SideKind, label: &str) -> SideItem {
        SideItem {
            kind,
            label: label.to_string(),
            depth: 0,
            count: 0,
            fold: None,
        }
    }
    fn selectable(&self) -> bool {
        matches!(self.kind, SideKind::View(_))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Modal {
    Help,
    Rename {
        id: String,
        input: String,
    },
    FolderPicker {
        id: String,
        cursor: usize,
    },
    NewFolder {
        parent: Option<String>,
        add: Option<String>,
        input: String,
    },
    RenameFolder {
        fid: String,
        input: String,
    },
    DeleteFolder {
        fid: String,
    },
    RemoveExpired {
        id: String,
    },
    RootMissing {
        id: String,
        title: String,
        root: String,
        fallback: String,
    },
    RecentRoots {
        roots: Vec<String>,
        cursor: usize,
    },
}

/// Screen regions from the last draw, for mouse hit-testing.
#[derive(Debug, Default, Clone)]
pub struct Hits {
    pub cards: Vec<(Rect, usize)>,
    pub side: Vec<(Rect, usize)>,
    pub modal: Vec<(Rect, usize)>,
    pub grid: Rect,
    pub sidebar: Rect,
    pub preview: Rect,
    pub search: Rect,
}

pub struct App {
    pub home: String,
    pub cwd: String,
    /// None = read-only (tests and --snapshot): nothing is written.
    pub library_path: Option<PathBuf>,
    pub lib: Library,
    pub rows: Vec<SessionRow>,
    pub running: HashMap<String, Running>,
    pub cards: Vec<Card>,
    pub visible: Vec<usize>,
    pub snippets: HashMap<String, String>,
    pub index: Option<Index>,
    /// Prompt source when there is no index (tests).
    pub prompt_store: HashMap<String, Vec<Prompt>>,
    prompts: Option<HashMap<String, Vec<PromptText>>>,
    preview_cache: Option<(String, Vec<Prompt>)>,
    pub view: View,
    pub show_noise: bool,
    pub cwd_only: bool,
    pub include_sub: bool,
    pub query: String,
    pub focus: Focus,
    pub sel: usize,
    pub scroll: usize,
    pub cols: usize,
    pub rows_visible: usize,
    pub side: Vec<SideItem>,
    pub side_sel: usize,
    pub side_scroll: usize,
    pub preview: bool,
    pub preview_scroll: u16,
    pub modal: Option<Modal>,
    pub status: Option<(String, Instant)>,
    pub indexing: bool,
    pub hits: Hits,
    last_click: Option<(Instant, usize)>,
    pub outcome: Option<Outcome>,
}

enum Edit {
    Submit,
    Cancel,
    Other,
}

fn edit_text(s: &mut String, k: &KeyEvent) -> Edit {
    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
    let alt = k.modifiers.contains(KeyModifiers::ALT);
    match k.code {
        KeyCode::Enter => return Edit::Submit,
        KeyCode::Esc => return Edit::Cancel,
        KeyCode::Backspace if alt => delete_word(s),
        KeyCode::Backspace => {
            s.pop();
        }
        KeyCode::Char('u') if ctrl => s.clear(),
        KeyCode::Char('w') if ctrl => delete_word(s),
        KeyCode::Char(c) if !ctrl && !alt => s.push(c),
        _ => {}
    }
    Edit::Other
}

fn delete_word(s: &mut String) {
    let t = s.trim_end().len();
    s.truncate(t);
    match s.rfind(' ') {
        Some(i) => s.truncate(i + 1),
        None => s.clear(),
    }
}

impl App {
    pub fn new(
        home: String,
        cwd: String,
        lib: Library,
        library_path: Option<PathBuf>,
        index: Option<Index>,
    ) -> App {
        App {
            home,
            cwd,
            library_path,
            lib,
            rows: vec![],
            running: HashMap::new(),
            cards: vec![],
            visible: vec![],
            snippets: HashMap::new(),
            index,
            prompt_store: HashMap::new(),
            prompts: None,
            preview_cache: None,
            view: View::All,
            show_noise: false,
            cwd_only: false,
            include_sub: false,
            query: String::new(),
            focus: Focus::Grid,
            sel: 0,
            scroll: 0,
            cols: 1,
            rows_visible: 1,
            side: vec![],
            side_sel: 0,
            side_scroll: 0,
            preview: false,
            preview_scroll: 0,
            modal: None,
            status: None,
            indexing: false,
            hits: Hits::default(),
            last_click: None,
            outcome: None,
        }
    }

    pub fn set_rows(&mut self, rows: Vec<SessionRow>) {
        self.rows = rows;
        self.prompts = None;
        self.preview_cache = None;
        self.rebuild();
    }

    pub fn set_running(&mut self, r: HashMap<String, Running>) {
        self.running = r;
        self.rebuild();
    }

    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.status = Some((msg.into(), Instant::now()));
    }

    pub fn selected(&self) -> Option<&Card> {
        self.visible.get(self.sel).map(|&i| &self.cards[i])
    }

    pub fn rebuild(&mut self) {
        // Remember the selection by id: `visible` indexes the old card list.
        let keep = self.selected().map(|c| c.id.clone());
        self.visible.clear();
        self.cards = model::build_cards(&self.rows, &self.lib, &self.running, &self.home);
        let mut changed = false;
        for c in self.cards.iter().filter(|c| !c.expired) {
            changed |= self.lib.refresh_snapshot(&c.id, model::snapshot_of(c));
        }
        if changed {
            self.persist();
        }
        if let View::Folder(f) = &self.view
            && !self.lib.folders.contains_key(f)
        {
            self.view = View::All;
        }
        self.build_side();
        self.refilter_keeping(keep);
    }

    fn persist(&mut self) {
        self.lib.prune();
        if let Some(p) = &self.library_path
            && let Err(e) = self.lib.save(p)
        {
            self.set_status(format!("couldn't save: {e}"));
        }
    }

    fn commit(&mut self) {
        self.persist();
        self.rebuild();
    }

    // ---------- sidebar ----------

    fn build_side(&mut self) {
        let mut items = vec![
            SideItem::view(View::All, "All", 0, None),
            SideItem::view(View::Pinned, "★ Pinned", 0, None),
            SideItem::other(SideKind::Header, "FOLDERS"),
        ];
        let before = items.len();
        self.push_folders(&mut items, None, 0);
        if items.len() == before {
            items.push(SideItem::other(SideKind::Hint, "g on a card files it"));
        }
        items.push(SideItem::other(SideKind::Header, "PROJECTS"));
        for (root, label, depth) in self.projects() {
            items.push(SideItem::view(View::Project(root), &label, depth, None));
        }
        items.push(SideItem::other(SideKind::Header, ""));
        items.push(SideItem::view(View::Archived, "Archived", 0, None));
        let counts: Vec<usize> = items
            .iter()
            .map(|it| match &it.kind {
                SideKind::View(v) => {
                    let f = Filter::new(v, self.show_noise, None, self.include_sub, &self.lib);
                    self.cards
                        .iter()
                        .filter(|c| model::is_visible(c, &f))
                        .count()
                }
                _ => 0,
            })
            .collect();
        for (it, n) in items.iter_mut().zip(counts) {
            it.count = n;
        }
        self.side = items;
        let cur = SideKind::View(self.view.clone());
        self.side_sel = self.side.iter().position(|i| i.kind == cur).unwrap_or(0);
    }

    fn push_folders(&self, items: &mut Vec<SideItem>, parent: Option<&str>, depth: usize) {
        for fid in self.lib.children(parent) {
            let f = &self.lib.folders[&fid];
            let kids = !self.lib.children(Some(&fid)).is_empty();
            items.push(SideItem::view(
                View::Folder(fid.clone()),
                &f.name,
                depth,
                kids.then_some(f.collapsed),
            ));
            if kids && !f.collapsed {
                self.push_folders(items, Some(&fid), depth + 1);
            }
        }
    }

    /// (root, label, depth): one entry per project root, worktrees nested under their repo.
    fn projects(&self) -> Vec<(String, String, usize)> {
        let mut groups: HashMap<String, ProjectGroup> = HashMap::new();
        for c in &self.cards {
            if c.archived || c.expired || c.root.is_empty() {
                continue;
            }
            if c.noise && !self.show_noise && !c.pinned && c.folders.is_empty() {
                continue;
            }
            let g = groups.entry(c.project_root.clone()).or_default();
            if c.last_active > g.0 {
                g.0 = c.last_active;
            }
            if let Some(w) = &c.worktree {
                g.1.insert(c.root.clone(), w.clone());
            }
        }
        let mut v: Vec<_> = groups.into_iter().collect();
        v.sort_by(|a, b| b.1.0.cmp(&a.1.0).then_with(|| a.0.cmp(&b.0)));
        let base = |root: &str| -> String {
            if root == self.home {
                "~ (home)".into()
            } else {
                Path::new(root)
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| root.to_string())
            }
        };
        let mut seen: HashMap<String, usize> = HashMap::new();
        for (root, _) in &v {
            *seen.entry(base(root)).or_default() += 1;
        }
        let parent = |root: &str| -> String {
            match Path::new(root).parent() {
                Some(p) if p.to_string_lossy() == self.home => "~".into(),
                Some(p) => p
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "/".into()),
                None => "/".into(),
            }
        };
        let mut out = vec![];
        for (root, (_, wts)) in v {
            let b = base(&root);
            let label = if seen[&b] > 1 {
                format!("{b} ({})", parent(&root))
            } else {
                b
            };
            out.push((root, label, 0));
            for (wroot, name) in wts {
                out.push((wroot, format!("⎇ {name}"), 1));
            }
        }
        out
    }

    pub fn flat_folders(&self) -> Vec<(String, usize)> {
        fn walk(lib: &Library, parent: Option<&str>, depth: usize, out: &mut Vec<(String, usize)>) {
            for fid in lib.children(parent) {
                out.push((fid.clone(), depth));
                walk(lib, Some(&fid), depth + 1, out);
            }
        }
        let mut out = vec![];
        walk(&self.lib, None, 0, &mut out);
        out
    }

    fn side_folder(&self) -> Option<String> {
        match &self.side.get(self.side_sel)?.kind {
            SideKind::View(View::Folder(f)) => Some(f.clone()),
            _ => None,
        }
    }

    fn side_move(&mut self, d: i64) {
        let mut i = self.side_sel as i64;
        loop {
            i += d;
            if i < 0 || i >= self.side.len() as i64 {
                return;
            }
            if self.side[i as usize].selectable() {
                break;
            }
        }
        self.side_sel = i as usize;
        self.apply_side();
    }

    fn apply_side(&mut self) {
        if let Some(SideKind::View(v)) = self.side.get(self.side_sel).map(|s| s.kind.clone()) {
            self.set_view(v);
        }
    }

    pub fn set_view(&mut self, v: View) {
        if self.view != v {
            self.view = v;
            self.visible.clear();
            self.sel = 0;
            self.scroll = 0;
            self.refilter();
        }
    }

    // ---------- filtering ----------

    fn ensure_prompts(&mut self) {
        if self.prompts.is_some() {
            return;
        }
        let raw: HashMap<String, Vec<String>> = match &self.index {
            Some(ix) => ix.all_prompts(),
            None => self
                .prompt_store
                .iter()
                .map(|(k, v)| (k.clone(), v.iter().map(|p| p.text.clone()).collect()))
                .collect(),
        };
        self.prompts = Some(
            raw.into_iter()
                .map(|(k, v)| (k, v.iter().map(|t| PromptText::new(t)).collect()))
                .collect(),
        );
    }

    pub fn refilter(&mut self) {
        let keep = self.selected().map(|c| c.id.clone());
        self.refilter_keeping(keep);
    }

    fn refilter_keeping(&mut self, keep: Option<String>) {
        let mut idx: Vec<usize> = {
            let cwd = self.cwd.clone();
            let f = Filter::new(
                &self.view,
                self.show_noise,
                self.cwd_only.then_some(cwd.as_str()),
                self.include_sub,
                &self.lib,
            );
            (0..self.cards.len())
                .filter(|&i| model::is_visible(&self.cards[i], &f))
                .collect()
        };
        self.snippets.clear();
        let q = self.query.trim().to_string();
        if !q.is_empty() {
            self.ensure_prompts();
            let empty = Vec::new();
            let prompts = self.prompts.as_ref().expect("loaded");
            let mut snippets = HashMap::new();
            idx.retain(|&i| {
                let c = &self.cards[i];
                let names = c
                    .folders
                    .iter()
                    .map(|f| self.lib.path(f))
                    .collect::<Vec<_>>()
                    .join(" ");
                match model::search(c, prompts.get(&c.id).unwrap_or(&empty), &names, &q) {
                    None => false,
                    Some(s) => {
                        if let Some(s) = s {
                            snippets.insert(c.id.clone(), s);
                        }
                        true
                    }
                }
            });
            self.snippets = snippets;
        }
        model::sort_cards(&self.cards, &mut idx);
        if !q.is_empty() {
            // stable: equal relevance keeps pinned-then-recent order
            idx.sort_by_cached_key(|&i| std::cmp::Reverse(model::relevance(&self.cards[i], &q)));
        }
        self.visible = idx;
        self.sel = keep
            .and_then(|id| self.visible.iter().position(|&i| self.cards[i].id == id))
            .unwrap_or(0);
        if self.sel >= self.visible.len() {
            self.sel = self.visible.len().saturating_sub(1);
        }
    }

    // ---------- preview ----------

    pub fn load_preview(&mut self) {
        let Some(id) = self.selected().map(|c| c.id.clone()) else {
            return;
        };
        if self.preview_cache.as_ref().is_some_and(|(c, _)| *c == id) {
            return;
        }
        let p = match &self.index {
            Some(ix) => ix.prompts_for(&id),
            None => self.prompt_store.get(&id).cloned().unwrap_or_default(),
        };
        self.preview_cache = Some((id, p));
        self.preview_scroll = 0;
    }

    pub fn preview_prompts(&self) -> &[Prompt] {
        match (&self.preview_cache, self.selected()) {
            (Some((id, p)), Some(c)) if *id == c.id => p,
            _ => &[],
        }
    }

    // ---------- input ----------

    pub fn handle(&mut self, ev: Event) {
        match ev {
            Event::Key(k) if k.kind != KeyEventKind::Release => self.key(k),
            Event::Mouse(m) => self.mouse(m),
            _ => {}
        }
    }

    fn key(&mut self, k: KeyEvent) {
        if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
            self.outcome = Some(Outcome::Quit);
            return;
        }
        if self.modal.is_some() {
            self.modal_key(k);
            return;
        }
        match self.focus {
            Focus::Search => self.search_key(k),
            Focus::Sidebar => {
                if !self.side_key(k) {
                    self.common_key(k);
                }
            }
            Focus::Grid => {
                if !self.grid_key(k) {
                    self.common_key(k);
                }
            }
        }
    }

    fn common_key(&mut self, k: KeyEvent) -> bool {
        match k.code {
            KeyCode::Char('/') => self.focus = Focus::Search,
            KeyCode::Char('?') => self.modal = Some(Modal::Help),
            KeyCode::Char('q') => self.outcome = Some(Outcome::Quit),
            KeyCode::Char('H') => {
                self.show_noise = !self.show_noise;
                self.build_side();
                self.refilter();
                self.set_status(if self.show_noise {
                    "Showing hidden sessions (H hides them)"
                } else {
                    "Hiding automated and temp sessions"
                });
            }
            KeyCode::Char('.') => {
                self.cwd_only = !self.cwd_only;
                self.refilter();
                let here = fmt::shorten_home(&self.cwd, &self.home);
                self.set_status(if self.cwd_only {
                    format!("Only sessions from {here}")
                } else {
                    "Sessions from every folder".to_string()
                });
            }
            KeyCode::Char('s') => {
                self.include_sub = !self.include_sub;
                self.build_side();
                self.refilter();
                self.set_status(if self.include_sub {
                    "Folders include their subfolders' sessions"
                } else {
                    "Folders show only their own sessions"
                });
            }
            KeyCode::Char('n') => {
                self.outcome = Some(Outcome::Launch(Launch::New {
                    dir: self.cwd.clone(),
                }))
            }
            KeyCode::Char('N') => self.open_recent(),
            KeyCode::Tab | KeyCode::BackTab => {
                self.focus = if self.focus == Focus::Sidebar {
                    Focus::Grid
                } else {
                    Focus::Sidebar
                }
            }
            _ => return false,
        }
        true
    }

    fn grid_key(&mut self, k: KeyEvent) -> bool {
        let n = self.visible.len();
        let cols = self.cols.max(1);
        let page = cols * self.rows_visible.max(1);
        match k.code {
            KeyCode::Left | KeyCode::Char('h') => {
                if self.sel.is_multiple_of(cols) {
                    self.focus = Focus::Sidebar;
                } else {
                    self.sel -= 1;
                }
            }
            KeyCode::Right | KeyCode::Char('l') => {
                if self.sel + 1 < n {
                    self.sel += 1;
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if self.sel >= cols {
                    self.sel -= cols;
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.sel + cols < n {
                    self.sel += cols;
                } else if n > 0 && self.sel / cols < (n - 1) / cols {
                    self.sel = n - 1;
                }
            }
            KeyCode::PageDown if self.preview => {
                self.preview_scroll = self.preview_scroll.saturating_add(10)
            }
            KeyCode::PageUp if self.preview => {
                self.preview_scroll = self.preview_scroll.saturating_sub(10)
            }
            KeyCode::Char('J') if self.preview => {
                self.preview_scroll = self.preview_scroll.saturating_add(3)
            }
            KeyCode::Char('K') if self.preview => {
                self.preview_scroll = self.preview_scroll.saturating_sub(3)
            }
            KeyCode::PageDown => self.sel = (self.sel + page).min(n.saturating_sub(1)),
            KeyCode::PageUp => self.sel = self.sel.saturating_sub(page),
            KeyCode::Home => self.sel = 0,
            KeyCode::End => self.sel = n.saturating_sub(1),
            KeyCode::Enter => self.resume(),
            KeyCode::Char(' ') => {
                self.preview = !self.preview;
                self.preview_scroll = 0;
            }
            KeyCode::Char('p') => self.pin(),
            KeyCode::Char('r') => self.open_rename(),
            KeyCode::Char('g') => self.open_picker(),
            KeyCode::Char('G') => self.unfile(),
            KeyCode::Char('x') => self.archive(),
            KeyCode::Esc => {
                if self.preview {
                    self.preview = false;
                } else if !self.query.is_empty() {
                    self.query.clear();
                    self.refilter();
                } else {
                    self.outcome = Some(Outcome::Quit);
                }
            }
            _ => return false,
        }
        true
    }

    fn side_key(&mut self, k: KeyEvent) -> bool {
        match k.code {
            KeyCode::Up | KeyCode::Char('k') => self.side_move(-1),
            KeyCode::Down | KeyCode::Char('j') => self.side_move(1),
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') | KeyCode::Esc => {
                self.focus = Focus::Grid
            }
            KeyCode::Char(' ') => {
                if let Some(fid) = self.side_folder()
                    && !self.lib.children(Some(&fid)).is_empty()
                {
                    self.lib.toggle_collapsed(&fid);
                    self.commit();
                }
            }
            KeyCode::Char('a') => {
                let parent = self.side_folder();
                self.modal = Some(Modal::NewFolder {
                    parent,
                    add: None,
                    input: String::new(),
                });
            }
            KeyCode::Char('r') => {
                if let Some(fid) = self.side_folder() {
                    let input = self.lib.folders[&fid].name.clone();
                    self.modal = Some(Modal::RenameFolder { fid, input });
                }
            }
            KeyCode::Char('d') => {
                if let Some(fid) = self.side_folder() {
                    self.modal = Some(Modal::DeleteFolder { fid });
                }
            }
            KeyCode::Char('J') | KeyCode::Char('K') => {
                if let Some(fid) = self.side_folder() {
                    self.lib.move_folder(
                        &fid,
                        if k.code == KeyCode::Char('J') {
                            Dir::Down
                        } else {
                            Dir::Up
                        },
                    );
                    self.commit();
                }
            }
            _ => return false,
        }
        true
    }

    fn search_key(&mut self, k: KeyEvent) {
        match k.code {
            KeyCode::Esc => {
                self.query.clear();
                self.focus = Focus::Grid;
                self.refilter();
            }
            KeyCode::Enter | KeyCode::Down | KeyCode::Tab => self.focus = Focus::Grid,
            _ => {
                let before = self.query.clone();
                edit_text(&mut self.query, &k);
                if self.query != before {
                    // a new query starts at its best match
                    self.visible.clear();
                    self.sel = 0;
                    self.refilter();
                }
            }
        }
    }

    fn modal_key(&mut self, k: KeyEvent) {
        let Some(m) = self.modal.take() else { return };
        let yes = matches!(k.code, KeyCode::Char('y') | KeyCode::Char('Y'));
        let no = matches!(
            k.code,
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc
        );
        self.modal = match m {
            Modal::Help => None,
            Modal::Rename { id, mut input } => match edit_text(&mut input, &k) {
                Edit::Submit => {
                    let unchanged = self.lib.title(&id).is_none()
                        && self
                            .cards
                            .iter()
                            .any(|c| c.id == id && c.title == input.trim());
                    if !unchanged {
                        self.lib.set_title(&id, Some(&input));
                        self.commit();
                        self.set_status(if input.trim().is_empty() {
                            "Back to Claude's title"
                        } else {
                            "Renamed"
                        });
                    }
                    None
                }
                Edit::Cancel => None,
                Edit::Other => Some(Modal::Rename { id, input }),
            },
            Modal::NewFolder {
                parent,
                add,
                mut input,
            } => match edit_text(&mut input, &k) {
                Edit::Submit if !input.trim().is_empty() => {
                    let fid = self.lib.create_folder(&input, parent.as_deref());
                    if let Some(f) = parent.as_ref().and_then(|p| self.lib.folders.get_mut(p)) {
                        f.collapsed = false;
                    }
                    if let Some(id) = &add {
                        self.lib.add_to_folder(id, &fid);
                    }
                    self.commit();
                    self.set_status(format!("Created {}", self.lib.path(&fid)));
                    add.map(|id| {
                        let cursor = self
                            .flat_folders()
                            .iter()
                            .position(|(f, _)| *f == fid)
                            .unwrap_or(0);
                        Modal::FolderPicker { id, cursor }
                    })
                }
                Edit::Submit => Some(Modal::NewFolder { parent, add, input }),
                Edit::Cancel => add.map(|id| Modal::FolderPicker { id, cursor: 0 }),
                Edit::Other => Some(Modal::NewFolder { parent, add, input }),
            },
            Modal::RenameFolder { fid, mut input } => match edit_text(&mut input, &k) {
                Edit::Submit => {
                    self.lib.rename_folder(&fid, &input);
                    self.commit();
                    None
                }
                Edit::Cancel => None,
                Edit::Other => Some(Modal::RenameFolder { fid, input }),
            },
            Modal::DeleteFolder { fid } if yes => {
                let name = self.lib.path(&fid);
                self.lib.delete_folder(&fid);
                self.commit();
                self.set_status(format!(
                    "Deleted folder {name}; its sessions are still in All"
                ));
                None
            }
            Modal::RemoveExpired { id } if yes => {
                self.lib.remove_session(&id);
                self.commit();
                self.set_status("Removed the expired card");
                None
            }
            Modal::RootMissing {
                id,
                title,
                fallback,
                ..
            } if yes => {
                self.outcome = Some(Outcome::Launch(Launch::Resume {
                    dir: fallback,
                    id,
                    title,
                }));
                None
            }
            m @ (Modal::DeleteFolder { .. }
            | Modal::RemoveExpired { .. }
            | Modal::RootMissing { .. }) => {
                if no {
                    None
                } else {
                    Some(m)
                }
            }
            Modal::RecentRoots { roots, mut cursor } => match k.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    cursor = cursor.saturating_sub(1);
                    Some(Modal::RecentRoots { roots, cursor })
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    cursor = (cursor + 1).min(roots.len().saturating_sub(1));
                    Some(Modal::RecentRoots { roots, cursor })
                }
                KeyCode::Enter => {
                    if let Some(dir) = roots.get(cursor) {
                        self.outcome = Some(Outcome::Launch(Launch::New { dir: dir.clone() }));
                    }
                    None
                }
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('N') => None,
                _ => Some(Modal::RecentRoots { roots, cursor }),
            },
            Modal::FolderPicker { id, mut cursor } => {
                let flat = self.flat_folders();
                let n = flat.len() + 1;
                match k.code {
                    KeyCode::Up | KeyCode::Char('k') => {
                        cursor = cursor.saturating_sub(1);
                        Some(Modal::FolderPicker { id, cursor })
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        cursor = (cursor + 1).min(n - 1);
                        Some(Modal::FolderPicker { id, cursor })
                    }
                    KeyCode::Enter | KeyCode::Char(' ') if cursor < flat.len() => {
                        let fid = flat[cursor].0.clone();
                        let on = self.lib.toggle_folder(&id, &fid);
                        let name = self.lib.path(&fid);
                        self.commit();
                        self.set_status(if on {
                            format!("Added to {name}")
                        } else {
                            format!("Removed from {name}")
                        });
                        Some(Modal::FolderPicker { id, cursor })
                    }
                    KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Char('n') => {
                        Some(Modal::NewFolder {
                            parent: None,
                            add: Some(id),
                            input: String::new(),
                        })
                    }
                    KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('g') => None,
                    _ => Some(Modal::FolderPicker { id, cursor }),
                }
            }
        };
    }

    fn mouse(&mut self, m: MouseEvent) {
        let pos = Position::new(m.column, m.row);
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if self.modal.is_some() {
                    if let Some(&(_, i)) = self.hits.modal.iter().find(|(r, _)| r.contains(pos)) {
                        if let Some(
                            Modal::FolderPicker { cursor, .. } | Modal::RecentRoots { cursor, .. },
                        ) = &mut self.modal
                        {
                            *cursor = i;
                        }
                        self.modal_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
                    }
                    return;
                }
                if let Some(&(_, i)) = self.hits.cards.iter().find(|(r, _)| r.contains(pos)) {
                    self.focus = Focus::Grid;
                    let now = Instant::now();
                    let double = self.last_click.is_some_and(|(t, j)| {
                        j == i && now.duration_since(t) < Duration::from_millis(450)
                    });
                    self.sel = i;
                    if double {
                        self.last_click = None;
                        self.resume();
                    } else {
                        self.last_click = Some((now, i));
                    }
                } else if let Some(&(_, i)) = self.hits.side.iter().find(|(r, _)| r.contains(pos)) {
                    self.focus = Focus::Sidebar;
                    self.side_sel = i;
                    self.apply_side();
                } else if self.hits.search.contains(pos) {
                    self.focus = Focus::Search;
                }
            }
            MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
                let down = m.kind == MouseEventKind::ScrollDown;
                if self.preview && self.hits.preview.contains(pos) {
                    self.preview_scroll = if down {
                        self.preview_scroll.saturating_add(3)
                    } else {
                        self.preview_scroll.saturating_sub(3)
                    };
                } else if self.hits.sidebar.contains(pos) {
                    self.side_move(if down { 1 } else { -1 });
                } else if self.hits.grid.contains(pos) {
                    let cols = self.cols.max(1);
                    if down && self.sel + cols < self.visible.len() {
                        self.sel += cols;
                    } else if !down && self.sel >= cols {
                        self.sel -= cols;
                    }
                }
            }
            _ => {}
        }
    }

    // ---------- actions ----------

    fn resume(&mut self) {
        let Some(c) = self.selected().cloned() else {
            return;
        };
        if c.expired {
            self.set_status("Claude's 30-day cleanup deleted this session, so it can't be resumed. x removes the card.");
            return;
        }
        if let Some(r) = &c.running {
            if r.kind == "bg" {
                self.outcome = Some(Outcome::Launch(Launch::Attach {
                    id: c.id,
                    title: c.title,
                }));
                return;
            }
            match actions::focus_pid(r.pid) {
                Ok(()) => self.outcome = Some(Outcome::Switched(c.title)),
                Err(e) => self.set_status(format!(
                    "“{}” is already open, but {e}",
                    fmt::truncate(&c.title, 30)
                )),
            }
            return;
        }
        if c.root.is_empty() || !Path::new(&c.root).is_dir() {
            let fallback = if c.project_root != c.root && Path::new(&c.project_root).is_dir() {
                c.project_root.clone()
            } else {
                self.home.clone()
            };
            self.modal = Some(Modal::RootMissing {
                id: c.id,
                title: c.title,
                root: c.root,
                fallback,
            });
            return;
        }
        self.outcome = Some(Outcome::Launch(Launch::Resume {
            dir: c.root,
            id: c.id,
            title: c.title,
        }));
    }

    fn pin(&mut self) {
        let Some(c) = self.selected().cloned() else {
            return;
        };
        let on = self.lib.toggle_pin(&c.id);
        self.commit();
        self.set_status(if on {
            format!("Pinned “{}”", c.title)
        } else {
            format!("Unpinned “{}”", c.title)
        });
    }

    fn open_rename(&mut self) {
        let Some(c) = self.selected() else { return };
        self.modal = Some(Modal::Rename {
            id: c.id.clone(),
            input: c.title.clone(),
        });
    }

    fn open_picker(&mut self) {
        let Some(c) = self.selected() else { return };
        self.modal = Some(Modal::FolderPicker {
            id: c.id.clone(),
            cursor: 0,
        });
    }

    fn unfile(&mut self) {
        let View::Folder(fid) = self.view.clone() else {
            self.set_status(
                "G removes a card from the folder you're viewing. Open a folder first.",
            );
            return;
        };
        let Some(id) = self.selected().map(|c| c.id.clone()) else {
            return;
        };
        self.lib.remove_from_folder(&id, &fid);
        let name = self.lib.path(&fid);
        self.commit();
        self.set_status(format!("Removed from {name}"));
    }

    fn archive(&mut self) {
        let Some(c) = self.selected().cloned() else {
            return;
        };
        if c.expired {
            self.modal = Some(Modal::RemoveExpired { id: c.id });
            return;
        }
        let on = self.lib.toggle_archive(&c.id);
        self.commit();
        self.set_status(if on {
            format!(
                "Archived “{}”. It's under Archived in the sidebar.",
                c.title
            )
        } else {
            format!("Restored “{}”", c.title)
        });
    }

    fn open_recent(&mut self) {
        let mut v: Vec<&Card> = self
            .cards
            .iter()
            .filter(|c| !c.noise && !c.expired && !c.root.is_empty())
            .collect();
        v.sort_by_key(|c| std::cmp::Reverse(c.last_active));
        let mut seen = HashSet::new();
        let roots: Vec<String> = v
            .into_iter()
            .map(|c| c.root.clone())
            .filter(|r| seen.insert(r.clone()))
            .filter(|r| Path::new(r).is_dir())
            .take(15)
            .collect();
        if roots.is_empty() {
            self.set_status("No recent folders yet");
        } else {
            self.modal = Some(Modal::RecentRoots { roots, cursor: 0 });
        }
    }
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
