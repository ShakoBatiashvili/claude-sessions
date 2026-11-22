//! Drawing. Uses only the terminal's 16 ANSI colors so cs follows the
//! Terminal profile in light and dark themes.

use crate::app::{App, CARD_H, CARD_W, Focus, Modal, SideKind};
use crate::fmt;
use crate::model::{Card, View};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Borders, Clear, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState,
    Wrap,
};
use std::time::Duration;

const ACCENT: Color = Color::Cyan;
const DIM: Style = Style::new().fg(Color::DarkGray);
const BOLD: Style = Style::new().add_modifier(Modifier::BOLD);

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();
    app.hits = Default::default();
    if area.width < 24 || area.height < 8 {
        f.render_widget(
            Paragraph::new("cs: make the window bigger").wrap(Wrap { trim: true }),
            area,
        );
        return;
    }
    let [top, body, bottom] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .areas(area);
    header(f, app, top);
    let side_w = if area.width >= 100 {
        28
    } else if area.width >= 64 {
        22
    } else {
        0
    };
    let [side, main] =
        Layout::horizontal([Constraint::Length(side_w), Constraint::Fill(1)]).areas(body);
    if side_w > 0 {
        sidebar(f, app, side);
    }
    let (grid_area, prev_area) = if app.preview {
        if main.width >= 80 {
            let [g, p] =
                Layout::horizontal([Constraint::Fill(1), Constraint::Percentage(45)]).areas(main);
            (g, Some(p))
        } else {
            (Rect::default(), Some(main))
        }
    } else {
        (main, None)
    };
    if grid_area.width > 0 {
        grid(f, app, grid_area);
    } else {
        app.cols = 1;
        app.rows_visible = 1;
    }
    if let Some(p) = prev_area {
        preview(f, app, p);
    }
    footer(f, app, bottom);
    if app.modal.is_some() {
        modal(f, app, area);
    }
}

