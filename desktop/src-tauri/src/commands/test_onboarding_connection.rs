//! First-run connection proof, using the selected adapter and launch environment.
use crate::managed_agents::{normalize_agent_args, resolve_command, GlobalAgentConfig};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    process::Command,
    sync::{LazyLock, Mutex},
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager};
use tokio_util::sync::CancellationToken;

static CONNECTION_TEST: LazyLock<tokio::sync::Mutex<()>> =
    LazyLock::new(|| tokio::sync::Mutex::new(()));

// A cancellation file belongs to a single fresh probe directory. No user files are read.
static LATEST_REQUEST: Mutex<Option<(String, CancellationToken)>> = Mutex::new(None);
static ACTIVE_TEST: Mutex<Option<(String, PathBuf)>> = Mutex::new(None);
// Free models can queue for minutes; buzz-acp retries a silent attempt inside this budget.
const CONNECTION_TIMEOUT_SECS: u64 = 300;
const CONNECTION_OUTER_TIMEOUT_SECS: u64 = CONNECTION_TIMEOUT_SECS + 20;

/// Native launch flag, default OFF. Exposes no authorization or credentials.
#[tauri::command]
pub fn colony_credits_gateway_enabled() -> bool {
    crate::managed_agents::credits_gateway::enabled()
}

/// The relay a Colony Agent proof runs against.
#[derive(Debug, PartialEq, Eq)]
struct ProbeRelay {
    relay: String,
    /// The workspace relay must still equal `relay` while the proof runs.
    follows_workspace: bool,
}

/// First-run onboarding proves the Colony Agent before the business is applied,
/// when the workspace relay is only the root host and the owner has joined
/// nothing on it. The caller then names the business's relay; it must be a
/// plain relay origin (https, or loopback for development), and the proof is
/// bound to that relay rather than the workspace.
fn credits_probe_relay(
    requested: Option<&str>,
    workspace_relay: String,
) -> Result<ProbeRelay, String> {
    let Some(requested) = requested.map(str::trim).filter(|url| !url.is_empty()) else {
        return Ok(ProbeRelay {
            relay: workspace_relay,
            follows_workspace: true,
        });
    };
    let origin = buzz_agent_pkg::credits_gateway::gateway_origin(requested).map_err(|_| {
        "Signal Story could not read this business's address. Try again.".to_owned()
    })?;
    Ok(ProbeRelay {
        relay: origin
            .replacen("https://", "wss://", 1)
            .replacen("http://", "ws://", 1),
        follows_workspace: false,
    })
}

/// Whether the proof may keep going: not cancelled, same signer, and, when it
/// follows the workspace, the workspace has not moved to another relay.
fn probe_is_current(
    cancelled: bool,
    probe: &ProbeRelay,
    workspace_relay: &str,
    signer_unchanged: bool,
) -> bool {
    !cancelled && (!probe.follows_workspace || workspace_relay == probe.relay) && signer_unchanged
}

/// Cancel only the named active attempt; stale UI cleanup cannot stop a newer test.
#[tauri::command]
pub fn cancel_onboarding_connection_test(request_id: String) -> Result<(), String> {
    let latest = LATEST_REQUEST
        .lock()
        .map_err(|_| "Connection cancellation is unavailable.")?;
    if let Some((id, token)) = latest.as_ref() {
        if id == &request_id {
            token.cancel();
        }
    }
    let active = ACTIVE_TEST
        .lock()
        .map_err(|_| "Connection cancellation is unavailable.")?;
    if let Some((id, path)) = active.as_ref() {
        if id == &request_id {
            std::fs::write(path, [])
                .map_err(|_| "Could not cancel the connection test. Try again.")?;
        }
    }
    Ok(())
}

struct ActiveTestGuard(String);
impl Drop for ActiveTestGuard {
    fn drop(&mut self) {
        if let Ok(mut latest) = LATEST_REQUEST.lock() {
            if latest.as_ref().is_some_and(|(id, _)| id == &self.0) {
                *latest = None;
            }
        }
        if let Ok(mut active) = ACTIVE_TEST.lock() {
            if active.as_ref().is_some_and(|(id, _)| id == &self.0) {
                *active = None;
            }
        }
    }
}

