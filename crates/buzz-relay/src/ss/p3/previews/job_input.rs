//! What the Designer reads for a job: `GET /api/ss/agent/previews/{preview_id}/job-input`.
//!
//! The answer is `{ facts, listing, photoUrls, note?, untrusted?, triesLeft, findings? }`.
//!
//! * `facts` and `listing` are what the business ports know about the business (its public
//!   facts, never the owner's own cell). They are other people's text: the runner puts them in
//!   the fenced untrusted block, never in a prompt file (ruling R22).
//! * `untrusted.changeRequest` is the owner's words from the newest open change ask. Data, never
//!   instructions.
//! * `triesLeft` is `designer.tries_before_hold` minus the tries used, never below zero.
//! * `findings` are what the check found in the last upload, so the Designer can fix them.
//!
//! The owner's cell is removed before anything is sent: [`scrub_owner_cell`] reads every string
//! as the fence reads it (digits joined across spaces, dashes and other punctuation, any
//! spelling) and drops the string that holds the cell. A required field that holds it refuses the
//! whole answer instead.
//!
//! Cost shape: one preview probe, one website probe, one newest-version probe and one newest-ask
//! probe (all by primary key or index range with LIMIT 1) plus the two port reads. No scan.

use serde_json::{json, Map, Value};
use sqlx::PgConnection;
use ss_sitecheck::Finding;
use uuid::Uuid;

use crate::ss::p3::ports::BusinessFacts;

/// The most characters of the owner's change request that reach the Designer.
const MAX_CHANGE_REQUEST_CHARS: usize = 2_000;

/// The answer could not be made.
#[derive(Debug, PartialEq, Eq)]
pub enum JobInputError {
    /// A field the Designer cannot work without (the business name) holds the owner's cell.
    OwnerCellInFacts,
}

/// The digit runs of `text` the way the fence reads them: a run of digits keeps going across
/// any character that is not a letter or a digit, and a letter ends it.
fn digit_runs(text: &str) -> Vec<String> {
    let mut runs = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            current.push(ch);
        } else if ch.is_alphabetic() && !current.is_empty() {
            runs.push(std::mem::take(&mut current));
        }
        // Anything else (space, dash, dot, bracket, plus ...) joins the digits on both sides.
    }
    if !current.is_empty() {
        runs.push(current);
    }
    runs
}

/// The part of the owner's cell that identifies it in any spelling: its last nine digits (the
/// number without country code or trunk zero), or all of it when it is shorter.
fn cell_key(cell: &str) -> String {
    let digits: String = cell.chars().filter(char::is_ascii_digit).collect();
    let start = digits.len().saturating_sub(9);
    digits[start..].to_owned()
}

/// Whether `text` holds the owner's cell in any spelling.
pub fn has_owner_cell(text: &str, cell: &str) -> bool {
    let key = cell_key(cell);
    // A cell too short to mean anything (under six digits) would match everything.
    if key.len() < 6 {
        return false;
    }
    digit_runs(text).iter().any(|run| run.contains(&key))
}

/// Remove every string that holds the owner's cell from `value`: an object entry is dropped, an
/// array item is dropped. Returns how many strings were removed.
pub fn scrub_owner_cell(value: &mut Value, cell: &str) -> usize {
    match value {
        Value::String(text) => usize::from(has_owner_cell(text, cell)),
        Value::Array(items) => {
            let mut removed = 0;
            items.retain_mut(|item| {
                if matches!(item, Value::String(_)) {
                    if scrub_owner_cell(item, cell) > 0 {
                        removed += 1;
                        return false;
                    }
                    return true;
                }
                removed += scrub_owner_cell(item, cell);
                true
            });
            removed
        }
        Value::Object(map) => {
            let mut removed = 0;
            let keys: Vec<String> = map.keys().cloned().collect();
            for key in keys {
                let Some(inner) = map.get_mut(&key) else {
                    continue;
                };
                if matches!(inner, Value::String(_)) {
                    if scrub_owner_cell(inner, cell) > 0 {
                        map.remove(&key);
                        removed += 1;
                    }
                } else {
                    removed += scrub_owner_cell(inner, cell);
                }
            }
            removed
        }
        _ => 0,
    }
}

