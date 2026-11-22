use super::*;
use crate::library::{Library, Snapshot};

const HOME: &str = "/Users/me";

fn row(id: &str) -> SessionRow {
    SessionRow {
        id: id.into(),
        cwd: Some("/Users/me/proj".into()),
        entrypoint: Some("cli".into()),
        started: Some("2026-11-20T10:00:00Z".into()),
        last_active: Some("2026-11-20T11:00:00Z".into()),
        prompt_count: 3,
        first_prompt: Some("first   prompt\ntext".into()),
        ..Default::default()
    }
}

fn cards(rows: &[SessionRow], lib: &Library) -> Vec<Card> {
    build_cards(rows, lib, &HashMap::new(), HOME)
}

fn card<'a>(cs: &'a [Card], id: &str) -> &'a Card {
    cs.iter().find(|c| c.id == id).unwrap()
}

#[test]
fn title_prefers_cs_rename_then_claude_names_then_first_prompt() {
    let mut lib = Library::default();
    let mut a = row("a");
    a.custom_title = Some("Claude name".into());
    a.ai_title = Some("Auto".into());
    let mut b = row("b");
    b.ai_title = Some("Auto".into());
    let c = row("c");
    let mut d = row("d");
    d.first_prompt = None;
    let mut e = row("e");
    e.custom_title = Some("Claude name".into());
    lib.set_title("e", Some("Mine"));
    let cs = cards(&[a, b, c, d, e], &lib);
    assert_eq!(card(&cs, "a").title, "Claude name");
    assert_eq!(card(&cs, "b").title, "Auto");
    assert_eq!(card(&cs, "c").title, "first prompt text");
    assert_eq!(card(&cs, "d").title, "Untitled");
    assert_eq!(card(&cs, "e").title, "Mine");
    assert_eq!(card(&cs, "c").description, "first prompt text");
}

#[test]
fn noise_rules() {
    assert!(is_noise(Some("sdk-cli"), "/Users/me/x", 3, HOME));
    assert!(is_noise(Some("claude-desktop"), "/Users/me/x", 3, HOME));
    assert!(is_noise(Some("cli"), "/private/tmp/x", 3, HOME));
    assert!(is_noise(Some("cli"), "/tmp", 3, HOME));
    assert!(is_noise(
        Some("cli"),
        "/Users/me/Library/Application Support/Claude/scratch",
        3,
        HOME
    ));
    assert!(is_noise(Some("cli"), "/Users/me/x", 0, HOME));
    assert!(!is_noise(Some("cli"), "/Users/me/x", 1, HOME));
    assert!(!is_noise(None, "/Users/me/tmpstuff", 1, HOME));
}

#[test]
fn worktree_roots_get_a_tag_and_their_parent_project() {
    assert_eq!(
        worktree_of("/r/repo/.claude-worktrees/maps"),
        Some(("/r/repo".into(), "maps".into()))
    );
    assert_eq!(
        worktree_of("/r/repo/.claude/worktrees/x/sub"),
        Some(("/r/repo".into(), "x".into()))
    );
    assert_eq!(worktree_of("/r/repo"), None);
    let mut r = row("w");
    r.cwd = Some("/r/repo/.claude-worktrees/maps".into());
    let cs = cards(&[r], &Library::default());
    assert_eq!(cs[0].worktree.as_deref(), Some("maps"));
    assert_eq!(cs[0].project_root, "/r/repo");
    assert_eq!(cs[0].root, "/r/repo/.claude-worktrees/maps");
}

#[test]
fn a_head_branch_is_hidden() {
    let mut a = row("a");
    a.branch = Some("HEAD".into());
    let mut b = row("b");
    b.branch = Some("main".into());
    let cs = cards(&[a, b], &Library::default());
    assert_eq!(card(&cs, "a").branch, None);
    assert_eq!(card(&cs, "b").branch.as_deref(), Some("main"));
}

