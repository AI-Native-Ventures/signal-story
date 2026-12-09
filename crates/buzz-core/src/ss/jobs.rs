//! Mac job queue types. Job inputs are typed ids only, never free text: anything an
//! owner or a web page wrote reaches an agent only as quoted data through a tool.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// The most prospects one `scout_read_pages` job may read.
pub const MAX_PROSPECTS_PER_READ: usize = 20;
/// Total runs a job gets: the first try plus two retries.
pub const MAX_RUNS: u32 = 3;

/// The seven agents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentSlug {
    /// Finds and reads prospects.
    Scout,
    /// Prepares lists and reads replies.
    Messenger,
    /// Designs websites.
    Designer,
    /// Customer support.
    Support,
    /// Customer success.
    Success,
    /// Publishes websites.
    Publisher,
    /// Keeps the books.
    Bookkeeper,
}

impl AgentSlug {
    /// The slug as stored in `ss_agents.slug`.
    pub fn as_str(self) -> &'static str {
        match self {
            AgentSlug::Scout => "scout",
            AgentSlug::Messenger => "messenger",
            AgentSlug::Designer => "designer",
            AgentSlug::Support => "support",
            AgentSlug::Success => "success",
            AgentSlug::Publisher => "publisher",
            AgentSlug::Bookkeeper => "bookkeeper",
        }
    }

    /// Parse a stored slug.
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "scout" => AgentSlug::Scout,
            "messenger" => AgentSlug::Messenger,
            "designer" => AgentSlug::Designer,
            "support" => AgentSlug::Support,
            "success" => AgentSlug::Success,
            "publisher" => AgentSlug::Publisher,
            "bookkeeper" => AgentSlug::Bookkeeper,
            _ => return None,
        })
    }
}

/// The four Phase 2 job types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JobType {
    /// Scout: one page of Google Maps results for a campaign.
    ScoutFindProspects,
    /// Scout: read up to 20 prospects' websites.
    ScoutReadPages,
    /// Messenger: prepare the daily list.
    MessengerPrepareList,
    /// Messenger: classify one inbound reply.
    MessengerReadReply,
}

impl JobType {
    /// The value stored in `ss_agent_jobs.job_type`.
    pub fn as_str(self) -> &'static str {
        match self {
            JobType::ScoutFindProspects => "scout_find_prospects",
            JobType::ScoutReadPages => "scout_read_pages",
            JobType::MessengerPrepareList => "messenger_prepare_list",
            JobType::MessengerReadReply => "messenger_read_reply",
        }
    }

    /// Parse a stored job type.
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "scout_find_prospects" => JobType::ScoutFindProspects,
            "scout_read_pages" => JobType::ScoutReadPages,
            "messenger_prepare_list" => JobType::MessengerPrepareList,
            "messenger_read_reply" => JobType::MessengerReadReply,
            _ => return None,
        })
    }

    /// The agent that runs this job type.
    pub fn agent(self) -> AgentSlug {
        match self {
            JobType::ScoutFindProspects | JobType::ScoutReadPages => AgentSlug::Scout,
            JobType::MessengerPrepareList | JobType::MessengerReadReply => AgentSlug::Messenger,
        }
    }
}

