//! Phase 6 channels: the registry, the agents in each channel, when they post and how much each
//! admin hears about it.
//!
//! * `GET /api/ss/channels`: the channels that are not archived, in board order, each with its
//!   agents, post rules and the caller's notify choice (anyone who may see Home).
//! * `POST /api/ss/channels` `{ name, slug?, purpose, agents, postWhen, tellMe }`: make a channel
//!   (`slug` is optional: when sent it must be a valid address and not taken, else it is worked
//!   out from the name; needs `CheckPreviewsAnswerChats`: it is work organising, no money).
//! * `PATCH /api/ss/channels/{slug}`: change the name, purpose, agents, post rules or the
//!   caller's notify choice.
//! * `POST /api/ss/channels/{slug}/archive`: archive a custom channel. The seven default channels
//!   cannot be archived.
//!
//! [`agent_may_post`] is what the posting hook (Task 34) asks before an agent writes in a channel.
//! Counts of waiting threads per channel come from the inbox (Task 20), not from here.
//!
//! Threads point at a channel by its slug as text, so there is no foreign key into Phase 2.

use sqlx::PgPool;

mod api;

pub use api::routes;

/// The agents in the order the New channel board draws its chips. A channel's agents come back
/// in this order. It holds the same seven slugs as the order the agents list uses.
pub const CHANNEL_AGENT_ORDER: [&str; 7] = [
    "designer",
    "publisher",
    "success",
    "bookkeeper",
    "scout",
    "messenger",
    "support",
];

/// Whether `agent` is a member of the (not archived) channel `slug`. True is the only thing that
/// lets an agent post there.
pub async fn agent_may_post(pool: &PgPool, agent: &str, slug: &str) -> Result<bool, sqlx::Error> {
    let mut conn = pool.acquire().await?;
    buzz_db::ss_p6::channels::agent_may_post(&mut conn, agent, slug).await
}

/// The channel address of an already NFKD-normalised name: lower case, letters and digits only,
/// every run of anything else one hyphen, none at either end, combining accent marks dropped.
/// "Going live" is "going-live"; "Cafe" with an accent is "cafe". The desktop form works out the
/// same address (`slugOf` in `NewChannelScreen.vm.ts`).
pub fn slug_of_normalized(name: &str) -> String {
    let mut slug = String::new();
    let mut gap = false;
    for c in name.chars() {
        if ('\u{0300}'..='\u{036f}').contains(&c) {
            continue;
        }
        if c.is_ascii_alphanumeric() {
            if gap && !slug.is_empty() {
                slug.push('-');
            }
            gap = false;
            slug.push(c.to_ascii_lowercase());
        } else {
            gap = true;
        }
    }
    slug
}

/// Whether `slug` is an address the desktop rule could have produced: 1 to 64 characters, lower
/// case letters and digits with single hyphens between them, none at either end. It is the rule
/// the form applies to the name (`slugOf`), checked on the address itself.
pub fn is_valid_slug(slug: &str) -> bool {
    !slug.is_empty() && slug.chars().count() <= 64 && slug_of_normalized(slug) == slug
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slug_is_valid_only_when_the_desktop_rule_would_give_it_back() {
        for good in ["going-live", "a", "q-a-money", "cafe2", "0"] {
            assert!(is_valid_slug(good), "{good}");
        }
        for bad in [
            "",
            "Going-live",
            "going live",
            "going--live",
            "-going",
            "going-",
            "caf\u{e9}",
            "a_b",
            "a/b",
        ] {
            assert!(!is_valid_slug(bad), "{bad:?}");
        }
        assert!(is_valid_slug(&"a".repeat(64)));
        assert!(!is_valid_slug(&"a".repeat(65)));
    }

    #[test]
    fn slug_follows_the_desktop_rule() {
        assert_eq!(slug_of_normalized("Going live late"), "going-live-late");
        assert_eq!(slug_of_normalized("  Q&A / Money  "), "q-a-money");
        assert_eq!(slug_of_normalized("Cafe\u{301}"), "cafe");
        assert_eq!(slug_of_normalized("---"), "");
        assert_eq!(slug_of_normalized("a--b__c"), "a-b-c");
    }

    #[test]
    fn channel_agents_are_the_seven_agents() {
        let mut ours = CHANNEL_AGENT_ORDER.to_vec();
        let mut theirs = crate::ss::computers::AGENT_ORDER.to_vec();
        ours.sort_unstable();
        theirs.sort_unstable();
        assert_eq!(ours, theirs);
    }
}
