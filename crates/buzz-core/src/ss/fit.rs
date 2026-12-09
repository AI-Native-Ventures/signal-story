//! Fit score rules (Rust port of Colony's `outreachFitScore.ts`).
//!
//! A score is not an AI result: it is the capped sum of stored Maps
//! reputation bands and observed website signals. Signal points are
//! `round(weight x confidence)`. The server computes scores; an agent only
//! submits observations. No I/O, no clock, no database.

use serde::{Deserialize, Serialize};

/// The thirteen v1 website signals, with Colony's exact codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Signal {
    /// No website, or only a non-site profile.
    NoWebsite,
    /// The homepage could not be reached.
    SiteDown,
    /// The final homepage does not use HTTPS.
    NoHttps,
    /// The homepage lacks basic responsive hints.
    NotMobileFriendly,
    /// No booking option was found.
    NoOnlineBooking,
    /// No WhatsApp link was found.
    NoWhatsappLink,
    /// A WhatsApp link was found.
    HasWhatsappLink,
    /// Ad markers were found.
    RunningAds,
    /// The site looks out of date.
    StaleSite,
    /// A site builder marker was found.
    SiteBuilder,
    /// Another provider's credit was found.
    IncumbentBuilder,
    /// Social pages were found.
    SocialLinks,
    /// A public contact email was found.
    PublicEmail,
}

impl Signal {
    /// Every signal, in Colony's declaration order.
    pub const ALL: [Signal; 13] = [
        Signal::NoWebsite,
        Signal::SiteDown,
        Signal::NoHttps,
        Signal::NotMobileFriendly,
        Signal::NoOnlineBooking,
        Signal::NoWhatsappLink,
        Signal::HasWhatsappLink,
        Signal::RunningAds,
        Signal::StaleSite,
        Signal::SiteBuilder,
        Signal::IncumbentBuilder,
        Signal::SocialLinks,
        Signal::PublicEmail,
    ];

    /// The stable wire code, for example `NO_WEBSITE`.
    pub fn code(self) -> &'static str {
        match self {
            Signal::NoWebsite => "NO_WEBSITE",
            Signal::SiteDown => "SITE_DOWN",
            Signal::NoHttps => "NO_HTTPS",
            Signal::NotMobileFriendly => "NOT_MOBILE_FRIENDLY",
            Signal::NoOnlineBooking => "NO_ONLINE_BOOKING",
            Signal::NoWhatsappLink => "NO_WHATSAPP_LINK",
            Signal::HasWhatsappLink => "HAS_WHATSAPP_LINK",
            Signal::RunningAds => "RUNNING_ADS",
            Signal::StaleSite => "STALE_SITE",
            Signal::SiteBuilder => "SITE_BUILDER",
            Signal::IncumbentBuilder => "INCUMBENT_BUILDER",
            Signal::SocialLinks => "SOCIAL_LINKS",
            Signal::PublicEmail => "PUBLIC_EMAIL",
        }
    }

    /// The maximum points this signal can add.
    pub fn weight(self) -> u8 {
        match self {
            Signal::NoWebsite => 30,
            Signal::SiteDown => 25,
            Signal::NoHttps => 6,
            Signal::NotMobileFriendly => 25,
            Signal::NoOnlineBooking => 12,
            Signal::NoWhatsappLink => 20,
            Signal::HasWhatsappLink => 0,
            Signal::RunningAds => 4,
            Signal::StaleSite => 10,
            Signal::SiteBuilder => 3,
            Signal::IncumbentBuilder => 4,
            Signal::SocialLinks => 2,
            Signal::PublicEmail => 0,
        }
    }

    /// The plain-words label shown beside the points.
    pub fn label(self) -> &'static str {
        match self {
            Signal::NoWebsite => "No website",
            Signal::SiteDown => "Website not loading",
            Signal::NoHttps => "Not secure (no padlock)",
            Signal::NotMobileFriendly => "Hard to use on a phone",
            Signal::NoOnlineBooking => "No online booking found",
            Signal::NoWhatsappLink => "No WhatsApp button found",
            Signal::HasWhatsappLink => "Has a WhatsApp button",
            Signal::RunningAds => "Paying for ads",
            Signal::StaleSite => "Looks out of date",
            Signal::SiteBuilder => "Built with a site builder",
            Signal::IncumbentBuilder => "Built by another provider",
            Signal::SocialLinks => "Social pages found",
            Signal::PublicEmail => "Public contact email",
        }
    }
}

/// Whether a signal was observed or could not be checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObservationState {
    /// The signal was assessed.
    Observed,
    /// The signal was not assessed; no score may be given.
    NotChecked,
}