#[test]
fn forks_point_to_the_earliest_session_with_the_same_first_message() {
    let mut a = row("a");
    a.first_uuid = Some("u".into());
    a.created = 1;
    a.ai_title = Some("Original".into());
    let mut b = row("b");
    b.first_uuid = Some("u".into());
    b.created = 2;
    let cs = cards(&[b, a], &Library::default());
    assert_eq!(card(&cs, "b").fork_of.as_deref(), Some("Original"));
    assert_eq!(card(&cs, "a").fork_of, None);
}

#[test]
fn deleted_sessions_that_were_kept_become_expired_cards() {
    let mut lib = Library::default();
    lib.toggle_pin("gone");
    lib.refresh_snapshot(
        "gone",
        Snapshot {
            title: "Old work".into(),
            root: "/Users/me/old".into(),
            ..Default::default()
        },
    );
    lib.set_title("gone2", Some("renamed only"));
    let cs = cards(&[row("a")], &lib);
    assert_eq!(cs.len(), 2);
    let g = card(&cs, "gone");
    assert!(g.expired && g.pinned);
    assert_eq!(g.title, "Old work");
    assert_eq!(g.root, "/Users/me/old");
}

#[test]
fn running_sessions_get_their_badge() {
    let mut running = HashMap::new();
    running.insert(
        "a".to_string(),
        Running {
            pid: 42,
            kind: "interactive".into(),
        },
    );
    let cs = build_cards(&[row("a"), row("b")], &Library::default(), &running, HOME);
    assert_eq!(card(&cs, "a").running.as_ref().map(|r| r.pid), Some(42));
    assert!(card(&cs, "b").running.is_none());
}

fn visible_ids(cs: &[Card], f: &Filter) -> Vec<String> {
    let mut v: Vec<String> = cs
        .iter()
        .filter(|c| is_visible(c, f))
        .map(|c| c.id.clone())
        .collect();
    v.sort();
    v
}

#[test]
fn visibility_follows_the_selected_view() {
    let mut lib = Library::default();
    let work = lib.create_folder("Work", None);
    let sky = lib.create_folder("Sky", Some(&work));
    lib.toggle_pin("p");
    lib.toggle_archive("arch");
    lib.add_to_folder("inwork", &work);
    lib.add_to_folder("insky", &sky);
    let mut wt = row("wt");
    wt.cwd = Some("/Users/me/proj/.claude-worktrees/maps".into());
    let mut other = row("other");
    other.cwd = Some("/Users/me/other".into());
    let rows = [
        row("p"),
        row("arch"),
        row("inwork"),
        row("insky"),
        wt,
        other,
    ];
    let cs = cards(&rows, &lib);
    let all = View::All;
    assert_eq!(
        visible_ids(&cs, &Filter::new(&all, false, None, false, &lib)),
        vec!["insky", "inwork", "other", "p", "wt"]
    );
    let v = View::Archived;
    assert_eq!(
        visible_ids(&cs, &Filter::new(&v, false, None, false, &lib)),
        vec!["arch"]
    );
    let v = View::Pinned;
    assert_eq!(
        visible_ids(&cs, &Filter::new(&v, false, None, false, &lib)),
        vec!["p"]
    );
    let v = View::Folder(work.clone());
    assert_eq!(
        visible_ids(&cs, &Filter::new(&v, false, None, false, &lib)),
        vec!["inwork"]
    );
    assert_eq!(
        visible_ids(&cs, &Filter::new(&v, false, None, true, &lib)),
        vec!["insky", "inwork"]
    );
    let v = View::Project("/Users/me/proj".into());
    assert_eq!(
        visible_ids(&cs, &Filter::new(&v, false, None, false, &lib)),
        vec!["insky", "inwork", "p", "wt"]
    );
    let v = View::Project("/Users/me/proj/.claude-worktrees/maps".into());
    assert_eq!(
        visible_ids(&cs, &Filter::new(&v, false, None, false, &lib)),
        vec!["wt"]
    );
}

