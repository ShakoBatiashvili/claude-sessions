use super::*;
use crate::model::SessionRow;
use crate::ui::render_to_string;
use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};

const HOME: &str = "/Users/me";

fn tmp_root(name: &str) -> String {
    let d = std::env::temp_dir().join(format!("cs-app-{}-{}", name, std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.to_string_lossy().into_owned()
}

fn row(id: &str, title: &str, cwd: &str, last: &str) -> SessionRow {
    SessionRow {
        id: id.into(),
        ai_title: Some(title.into()),
        cwd: Some(cwd.into()),
        entrypoint: Some("cli".into()),
        branch: Some("main".into()),
        started: Some("2026-11-01T10:00:00Z".into()),
        last_active: Some(last.into()),
        prompt_count: 2,
        first_prompt: Some(format!("first prompt of {title}")),
        ..Default::default()
    }
}

fn setup() -> App {
    let root = tmp_root("root");
    let mut noise = row("n", "Standup recap", "/Users/me", "2026-11-22T09:00:00Z");
    noise.entrypoint = Some("sdk-cli".into());
    let rows = vec![
        row("a", "Card grid launcher", &root, "2026-11-22T12:00:00Z"),
        row(
            "b",
            "WhatsApp duplicate bug",
            "/Users/me/work/sky",
            "2026-11-21T12:00:00Z",
        ),
        row(
            "c",
            "Maps migration",
            "/Users/me/work/sky/.claude-worktrees/maps",
            "2026-11-20T12:00:00Z",
        ),
        noise,
    ];
    let mut app = App::new(HOME.into(), root, Library::default(), None, None);
    app.prompt_store.insert(
        "b".into(),
        vec![
            Prompt {
                ts: Some("2026-11-21T10:00:00Z".into()),
                text: "why are messages sent twice".into(),
            },
            Prompt {
                ts: Some("2026-11-21T11:00:00Z".into()),
                text: "check the RETRY queue please".into(),
            },
        ],
    );
    let mut running = HashMap::new();
    running.insert(
        "b".to_string(),
        Running {
            pid: 999_999,
            kind: "interactive".into(),
        },
    );
    app.running = running;
    app.set_rows(rows);
    screen(&mut app);
    app
}

fn screen(app: &mut App) -> String {
    render_to_string(app, 140, 40)
}

fn press(app: &mut App, code: KeyCode) {
    app.handle(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)));
}

fn ch(app: &mut App, c: char) {
    press(app, KeyCode::Char(c));
}

fn typ(app: &mut App, s: &str) {
    for c in s.chars() {
        ch(app, c);
    }
}

fn sel_id(app: &App) -> String {
    app.selected().map(|c| c.id.clone()).unwrap_or_default()
}

fn click(app: &mut App, x: u16, y: u16) {
    app.handle(Event::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: x,
        row: y,
        modifiers: KeyModifiers::NONE,
    }));
}

#[test]
fn cards_show_title_root_branch_worktree_and_running_badge() {
    let mut app = setup();
    let s = screen(&mut app);
    assert!(s.contains("Card grid launcher"), "{s}");
    assert!(s.contains("WhatsApp duplicate bug"));
    assert!(s.contains("~/work/sky"));
    assert!(s.contains("main"));
    assert!(s.contains("⎇ maps"));
    assert!(s.contains("● running"));
    assert!(!s.contains("Standup recap"), "noise is hidden by default");
}

#[test]
fn sidebar_lists_views_projects_and_a_folder_hint() {
    let mut app = setup();
    let s = screen(&mut app);
    for label in [
        "All",
        "★ Pinned",
        "FOLDERS",
        "g on a card files it",
        "PROJECTS",
        "sky",
        "Archived",
    ] {
        assert!(s.contains(label), "missing {label}\n{s}");
    }
}

#[test]
fn arrows_move_the_selection_and_the_left_edge_reaches_the_sidebar() {
    let mut app = setup();
    assert_eq!(sel_id(&app), "a");
    press(&mut app, KeyCode::Right);
    assert_eq!(sel_id(&app), "b");
    press(&mut app, KeyCode::Left);
    press(&mut app, KeyCode::Left);
    assert_eq!(app.focus, Focus::Sidebar);
}

#[test]
fn pinning_moves_a_card_first_and_shows_a_star() {
    let mut app = setup();
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Right);
    assert_eq!(sel_id(&app), "c");
    ch(&mut app, 'p');
    assert!(app.lib.is_pinned("c"));
    assert_eq!(app.cards[app.visible[0]].id, "c");
    assert_eq!(sel_id(&app), "c", "selection follows the card");
    assert!(screen(&mut app).contains("★ Maps migration"));
}

#[test]
fn search_filters_by_prompt_text_and_shows_the_match() {
    let mut app = setup();
    ch(&mut app, '/');
    typ(&mut app, "retry");
    assert_eq!(app.visible.len(), 1);
    assert_eq!(sel_id(&app), "b");
    let s = screen(&mut app);
    assert!(s.contains("RETRY queue"), "{s}");
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.visible.len(), 3);
}

