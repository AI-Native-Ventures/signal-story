//! Runtime CLI configuration regression tests kept beside the configured seam.

use super::super::configure_runtime_cli;
use crate::managed_agents::known_acp_runtime;

#[test]
fn claude_spawn_uses_the_probed_cli_executable() {
    let _guard = crate::managed_agents::lock_path_mutex();
    let temp = tempfile::tempdir().expect("temp dir");
    let cli = temp
        .path()
        .join(format!("claude{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&cli, "").expect("write fake cli");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755))
            .expect("make fake cli executable");
    }
    let original_path = std::env::var_os("PATH");
    std::env::set_var("PATH", temp.path());
    // The resolver retains negative results across tests, so the fake CLI must
    // invalidate both before configuration and after restoring PATH.
    crate::managed_agents::clear_resolve_cache();

    let mut command = std::process::Command::new("buzz-acp");
    configure_runtime_cli(&mut command, known_acp_runtime("claude-agent-acp"));

    if let Some(path) = original_path {
        std::env::set_var("PATH", path);
    } else {
        std::env::remove_var("PATH");
    }
    crate::managed_agents::clear_resolve_cache();
    assert!(command
        .get_envs()
        .any(|(key, value)| { key == "CLAUDE_CODE_EXECUTABLE" && value == Some(cli.as_os_str()) }));
}

fn env_of<'a>(
    command: &'a std::process::Command,
    key: &str,
) -> Option<Option<&'a std::ffi::OsStr>> {
    command
        .get_envs()
        .find(|(name, _)| *name == std::ffi::OsStr::new(key))
        .map(|(_, value)| value)
}

#[test]
fn claude_spawn_turns_on_designs() {
    let mut command = std::process::Command::new("buzz-acp");
    configure_runtime_cli(&mut command, known_acp_runtime("claude-agent-acp"));
    assert_eq!(
        env_of(&command, "CLAUDE_CODE_ARTIFACT"),
        Some(Some(std::ffi::OsStr::new("1"))),
        "a Claude agent must get CLAUDE_CODE_ARTIFACT=1 so it can make a design"
    );
}

#[test]
fn claude_spawn_clears_the_flag_that_overrides_designs() {
    let mut command = std::process::Command::new("buzz-acp");
    command.env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
    configure_runtime_cli(&mut command, known_acp_runtime("claude-agent-acp"));
    // Removed: the child must not inherit it, or the design flag is ignored.
    assert_eq!(
        env_of(&command, "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"),
        Some(None),
        "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC must be removed for Claude agents"
    );
}

#[test]
fn other_runtimes_do_not_get_the_design_flag() {
    for runtime in ["codex-acp", "goose"] {
        let mut command = std::process::Command::new("buzz-acp");
        configure_runtime_cli(&mut command, known_acp_runtime(runtime));
        assert_eq!(
            env_of(&command, "CLAUDE_CODE_ARTIFACT"),
            None,
            "{runtime} must not get CLAUDE_CODE_ARTIFACT"
        );
    }
    let mut command = std::process::Command::new("buzz-acp");
    configure_runtime_cli(&mut command, None);
    assert_eq!(env_of(&command, "CLAUDE_CODE_ARTIFACT"), None);
}