fn header(f: &mut Frame, app: &mut App, r: Rect) {
    let mut right: Vec<Span> = vec![];
    let here = fmt::shorten_home(&app.cwd, &app.home);
    right.push(Span::styled(
        if app.cwd_only {
            format!("only {here}")
        } else {
            here
        },
        if app.cwd_only {
            Style::new().fg(ACCENT)
        } else {
            DIM
        },
    ));
    right.push(Span::styled(format!(" · {} shown", app.visible.len()), DIM));
    if !app.running.is_empty() {
        right.push(Span::styled(" · ", DIM));
        right.push(Span::styled(
            format!("● {} running", app.running.len()),
            Style::new().fg(Color::Green),
        ));
    }
    if app.show_noise {
        right.push(Span::styled(" · +hidden", Style::new().fg(Color::Yellow)));
    }
    if app.indexing {
        right.push(Span::styled(" · indexing…", DIM));
    }
    right.push(Span::raw(" "));
    let rw: usize = right.iter().map(|s| fmt::width(&s.content)).sum();
    let rw = rw.min(r.width as usize / 2) as u16;
    let [l, rr] = Layout::horizontal([Constraint::Fill(1), Constraint::Length(rw)]).areas(r);
    let searching = app.focus == Focus::Search;
    let mut left = vec![
        Span::styled(
            " cs ",
            Style::new()
                .fg(Color::Black)
                .bg(ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
    ];
    if app.query.is_empty() && !searching {
        left.push(Span::styled("/ search", DIM));
    } else {
        left.push(Span::styled(
            "/ ",
            if searching {
                Style::new().fg(ACCENT)
            } else {
                DIM
            },
        ));
        let room = (l.width as usize).saturating_sub(8);
        left.push(Span::raw(fmt::truncate_left(&app.query, room)));
        if searching {
            left.push(Span::styled("▏", Style::new().fg(ACCENT)));
        }
    }
    f.render_widget(Paragraph::new(Line::from(left)), l);
    f.render_widget(Paragraph::new(Line::from(right)).right_aligned(), rr);
    app.hits.search = l;
}

fn sidebar(f: &mut Frame, app: &mut App, r: Rect) {
    let block = Block::new().borders(Borders::RIGHT).border_style(DIM);
    let inner = block.inner(r);
    f.render_widget(block, r);
    app.hits.sidebar = inner;
    let h = inner.height as usize;
    if h == 0 {
        return;
    }
    if app.side_sel < app.side_scroll {
        app.side_scroll = app.side_sel;
    } else if app.side_sel >= app.side_scroll + h {
        app.side_scroll = app.side_sel + 1 - h;
    }
    let w = inner.width as usize;
    let focused = app.focus == Focus::Sidebar;
    let mut lines = vec![];
    let mut hits = vec![];
    for (row, (i, it)) in app
        .side
        .iter()
        .enumerate()
        .skip(app.side_scroll)
        .take(h)
        .enumerate()
    {
        let rect = Rect::new(inner.x, inner.y + row as u16, inner.width, 1);
        match &it.kind {
            SideKind::Header => lines.push(Line::styled(
                format!(" {}", it.label),
                DIM.add_modifier(Modifier::BOLD),
            )),
            SideKind::Hint => lines.push(Line::styled(
                format!("   {}", fmt::truncate(&it.label, w.saturating_sub(3))),
                DIM.add_modifier(Modifier::ITALIC),
            )),
            SideKind::View(v) => {
                let selected = i == app.side_sel;
                let active = *v == app.view;
                let fold = match it.fold {
                    Some(true) => "▸ ",
                    Some(false) => "▾ ",
                    None => "  ",
                };
                let indent = "  ".repeat(it.depth);
                let count = it.count.to_string();
                let lead = format!(" {indent}{fold}");
                let room = w.saturating_sub(fmt::width(&lead) + count.len() + 2);
                // "name (parent)": shorten the name, keep the parent that tells twins apart
                let label = match it
                    .label
                    .rfind(" (")
                    .filter(|_| it.label.ends_with(')') && fmt::width(&it.label) > room)
                {
                    Some(i) => {
                        let (name, suffix) = it.label.split_at(i);
                        let keep = room.saturating_sub(fmt::width(suffix));
                        if keep >= 4 {
                            format!("{}{suffix}", fmt::truncate(name, keep))
                        } else {
                            fmt::truncate(&it.label, room)
                        }
                    }
                    None => fmt::truncate(&it.label, room),
                };
                let pad =
                    w.saturating_sub(fmt::width(&lead) + fmt::width(&label) + count.len() + 1);
                let base = if selected && focused {
                    Style::new().fg(Color::Black).bg(ACCENT)
                } else if active {
                    Style::new().fg(ACCENT).add_modifier(Modifier::BOLD)
                } else {
                    Style::new()
                };
                let cstyle = if selected && focused { base } else { DIM };
                lines.push(Line::from(vec![
                    Span::styled(format!("{lead}{label}{}", " ".repeat(pad)), base),
                    Span::styled(format!("{count} "), cstyle),
                ]));
                hits.push((rect, i));
            }
        }
    }
    f.render_widget(Paragraph::new(lines), inner);
    app.hits.side = hits;
}

fn empty_message(app: &App) -> String {
    if !app.query.trim().is_empty() {
        return format!("No sessions match “{}”.", app.query.trim());
    }
    match &app.view {
        View::Pinned => "Nothing pinned yet. Press p on a card to pin it.".into(),
        View::Folder(_) => "This folder is empty. Press g on a card to file it here.".into(),
        View::Archived => "Nothing archived. Press x on a card to archive it.".into(),
        _ if app.cwd_only => {
            "No sessions started in this folder. Press . to see every folder.".into()
        }
        _ if app.rows.is_empty() && app.indexing => "Reading your sessions…".into(),
        _ => "No sessions yet. Press n to start one here.".into(),
    }
}

fn grid(f: &mut Frame, app: &mut App, r: Rect) {
    app.hits.grid = r;
    let usable = r.width.saturating_sub(1).max(1);
    let cols = (usable / CARD_W).max(1) as usize;
    let card_w = (usable / cols as u16).max(1);
    let rows_vis = (r.height / CARD_H).max(1) as usize;
    app.cols = cols;
    app.rows_visible = rows_vis;
    let n = app.visible.len();
    if n == 0 {
        let msg = Paragraph::new(empty_message(app))
            .style(DIM)
            .centered()
            .wrap(Wrap { trim: true });
        let y = r.y + r.height / 3;
        f.render_widget(
            msg,
            Rect::new(r.x + 2, y, r.width.saturating_sub(4), 3.min(r.height)),
        );
        return;
    }
    if app.sel >= n {
        app.sel = n - 1;
    }
    let total_rows = n.div_ceil(cols);
    let sel_row = app.sel / cols;
    if sel_row < app.scroll {
        app.scroll = sel_row;
    } else if sel_row >= app.scroll + rows_vis {
        app.scroll = sel_row + 1 - rows_vis;
    }
    app.scroll = app.scroll.min(total_rows.saturating_sub(rows_vis));
    let card_h = CARD_H.min(r.height);
    let focused = app.focus == Focus::Grid;
    let mut hits = vec![];
    let end = ((app.scroll + rows_vis) * cols).min(n);
    for pos in app.scroll * cols..end {
        let row = (pos / cols - app.scroll) as u16;
        let col = (pos % cols) as u16;
        let rect = Rect::new(r.x + col * card_w, r.y + row * CARD_H, card_w, card_h);
        let c = &app.cards[app.visible[pos]];
        card(
            f,
            c,
            rect,
            pos == app.sel,
            focused,
            app.snippets.get(&c.id).map(String::as_str),
            &app.home,
        );
        hits.push((rect, pos));
    }
    app.hits.cards = hits;
    if total_rows > rows_vis {
        let mut st = ScrollbarState::new(total_rows - rows_vis + 1).position(app.scroll);
        let sb = Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .begin_symbol(None)
            .end_symbol(None)
            .thumb_style(DIM)
            .track_style(DIM);
        f.render_stateful_widget(sb, r, &mut st);
    }
}

fn place(c: &Card, home: &str, w: usize) -> Line<'static> {
    let tag = c
        .worktree
        .as_ref()
        .map(|t| format!("⎇ {t}"))
        .or_else(|| c.branch.clone());
    let base = if c.worktree.is_some() {
        &c.project_root
    } else {
        &c.root
    };
    let path = if base.is_empty() {
        "unknown folder".to_string()
    } else {
        fmt::shorten_home(base, home)
    };
    let tag = tag.map(|t| fmt::truncate(&t, w / 2));
    let tag_w = tag.as_ref().map(|t| fmt::width(t) + 2).unwrap_or(0);
    let mut spans = vec![Span::styled(
        fmt::truncate_left(&path, w.saturating_sub(tag_w)),
        Style::new().fg(Color::Blue),
    )];
    if let Some(t) = tag {
        spans.push(Span::raw("  "));
        spans.push(Span::styled(t, Style::new().fg(Color::Magenta)));
    }
    Line::from(spans)
}

fn dates(c: &Card, w: usize) -> Line<'static> {
    let started = c.started.map(fmt::when_utc);
    let last = c.last_active.map(fmt::when_utc);
    let mut spans: Vec<Span> = vec![];
    if c.expired {
        spans.push(Span::styled(
            format!("expired · last {}", last.unwrap_or_else(|| "?".into())),
            DIM.add_modifier(Modifier::ITALIC),
        ));
    } else if let Some(r) = &c.running {
        if let Some(s) = started {
            spans.push(Span::styled(format!("{s} → "), DIM));
        }
        spans.push(Span::styled(
            if r.kind == "bg" {
                "● background"
            } else {
                "● running"
            },
            Style::new().fg(Color::Green),
        ));
    } else {
        let text = match (started, last) {
            (Some(s), Some(l)) if s == l => l,
            (Some(s), Some(l)) => format!("{s} → {l}"),
            (s, l) => s.or(l).unwrap_or_default(),
        };
        spans.push(Span::styled(text, DIM));
    }
    if c.unreadable {
        spans.push(Span::styled("  unreadable", Style::new().fg(Color::Red)));
    }
    if let Some(fk) = &c.fork_of {
        let used: usize = spans.iter().map(|s| fmt::width(&s.content)).sum();
        let room = w.saturating_sub(used + 2);
        if room > 6 {
            spans.push(Span::raw("  "));
            spans.push(Span::styled(
                fmt::truncate(&format!("⑂ fork of {fk}"), room),
                Style::new().fg(Color::Yellow),
            ));
        }
    }
    Line::from(spans)
}

