//! PostgreSQL-backed tests for hire lifecycle records through production handlers.
//!
//! Focused cases drive the relevant lifecycle transitions and read back what
//! the transaction stored.

use super::*;

use std::time::Duration;

use buzz_core::company_access::{AccessAction, AccessOp};
use buzz_core::company_duties::{validate_duty_head, DutyHead, DutyStatus};
use buzz_core::company_functions::{
    CompanyFunction, FunctionAction, FunctionActionKind, FunctionHead, SlotState,
};
use buzz_core::company_members::member_d_tag;
use buzz_core::company_records::{
    ask_d_tag, goal_d_tag, AskAction, AskActionKind, AskCategory, AskRecord, AskSubject,
    AskSubjectKind, AskThreadStart, AskType, GoalAction, GoalActionKind, GoalHead, GoalRecord,
    GoalStatus, HireRolePack, HireTool, HireToolRisk, RoleDutyTemplate, RoleOnHire,
    DEFAULT_HIRE_TIME_ZONE, HIRE_GOAL_DEFAULT_DONE_CONDITION, PLAN_CHECK_DUTY_INSTRUCTIONS,
    PLAN_CHECK_DUTY_SCHEDULE, PLAN_CHECK_DUTY_TITLE,
};
use buzz_core::kind::{
    KIND_ASK_ACTION, KIND_DUTY_HEAD, KIND_GOAL_ACTION, KIND_GOAL_HEAD, KIND_MEMBER_POSITION_HEAD,
};
use buzz_db::channel::{ChannelType, ChannelVisibility};
use buzz_db::channel_members::MemberRole;
use buzz_workflow::schema::{ActionDef, TriggerDef, WorkflowDef};
use nostr::Keys;
use serde::Deserialize;

static HIRE_DB_TEST_LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();

const OWNS: &str = "Show up well on social media every week";
const ROLE_DUTY_TITLE: &str = "Next week's posts";

struct Fixture {
    pool: sqlx::PgPool,
    state: Arc<AppState>,
    tenant: TenantContext,
    _serial_guard: tokio::sync::MutexGuard<'static, ()>,
    owner: Keys,
    employee: Keys,
    channel_id: Uuid,
}

async fn fixture() -> Fixture {
    fixture_with_employee_ownership(true, true, true).await
}

/// Builds a community with a private home channel. Either party can be left
/// out of the channel, and the employee can be registered after approval.
async fn fixture_with(employee_in_channel: bool, owner_in_channel: bool) -> Fixture {
    fixture_with_employee_ownership(employee_in_channel, owner_in_channel, true).await
}

async fn fixture_without_employee_owner() -> Fixture {
    fixture_with_employee_ownership(true, true, false).await
}

async fn fixture_with_employee_ownership(
    employee_in_channel: bool,
    owner_in_channel: bool,
    employee_owned_by_owner: bool,
) -> Fixture {
    let serial_guard = HIRE_DB_TEST_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;
    let database_url = std::env::var("BUZZ_TEST_DATABASE_URL")
        .expect("BUZZ_TEST_DATABASE_URL must name the disposable test database");
    let pool = sqlx::PgPool::connect(&database_url)
        .await
        .expect("connect to the disposable test database");
    let state = crate::state::tests::test_state_with_database_url_and_acquire_timeout(
        &database_url,
        Duration::from_secs(10),
    )
    .await;
    let community_uuid = Uuid::new_v4();
    let host = format!("company-hires-{}.test", community_uuid.simple());
    sqlx::query("INSERT INTO communities (id, host) VALUES ($1, $2)")
        .bind(community_uuid)
        .bind(&host)
        .execute(&pool)
        .await
        .expect("insert test community");
    let tenant = TenantContext::resolved(CommunityId::from_uuid(community_uuid), host);
    let community = tenant.community();
    let owner = Keys::generate();
    let employee = Keys::generate();
    let channel_creator = if owner_in_channel {
        owner.clone()
    } else {
        Keys::generate()
    };
    for keys in [&owner, &employee, &channel_creator] {
        state
            .db
            .ensure_user(community, &keys.public_key().to_bytes())
            .await
            .expect("ensure identity");
    }
    state
        .db
        .add_relay_member(community, &owner.public_key().to_hex(), "owner", None)
        .await
        .expect("add community owner");
    if employee_owned_by_owner {
        assert!(
            state
                .db
                .set_agent_owner(
                    community,
                    &employee.public_key().to_bytes(),
                    &owner.public_key().to_bytes(),
                )
                .await
                .expect("bind the managed employee"),
            "the employee is owned by the owner"
        );
    }
    let channel = state
        .db
        .create_channel(
            community,
            &format!("home-{}", Uuid::new_v4().simple()),
            ChannelType::Stream,
            ChannelVisibility::Private,
            None,
            &channel_creator.public_key().to_bytes(),
            None,
        )
        .await
        .expect("create the home channel");
    if employee_in_channel {
        state
            .db
            .add_member(
                community,
                channel.id,
                &employee.public_key().to_bytes(),
                MemberRole::Bot,
                Some(&channel_creator.public_key().to_bytes()),
            )
            .await
            .expect("add the employee to its home channel");
    }
    Fixture {
        pool,
        state,
        tenant,
        _serial_guard: serial_guard,
        owner,
        employee,
        channel_id: channel.id,
    }
}

fn auth(keys: &Keys) -> IngestAuth {
    IngestAuth::Http {
        pubkey: keys.public_key(),
        scopes: vec![buzz_auth::Scope::MessagesWrite],
        auth_method: crate::handlers::ingest::HttpAuthMethod::DevPubkey,
    }
}

fn profile_auth(keys: &Keys) -> IngestAuth {
    IngestAuth::Http {
        pubkey: keys.public_key(),
        scopes: vec![buzz_auth::Scope::UsersWrite],
        auth_method: crate::handlers::ingest::HttpAuthMethod::DevPubkey,
    }
}

