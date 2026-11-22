use super::*;
use std::path::PathBuf;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("cs-lib-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn snap(t: &str) -> Snapshot {
    Snapshot {
        title: t.into(),
        ..Default::default()
    }
}

#[test]
fn a_missing_file_loads_an_empty_library() {
    let l = Library::load(&tmp("missing").join("library.json")).unwrap();
    assert_eq!(l.version, 1);
    assert!(l.folders.is_empty() && l.sessions.is_empty());
}

#[test]
fn invalid_json_is_an_error_and_the_file_is_left_alone() {
    let p = tmp("invalid").join("library.json");
    std::fs::write(&p, "{nope").unwrap();
    assert!(Library::load(&p).is_err());
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "{nope");
}

#[test]
fn save_then_load_round_trips_without_leftovers() {
    let dir = tmp("roundtrip");
    let p = dir.join("nested/library.json");
    let mut l = Library::default();
    l.toggle_pin("s1");
    let f = l.create_folder("Work", None);
    l.add_to_folder("s1", &f);
    l.save(&p).unwrap();
    let l2 = Library::load(&p).unwrap();
    assert!(l2.is_pinned("s1"));
    assert_eq!(l2.sessions["s1"].folders, vec![f]);
    assert_eq!(std::fs::read_dir(p.parent().unwrap()).unwrap().count(), 1);
}

#[test]
fn renaming_to_blank_restores_the_default_title() {
    let mut l = Library::default();
    l.set_title("s1", Some("Mine"));
    assert_eq!(l.title("s1"), Some("Mine"));
    l.set_title("s1", Some("   "));
    assert_eq!(l.title("s1"), None);
}

#[test]
fn folders_nest_and_report_descendants_and_paths() {
    let mut l = Library::default();
    let a = l.create_folder("Work", None);
    let b = l.create_folder("Skygroup", Some(&a));
    let c = l.create_folder("Maps", Some(&b));
    assert_eq!(l.children(None), vec![a.clone()]);
    assert_eq!(
        l.descendants(&a),
        [b.clone(), c.clone()].into_iter().collect()
    );
    assert_eq!(l.path(&c), "Work › Skygroup › Maps");
}

#[test]
fn deleting_a_folder_moves_children_up_and_keeps_sessions() {
    let mut l = Library::default();
    let a = l.create_folder("Work", None);
    let b = l.create_folder("Skygroup", Some(&a));
    l.add_to_folder("s1", &a);
    l.add_to_folder("s1", &b);
    l.delete_folder(&a);
    assert!(!l.folders.contains_key(&a));
    assert_eq!(l.folders[&b].parent, None);
    assert_eq!(l.sessions["s1"].folders, vec![b]);
}

#[test]
fn moving_a_folder_swaps_it_with_its_sibling() {
    let mut l = Library::default();
    let a = l.create_folder("A", None);
    let b = l.create_folder("B", None);
    assert_eq!(l.children(None), vec![a.clone(), b.clone()]);
    l.move_folder(&b, Dir::Up);
    assert_eq!(l.children(None), vec![b.clone(), a.clone()]);
    l.move_folder(&b, Dir::Up);
    assert_eq!(l.children(None), vec![b, a]);
}

#[test]
fn toggling_folder_membership() {
    let mut l = Library::default();
    let a = l.create_folder("A", None);
    assert!(l.toggle_folder("s1", &a));
    assert!(!l.toggle_folder("s1", &a));
    assert!(l.sessions["s1"].folders.is_empty());
}

#[test]
fn prune_drops_entries_with_nothing_left() {
    let mut l = Library::default();
    l.toggle_pin("s1");
    l.toggle_pin("s1");
    l.toggle_archive("s2");
    l.prune();
    assert!(!l.sessions.contains_key("s1"));
    assert!(l.sessions.contains_key("s2"));
}

#[test]
fn only_pinned_or_filed_sessions_keep_snapshots() {
    let mut l = Library::default();
    l.toggle_pin("s1");
    l.set_title("s2", Some("x"));
    assert!(l.refresh_snapshot("s1", snap("one")));
    assert!(!l.refresh_snapshot("s1", snap("one")));
    assert!(!l.refresh_snapshot("s2", snap("two")));
    assert_eq!(l.sessions["s1"].snapshot, Some(snap("one")));
    assert_eq!(l.sessions["s2"].snapshot, None);
}

#[test]
fn folder_ids_are_unique() {
    let mut l = Library::default();
    let ids: HashSet<String> = (0..200)
        .map(|i| l.create_folder(&format!("f{i}"), None))
        .collect();
    assert_eq!(ids.len(), 200);
}