fn card(
    f: &mut Frame,
    c: &Card,
    r: Rect,
    selected: bool,
    focused: bool,
    snippet: Option<&str>,
    home: &str,
) {
    let border = match (selected, focused) {
        (true, true) => Style::new().fg(ACCENT).add_modifier(Modifier::BOLD),
        (true, false) => Style::new().fg(Color::Gray),
        _ => DIM,
    };
    let block = Block::bordered()
        .border_type(if selected {
            BorderType::Thick
        } else {
            BorderType::Rounded
        })
        .border_style(border);
    let inner = block.inner(r);
    f.render_widget(block, r);
    let inner = Rect {
        x: inner.x + 1,
        width: inner.width.saturating_sub(2),
        ..inner
    };
    let w = inner.width as usize;
    if w == 0 || inner.height == 0 {
        return;
    }
    let mut lines: Vec<Line> = vec![];
    let mut title = vec![];
    let mut tw = w;
    if c.pinned {
        title.push(Span::styled("★ ", Style::new().fg(Color::Yellow)));
        tw = tw.saturating_sub(2);
    }
    title.push(Span::styled(
        fmt::truncate(&c.title, tw),
        if c.expired { DIM } else { BOLD },
    ));
    lines.push(Line::from(title));
    let (desc, style) = match snippet {
        Some(s) => (format!("⌕ {s}"), Style::new().fg(Color::Yellow)),
        None => (
            c.description.clone(),
            if c.expired { DIM } else { Style::new() },
        ),
    };
    let d = fmt::wrap(&desc, w, 2);
    for i in 0..2 {
        lines.push(Line::styled(d.get(i).cloned().unwrap_or_default(), style));
    }
    lines.push(place(c, home, w));
    lines.push(dates(c, w));
    f.render_widget(Paragraph::new(lines), inner);
}