/// Why job inputs were refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum JobInputError {
    /// The JSON is not the shape this job type takes (unknown field, missing field, not a uuid).
    #[error("job inputs for {job_type} are not valid: {reason}")]
    Shape {
        /// The job type that was being parsed.
        job_type: &'static str,
        /// What serde said.
        reason: String,
    },
    /// `prospectIds` must hold 1 to 20 ids.
    #[error("prospectIds must hold 1 to {MAX_PROSPECTS_PER_READ} ids, got {0}")]
    ProspectCount(usize),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CampaignOnly {
    campaign_id: Uuid,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReadPagesRaw {
    campaign_id: Uuid,
    prospect_ids: Vec<Uuid>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ListOnly {
    list_id: Uuid,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MessageOnly {
    message_id: Uuid,
}

/// Typed, validated job inputs: ids only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum JobInputs {
    /// Inputs of `scout_find_prospects`.
    ScoutFindProspects {
        /// The campaign to search for.
        #[serde(rename = "campaignId")]
        campaign_id: Uuid,
    },
    /// Inputs of `scout_read_pages`.
    ScoutReadPages {
        /// The campaign the prospects belong to.
        #[serde(rename = "campaignId")]
        campaign_id: Uuid,
        /// 1 to 20 prospects to read.
        #[serde(rename = "prospectIds")]
        prospect_ids: Vec<Uuid>,
    },
    /// Inputs of `messenger_prepare_list`.
    MessengerPrepareList {
        /// The daily list to prepare.
        #[serde(rename = "listId")]
        list_id: Uuid,
    },
    /// Inputs of `messenger_read_reply`.
    MessengerReadReply {
        /// The inbound message to read.
        #[serde(rename = "messageId")]
        message_id: Uuid,
    },
}

impl JobInputs {
    /// Parse and validate the stored JSON for a job type. Unknown fields, free text,
    /// non-uuid ids and out-of-range id counts are all errors.
    pub fn parse(job_type: JobType, json: &Value) -> Result<Self, JobInputError> {
        let shape = |e: serde_json::Error| JobInputError::Shape {
            job_type: job_type.as_str(),
            reason: e.to_string(),
        };
        match job_type {
            JobType::ScoutFindProspects => {
                let v = CampaignOnly::deserialize(json).map_err(shape)?;
                Ok(JobInputs::ScoutFindProspects {
                    campaign_id: v.campaign_id,
                })
            }
            JobType::ScoutReadPages => {
                let v = ReadPagesRaw::deserialize(json).map_err(shape)?;
                let n = v.prospect_ids.len();
                if n == 0 || n > MAX_PROSPECTS_PER_READ {
                    return Err(JobInputError::ProspectCount(n));
                }
                Ok(JobInputs::ScoutReadPages {
                    campaign_id: v.campaign_id,
                    prospect_ids: v.prospect_ids,
                })
            }
            JobType::MessengerPrepareList => {
                let v = ListOnly::deserialize(json).map_err(shape)?;
                Ok(JobInputs::MessengerPrepareList { list_id: v.list_id })
            }
            JobType::MessengerReadReply => {
                let v = MessageOnly::deserialize(json).map_err(shape)?;
                Ok(JobInputs::MessengerReadReply {
                    message_id: v.message_id,
                })
            }
        }
    }

    /// The job type these inputs belong to.
    pub fn job_type(&self) -> JobType {
        match self {
            JobInputs::ScoutFindProspects { .. } => JobType::ScoutFindProspects,
            JobInputs::ScoutReadPages { .. } => JobType::ScoutReadPages,
            JobInputs::MessengerPrepareList { .. } => JobType::MessengerPrepareList,
            JobInputs::MessengerReadReply { .. } => JobType::MessengerReadReply,
        }
    }

    /// The JSON stored in `ss_agent_jobs.inputs` (ids only).
    pub fn to_json(&self) -> Value {
        // Serializing uuids and vectors of uuids cannot fail.
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

/// Where a job is in its life. `attempts` counts runs that already failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobState {
    /// Waiting for its home computer to claim it.
    Queued {
        /// Failed runs so far.
        attempts: u32,
    },
    /// Claimed, not yet started.
    Claimed {
        /// Failed runs so far.
        attempts: u32,
    },
    /// Running on the Mac.
    Running {
        /// Failed runs so far.
        attempts: u32,
    },
    /// Finished well.
    Done,
    /// Failed its third run.
    Failed,
    /// Cancelled before it finished.
    Cancelled,
}

impl JobState {
    /// The value stored in `ss_agent_jobs.status`.
    pub fn status(self) -> &'static str {
        match self {
            JobState::Queued { .. } => "queued",
            JobState::Claimed { .. } => "claimed",
            JobState::Running { .. } => "running",
            JobState::Done => "done",
            JobState::Failed => "failed",
            JobState::Cancelled => "cancelled",
        }
    }
}

/// Something that happens to a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// A computer claims the job.
    Claim,
    /// The runner starts it.
    Start,
    /// The runner reports success.
    Complete,
    /// The runner reports failure.
    Fail,
    /// The lease ran out without a heartbeat.
    LeaseExpired,
    /// An admin cancels it.
    Cancel,
}

/// The next state. A job gets [`MAX_RUNS`] runs in total: it is retried twice, then
/// failed. A lease that expires counts as a failed run. Finished jobs never move, and
/// an event that makes no sense for the state changes nothing.
pub fn next_state(state: JobState, event: Event) -> JobState {
    use JobState::*;
    let retry = |attempts: u32| {
        let failed_runs = attempts.saturating_add(1);
        if failed_runs >= MAX_RUNS {
            Failed
        } else {
            Queued {
                attempts: failed_runs,
            }
        }
    };
    match (state, event) {
        (Queued { attempts }, Event::Claim) => Claimed { attempts },
        (Claimed { attempts }, Event::Start) => Running { attempts },
        (Claimed { .. } | Running { .. }, Event::Complete) => Done,
        (Claimed { attempts } | Running { attempts }, Event::Fail | Event::LeaseExpired) => {
            retry(attempts)
        }
        (Queued { .. } | Claimed { .. } | Running { .. }, Event::Cancel) => Cancelled,
        (s, _) => s,
    }
}

/// How a daily cap behaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapRule {
    /// At the cap the agent pauses until the next Johannesburg day.
    PauseAtCap,
    /// No cap applies.
    NoCap,
}