fn role_pack() -> HireRolePack {
    HireRolePack {
        persona_id: "persona-test-social".into(),
        title: "Social Media Manager".into(),
        job: "Plan, draft and schedule the company's social media posts.".into(),
        skills: vec!["Content planning".into()],
        tools: vec![HireTool {
            name: "social_draft".into(),
            risk: HireToolRisk::Medium,
        }],
        worker_menu: vec!["runtime-test".into()],
        default_allowance: None,
        owns: Some(OWNS.into()),
        channel: Some("social".into()),
        duties: vec![RoleDutyTemplate {
            title: ROLE_DUTY_TITLE.into(),
            schedule_text: "Every Monday at 10:00".into(),
            instructions: "Draft next week's posts as one batch and send them for approval.".into(),
        }],
        on_hire: Some(RoleOnHire {
            sources: vec!["instagram profile".into(), "product photos".into()],
            plan_horizon_days: 14,
        }),
        ask_before: vec!["anything public".into(), "prices".into()],
        home: Some("social.calendar".into()),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrebuiltHeadFinanceActions {
    create: HireAction,
    slot_hire_set: AccessAction,
    approve: HireAction,
    attach_employee: HireAction,
    deny: HireAction,
    complete: HireAction,
}

fn prebuilt_head_finance_actions() -> PrebuiltHeadFinanceActions {
    serde_json::from_str(include_str!(
        "../../../../../test-fixtures/company-hire/prebuilt-head-finance.json"
    ))
    .expect("the checked-in prebuilt Finance action shapes must deserialize")
}

fn prebuilt_head_finance_actions_for(hire_id: Uuid) -> PrebuiltHeadFinanceActions {
    let mut actions = prebuilt_head_finance_actions();
    actions.create.hire_id = hire_id;
    actions
        .create
        .proposal
        .as_mut()
        .expect("the fixture create action has its proposal")
        .hire_id = hire_id;
    actions.slot_hire_set.hire_id = Some(hire_id);
    actions.approve.hire_id = hire_id;
    actions.attach_employee.hire_id = hire_id;
    actions.deny.hire_id = hire_id;
    actions.complete.hire_id = hire_id;
    actions
}

fn hire_action(
    hire_id: Uuid,
    action: HireActionKind,
    expected_head_event_id: Option<String>,
) -> HireAction {
    HireAction {
        schema_version: COMPANY_RECORD_SCHEMA_VERSION,
        hire_id,
        action,
        expected_head_event_id,
        proposal: None,
        employee_pubkey: None,
        introduction_event_id: None,
        reason: None,
        time_zone: None,
    }
}

fn sign_hire_action(keys: &Keys, action: &HireAction) -> Event {
    EventBuilder::new(
        Kind::Custom(KIND_HIRE_ACTION as u16),
        serde_json::to_string(action).expect("serialize hire action"),
    )
    .tags([Tag::parse(["d", hire_d_tag(action.hire_id).as_str()]).expect("hire d tag")])
    .sign_with_keys(keys)
    .expect("sign hire action")
}

async fn submit(fixture: &Fixture, event: Event) -> Result<IngestResult, IngestError> {
    handle(&fixture.tenant, &fixture.state, event, auth(&fixture.owner)).await
}

fn rejection(result: Result<IngestResult, IngestError>) -> String {
    match result {
        Err(IngestError::Rejected(message)) => message,
        Err(other) => panic!("expected a rejection, got {other:?}"),
        Ok(accepted) => panic!(
            "expected a rejection, the relay accepted {}",
            accepted.event_id
        ),
    }
}

async fn hire_head(fixture: &Fixture, hire_id: Uuid) -> StoredEvent {
    current_hire_head(
        &fixture.state,
        fixture.tenant.community(),
        &hire_d_tag(hire_id),
    )
    .await
    .expect("read the hire head")
    .expect("the hire head exists")
}

async fn assert_prebuilt_hire_head(
    fixture: &Fixture,
    hire_id: Uuid,
    expected_status: HireStatus,
    expected_employee: Option<&str>,
) -> HireHead {
    let stored = hire_head(fixture, hire_id).await;
    assert_eq!(
        stored.event.pubkey,
        fixture.state.relay_keypair.public_key(),
        "the relay signs every current prebuilt hire head"
    );
    assert!(
        stored.event.verify().is_ok(),
        "the relay head signature verifies"
    );
    let mut expected_tags = vec![vec!["d".to_owned(), hire_d_tag(hire_id)]];
    if let Some(employee) = expected_employee {
        expected_tags.push(vec!["p".to_owned(), employee.to_owned()]);
    }
    let tags = stored
        .event
        .tags
        .iter()
        .map(|tag| tag.as_slice().to_vec())
        .collect::<Vec<_>>();
    assert_eq!(tags, expected_tags, "the relay head tags stay exact");
    let head = parse_hire_head(&stored).expect("parse the relay hire head");
    assert_eq!(head.status, expected_status);
    assert_eq!(head.employee_pubkey.as_deref(), expected_employee);
    head
}

async fn register_employee_for_owner(fixture: &Fixture) {
    assert!(
        fixture
            .state
            .db
            .set_agent_owner(
                fixture.tenant.community(),
                &fixture.employee.public_key().to_bytes(),
                &fixture.owner.public_key().to_bytes(),
            )
            .await
            .expect("register the managed employee"),
        "the founder registers the employee before attaching it"
    );
}

async fn publish_employee_profile(fixture: &Fixture, employee: &Keys, display_name: &str) {
    let profile = EventBuilder::new(
        Kind::Metadata,
        serde_json::json!({ "display_name": display_name }).to_string(),
    )
    .sign_with_keys(employee)
    .expect("sign the employee profile");
    let accepted = crate::handlers::ingest::ingest_event(
        &fixture.state,
        &fixture.tenant,
        profile,
        profile_auth(employee),
    )
    .await
    .expect("publish the employee profile");
    assert!(accepted.accepted, "the employee profile is accepted");
    let stored_profile = fixture
        .state
        .db
        .get_user(
            fixture.tenant.community(),
            &employee.public_key().to_bytes(),
        )
        .await
        .expect("read the synced employee profile")
        .expect("the employee profile exists");
    assert_eq!(stored_profile.display_name.as_deref(), Some(display_name));
}

async fn register_replacement_employee(fixture: &Fixture, employee: &Keys, display_name: &str) {
    fixture
        .state
        .db
        .ensure_user(
            fixture.tenant.community(),
            &employee.public_key().to_bytes(),
        )
        .await
        .expect("ensure the replacement employee");
    assert!(
        fixture
            .state
            .db
            .set_agent_owner(
                fixture.tenant.community(),
                &employee.public_key().to_bytes(),
                &fixture.owner.public_key().to_bytes(),
            )
            .await
            .expect("register the replacement employee"),
        "the replacement employee is owned by the founder"
    );
    fixture
        .state
        .db
        .add_member(
            fixture.tenant.community(),
            fixture.channel_id,
            &employee.public_key().to_bytes(),
            MemberRole::Bot,
            Some(&fixture.owner.public_key().to_bytes()),
        )
        .await
        .expect("add the replacement employee to its home channel");
    publish_employee_profile(fixture, employee, display_name).await;
}

async fn post_employee_introduction(fixture: &Fixture, channel_id: Uuid, content: &str) -> Event {
    post_employee_introduction_as(fixture, &fixture.employee, channel_id, content).await
}

async fn post_employee_introduction_as(
    fixture: &Fixture,
    employee: &Keys,
    channel_id: Uuid,
    content: &str,
) -> Event {
    let introduction = EventBuilder::new(Kind::Custom(KIND_STREAM_MESSAGE as u16), content)
        .tags([Tag::parse(["h", channel_id.to_string().as_str()]).expect("h tag")])
        .sign_with_keys(employee)
        .expect("sign the employee introduction");
    let accepted = crate::handlers::ingest::ingest_event(
        &fixture.state,
        &fixture.tenant,
        introduction.clone(),
        auth(employee),
    )
    .await
    .expect("ingest the employee introduction");
    assert!(accepted.accepted, "the employee introduction is accepted");
    introduction
}

fn named_hire_create(
    fixture: &Fixture,
    hire_id: Uuid,
    display_name: &str,
    title: &str,
) -> HireAction {
    let mut create = hire_action(hire_id, HireActionKind::Create, None);
    create.proposal = Some(HireProposal {
        hire_id,
        role_pack: role_pack(),
        display_name: display_name.into(),
        title: title.into(),
        manager_pubkey: Some(fixture.owner.public_key().to_hex()),
        introduction_channel_id: fixture.channel_id,
        runtime_id: "runtime-test".into(),
        provider_id: None,
        model_id: None,
        weekly_allowance: None,
    });
    create
}

async fn approve_hire(fixture: &Fixture, hire_id: Uuid) {
    let approve = hire_action(
        hire_id,
        HireActionKind::Approve,
        Some(hire_head(fixture, hire_id).await.event.id.to_hex()),
    );
    submit(fixture, sign_hire_action(&fixture.owner, &approve))
        .await
        .expect("approve the hire");
}

async fn attach_employee_to_hire(fixture: &Fixture, hire_id: Uuid, employee: &Keys) -> Event {
    let mut attach = hire_action(
        hire_id,
        HireActionKind::AttachEmployee,
        Some(hire_head(fixture, hire_id).await.event.id.to_hex()),
    );
    attach.employee_pubkey = Some(employee.public_key().to_hex());
    let event = sign_hire_action(&fixture.owner, &attach);
    submit(fixture, event.clone())
        .await
        .expect("attach the employee");
    event
}

async fn deny_hire(fixture: &Fixture, hire_id: Uuid) {
    let mut deny = hire_action(
        hire_id,
        HireActionKind::Deny,
        Some(hire_head(fixture, hire_id).await.event.id.to_hex()),
    );
    deny.reason = Some("The employee was removed before starting.".into());
    submit(fixture, sign_hire_action(&fixture.owner, &deny))
        .await
        .expect("deny the attached hire");
}

async fn deny_named_employee_hire(fixture: &Fixture, display_name: &str) -> (Uuid, Event) {
    let hire_id = Uuid::new_v4();
    let title = format!("Former {display_name}");
    let create = named_hire_create(fixture, hire_id, display_name, &title);
    submit(fixture, sign_hire_action(&fixture.owner, &create))
        .await
        .expect("create the original named hire");
    approve_hire(fixture, hire_id).await;
    register_employee_for_owner(fixture).await;
    publish_employee_profile(fixture, &fixture.employee, display_name).await;
    let attachment = attach_employee_to_hire(fixture, hire_id, &fixture.employee).await;
    deny_hire(fixture, hire_id).await;
    let denied =
        parse_hire_head(&hire_head(fixture, hire_id).await).expect("parse the denied hire");
    assert_eq!(denied.status, HireStatus::Denied);
    assert_eq!(denied.employee_pubkey, None);
    (hire_id, attachment)
}

async fn complete_hire_with_employee(fixture: &Fixture, hire_id: Uuid, employee: &Keys) {
    let introduction = post_employee_introduction_as(
        fixture,
        employee,
        fixture.channel_id,
        "I have joined the company.",
    )
    .await;
    let mut complete = hire_action(
        hire_id,
        HireActionKind::Complete,
        Some(hire_head(fixture, hire_id).await.event.id.to_hex()),
    );
    complete.employee_pubkey = Some(employee.public_key().to_hex());
    complete.introduction_event_id = Some(introduction.id.to_hex());
    complete.time_zone = None;
    submit(fixture, sign_hire_action(&fixture.owner, &complete))
        .await
        .expect("complete the hire");
}

/// Drives one hire to the point where only `complete` remains and returns
/// that unsigned action.
async fn hire_ready_to_complete(fixture: &Fixture, role_pack: HireRolePack) -> HireAction {
    hire_ready_to_complete_at(fixture, role_pack, Uuid::new_v4()).await
}

async fn hire_ready_to_complete_at(
    fixture: &Fixture,
    role_pack: HireRolePack,
    hire_id: Uuid,
) -> HireAction {
    hire_ready_to_complete_for(fixture, role_pack, hire_id, None).await
}

/// Like [`hire_ready_to_complete_at`], and when `slot` is given the proposal
/// names that function slot before the owner decides.
async fn hire_ready_to_complete_for(
    fixture: &Fixture,
    role_pack: HireRolePack,
    hire_id: Uuid,
    slot: Option<CompanyFunction>,
) -> HireAction {
    create_hire(fixture, role_pack, hire_id).await;
    if let Some(function) = slot {
        set_slot_hire(fixture, &fixture.owner, hire_id, function)
            .await
            .expect("record the slot the hire is for");
    }
    finish_hire_up_to_complete(fixture, hire_id).await
}

/// Creates one open hire proposal.
async fn create_hire(fixture: &Fixture, role_pack: HireRolePack, hire_id: Uuid) {
    let mut create = hire_action(hire_id, HireActionKind::Create, None);
    create.proposal = Some(HireProposal {
        hire_id,
        role_pack,
        display_name: format!("Employee {}", hire_id.simple()),
        title: "Social Media Manager".into(),
        manager_pubkey: Some(fixture.owner.public_key().to_hex()),
        introduction_channel_id: fixture.channel_id,
        runtime_id: "runtime-test".into(),
        provider_id: None,
        model_id: None,
        weekly_allowance: None,
    });
    submit(fixture, sign_hire_action(&fixture.owner, &create))
        .await
        .expect("create the hire");
}

/// Approves, attaches the employee and posts the introduction; returns the
/// unsigned `complete` action.
async fn finish_hire_up_to_complete(fixture: &Fixture, hire_id: Uuid) -> HireAction {
    let approve = hire_action(
        hire_id,
        HireActionKind::Approve,
        Some(hire_head(fixture, hire_id).await.event.id.to_hex()),
    );
    submit(fixture, sign_hire_action(&fixture.owner, &approve))
        .await
        .expect("owner approval");
    let mut attach = hire_action(
        hire_id,
        HireActionKind::AttachEmployee,
        Some(hire_head(fixture, hire_id).await.event.id.to_hex()),
    );
    attach.employee_pubkey = Some(fixture.employee.public_key().to_hex());
    submit(fixture, sign_hire_action(&fixture.owner, &attach))
        .await
        .expect("attach the employee");
    let introduction = EventBuilder::new(
        Kind::Custom(KIND_STREAM_MESSAGE as u16),
        "Hi, I'm the new social media manager.",
    )
    .tags([Tag::parse(["h", fixture.channel_id.to_string().as_str()]).expect("h tag")])
    .sign_with_keys(&fixture.employee)
    .expect("sign the introduction");
    fixture
        .state
        .db
        .insert_event(
            fixture.tenant.community(),
            &introduction,
            Some(fixture.channel_id),
        )
        .await
        .expect("store the introduction");
    let mut complete = hire_action(
        hire_id,
        HireActionKind::Complete,
        Some(hire_head(fixture, hire_id).await.event.id.to_hex()),
    );
    complete.employee_pubkey = Some(fixture.employee.public_key().to_hex());
    complete.introduction_event_id = Some(introduction.id.to_hex());
    complete.time_zone = Some(DEFAULT_HIRE_TIME_ZONE.into());
    complete
}

fn goal_create_event(fixture: &Fixture, goal_id: Uuid) -> Event {
    let create = GoalAction {
        schema_version: COMPANY_RECORD_SCHEMA_VERSION,
        goal_id,
        action: GoalActionKind::Create,
        expected_head_event_id: None,
        goal: Some(GoalRecord {
            schema_version: COMPANY_RECORD_SCHEMA_VERSION,
            goal_id,
            parent_goal_id: None,
            title: "An existing company goal".into(),
            owner_pubkey: fixture.owner.public_key().to_hex(),
            due_date: None,
            done_condition: "Already tracked".into(),
            target: None,
            linked_channel_ids: Vec::new(),
        }),
        progress: None,
        status: None,
        reason: None,
    };
    EventBuilder::new(
        Kind::Custom(KIND_GOAL_ACTION as u16),
        serde_json::to_string(&create).expect("serialize goal action"),
    )
    .tags([Tag::parse(["d", goal_d_tag(goal_id).as_str()]).expect("goal d tag")])
    .sign_with_keys(&fixture.owner)
    .expect("sign goal action")
}

async fn goal_heads(fixture: &Fixture, goal_id: Uuid) -> Vec<StoredEvent> {
    let mut query = EventQuery::for_community(fixture.tenant.community());
    query.kinds = Some(vec![KIND_GOAL_HEAD as i32]);
    query.pubkey = Some(fixture.state.relay_keypair.public_key().to_bytes().to_vec());
    query.d_tag = Some(goal_d_tag(goal_id));
    query.global_only = true;
    query.limit = Some(10);
    fixture
        .state
        .db
        .query_events_for_event_write(&query)
        .await
        .expect("query goal heads")
}

async fn member_heads(fixture: &Fixture) -> Vec<StoredEvent> {
    let mut query = EventQuery::for_community(fixture.tenant.community());
    query.kinds = Some(vec![KIND_MEMBER_POSITION_HEAD as i32]);
    query.pubkey = Some(fixture.state.relay_keypair.public_key().to_bytes().to_vec());
    query.d_tag =
        Some(member_d_tag(&fixture.employee.public_key().to_hex()).expect("member d tag"));
    query.global_only = true;
    query.limit = Some(10);
    fixture
        .state
        .db
        .query_events_for_event_write(&query)
        .await
        .expect("query member heads")
}

async fn duty_heads(fixture: &Fixture) -> Vec<(StoredEvent, DutyHead)> {
    let mut query = EventQuery::for_community(fixture.tenant.community());
    query.kinds = Some(vec![KIND_DUTY_HEAD as i32]);
    query.pubkey = Some(fixture.state.relay_keypair.public_key().to_bytes().to_vec());
    query.p_tag_hex = Some(fixture.employee.public_key().to_hex());
    query.limit = Some(50);
    fixture
        .state
        .db
        .query_events_for_event_write(&query)
        .await
        .expect("query duty heads")
        .into_iter()
        .map(|stored| {
            let head =
                serde_json::from_str::<DutyHead>(&stored.event.content).expect("duty head content");
            (stored, head)
        })
        .collect()
}

async fn channel_workflows(fixture: &Fixture) -> Vec<buzz_db::workflow::WorkflowRecord> {
    fixture
        .state
        .db
        .list_channel_workflows(
            fixture.tenant.community(),
            fixture.channel_id,
            Some(50),
            None,
        )
        .await
        .expect("list home channel workflows")
}

async fn kickoffs(fixture: &Fixture, hire_id: Uuid) -> Vec<StoredEvent> {
    let mut query = EventQuery::for_community(fixture.tenant.community());
    query.kinds = Some(vec![KIND_STREAM_MESSAGE as i32]);
    query.channel_id = Some(fixture.channel_id);
    query.p_tag_hex = Some(fixture.employee.public_key().to_hex());
    query.custom_tag = Some(("colony:on-hire".to_owned(), hire_id.to_string()));
    query.limit = Some(10);
    fixture
        .state
        .db
        .query_events_for_event_write(&query)
        .await
        .expect("query on-hire kickoffs")
}

/// Asserts a rejected `complete` left the hire approved and stored none of the
/// records that command would have written.
async fn assert_completion_left_nothing(fixture: &Fixture, complete: &HireAction, event: &Event) {
    let hire =
        parse_hire_head(&hire_head(fixture, complete.hire_id).await).expect("parse the hire head");
    assert_eq!(hire.status, HireStatus::Approved, "the hire stays approved");
    assert!(
        fixture
            .state
            .db
            .get_event_by_id_for_event_write(fixture.tenant.community(), &event.id.to_bytes())
            .await
            .expect("read the complete command")
            .is_none(),
        "the complete command is not stored"
    );
    assert!(member_heads(fixture).await.is_empty(), "no member position");
    let completion_id = event.id.to_hex();
    for stored in goal_heads(fixture, complete.hire_id).await {
        let goal: GoalHead = serde_json::from_str(&stored.event.content).expect("goal head");
        assert_ne!(
            goal.source_action_event_id, completion_id,
            "no goal from this completion"
        );
    }
    assert!(duty_heads(fixture).await.is_empty(), "no routine heads");
    assert!(
        channel_workflows(fixture).await.is_empty(),
        "no routine workflows"
    );
    assert!(
        kickoffs(fixture, complete.hire_id).await.is_empty(),
        "no on-hire kickoff"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn prebuilt_finance_replays_the_relay_completion_contract() {
    let fixture = fixture_without_employee_owner().await;
    let mut actions = prebuilt_head_finance_actions();
    let hire_id = actions.create.hire_id;
    let employee = fixture.employee.public_key().to_hex();
    let owner = fixture.owner.public_key().to_hex();
    let proposal = actions
        .create
        .proposal
        .as_mut()
        .expect("the prebuilt create action has its proposal");
    assert!(
        proposal.role_pack.duties.is_empty(),
        "prebuilt hires add no duties"
    );
    assert!(
        proposal.role_pack.on_hire.is_none(),
        "prebuilt hires add no on-hire workflow"
    );
    proposal.introduction_channel_id = fixture.channel_id;
    proposal.manager_pubkey = Some(owner);

    let created = submit(&fixture, sign_hire_action(&fixture.owner, &actions.create))
        .await
        .expect("create the prebuilt Finance hire");
    assert!(created.accepted);
    assert_prebuilt_hire_head(&fixture, hire_id, HireStatus::Proposed, None).await;

    let slot_event = buzz_sdk::company_records::build_access_action(&actions.slot_hire_set)
        .expect("build the fixture slot intent")
        .sign_with_keys(&fixture.owner)
        .expect("sign the fixture slot intent");
    let slot_set = crate::handlers::company_access::handle(
        &fixture.tenant,
        &fixture.state,
        slot_event,
        auth(&fixture.owner),
    )
    .await
    .expect("record the Finance slot intent");
    assert!(slot_set.accepted);
    let slot_intent = crate::handlers::company_access::current_slot_hire(
        &fixture.state,
        fixture.tenant.community(),
        hire_id,
    )
    .await
    .expect("read the slot intent")
    .expect("the fixture slot intent exists");
    assert_eq!(slot_intent.function, CompanyFunction::Finance);
    assert_prebuilt_hire_head(&fixture, hire_id, HireStatus::Proposed, None).await;

    actions.approve.expected_head_event_id =
        Some(hire_head(&fixture, hire_id).await.event.id.to_hex());
    let approved = submit(&fixture, sign_hire_action(&fixture.owner, &actions.approve))
        .await
        .expect("approve the prebuilt Finance hire");
    assert!(approved.accepted);
    assert_prebuilt_hire_head(&fixture, hire_id, HireStatus::Approved, None).await;

    register_employee_for_owner(&fixture).await;
    actions.attach_employee.expected_head_event_id =
        Some(hire_head(&fixture, hire_id).await.event.id.to_hex());
    actions.attach_employee.employee_pubkey = Some(employee.clone());
    let attached = submit(
        &fixture,
        sign_hire_action(&fixture.owner, &actions.attach_employee),
    )
    .await
    .expect("attach the founder-managed employee");
    assert!(attached.accepted);
    assert_prebuilt_hire_head(
        &fixture,
        hire_id,
        HireStatus::Approved,
        Some(employee.as_str()),
    )
    .await;

    let wrong_channel = fixture
        .state
        .db
        .create_channel(
            fixture.tenant.community(),
            &format!("wrong-introduction-{}", Uuid::new_v4().simple()),
            ChannelType::Stream,
            ChannelVisibility::Private,
            None,
            &fixture.owner.public_key().to_bytes(),
            None,
        )
        .await
        .expect("create the other private channel");
    fixture
        .state
        .db
        .add_member(
            fixture.tenant.community(),
            wrong_channel.id,
            &fixture.employee.public_key().to_bytes(),
            MemberRole::Bot,
            Some(&fixture.owner.public_key().to_bytes()),
        )
        .await
        .expect("add the employee to the other channel");
    let wrong_introduction =
        post_employee_introduction(&fixture, wrong_channel.id, "I am in the wrong channel.").await;
    let mut wrong_complete = actions.complete.clone();
    wrong_complete.expected_head_event_id =
        Some(hire_head(&fixture, hire_id).await.event.id.to_hex());
    wrong_complete.employee_pubkey = Some(employee.clone());
    wrong_complete.introduction_event_id = Some(wrong_introduction.id.to_hex());
    wrong_complete.time_zone = None;
    assert_eq!(
        rejection(submit(&fixture, sign_hire_action(&fixture.owner, &wrong_complete)).await),
        "invalid: introduction must be a non-empty channel post signed by the new employee"
    );
    assert_prebuilt_hire_head(
        &fixture,
        hire_id,
        HireStatus::Approved,
        Some(employee.as_str()),
    )
    .await;

    let introduction = post_employee_introduction(
        &fixture,
        fixture.channel_id,
        "Head of Finance here. I have joined to lead Finance.",
    )
    .await;
    actions.complete.expected_head_event_id =
        Some(hire_head(&fixture, hire_id).await.event.id.to_hex());
    actions.complete.employee_pubkey = Some(employee.clone());
    actions.complete.introduction_event_id = Some(introduction.id.to_hex());
    assert!(
        actions.complete.time_zone.is_none(),
        "the prebuilt action keeps engine side effects opt-in"
    );
    let completion_event = sign_hire_action(&fixture.owner, &actions.complete);
    let completed = submit(&fixture, completion_event.clone())
        .await
        .expect("complete from the home-channel introduction");
    assert!(completed.accepted);
    let hired = assert_prebuilt_hire_head(
        &fixture,
        hire_id,
        HireStatus::Hired,
        Some(employee.as_str()),
    )
    .await;
    assert_eq!(hired.introduction_event_id, Some(introduction.id.to_hex()));
    assert_eq!(hired.source_action_event_id, completion_event.id.to_hex());
    assert_eq!(
        member_heads(&fixture).await.len(),
        1,
        "the employee is hired"
    );

    let finance = slot_head(&fixture, CompanyFunction::Finance)
        .await
        .expect("the prebuilt hire fills Finance");
    assert_eq!(finance.state, SlotState::Filled);
    assert_eq!(finance.lead_pubkey, Some(employee.clone()));
    // Completion consumes this immutable intent by applying it to the function
    // head. The relay retains the signed intent record for recovery and audit.
    let consumed_slot_intent = crate::handlers::company_access::current_slot_hire(
        &fixture.state,
        fixture.tenant.community(),
        hire_id,
    )
    .await
    .expect("read the consumed slot intent")
    .expect("the immutable slot intent remains queryable");
    assert_eq!(consumed_slot_intent.function, CompanyFunction::Finance);
    assert!(
        goal_heads(&fixture, hire_id).await.is_empty(),
        "no hire goal"
    );
    assert!(duty_heads(&fixture).await.is_empty(), "no hire duties");
    assert!(
        channel_workflows(&fixture).await.is_empty(),
        "no hire workflows"
    );
    assert!(
        kickoffs(&fixture, hire_id).await.is_empty(),
        "no relay kickoff or wake occurs without timeZone"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn a_removed_prebuilt_employee_can_close_then_refill_its_same_slot() {
    let fixture = fixture_without_employee_owner().await;
    let mut stranded = prebuilt_head_finance_actions_for(Uuid::new_v4());
    let stranded_id = stranded.create.hire_id;
    let owner = fixture.owner.public_key().to_hex();
    let employee = fixture.employee.public_key().to_hex();
    let stranded_proposal = stranded
        .create
        .proposal
        .as_mut()
        .expect("the fixture create action has its proposal");
    stranded_proposal.introduction_channel_id = fixture.channel_id;
    stranded_proposal.manager_pubkey = Some(owner.clone());

    submit(&fixture, sign_hire_action(&fixture.owner, &stranded.create))
        .await
        .expect("create the stranded fixture hire");
    let stranded_slot = buzz_sdk::company_records::build_access_action(&stranded.slot_hire_set)
        .expect("build the fixture slot intent")
        .sign_with_keys(&fixture.owner)
        .expect("sign the fixture slot intent");
    crate::handlers::company_access::handle(
        &fixture.tenant,
        &fixture.state,
        stranded_slot,
        auth(&fixture.owner),
    )
    .await
    .expect("reserve Finance for the stranded hire");
    stranded.approve.expected_head_event_id =
        Some(hire_head(&fixture, stranded_id).await.event.id.to_hex());
    submit(
        &fixture,
        sign_hire_action(&fixture.owner, &stranded.approve),
    )
    .await
    .expect("approve the stranded hire");
    register_employee_for_owner(&fixture).await;
    stranded.attach_employee.expected_head_event_id =
        Some(hire_head(&fixture, stranded_id).await.event.id.to_hex());
    stranded.attach_employee.employee_pubkey = Some(employee.clone());
    submit(
        &fixture,
        sign_hire_action(&fixture.owner, &stranded.attach_employee),
    )
    .await
    .expect("attach the employee before it is removed locally");
    assert_prebuilt_hire_head(
        &fixture,
        stranded_id,
        HireStatus::Approved,
        Some(employee.as_str()),
    )
    .await;

    stranded.deny.expected_head_event_id =
        Some(hire_head(&fixture, stranded_id).await.event.id.to_hex());
    let denied = submit(&fixture, sign_hire_action(&fixture.owner, &stranded.deny))
        .await
        .expect("close the attached approved hire");
    assert!(denied.accepted);
    let denied_head =
        assert_prebuilt_hire_head(&fixture, stranded_id, HireStatus::Denied, None).await;
    assert_eq!(
        denied_head.denial_reason, stranded.deny.reason,
        "the fixture reason remains durable audit history"
    );
    assert_eq!(denied_head.introduction_event_id, None);
    assert_eq!(
        crate::handlers::company_access::current_slot_hire(
            &fixture.state,
            fixture.tenant.community(),
            stranded_id,
        )
        .await
        .expect("read the historic slot intent")
        .expect("the immutable historic slot intent remains")
        .function,
        CompanyFunction::Finance,
    );

    let mut replacement = prebuilt_head_finance_actions_for(Uuid::new_v4());
    let replacement_id = replacement.create.hire_id;
    let replacement_proposal = replacement
        .create
        .proposal
        .as_mut()
        .expect("the fixture replacement has its proposal");
    replacement_proposal.introduction_channel_id = fixture.channel_id;
    replacement_proposal.manager_pubkey = Some(owner);
    submit(
        &fixture,
        sign_hire_action(&fixture.owner, &replacement.create),
    )
    .await
    .expect("create the fresh fixture hire");
    let replacement_slot =
        buzz_sdk::company_records::build_access_action(&replacement.slot_hire_set)
            .expect("build the fresh fixture slot intent")
            .sign_with_keys(&fixture.owner)
            .expect("sign the fresh fixture slot intent");
    crate::handlers::company_access::handle(
        &fixture.tenant,
        &fixture.state,
        replacement_slot,
        auth(&fixture.owner),
    )
    .await
    .expect("reserve Finance again after the approved close");
    replacement.approve.expected_head_event_id =
        Some(hire_head(&fixture, replacement_id).await.event.id.to_hex());
    submit(
        &fixture,
        sign_hire_action(&fixture.owner, &replacement.approve),
    )
    .await
    .expect("approve the fresh hire");
    replacement.attach_employee.expected_head_event_id =
        Some(hire_head(&fixture, replacement_id).await.event.id.to_hex());
    replacement.attach_employee.employee_pubkey = Some(employee.clone());
    submit(
        &fixture,
        sign_hire_action(&fixture.owner, &replacement.attach_employee),
    )
    .await
    .expect("attach the fresh employee");
    let introduction = post_employee_introduction(
        &fixture,
        fixture.channel_id,
        "Head of Finance here. I have joined to lead Finance.",
    )
    .await;
    replacement.complete.expected_head_event_id =
        Some(hire_head(&fixture, replacement_id).await.event.id.to_hex());
    replacement.complete.employee_pubkey = Some(employee.clone());
    replacement.complete.introduction_event_id = Some(introduction.id.to_hex());
    replacement.complete.time_zone = None;
    submit(
        &fixture,
        sign_hire_action(&fixture.owner, &replacement.complete),
    )
    .await
    .expect("complete the fresh same-slot hire");
    assert_prebuilt_hire_head(
        &fixture,
        replacement_id,
        HireStatus::Hired,
        Some(employee.as_str()),
    )
    .await;
    assert_eq!(
        slot_head(&fixture, CompanyFunction::Finance)
            .await
            .expect("the replacement fills Finance")
            .state,
        SlotState::Filled,
    );

    replacement.deny.expected_head_event_id =
        Some(hire_head(&fixture, replacement_id).await.event.id.to_hex());
    assert_eq!(
        rejection(
            submit(
                &fixture,
                sign_hire_action(&fixture.owner, &replacement.deny),
            )
            .await
        ),
        "conflict: hire is already complete or denied",
    );
    assert_prebuilt_hire_head(
        &fixture,
        replacement_id,
        HireStatus::Hired,
        Some(employee.as_str()),
    )
    .await;
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn a_denied_employee_profile_allows_a_fresh_hire_to_complete_with_a_new_employee() {
    let fixture = fixture_without_employee_owner().await;
    let display_name = "Head of Sales";
    let (_denied_hire_id, _) = deny_named_employee_hire(&fixture, display_name).await;

    let replacement_hire_id = Uuid::new_v4();
    let replacement_create =
        named_hire_create(&fixture, replacement_hire_id, display_name, "Head of Sales");
    submit(
        &fixture,
        sign_hire_action(&fixture.owner, &replacement_create),
    )
    .await
    .expect("create the replacement Head of Sales hire");
    let duplicate = named_hire_create(&fixture, Uuid::new_v4(), display_name, "Head of Sales");
    assert_eq!(
        rejection(submit(&fixture, sign_hire_action(&fixture.owner, &duplicate)).await),
        "conflict: employee display name is already in use"
    );
    approve_hire(&fixture, replacement_hire_id).await;

    let replacement_employee = Keys::generate();
    register_replacement_employee(&fixture, &replacement_employee, display_name).await;
    attach_employee_to_hire(&fixture, replacement_hire_id, &replacement_employee).await;
    complete_hire_with_employee(&fixture, replacement_hire_id, &replacement_employee).await;

    let hired = parse_hire_head(&hire_head(&fixture, replacement_hire_id).await)
        .expect("parse the replacement hire");
    let replacement_employee_pubkey = replacement_employee.public_key().to_hex();
    assert_eq!(hired.status, HireStatus::Hired);
    assert_eq!(
        hired.employee_pubkey.as_deref(),
        Some(replacement_employee_pubkey.as_str())
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn a_live_attachment_action_releases_a_denied_employee_name_without_head_history() {
    let fixture = fixture_without_employee_owner().await;
    let display_name = "Head of Sales";
    let (denied_hire_id, attachment) = deny_named_employee_hire(&fixture, display_name).await;

    // The attachment action, not the superseded head payload, is the forward
    // durability source when retention removes old head revisions.
    let removed = sqlx::query(
        "DELETE FROM events \
         WHERE community_id = $1 AND kind = $2 AND pubkey = $3 AND d_tag = $4 \
           AND deleted_at IS NOT NULL",
    )
    .bind(fixture.tenant.community().as_uuid())
    .bind(KIND_HIRE_HEAD as i32)
    .bind(fixture.state.relay_keypair.public_key().to_bytes().to_vec())
    .bind(hire_d_tag(denied_hire_id))
    .execute(&fixture.pool)
    .await
    .expect("remove the historic hire-head revisions");
    assert!(removed.rows_affected() > 0);
    let action_remains = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS ( \
         SELECT 1 FROM events WHERE community_id = $1 AND id = $2 AND deleted_at IS NULL \
         )",
    )
    .bind(fixture.tenant.community().as_uuid())
    .bind(attachment.id.to_bytes().as_slice())
    .fetch_one(&fixture.pool)
    .await
    .expect("check the append-only attachment action");
    assert!(action_remains);

    let replacement = named_hire_create(&fixture, Uuid::new_v4(), display_name, "Head of Sales");
    submit(&fixture, sign_hire_action(&fixture.owner, &replacement))
        .await
        .expect("create the replacement from the append-only attachment action");
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn a_denied_employee_profile_allows_an_open_hire_to_use_the_released_name() {
    let fixture = fixture_without_employee_owner().await;
    let display_name = "Head of Sales";
    let (_denied_hire_id, _) = deny_named_employee_hire(&fixture, display_name).await;

    let replacement_hire_id = Uuid::new_v4();
    let initial = named_hire_create(
        &fixture,
        replacement_hire_id,
        "Interim Head of Sales",
        "Interim Head of Sales",
    );
    submit(&fixture, sign_hire_action(&fixture.owner, &initial))
        .await
        .expect("create the replacement under a temporary name");

    let mut update = hire_action(
        replacement_hire_id,
        HireActionKind::Update,
        Some(
            hire_head(&fixture, replacement_hire_id)
                .await
                .event
                .id
                .to_hex(),
        ),
    );
    update.proposal =
        named_hire_create(&fixture, replacement_hire_id, display_name, "Head of Sales").proposal;
    submit(&fixture, sign_hire_action(&fixture.owner, &update))
        .await
        .expect("rename the replacement to the released Head of Sales name");

    let updated = parse_hire_head(&hire_head(&fixture, replacement_hire_id).await)
        .expect("parse the renamed replacement hire");
    assert_eq!(updated.proposal.display_name, display_name);
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn a_denied_employee_profile_allows_an_employee_proposed_hire_with_the_released_name() {
    let fixture = fixture_without_employee_owner().await;
    let display_name = "Head of Sales";
    let (_denied_hire_id, _) = deny_named_employee_hire(&fixture, display_name).await;

    let replacement_hire_id = Uuid::new_v4();
    let proposal = named_hire_create(&fixture, replacement_hire_id, display_name, "Head of Sales")
        .proposal
        .expect("build the employee-proposed hire");
    let ask_id = Uuid::new_v4();
    let ask = AskRecord {
        schema_version: COMPANY_RECORD_SCHEMA_VERSION,
        ask_id,
        ask_type: AskType::Approval,
        category: AskCategory::Hire,
        title: "Hire Head of Sales".into(),
        body: None,
        thread_root_event_id: None,
        thread_start: Some(AskThreadStart {
            title: "Head of Sales hiring request".into(),
            opening_context: None,
        }),
        addressee_pubkey: None,
        decide_by: None,
        options: None,
        items: None,
        tool_consent: None,
        subject: Some(AskSubject {
            kind: AskSubjectKind::Hire,
            id: replacement_hire_id.to_string(),
        }),
        member_proposal: None,
        secret_request: None,
        hire_proposal: Some(proposal),
        duty_proposal: None,
        spend_allowance_proposal: None,
    };
    let action = AskAction {
        schema_version: COMPANY_RECORD_SCHEMA_VERSION,
        ask_id,
        action: AskActionKind::Create,
        expected_head_event_id: None,
        ask: Some(ask),
        reason: None,
    };
    let d_tag = ask_d_tag(fixture.channel_id, ask_id);
    let event = EventBuilder::new(
        Kind::Custom(KIND_ASK_ACTION as u16),
        serde_json::to_string(&action).expect("serialize the employee-proposed hire ask"),
    )
    .tags([
        Tag::parse(["h", fixture.channel_id.to_string().as_str()]).expect("h tag"),
        Tag::parse(["d", d_tag.as_str()]).expect("d tag"),
    ])
    .sign_with_keys(&fixture.employee)
    .expect("sign the employee-proposed hire ask");
    let accepted = crate::handlers::company_records::handle(
        &fixture.tenant,
        &fixture.state,
        event,
        auth(&fixture.employee),
    )
    .await
    .expect("create the employee-proposed hire with the released name");
    assert!(accepted.accepted);

    let linked_hire = parse_hire_head(&hire_head(&fixture, replacement_hire_id).await)
        .expect("parse the linked hire head");
    assert_eq!(linked_hire.status, HireStatus::Proposed);
    assert_eq!(linked_hire.proposal.display_name, display_name);
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn a_legacy_soft_deleted_hire_revision_releases_the_denied_employee_name() {
    let fixture = fixture_without_employee_owner().await;
    let display_name = "Head of Sales";
    let (_denied_hire_id, attachment) = deny_named_employee_hire(&fixture, display_name).await;

    let deleted = sqlx::query(
        "UPDATE events SET deleted_at = NOW() \
         WHERE community_id = $1 AND id = $2 AND deleted_at IS NULL",
    )
    .bind(fixture.tenant.community().as_uuid())
    .bind(attachment.id.to_bytes().as_slice())
    .execute(&fixture.pool)
    .await
    .expect("hide the immutable attachment command for the legacy fallback");
    assert_eq!(deleted.rows_affected(), 1);

    let replacement = named_hire_create(&fixture, Uuid::new_v4(), display_name, "Head of Sales");
    submit(&fixture, sign_hire_action(&fixture.owner, &replacement))
        .await
        .expect("create the replacement from the soft-deleted head revision");
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn a_live_agent_profile_that_was_never_denied_still_blocks_the_name() {
    let fixture = fixture().await;
    let display_name = "Head of Sales";
    publish_employee_profile(&fixture, &fixture.employee, display_name).await;

    let create = named_hire_create(&fixture, Uuid::new_v4(), display_name, "Head of Sales");
    assert_eq!(
        rejection(submit(&fixture, sign_hire_action(&fixture.owner, &create)).await),
        "conflict: employee display name is already in use"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn a_former_denied_employee_with_a_current_head_of_brand_still_blocks_the_name() {
    let fixture = fixture_without_employee_owner().await;
    let display_name = "Head of Sales";
    let (_denied_hire_id, _) = deny_named_employee_hire(&fixture, display_name).await;

    let brand_hire_id = Uuid::new_v4();
    let brand_create = named_hire_create(&fixture, brand_hire_id, "Head of Brand", "Head of Brand");
    submit(&fixture, sign_hire_action(&fixture.owner, &brand_create))
        .await
        .expect("create the Head of Brand hire");
    approve_hire(&fixture, brand_hire_id).await;
    attach_employee_to_hire(&fixture, brand_hire_id, &fixture.employee).await;
    complete_hire_with_employee(&fixture, brand_hire_id, &fixture.employee).await;

    let replacement = named_hire_create(&fixture, Uuid::new_v4(), display_name, "Head of Sales");
    assert_eq!(
        rejection(submit(&fixture, sign_hire_action(&fixture.owner, &replacement)).await),
        "conflict: employee display name is already in use"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn a_real_member_profile_still_blocks_the_name() {
    let fixture = fixture().await;
    let display_name = "Head of Sales";
    let member = Keys::generate();
    fixture
        .state
        .db
        .ensure_user(fixture.tenant.community(), &member.public_key().to_bytes())
        .await
        .expect("ensure the real member");
    fixture
        .state
        .db
        .add_relay_member(
            fixture.tenant.community(),
            &member.public_key().to_hex(),
            "member",
            None,
        )
        .await
        .expect("add the real member");
    publish_employee_profile(&fixture, &member, display_name).await;

    let create = named_hire_create(&fixture, Uuid::new_v4(), display_name, "Head of Sales");
    assert_eq!(
        rejection(submit(&fixture, sign_hire_action(&fixture.owner, &create)).await),
        "conflict: employee display name is already in use"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn a_complete_without_time_zone_keeps_the_legacy_hire_behavior() {
    let fixture = fixture_with(true, false).await;
    let mut complete = hire_ready_to_complete(&fixture, role_pack()).await;
    complete.time_zone = None;
    let event = sign_hire_action(&fixture.owner, &complete);
    submit(&fixture, event.clone())
        .await
        .expect("complete the hire without opting into the new engine");

    let hired =
        parse_hire_head(&hire_head(&fixture, complete.hire_id).await).expect("parse the hire head");
    assert_eq!(hired.status, HireStatus::Hired);
    assert_eq!(hired.source_action_event_id, event.id.to_hex());
    assert_eq!(hired.employee_pubkey, complete.employee_pubkey);
    assert_eq!(hired.introduction_event_id, complete.introduction_event_id);
    assert_eq!(member_heads(&fixture).await.len(), 1);
    assert!(goal_heads(&fixture, complete.hire_id).await.is_empty());
    assert!(duty_heads(&fixture).await.is_empty());
    assert!(channel_workflows(&fixture).await.is_empty());
    assert!(kickoffs(&fixture, complete.hire_id).await.is_empty());

    let replay = submit(&fixture, event.clone())
        .await
        .expect("replay the legacy completion");
    assert!(replay.accepted);
    assert_eq!(replay.event_id, event.id.to_hex());
    assert!(replay.message.starts_with("duplicate:"));
    assert_eq!(member_heads(&fixture).await.len(), 1);
    assert!(goal_heads(&fixture, complete.hire_id).await.is_empty());
    assert!(duty_heads(&fixture).await.is_empty());
    assert!(channel_workflows(&fixture).await.is_empty());
    assert!(kickoffs(&fixture, complete.hire_id).await.is_empty());
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn complete_with_time_zone_creates_the_employee_goal_with_the_hire() {
    let fixture = fixture().await;
    let complete = hire_ready_to_complete(&fixture, role_pack()).await;
    let event = sign_hire_action(&fixture.owner, &complete);
    submit(&fixture, event.clone())
        .await
        .expect("complete the hire");

    let hire =
        parse_hire_head(&hire_head(&fixture, complete.hire_id).await).expect("parse the hire head");
    assert_eq!(hire.status, HireStatus::Hired);
    assert_eq!(
        member_heads(&fixture).await.len(),
        1,
        "member position written"
    );
    let goals = goal_heads(&fixture, complete.hire_id).await;
    assert_eq!(goals.len(), 1, "one goal head for the hire");
    let stored = &goals[0];
    assert_eq!(
        stored.event.pubkey,
        fixture.state.relay_keypair.public_key()
    );
    assert_eq!(stored.channel_id, None);
    let head: GoalHead = serde_json::from_str(&stored.event.content).expect("goal head");
    assert_eq!(head.goal_id, complete.hire_id);
    assert_eq!(head.status, GoalStatus::Active);
    assert_eq!(head.source_action_event_id, event.id.to_hex());
    let goal = head.goal.expect("a live goal");
    assert_eq!(goal.title, OWNS);
    assert_eq!(goal.done_condition, OWNS);
    assert_eq!(goal.owner_pubkey, fixture.employee.public_key().to_hex());
    assert_eq!(goal.parent_goal_id, None);
    assert_eq!(goal.linked_channel_ids, vec![fixture.channel_id]);
    assert_eq!(duty_heads(&fixture).await.len(), 2);
    assert_eq!(channel_workflows(&fixture).await.len(), 2);
    assert_eq!(kickoffs(&fixture, complete.hire_id).await.len(), 1);
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn a_goal_at_the_hire_id_rolls_back_the_whole_completion() {
    let fixture = fixture().await;
    let hire_id = Uuid::new_v4();
    crate::handlers::company_records::handle(
        &fixture.tenant,
        &fixture.state,
        goal_create_event(&fixture, hire_id),
        auth(&fixture.owner),
    )
    .await
    .expect("create the goal before the hire reserves the id");
    let complete = hire_ready_to_complete_at(&fixture, role_pack(), hire_id).await;

    let event = sign_hire_action(&fixture.owner, &complete);
    let message = rejection(submit(&fixture, event.clone()).await);
    assert!(
        message.contains("a goal already uses this hire id"),
        "{message}"
    );
    assert_completion_left_nothing(&fixture, &complete, &event).await;
    let goals = goal_heads(&fixture, complete.hire_id).await;
    assert_eq!(goals.len(), 1);
    let kept: GoalHead = serde_json::from_str(&goals[0].event.content).expect("goal head");
    assert_eq!(kept.title, "An existing company goal");
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn an_existing_hire_reserves_its_id_from_goal_creates() {
    let fixture = fixture().await;
    let complete = hire_ready_to_complete(&fixture, role_pack()).await;
    let before = hire_head(&fixture, complete.hire_id).await;
    let goal_command = goal_create_event(&fixture, complete.hire_id);
    let message = rejection(
        crate::handlers::company_records::handle(
            &fixture.tenant,
            &fixture.state,
            goal_command.clone(),
            auth(&fixture.owner),
        )
        .await,
    );
    assert!(
        message.contains("goal id is reserved for an existing hire"),
        "{message}"
    );
    assert!(goal_heads(&fixture, complete.hire_id).await.is_empty());
    assert!(
        fixture
            .state
            .db
            .get_event_by_id_for_event_write(
                fixture.tenant.community(),
                &goal_command.id.to_bytes(),
            )
            .await
            .expect("read the rejected goal command")
            .is_none(),
        "the rejected goal command is not stored"
    );
    assert_eq!(
        hire_head(&fixture, complete.hire_id).await.event.id,
        before.event.id
    );

    submit(&fixture, sign_hire_action(&fixture.owner, &complete))
        .await
        .expect("the rejected goal create leaves the hire able to complete");
    let goals = goal_heads(&fixture, complete.hire_id).await;
    assert_eq!(goals.len(), 1);
    let head: GoalHead = serde_json::from_str(&goals[0].event.content).expect("hire goal head");
    assert_eq!(head.title, OWNS);
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn complete_creates_role_routines_and_plan_check_with_their_workflows() {
    let fixture = fixture().await;
    let mut complete = hire_ready_to_complete(&fixture, role_pack()).await;
    complete.time_zone = Some("Africa/Johannesburg".into());
    let event = sign_hire_action(&fixture.owner, &complete);
    submit(&fixture, event.clone())
        .await
        .expect("complete the hire");

    let mut duties = duty_heads(&fixture).await;
    duties.sort_by(|left, right| left.1.proposal.title.cmp(&right.1.proposal.title));
    let titles = duties
        .iter()
        .map(|(_, head)| head.proposal.title.as_str())
        .collect::<Vec<_>>();
    assert_eq!(titles, vec![ROLE_DUTY_TITLE, PLAN_CHECK_DUTY_TITLE]);
    let owner = fixture.owner.public_key().to_hex();
    let employee = fixture.employee.public_key().to_hex();
    for (stored, head) in &duties {
        assert_eq!(
            stored.event.pubkey,
            fixture.state.relay_keypair.public_key()
        );
        assert!(validate_duty_head(head).is_ok());
        assert_eq!(head.source_hire_id, Some(complete.hire_id));
        assert_eq!(head.source_ask_id, None);
        assert_eq!(head.source_ask_channel_id, None);
        assert_eq!(head.approved_by_pubkey, owner);
        assert_eq!(head.proposed_by_pubkey, owner);
        assert_eq!(head.source_action_event_id, event.id.to_hex());
        assert_eq!(head.status, DutyStatus::Active);
        assert_eq!(head.proposal.employee_pubkey, employee);
        assert_eq!(head.proposal.channel_id, fixture.channel_id);
        assert_eq!(head.proposal.time_zone, "Africa/Johannesburg");
        let workflow = fixture
            .state
            .db
            .get_workflow(fixture.tenant.community(), head.duty_id)
            .await
            .expect("the routine's workflow exists");
        assert_eq!(
            workflow.owner_pubkey,
            fixture.owner.public_key().to_bytes().to_vec()
        );
        assert_eq!(workflow.channel_id, Some(fixture.channel_id));
        assert!(workflow.enabled);
        assert_eq!(
            hex::encode(&workflow.definition_hash),
            head.workflow_definition_hash
        );
        let definition: WorkflowDef =
            serde_json::from_value(workflow.definition).expect("workflow definition");
        match definition.trigger {
            TriggerDef::Schedule { cron, timezone, .. } => {
                assert_eq!(cron.as_deref(), Some(head.proposal.schedule_cron.as_str()));
                assert_eq!(timezone.as_deref(), Some("Africa/Johannesburg"));
            }
            other => panic!("a routine workflow is scheduled, got {other:?}"),
        }
        assert!(matches!(
            &definition.steps[0].action,
            ActionDef::AskAgent { agent_pubkey, .. } if *agent_pubkey == employee
        ));
    }
    let role_routine = &duties[0].1;
    assert_eq!(role_routine.proposal.schedule_cron, "0 10 * * 1");
    let plan_check = &duties[1].1;
    assert_eq!(plan_check.proposal.schedule_text, PLAN_CHECK_DUTY_SCHEDULE);
    assert_eq!(plan_check.proposal.schedule_cron, "0 9 * * 1");
    assert_eq!(
        plan_check.proposal.instructions,
        PLAN_CHECK_DUTY_INSTRUCTIONS
    );
    assert_eq!(channel_workflows(&fixture).await.len(), 2);
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn a_v1_role_pack_gets_a_title_goal_and_only_the_utc_plan_check_routine() {
    let fixture = fixture().await;
    let mut pack = role_pack();
    pack.owns = None;
    pack.channel = None;
    pack.duties.clear();
    pack.on_hire = None;
    pack.ask_before.clear();
    pack.home = None;
    let complete = hire_ready_to_complete(&fixture, pack).await;
    submit(&fixture, sign_hire_action(&fixture.owner, &complete))
        .await
        .expect("complete a v1 hire");

    let goals = goal_heads(&fixture, complete.hire_id).await;
    assert_eq!(goals.len(), 1);
    let goal = serde_json::from_str::<GoalHead>(&goals[0].event.content)
        .expect("goal head")
        .goal
        .expect("a live goal");
    assert_eq!(goal.title, "Social Media Manager");
    assert_eq!(goal.done_condition, HIRE_GOAL_DEFAULT_DONE_CONDITION);
    let duties = duty_heads(&fixture).await;
    assert_eq!(duties.len(), 1);
    assert_eq!(duties[0].1.proposal.title, PLAN_CHECK_DUTY_TITLE);
    assert_eq!(duties[0].1.proposal.time_zone, DEFAULT_HIRE_TIME_ZONE);
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn an_employee_outside_the_home_channel_rolls_back_the_goal_and_the_hire() {
    let fixture = fixture_with(false, true).await;
    let complete = hire_ready_to_complete(&fixture, role_pack()).await;
    let event = sign_hire_action(&fixture.owner, &complete);
    let message = rejection(submit(&fixture, event.clone()).await);
    assert!(
        message.contains("duty employee is not an active member of the channel"),
        "{message}"
    );
    assert_completion_left_nothing(&fixture, &complete, &event).await;
    assert!(
        goal_heads(&fixture, complete.hire_id).await.is_empty(),
        "the goal written before the routine step rolled back"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn a_founder_outside_the_home_channel_cannot_complete_the_hire() {
    let fixture = fixture_with(true, false).await;
    let complete = hire_ready_to_complete(&fixture, role_pack()).await;
    let event = sign_hire_action(&fixture.owner, &complete);
    let message = rejection(submit(&fixture, event.clone()).await);
    assert!(
        message.contains("the owner must be a member of the home channel"),
        "{message}"
    );
    assert_completion_left_nothing(&fixture, &complete, &event).await;
    assert!(goal_heads(&fixture, complete.hire_id).await.is_empty());
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn an_unknown_time_zone_rolls_back_the_completion() {
    let fixture = fixture().await;
    let mut complete = hire_ready_to_complete(&fixture, role_pack()).await;
    complete.time_zone = Some("Mars/Olympus_Mons".into());
    let event = sign_hire_action(&fixture.owner, &complete);
    let message = rejection(submit(&fixture, event.clone()).await);
    assert!(message.contains("invalid schedule timezone"), "{message}");
    assert_completion_left_nothing(&fixture, &complete, &event).await;
    assert!(goal_heads(&fixture, complete.hire_id).await.is_empty());
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn complete_publishes_exactly_one_workflow_tagged_kickoff() {
    let fixture = fixture().await;
    let complete = hire_ready_to_complete(&fixture, role_pack()).await;
    let event = sign_hire_action(&fixture.owner, &complete);
    submit(&fixture, event.clone())
        .await
        .expect("complete the hire");

    let found = kickoffs(&fixture, complete.hire_id).await;
    assert_eq!(
        found.len(),
        1,
        "one kickoff, found through the employee mention index"
    );
    let kickoff = &found[0];
    assert_eq!(
        kickoff.event.pubkey,
        fixture.state.relay_keypair.public_key()
    );
    assert!(kickoff.event.verify().is_ok());
    assert_eq!(kickoff.channel_id, Some(fixture.channel_id));
    let owner = fixture.owner.public_key().to_hex();
    let employee = fixture.employee.public_key().to_hex();
    let expected = vec![
        vec!["h".to_owned(), fixture.channel_id.to_string()],
        vec!["p".to_owned(), owner.clone()],
        vec!["p".to_owned(), employee.clone()],
        vec!["buzz:workflow".to_owned(), "true".to_owned()],
        vec!["buzz:workflow-owner".to_owned(), owner.clone()],
        vec!["buzz:workflow-mention".to_owned(), employee.clone()],
        vec!["colony:on-hire".to_owned(), complete.hire_id.to_string()],
    ];
    let tags = kickoff
        .event
        .tags
        .iter()
        .map(|tag| tag.as_slice().to_vec())
        .collect::<Vec<_>>();
    assert_eq!(tags, expected);
    let proposal = parse_hire_head(&hire_head(&fixture, complete.hire_id).await)
        .expect("parse the hire head")
        .proposal;
    assert_eq!(
        kickoff.event.content,
        format!(
            "@{} you're hired. Study the business and your sources, then write your first 2-week plan and send it to your manager for approval.",
            proposal.display_name
        )
    );

    // A replay of the accepted command and a fresh complete both leave one kickoff.
    let replay = submit(&fixture, event.clone())
        .await
        .expect("an accepted completion replay returns its duplicate result");
    assert!(replay.accepted);
    assert_eq!(replay.event_id, event.id.to_hex());
    assert!(replay.message.starts_with("duplicate:"));
    let mut second = complete.clone();
    second.expected_head_event_id = Some(
        hire_head(&fixture, complete.hire_id)
            .await
            .event
            .id
            .to_hex(),
    );
    let message = rejection(submit(&fixture, sign_hire_action(&fixture.owner, &second)).await);
    assert!(
        message.contains("founder sign-off is required before hiring"),
        "{message}"
    );
    assert_eq!(
        kickoffs(&fixture, complete.hire_id).await.len(),
        1,
        "once per hire"
    );
    assert_eq!(goal_heads(&fixture, complete.hire_id).await.len(), 1);
    assert_eq!(duty_heads(&fixture).await.len(), 2);
    assert_eq!(channel_workflows(&fixture).await.len(), 2);
}

// ---- hiring into a function slot, and slots that never keep a lead who cannot work ----

async fn set_slot_hire(
    fixture: &Fixture,
    keys: &Keys,
    hire_id: Uuid,
    function: CompanyFunction,
) -> Result<IngestResult, IngestError> {
    let expected = crate::handlers::company_access::current_access_head(
        &fixture.state,
        fixture.tenant.community(),
        &buzz_core::company_access::slot_hire_d_tag(hire_id),
    )
    .await
    .expect("query the slot hire head")
    .map(|stored| stored.event.id.to_hex());
    let action = AccessAction {
        schema_version: COMPANY_RECORD_SCHEMA_VERSION,
        op: AccessOp::SlotHireSet,
        access_id: None,
        gap_id: None,
        hire_id: Some(hire_id),
        entry: None,
        gap: None,
        function: Some(function),
        reason: None,
        expected_head_event_id: expected,
    };
    let event = buzz_sdk::company_records::build_access_action(&action)
        .expect("build the slot hire action")
        .sign_with_keys(keys)
        .expect("sign the slot hire action");
    crate::handlers::company_access::handle(&fixture.tenant, &fixture.state, event, auth(keys))
        .await
}

async fn slot_head(fixture: &Fixture, function: CompanyFunction) -> Option<FunctionHead> {
    crate::handlers::company_functions::current_function_head(
        &fixture.state,
        fixture.tenant.community(),
        function,
    )
    .await
    .expect("query the function head")
    .map(|stored| serde_json::from_str(&stored.event.content).expect("function head"))
}

/// An owner write on one function slot, against its current head.
async fn write_slot(
    fixture: &Fixture,
    function: CompanyFunction,
    kind: FunctionActionKind,
    lead: Option<String>,
) -> Result<IngestResult, IngestError> {
    let expected = crate::handlers::company_functions::current_function_head(
        &fixture.state,
        fixture.tenant.community(),
        function,
    )
    .await
    .expect("query the function head")
    .map(|stored| stored.event.id.to_hex());
    let action = FunctionAction {
        schema_version: COMPANY_RECORD_SCHEMA_VERSION,
        function,
        kind,
        lead_pubkey: lead,
        expected_head_event_id: expected,
    };
    let event = buzz_sdk::company_records::build_function_action(&action)
        .expect("build the function action")
        .sign_with_keys(&fixture.owner)
        .expect("sign the function action");
    crate::handlers::company_functions::handle(
        &fixture.tenant,
        &fixture.state,
        event,
        auth(&fixture.owner),
    )
    .await
}

/// A human relay member that leads `function`.
async fn member_lead(fixture: &Fixture, function: CompanyFunction) -> Keys {
    let lead = Keys::generate();
    fixture
        .state
        .db
        .add_relay_member(
            fixture.tenant.community(),
            &lead.public_key().to_hex(),
            "member",
            None,
        )
        .await
        .expect("add the member lead");
    write_slot(
        fixture,
        function,
        FunctionActionKind::AssignLead,
        Some(lead.public_key().to_hex()),
    )
    .await
    .expect("assign the member as lead");
    assert_eq!(
        slot_head(fixture, function).await.expect("slot head").state,
        SlotState::Filled
    );
    lead
}

/// Hires the employee into `function` and returns once the hire is complete.
async fn employee_leads(fixture: &Fixture, function: CompanyFunction) {
    let complete =
        hire_ready_to_complete_for(fixture, role_pack(), Uuid::new_v4(), Some(function)).await;
    submit(fixture, sign_hire_action(&fixture.owner, &complete))
        .await
        .expect("complete the hire");
    let head = slot_head(fixture, function)
        .await
        .expect("the hire filled its slot");
    assert_eq!(head.state, SlotState::Filled);
    assert_eq!(
        head.lead_pubkey,
        Some(fixture.employee.public_key().to_hex())
    );
}

async fn member_position_action(
    fixture: &Fixture,
    action: MemberPositionActionKind,
) -> Result<IngestResult, IngestError> {
    let expected = member_heads(fixture).await[0].event.id.to_hex();
    let action = MemberPositionAction {
        schema_version: COMPANY_RECORD_SCHEMA_VERSION,
        pubkey: fixture.employee.public_key().to_hex(),
        action,
        expected_head_event_id: Some(expected),
        title: None,
        manager_pubkey: None,
        reason: Some("Testing the slot".into()),
    };
    let event = EventBuilder::new(
        Kind::Custom(buzz_core::kind::KIND_MEMBER_POSITION_ACTION as u16),
        serde_json::to_string(&action).expect("serialize the member action"),
    )
    .tags([Tag::parse([
        "d",
        member_d_tag(&action.pubkey).expect("member d tag").as_str(),
    ])
    .expect("d tag")])
    .sign_with_keys(&fixture.owner)
    .expect("sign the member action");
    crate::handlers::company_member_records::handle(
        &fixture.tenant,
        &fixture.state,
        event,
        auth(&fixture.owner),
    )
    .await
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn completing_a_hire_fills_the_slot_its_proposal_named() {
    let fixture = fixture().await;
    employee_leads(&fixture, CompanyFunction::Finance).await;
    for other in [
        CompanyFunction::Sales,
        CompanyFunction::Operations,
        CompanyFunction::CustomerSuccess,
        CompanyFunction::Brand,
    ] {
        assert!(
            slot_head(&fixture, other).await.is_none(),
            "{other:?} is untouched"
        );
    }
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn a_hire_with_no_slot_leaves_every_slot_alone() {
    let fixture = fixture().await;
    let complete = hire_ready_to_complete(&fixture, role_pack()).await;
    submit(&fixture, sign_hire_action(&fixture.owner, &complete))
        .await
        .expect("complete the hire");
    for function in CompanyFunction::ALL {
        assert!(slot_head(&fixture, function).await.is_none());
    }
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn a_slot_that_gained_another_active_lead_keeps_it_when_the_hire_completes() {
    let fixture = fixture().await;
    let complete = hire_ready_to_complete_for(
        &fixture,
        role_pack(),
        Uuid::new_v4(),
        Some(CompanyFunction::Finance),
    )
    .await;
    let bystander = member_lead(&fixture, CompanyFunction::Finance).await;
    submit(&fixture, sign_hire_action(&fixture.owner, &complete))
        .await
        .expect("the hire still completes");

    let hire =
        parse_hire_head(&hire_head(&fixture, complete.hire_id).await).expect("parse the hire head");
    assert_eq!(hire.status, HireStatus::Hired);
    let head = slot_head(&fixture, CompanyFunction::Finance)
        .await
        .expect("slot head");
    assert_eq!(head.lead_pubkey, Some(bystander.public_key().to_hex()));
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn a_slot_with_a_lead_cannot_be_chosen_for_a_hire() {
    let fixture = fixture().await;
    let hire_id = Uuid::new_v4();
    create_hire(&fixture, role_pack(), hire_id).await;
    member_lead(&fixture, CompanyFunction::Sales).await;
    let message =
        rejection(set_slot_hire(&fixture, &fixture.owner, hire_id, CompanyFunction::Sales).await);
    assert!(message.contains("already has a lead"), "{message}");
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn the_slot_cannot_be_chosen_after_the_owner_decided() {
    let fixture = fixture().await;
    let hire_id = Uuid::new_v4();
    create_hire(&fixture, role_pack(), hire_id).await;
    let approve = hire_action(
        hire_id,
        HireActionKind::Approve,
        Some(hire_head(&fixture, hire_id).await.event.id.to_hex()),
    );
    submit(&fixture, sign_hire_action(&fixture.owner, &approve))
        .await
        .expect("owner approval");
    let message =
        rejection(set_slot_hire(&fixture, &fixture.owner, hire_id, CompanyFunction::Finance).await);
    assert!(message.contains("waiting for a decision"), "{message}");
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn a_member_who_did_not_propose_the_hire_cannot_choose_its_slot() {
    let fixture = fixture().await;
    let hire_id = Uuid::new_v4();
    create_hire(&fixture, role_pack(), hire_id).await;
    let stranger = Keys::generate();
    fixture
        .state
        .db
        .add_relay_member(
            fixture.tenant.community(),
            &stranger.public_key().to_hex(),
            "member",
            None,
        )
        .await
        .expect("add the member");
    let message =
        rejection(set_slot_hire(&fixture, &stranger, hire_id, CompanyFunction::Finance).await);
    assert!(
        message
            .contains("only the owner, an admin or the proposer of the hire can choose its slot"),
        "{message}"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn pausing_the_lead_clears_the_slot() {
    let fixture = fixture().await;
    employee_leads(&fixture, CompanyFunction::Finance).await;
    member_position_action(&fixture, MemberPositionActionKind::Pause)
        .await
        .expect("pause the lead");
    let head = slot_head(&fixture, CompanyFunction::Finance)
        .await
        .expect("slot head");
    assert_eq!(head.state, SlotState::Empty);
    assert_eq!(head.lead_pubkey, None);
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn terminating_the_lead_clears_the_slot() {
    let fixture = fixture().await;
    employee_leads(&fixture, CompanyFunction::Sales).await;
    member_position_action(&fixture, MemberPositionActionKind::Terminate)
        .await
        .expect("terminate the lead");
    let head = slot_head(&fixture, CompanyFunction::Sales)
        .await
        .expect("slot head");
    assert_eq!(head.state, SlotState::Empty);
    assert_eq!(head.lead_pubkey, None);
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn removing_a_member_lead_from_the_relay_clears_the_slot() {
    let fixture = fixture().await;
    let lead = member_lead(&fixture, CompanyFunction::Brand).await;
    let removal = EventBuilder::new(
        Kind::from(buzz_core::kind::RELAY_ADMIN_REMOVE_MEMBER as u16),
        "",
    )
    .tags([Tag::parse(["p", lead.public_key().to_hex().as_str()]).expect("p tag")])
    .sign_with_keys(&fixture.owner)
    .expect("sign the removal");
    crate::handlers::relay_admin::handle_relay_admin_event(
        &fixture.tenant,
        &fixture.state,
        &removal,
    )
    .await
    .expect("the owner removes the member");
    let head = slot_head(&fixture, CompanyFunction::Brand)
        .await
        .expect("slot head");
    assert_eq!(head.state, SlotState::Empty);
    assert_eq!(head.lead_pubkey, None);
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn a_member_lead_who_leaves_the_relay_clears_the_slot() {
    let fixture = fixture().await;
    let lead = member_lead(&fixture, CompanyFunction::CustomerSuccess).await;
    crate::handlers::ingest::remove_leaving_member(
        &fixture.tenant,
        &fixture.state,
        &lead.public_key().to_hex(),
        &"e".repeat(64),
    )
    .await
    .expect("the member leaves");
    let head = slot_head(&fixture, CompanyFunction::CustomerSuccess)
        .await
        .expect("slot head");
    assert_eq!(head.state, SlotState::Empty);
    assert_eq!(head.lead_pubkey, None);
}

#[tokio::test]
#[ignore = "requires disposable Postgres"]
async fn archiving_the_lead_clears_the_slot() {
    let fixture = fixture().await;
    employee_leads(&fixture, CompanyFunction::Operations).await;
    let employee_hex = fixture.employee.public_key().to_hex();
    let archive = EventBuilder::new(
        Kind::from(buzz_core::kind::KIND_IA_ARCHIVE_REQUEST as u16),
        "",
    )
    .tags([
        Tag::parse(["-"]).expect("protected tag"),
        Tag::parse(["p", employee_hex.as_str()]).expect("p tag"),
    ])
    .sign_with_keys(&fixture.owner)
    .expect("sign the archive request");
    crate::handlers::identity_archive::handle_identity_archive_event(
        &fixture.tenant,
        &fixture.state,
        &archive,
    )
    .await
    .expect("the lead is archived");
    let head = slot_head(&fixture, CompanyFunction::Operations)
        .await
        .expect("slot head");
    assert_eq!(head.state, SlotState::Empty);
    assert_eq!(head.lead_pubkey, None);
}
