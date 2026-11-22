//! Things that reach outside cs: finding a session's terminal tab and
//! bringing it to the front.

use std::process::Command;

/// Only "/dev/" followed by letters and digits. Keeps AppleScript injection out.
pub fn valid_tty(tty: &str) -> bool {
    tty.strip_prefix("/dev/")
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// The controlling terminal of a process, e.g. "/dev/ttys003".
pub fn tty_of(pid: i32) -> Option<String> {
    let out = Command::new("ps")
        .args(["-o", "tty=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    let t = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if t.is_empty() || t.starts_with('?') {
        return None;
    }
    let tty = format!("/dev/{t}");
    valid_tty(&tty).then_some(tty)
}

/// AppleScript that selects the tab whose tty matches (same approach as
/// ClaudeNotify). Returns "found" or "missing" when run.
pub fn focus_script(term_program: &str, tty: &str) -> Option<String> {
    if !valid_tty(tty) {
        return None;
    }
    match term_program {
        "Apple_Terminal" => Some(format!(
            r#"tell application id "com.apple.Terminal"
  repeat with w in windows
    repeat with t in tabs of w
      if tty of t is "{tty}" then
        set miniaturized of w to false
        set selected of t to true
        set index of w to 1
        activate
        return "found"
      end if
    end repeat
  end repeat
end tell
return "missing""#
        )),
        "iTerm.app" => Some(format!(
            r#"tell application id "com.googlecode.iterm2"
  repeat with w in windows
    repeat with t in tabs of w
      repeat with s in sessions of t
        if tty of s is "{tty}" then
          select w
          select t
          select s
          activate
          return "found"
        end if
      end repeat
    end repeat
  end repeat
end tell
return "missing""#
        )),
        _ => None,
    }
}

/// Brings the tab running `pid` to the front.
pub fn focus_pid(pid: i32) -> Result<(), String> {
    let tty = tty_of(pid).ok_or("that session has no terminal (it may run in the background)")?;
    let tp = std::env::var("TERM_PROGRAM").unwrap_or_default();
    let script = focus_script(&tp, &tty).ok_or_else(|| {
        format!("it runs in {tty}; switching tabs only works in Terminal and iTerm2")
    })?;
    let out = Command::new("osascript")
        .args(["-e", &script])
        .output()
        .map_err(|e| e.to_string())?;
    let said = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() && said == "found" {
        Ok(())
    } else if said == "missing" {
        Err(format!("no tab uses {tty}"))
    } else {
        Err(format!(
            "couldn't switch to {tty}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_tty_paths_are_accepted() {
        assert!(valid_tty("/dev/ttys003"));
        assert!(!valid_tty("/dev/ttys003\" & do shell script \"x"));
        assert!(!valid_tty("ttys003"));
        assert!(!valid_tty("/dev/"));
    }

    #[test]
    fn builds_a_terminal_script_that_matches_by_tty() {
        let s = focus_script("Apple_Terminal", "/dev/ttys003").unwrap();
        assert!(s.contains("com.apple.Terminal"));
        assert!(s.contains("tty of t is \"/dev/ttys003\""));
        let s = focus_script("iTerm.app", "/dev/ttys004").unwrap();
        assert!(s.contains("com.googlecode.iterm2"));
        assert!(s.contains("tty of s is \"/dev/ttys004\""));
    }

    #[test]
    fn unknown_terminals_and_bad_ttys_get_no_script() {
        assert!(focus_script("WezTerm", "/dev/ttys003").is_none());
        assert!(focus_script("Apple_Terminal", "/dev/ttys0\"3").is_none());
    }
}
