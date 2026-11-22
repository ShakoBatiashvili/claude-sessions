use super::*;

fn parse(s: &str) -> Parsed {
    parse_reader(s.as_bytes()).unwrap()
}

fn user(content: &str, extra: &str) -> String {
    format!(
        r#"{{"type":"user","uuid":"u1","timestamp":"2026-11-20T10:00:00.000Z","cwd":"/Users/me/proj","gitBranch":"main","entrypoint":"cli","isSidechain":false{extra},"message":{{"role":"user","content":{content}}}}}"#
    )
}

#[test]
fn reads_a_plain_prompt_with_its_context() {
    let p = parse(&format!(
        "{}\n",
        user(r#""build me a card grid""#, r#","origin":{"kind":"human"}"#)
    ));
    assert_eq!(
        p.prompts,
        vec![Prompt {
            ts: Some("2026-11-20T10:00:00.000Z".into()),
            text: "build me a card grid".into()
        }]
    );
    assert_eq!(p.cwd.as_deref(), Some("/Users/me/proj"));
    assert_eq!(p.branch.as_deref(), Some("main"));
    assert_eq!(p.entrypoint.as_deref(), Some("cli"));
    assert_eq!(p.first_uuid.as_deref(), Some("u1"));
}

#[test]
fn the_last_title_records_win() {
    let s = r#"{"type":"ai-title","aiTitle":"First guess","sessionId":"s"}
{"type":"custom-title","customTitle":"Mine","sessionId":"s"}
{"type":"ai-title","aiTitle":"Better guess","sessionId":"s"}
{"type":"custom-title","customTitle":"Mine v2","sessionId":"s"}
{"type":"last-prompt","lastPrompt":"latest thing","sessionId":"s"}
"#;
    let p = parse(s);
    assert_eq!(p.ai_title.as_deref(), Some("Better guess"));
    assert_eq!(p.custom_title.as_deref(), Some("Mine v2"));
    assert_eq!(p.last_prompt.as_deref(), Some("latest thing"));
}

#[test]
fn first_and_last_timestamps_come_from_any_record() {
    let s = format!(
        "{}\n{}\n{}\n{}\n",
        r#"{"type":"mode","mode":"normal"}"#,
        user(r#""hi""#, ""),
        r#"{"type":"assistant","timestamp":"2026-11-20T12:30:00.000Z","message":{"content":[]}}"#,
        r#"{"type":"last-prompt","lastPrompt":"hi"}"#
    );
    let p = parse(&s);
    assert_eq!(p.first_ts.as_deref(), Some("2026-11-20T10:00:00.000Z"));
    assert_eq!(p.last_ts.as_deref(), Some("2026-11-20T12:30:00.000Z"));
}

#[test]
fn skips_meta_sidechain_and_tool_result_records() {
    let s = format!(
        "{}\n{}\n{}\n",
        user(r#""skill body""#, r#","isMeta":true"#),
        user(r#""subagent""#, r#","isSidechain":true"#).replace(r#""isSidechain":false,"#, ""),
        user(r#""out""#, r#","toolUseResult":{"stdout":"x"}"#)
    );
    assert!(parse(&s).prompts.is_empty());
}

#[test]
fn skips_prompts_whose_origin_is_not_human() {
    let s = format!(
        "{}\n",
        user(r#""done""#, r#","origin":{"kind":"task-notification"}"#)
    );
    assert!(parse(&s).prompts.is_empty());
}

#[test]
fn skips_injected_wrappers() {
    for w in [
        "<task-notification>x</task-notification>",
        "<local-command-stdout>x</local-command-stdout>",
        "<local-command-caveat>x</local-command-caveat>",
        "<bash-input>ls</bash-input>",
        "<bash-stdout>x</bash-stdout>",
        "<system-reminder>x</system-reminder>",
        "[Request interrupted by user]",
        "Caveat: The messages below were generated",
    ] {
        assert_eq!(clean_prompt(w), None, "{w}");
    }
}

#[test]
fn turns_slash_commands_into_readable_text() {
    let t = "<command-message>grill-me</command-message>\n<command-name>/grill-me</command-name>\n<command-args>plan it</command-args>";
    assert_eq!(clean_prompt(t).as_deref(), Some("/grill-me plan it"));
    let t = "<command-name>/clear</command-name>\n<command-message>clear</command-message>\n<command-args></command-args>";
    assert_eq!(clean_prompt(t).as_deref(), Some("/clear"));
}

#[test]
fn joins_text_blocks_and_skips_tool_result_blocks() {
    let s = format!(
        "{}\n{}\n",
        user(
            r#"[{"type":"text","text":"look at"},{"type":"image","source":{}},{"type":"text","text":"this"}]"#,
            ""
        ),
        user(
            r#"[{"type":"tool_result","tool_use_id":"t","content":"x"}]"#,
            ""
        )
    );
    let p = parse(&s);
    assert_eq!(p.prompts.len(), 1);
    assert_eq!(p.prompts[0].text, "look at\nthis");
}

#[test]
fn ignores_broken_and_unknown_lines() {
    let s = format!(
        "{{not json\n{}\n{}\n",
        r#"{"type":"brand-new-thing","x":1}"#,
        user(r#""still here""#, "")
    );
    let p = parse(&s);
    assert_eq!(p.prompts.len(), 1);
}

#[test]
fn leaves_a_partial_last_line_unconsumed() {
    let first = format!("{}\n", user(r#""one""#, ""));
    let s = format!("{first}{}", user(r#""two""#, ""));
    let p = parse(&s);
    assert_eq!(p.consumed, first.len() as u64);
    assert_eq!(p.prompts.len(), 1);
}

#[test]
fn keeps_the_first_cwd_and_the_latest_branch() {
    let a = user(r#""one""#, "");
    let b = user(r#""two""#, "")
        .replace("/Users/me/proj", "/elsewhere")
        .replace(r#""main""#, r#""feat""#);
    let p = parse(&format!("{a}\n{b}\n"));
    assert_eq!(p.cwd.as_deref(), Some("/Users/me/proj"));
    assert_eq!(p.branch.as_deref(), Some("feat"));
}

#[test]
fn skips_huge_non_prompt_lines_but_keeps_huge_prompts() {
    let big = "x".repeat(400 * 1024);
    let tool = format!(
        r#"{{"type":"assistant","timestamp":"2026-11-21T00:00:00.000Z","message":{{"content":"{big}"}}}}"#
    );
    let prompt = user(&format!("\"{big}\""), "");
    let p = parse(&format!("{tool}\n{prompt}\n"));
    assert_eq!(p.prompts.len(), 1);
    assert_eq!(p.prompts[0].text.len(), big.len());
    assert_eq!(p.consumed as usize, tool.len() + prompt.len() + 2);
}

#[test]
fn tolerates_unexpected_field_types() {
    let s = r#"{"type":"user","timestamp":12,"cwd":null,"gitBranch":false,"isMeta":"no","message":{"content":"odd but fine"}}"#;
    let p = parse(&format!("{s}\n"));
    assert_eq!(p.prompts.len(), 1);
    assert_eq!(p.cwd, None);
    assert_eq!(p.first_ts, None);
}

#[test]
fn skips_compaction_summaries() {
    let flagged = user(
        r#""Summary of earlier work""#,
        r#","isCompactSummary":true"#,
    );
    let unflagged = user(
        r#""This session is being continued from a previous conversation that ran out of context.""#,
        "",
    );
    let p = parse(&format!("{flagged}\n{unflagged}\n"));
    assert!(p.prompts.is_empty(), "{:?}", p.prompts);
}
