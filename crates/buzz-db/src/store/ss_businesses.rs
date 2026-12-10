//! Signal Story businesses: prospects and leads (`ss_businesses`), as the Leads screens read them.
//!
//! Every function takes a connection so the caller owns the transaction: adding a lead, its stage
//! history line and its activity line commit or roll back together.
//!
//! A prospect is a business Scout found; it becomes a lead when an admin accepts it (`accepted_at`
//! set). A prospect is never listed or counted here: every read repeats `accepted_at IS NOT NULL`.
//!
//! # Cost shape (measured at 500,000 businesses, ten times launch; the PR has the plans)
//!
//! * [`list_leads`]: the tab is one to seven branches (one per stage it covers), each an ordered
//!   scan of the existing `(stage, last_activity_at DESC, id DESC)` index that stops at
//!   `limit + 1` rows, merged and cut to `limit + 1`: at most 7 x 51 index entries. A campaign,
//!   location or opted-out filter turns it into one statement that filters first and sorts the
//!   rows it kept (campaign: the campaign index; location: a scan of the table, about 140 ms;
//!   opted out: the stop list read once into an array, then the unique `wa_id` index).
//! * [`lead_counts`]: one `GROUP BY stage, has_entrepreneur` over the accepted businesses (a
//!   parallel scan, about 120 ms; with a campaign filter, the campaign index). At most 14 groups
//!   come back.
//! * [`whatsapp_status`]: for one page (at most 200 ids), a stop list probe, a thread and message
//!   probe and a list item probe per id, all by equality on an index and run as three set
//!   queries, not one query per row.
//! * [`upsert_prospect`]: one insert (nine unique or ordinary index writes), and on a clash one
//!   union of three unique-index probes.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgConnection, Postgres, QueryBuilder};
use uuid::Uuid;

/// Where a business came from. The text is what `ss_businesses.source` stores.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Scout found it.
    Scout,
    /// An admin typed it in.
    Manual,
    /// It asked for a website itself.
    Website,
    /// An entrepreneur brought it.
    EntrepreneurLink,
}

impl Source {
    /// The stored text.
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Scout => "scout",
            Source::Manual => "manual",
            Source::Website => "website",
            Source::EntrepreneurLink => "entrepreneur_link",
        }
    }
}

/// Who accepted a new business as a lead the moment it was inserted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcceptedBy {
    /// An admin did.
    Admin(Uuid),
    /// The system did (no admin).
    System,
}

/// One business to add. Only `name` and `source` are required.
#[derive(Debug, Clone)]
pub struct ProspectIn {
    /// Business name, 1 to 200 characters once trimmed.
    pub name: String,
    /// The person to ask for.
    pub contact_name: Option<String>,
    /// The WhatsApp number as digits (already normalised), unique when set.
    pub wa_id: Option<String>,
    /// Email address.
    pub email: Option<String>,
    /// Website address.
    pub website: Option<String>,
    /// The industry id.
    pub industry_id: Option<String>,
    /// The business type id.
    pub business_type_id: Option<String>,
    /// Where it is, as written.
    pub location: Option<String>,
    /// The normalised place used to tell two businesses with one name apart. When `None` the
    /// normalised `location` is used.
    pub area_key: Option<String>,
    /// The Google place id, unique when set.
    pub google_place_id: Option<String>,
    /// Google rating times 100.
    pub rating_hundredths: Option<i32>,
    /// Number of Google reviews.
    pub review_count: Option<i32>,
    /// Where it came from.
    pub source: Source,
    /// The campaign that found it.
    pub campaign_id: Option<Uuid>,
    /// Fit score 0 to 100.
    pub fit_score: Option<i16>,
    /// The fit signals, a JSON array.
    pub fit_signals: Value,
    /// `Some` inserts it already accepted as a lead; `None` leaves it a prospect.
    pub accepted_by: Option<AcceptedBy>,
    /// Language code, `en` when `None`.
    pub language: Option<String>,
}

