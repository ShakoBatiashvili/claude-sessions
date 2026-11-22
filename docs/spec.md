# claude-sessions (`cs`) — v1 spec

Status: **built (v0.1.0)** · 2026-11-22 · decided in a grill-me session (4 rounds)

## 1. Goal

A terminal launcher for Claude Code sessions. Typing `cs` shows a grid of cards, one per past session, with folders, pins, renames, search and a preview. Picking a card resumes that session with `claude --resume`. It replaces the `claude --resume` picker for daily use.

## 2. Out of scope for v1

- **Terminal tabs.** That's v2. Recording them means logging every command with a timestamp, secrets included, so it needs its own privacy design (filtering, retention). v1 installs no shell hooks.
- **Writing to `~/.claude`.** `cs` only reads it. Renames, folders, pins and archive live in `cs`'s own file.
- **Deleting sessions.** Archive hides a card in `cs`; it never deletes the file.
- **Overriding `claude`.** `claude` and all its flags behave exactly as before. `cs` is a separate command.
- **Searching Claude's replies or tool output.** Only your own prompts are searched.
- **Changing Claude's 30-day cleanup.** We keep the default (`cleanupPeriodDays` is not set).
- **A public release or Homebrew tap.** Decide after using it for a while.

## 3. Data sources

Checked on this Mac with Claude Code 2.1.330. The format is internal to Claude Code and can change between versions, so the parser must tolerate it.

### Session files
- `~/.claude/projects/<folder-slug>/<session-id>.jsonl`: one file per session, written only by appending (277 files, 1.9 GB).
- Folders inside a project folder (`<id>/subagents/`, `<id>/tool-results/`, `memory/`) are ignored. Subagent transcripts live there, so they never become cards.

### Records `cs` reads (one JSON object per line)
| Record | Field | Used for |
|---|---|---|
| `{"type":"custom-title"}` | `customTitle` | the name you gave in Claude (`/rename`, `-n`); the last one wins |
| `{"type":"ai-title"}` | `aiTitle` | Claude's auto-title; the last one wins |
| `{"type":"last-prompt"}` | `lastPrompt` | the preview panel |
| `{"type":"user", …}` | `cwd`, `gitBranch`, `timestamp`, `entrypoint`, `isMeta`, `isSidechain`, `toolUseResult`, `message.content` | root folder, branch, dates, noise filter, your prompts |
| any record with `timestamp` | `timestamp` | started (first one) and last active (last one) |

**What counts as your prompt:** a `user` record that is not `isMeta`, not `isSidechain`, has no `toolUseResult`, and whose text doesn't start with an injected wrapper (`<command-`, `<local-command-`, `<system-reminder>`, …). The text is either `message.content` (a string) or its `text` blocks.

Records of unknown type are skipped. If a single line fails to parse, it is skipped. If a whole file fails, its card shows "unreadable" and the rest still load.

### Running sessions
`~/.claude/sessions/<pid>.json` holds `{pid, sessionId, cwd, startedAt, kind, …}`. A session counts as running if a file like this names it and `kill(pid, 0)` succeeds.

