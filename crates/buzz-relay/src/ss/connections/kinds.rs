//! The 15 kinds of connection, in the order the Connections board draws them, with the words the
//! board shows for each. The order and the words are code, not data: the table only holds state.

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
}

impl Mode {
    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Key => "key",
            Mode::SharedWithColony => "shared_with_colony",
            Mode::ByBrowser => "by_browser",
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

    /// The account's name as the board writes it.
    pub fn name(self) -> &'static str {
        match self {
            ConnectionKind::WhatsappBusiness => "WhatsApp Business",
            ConnectionKind::EmailSending => "Email sending",
            ConnectionKind::Payfast => "PayFast",
            ConnectionKind::Outscraper => "Outscraper",
            ConnectionKind::LogoDev => "Logo.dev",
            ConnectionKind::AiAccount => "AI account",
            ConnectionKind::Github => "GitHub",
            ConnectionKind::Cloudflare => "Cloudflare",
            ConnectionKind::AddressRegistrar => "Address registrar",
            ConnectionKind::StockPhotos => "Pexels and Pixabay",
            ConnectionKind::WebsiteForms => "Website forms",
            ConnectionKind::FacebookInstagram => "Facebook and Instagram",
            ConnectionKind::GoogleBusinessProfile => "Google Business Profile",
            ConnectionKind::UptimeChecks => "Uptime checks",
            ConnectionKind::FileStorage => "File storage",
        }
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

    /// "Used for", as the board writes it.
    pub fn used_for(self) -> &'static str {
        match self {
            ConnectionKind::WhatsappBusiness => "Offers, notices, sign in codes",
            ConnectionKind::EmailSending => "Sign in links, invoices",
            ConnectionKind::Payfast => "Payments, debit orders, refunds",
            ConnectionKind::Outscraper => "Searching Google Maps",
            ConnectionKind::LogoDev => "Business logos in lists",
            ConnectionKind::AiAccount => "The thinking behind every agent",
            ConnectionKind::Github => "Each website, with its history",
            ConnectionKind::Cloudflare => "Hosting, addresses, certificates",
            ConnectionKind::AddressRegistrar => "Buying .co.za addresses",
            ConnectionKind::StockPhotos => "Stock photos",
            ConnectionKind::WebsiteForms => "Enquiries from client websites",
            ConnectionKind::FacebookInstagram => "Posting for clients",
            ConnectionKind::GoogleBusinessProfile => "Google care: reviews and listing",
            ConnectionKind::UptimeChecks => "Tells us when a client website is down",
            ConnectionKind::FileStorage => "Client photos, website backups",
        }
    }

    /// "Used by", as the board writes it.
    pub fn used_by(self) -> &'static str {
        match self {
            ConnectionKind::WhatsappBusiness => "Four agents",
            ConnectionKind::EmailSending | ConnectionKind::Payfast => "Bookkeeper",
            ConnectionKind::Outscraper | ConnectionKind::LogoDev => "Scout",
            ConnectionKind::AiAccount => "All seven",
            ConnectionKind::Github
            | ConnectionKind::Cloudflare
            | ConnectionKind::AddressRegistrar => "Designer",
            ConnectionKind::StockPhotos => "Designer, Publisher",
            ConnectionKind::WebsiteForms
            | ConnectionKind::GoogleBusinessProfile
            | ConnectionKind::UptimeChecks => "Success",
            ConnectionKind::FacebookInstagram => "Publisher",
            ConnectionKind::FileStorage => "All",
        }
    }

    /// How the account is reached (decides the badge words on the screen).
    pub fn mode(self) -> Mode {
        match self {
            ConnectionKind::Payfast => Mode::SharedWithColony,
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
        assert_eq!(keyed, 12);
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