impl ProspectIn {
    /// A business with only a name and a source; every other field empty.
    pub fn new(name: impl Into<String>, source: Source) -> Self {
        Self {
            name: name.into(),
            contact_name: None,
            wa_id: None,
            email: None,
            website: None,
            industry_id: None,
            business_type_id: None,
            location: None,
            area_key: None,
            google_place_id: None,
            rating_hundredths: None,
            review_count: None,
            source,
            campaign_id: None,
            fit_score: None,
            fit_signals: Value::Array(Vec::new()),
            accepted_by: None,
            language: None,
        }
    }
}

/// What [`upsert_prospect`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Upserted {
    /// The business: the new row, or the one that already had this number, place or name.
    pub id: Uuid,
    /// `true` when this call inserted it.
    pub created: bool,
    /// Whether the business is a lead (accepted). For a new row, whether it was inserted accepted.
    pub accepted: bool,
}

/// Lower-case letters and digits of `text`, words joined by one space: "  Sunrise  Upholstery!" and
/// "sunrise upholstery" are the same. Used for the name and area part of the dedupe key.
pub fn normalise_key_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut gap = false;
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.extend(ch.to_lowercase());
        } else {
            gap = true;
        }
    }
    out
}

/// The `dedupe_key` of a business: its normalised name and place. (Its number and Google place
/// have their own unique indexes.)
pub fn dedupe_key(name: &str, area: &str) -> String {
    format!("{}|{}", normalise_key_text(name), normalise_key_text(area))
}

/// Insert a business, or find the one that is already there.
///
/// A business is the same business when it has the same number, the same Google place or the same
/// normalised name and place; the three unique indexes refuse a second row, so this is safe when
/// two callers add the same business at once (the loser finds the winner's row). An existing row
/// is returned unchanged: nothing is overwritten and no stage history is written (the caller
/// writes the history line of a business it created).
pub async fn upsert_prospect(
    conn: &mut PgConnection,
    input: &ProspectIn,
) -> Result<Upserted, sqlx::Error> {
    let area = input
        .area_key
        .as_deref()
        .or(input.location.as_deref())
        .unwrap_or("");
    let key = dedupe_key(&input.name, area);
    let (accepted, accepted_by) = match input.accepted_by {
        Some(AcceptedBy::Admin(id)) => (true, Some(id)),
        Some(AcceptedBy::System) => (true, None),
        None => (false, None),
    };
    // A given area key is stored as it is; otherwise the normalised location is the area key.
    let area_key = input
        .area_key
        .clone()
        .unwrap_or_else(|| normalise_key_text(area));
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO ss_businesses \
             (name, contact_name, wa_id, email, website, industry_id, business_type_id, location, \
              area_key, google_place_id, dedupe_key, rating_hundredths, review_count, source, \
              campaign_id, fit_score, fit_signals, accepted_at, accepted_by, language) \
         VALUES (btrim($1), $2, $3, $4, $5, $6, $7, $8, nullif($9, ''), $10, $11, $12, $13, $14, \
                 $15, $16, $17, CASE WHEN $18 THEN now() END, $19, coalesce($20, 'en')) \
         ON CONFLICT DO NOTHING \
         RETURNING id",
    )
    .bind(&input.name)
    .bind(&input.contact_name)
    .bind(&input.wa_id)
    .bind(&input.email)
    .bind(&input.website)
    .bind(&input.industry_id)
    .bind(&input.business_type_id)
    .bind(&input.location)
    .bind(&area_key)
    .bind(&input.google_place_id)
    .bind(&key)
    .bind(input.rating_hundredths)
    .bind(input.review_count)
    .bind(input.source.as_str())
    .bind(input.campaign_id)
    .bind(input.fit_score)
    .bind(&input.fit_signals)
    .bind(accepted)
    .bind(accepted_by)
    .bind(&input.language)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(id) = inserted {
        return Ok(Upserted {
            id,
            created: true,
            accepted,
        });
    }
    // The number, the place or the name clashed: find that row. Number first, then place, then name.
    let (id, accepted): (Uuid, bool) = sqlx::query_as(
        "SELECT id, accepted_at IS NOT NULL FROM ( \
             SELECT id, accepted_at, 1 AS rank FROM ss_businesses WHERE wa_id = $1 \
             UNION ALL \
             SELECT id, accepted_at, 2 FROM ss_businesses WHERE google_place_id = $2 \
             UNION ALL \
             SELECT id, accepted_at, 3 FROM ss_businesses WHERE dedupe_key = $3 \
         ) found ORDER BY rank LIMIT 1",
    )
    .bind(&input.wa_id)
    .bind(&input.google_place_id)
    .bind(&key)
    .fetch_one(&mut *conn)
    .await?;
    Ok(Upserted {
        id,
        created: false,
        accepted,
    })
}

