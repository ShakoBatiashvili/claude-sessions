use chrono::{DateTime, Datelike, Duration, Local, Utc};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub fn shorten_home(path: &str, home: &str) -> String {
    if home.is_empty() {
        return path.to_string();
    }
    if path == home {
        return "~".into();
    }
    match path.strip_prefix(home) {
        Some(rest) if rest.starts_with('/') => format!("~{rest}"),
        _ => path.to_string(),
    }
}

pub fn width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

fn cw(c: char) -> usize {
    c.width().unwrap_or(0)
}

pub fn truncate(s: &str, max: usize) -> String {
    if width(s) <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut w = 0;
    for ch in s.chars() {
        if w + cw(ch) > max - 1 {
            break;
        }
        out.push(ch);
        w += cw(ch);
    }
    out.push('…');
    out
}

pub fn truncate_left(s: &str, max: usize) -> String {
    if width(s) <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut rev = Vec::new();
    let mut w = 0;
    for ch in s.chars().rev() {
        if w + cw(ch) > max - 1 {
            break;
        }
        rev.push(ch);
        w += cw(ch);
    }
    let mut out = String::from("…");
    out.extend(rev.into_iter().rev());
    out
}

fn split_at_width(word: &str, max: usize) -> (String, String) {
    let mut head = String::new();
    let mut w = 0;
    let mut chars = word.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if w + cw(ch) > max && !head.is_empty() {
            break;
        }
        head.push(ch);
        w += cw(ch);
        chars.next();
    }
    (head, chars.collect())
}

/// Word-wraps into at most `lines` lines; the last line holds whatever is left,
/// cut with an ellipsis. Whitespace (including newlines) collapses to one space.
pub fn wrap(s: &str, max: usize, lines: usize) -> Vec<String> {
    let words: Vec<&str> = s.split_whitespace().collect();
    if words.is_empty() || max == 0 || lines == 0 {
        return vec![];
    }
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    let mut pending: Option<String> = None;
    while out.len() + 1 < lines {
        let mut line = String::new();
        let mut lw = 0;
        loop {
            let word = if let Some(p) = pending.take() {
                p
            } else if i < words.len() {
                i += 1;
                words[i - 1].to_string()
            } else {
                break;
            };
            let ww = width(&word);
            let sep = usize::from(!line.is_empty());
            if lw + sep + ww <= max {
                if sep == 1 {
                    line.push(' ');
                }
                line.push_str(&word);
                lw += sep + ww;
            } else if line.is_empty() {
                let (head, tail) = split_at_width(&word, max);
                line = head;
                if !tail.is_empty() {
                    pending = Some(tail);
                }
                break;
            } else {
                pending = Some(word);
                break;
            }
        }
        if line.is_empty() {
            break;
        }
        out.push(line);
        if pending.is_none() && i >= words.len() {
            return out;
        }
    }
    let mut rest: Vec<String> = pending.into_iter().collect();
    rest.extend(words[i..].iter().map(|w| w.to_string()));
    if !rest.is_empty() {
        out.push(truncate(&rest.join(" "), max));
    }
    out
}

pub fn when(ts: DateTime<Local>, now: DateTime<Local>) -> String {
    let d = now.signed_duration_since(ts);
    if d < Duration::minutes(1) {
        return "just now".into();
    }
    if d < Duration::hours(1) {
        return format!("{}m ago", d.num_minutes());
    }
    let days = (now.date_naive() - ts.date_naive()).num_days();
    match days {
        0 => format!("{}h ago", d.num_hours()),
        1 => "yesterday".into(),
        2..=6 => format!("{days}d ago"),
        _ if ts.year() == now.year() => ts.format("%b %-d").to_string(),
        _ => ts.format("%b %-d %Y").to_string(),
    }
}

pub fn when_utc(ts: DateTime<Utc>) -> String {
    when(ts.with_timezone(&Local), Local::now())
}

/// Absolute local time, e.g. "Nov 20 14:03".
pub fn stamp(ts: DateTime<Utc>) -> String {
    let l = ts.with_timezone(&Local);
    if l.year() == Local::now().year() {
        l.format("%b %-d %H:%M").to_string()
    } else {
        l.format("%b %-d %Y %H:%M").to_string()
    }
}

pub fn parse_ts(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

#[cfg(test)]
#[path = "fmt_tests.rs"]
mod tests;