#[test]
fn noise_is_hidden_unless_toggled_or_organized() {
    let mut lib = Library::default();
    let mut n1 = row("n1");
    n1.entrypoint = Some("sdk-cli".into());
    let mut n2 = row("n2");
    n2.entrypoint = Some("sdk-cli".into());
    lib.toggle_pin("n2");
    let cs = cards(&[n1, n2, row("a")], &lib);
    let all = View::All;
    assert_eq!(
        visible_ids(&cs, &Filter::new(&all, false, None, false, &lib)),
        vec!["a", "n2"]
    );
    assert_eq!(
        visible_ids(&cs, &Filter::new(&all, true, None, false, &lib)),
        vec!["a", "n1", "n2"]
    );
}

#[test]
fn the_current_folder_filter_matches_root_or_parent_repo() {
    let mut wt = row("wt");
    wt.cwd = Some("/Users/me/proj/.claude-worktrees/maps".into());
    let mut other = row("other");
    other.cwd = Some("/Users/me/other".into());
    let lib = Library::default();
    let cs = cards(&[row("a"), wt, other], &lib);
    let all = View::All;
    assert_eq!(
        visible_ids(
            &cs,
            &Filter::new(&all, false, Some("/Users/me/proj"), false, &lib)
        ),
        vec!["a", "wt"]
    );
}

#[test]
fn sorting_puts_pins_first_then_most_recent() {
    let mut lib = Library::default();
    let mut old = row("old");
    old.last_active = Some("2026-11-01T00:00:00Z".into());
    let mut new = row("new");
    new.last_active = Some("2026-11-21T00:00:00Z".into());
    let mut pinned_old = row("pinned_old");
    pinned_old.last_active = Some("2026-10-01T00:00:00Z".into());
    lib.toggle_pin("pinned_old");
    let cs = cards(&[old, new, pinned_old], &lib);
    let mut idx: Vec<usize> = (0..cs.len()).collect();
    sort_cards(&cs, &mut idx);
    let ids: Vec<&str> = idx.iter().map(|&i| cs[i].id.as_str()).collect();
    assert_eq!(ids, vec!["pinned_old", "new", "old"]);
}

#[test]
fn search_needs_every_term_somewhere_and_reports_prompt_snippets() {
    let mut r = row("a");
    r.ai_title = Some("Card UI".into());
    let cs = cards(&[r], &Library::default());
    let prompts = vec![
        PromptText::new("make the GRID responsive please"),
        PromptText::new("other"),
    ];
    assert_eq!(search(&cs[0], &prompts, "", "card"), Some(None));
    let hit = search(&cs[0], &prompts, "", "card grid").unwrap().unwrap();
    assert!(hit.contains("GRID responsive"), "{hit}");
    assert_eq!(search(&cs[0], &prompts, "", "card nothere"), None);
    assert_eq!(search(&cs[0], &prompts, "Work › Sky", "sky"), Some(None));
    assert_eq!(search(&cs[0], &prompts, "", "  "), Some(None));
}

#[test]
fn snapshots_capture_what_an_expired_card_needs() {
    let mut r = row("a");
    r.ai_title = Some("T".into());
    r.branch = Some("main".into());
    let cs = cards(&[r], &Library::default());
    let s = snapshot_of(&cs[0]);
    assert_eq!(s.title, "T");
    assert_eq!(s.root, "/Users/me/proj");
    assert_eq!(s.branch.as_deref(), Some("main"));
    assert_eq!(s.last_active.as_deref(), Some("2026-11-20T11:00:00+00:00"));
}

#[test]
fn search_snippets_start_at_a_word() {
    let cs = cards(&[row("a")], &Library::default());
    let prompts = vec![PromptText::new(
        "averyveryverylongwordwithoutanybreaksinit alpha duplicates",
    )];
    let hit = search(&cs[0], &prompts, "", "duplicates").unwrap().unwrap();
    assert_eq!(hit, "…alpha duplicates");
}

#[test]
fn search_relevance_prefers_title_matches() {
    let mut a = row("a");
    a.ai_title = Some("Facebook reel app GitHub repo".into());
    let mut b = row("b");
    b.ai_title = Some("Instagram Reels rewind".into());
    b.first_prompt = Some("just like facebook does".into());
    let cs = cards(&[a, b], &Library::default());
    assert!(relevance(&cs[0], "facebook reel") > relevance(&cs[1], "facebook reel"));
    assert_eq!(relevance(&cs[0], ""), 0);
}