/// Turn an existing prospect into a lead: set `accepted_at` and `accepted_by` and fill the fields
/// it has none of from `input`. The lead's last activity is now, so a lead just added by hand is
/// at the top of the list, which sorts by newest activity. Returns `false` when the business is already a lead (or gone).
/// A number that another business already holds fails with a unique violation on `wa_id`.
pub async fn accept_prospect(
    conn: &mut PgConnection,
    id: Uuid,
    by: Uuid,
    input: &ProspectIn,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE ss_businesses SET accepted_at = now(), accepted_by = $2, last_activity_at = now(), \
             contact_name = coalesce(contact_name, $3), email = coalesce(email, $4), \
             website = coalesce(website, $5), industry_id = coalesce(industry_id, $6), \
             location = coalesce(location, $7), wa_id = coalesce(wa_id, $8) \
         WHERE id = $1 AND accepted_at IS NULL",
    )
    .bind(id)
    .bind(by)
    .bind(&input.contact_name)
    .bind(&input.email)
    .bind(&input.website)
    .bind(&input.industry_id)
    .bind(&input.location)
    .bind(&input.wa_id)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    Ok(done == 1)
}

/// The lead that holds this WhatsApp number, if any (a unique index probe).
pub async fn lead_id_by_wa_id(
    conn: &mut PgConnection,
    wa_id: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT id FROM ss_businesses WHERE wa_id = $1")
        .bind(wa_id)
        .fetch_optional(&mut *conn)
        .await
}

/// One tab of the Leads list. The seven tabs partition the leads: each lead is in exactly one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// Every lead.
    All,
    /// Not contacted, with no entrepreneur.
    NotContacted,
    /// Offer sent, with no entrepreneur.
    OfferSent,
    /// Said Build it, with no entrepreneur.
    SaidBuildIt,
    /// Preview sent or Opened, not paying, with no entrepreneur.
    PreviewSent,
    /// An entrepreneur has it and it is neither Paying nor Lost.
    WithEntrepreneur,
    /// Paying, whoever has it.
    Paying,
    /// Lost, whoever has it.
    Lost,
}

impl Tab {
    /// Parse the camelCase name the API uses (the empty text is `All`).
    pub fn parse(text: &str) -> Option<Tab> {
        Some(match text {
            "" | "all" => Tab::All,
            "notContacted" => Tab::NotContacted,
            "offerSent" => Tab::OfferSent,
            "saidBuildIt" => Tab::SaidBuildIt,
            "previewSent" => Tab::PreviewSent,
            "withEntrepreneur" => Tab::WithEntrepreneur,
            "paying" => Tab::Paying,
            "lost" => Tab::Lost,
            _ => return None,
        })
    }

    /// The tab a lead is shown under, from its stored stage and whether an entrepreneur has it.
    pub fn of(stage: &str, has_entrepreneur: bool) -> Tab {
        match (stage, has_entrepreneur) {
            ("paying", _) => Tab::Paying,
            ("lost", _) => Tab::Lost,
            (_, true) => Tab::WithEntrepreneur,
            ("not_contacted", false) => Tab::NotContacted,
            ("offer_sent", false) => Tab::OfferSent,
            ("said_build_it", false) => Tab::SaidBuildIt,
            _ => Tab::PreviewSent,
        }
    }