fn kv(k: &str, v: String) -> Line<'static> {
    Line::from(vec![Span::styled(format!("{k:<12}"), DIM), Span::raw(v)])
}

fn preview(f: &mut Frame, app: &mut App, r: Rect) {
    app.load_preview();
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(DIM)
        .title(Span::styled(" Preview ", DIM));
    let inner = block.inner(r);
    f.render_widget(block, r);
    let inner = Rect {
        x: inner.x + 1,
        width: inner.width.saturating_sub(2),
        ..inner
    };
    app.hits.preview = inner;
    let Some(c) = app.selected().cloned() else {
        f.render_widget(Paragraph::new("Nothing selected").style(DIM), inner);
        return;
    };
    let mut lines: Vec<Line> = vec![
        Line::styled(c.title.clone(), BOLD),
        place(&c, &app.home, inner.width as usize),
        Line::raw(""),
    ];
    if c.worktree.is_some() {
        lines.insert(2, Line::styled(fmt::shorten_home(&c.root, &app.home), DIM));
    }
    lines.push(kv(
        "Started",
        c.started.map(fmt::stamp).unwrap_or_else(|| "?".into()),
    ));
    let last = match (&c.running, c.last_active) {
        (Some(_), _) => "● running now".to_string(),
        (None, Some(t)) => format!("{} ({})", fmt::stamp(t), fmt::when_utc(t)),
        _ => "?".into(),
    };
    lines.push(kv("Last active", last));
    if !c.expired {
        lines.push(kv("Prompts", c.prompt_count.to_string()));
    }
    if !c.folders.is_empty() {
        lines.push(kv(
            "Folders",
            c.folders
                .iter()
                .map(|f| app.lib.path(f))
                .collect::<Vec<_>>()
                .join(", "),
        ));
    }
    if let Some(fk) = &c.fork_of {
        lines.push(kv("Fork of", fk.clone()));
    }
    lines.push(kv("Session", c.id.clone()));
    if c.expired {
        lines.push(Line::raw(""));
        lines.push(Line::styled(
            "Claude's 30-day cleanup deleted this session.",
            Style::new().fg(Color::Yellow),
        ));
        lines.push(Line::styled(
            "It can't be resumed; x removes the card.",
            DIM,
        ));
    }
    let prompts = app.preview_prompts();
    if !prompts.is_empty() {
        lines.push(Line::raw(""));
        lines.push(Line::styled(
            "YOUR PROMPTS · newest first",
            DIM.add_modifier(Modifier::BOLD),
        ));
        for p in prompts.iter().rev() {
            lines.push(Line::raw(""));
            let when =
                p.ts.as_deref()
                    .and_then(fmt::parse_ts)
                    .map(fmt::stamp)
                    .unwrap_or_default();
            lines.push(Line::styled(when, DIM));
            let text = fmt::truncate(&p.text, 1200);
            for l in text.lines().take(12) {
                lines.push(Line::raw(l.to_string()));
            }
            if text.lines().count() > 12 {
                lines.push(Line::styled("…", DIM));
            }
        }
    } else if let Some(lp) = &c.last_prompt {
        lines.push(Line::raw(""));
        lines.push(kv("Last prompt", lp.clone()));
    }
    let max = lines.len().saturating_sub(1) as u16;
    if app.preview_scroll > max {
        app.preview_scroll = max;
    }
    f.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .scroll((app.preview_scroll, 0)),
        inner,
    );
}