async fn acquire_connection_test(
    cancel: CancellationToken,
) -> Result<tokio::sync::MutexGuard<'static, ()>, String> {
    tokio::time::timeout(Duration::from_secs(CONNECTION_OUTER_TIMEOUT_SECS), async {
        loop {
            if cancel.is_cancelled() {
                return Err("Connection test cancelled.".to_owned());
            }
            if let Ok(guard) = CONNECTION_TEST.try_lock() {
                break Ok::<_, String>(guard);
            }
            {
                let active = ACTIVE_TEST
                    .lock()
                    .map_err(|_| "Connection cancellation is unavailable.")?;
                if let Some((_, path)) = active.as_ref() {
                    std::fs::write(path, [])
                        .map_err(|_| "Could not stop the previous connection test.")?;
                }
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .map_err(|_| "The previous connection test could not stop. Try again.")?
}

/// Send a bounded first hello through the selected runtime's real ACP turn path.
#[tauri::command]
pub async fn test_onboarding_connection(
    app: AppHandle,
    config: GlobalAgentConfig,
    request_id: String,
    business: Option<serde_json::Value>,
    relay_url: Option<String>,
) -> Result<Value, String> {
    let cancel = CancellationToken::new();
    {
        let mut latest = LATEST_REQUEST
            .lock()
            .map_err(|_| "Connection cancellation is unavailable.")?;
        if let Some((_, previous)) = latest.take() {
            previous.cancel();
        }
        *latest = Some((request_id.clone(), cancel.clone()));
    }
    let _active = ActiveTestGuard(request_id.clone());
    let _test = acquire_connection_test(cancel.clone()).await?;
    let workdir =
        tempfile::tempdir().map_err(|_| "Could not create a temporary connection workspace.")?;
    let cancel_path = workdir.path().join("cancel");
    *ACTIVE_TEST
        .lock()
        .map_err(|_| "Connection cancellation is unavailable.")? =
        Some((request_id.clone(), cancel_path.clone()));
    crate::managed_agents::validate_user_env_keys(&config.env_vars)?;
    let id = config
        .preferred_runtime
        .as_deref()
        .ok_or("Choose an AI harness before testing.")?;
    let runtime = crate::managed_agents::known_acp_runtime_exact(id)
        .ok_or("Connection testing is unavailable for this harness. Choose another connection.")?;
    let credits_selected = config.provider.as_deref() == Some("colony-credits");
    crate::managed_agents::credits_gateway::validate_selection(
        credits_selected,
        crate::managed_agents::credits_gateway::enabled(),
        Some(id),
        &crate::managed_agents::BackendKind::Local,
    )?;
    let credits_context = if credits_selected {
        let state = app.state::<crate::app_state::AppState>();
        Some((
            credits_probe_relay(
                relay_url.as_deref(),
                crate::relay::relay_ws_url_with_override(&state),
            )?,
            state.signing_keys()?,
        ))
    } else {
        None
    };
    let (agent, resolved_agent) = runtime
        .commands
        .iter()
        .find_map(|agent| resolve_command(agent).map(|path| (*agent, path)))
        .ok_or("Install this harness's ACP adapter, then check again.")?;
    let acp = resolve_command("buzz-acp")
        .ok_or("The Signal Story agent harness is missing. Reinstall Signal Story.")?;
    let mut command = Command::new(acp);
    command.arg("connection-test").arg("--json");
    if let Some(business) = business {
        let context = serde_json::to_string(&business).map_err(|_| "Invalid business context.")?;
        if context.len() > 8192 {
            return Err("Business description is too long. Shorten it and try again.".into());
        }
        command.env("COLONY_CONNECTION_BUSINESS", context);
    } else {
        command.env_remove("COLONY_CONNECTION_BUSINESS");
    }
    command.env("BUZZ_ACP_AGENT_COMMAND", resolved_agent);
    command.env(
        "BUZZ_ACP_AGENT_ARGS",
        normalize_agent_args(agent, vec![]).join(","),
    );
    command.current_dir(workdir.path());

    if let Some(path) = crate::managed_agents::readiness::cli_probe::augmented_path() {
        command.env("PATH", path);
    }
    crate::managed_agents::apply_runtime_default_env(&mut command, runtime.default_env);
    crate::managed_agents::build_buzz_agent_provider_defaults(&mut command);
    for (key, value) in crate::managed_agents::runtime_metadata_env_vars(
        runtime.model_env_var,
        runtime.provider_env_var,
        runtime.provider_locked,
        config.model.as_deref(),
        config.provider.as_deref(),
    ) {
        command.env(key, value);
    }
    for (key, value) in &config.env_vars {
        command.env(key, value);
    }
    command.env_remove("BUZZ_ACP_MODEL");
    if let Some(model) = &config.model {
        command.env("BUZZ_ACP_MODEL", model);
    }
    crate::managed_agents::apply_start_free_env(
        &mut command,
        Some(runtime.id),
        config.provider.as_deref(),
        config.model.as_deref(),
    );
    crate::managed_agents::apply_runtime_startup_model_env(
        &mut command,
        runtime.id == "claude",
        config.model.as_deref(),
    );
    command.env_remove("COLONY_CONNECTION_MODEL");
    if let Some(model) = &config.model {
        command.env("COLONY_CONNECTION_MODEL", model);
    }
    let progress_path = workdir.path().join("progress");
    command.env("COLONY_CONNECTION_PROGRESS_PATH", &progress_path);
    command.env("COLONY_CONNECTION_CANCEL_PATH", &cancel_path);
    command.env(
        "COLONY_CONNECTION_TIMEOUT_SECS",
        CONNECTION_TIMEOUT_SECS.to_string(),
    );
    crate::build_identity::apply_demo_config_home(&mut command)?;
    crate::managed_agents::configure_runtime_cli(&mut command, Some(runtime));
    let probe_app = app.clone();
    let probe_cancel = cancel.clone();
    let mut worker = tokio::task::spawn_blocking(move || {
        if let Some((probe, owner)) = credits_context {
            return crate::managed_agents::credits_gateway::run_connection_probe(
                command,
                &probe.relay,
                &owner,
                || {
                    let state = probe_app.state::<crate::app_state::AppState>();
                    probe_is_current(
                        probe_cancel.is_cancelled(),
                        &probe,
                        &crate::relay::relay_ws_url_with_override(&state),
                        state
                            .signing_keys()
                            .is_ok_and(|current| current.public_key() == owner.public_key()),
                    )
                },
                Duration::from_secs(CONNECTION_OUTER_TIMEOUT_SECS),
            );
        }
        crate::managed_agents::credits_gateway::apply(&mut command, None);
        Ok(crate::managed_agents::output_with_timeout(
            command,
            Duration::from_secs(CONNECTION_OUTER_TIMEOUT_SECS),
        ))
    });
    let mut cancellation_sent = false;
    let mut waiting_sent = false;
    let mut progress_error = None;
    let output = loop {
        tokio::select! {
            output = &mut worker => break output.map_err(|_| "The connection test could not start. Try again.")??,
            _ = cancel.cancelled(), if !cancellation_sent => {
                if std::fs::write(&cancel_path, []).is_err() {
                    progress_error = Some("Could not cancel the connection test. It will stop at its bounded deadline.");
                }
                cancellation_sent = true;
            }
            _ = tokio::time::sleep(Duration::from_millis(50)), if !waiting_sent => {
                if tokio::fs::read_to_string(&progress_path).await.ok().as_deref() == Some("waiting") {
                    waiting_sent = true;
                    if app.emit("onboarding-connection-progress", json!({"requestId": request_id, "phase": "waiting"})).is_err() {
                        progress_error = Some("Connection progress could not be displayed. Retry the test.");
                    }
                }
            }
        }
    };
    if let Some(error) = progress_error {
        return Err(error.to_owned());
    }
    let Some(output) = output else {
        return Ok(
            json!({"error":"The agent could not start or timed out. Check sign-in and usage, then try again."}),
        );
    };
    if !output.status.success() {
        return Ok(
            json!({"error":"The agent could not start. Check this harness's sign-in and adapter installation, then try again."}),
        );
    }
    let result: Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "The agent returned an invalid connection result. Try again.".to_owned())?;
    if cancel.is_cancelled() {
        return Err("Connection test cancelled.".into());
    }
    if result.get("error").is_none()
        && result
            .get("reply")
            .and_then(Value::as_str)
            .is_some_and(|reply| !reply.trim().is_empty())
    {
        crate::managed_agents::verified_connection::record(&config)?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    #[tokio::test]
    async fn retry_preempts_the_active_attempt_and_serializes_launches() {
        let _serial = SERIAL.lock().await;
        let old = CONNECTION_TEST.lock().await;
        let dir = tempfile::tempdir().expect("workspace");
        let path = dir.path().join("cancel");
        *ACTIVE_TEST.lock().expect("active lock") = Some(("old".into(), path.clone()));
        let _active = ActiveTestGuard("old".into());
        let retry = tokio::spawn(acquire_connection_test(CancellationToken::new()));
        tokio::time::timeout(Duration::from_secs(1), async {
            while !path.exists() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("retry must cancel old attempt");
        assert!(
            !retry.is_finished(),
            "a second process cannot launch before cleanup"
        );
        drop(old);
        drop(retry.await.expect("retry join").expect("retry lock"));
        assert_eq!(CONNECTION_OUTER_TIMEOUT_SECS, CONNECTION_TIMEOUT_SECS + 20);
    }

    #[test]
    fn without_a_requested_relay_the_proof_follows_the_workspace() {
        let probe = credits_probe_relay(None, "wss://relay.example".into()).unwrap();
        assert_eq!(
            probe,
            ProbeRelay {
                relay: "wss://relay.example".into(),
                follows_workspace: true
            }
        );
        // A blank request is no request.
        assert_eq!(
            credits_probe_relay(Some("  "), "wss://relay.example".into()).unwrap(),
            probe
        );
    }

    #[test]
    fn a_requested_business_relay_is_used_instead_of_the_root_workspace() {
        let probe = credits_probe_relay(
            Some("wss://north-star.example/"),
            "wss://root.example".into(),
        )
        .unwrap();
        assert_eq!(probe.relay, "wss://north-star.example");
        assert!(!probe.follows_workspace);
        // Loopback development relays keep their plain scheme.
        let local =
            credits_probe_relay(Some("ws://localhost:3000"), "wss://root.example".into()).unwrap();
        assert_eq!(local.relay, "ws://localhost:3000");
    }

    #[test]
    fn a_requested_relay_must_be_a_plain_relay_origin() {
        for bad in [
            "http://evil.example",
            "ws://evil.example",
            "wss://user:pass@evil.example",
            "wss://evil.example/path",
            "wss://evil.example/?x=1",
            "file:///etc/passwd",
            "not a url",
        ] {
            assert!(
                credits_probe_relay(Some(bad), "wss://root.example".into()).is_err(),
                "{bad} must be refused"
            );
        }
    }

    #[test]
    fn the_proof_stops_on_cancel_signer_change_or_a_moved_workspace() {
        let following = ProbeRelay {
            relay: "wss://a.example".into(),
            follows_workspace: true,
        };
        assert!(probe_is_current(false, &following, "wss://a.example", true));
        assert!(!probe_is_current(true, &following, "wss://a.example", true));
        assert!(!probe_is_current(
            false,
            &following,
            "wss://b.example",
            true
        ));
        assert!(!probe_is_current(
            false,
            &following,
            "wss://a.example",
            false
        ));
        // A named business relay does not care where the workspace sits (it is
        // the root host during first run), but still stops on cancel or signer.
        let named = ProbeRelay {
            relay: "wss://a.example".into(),
            follows_workspace: false,
        };
        assert!(probe_is_current(false, &named, "wss://root.example", true));
        assert!(!probe_is_current(true, &named, "wss://root.example", true));
        assert!(!probe_is_current(
            false,
            &named,
            "wss://root.example",
            false
        ));
    }

    #[tokio::test]
    async fn stale_cancel_does_not_cancel_a_new_attempt() {
        let _serial = SERIAL.lock().await;
        let dir = tempfile::tempdir().expect("workspace");
        let path = dir.path().join("cancel");
        *ACTIVE_TEST.lock().expect("active lock") = Some(("new".into(), path.clone()));
        let _active = ActiveTestGuard("new".into());
        cancel_onboarding_connection_test("old".into()).expect("stale cancel");
        assert!(!path.exists());
        cancel_onboarding_connection_test("new".into()).expect("current cancel");
        assert!(path.exists());
    }
}