    /// The camelCase name the API uses.
    pub fn as_str(self) -> &'static str {
        match self {
            Tab::All => "all",
            Tab::NotContacted => "notContacted",
            Tab::OfferSent => "offerSent",
            Tab::SaidBuildIt => "saidBuildIt",
            Tab::PreviewSent => "previewSent",
            Tab::WithEntrepreneur => "withEntrepreneur",
            Tab::Paying => "paying",
            Tab::Lost => "lost",
        }
    }

    /// The row predicates (one per index branch) whose union is this tab. Each is a fixed text
    /// over the columns of `ss_businesses`; nothing user-supplied is ever put into it.
    fn branches(self) -> &'static [&'static str] {
        match self {
            Tab::All => &[
                "stage = 'not_contacted'",
                "stage = 'offer_sent'",
                "stage = 'said_build_it'",
                "stage = 'preview_sent'",
                "stage = 'opened_not_paying'",
                "stage = 'paying'",
                "stage = 'lost'",
            ],
            Tab::NotContacted => &["stage = 'not_contacted' AND entrepreneur_id IS NULL"],
            Tab::OfferSent => &["stage = 'offer_sent' AND entrepreneur_id IS NULL"],
            Tab::SaidBuildIt => &["stage = 'said_build_it' AND entrepreneur_id IS NULL"],
            Tab::PreviewSent => &[
                "stage = 'preview_sent' AND entrepreneur_id IS NULL",
                "stage = 'opened_not_paying' AND entrepreneur_id IS NULL",
            ],
            Tab::WithEntrepreneur => {
                &["entrepreneur_id IS NOT NULL AND stage NOT IN ('paying', 'lost')"]
            }
            Tab::Paying => &["stage = 'paying'"],
            Tab::Lost => &["stage = 'lost'"],
        }
    }
}

/// What a lead's WhatsApp conversation looks like, one word. Priority: opted out, then replied,
/// then in a batch, then sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Whatsapp {
    /// The number is on the stop list.
    OptedOut,
    /// The owner wrote back.
    Replied,
    /// It sits on a daily list that has not finished.
    InBatch,
    /// We sent something and heard nothing.
    Sent,
}

impl Whatsapp {
    /// Parse the camelCase name the API uses.
    pub fn parse(text: &str) -> Option<Whatsapp> {
        Some(match text {
            "optedOut" => Whatsapp::OptedOut,
            "replied" => Whatsapp::Replied,
            "inBatch" => Whatsapp::InBatch,
            "sent" => Whatsapp::Sent,
            _ => return None,
        })
    }

    /// The camelCase name the API uses.
    pub fn as_str(self) -> &'static str {
        match self {
            Whatsapp::OptedOut => "optedOut",
            Whatsapp::Replied => "replied",
            Whatsapp::InBatch => "inBatch",
            Whatsapp::Sent => "sent",
        }
    }
}

// The four facts a WhatsApp status is made of, as predicates over `ss_businesses` aliased `b`.
const STOPPED: &str =
    "EXISTS (SELECT 1 FROM ss_stop_list s WHERE s.wa_id = b.wa_id AND s.removed_at IS NULL)";
const STOPPED_SET: &str =
    "b.wa_id = ANY (ARRAY(SELECT s.wa_id FROM ss_stop_list s WHERE s.removed_at IS NULL))";
// The lead's message flags are kept by a trigger on ss_messages (migration 1110): a list or a
// count never reads the messages.
const HAS_REPLY: &str = "b.wa_has_inbound";
const HAS_SENT: &str = "b.wa_has_outbound";
const IN_BATCH: &str =
    "EXISTS (SELECT 1 FROM ss_daily_list_items i JOIN ss_daily_lists l ON l.id = i.list_id \
     WHERE i.business_id = b.id AND i.state IN ('candidate', 'kept', 'queued') \
       AND l.status IN ('drafting', 'needs_ok', 'approved', 'held', 'sending'))";

