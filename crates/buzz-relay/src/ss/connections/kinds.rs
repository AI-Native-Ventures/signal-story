//! The 15 kinds of connection, in the order the Connections board draws them. The order is code,
//! not data: the table only holds state. The words the board shows for each account (name, used
//! for, used by) are screen text and live in the i18n catalogue under `connections.kinds.<kind>`.

use std::fmt;

/// One outside account Signal Story uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConnectionKind {
    /// WhatsApp Business (offers, notices, sign in codes).
    WhatsappBusiness,
    /// Email sending.
    EmailSending,
    /// PayFast.
    Payfast,
    /// Outscraper.
    Outscraper,
    /// Logo.dev.
    LogoDev,
    /// The AI account.
    AiAccount,
    /// GitHub.
    Github,
    /// Cloudflare.
    Cloudflare,
    /// The address registrar.
    AddressRegistrar,
    /// Pexels and Pixabay.
    StockPhotos,
    /// Website forms.
    WebsiteForms,
    /// Facebook and Instagram.
    FacebookInstagram,
    /// Google Business Profile.
    GoogleBusinessProfile,
    /// Uptime checks.
    UptimeChecks,
    /// File storage.
    FileStorage,
}

/// How a connection is reached, which decides the words on its badge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// A key typed into Signal Story.
    Key,
    /// The same account Colony already uses (PayFast).
    SharedWithColony,
    /// Driven through the browser, with no key (Facebook, Instagram, Google).
    ByBrowser,
    /// No key here: Colony holds the account's tokens and `config.connection_id` names its connection
    /// (WhatsApp Business). The badge reads "Connected" like a keyed account.
    LinkedToColony,
    /// Measured on the Mac, with no key (the AI account: the agents' home computer reports it).
    OnTheMac,
}

impl Mode {
    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Key => "key",
            Mode::SharedWithColony => "shared_with_colony",
            Mode::ByBrowser => "by_browser",
            Mode::LinkedToColony => "linked_to_colony",
            Mode::OnTheMac => "on_the_mac",
        }
    }
}

impl ConnectionKind {
    /// Every kind, in board order. The list route returns the rows in exactly this order.
    pub const ALL: [ConnectionKind; 15] = [
        ConnectionKind::WhatsappBusiness,
        ConnectionKind::EmailSending,
        ConnectionKind::Payfast,
        ConnectionKind::Outscraper,
        ConnectionKind::LogoDev,
        ConnectionKind::AiAccount,
        ConnectionKind::Github,
        ConnectionKind::Cloudflare,
        ConnectionKind::AddressRegistrar,
        ConnectionKind::StockPhotos,
        ConnectionKind::WebsiteForms,
        ConnectionKind::FacebookInstagram,
        ConnectionKind::GoogleBusinessProfile,
        ConnectionKind::UptimeChecks,
        ConnectionKind::FileStorage,
    ];

    /// The text stored in `ss_connections.kind` and used in routes.
    pub fn as_str(self) -> &'static str {
        match self {
            ConnectionKind::WhatsappBusiness => "whatsapp_business",
            ConnectionKind::EmailSending => "email_sending",
            ConnectionKind::Payfast => "payfast",
            ConnectionKind::Outscraper => "outscraper",
            ConnectionKind::LogoDev => "logo_dev",
            ConnectionKind::AiAccount => "ai_account",
            ConnectionKind::Github => "github",
            ConnectionKind::Cloudflare => "cloudflare",
            ConnectionKind::AddressRegistrar => "address_registrar",
            ConnectionKind::StockPhotos => "stock_photos",
            ConnectionKind::WebsiteForms => "website_forms",
            ConnectionKind::FacebookInstagram => "facebook_instagram",
            ConnectionKind::GoogleBusinessProfile => "google_business_profile",
            ConnectionKind::UptimeChecks => "uptime_checks",
            ConnectionKind::FileStorage => "file_storage",
        }
    }

    /// Read the stored text back. Anything else is `None`.
    pub fn parse(text: &str) -> Option<ConnectionKind> {
        Self::ALL.into_iter().find(|k| k.as_str() == text)
    }

    /// Where this kind sits in board order.
    pub fn position(self) -> usize {
        Self::ALL
            .iter()
            .position(|k| *k == self)
            .unwrap_or(usize::MAX)
    }

    /// The group heading the board puts the account under.
    pub fn group(self) -> &'static str {
        match self {
            ConnectionKind::WhatsappBusiness | ConnectionKind::EmailSending => "talking_to_people",
            ConnectionKind::Payfast => "money",
            ConnectionKind::Outscraper | ConnectionKind::LogoDev => "finding_businesses",
            ConnectionKind::AiAccount
            | ConnectionKind::Github
            | ConnectionKind::Cloudflare
            | ConnectionKind::AddressRegistrar
            | ConnectionKind::StockPhotos
            | ConnectionKind::WebsiteForms => "building_and_hosting",
            ConnectionKind::FacebookInstagram | ConnectionKind::GoogleBusinessProfile => {
                "posting_and_listings"
            }
            ConnectionKind::UptimeChecks | ConnectionKind::FileStorage => "keeping_watch",
        }
    }

    /// How the account is reached (decides the badge words on the screen).
    pub fn mode(self) -> Mode {
        match self {
            ConnectionKind::Payfast => Mode::SharedWithColony,
            ConnectionKind::WhatsappBusiness => Mode::LinkedToColony,
            ConnectionKind::AiAccount => Mode::OnTheMac,
            ConnectionKind::FacebookInstagram | ConnectionKind::GoogleBusinessProfile => {
                Mode::ByBrowser
            }
            _ => Mode::Key,
        }
    }
}