fn footer(f: &mut Frame, app: &App, r: Rect) {
    if let Some((msg, at)) = &app.status
        && at.elapsed() < Duration::from_secs(4)
    {
        f.render_widget(
            Paragraph::new(Span::styled(
                format!(" {}", fmt::truncate(msg, r.width as usize - 1)),
                Style::new().fg(Color::Yellow),
            )),
            r,
        );
        return;
    }
    let hints: &[(&str, &str)] = match app.focus {
        Focus::Grid if app.preview => &[
            ("⏎", "resume"),
            ("␣", "close preview"),
            ("J/K", "scroll"),
            ("p", "pin"),
            ("r", "rename"),
            ("g", "folder"),
            ("?", "help"),
        ],
        Focus::Grid => &[
            ("⏎", "resume"),
            ("␣", "preview"),
            ("p", "pin"),
            ("r", "rename"),
            ("g", "folder"),
            ("x", "archive"),
            ("n", "new"),
            ("/", "search"),
            ("H", "hidden"),
            ("?", "help"),
            ("q", "quit"),
        ],
        Focus::Sidebar => &[
            ("↑↓", "choose"),
            ("␣", "fold"),
            ("a", "new folder"),
            ("r", "rename"),
            ("d", "delete"),
            ("J/K", "move"),
            ("⇥", "cards"),
            ("?", "help"),
        ],
        Focus::Search => &[
            ("type", "to filter"),
            ("⏎", "to the cards"),
            ("esc", "clear"),
        ],
    };
    let mut spans = vec![Span::raw(" ")];
    let mut used = 1;
    for (k, label) in hints {
        let piece = fmt::width(k) + 1 + fmt::width(label) + 2;
        if used + piece > r.width as usize {
            break;
        }
        spans.push(Span::styled(
            *k,
            Style::new().fg(ACCENT).add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::styled(format!(" {label}  "), DIM));
        used += piece;
    }
    f.render_widget(Paragraph::new(Line::from(spans)), r);
}

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width.saturating_sub(2)).max(1);
    let h = h.min(area.height.saturating_sub(2)).max(1);
    Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 3,
        w,
        h,
    )
}