impl Whatsapp {
    /// The predicate over a business aliased `b` that holds when this is the status shown.
    fn predicate(self) -> String {
        match self {
            // The stop list read once into an array, then one index probe per entry on the unique
            // wa_id index: the work is the stop list, not the leads. (The per row EXISTS form walks
            // every lead of the tab when nobody is opted out: 1.4 s at 500,000 leads.)
            Whatsapp::OptedOut => STOPPED_SET.to_owned(),
            Whatsapp::Replied => format!("NOT {STOPPED} AND {HAS_REPLY}"),
            Whatsapp::InBatch => format!("NOT {STOPPED} AND NOT {HAS_REPLY} AND {IN_BATCH}"),
            Whatsapp::Sent => {
                format!("NOT {STOPPED} AND NOT {HAS_REPLY} AND NOT {IN_BATCH} AND {HAS_SENT}")
            }
        }
    }
}

/// The filters of the Leads list besides the tab.
#[derive(Debug, Clone, Default)]
pub struct LeadFilter {
    /// Only leads a campaign found.
    pub campaign: Option<Uuid>,
    /// Only leads whose `location` is exactly this (compared after lower-casing both sides).
    pub location: Option<String>,
    /// Only leads showing this WhatsApp status.
    pub whatsapp: Option<Whatsapp>,
}

/// A keyset position: the last row of the previous page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct After {
    /// Its `last_activity_at`.
    pub last_activity_at: DateTime<Utc>,
    /// Its id.
    pub id: Uuid,
}

/// One row of the Leads list.
#[derive(Debug, Clone, FromRow)]
pub struct LeadRow {
    /// The lead's id.
    pub id: Uuid,
    /// Business name.
    pub name: String,
    /// The person to ask for.
    pub contact_name: Option<String>,
    /// The WhatsApp number, digits.
    pub wa_id: Option<String>,
    /// Where it is.
    pub location: Option<String>,
    /// The industry id.
    pub industry_id: Option<String>,
    /// The stored stage.
    pub stage: String,
    /// When it entered that stage.
    pub stage_changed_at: DateTime<Utc>,
    /// When anything last happened to it (the list's sort key).
    pub last_activity_at: DateTime<Utc>,
    /// The entrepreneur who has it, if any.
    pub entrepreneur_id: Option<Uuid>,
    /// The campaign that found it, if any.
    pub campaign_id: Option<Uuid>,
    /// Fit score 0 to 100.
    pub fit_score: Option<i16>,
}

const ROW_COLUMNS: &str =
    "b.id, b.name, b.contact_name, b.wa_id, b.location, b.industry_id, b.stage, \
     b.stage_changed_at, b.last_activity_at, b.entrepreneur_id, b.campaign_id, b.fit_score";

/// The filters as extra `AND` terms on a business aliased `b`.
fn push_filters(q: &mut QueryBuilder<Postgres>, filter: &LeadFilter) {
    if let Some(campaign) = filter.campaign {
        q.push(" AND b.campaign_id = ").push_bind(campaign);
    }
    if let Some(location) = &filter.location {
        q.push(" AND lower(b.location) = ")
            .push_bind(location.to_lowercase());
    }
    if let Some(whatsapp) = filter.whatsapp {
        q.push(" AND (").push(whatsapp.predicate()).push(")");
    }
}

/// One page of leads, newest activity first, at most `limit` rows plus one extra (the caller
/// drops it and uses it to know there is a next page).
pub async fn list_leads(
    conn: &mut PgConnection,
    tab: Tab,
    filter: &LeadFilter,
    after: Option<After>,
    limit: i64,
) -> Result<Vec<LeadRow>, sqlx::Error> {
    list_query("", tab, filter, after, limit)
        .build_query_as::<LeadRow>()
        .fetch_all(&mut *conn)
        .await
}

/// The plan of [`list_leads`] (`EXPLAIN (ANALYZE, BUFFERS)`), one line per row. For the speed
/// checks: it runs the very statement the list runs.
pub async fn explain_list_leads(
    conn: &mut PgConnection,
    tab: Tab,
    filter: &LeadFilter,
    after: Option<After>,
    limit: i64,
) -> Result<Vec<String>, sqlx::Error> {
    list_query("EXPLAIN (ANALYZE, BUFFERS) ", tab, filter, after, limit)
        .build_query_scalar::<String>()
        .fetch_all(&mut *conn)
        .await
}