/// One stored observation, reduced to what scoring reads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Observation {
    /// Which signal.
    pub signal: Signal,
    /// Observed or not checked.
    pub state: ObservationState,
    /// Stored confidence; values outside 0..=1 are clamped.
    pub confidence: f64,
}

/// Everything the score reads about one lead.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FitInput {
    /// Google Maps rating times 100 (460 is 4.6), when known.
    pub rating_hundredths: Option<i64>,
    /// Google Maps review count, when known.
    pub review_count: Option<i64>,
    /// The stored website observations for the lead.
    pub observations: Vec<Observation>,
}

/// One visible contribution to a score.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FitPart {
    /// `maps_rating`, `maps_reviews` or a signal code.
    pub key: String,
    /// Plain-words label.
    pub label: String,
    /// Points added.
    pub points: u8,
    /// Most points this part can add.
    pub maximum_points: u8,
    /// Bounded confidence, for signal parts only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
}

/// The capped score and the facts behind it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FitScore {
    /// Capped at 100.
    pub score: u8,
    /// Every part that added points.
    pub parts: Vec<FitPart>,
}

/// Which side of the owner's strong minimum a score falls on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Band {
    /// At or above the strong minimum.
    Strong,
    /// Below it.
    Possible,
}

/// The six reasons a lead is held back from a batch (Colony's codes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotContactedCode {
    /// Score under the owner's minimum.
    BelowMinimumFit,
    /// No WhatsApp number saved.
    NoWhatsappNumber,
    /// Website not checked yet.
    NotChecked,
    /// The person opted out.
    OptedOut,
    /// The number is on the never-contact list.
    NeverContactList,
    /// The lead is already in a conversation.
    AlreadyInConversation,
}

impl NotContactedCode {
    /// All six codes, in Colony's order.
    pub const ALL: [NotContactedCode; 6] = [
        NotContactedCode::BelowMinimumFit,
        NotContactedCode::NoWhatsappNumber,
        NotContactedCode::NotChecked,
        NotContactedCode::OptedOut,
        NotContactedCode::NeverContactList,
        NotContactedCode::AlreadyInConversation,
    ];

    /// The stable wire code.
    pub fn code(self) -> &'static str {
        match self {
            NotContactedCode::BelowMinimumFit => "below_minimum_fit",
            NotContactedCode::NoWhatsappNumber => "no_whatsapp_number",
            NotContactedCode::NotChecked => "not_checked",
            NotContactedCode::OptedOut => "opted_out",
            NotContactedCode::NeverContactList => "never_contact_list",
            NotContactedCode::AlreadyInConversation => "already_in_conversation",
        }
    }
}

/// One reason a lead is held back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotContactedReason {
    /// Stable code.
    pub code: NotContactedCode,
    /// Short label.
    pub label: String,
    /// One sentence of detail.
    pub detail: String,
}

/// Points for one signal at one confidence: `round(weight x confidence)`.
pub fn signal_points(signal: Signal, confidence: f64) -> u8 {
    let confidence = bounded_confidence(confidence);
    // weight is at most 30 and confidence at most 1, so the rounded value fits.
    (f64::from(signal.weight()) * confidence).round() as u8
}