#[test]
fn the_folder_picker_creates_a_folder_and_files_the_card() {
    let mut app = setup();
    ch(&mut app, 'g');
    assert!(matches!(app.modal, Some(Modal::FolderPicker { .. })));
    press(&mut app, KeyCode::Enter); // only entry: "+ New folder…"
    typ(&mut app, "Launchers");
    press(&mut app, KeyCode::Enter);
    let fid = app.lib.folders.keys().next().unwrap().clone();
    assert_eq!(app.lib.sessions["a"].folders, vec![fid.clone()]);
    press(&mut app, KeyCode::Esc);
    assert!(app.modal.is_none());
    app.set_view(View::Folder(fid));
    assert_eq!(app.visible.len(), 1);
    assert!(screen(&mut app).contains("Launchers"));
}

#[test]
fn archiving_hides_a_card_until_the_archived_view() {
    let mut app = setup();
    ch(&mut app, 'x');
    assert!(app.lib.sessions["a"].archived);
    assert!(!app.visible.iter().any(|&i| app.cards[i].id == "a"));
    app.set_view(View::Archived);
    assert_eq!(sel_id(&app), "a");
    ch(&mut app, 'x');
    assert!(!app.lib.get("a").is_some_and(|e| e.archived));
}

#[test]
fn enter_resumes_in_the_sessions_own_folder() {
    let mut app = setup();
    press(&mut app, KeyCode::Enter);
    match &app.outcome {
        Some(Outcome::Launch(Launch::Resume { dir, id, .. })) => {
            assert_eq!(id, "a");
            assert_eq!(dir, &app.cards.iter().find(|c| c.id == "a").unwrap().root);
        }
        o => panic!("{o:?}"),
    }
}

#[test]
fn a_missing_folder_asks_before_falling_back() {
    let mut app = setup();
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Right);
    assert_eq!(sel_id(&app), "c");
    press(&mut app, KeyCode::Enter);
    assert!(matches!(app.modal, Some(Modal::RootMissing { .. })));
    assert!(screen(&mut app).contains("no longer exists"));
    ch(&mut app, 'y');
    assert_eq!(
        app.outcome,
        Some(Outcome::Launch(Launch::Resume {
            dir: HOME.into(),
            id: "c".into(),
            title: "Maps migration".into()
        }))
    );
}

#[test]
fn expired_cards_show_but_cannot_be_resumed() {
    let mut app = setup();
    app.lib.toggle_pin("gone");
    app.lib.sessions.get_mut("gone").unwrap().snapshot = Some(crate::library::Snapshot {
        title: "Deleted work".into(),
        root: "/Users/me/x".into(),
        last_active: Some("2026-10-01T00:00:00Z".into()),
        ..Default::default()
    });
    app.rebuild();
    assert_eq!(
        app.cards[app.visible[0]].id, "gone",
        "pinned cards come first"
    );
    press(&mut app, KeyCode::Home);
    assert_eq!(sel_id(&app), "gone");
    let s = screen(&mut app);
    assert!(s.contains("Deleted work") && s.contains("expired"), "{s}");
    press(&mut app, KeyCode::Enter);
    assert!(app.outcome.is_none());
    assert!(app.status.as_ref().unwrap().0.contains("can't be resumed"));
    ch(&mut app, 'x');
    ch(&mut app, 'y');
    assert!(app.lib.get("gone").is_none());
}

#[test]
fn n_starts_a_new_session_here_and_capital_n_offers_recent_folders() {
    let mut app = setup();
    ch(&mut app, 'N');
    let Some(Modal::RecentRoots { roots, .. }) = &app.modal else {
        panic!()
    };
    assert_eq!(
        roots,
        &vec![app.cwd.clone()],
        "only existing folders are offered"
    );
    press(&mut app, KeyCode::Esc);
    ch(&mut app, 'n');
    assert_eq!(
        app.outcome,
        Some(Outcome::Launch(Launch::New {
            dir: app.cwd.clone()
        }))
    );
}

#[test]
fn capital_h_shows_hidden_sessions() {
    let mut app = setup();
    ch(&mut app, 'H');
    assert!(screen(&mut app).contains("Standup recap"));
    ch(&mut app, 'H');
    assert!(!screen(&mut app).contains("Standup recap"));
}

#[test]
fn renaming_changes_the_title_and_blank_restores_it() {
    let mut app = setup();
    ch(&mut app, 'r');
    press(&mut app, KeyCode::Char('u'));
    app.handle(Event::Key(KeyEvent::new(
        KeyCode::Char('u'),
        KeyModifiers::CONTROL,
    )));
    typ(&mut app, "cs launcher");
    press(&mut app, KeyCode::Enter);
    assert!(screen(&mut app).contains("cs launcher"));
    ch(&mut app, 'r');
    app.handle(Event::Key(KeyEvent::new(
        KeyCode::Char('u'),
        KeyModifiers::CONTROL,
    )));
    press(&mut app, KeyCode::Enter);
    assert!(screen(&mut app).contains("Card grid launcher"));
    assert!(app.lib.get("a").is_none(), "nothing left to remember");
}