fn input_line(input: &str, w: usize) -> Line<'static> {
    Line::from(vec![
        Span::styled("› ", Style::new().fg(ACCENT)),
        Span::raw(fmt::truncate_left(input, w.saturating_sub(4))),
        Span::styled("▏", Style::new().fg(ACCENT)),
    ])
}

fn modal(f: &mut Frame, app: &mut App, area: Rect) {
    let Some(m) = app.modal.clone() else { return };
    let width = if matches!(m, Modal::Help) {
        80u16
    } else {
        64u16
    }
    .min(area.width.saturating_sub(4));
    let iw = width.saturating_sub(4) as usize;
    let title_of = |id: &str| {
        app.cards
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.title.clone())
            .unwrap_or_default()
    };
    let mut list: Option<(Vec<Line>, usize)> = None;
    let (title, mut lines): (String, Vec<Line>) = match &m {
        Modal::Help => (" Keys ".into(), help_lines()),
        Modal::Rename { id, input } => (
            " Rename ".into(),
            vec![
                Line::styled(fmt::truncate(&title_of(id), iw), DIM),
                Line::raw(""),
                input_line(input, iw),
                Line::raw(""),
                Line::styled("⏎ save · empty restores Claude's title · esc cancel", DIM),
            ],
        ),
        Modal::NewFolder { parent, input, .. } => (
            match parent {
                Some(p) => format!(" New folder inside {} ", app.lib.path(p)),
                None => " New folder ".into(),
            },
            vec![
                input_line(input, iw),
                Line::raw(""),
                Line::styled("⏎ create · esc cancel", DIM),
            ],
        ),
        Modal::RenameFolder { input, .. } => (
            " Rename folder ".into(),
            vec![
                input_line(input, iw),
                Line::raw(""),
                Line::styled("⏎ save · esc cancel", DIM),
            ],
        ),
        Modal::DeleteFolder { fid } => (
            " Delete folder ".into(),
            vec![
                Line::raw(format!("Delete “{}”?", app.lib.path(fid))),
                Line::styled("Its sessions stay in All; subfolders move up a level.", DIM),
                Line::raw(""),
                Line::styled("y delete · n keep", DIM),
            ],
        ),
        Modal::RemoveExpired { id } => (
            " Remove card ".into(),
            vec![
                Line::raw(format!(
                    "Remove the expired card “{}”?",
                    fmt::truncate(&title_of(id), iw.saturating_sub(30))
                )),
                Line::raw(""),
                Line::styled("y remove · n keep", DIM),
            ],
        ),
        Modal::RootMissing { root, fallback, .. } => (
            " Folder is gone ".into(),
            vec![
                Line::raw(format!(
                    "{} no longer exists.",
                    fmt::shorten_home(root, &app.home)
                )),
                Line::raw(format!(
                    "Resume from {} instead?",
                    fmt::shorten_home(fallback, &app.home)
                )),
                Line::styled("Claude will work in that folder.", DIM),
                Line::raw(""),
                Line::styled("y resume · n cancel", DIM),
            ],
        ),
        Modal::RecentRoots { roots, cursor } => {
            let items: Vec<Line> = roots
                .iter()
                .map(|r| {
                    Line::raw(fmt::truncate_left(
                        &fmt::shorten_home(r, &app.home),
                        iw.saturating_sub(2),
                    ))
                })
                .collect();
            list = Some((items, *cursor));
            (" New session in… ".into(), vec![])
        }
        Modal::FolderPicker { id, cursor } => {
            let mut items: Vec<Line> = app
                .flat_folders()
                .iter()
                .map(|(fid, depth)| {
                    let on = app.lib.get(id).is_some_and(|e| e.folders.contains(fid));
                    let mark = if on {
                        Span::styled("[x] ", Style::new().fg(Color::Green))
                    } else {
                        Span::styled("[ ] ", DIM)
                    };
                    Line::from(vec![
                        Span::raw("  ".repeat(*depth)),
                        mark,
                        Span::raw(app.lib.folders[fid].name.clone()),
                    ])
                })
                .collect();
            items.push(Line::styled("+ New folder…", Style::new().fg(ACCENT)));
            list = Some((items, *cursor));
            (
                format!(" Folders for “{}” ", fmt::truncate(&title_of(id), 30)),
                vec![],
            )
        }
    };
    let footer_hint = match &m {
        Modal::FolderPicker { .. } => Some("⏎/␣ toggle · n new folder · esc done"),
        Modal::RecentRoots { .. } => Some("⏎ start · esc cancel"),
        _ => None,
    };
    let list_len = list.as_ref().map(|(l, _)| l.len()).unwrap_or(0);
    let max_rows = area.height.saturating_sub(6) as usize;
    let shown = list_len.min(max_rows.max(1));
    let h = (lines.len() + shown + if footer_hint.is_some() { 2 } else { 0 }) as u16 + 2;
    let rect = centered(area, width, h);
    f.render_widget(Clear, rect);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(ACCENT))
        .title(Span::styled(title, BOLD));
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    let inner = Rect {
        x: inner.x + 1,
        width: inner.width.saturating_sub(2),
        ..inner
    };
    let mut hits = vec![];
    if let Some((items, cursor)) = list {
        let start = cursor.saturating_sub(shown.saturating_sub(1));
        for (row, (i, l)) in items
            .into_iter()
            .enumerate()
            .skip(start)
            .take(shown)
            .enumerate()
        {
            let y = inner.y + row as u16;
            if y >= inner.y + inner.height {
                break;
            }
            hits.push((Rect::new(inner.x, y, inner.width, 1), i));
            let l = if i == cursor {
                l.patch_style(Style::new().add_modifier(Modifier::REVERSED))
            } else {
                l
            };
            lines.push(l);
        }
        if let Some(hint) = footer_hint {
            lines.push(Line::raw(""));
            lines.push(Line::styled(hint, DIM));
        }
    }
    f.render_widget(Paragraph::new(lines), inner);
    app.hits.modal = hits;
}

