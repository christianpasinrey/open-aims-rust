//! Task 5.2: the pure core of the Telegram feed against what PHP answers for the same inputs
//! (`tests/fixtures/php/telegram-format.json`, written by
//! `tools/reference/sections/p5-2-telegram-format.php`), plus PHP's own unit cases
//! (`tests/Unit/Telegram/TelegramBatchMessageTest.php`, `tests/Feature/Telegram/WorkspaceTelegramTest.php`
//! and the decisions of `IssueMentionResolverTest.php`).

mod support;

use app::modules::telegram::batch_message::{self, Block, LIMIT};
use app::modules::telegram::chat::chat_id;
use app::modules::telegram::format::{self, IssueRef, ProjectRef};
use app::modules::telegram::mentions;
use app::modules::telegram::php_text;
use serde_json::{Value, json};

fn fixture() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/php/telegram-format.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("the fixture")).expect("json")
}

fn cases<'a>(fixture: &'a Value, key: &str) -> &'a Vec<Value> {
    let cases = fixture[key].as_array().expect(key);
    assert!(!cases.is_empty(), "{key} has no case");
    cases
}

/// PHP's `$activity->payload ?? []`: the dump writes an empty PHP array as `[]`.
fn payload(case: &Value) -> Option<&Value> {
    Some(&case["payload"]).filter(|payload| !payload.is_null())
}

#[test]
fn issue_activities_read_like_phps() {
    let fixture = fixture();
    let mut worded = 0;
    for case in cases(&fixture, "issue_activities") {
        let issue = IssueRef {
            identifier: case["identifier"].as_str().unwrap(),
            title: case["title"].as_str().unwrap(),
            url: case["url"].as_str().unwrap(),
        };
        let kind = case["kind"].as_str().unwrap();
        let got = format::issue_activity(kind, payload(case), issue, case["actor"].as_str());
        assert_eq!(
            got,
            case["output"].as_str().map(support::normalize::in_our_words),
            "{kind} {}",
            case["payload"]
        );
        worded += usize::from(got.is_some());
    }
    assert!(worded >= 40, "{worded} worded cases");
}

#[test]
fn project_activities_read_like_phps() {
    let fixture = fixture();
    let mut worded = 0;
    for case in cases(&fixture, "project_activities") {
        let project = ProjectRef {
            name: case["name"].as_str().unwrap(),
            url: case["url"].as_str().unwrap(),
        };
        let kind = case["kind"].as_str().unwrap();
        let got = format::project_activity(kind, payload(case), project, case["actor"].as_str());
        assert_eq!(got.as_deref(), case["output"].as_str(), "{kind} {}", case["payload"]);
        worded += usize::from(got.is_some());
    }
    assert!(worded >= 28, "{worded} worded cases");
}

#[test]
fn comments_read_like_phps() {
    let fixture = fixture();
    for case in cases(&fixture, "comments") {
        let body = case["body"].as_str().unwrap();
        let stripped = php_text::strip_tags(body);
        assert_eq!(stripped, case["stripped"].as_str().unwrap(), "strip_tags of {body:?}");
        assert_eq!(
            php_text::str_limit(php_text::trim(&stripped), 280),
            case["excerpt"].as_str().unwrap(),
            "Str::limit of {body:?}"
        );
        let issue = IssueRef {
            identifier: case["identifier"].as_str().unwrap(),
            title: case["title"].as_str().unwrap(),
            url: case["url"].as_str().unwrap(),
        };
        let got = format::comment(
            body,
            case["is_reply"].as_bool().unwrap(),
            issue,
            case["author"].as_str(),
        );
        assert_eq!(
            got,
            support::normalize::in_our_words(case["output"].as_str().unwrap()),
            "{body:?}"
        );
    }
}