### Entry points seen
`cli` 240, `sdk-cli` 24 (`claude -p` runs such as the standup recap), `claude-desktop` 12 (the desktop app's scratch workspaces).

## 4. Cards

| Part | Source |
|---|---|
| **Title** | your `cs` rename, otherwise Claude's `customTitle`, otherwise `aiTitle`, otherwise the first prompt cut to 60 chars, otherwise "Untitled" |
| **Description** | the first prompt, cut to 2 lines |
| **Root** | `cwd` of the first user record, shown with `~` (e.g. `~/Documents/GitHub/skygroup`) |
| **Branch** | `gitBranch`; hidden when empty or `HEAD` (your home folder isn't a git repo, so it reports `HEAD`) |
| **Worktree tag** | `⎇ <name>` when the root contains `/.claude-worktrees/<name>` or `/.claude/worktrees/<name>` |
| **Dates** | started → last active (relative when recent: "2h ago", "yesterday"; otherwise "Nov 3") |
| **Badges** | `★` pinned · `● running` · `fork of <title>` · `expired` |

**"Closed" means last active.** Claude records no close event, so a running session shows `● running` instead of a date.

**Forks.** A file whose first user-record `uuid` matches an earlier file's is treated as a fork of it. No fork exists on this Mac yet, so this has to be checked in M3 by making one with `--fork-session`.

**Noise** (hidden by default; `h` shows it): `entrypoint` is not `cli`; or the root is under `/private/tmp`, `/tmp` or `~/Library/Application Support/Claude/`; or the session has no prompts of yours.

**Expired.** When Claude's 30-day cleanup deletes the file of a session that is pinned or in a folder, its card stays, greyed out, built from the snapshot in `library.json` (§8). It can't be resumed, and `x` removes it. Expired sessions that aren't pinned or in a folder just disappear.

## 5. Layout

```
┌ cs ───────────────────────────────────────────────────────────────────────┐
│ / search…                                                   ~/  · 212 · ● 2 │
├──────────────┬────────────────────────────────────────────────────────────┤
│ All          │ ┌──────────────────────────┐ ┌──────────────────────────┐   │
│ ★ Pinned     │ │★ Card grid launcher      │ │  Duplicate message bug   │   │
│ ▾ Work       │ │ add a card grid view to  │ │ messages are sent twice  │   │
│   ▸ Client A │ │ the session picker and…  │ │ when the retry queue…    │   │
│ ▸ Ideas      │ │ ~ · ● running            │ │ ~/Documents/GitHub/Moneta│   │
│ Projects     │ │ Nov 22 10:12 → now       │ │ main · Nov 3 → Nov 4     │   │
│   skygroup   │ └──────────────────────────┘ └──────────────────────────┘   │
│   app        │                                                            │
│ Archived     │                                                            │
├──────────────┴────────────────────────────────────────────────────────────┤
│ ⏎ resume  ␣ preview  p pin  r rename  g folder  n new  / search  ? help    │
└───────────────────────────────────────────────────────────────────────────┘
```

- **Sidebar:** All, Pinned, the folder tree (nested, collapsible), Projects (one per root, with worktrees under their parent repo), Archived.
- **Grid:** cards about 34 columns wide and 7 rows tall. The number of columns is the grid width ÷ card width, recomputed when the window is resized. Pinned cards come first, then the rest by last active, newest first.
- **Search bar:** always at the top. On the right: the folder `cs` was started in, how many cards are shown, and how many sessions are running.
- **Preview** (`Space`): a panel on the right showing the full title, root and branch, started and last active, prompt count, the folders it's in, and **all your prompts, newest first**. Nothing from Claude's replies.
- **Colors:** the Terminal profile's 16 ANSI colors only, so `cs` matches the theme in light and dark.

## 6. Controls

| Key | Action |
|---|---|
| arrows / `hjkl` | move between cards; `Tab` switches between the sidebar and the grid |
| `Enter` | resume (see §7) |
| `Space` | open or close the preview |
| `p` | pin or unpin |
| `r` | rename (in `cs` only); an empty name restores Claude's title |
| `g` / `G` | add to a folder (picker with create-new) / remove from the current folder |
| `x` | archive or unarchive; on an expired card, remove it |
| `n` / `N` | new session in the folder `cs` was started in / pick from recent roots |
| `/` | search; `Esc` clears it |
| `.` | show only sessions whose root is the folder `cs` was started in |
| `h` | show or hide noise sessions |
| `s` | include subfolders' sessions when viewing a parent folder |
| `?` | help · `q` / `Esc` quits |
| mouse | click selects, double-click resumes, the wheel scrolls; works in the sidebar too |

Folder management in the sidebar: `a` add a subfolder, `r` rename, `d` delete the folder (its sessions stay put), `J`/`K` move it up or down.

## 7. Actions

- **Resume:** `chdir(root)`, then `exec claude --resume <id>`. `cs` replaces itself with `claude`, so the tab is Claude's from then on. When Claude exits, you're back in your shell, in the folder you started from.
  - **Root folder deleted:** show a message and offer to resume from `~` instead (M1 must check whether `--resume <id>` works from another folder).
  - **Already running:** look up the session's tty with `ps -o tty= -p <pid>` and bring that Terminal tab to the front with AppleScript, the same way ClaudeNotify does (`~/.claude/hooks/claude-notify/`). If that fails, say which tab or tty it's in rather than opening a second copy.
- **New session:** `exec claude` in the folder `cs` was started in. `N` first opens a picker of the 15 most recent roots.
- **Folders:** nested, and a session can be in several folders. Deleting a folder moves its subfolders up a level and never touches sessions.

## 8. Storage

| File | Contents | If it's lost |
|---|---|---|
| `~/.config/cs/library.json` | **your data:** renames, pins, folder tree, folder membership, archive flags, snapshots for expired cards | you lose your organization, so back it up |
| `~/.cache/cs/index.db` | SQLite: the card fields for every session, plus FTS5 over your prompts | rebuilt automatically |

`library.json` (written with `"version"`, atomically via a temp file and rename):
```json
{
  "version": 1,
  "folders": { "f_8k2": { "name": "Skygroup", "parent": "f_1aa", "order": 0 } },
  "sessions": {
    "6dd1bcec-…": {
      "title": null, "pinned": true, "archived": false, "folders": ["f_8k2"],
      "snapshot": { "title": "…", "description": "…", "root": "…", "branch": "…", "started": "…", "lastActive": "…" }
    }
  }
}
```
A session gets an entry only once you've touched it. The snapshot is refreshed on every index pass while the file still exists.

**Indexing:** session files are only ever appended to, so the index stores `(path, size, mtime, byte_offset)` and reads only bytes added since the last pass. A line is fully JSON-parsed only if a quick substring check shows it's a type `cs` needs. `cs` draws the grid from the cache straight away and indexes in the background, so new and changed cards appear without blocking. The very first index of 1.9 GB should take seconds, not minutes; this is measured in M1.

## 9. Tech

- **Rust** (cargo is already installed). Libraries: `ratatui` + `crossterm` (UI, mouse), `rusqlite` with `bundled` (SQLite plus FTS5), `serde`/`serde_json`, `time`, `dirs`. Nothing that needs network access while running.
- **Speed targets:** grid on screen in under 150 ms with a warm cache; key presses never wait on indexing.
- **Install:** `make install` puts the binary at `~/.local/bin/cs` (and checks it's on `PATH`).
- **Repo:** `~/Documents/GitHub/claude-sessions`, private on GitHub. The repo is created only after you confirm.

## 10. Milestones

Each milestone ends with a stop so you can use it before the next one starts.

1. **M1: grid and resume.** Parser, incremental index, sidebar with All and Projects, card grid, resizing, `Enter` resume, `n`/`N`, `make install`.
   *Done when:* `cs` lists the same sessions `claude --resume` does, with correct titles, roots and dates. Resuming works from any folder. A cold first run and a warm run are timed and reported.
2. **M2: organize.** `library.json`, pin, rename, nested folders (many-to-many), archive, expired cards from snapshots.
   *Done when:* every action survives a restart, and deleting a fixture session file turns its pinned card into an expired card.
3. **M3: find.** Search (FTS5 over prompts plus the card fields), preview panel, running badges and switching to the right tab, the noise filter, the fork line, mouse support.
   *Done when:* searching for a phrase from an old prompt finds its session, and a running session switches to its tab instead of opening a second copy.

## 11. Testing

- **No real session data in the repo.** Test files are small synthetic `.jsonl` fixtures that copy the record shapes in §3, including broken lines, unknown types, missing fields, wrapper prompts and a fork.
- Unit tests: parser, title order, noise rules, worktree detection, incremental offsets (append to a fixture, re-index), `library.json` round-trip and migration.
- Screen tests with ratatui's `TestBackend` (grid at 80, 120 and 200 columns; empty, expired and running states).
- A short manual checklist in Terminal.app for resume, switching tabs and the mouse.

## 12. To check during the build

1. Does `claude --resume <id>` work when run from a folder other than the session's root? (M1)
2. Does controlling Terminal with AppleScript from `cs`, which runs inside Terminal, need an Automation permission prompt? (M3)
3. Does double-click get through Terminal.app's mouse reporting reliably? (M3)
4. Does the fork rule (same first user `uuid`) hold for `--fork-session`? (M3)
5. Re-check the record shapes against the Claude Code version installed when each milestone starts.

## 13. Later (v2+)

- Terminal tabs as a second kind of card, after a separate privacy design.
- Optional Haiku-written one-line summaries (off by default; cost and privacy to decide).
- Public release and Homebrew tap.

## 14. What changed during the build

- **`H` toggles hidden sessions**, not `h`. `h` already moves left, as part of `hjkl`.
- **Search is in memory, not FTS5.** Your prompts total about 1.8 MB, so plain
  substring matching is instant and also finds partial words. They're kept in a
  plain `prompts` table: at most 20,000 characters per prompt, and 600 for a
  card's first prompt.
- **Search ranks results.** Title matches come first, then description matches,
  then matches only in your prompts; recency breaks ties. Each new query selects
  its top result.
- **Continuation summaries aren't prompts.** Claude's "This session is being
  continued…" message (`isCompactSummary`) is skipped.
- **Projects with the same name** show as `name (parent)`.
- **`/private/var/folders`** also counts as a temp folder.
- **Background sessions** (`kind: "bg"`) open with `claude attach <id>`.
- **Extra flags:** `--list`, `--reindex` and `--snapshot`, for checking things.

### §12 results
1. **Resuming from another folder** works, but Claude then works in that folder.
   So when a session's folder is gone, `cs` asks first, and offers the parent
   repo (for worktrees) or `~`.
2. **Switching tabs** with AppleScript from inside Terminal found the tab with no
   permission prompt.
3. **Double-click** is covered by tests but not yet tried with a real mouse in
   Terminal.app.
4. **The fork rule holds:** `--fork-session` copies the first message with the
   same `uuid`.
5. **Record shapes** were checked against Claude Code 2.1.330.

### Measured on this Mac
- **Indexing:** 277 sessions. A cold build takes about 140 ms (about 1 GB of
  transcripts read); a warm pass, under 5 ms.