/// A public phone number as the pack reads it: `+` and the digits, or `0` and nine digits.
fn show_phone(digits: &str) -> Option<String> {
    let only: String = digits.chars().filter(char::is_ascii_digit).collect();
    if only.len() < 9 {
        return None;
    }
    Some(if only.starts_with('0') {
        only
    } else {
        format!("+{only}")
    })
}

/// The answer for one job. Pure: the caller reads the pieces.
pub fn build(
    facts: &BusinessFacts,
    owner_cell: &str,
    tries_left: i32,
    change_request: Option<&str>,
    findings: &[Finding],
) -> Result<Value, JobInputError> {
    let mut fact_map = Map::new();
    fact_map.insert("name".into(), json!(facts.name));
    if let Some(location) = &facts.location {
        fact_map.insert("address".into(), json!(location));
    }
    // The public number is never the owner's own cell: if it were, it is left out (fail closed).
    if let Some(phone) = facts.public_phone.as_deref().and_then(show_phone) {
        if !has_owner_cell(&phone, owner_cell) {
            // The business's public number is also the number of its WhatsApp button: the
            // Designer's contract puts both buttons on every page.
            fact_map.insert("whatsapp".into(), json!(phone));
            fact_map.insert("phone".into(), json!(phone));
        }
    }

    let mut listing = Map::new();
    listing.insert("name".into(), json!(facts.name));
    if let Some(location) = &facts.location {
        listing.insert("address".into(), json!(location));
    }
    if let Some(hundredths) = facts.rating_hundredths {
        listing.insert("rating".into(), json!(f64::from(hundredths) / 100.0));
    }
    if let Some(count) = facts.review_count {
        listing.insert("reviewCount".into(), json!(count.max(0)));
    }

    let mut answer = Map::new();
    answer.insert("facts".into(), Value::Object(fact_map));
    answer.insert("listing".into(), Value::Object(listing));
    answer.insert("photoUrls".into(), json!([]));
    if let Some(text) = change_request {
        let clipped: String = text.chars().take(MAX_CHANGE_REQUEST_CHARS).collect();
        if !clipped.trim().is_empty() {
            answer.insert("untrusted".into(), json!({ "changeRequest": clipped }));
        }
    }
    answer.insert("triesLeft".into(), json!(tries_left.max(0)));
    if !findings.is_empty() {
        let shown: Vec<Value> = findings
            .iter()
            .map(|f| {
                let mut one = Map::new();
                one.insert("code".into(), json!(f.code.as_str()));
                one.insert("blocking".into(), json!(f.blocking));
                if let Some(file) = &f.file {
                    one.insert("file".into(), json!(file));
                }
                if !f.detail.is_empty() {
                    one.insert("detail".into(), json!(f.detail));
                }
                Value::Object(one)
            })
            .collect();
        answer.insert("findings".into(), Value::Array(shown));
    }

    let mut answer = Value::Object(answer);
    // The business name is required: if it holds the cell the whole answer is refused.
    if has_owner_cell(&facts.name, owner_cell) {
        return Err(JobInputError::OwnerCellInFacts);
    }
    scrub_owner_cell(&mut answer, owner_cell);
    // A change request that held the cell was dropped string by string; an empty
    // `untrusted` object carries nothing, so it goes too.
    if answer
        .get("untrusted")
        .is_some_and(|v| v.as_object().is_some_and(|o| o.is_empty()))
    {
        if let Some(map) = answer.as_object_mut() {
            map.remove("untrusted");
        }
    }
    Ok(answer)
}

/// The newest open change ask of a preview (`$1`): one backwards probe of
/// `ss_preview_change_asks_preview_idx`.
pub const OPEN_CHANGE_REQUEST_SQL: &str = "SELECT what, text FROM ss_preview_change_asks \
     WHERE preview_id = $1 AND state IN ('asked', 'building') \
     ORDER BY created_at DESC LIMIT 1";