fn list_query(
    prefix: &str,
    tab: Tab,
    filter: &LeadFilter,
    after: Option<After>,
    limit: i64,
) -> QueryBuilder<Postgres> {
    let take = limit + 1;
    // The opted-out filter reads the stop list into an array once per statement, so it must be one
    // statement, not seven branches that would each read it.
    let narrowed = filter.campaign.is_some()
        || filter.location.is_some()
        || matches!(filter.whatsapp, Some(Whatsapp::OptedOut));
    let branches = tab.branches();
    let mut q: QueryBuilder<Postgres> = QueryBuilder::new(prefix);
    // Unfiltered, each branch walks its stage's index in order and stops at `take`, and the
    // branches are merged. With a campaign or location the filter picks the few rows to sort,
    // so the branches are one OR'd predicate and the planner sorts those rows.
    let groups: Vec<String> = if narrowed || branches.len() == 1 {
        vec![branches
            .iter()
            .map(|b| format!("({b})"))
            .collect::<Vec<_>>()
            .join(" OR ")]
    } else {
        branches.iter().map(|b| (*b).to_owned()).collect()
    };
    let several = groups.len() > 1;
    if several {
        q.push("SELECT * FROM (");
    }
    for (n, group) in groups.iter().enumerate() {
        if n > 0 {
            q.push(" UNION ALL ");
        }
        if several {
            q.push("(");
        }
        q.push("SELECT ")
            .push(ROW_COLUMNS)
            .push(" FROM ss_businesses b WHERE b.accepted_at IS NOT NULL AND (");
        q.push(group).push(")");
        push_filters(&mut q, filter);
        if let Some(after) = after {
            q.push(" AND (b.last_activity_at, b.id) < (")
                .push_bind(after.last_activity_at)
                .push(", ")
                .push_bind(after.id)
                .push(")");
        }
        q.push(" ORDER BY b.last_activity_at DESC, b.id DESC LIMIT ")
            .push_bind(take);
        if several {
            q.push(")");
        }
    }
    if several {
        q.push(") merged ORDER BY last_activity_at DESC, id DESC LIMIT ")
            .push_bind(take);
    }
    q
}

/// Lead counts by tab. The seven tabs add up to `all`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    /// Every lead.
    pub all: i64,
    /// Not contacted, no entrepreneur.
    pub not_contacted: i64,
    /// Offer sent, no entrepreneur.
    pub offer_sent: i64,
    /// Said Build it, no entrepreneur.
    pub said_build_it: i64,
    /// Preview sent or Opened, not paying, no entrepreneur.
    pub preview_sent: i64,
    /// With an entrepreneur and not Paying or Lost.
    pub with_entrepreneur: i64,
    /// Paying.
    pub paying: i64,
    /// Lost.
    pub lost: i64,
}

/// Count the leads of every tab in one grouped query. The filters apply to the counts too, so a
/// tab's number is how many rows that tab would list.
pub async fn lead_counts(
    conn: &mut PgConnection,
    filter: &LeadFilter,
) -> Result<Counts, sqlx::Error> {
    let groups: Vec<(String, bool, i64)> = counts_query("", filter)
        .build_query_as()
        .fetch_all(&mut *conn)
        .await?;
    let mut counts = Counts::default();
    for (stage, has_entrepreneur, n) in groups {
        counts.all += n;
        match Tab::of(&stage, has_entrepreneur) {
            Tab::NotContacted => counts.not_contacted += n,
            Tab::OfferSent => counts.offer_sent += n,
            Tab::SaidBuildIt => counts.said_build_it += n,
            Tab::PreviewSent => counts.preview_sent += n,
            Tab::WithEntrepreneur => counts.with_entrepreneur += n,
            Tab::Paying => counts.paying += n,
            Tab::Lost => counts.lost += n,
            Tab::All => {}
        }
    }
    Ok(counts)
}

/// The plan of [`lead_counts`] (`EXPLAIN (ANALYZE, BUFFERS)`), one line per row.
pub async fn explain_lead_counts(
    conn: &mut PgConnection,
    filter: &LeadFilter,
) -> Result<Vec<String>, sqlx::Error> {
    counts_query("EXPLAIN (ANALYZE, BUFFERS) ", filter)
        .build_query_scalar::<String>()
        .fetch_all(&mut *conn)
        .await
}