#[test]
fn batches_are_packed_like_phps() {
    let fixture = fixture();
    let mut split = 0;
    for case in cases(&fixture, "batches") {
        let events: Vec<Block> = case["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|event| Block {
                html: event["html"].as_str().unwrap().to_owned(),
                mention: event["mention"].as_str().map(str::to_owned),
            })
            .collect();
        let got = batch_message::build(&events, case["workspace"].as_str());
        let expected: Vec<&str> = case["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|message| message.as_str().unwrap())
            .collect();
        assert_eq!(got, expected, "{} events", events.len());
        split += usize::from(got.len() > 1);
    }
    assert!(split >= 4, "{split} cases split");
}

// PHP's `TelegramBatchMessageTest`, by name.

fn event(html: &str, mention: Option<&str>) -> Block {
    Block {
        html: html.to_owned(),
        mention: mention.map(str::to_owned),
    }
}

#[test]
fn returns_a_single_event_unchanged() {
    let messages = batch_message::build(&[event("🆕 <b>ENG-1</b> — Bug", None)], Some("Engineering"));
    assert_eq!(messages, ["🆕 <b>ENG-1</b> — Bug"]);
}

#[test]
fn appends_the_mention_on_its_own_line_for_a_single_event() {
    let messages = batch_message::build(&[event("👤 <b>ENG-1</b> — Bug", Some("@ana"))], Some("Engineering"));
    assert_eq!(messages, ["👤 <b>ENG-1</b> — Bug\n🔔 @ana"]);
}

#[test]
fn combines_multiple_events_under_a_count_header() {
    let messages = batch_message::build(
        &[
            event("🆕 <b>ENG-1</b> — Bug", None),
            event("👤 <b>ENG-2</b> — Task", Some("@ana")),
        ],
        Some("Engineering"),
    );
    assert_eq!(
        messages,
        ["📦 <b>2 novedades</b> · Engineering\n\n🆕 <b>ENG-1</b> — Bug\n\n👤 <b>ENG-2</b> — Task\n🔔 @ana"]
    );
}

#[test]
fn escapes_the_workspace_name_in_the_header() {
    let messages = batch_message::build(&[event("a", None), event("b", None)], Some("A & B <x>"));
    assert!(messages[0].contains("A &amp; B &lt;x&gt;"));
    assert!(!messages[0].contains("<x>"));
}

#[test]
fn splits_into_multiple_messages_when_the_combined_body_exceeds_4096_chars() {
    let events: Vec<Block> = (1..=60)
        .map(|n| event(&format!("line-{n} ").repeat(20), None))
        .collect();
    let messages = batch_message::build(&events, Some("Engineering"));
    assert!(messages.len() > 1);
    for message in &messages {
        assert!(message.chars().count() <= LIMIT);
    }
}

/// D98: PHP sends an event longer than the limit whole, and Telegram refuses it for ever.
#[test]
fn an_event_longer_than_the_limit_is_cut_at_the_limit() {
    let long = "日".repeat(LIMIT + 50);
    let alone = batch_message::build(&[event(&long, Some("@ana"))], Some("Engineering"));
    assert_eq!(alone.len(), 1);
    assert_eq!(alone[0].chars().count(), LIMIT);
    assert!(alone[0].chars().all(|c| c == '日'));

    let among = batch_message::build(&[event("a", None), event(&long, None), event("b", None)], None);
    assert_eq!(
        among.iter().map(|m| m.chars().count()).collect::<Vec<_>>(),
        [26, LIMIT, 1]
    );
    assert_eq!(among[0], "📦 <b>3 novedades</b> · \n\na");
}

// PHP's `WorkspaceTelegramTest`, by name, adjusted to D92 (no global channel).