fn help_lines() -> Vec<Line<'static>> {
    let rows: &[(&str, &str)] = &[
        ("CARDS", ""),
        (
            "⏎ / double-click",
            "resume (or switch to the tab it runs in)",
        ),
        ("␣", "preview; J/K or PgUp/PgDn scroll it"),
        ("p  r", "pin · rename (empty restores Claude's title)"),
        ("g  G", "add to folders · remove from this folder"),
        ("x", "archive or restore; on an expired card, remove it"),
        ("n  N", "new session here · in a recent folder"),
        ("", ""),
        ("FIND", ""),
        ("/", "search titles, folders, paths and your prompts"),
        (".", "only sessions from this folder"),
        ("H", "show hidden sessions (claude -p, temp folders)"),
        ("s", "folders include their subfolders' sessions"),
        ("", ""),
        ("SIDEBAR  (⇥ to focus)", ""),
        (
            "a  r  d",
            "add folder (inside the selected one) · rename · delete",
        ),
        ("␣  J/K", "fold · reorder"),
        ("", ""),
        ("q / esc", "quit"),
    ];
    rows.iter()
        .map(|(k, v)| {
            if v.is_empty() {
                Line::styled(k.to_string(), DIM.add_modifier(Modifier::BOLD))
            } else {
                Line::from(vec![
                    Span::styled(format!("{k:<18}"), Style::new().fg(ACCENT)),
                    Span::raw(v.to_string()),
                ])
            }
        })
        .collect()
}

/// Draws one frame off-screen and returns it as text (tests and --snapshot).
pub fn render_to_string(app: &mut App, w: u16, h: u16) -> String {
    let mut t =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, h)).expect("test backend");
    t.draw(|f| draw(f, app)).expect("draw");
    let buf = t.backend().buffer();
    let mut out = String::new();
    for y in 0..h {
        let mut line = String::new();
        for x in 0..w {
            line.push_str(buf[(x, y)].symbol());
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}