#[test]
fn small_windows_do_not_panic() {
    let mut app = setup();
    for (w, h) in [(60, 20), (34, 9), (20, 6), (10, 3), (200, 60)] {
        render_to_string(&mut app, w, h);
    }
    app.preview = true;
    for (w, h) in [(60, 20), (34, 9), (200, 60)] {
        render_to_string(&mut app, w, h);
    }
}

#[test]
fn a_click_selects_and_a_double_click_resumes() {
    let mut app = setup();
    let (r, i) = app
        .hits
        .cards
        .iter()
        .find(|(_, i)| *i == 1)
        .copied()
        .unwrap();
    click(&mut app, r.x + 2, r.y + 2);
    assert_eq!(app.sel, i);
    let (r, _) = app.hits.cards[0];
    click(&mut app, r.x + 2, r.y + 2);
    click(&mut app, r.x + 2, r.y + 2);
    assert!(matches!(
        app.outcome,
        Some(Outcome::Launch(Launch::Resume { .. }))
    ));
}

#[test]
fn sidebar_keys_add_and_delete_folders() {
    let mut app = setup();
    press(&mut app, KeyCode::Tab);
    assert_eq!(app.focus, Focus::Sidebar);
    ch(&mut app, 'a');
    typ(&mut app, "Work");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.lib.folders.len(), 1);
    let s = screen(&mut app);
    assert!(s.contains("Work"));
    let pos = app
        .side
        .iter()
        .position(|i| matches!(&i.kind, SideKind::View(View::Folder(_))))
        .unwrap();
    app.side_sel = pos;
    ch(&mut app, 'd');
    ch(&mut app, 'y');
    assert!(app.lib.folders.is_empty());
}

#[test]
fn the_preview_lists_your_prompts_newest_first() {
    let mut app = setup();
    press(&mut app, KeyCode::Right);
    ch(&mut app, ' ');
    let s = screen(&mut app);
    let newer = s.find("check the RETRY queue").expect(&s);
    let older = s.find("why are messages sent twice").expect(&s);
    assert!(newer < older);
    assert!(s.contains("YOUR PROMPTS"));
}

#[test]
fn projects_with_the_same_name_are_told_apart_by_their_parent() {
    let rows = vec![
        row("a", "One", "/Users/me/blender", "2026-11-22T12:00:00Z"),
        row(
            "b",
            "Two",
            "/Users/me/Documents/home-design/blender",
            "2026-11-21T12:00:00Z",
        ),
    ];
    let mut app = App::new(HOME.into(), HOME.into(), Library::default(), None, None);
    app.set_rows(rows);
    let labels: Vec<String> = app
        .side
        .iter()
        .filter(|i| matches!(i.kind, SideKind::View(View::Project(_))))
        .map(|i| i.label.clone())
        .collect();
    assert_eq!(labels, vec!["blender (~)", "blender (home-design)"]);
}

#[test]
fn long_duplicate_project_names_keep_the_part_that_tells_them_apart() {
    let rows = vec![
        row(
            "a",
            "One",
            "/Users/me/excity-91m2-blender",
            "2026-11-22T12:00:00Z",
        ),
        row(
            "b",
            "Two",
            "/Users/me/Documents/home-design/excity-91m2-blender",
            "2026-11-21T12:00:00Z",
        ),
    ];
    let mut app = App::new(HOME.into(), HOME.into(), Library::default(), None, None);
    app.set_rows(rows);
    let s = render_to_string(&mut app, 120, 30);
    assert!(s.contains("(home-design)"), "{s}");
    assert!(s.contains("(~)"), "{s}");
}

#[test]
fn the_help_fits_its_text() {
    let mut app = setup();
    ch(&mut app, '?');
    let s = render_to_string(&mut app, 120, 34);
    assert!(
        s.contains("pin · rename (empty restores Claude's title)"),
        "{s}"
    );
}

#[test]
fn search_puts_title_matches_first_and_selects_the_top_result() {
    let mut app = setup();
    // "a" is the newest card and is selected; its prompt mentions "whatsapp", but "b" has it in the title
    app.prompt_store.insert(
        "a".into(),
        vec![Prompt {
            ts: None,
            text: "like the whatsapp flow".into(),
        }],
    );
    app.set_rows(app.rows.clone());
    assert_eq!(sel_id(&app), "a");
    ch(&mut app, '/');
    typ(&mut app, "whatsapp");
    assert_eq!(app.cards[app.visible[0]].id, "b");
    assert_eq!(sel_id(&app), "b");
}

#[test]
fn cards_are_at_least_68_columns_wide() {
    let mut app = setup();
    render_to_string(&mut app, 300, 40);
    // grid = 300 - 28 sidebar - 1 scrollbar = 271 columns → 3 cards, not 7
    assert_eq!(app.cols, 3);
    assert!(app.hits.cards.iter().all(|(r, _)| r.width >= 68));
}