#[test]
fn returns_null_when_telegram_is_not_enabled_for_the_workspace() {
    assert_eq!(chat_id(Some("TESTTOKEN"), None), None);
    assert_eq!(chat_id(Some("TESTTOKEN"), Some(&json!({}))), None);
    assert_eq!(
        chat_id(Some("TESTTOKEN"), Some(&json!({"telegram": {"chat_id": "-100WS"}}))),
        None
    );
    for enabled in [json!(false), json!(1), json!("true"), json!("1"), Value::Null] {
        let settings = json!({"telegram": {"enabled": enabled, "chat_id": "-100WS"}});
        assert_eq!(chat_id(Some("TESTTOKEN"), Some(&settings)), None, "{settings}");
    }
}

/// PHP answers the global channel here; D92 removes it.
#[test]
fn returns_no_chat_when_enabled_without_a_chat_id_override() {
    let settings = json!({"telegram": {"enabled": true}});
    assert_eq!(chat_id(Some("TESTTOKEN"), Some(&settings)), None);
}

#[test]
fn returns_the_per_workspace_chat_id_override_when_set() {
    let settings = json!({"telegram": {"enabled": true, "chat_id": "-100WS"}});
    assert_eq!(chat_id(Some("TESTTOKEN"), Some(&settings)).as_deref(), Some("-100WS"));
}

#[test]
fn returns_null_when_the_global_token_is_missing() {
    let settings = json!({"telegram": {"enabled": true, "chat_id": "-100WS"}});
    for token in [None, Some(""), Some("0")] {
        assert_eq!(chat_id(token, Some(&settings)), None, "{token:?}");
    }
}

#[test]
fn returns_null_when_enabled_with_no_chat_id_and_no_global_channel() {
    for chat in [json!(""), json!(-100), Value::Null, json!(["-100WS"])] {
        let settings = json!({"telegram": {"enabled": true, "chat_id": chat}});
        assert_eq!(chat_id(Some("TESTTOKEN"), Some(&settings)), None, "{settings}");
    }
    for settings in [
        json!([]),
        json!("x"),
        json!({"telegram": "on"}),
        json!({"telegram": [true]}),
    ] {
        assert_eq!(chat_id(Some("TESTTOKEN"), Some(&settings)), None, "{settings}");
    }
}

// The decisions of PHP's `IssueMentionResolverTest` (the handle lookup is the listener's).

#[test]
fn an_assigned_activity_pings_the_assignee_unless_they_assigned_themselves() {
    let payload = json!({"user_id": 5, "user_name": "Ana"});
    assert_eq!(mentions::activity_target("assigned", Some(&payload), Some(9)), Some(5));
    assert_eq!(mentions::activity_target("assigned", Some(&payload), None), Some(5));
    assert_eq!(mentions::activity_target("assigned", Some(&payload), Some(5)), None);
    assert_eq!(
        mentions::activity_target("assigned", Some(&json!({"user_id": "5"})), Some(9)),
        Some(5)
    );
}

#[test]
fn other_activities_and_odd_payloads_ping_nobody() {
    let payload = json!({"user_id": 5});
    for kind in ["created", "status_changed", "unassigned", "Assigned", ""] {
        assert_eq!(mentions::activity_target(kind, Some(&payload), Some(9)), None, "{kind}");
    }
    assert_eq!(mentions::activity_target("assigned", None, Some(9)), None);
    for payload in [
        json!({}),
        json!({"user_id": null}),
        json!({"user_id": 0}),
        json!({"user_id": "abc"}),
        json!({"user_id": [5]}),
        json!({"user_id": {"id": 5}}),
        json!({"user_id": -5}),
        json!([5]),
        json!("5"),
    ] {
        assert_eq!(
            mentions::activity_target("assigned", Some(&payload), Some(9)),
            None,
            "{payload}"
        );
    }
}

#[test]
fn a_reply_pings_the_parents_author_unless_it_is_a_self_reply() {
    assert_eq!(mentions::comment_target(Some(Some(5)), Some(9)), Some(5));
    assert_eq!(mentions::comment_target(Some(Some(5)), None), Some(5));
    assert_eq!(mentions::comment_target(Some(Some(5)), Some(5)), None);
    // A top-level comment, a parent with no author.
    assert_eq!(mentions::comment_target(None, Some(9)), None);
    assert_eq!(mentions::comment_target(Some(None), Some(9)), None);
    assert_eq!(mentions::comment_target(Some(None), None), None);
}