/// The counts as two grouped branches, the leads with no entrepreneur and the leads with one, so
/// each branch is an index only scan of its own small partial index (migration 1110).
fn counts_query(prefix: &str, filter: &LeadFilter) -> QueryBuilder<Postgres> {
    let mut q: QueryBuilder<Postgres> = QueryBuilder::new(prefix);
    for (n, (has_entrepreneur, test)) in [(false, "IS NULL"), (true, "IS NOT NULL")]
        .into_iter()
        .enumerate()
    {
        if n > 0 {
            q.push(" UNION ALL ");
        }
        q.push(format!(
            "SELECT b.stage, {has_entrepreneur} AS has_entrepreneur, count(*) AS n \
             FROM ss_businesses b \
             WHERE b.accepted_at IS NOT NULL AND b.entrepreneur_id {test}"
        ));
        push_filters(&mut q, filter);
        q.push(" GROUP BY b.stage");
    }
    q
}

/// The WhatsApp status of each business in `ids` that has one: one set query over the ids (a
/// page), whatever the table sizes.
pub async fn whatsapp_status(
    conn: &mut PgConnection,
    ids: &[Uuid],
) -> Result<Vec<(Uuid, Whatsapp)>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<(Uuid, bool, bool, bool, bool)> = sqlx::query_as(
        "WITH pick AS (SELECT id, wa_id, wa_has_inbound, wa_has_outbound FROM ss_businesses \
                       WHERE id = ANY($1)), \
              stopped AS (SELECT DISTINCT p.id FROM pick p \
                          JOIN ss_stop_list s ON s.wa_id = p.wa_id AND s.removed_at IS NULL), \
              batched AS (SELECT DISTINCT i.business_id AS id \
                          FROM ss_daily_list_items i JOIN ss_daily_lists l ON l.id = i.list_id \
                          WHERE i.business_id = ANY($1) \
                            AND i.state IN ('candidate', 'kept', 'queued') \
                            AND l.status IN ('drafting', 'needs_ok', 'approved', 'held', 'sending')) \
         SELECT p.id, \
                s.id IS NOT NULL, \
                p.wa_has_inbound, \
                bt.id IS NOT NULL, \
                p.wa_has_outbound \
         FROM pick p \
         LEFT JOIN stopped s ON s.id = p.id \
         LEFT JOIN batched bt ON bt.id = p.id",
    )
    .bind(ids)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, stopped, replied, batched, sent)| {
            let status = if stopped {
                Whatsapp::OptedOut
            } else if replied {
                Whatsapp::Replied
            } else if batched {
                Whatsapp::InBatch
            } else if sent {
                Whatsapp::Sent
            } else {
                return None;
            };
            Some((id, status))
        })
        .collect())
}

/// One lead in full.
#[derive(Debug, Clone, FromRow)]
pub struct LeadDetail {
    /// The lead's id.
    pub id: Uuid,
    /// Business name.
    pub name: String,
    /// The person to ask for.
    pub contact_name: Option<String>,
    /// The WhatsApp number, digits.
    pub wa_id: Option<String>,
    /// Email address.
    pub email: Option<String>,
    /// Website address.
    pub website: Option<String>,
    /// The industry id.
    pub industry_id: Option<String>,
    /// The business type id.
    pub business_type_id: Option<String>,
    /// Where it is.
    pub location: Option<String>,
    /// How it was found.
    pub source: String,
    /// The campaign that found it.
    pub campaign_id: Option<Uuid>,
    /// That campaign's name.
    pub campaign_name: Option<String>,
    /// Fit score 0 to 100.
    pub fit_score: Option<i16>,
    /// The fit signals.
    pub fit_signals: Value,
    /// Google rating times 100.
    pub rating_hundredths: Option<i32>,
    /// Number of Google reviews.
    pub review_count: Option<i32>,
    /// The stored stage.
    pub stage: String,
    /// When it entered that stage.
    pub stage_changed_at: DateTime<Utc>,
    /// When anything last happened to it.
    pub last_activity_at: DateTime<Utc>,
    /// Why it was lost.
    pub lost_reason: Option<String>,
    /// The entrepreneur who has it.
    pub entrepreneur_id: Option<Uuid>,
    /// When it was found.
    pub created_at: DateTime<Utc>,
    /// When it became a lead.
    pub accepted_at: Option<DateTime<Utc>>,
    /// Language code.
    pub language: String,
}

