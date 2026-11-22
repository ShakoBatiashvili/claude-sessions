use cs::app::{App, Launch, Outcome};
use cs::index::Index;
use cs::library::Library;
use cs::model::{self, Filter, SessionRow, View};
use cs::paths::Paths;
use cs::{fmt, running, ui};
use ratatui::crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyModifiers,
};
use ratatui::crossterm::execute;
use std::io::{Write, stdout};
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const HELP: &str = "cs: a card grid for your Claude Code sessions

usage:
  cs              open the grid (press ? inside for keys)
  cs --list       print the sessions the grid shows (--all adds hidden ones)
  cs --reindex    rebuild the cache from scratch and report timing
  cs --snapshot WxH [keys…]
                  draw one frame as text, after optional keys
                  (enter space tab esc up down left right home end bs type:TEXT or one character)
  cs --version
  cs --help

cs only reads ~/.claude. Your folders, pins, renames and archive live in
~/.config/cs/library.json; ~/.cache/cs/index.db is a cache you can delete.
Set CS_CLAUDE_BIN to use a different claude binary.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let paths = Paths::from_env();
    let res = match args.first().map(String::as_str) {
        None => run(&paths),
        Some("--list") => list(&paths, args.iter().any(|a| a == "--all")),
        Some("--reindex") => reindex(&paths),
        Some("--snapshot") => snapshot(&paths, &args[1..]),
        Some("--version" | "-V") => {
            println!("cs {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("--help" | "-h") => {
            println!("{HELP}");
            Ok(())
        }
        Some(other) => Err(format!("unknown option {other}\n\n{HELP}")),
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("cs: {e}");
            ExitCode::FAILURE
        }
    }
}

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn load_app(paths: &Paths, read_only: bool) -> Result<App, String> {
    let lib = Library::load(&paths.library)?;
    let index = Index::open(&paths.index)?;
    let rows = index.rows()?;
    let cwd = std::env::current_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| paths.home.clone());
    let mut app = App::new(
        paths.home.clone(),
        cwd,
        lib,
        (!read_only).then(|| paths.library.clone()),
        Some(index),
    );
    app.running = running::read_running(&paths.sessions);
    app.set_rows(rows);
    Ok(app)
}

type IndexMsg = Result<Option<Vec<SessionRow>>, String>;