#[test]
fn only_a_stored_handle_is_a_mention() {
    assert_eq!(mentions::handle(Some("ana_dev")).as_deref(), Some("@ana_dev"));
    assert_eq!(mentions::handle(Some("@ana_dev")).as_deref(), Some("@ana_dev"));
    for stored in [None, Some(""), Some("abc"), Some("has space"), Some("<b>ana_dev</b>")] {
        assert_eq!(mentions::handle(stored), None, "{stored:?}");
    }
}

// PHP's string helpers beyond the fixture.

#[test]
fn a_payload_value_of_another_type_never_panics() {
    let issue = IssueRef {
        identifier: "ENG-1",
        title: "Bug",
        url: "http://localhost/issues/ENG-1",
    };
    let project = ProjectRef {
        name: "Port",
        url: "http://localhost/projects/port",
    };
    let odd = [
        json!(null),
        json!([]),
        json!([1, 2]),
        json!("text"),
        json!(7),
        json!({"from": [1], "to": {"name": {"x": 1}}, "user_name": ["a"], "from_label": {"a": 1}, "to_label": [], "label_name": {}, "project_name": [[]], "cycle_name": 1e300, "milestone_name": -0.0}),
        json!({"from": {"name": ["x"]}, "to": 1.0e-9}),
        json!({"from": "９９", "to": "1e400"}),
        json!({"from": "-.5e1x", "to": "+"}),
    ];
    let issue_kinds = [
        "created",
        "status_changed",
        "assigned",
        "priority_changed",
        "project_set",
        "cycle_set",
        "milestone_set",
        "due_date_changed",
        "estimate_changed",
        "label_added",
        "label_removed",
    ];
    let project_kinds = [
        "state_changed",
        "priority_changed",
        "lead_set",
        "start_date_changed",
        "target_date_changed",
        "milestone_added",
        "member_added",
        "label_added",
    ];
    for payload in &odd {
        for kind in issue_kinds {
            let message = format::issue_activity(kind, Some(payload), issue, None).expect(kind);
            assert_eq!(message.lines().count(), 3, "{kind} {payload}");
        }
        for kind in project_kinds {
            let message = format::project_activity(kind, Some(payload), project, None).expect(kind);
            assert_eq!(message.lines().count(), 3, "{kind} {payload}");
        }
        let _ = mentions::activity_target("assigned", Some(payload), None);
    }
    assert_eq!(
        format::issue_activity(
            "estimate_changed",
            Some(&json!({"from": "-.5e1x", "to": "+"})),
            issue,
            None
        )
        .unwrap()
        .lines()
        .nth(1),
        Some("Estimación: <code>-5</code> → <code>0</code>")
    );
}

#[test]
fn the_estimate_number_is_phps() {
    for (value, expected) in [
        (json!(0), "0"),
        (json!(3), "3"),
        (json!(2.5), "2.5"),
        (json!(2.50), "2.5"),
        (json!(0.125), "0.13"),
        (json!(0.124), "0.12"),
        (json!(1.005), "1.01"),
        (json!(9.995), "10"),
        (json!(99.999), "100"),
        (json!(-1.005), "-1.01"),
        (json!(-0.004), "0"),
        (json!("7.10"), "7.1"),
        (json!(" 12abc"), "12"),
        (json!("abc"), "0"),
        (json!(true), "1"),
        (json!(false), "0"),
        (json!(1e21), "1000000000000000000000"),
    ] {
        assert_eq!(php_text::number(&value).as_deref(), Some(expected), "{value}");
    }
    assert_eq!(php_text::number(&Value::Null), None);
}
