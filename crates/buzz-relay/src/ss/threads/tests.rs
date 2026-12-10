//! Unit tests of `threads.rs`: what a viewer may see, cursors and tab names.

use super::*;

fn thread(participants: Vec<Participant>) -> ThreadRecord {
    ThreadRecord {
        id: Uuid::from_u128(1),
        business_id: Uuid::from_u128(2),
        business_name: "Dlamini Upholstery".into(),
        contact_name: Some("Ma Dlamini".into()),
        wa_id: Some("27825550142".into()),
        stage: "offer_sent".into(),
        campaign_id: None,
        campaign_name: None,
        last_message_at: Utc::now(),
        last_heard_at: Utc::now(),
        created_at: Utc::now(),
        unanswered: true,
        needs_you: false,
        flagged_by_stop: false,
        with_entrepreneur: true,
        participants,
    }
}

fn participant(kind: &str, id: &str, removed: bool) -> Participant {
    Participant {
        participant_kind: kind.into(),
        participant_id: id.into(),
        added_by: None,
        added_at: Utc::now(),
        removed_at: removed.then(Utc::now),
    }
}

fn message(body: &str, kind: &str, sender_id: Option<&str>) -> MessageRecord {
    MessageRecord {
        id: Uuid::new_v4(),
        direction: if kind == "owner" { "in" } else { "out" }.into(),
        channel: "whatsapp".into(),
        sender_kind: kind.into(),
        sender_id: sender_id.map(str::to_owned),
        body: body.into(),
        template_name: None,
        intent: Some("wants_call 0825550142".into()),
        summary: Some("asked for 0825550142".into()),
        created_at: Utc::now(),
    }
}

#[test]
fn an_entrepreneur_needs_an_active_participant_row_of_their_own() {
    let me = Uuid::from_u128(77);
    let other = Uuid::from_u128(78);
    let active = thread(vec![participant("entrepreneur", &me.to_string(), false)]);
    let removed = thread(vec![participant("entrepreneur", &me.to_string(), true)]);
    let someone_else = thread(vec![participant("entrepreneur", &other.to_string(), false)]);
    let an_agent = thread(vec![participant("agent", &me.to_string(), false)]);
    assert!(can_view(&Viewer::Entrepreneur(me), &active));
    assert!(!can_view(&Viewer::Entrepreneur(me), &removed));
    assert!(!can_view(&Viewer::Entrepreneur(me), &someone_else));
    assert!(!can_view(&Viewer::Entrepreneur(me), &an_agent));
    assert!(!can_view(&Viewer::Entrepreneur(me), &thread(vec![])));
    assert!(can_view(&Viewer::Admin, &thread(vec![])));
    assert!(thread_view(&Viewer::Entrepreneur(me), &removed, &[]).is_none());
}

#[test]
fn a_client_sees_only_their_own_business() {
    let t = thread(vec![]);
    assert!(can_view(&Viewer::Client(t.business_id), &t));
    assert!(!can_view(&Viewer::Client(Uuid::from_u128(999)), &t));
}

#[test]
fn the_entrepreneur_view_has_no_number_anywhere() {
    let me = Uuid::from_u128(77);
    let t = thread(vec![participant("entrepreneur", &me.to_string(), false)]);
    let messages = vec![
        message("Call me on 082 555 0142 or 0825550142", "owner", None),
        message(
            "Sure, speak soon",
            "entrepreneur",
            Some(me.to_string().as_str()),
        ),
    ];
    let view = thread_view(&Viewer::Entrepreneur(me), &t, &messages).expect("visible");
    let text = view.to_string();
    assert!(!text.contains("0825550142"), "{text}");
    assert!(!text.contains("27825550142"), "{text}");
    assert!(view["waId"].is_null());
    // Oldest first: the second message of the page (older) comes first.
    assert_eq!(
        view["messages"][1]["body"],
        "Call me on [number hidden] or [number hidden]"
    );
    assert_eq!(view["messages"][0]["mine"], true);
    assert_eq!(view["messages"][1]["mine"], false);
    assert!(view["messages"][1]["intent"].is_null());
    assert!(view["messages"][1]["summary"].is_null());
}

#[test]
fn the_admin_view_carries_the_number_and_the_raw_words() {
    let t = thread(vec![]);
    let messages = vec![message("Call me on 0825550142", "owner", None)];
    let view = thread_view(&Viewer::Admin, &t, &messages).expect("visible");
    assert_eq!(view["waId"], "27825550142");
    assert_eq!(view["messages"][0]["body"], "Call me on 0825550142");
    assert_eq!(view["messages"][0]["intent"], "wants_call 0825550142");
}

#[test]
fn a_cursor_round_trips_and_garbage_is_refused() {
    let c = Cursor {
        at: DateTime::from_timestamp_micros(1_765_000_000_123_456).unwrap(),
        id: Uuid::from_u128(5),
    };
    assert_eq!(c.to_string().parse::<Cursor>(), Ok(c));
    for bad in [
        "",
        "x",
        "1.2",
        "abc.00000000-0000-0000-0000-000000000005",
        "1.",
    ] {
        assert!(bad.parse::<Cursor>().is_err(), "{bad:?}");
    }
}

#[test]
fn the_preview_is_one_short_line() {
    assert_eq!(preview_of("a\n\n  b   c"), "a b c");
    let long = "x".repeat(500);
    assert_eq!(preview_of(&long).chars().count(), PREVIEW_CHARS);
}

#[test]
fn tabs_parse_by_their_wire_names() {
    for tab in Tab::ALL {
        assert_eq!(tab.as_str().parse::<Tab>(), Ok(tab));
    }
    assert!("Needs".parse::<Tab>().is_err());
}