/// One lead, or `None` when there is no such lead (a prospect is not a lead). Two primary key
/// probes (the business, then its campaign).
pub async fn get_lead(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<LeadDetail>, sqlx::Error> {
    sqlx::query_as(
        "SELECT b.id, b.name, b.contact_name, b.wa_id, b.email, b.website, b.industry_id, \
                b.business_type_id, b.location, b.source, b.campaign_id, c.name AS campaign_name, \
                b.fit_score, b.fit_signals, b.rating_hundredths, b.review_count, b.stage, \
                b.stage_changed_at, b.last_activity_at, b.lost_reason, b.entrepreneur_id, \
                b.created_at, b.accepted_at, b.language \
         FROM ss_businesses b LEFT JOIN ss_campaigns c ON c.id = b.campaign_id \
         WHERE b.id = $1 AND b.accepted_at IS NOT NULL",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_text_ignores_case_punctuation_and_spacing() {
        assert_eq!(
            normalise_key_text("  Sunrise   Upholstery! "),
            "sunrise upholstery"
        );
        assert_eq!(
            normalise_key_text("SUNRISE-upholstery"),
            "sunrise upholstery"
        );
        assert_eq!(normalise_key_text("Caf\u{e9}  Zulu"), "caf\u{e9} zulu");
        assert_eq!(normalise_key_text("!!!"), "");
        assert_eq!(
            dedupe_key("Sunrise Upholstery", "Soweto"),
            dedupe_key(" sunrise  upholstery.", "SOWETO ")
        );
        assert_ne!(
            dedupe_key("Sunrise Upholstery", "Soweto"),
            dedupe_key("Sunrise Upholstery", "Tembisa")
        );
    }

    #[test]
    fn tabs_parse_and_round_trip() {
        for tab in [
            Tab::All,
            Tab::NotContacted,
            Tab::OfferSent,
            Tab::SaidBuildIt,
            Tab::PreviewSent,
            Tab::WithEntrepreneur,
            Tab::Paying,
            Tab::Lost,
        ] {
            assert_eq!(Tab::parse(tab.as_str()), Some(tab));
        }
        assert_eq!(Tab::parse(""), Some(Tab::All));
        assert_eq!(Tab::parse("offer_sent"), None);
        assert_eq!(Tab::parse("nope"), None);
    }

    #[test]
    fn every_lead_is_in_exactly_one_tab() {
        for stage in [
            "not_contacted",
            "offer_sent",
            "said_build_it",
            "preview_sent",
            "opened_not_paying",
            "paying",
            "lost",
        ] {
            for ent in [false, true] {
                let tab = Tab::of(stage, ent);
                let expected = match (stage, ent) {
                    ("paying", _) => Tab::Paying,
                    ("lost", _) => Tab::Lost,
                    (_, true) => Tab::WithEntrepreneur,
                    ("not_contacted", _) => Tab::NotContacted,
                    ("offer_sent", _) => Tab::OfferSent,
                    ("said_build_it", _) => Tab::SaidBuildIt,
                    _ => Tab::PreviewSent,
                };
                assert_eq!(tab, expected, "{stage} {ent}");
            }
        }
    }

    #[test]
    fn whatsapp_names_round_trip() {
        for w in [
            Whatsapp::OptedOut,
            Whatsapp::Replied,
            Whatsapp::InBatch,
            Whatsapp::Sent,
        ] {
            assert_eq!(Whatsapp::parse(w.as_str()), Some(w));
        }
        assert_eq!(Whatsapp::parse("none"), None);
    }
}