fn run(paths: &Paths) -> Result<(), String> {
    let mut app = load_app(paths, false)?;
    app.indexing = true;

    // Background indexer: one pass now, then every 5 s. Sends rows only when something changed.
    let (tx, rx) = mpsc::channel::<IndexMsg>();
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    let (ix_path, projects) = (paths.index.clone(), paths.projects.clone());
    std::thread::spawn(move || {
        let mut ix = match Index::open(&ix_path) {
            Ok(i) => i,
            Err(e) => {
                let _ = tx.send(Err(e));
                return;
            }
        };
        loop {
            let msg = ix.update(&projects).and_then(|st| {
                if st.parsed > 0 || st.removed > 0 {
                    ix.rows().map(Some)
                } else {
                    Ok(None)
                }
            });
            if tx.send(msg).is_err() {
                return;
            }
            match stop_rx.recv_timeout(Duration::from_secs(5)) {
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                _ => return,
            }
        }
    });

    let mut terminal = ratatui::init();
    let _ = execute!(stdout(), EnableMouseCapture);
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = execute!(std::io::stdout(), DisableMouseCapture);
        prev(info);
    }));

    let res = (|| -> Result<(), String> {
        let mut last_running = Instant::now();
        loop {
            terminal.draw(|f| ui::draw(f, &mut app)).map_err(err)?;
            if app.outcome.is_some() {
                return Ok(());
            }
            if event::poll(Duration::from_millis(200)).map_err(err)? {
                app.handle(event::read().map_err(err)?);
                while app.outcome.is_none() && event::poll(Duration::ZERO).map_err(err)? {
                    app.handle(event::read().map_err(err)?);
                }
            }
            while let Ok(msg) = rx.try_recv() {
                app.indexing = false;
                match msg {
                    Ok(Some(rows)) => app.set_rows(rows),
                    Ok(None) => {}
                    Err(e) => app.set_status(format!("couldn't read sessions: {e}")),
                }
            }
            if last_running.elapsed() >= Duration::from_secs(2) {
                last_running = Instant::now();
                let r = running::read_running(&paths.sessions);
                if r != app.running {
                    app.set_running(r);
                }
            }
        }
    })();

    let _ = execute!(stdout(), DisableMouseCapture);
    // restore() leaves the cursor hidden; Terminal's Drop would show it, but exec skips Drop.
    let _ = terminal.show_cursor();
    ratatui::restore();
    let _ = stop_tx.send(());
    res?;
    match app.outcome.take() {
        Some(Outcome::Launch(l)) => launch(l, &paths.home),
        Some(Outcome::Switched(t)) => {
            println!("Switched to the tab running “{t}”.");
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Replaces this process with claude, in the session's folder.
fn launch(l: Launch, home: &str) -> Result<(), String> {
    let bin = std::env::var("CS_CLAUDE_BIN").unwrap_or_else(|_| "claude".into());
    let (dir, args, msg): (Option<String>, Vec<String>, String) = match l {
        Launch::Resume { dir, id, title } => {
            let m = format!("Resuming “{title}” in {}", fmt::shorten_home(&dir, home));
            (Some(dir), vec!["--resume".into(), id], m)
        }
        Launch::Attach { id, title } => (
            None,
            vec!["attach".into(), id],
            format!("Attaching to “{title}”"),
        ),
        Launch::New { dir } => {
            let m = format!("New Claude session in {}", fmt::shorten_home(&dir, home));
            (Some(dir), vec![], m)
        }
    };
    println!("{msg}");
    let mut cmd = Command::new(&bin);
    cmd.args(&args);
    if let Some(d) = &dir {
        std::env::set_current_dir(d).map_err(|e| format!("can't enter {d}: {e}"))?;
        cmd.env("PWD", d);
    }
    let e = cmd.exec();
    Err(format!("couldn't start {bin}: {e}"))
}

fn reindex(paths: &Paths) -> Result<(), String> {
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", paths.index.display()));
    }
    let mut ix = Index::open(&paths.index)?;
    let cold = ix.update(&paths.projects)?;
    let warm = ix.update(&paths.projects)?;
    println!(
        "cold: {} sessions, {:.1} MB read in {} ms\nwarm: {} sessions, {} re-read in {} ms",
        cold.files,
        cold.bytes as f64 / 1e6,
        cold.ms,
        warm.files,
        warm.parsed,
        warm.ms
    );
    Ok(())
}

fn list(paths: &Paths, all: bool) -> Result<(), String> {
    let mut ix = Index::open(&paths.index)?;
    ix.update(&paths.projects)?;
    let lib = Library::load(&paths.library)?;
    let run = running::read_running(&paths.sessions);
    let cards = model::build_cards(&ix.rows()?, &lib, &run, &paths.home);
    let view = View::All;
    let f = Filter::new(&view, all, None, false, &lib);
    let mut idx: Vec<usize> = (0..cards.len())
        .filter(|&i| model::is_visible(&cards[i], &f))
        .collect();
    model::sort_cards(&cards, &mut idx);
    let mut out = stdout().lock();
    for i in idx {
        let c = &cards[i];
        let flags: String = [
            (c.pinned, '*'),
            (c.running.is_some(), 'R'),
            (c.noise, 'h'),
            (c.expired, 'x'),
            (c.fork_of.is_some(), 'f'),
        ]
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, ch)| *ch)
        .collect();
        let place = fmt::shorten_home(&c.root, &paths.home)
            + &c.branch
                .as_ref()
                .map(|b| format!(" [{b}]"))
                .unwrap_or_default();
        let line = format!(
            "{:<4} {:<11} {:<48} {:<40} {:>4}p  {}",
            flags,
            c.last_active.map(fmt::when_utc).unwrap_or_default(),
            fmt::truncate(&c.title, 48),
            fmt::truncate_left(&place, 40),
            c.prompt_count,
            c.id
        );
        if writeln!(out, "{line}").is_err() {
            break;
        }
    }
    Ok(())
}

fn parse_keys(tok: &str) -> Vec<Event> {
    let k = |c: KeyCode| Event::Key(KeyEvent::new(c, KeyModifiers::NONE));
    match tok {
        "enter" => vec![k(KeyCode::Enter)],
        "space" => vec![k(KeyCode::Char(' '))],
        "tab" => vec![k(KeyCode::Tab)],
        "esc" => vec![k(KeyCode::Esc)],
        "up" => vec![k(KeyCode::Up)],
        "down" => vec![k(KeyCode::Down)],
        "left" => vec![k(KeyCode::Left)],
        "right" => vec![k(KeyCode::Right)],
        "home" => vec![k(KeyCode::Home)],
        "end" => vec![k(KeyCode::End)],
        "bs" => vec![k(KeyCode::Backspace)],
        t if t.starts_with("type:") => t[5..].chars().map(|c| k(KeyCode::Char(c))).collect(),
        t if t.chars().count() == 1 => vec![k(KeyCode::Char(t.chars().next().unwrap()))],
        _ => vec![],
    }
}

/// Read-only: nothing is saved, and keys that would launch claude only report it.
fn snapshot(paths: &Paths, args: &[String]) -> Result<(), String> {
    let size = args.first().ok_or("usage: cs --snapshot WxH [keys…]")?;
    let (w, h) = size
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse::<u16>().ok()?, h.parse::<u16>().ok()?)))
        .ok_or("size must look like 140x40")?;
    Index::open(&paths.index)?.update(&paths.projects)?;
    let mut app = load_app(paths, true)?;
    ui::render_to_string(&mut app, w, h);
    for tok in &args[1..] {
        for ev in parse_keys(tok) {
            if app.outcome.is_none() {
                app.handle(ev);
            }
        }
        ui::render_to_string(&mut app, w, h);
    }
    print!("{}", ui::render_to_string(&mut app, w, h));
    if let Some(o) = &app.outcome {
        println!("outcome: {o:?}");
    }
    Ok(())
}
