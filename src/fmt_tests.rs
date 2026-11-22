use super::*;
use chrono::{Duration, TimeZone};

#[test]
fn shortens_the_home_prefix_only_on_a_path_boundary() {
    assert_eq!(shorten_home("/Users/me", "/Users/me"), "~");
    assert_eq!(
        shorten_home("/Users/me/Documents/x", "/Users/me"),
        "~/Documents/x"
    );
    assert_eq!(shorten_home("/Users/meow/x", "/Users/me"), "/Users/meow/x");
    assert_eq!(shorten_home("/tmp", "/Users/me"), "/tmp");
}

#[test]
fn truncates_by_display_width() {
    assert_eq!(truncate("hello world", 20), "hello world");
    assert_eq!(truncate("hello world", 8), "hello w…");
    assert_eq!(truncate("ქართული", 4), "ქარ…");
    assert_eq!(truncate("日本語テキスト", 5), "日本…");
    assert_eq!(truncate("abc", 0), "");
}

#[test]
fn truncates_from_the_left() {
    assert_eq!(truncate_left("abcdefghij", 5), "…ghij");
    assert_eq!(truncate_left("abc", 5), "abc");
}

#[test]
fn wraps_words_and_fills_the_last_line() {
    assert_eq!(
        wrap("one two three four", 9, 2),
        vec!["one two", "three fo…"]
    );
    assert_eq!(wrap("a\n\n  b   c", 20, 2), vec!["a b c"]);
    assert_eq!(wrap("", 10, 2), Vec::<String>::new());
    assert_eq!(
        wrap("supercalifragilistic word", 8, 3),
        vec!["supercal", "ifragili", "stic wo…"]
    );
    assert_eq!(wrap("one two", 20, 1), vec!["one two"]);
}

#[test]
fn describes_times_relative_to_now() {
    let now = Local.with_ymd_and_hms(2026, 11, 22, 15, 0, 0).unwrap();
    assert_eq!(when(now - Duration::seconds(30), now), "just now");
    assert_eq!(when(now - Duration::minutes(5), now), "5m ago");
    assert_eq!(when(now - Duration::hours(3), now), "3h ago");
    assert_eq!(
        when(Local.with_ymd_and_hms(2026, 11, 21, 23, 0, 0).unwrap(), now),
        "yesterday"
    );
    assert_eq!(
        when(Local.with_ymd_and_hms(2026, 11, 19, 10, 0, 0).unwrap(), now),
        "3d ago"
    );
    assert_eq!(
        when(Local.with_ymd_and_hms(2026, 11, 3, 10, 0, 0).unwrap(), now),
        "Nov 3"
    );
    assert_eq!(
        when(Local.with_ymd_and_hms(2025, 12, 30, 10, 0, 0).unwrap(), now),
        "Dec 30 2025"
    );
}

#[test]
fn parses_claude_timestamps() {
    let t = parse_ts("2026-11-20T10:00:00.000Z").unwrap();
    assert_eq!(t.to_rfc3339(), "2026-11-20T10:00:00+00:00");
    assert!(parse_ts("yesterday").is_none());
}