impl fmt::Display for ConnectionKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifteen_kinds_in_board_order_round_trip() {
        let names: Vec<_> = ConnectionKind::ALL.iter().map(|k| k.as_str()).collect();
        assert_eq!(
            names,
            [
                "whatsapp_business",
                "email_sending",
                "payfast",
                "outscraper",
                "logo_dev",
                "ai_account",
                "github",
                "cloudflare",
                "address_registrar",
                "stock_photos",
                "website_forms",
                "facebook_instagram",
                "google_business_profile",
                "uptime_checks",
                "file_storage",
            ]
        );
        for (i, kind) in ConnectionKind::ALL.into_iter().enumerate() {
            assert_eq!(ConnectionKind::parse(kind.as_str()), Some(kind));
            assert_eq!(kind.position(), i);
        }
        assert_eq!(ConnectionKind::parse("whatsapp"), None);
        assert_eq!(ConnectionKind::parse("Github"), None);
    }

    #[test]
    fn groups_run_in_board_order_with_the_board_sizes() {
        let mut groups: Vec<(&str, usize)> = Vec::new();
        for kind in ConnectionKind::ALL {
            match groups.last_mut() {
                Some((g, n)) if *g == kind.group() => *n += 1,
                _ => groups.push((kind.group(), 1)),
            }
        }
        assert_eq!(
            groups,
            [
                ("talking_to_people", 2),
                ("money", 1),
                ("finding_businesses", 2),
                ("building_and_hosting", 6),
                ("posting_and_listings", 2),
                ("keeping_watch", 2),
            ]
        );
    }

    #[test]
    fn payfast_is_shared_with_colony_and_the_two_browser_accounts_have_no_key() {
        assert_eq!(ConnectionKind::Payfast.mode(), Mode::SharedWithColony);
        assert_eq!(ConnectionKind::FacebookInstagram.mode(), Mode::ByBrowser);
        assert_eq!(
            ConnectionKind::GoogleBusinessProfile.mode(),
            Mode::ByBrowser
        );
        let keyed = ConnectionKind::ALL
            .into_iter()
            .filter(|k| k.mode() == Mode::Key)
            .count();
        assert_eq!(keyed, 11);
        // WhatsApp keeps its tokens in Colony, so it has no key here and is saved with a connection id.
        assert_eq!(
            ConnectionKind::WhatsappBusiness.mode(),
            Mode::LinkedToColony
        );
        assert_eq!(Mode::LinkedToColony.as_str(), "linked_to_colony");
        assert_eq!(ConnectionKind::AiAccount.mode(), Mode::OnTheMac);
        assert_eq!(Mode::OnTheMac.as_str(), "on_the_mac");
    }

    #[test]
    fn the_stored_check_constraint_lists_exactly_these_kinds() {
        let sql = include_str!("../../../../../migrations/1007_ss_connections.sql");
        for kind in ConnectionKind::ALL {
            assert!(sql.contains(&format!("'{}'", kind.as_str())), "{kind}");
        }
        assert_eq!(sql.matches("('whatsapp_business')").count(), 1);
    }
}
