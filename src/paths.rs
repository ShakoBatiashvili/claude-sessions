use std::env;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Paths {
    pub home: String,
    pub claude: PathBuf,
    pub projects: PathBuf,
    pub sessions: PathBuf,
    pub library: PathBuf,
    pub index: PathBuf,
}

fn var(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

impl Paths {
    /// Defaults: ~/.claude, ~/.config/cs/library.json, ~/.cache/cs/index.db.
    /// CS_CLAUDE_DIR, CS_CONFIG_DIR and CS_CACHE_DIR override them (used by tests).
    pub fn from_env() -> Paths {
        let home = env::var("HOME").unwrap_or_default();
        let h = PathBuf::from(&home);
        let claude = var("CS_CLAUDE_DIR").unwrap_or_else(|| h.join(".claude"));
        let config = var("CS_CONFIG_DIR")
            .or_else(|| var("XDG_CONFIG_HOME").map(|p| p.join("cs")))
            .unwrap_or_else(|| h.join(".config/cs"));
        let cache = var("CS_CACHE_DIR")
            .or_else(|| var("XDG_CACHE_HOME").map(|p| p.join("cs")))
            .unwrap_or_else(|| h.join(".cache/cs"));
        Paths {
            home,
            projects: claude.join("projects"),
            sessions: claude.join("sessions"),
            claude,
            library: config.join("library.json"),
            index: cache.join("index.db"),
        }
    }
}
