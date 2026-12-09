//! `manifest.json`: what Designer says it built. Types follow the bundle
//! contract in the Phase 3 plan. Unknown extra keys are tolerated; every key
//! the contract names is required.

use serde::{Deserialize, Serialize};

/// Where a photo came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhotoSource {
    /// Taken from the owner's own web page.
    OwnerPage,
    /// Sent by the owner.
    OwnerUpload,
    /// A Pexels stock photo.
    StockPexels,
    /// Made by an image model.
    Generated,
}

/// One page of the site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    /// Path of the html file inside the bundle.
    pub file: String,
    /// Page title.
    pub title: String,
}

/// One photo used by the site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Photo {
    /// Path of the image inside the bundle.
    pub file: String,
    /// Where it came from.
    pub source: PhotoSource,
    /// True when people are visible in it.
    pub depicts_people: bool,
    /// Designer's claim that it fits the business.
    pub matches_business: bool,
}

/// One of the seven posts for the first week.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Post {
    /// 1 to 7.
    pub n: u32,
    /// The words of the post.
    pub caption: String,
    /// Path of the post image inside the bundle.
    pub image: String,
}

/// One answer of Designer's own check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckResult {
    /// Whether this check passed.
    pub ok: bool,
    /// Optional short note.
    #[serde(default)]
    pub note: Option<String>,
}

/// Designer's five-point self check. All five keys are required.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelfCheck {
    /// Phone, address and name match the facts.
    pub details_match: CheckResult,
    /// Every price came from the owner's own page.
    pub prices_from_own_page: CheckResult,
    /// Photos fit the business.
    pub photos_match_business: CheckResult,
    /// Spelling is right.
    pub spelling: CheckResult,
    /// The site works on a phone.
    pub works_on_phone: CheckResult,
}

/// The whole manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// Contract version, always 1.
    pub version: u32,
    /// The four pages.
    pub pages: Vec<Page>,
    /// Every photo used.
    pub photos: Vec<Photo>,
    /// The posts (seven are required, counted by the checker, not the parser).
    pub posts: Vec<Post>,
    /// Designer's own check.
    pub self_check: SelfCheck,
    /// The four review screenshots.
    pub review_shots: Vec<String>,
    /// True when Designer is not sure of its own work.
    pub unsure: bool,
    /// Which try this bundle is.
    pub tries: u32,
}

/// Posts a week needs.
pub const POSTS_REQUIRED: usize = 7;
/// Pages the contract names.
pub const PAGES_REQUIRED: usize = 4;
/// Review screenshots the contract names, in order.
pub const REVIEW_SHOTS: [&str; 4] = [
    "review/home-390.png",
    "review/prices-390.png",
    "review/gallery-390.png",
    "review/contact-390.png",
];

impl Manifest {
    /// Parse the bytes of `manifest.json`. The error is a short plain sentence.
    pub fn parse(bytes: &[u8]) -> Result<Manifest, String> {
        serde_json::from_slice::<Manifest>(bytes).map_err(|e| e.to_string())
    }

    /// Shape problems the types cannot express. Each is a short plain sentence.
    /// Post count is not here: it has its own finding.
    pub fn shape_problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.version != 1 {
            out.push(format!("version is {}, expected 1", self.version));
        }
        if self.pages.len() != PAGES_REQUIRED {
            out.push(format!(
                "{} pages listed, expected {}",
                self.pages.len(),
                PAGES_REQUIRED
            ));
        }
        if self.pages.iter().any(|p| p.title.trim().is_empty()) {
            out.push("a page has an empty title".to_string());
        }
        if self.review_shots.len() != REVIEW_SHOTS.len() {
            out.push(format!(
                "{} review shots listed, expected {}",
                self.review_shots.len(),
                REVIEW_SHOTS.len()
            ));
        }
        if self.posts.len() == POSTS_REQUIRED {
            let mut seen = [false; POSTS_REQUIRED];
            for p in &self.posts {
                match usize::try_from(p.n) {
                    Ok(n) if (1..=POSTS_REQUIRED).contains(&n) && !seen[n - 1] => {
                        seen[n - 1] = true;
                    }
                    _ => {
                        out.push("posts must be numbered 1 to 7 once each".to_string());
                        break;
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good() -> Vec<u8> {
        std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/good/manifest.json"
        ))
        .unwrap()
    }

    #[test]
    fn good_manifest_parses_clean() {
        let m = Manifest::parse(&good()).unwrap();
        assert!(m.shape_problems().is_empty());
        assert_eq!(m.posts.len(), 7);
    }

    #[test]
    fn photo_without_source_is_refused() {
        let text =
            String::from_utf8(good())
                .unwrap()
                .replacen("\"source\": \"owner_page\",", "", 1);
        assert!(Manifest::parse(text.as_bytes()).is_err());
    }

    #[test]
    fn self_check_missing_a_key_is_refused() {
        let text = String::from_utf8(good())
            .unwrap()
            .replace("\"spelling\": { \"ok\": true },", "");
        assert!(Manifest::parse(text.as_bytes()).is_err());
    }

    #[test]
    fn unknown_source_is_refused() {
        let text = String::from_utf8(good())
            .unwrap()
            .replacen("owner_page", "somewhere_else", 1);
        assert!(Manifest::parse(text.as_bytes()).is_err());
    }
}
