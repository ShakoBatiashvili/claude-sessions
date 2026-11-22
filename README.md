# claude-sessions (`cs`)

A card grid for your Claude Code sessions, in the terminal. Type `cs` instead of
`claude --resume` to see every past session as a card, organize them into folders,
pin and rename them, search everything you typed, and resume with Enter.

`claude` itself is untouched: `cs` is a separate command that hands off to
`claude --resume <id>` (or a new `claude`) when you pick a card.

## Install

Needs Rust (`cargo`).

```sh
make install      # builds and copies the binary to ~/.local/bin/cs
make test         # runs the test suite
```

## Use

```
cs                open the grid
cs --list         print what the grid shows (--all adds hidden sessions)
cs --reindex      rebuild the cache and print timing
cs --snapshot WxH [keys…]   draw one frame as text (debugging)
```

Each card shows the title, your first prompt, the folder the session ran in (with
git branch or worktree), when it started and was last active, and badges:
`★` pinned, `● running`, `⑂ fork of …`, `expired`.

| Key | Action |
|---|---|
| arrows / `hjkl` | move; `Tab` switches between sidebar and cards |
| `Enter`, double-click | resume (switches to the tab if the session is already open) |
| `Space` | preview: details and every prompt you typed, newest first |
| `p` / `r` | pin / rename (an empty name restores Claude's title) |
| `g` / `G` | add to folders / remove from the folder you're viewing |
| `x` | archive or restore; on an expired card, remove it |
| `n` / `N` | new session here / in a recent folder |
| `/` | search titles, folders, paths and your prompts |
| `.` | only sessions from the current folder |
| `H` | show hidden sessions |
| `s` | folders include their subfolders' sessions |
| `?` | all keys · `q` / `Esc` quits |

In the sidebar: `a` adds a folder (inside the selected one), `r` renames, `d`
deletes (sessions stay), `Space` folds, `J`/`K` reorder.

**Hidden by default:** `claude -p` and desktop-app runs, sessions in temp folders,
and sessions where you never typed anything. Pinned or filed ones always show.

## What it touches

- **Reads only:** `~/.claude/projects/*/*.jsonl` (transcripts) and
  `~/.claude/sessions/*.json` (which sessions are running). Nothing under
  `~/.claude` is ever written or deleted.
- **Writes:** `~/.config/cs/library.json` (your folders, pins, renames, archive;
  worth backing up) and `~/.cache/cs/index.db` (a cache; delete it any time).
- **No network.** Switching to a running session's tab uses AppleScript
  (Terminal and iTerm2).

Claude Code deletes transcripts after 30 days by default. Pinned or filed sessions
then stay as greyed **expired** cards (title, description, dates) that can't be
resumed; `x` removes them.

## Notes

- The transcript format is internal to Claude Code and can change. The parser
  skips anything it doesn't recognize; this was checked against Claude Code 2.1.330.
  When parse rules change, bump `SCHEMA` in `src/index.rs` so caches rebuild.
- Environment overrides: `CS_CLAUDE_DIR`, `CS_CONFIG_DIR`, `CS_CACHE_DIR`,
  `CS_CLAUDE_BIN`.
- Design and decisions: [docs/spec.md](docs/spec.md).