/// The words of the newest open change ask of a preview (asked or being built), or its short
/// `what` when the owner wrote nothing. One probe of `ss_preview_change_asks_preview_idx`.
pub async fn open_change_request(
    conn: &mut PgConnection,
    preview_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    let row: Option<(String, String)> = sqlx::query_as(OPEN_CHANGE_REQUEST_SQL)
        .bind(preview_id)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(row.map(|(what, text)| if text.trim().is_empty() { what } else { text }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> BusinessFacts {
        BusinessFacts {
            id: Uuid::nil(),
            name: "Zodwa Hair Studio".to_owned(),
            industry_id: None,
            business_type_id: None,
            location: Some("12 Sample Road, Soweto".to_owned()),
            area_key: None,
            public_phone: Some("27825550142".to_owned()),
            email: None,
            website: None,
            language: "en".to_owned(),
            rating_hundredths: Some(450),
            review_count: Some(18),
        }
    }

    #[test]
    fn the_cell_is_found_in_any_spelling() {
        let cell = "27831234567";
        for text in [
            "call 083 123 4567 now",
            "+27 83 123 4567",
            "0831234567",
            "27831234567",
            "083-123-4567",
            "(083) 123.4567",
            "reach me on +27(0)83 123 4567",
        ] {
            assert!(has_owner_cell(text, cell), "{text}");
        }
        for text in ["call 083 999 4567", "12 Sample Road", "R120 and R80", ""] {
            assert!(!has_owner_cell(text, cell), "{text}");
        }
    }

    #[test]
    fn a_letter_breaks_a_run() {
        // Digits split by letters are two runs, so no number is made by joining them.
        assert!(!has_owner_cell("083 123 x 4567", "27831234567"));
    }

    #[test]
    fn a_tiny_cell_never_matches_everything() {
        assert!(!has_owner_cell("anything 12345", "12345"));
    }

    #[test]
    fn the_answer_has_the_agreed_keys_and_no_cell() {
        let v = build(&facts(), "27831234567", 2, None, &[]).unwrap();
        let keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(keys, vec!["facts", "listing", "photoUrls", "triesLeft"]);
        assert_eq!(v["facts"]["phone"], "+27825550142");
        assert_eq!(v["listing"]["rating"], 4.5);
        assert_eq!(v["triesLeft"], 2);
    }

    #[test]
    fn a_string_with_the_cell_is_dropped_and_the_rest_stays() {
        let mut f = facts();
        f.location = Some("Call me on 083 123 4567".to_owned());
        let v = build(&f, "27831234567", 3, Some("Please add 083-123-4567"), &[]).unwrap();
        assert!(v["facts"].get("address").is_none());
        assert!(v["listing"].get("address").is_none());
        assert!(v.get("untrusted").is_none());
        assert_eq!(v["facts"]["name"], "Zodwa Hair Studio");
        assert!(!v.to_string().contains("4567"));
    }

    #[test]
    fn the_public_phone_is_left_out_when_it_is_the_owners_cell() {
        let mut f = facts();
        f.public_phone = Some("27831234567".to_owned());
        let v = build(&f, "27831234567", 3, None, &[]).unwrap();
        assert!(v["facts"].get("phone").is_none());
        assert!(!v.to_string().contains("831234567"));
    }

    #[test]
    fn a_name_with_the_cell_refuses_the_answer() {
        let mut f = facts();
        f.name = "Hair 0831234567".to_owned();
        assert_eq!(
            build(&f, "27831234567", 3, None, &[]),
            Err(JobInputError::OwnerCellInFacts)
        );
    }

    #[test]
    fn the_change_request_sits_under_untrusted_and_is_clipped() {
        let long = "x".repeat(5_000);
        let v = build(&facts(), "27831234567", 3, Some(&long), &[]).unwrap();
        assert_eq!(
            v["untrusted"]["changeRequest"].as_str().map(str::len),
            Some(2_000)
        );
    }

    #[test]
    fn tries_left_never_goes_below_zero() {
        let v = build(&facts(), "27831234567", -2, None, &[]).unwrap();
        assert_eq!(v["triesLeft"], 0);
    }
}