/// The answer to "may one more run today?".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapDecision {
    /// One more may run.
    Allow,
    /// The cap is reached: pause.
    Pause,
}

/// 59 done of a cap of 60 allows one more; 60 pauses.
pub fn cap_decision(done_today: u32, cap: u32, rule: CapRule) -> CapDecision {
    match rule {
        CapRule::NoCap => CapDecision::Allow,
        CapRule::PauseAtCap if done_today < cap => CapDecision::Allow,
        CapRule::PauseAtCap => CapDecision::Pause,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use uuid::Uuid;

    fn id() -> Uuid {
        Uuid::parse_str("11111111-1111-4111-8111-111111111111").unwrap()
    }

    #[test]
    fn inputs_reject_unknown_fields_and_free_text() {
        let err = JobInputs::parse(
            JobType::MessengerReadReply,
            &json!({"messageId": id().to_string(), "text": "hi"}),
        );
        assert!(err.is_err());

        let ids: Vec<String> = (0..21).map(|_| Uuid::new_v4().to_string()).collect();
        let err = JobInputs::parse(
            JobType::ScoutReadPages,
            &json!({"campaignId": id().to_string(), "prospectIds": ids}),
        );
        assert!(err.is_err());

        let ok = JobInputs::parse(
            JobType::MessengerReadReply,
            &json!({"messageId": id().to_string()}),
        )
        .unwrap();
        let v = ok.to_json();
        let obj = v.as_object().unwrap();
        assert_eq!(obj.len(), 1);
        assert_eq!(obj["messageId"], json!(id().to_string()));
    }

    #[test]
    fn inputs_reject_non_uuid_and_missing_and_wrong_shape() {
        for (t, v) in [
            (
                JobType::MessengerReadReply,
                json!({"messageId": "hello there"}),
            ),
            (JobType::MessengerReadReply, json!({})),
            (JobType::MessengerReadReply, json!("text")),
            (
                JobType::MessengerPrepareList,
                json!({"campaignId": id().to_string()}),
            ),
            (JobType::ScoutFindProspects, json!({"campaignId": 5})),
            (JobType::ScoutFindProspects, json!(null)),
        ] {
            assert!(JobInputs::parse(t, &v).is_err(), "{t:?} {v}");
        }
    }

    #[test]
    fn read_pages_takes_one_to_twenty_ids() {
        let mk = |n: usize| {
            let ids: Vec<String> = (0..n).map(|_| Uuid::new_v4().to_string()).collect();
            json!({"campaignId": id().to_string(), "prospectIds": ids})
        };
        assert!(JobInputs::parse(JobType::ScoutReadPages, &mk(0)).is_err());
        assert!(JobInputs::parse(JobType::ScoutReadPages, &mk(1)).is_ok());
        assert!(JobInputs::parse(JobType::ScoutReadPages, &mk(20)).is_ok());
        assert!(JobInputs::parse(JobType::ScoutReadPages, &mk(21)).is_err());
    }

    #[test]
    fn every_type_round_trips_and_names_its_agent() {
        let cases = [
            (
                JobType::ScoutFindProspects,
                json!({"campaignId": id().to_string()}),
                AgentSlug::Scout,
                "scout_find_prospects",
            ),
            (
                JobType::ScoutReadPages,
                json!({"campaignId": id().to_string(), "prospectIds": [id().to_string()]}),
                AgentSlug::Scout,
                "scout_read_pages",
            ),
            (
                JobType::MessengerPrepareList,
                json!({"listId": id().to_string()}),
                AgentSlug::Messenger,
                "messenger_prepare_list",
            ),
            (
                JobType::MessengerReadReply,
                json!({"messageId": id().to_string()}),
                AgentSlug::Messenger,
                "messenger_read_reply",
            ),
        ];
        for (t, v, agent, name) in cases {
            let parsed = JobInputs::parse(t, &v).unwrap();
            assert_eq!(parsed.job_type(), t);
            assert_eq!(parsed.to_json(), v);
            assert_eq!(t.agent(), agent);
            assert_eq!(t.as_str(), name);
            assert_eq!(JobType::parse(name), Some(t));
        }
        assert_eq!(JobType::parse("scout_write_poem"), None);
    }

    #[test]
    fn agent_slugs_match_the_seven() {
        let all = [
            "scout",
            "messenger",
            "designer",
            "support",
            "success",
            "publisher",
            "bookkeeper",
        ];
        for s in all {
            assert_eq!(AgentSlug::parse(s).unwrap().as_str(), s);
        }
        assert_eq!(AgentSlug::parse("ceo"), None);
    }

    #[test]
    fn retry_twice_then_fail() {
        let s = JobState::Running { attempts: 0 };
        let s = next_state(s, Event::Fail);
        assert_eq!(s, JobState::Queued { attempts: 1 });
        let s = next_state(next_state(s, Event::Claim), Event::Start);
        let s = next_state(s, Event::Fail);
        assert_eq!(s, JobState::Queued { attempts: 2 });
        let s = next_state(next_state(s, Event::Claim), Event::Start);
        let s = next_state(s, Event::Fail);
        assert_eq!(s, JobState::Failed);
    }

    #[test]
    fn a_huge_attempt_count_fails_the_job_without_overflow() {
        let s = next_state(JobState::Running { attempts: u32::MAX }, Event::Fail);
        assert_eq!(s, JobState::Failed);
    }

    #[test]
    fn lease_expiry_counts_as_a_failed_run() {
        let s = next_state(JobState::Claimed { attempts: 2 }, Event::LeaseExpired);
        assert_eq!(s, JobState::Failed);
        let s = next_state(JobState::Running { attempts: 0 }, Event::LeaseExpired);
        assert_eq!(s, JobState::Queued { attempts: 1 });
    }

    #[test]
    fn happy_path_and_cancel() {
        let s = next_state(JobState::Queued { attempts: 0 }, Event::Claim);
        assert_eq!(s, JobState::Claimed { attempts: 0 });
        let s = next_state(s, Event::Start);
        assert_eq!(s, JobState::Running { attempts: 0 });
        assert_eq!(next_state(s, Event::Complete), JobState::Done);
        assert_eq!(
            next_state(JobState::Queued { attempts: 1 }, Event::Cancel),
            JobState::Cancelled
        );
        assert_eq!(
            next_state(JobState::Running { attempts: 1 }, Event::Cancel),
            JobState::Cancelled
        );
    }

    #[test]
    fn finished_jobs_never_move_and_bad_events_change_nothing() {
        for done in [JobState::Done, JobState::Failed, JobState::Cancelled] {
            for e in [
                Event::Claim,
                Event::Start,
                Event::Complete,
                Event::Fail,
                Event::LeaseExpired,
                Event::Cancel,
            ] {
                assert_eq!(next_state(done, e), done);
            }
        }
        // Cannot complete or fail a job nobody claimed.
        let q = JobState::Queued { attempts: 0 };
        assert_eq!(next_state(q, Event::Complete), q);
        assert_eq!(next_state(q, Event::Fail), q);
    }

    #[test]
    fn status_words_match_the_table() {
        assert_eq!(JobState::Queued { attempts: 0 }.status(), "queued");
        assert_eq!(JobState::Claimed { attempts: 0 }.status(), "claimed");
        assert_eq!(JobState::Running { attempts: 0 }.status(), "running");
        assert_eq!(JobState::Done.status(), "done");
        assert_eq!(JobState::Failed.status(), "failed");
        assert_eq!(JobState::Cancelled.status(), "cancelled");
    }

    #[test]
    fn cap() {
        assert_eq!(
            cap_decision(59, 60, CapRule::PauseAtCap),
            CapDecision::Allow
        );
        assert_eq!(
            cap_decision(60, 60, CapRule::PauseAtCap),
            CapDecision::Pause
        );
        assert_eq!(
            cap_decision(61, 60, CapRule::PauseAtCap),
            CapDecision::Pause
        );
        assert_eq!(cap_decision(0, 0, CapRule::PauseAtCap), CapDecision::Pause);
        assert_eq!(cap_decision(500, 60, CapRule::NoCap), CapDecision::Allow);
    }
}