fn bounded_confidence(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn rating_points(rating_hundredths: i64) -> u8 {
    match rating_hundredths {
        450.. => 12,
        400..=449 => 9,
        350..=399 => 6,
        300..=349 => 3,
        _ => 0,
    }
}

fn review_points(review_count: i64) -> u8 {
    match review_count {
        50.. => 6,
        20..=49 => 4,
        5..=19 => 2,
        _ => 0,
    }
}

/// Points for a Maps rating and review count, as `(rating, reviews)`.
pub fn maps_points(rating_hundredths: i64, review_count: i64) -> (u8, u8) {
    (
        rating_points(rating_hundredths),
        review_points(review_count),
    )
}

/// One decimal, rounding an exact half up like JavaScript's `toFixed(1)`.
fn rating_label(rating_hundredths: i64) -> String {
    let rating = rating_hundredths as f64 / 100.0;
    // Only x.25 and x.75 are exact binary ties; Rust rounds those to even,
    // JavaScript rounds them up. Colony's labels follow JavaScript.
    if rating_hundredths % 50 == 25 {
        let tenths = (rating_hundredths + 5) / 10;
        return format!("{}.{} rating", tenths / 10, tenths % 10);
    }
    format!("{rating:.1} rating")
}

/// The capped score, or `None` when any observation is `not_checked`.
pub fn score(input: &FitInput) -> Option<FitScore> {
    if input
        .observations
        .iter()
        .any(|o| o.state == ObservationState::NotChecked)
    {
        return None;
    }

    let mut parts = Vec::new();
    if let Some(rating) = input.rating_hundredths.filter(|r| *r >= 0) {
        let points = rating_points(rating);
        if points > 0 {
            parts.push(FitPart {
                key: "maps_rating".into(),
                label: rating_label(rating),
                points,
                maximum_points: 12,
                confidence: None,
            });
        }
    }
    if let Some(reviews) = input.review_count.filter(|r| *r >= 0) {
        let points = review_points(reviews);
        if points > 0 {
            parts.push(FitPart {
                key: "maps_reviews".into(),
                label: format!(
                    "{reviews} {}",
                    if reviews == 1 { "review" } else { "reviews" }
                ),
                points,
                maximum_points: 6,
                confidence: None,
            });
        }
    }

    let mut seen: Vec<Signal> = Vec::new();
    for observation in &input.observations {
        if seen.contains(&observation.signal) {
            continue;
        }
        seen.push(observation.signal);
        let confidence = bounded_confidence(observation.confidence);
        let points = signal_points(observation.signal, confidence);
        if points == 0 {
            continue;
        }
        parts.push(FitPart {
            key: observation.signal.code().into(),
            label: observation.signal.label().into(),
            points,
            maximum_points: observation.signal.weight(),
            confidence: Some(confidence),
        });
    }

    let total: u32 = parts.iter().map(|p| u32::from(p.points)).sum();
    Some(FitScore {
        score: total.min(100) as u8,
        parts,
    })
}

/// Strong at or above `strong_min`, otherwise Possible.
pub fn band(score: u8, strong_min: u8) -> Band {
    if score >= strong_min {
        Band::Strong
    } else {
        Band::Possible
    }
}

/// The single current reason a lead is held back, in priority order.
///
/// A saved WhatsApp number is required first. The minimum only applies when it
/// is a whole number from 1 to 100; otherwise the setting is off.
pub fn not_contacted_reason(
    fit: Option<&FitScore>,
    has_whatsapp_number: bool,
    minimum_fit: Option<i64>,
) -> Option<NotContactedReason> {
    if !has_whatsapp_number {
        return Some(NotContactedReason {
            code: NotContactedCode::NoWhatsappNumber,
            label: "No WhatsApp number".into(),
            detail: "No WhatsApp number is saved for this lead.".into(),
        });
    }
    let minimum = minimum_fit.filter(|m| (1..=100).contains(m))?;
    let Some(fit) = fit else {
        return Some(NotContactedReason {
            code: NotContactedCode::NotChecked,
            label: "Not checked yet".into(),
            detail: "No score until its website has been checked.".into(),
        });
    };
    if i64::from(fit.score) < minimum {
        return Some(NotContactedReason {
            code: NotContactedCode::BelowMinimumFit,
            label: format!("Below your minimum of {minimum}"),
            detail: format!(
                "Fit score {} is below your minimum of {minimum}.",
                fit.score
            ),
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn observed(signal: Signal, confidence: f64) -> Observation {
        Observation {
            signal,
            state: ObservationState::Observed,
            confidence,
        }
    }

    fn input(observations: Vec<Observation>) -> FitInput {
        FitInput {
            rating_hundredths: None,
            review_count: None,
            observations,
        }
    }

    fn input_with_not_checked() -> FitInput {
        input(vec![
            observed(Signal::NoWebsite, 1.0),
            Observation {
                signal: Signal::SiteDown,
                state: ObservationState::NotChecked,
                confidence: 0.0,
            },
        ])
    }

    fn all_negative_signals() -> FitInput {
        FitInput {
            rating_hundredths: Some(460),
            review_count: Some(58),
            observations: Signal::ALL.iter().map(|s| observed(*s, 1.0)).collect(),
        }
    }

    #[test]
    fn bravo_upholstery_maps_points() {
        // 4.6 rating, 38 reviews
        assert_eq!(maps_points(460, 38), (12, 4));
    }

    #[test]
    fn confidence_scales_points() {
        assert_eq!(signal_points(Signal::NoWebsite, 1.0), 30);
        assert_eq!(signal_points(Signal::NoWebsite, 0.5), 15);
    }

    #[test]
    fn not_checked_means_no_score() {
        assert!(score(&input_with_not_checked()).is_none());
    }

    #[test]
    fn cap_is_100() {
        let fit = score(&all_negative_signals()).unwrap();
        assert_eq!(fit.score, 100);
        let raw: u32 = fit.parts.iter().map(|p| u32::from(p.points)).sum();
        assert_eq!(raw, 159);
    }

    #[test]
    fn band_edges() {
        assert_eq!(band(85, 85), Band::Strong);
        assert_eq!(band(84, 85), Band::Possible);
    }

    #[test]
    fn weights_are_colonys_exact_values() {
        let expected = [
            ("NO_WEBSITE", 30),
            ("SITE_DOWN", 25),
            ("NO_HTTPS", 6),
            ("NOT_MOBILE_FRIENDLY", 25),
            ("NO_ONLINE_BOOKING", 12),
            ("NO_WHATSAPP_LINK", 20),
            ("HAS_WHATSAPP_LINK", 0),
            ("RUNNING_ADS", 4),
            ("STALE_SITE", 10),
            ("SITE_BUILDER", 3),
            ("INCUMBENT_BUILDER", 4),
            ("SOCIAL_LINKS", 2),
            ("PUBLIC_EMAIL", 0),
        ];
        for (signal, (code, weight)) in Signal::ALL.iter().zip(expected) {
            assert_eq!(signal.code(), code);
            assert_eq!(signal.weight(), weight, "{code}");
        }
    }

    #[test]
    fn rating_and_review_band_edges() {
        for (rating, want) in [(450, 12), (400, 9), (350, 6), (300, 3), (299, 0)] {
            assert_eq!(maps_points(rating, 0).0, want, "rating {rating}");
        }
        for (reviews, want) in [(50, 6), (20, 4), (5, 2), (4, 0)] {
            assert_eq!(maps_points(0, reviews).1, want, "reviews {reviews}");
        }
    }

    #[test]
    fn confidence_is_bounded_before_points() {
        assert_eq!(signal_points(Signal::SiteDown, 2.0), 25);
        assert_eq!(signal_points(Signal::NoWebsite, -1.0), 0);
        assert_eq!(signal_points(Signal::NoWebsite, f64::NAN), 0);
    }

    #[test]
    fn duplicate_signal_counts_once() {
        let fit = score(&input(vec![
            observed(Signal::NoHttps, 1.0),
            observed(Signal::NoHttps, 1.0),
        ]))
        .unwrap();
        assert_eq!(fit.score, 6);
        assert_eq!(fit.parts.len(), 1);
    }

    #[test]
    fn no_observations_is_a_zero_score_not_none() {
        let fit = score(&input(vec![])).unwrap();
        assert_eq!(
            fit,
            FitScore {
                score: 0,
                parts: vec![]
            }
        );
    }

    #[test]
    fn negative_or_missing_maps_data_scores_nothing() {
        let fit = score(&FitInput {
            rating_hundredths: Some(-1),
            review_count: Some(-5),
            observations: vec![],
        })
        .unwrap();
        assert_eq!(fit.score, 0);
    }

    #[test]
    fn the_six_codes_match_colony_in_order() {
        let codes: Vec<&str> = NotContactedCode::ALL.iter().map(|c| c.code()).collect();
        assert_eq!(
            codes,
            [
                "below_minimum_fit",
                "no_whatsapp_number",
                "not_checked",
                "opted_out",
                "never_contact_list",
                "already_in_conversation",
            ]
        );
    }

    #[test]
    fn not_contacted_reasons_pick_one_current_reason() {
        let low = FitScore {
            score: 48,
            parts: vec![],
        };
        let code =
            |fit: Option<&FitScore>, has, min| not_contacted_reason(fit, has, min).map(|r| r.code);
        assert_eq!(
            code(Some(&low), true, Some(60)),
            Some(NotContactedCode::BelowMinimumFit)
        );
        assert_eq!(
            code(Some(&low), false, Some(60)),
            Some(NotContactedCode::NoWhatsappNumber)
        );
        assert_eq!(
            code(None, true, Some(60)),
            Some(NotContactedCode::NotChecked)
        );
        assert_eq!(code(Some(&low), true, None), None);
        assert_eq!(code(None, true, None), None);
        assert_eq!(code(Some(&low), true, Some(48)), None);
        for bad in [0, 101, -3] {
            assert_eq!(code(Some(&low), true, Some(bad)), None, "minimum {bad}");
        }
        let r = not_contacted_reason(Some(&low), true, Some(60)).unwrap();
        assert_eq!(r.label, "Below your minimum of 60");
        assert_eq!(r.detail, "Fit score 48 is below your minimum of 60.");
    }

    #[derive(Deserialize)]
    struct Vector {
        name: String,
        input: FitInput,
        expected: Option<FitScore>,
    }

    #[test]
    fn rust_matches_colony_typescript() {
        let vectors: Vec<Vector> =
            serde_json::from_str(include_str!("fit_vectors.json")).expect("vectors parse");
        assert_eq!(vectors.len(), 20);
        for v in vectors {
            assert_eq!(score(&v.input), v.expected, "vector {}", v.name);
        }
    }
}
