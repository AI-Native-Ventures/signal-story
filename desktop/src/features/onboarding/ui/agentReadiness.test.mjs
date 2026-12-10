import assert from "node:assert/strict";
import test from "node:test";

import {
  GIT_BASH_REQUIRED_COPY,
  SHELL_TOOLS_SETUP_COPY,
  canSetUpShellTools,
  resolveAgentPrerequisiteReadiness,
  resolveAgentReadiness,
} from "./agentReadiness.ts";

// Minimal stub helpers.
function makeRuntime(overrides = {}) {
  return {
    id: "goose",
    label: "Goose",
    availability: "available",
    authStatus: { status: "logged_in" },
    avatarUrl: "",
    command: "goose",
    binaryPath: "/usr/local/bin/goose",
    defaultArgs: [],
    mcpCommand: null,
    installHint: "",
    installInstructionsUrl: "https://example.com",
    canAutoInstall: false,
    underlyingCliPath: null,
    nodeRequired: false,
    loginHint: null,
    ...overrides,
  };
}

function makeConfig(overrides = {}) {
  return {
    env_vars: {},
    provider: null,
    model: null,
    preferred_runtime: "goose",
    ...overrides,
  };
}

// ---------------------------------------------------------------------------
// CLI path
// ---------------------------------------------------------------------------

test("resolveAgentReadiness_cli_returns_ready_when_preferred_cli_runtime_is_logged_in", () => {
  const runtimes = [makeRuntime({ id: "claude", label: "Claude" })];
  const result = resolveAgentReadiness(
    runtimes,
    makeConfig({ preferred_runtime: "claude" }),
    "any",
    null,
  );
  assert.deepEqual(result, {
    ready: true,
    reason: "cli",
    runtimeLabel: "Claude",
  });
});

test("resolveAgentReadiness_uses_only_the_preferred_runtime", () => {
  const runtimes = [
    makeRuntime({ id: "claude", label: "Claude" }),
    makeRuntime({ id: "goose", label: "Goose" }),
  ];
  const result = resolveAgentReadiness(
    runtimes,
    makeConfig(),
    "preferred",
    null,
  );
  assert.equal(result.ready, false);
});

test("resolveAgentReadiness_cli_skips_logged_out_runtimes", () => {
  const runtimes = [
    makeRuntime({
      id: "goose",
      label: "Goose",
      authStatus: { status: "logged_out" },
    }),
  ];
  const result = resolveAgentReadiness(
    runtimes,
    makeConfig(),
    "preferred",
    null,
  );
  assert.equal(result.ready, false);
});

test("resolveAgentReadiness_unprobed_goose_is_not_ready", () => {
  const runtimes = [
    makeRuntime({
      id: "goose",
      label: "Goose",
      availability: "available",
      authStatus: { status: "not_applicable" },
    }),
  ];
  const result = resolveAgentReadiness(
    runtimes,
    makeConfig(),
    "preferred",
    null,
  );
  assert.equal(result.ready, false);
});

test("resolveAgentReadiness_cli_not_ready_for_unknown_auth_status", () => {
  // unknown means auth state hasn't been determined yet — conservative.
  const runtimes = [
    makeRuntime({
      id: "goose",
      label: "Goose",
      availability: "available",
      authStatus: { status: "unknown" },
    }),
  ];
  const result = resolveAgentReadiness(
    runtimes,
    makeConfig(),
    "preferred",
    null,
  );
  assert.equal(result.ready, false);
});

test("resolveAgentReadiness_cli_not_ready_for_config_invalid_auth_status", () => {
  const runtimes = [
    makeRuntime({
      id: "goose",
      label: "Goose",
      availability: "available",
      authStatus: { status: "config_invalid" },
    }),
  ];
  const result = resolveAgentReadiness(
    runtimes,
    makeConfig(),
    "preferred",
    null,
  );
  assert.equal(result.ready, false);
});

test("resolveAgentReadiness_cli_skips_unavailable_runtimes", () => {
  const runtimes = [
    makeRuntime({
      id: "goose",
      label: "Goose",
      availability: "not_installed",
      authStatus: { status: "logged_in" },
    }),
  ];
  const result = resolveAgentReadiness(
    runtimes,
    makeConfig(),
    "preferred",
    null,
  );
  assert.equal(result.ready, false);
});

test("resolveAgentReadiness_cli_ignores_buzz_agent_runtime", () => {
  // buzz-agent with availability=available and logged_in must NOT trigger the CLI path.
  const runtimes = [
    makeRuntime({
      id: "buzz-agent",
      label: "buzz-agent",
      authStatus: { status: "not_applicable" },
    }),
  ];
  const result = resolveAgentReadiness(
    runtimes,
    makeConfig(),
    "preferred",
    null,
  );
  assert.equal(result.ready, false);
});

// ---------------------------------------------------------------------------
// buzz-agent path
// ---------------------------------------------------------------------------

test("resolveAgentReadiness_buzz_agent_ready_when_provider_model_and_key_set", () => {
  // anthropic requires ANTHROPIC_API_KEY
  const result = resolveAgentReadiness(
    [makeRuntime({ id: "buzz-agent", label: "Signal Story Agent" })],
    makeConfig({
      preferred_runtime: "buzz-agent",
      provider: "anthropic",
      model: "claude-3-5-sonnet-latest",
      env_vars: { ANTHROPIC_API_KEY: "sk-ant-test" },
    }),
    "any",
    null,
  );
  assert.deepEqual(result, { ready: true, reason: "buzz-agent" });
});

test("resolveAgentReadiness_buzz_agent_not_ready_when_missing_required_credential_key", () => {
  const config = makeConfig({
    provider: "anthropic",
    model: "claude-3-5-sonnet-latest",
    env_vars: {},
  });
  const result = resolveAgentReadiness([], config, "any", null);
  assert.equal(result.ready, false);
});

test("resolveAgentReadiness_buzz_agent_not_ready_when_provider_missing", () => {
  const config = makeConfig({
    provider: null,
    model: "claude-3-5-sonnet-latest",
    env_vars: { ANTHROPIC_API_KEY: "sk-ant-test" },
  });
  const result = resolveAgentReadiness([], config, "any", null);
  assert.equal(result.ready, false);
});

test("resolveAgentReadiness_buzz_agent_not_ready_when_model_missing", () => {
  const config = makeConfig({
    provider: "anthropic",
    model: null,
    env_vars: { ANTHROPIC_API_KEY: "sk-ant-test" },
  });
  const result = resolveAgentReadiness([], config, "any", null);
  assert.equal(result.ready, false);
});

// ---------------------------------------------------------------------------
// Neither path ready
// ---------------------------------------------------------------------------

test("resolveAgentReadiness_neither_returns_not_ready", () => {
  const result = resolveAgentReadiness([], makeConfig(), "any", null);
  assert.deepEqual(result, { ready: false });
});

test("resolveAgentReadiness_welcome_readiness_uses_ready_cli_without_preference", () => {
  const runtimes = [makeRuntime({ id: "claude", label: "Claude" })];
  const result = resolveAgentReadiness(
    runtimes,
    makeConfig({ preferred_runtime: null }),
    "any",
    null,
  );
  assert.deepEqual(result, {
    ready: true,
    reason: "cli",
    runtimeLabel: "Claude",
  });
});

test("resolveAgentReadiness_legacy_config_without_preference_uses_buzz_agent_fields", () => {
  const runtimes = [
    makeRuntime({ id: "buzz-agent", label: "Signal Story Agent" }),
  ];
  const result = resolveAgentReadiness(
    runtimes,
    makeConfig({
      preferred_runtime: null,
      provider: "anthropic",
      model: "claude-3-5-sonnet-latest",
      env_vars: { ANTHROPIC_API_KEY: "sk-ant-test" },
    }),
    "any",
    null,
  );
  assert.deepEqual(result, { ready: true, reason: "buzz-agent" });
});

test("resolveAgentReadiness_legacy_config_does_not_treat_goose_binary_as_ready", () => {
  const result = resolveAgentReadiness(
    [makeRuntime({ id: "goose", label: "Goose" })],
    makeConfig({ preferred_runtime: null }),
    "preferred",
    null,
  );
  assert.deepEqual(result, { ready: false });
});

// ---------------------------------------------------------------------------
// Preferred runtime isolation
// ---------------------------------------------------------------------------

test("resolveAgentReadiness_preferred_goose_does_not_borrow_ready_buzz_agent_config", () => {
  const runtimes = [
    makeRuntime({ id: "goose", label: "Goose" }),
    makeRuntime({ id: "buzz-agent", label: "Signal Story Agent" }),
  ];
  const result = resolveAgentReadiness(
    runtimes,
    makeConfig({
      provider: "anthropic",
      model: null,
      env_vars: { ANTHROPIC_API_KEY: "sk-ant-test" },
    }),
    "preferred",
    null,
  );
  assert.equal(result.ready, false);
});

test("bundled agent blocks missing or unknown Git but other runtimes and platforms keep readiness", () => {
  const runtimes = [makeRuntime({ id: "buzz-agent" })];
  const config = makeConfig({
    preferred_runtime: "buzz-agent",
    provider: "deepseek",
    model: "deepseek-chat",
    env_vars: { DEEPSEEK_API_KEY: "fixture" },
  });
  const missingGit = {
    available: false,
    path: null,
    installHint: "",
    installInstructionsUrl: "https://gitforwindows.org/",
  };
  const missing = resolveAgentReadiness(
    runtimes,
    config,
    "preferred",
    missingGit,
  );
  assert.equal(
    resolveAgentReadiness(
      [...runtimes, makeRuntime({ id: "claude" })],
      config,
      "any",
      missingGit,
    ).ready,
    false,
  );
  assert.equal(missing.ready, false);
  assert.equal(missing.reason, "git-bash");
  assert.match(missing.copy, /Git for Windows.*https:\/\/gitforwindows.org\//);
  // Explicit undefined is the native probe pending or failed, not a pass.
  assert.equal(
    resolveAgentReadiness(runtimes, config, "preferred", undefined).ready,
    false,
  );
  assert.equal(
    resolveAgentReadiness(runtimes, config, "preferred", null).ready,
    true,
  );
  assert.equal(
    resolveAgentReadiness(runtimes, config, "preferred", {
      ...missingGit,
      available: true,
    }).ready,
    true,
  );
  assert.equal(
    resolveAgentReadiness(
      [makeRuntime({ id: "claude" })],
      makeConfig({ preferred_runtime: "claude" }),
      "preferred",
      missingGit,
    ).ready,
    true,
  );
});

test("DeepSeek requires both its key and explicit model", () => {
  const runtimes = [makeRuntime({ id: "buzz-agent" })];
  for (const config of [
    makeConfig({ provider: "deepseek", model: "deepseek-chat" }),
    makeConfig({
      provider: "deepseek",
      env_vars: { DEEPSEEK_API_KEY: "fixture" },
    }),
  ]) {
    assert.equal(
      resolveAgentReadiness(runtimes, config, "any", null).ready,
      false,
    );
  }
});

test("a discovery entry with no auth probe cannot waive first-run AI setup", () => {
  for (const id of ["goose", "omp", "grok", "codex"]) {
    const result = resolveAgentReadiness(
      [makeRuntime({ id, authStatus: { status: "not_applicable" } })],
      makeConfig(),
      "any",
      null,
    );
    assert.equal(result.ready, false);
  }
});

test("fully configured Goose remains unready without a trustworthy auth probe", () => {
  const config = makeConfig({
    provider: "openai",
    model: "fixture-model",
    env_vars: { OPENAI_API_KEY: "e2e-placeholder" },
  });
  for (const status of ["unknown", "not_applicable"]) {
    for (const scope of ["any", "preferred"]) {
      assert.equal(
        resolveAgentReadiness(
          [makeRuntime({ authStatus: { status } })],
          config,
          scope,
          null,
        ).ready,
        false,
      );
    }
  }
});

test("preferred scope retains legacy null preference CLI and provider readiness", () => {
  assert.equal(
    resolveAgentReadiness(
      [makeRuntime({ id: "claude" })],
      makeConfig({ preferred_runtime: null }),
      "preferred",
      null,
    ).ready,
    true,
  );
  assert.equal(
    resolveAgentReadiness(
      [makeRuntime({ id: "buzz-agent" })],
      makeConfig({
        preferred_runtime: null,
        provider: "deepseek",
        model: "deepseek-chat",
        env_vars: { DEEPSEEK_API_KEY: "fixture" },
      }),
      "preferred",
      null,
    ).ready,
    true,
  );
});
for (const id of [
  "claude",
  "codex",
  "cursor",
  "devin",
  "omp",
  "grok",
  "opencode",
  "kimi",
  "amp",
  "hermes",
  "openclaw",
]) {
  test(`selected ${id} uses its own auth readiness without bundled credentials`, () => {
    assert.equal(
      resolveAgentReadiness(
        [makeRuntime({ id })],
        makeConfig({ preferred_runtime: id }),
        "preferred",
        null,
      ).ready,
      true,
    );
    assert.equal(
      resolveAgentReadiness(
        [makeRuntime({ id, authStatus: { status: "logged_out" } })],
        makeConfig({ preferred_runtime: id }),
        "preferred",
        null,
      ).ready,
      false,
    );
  });
}

test("a recent exact-runtime reply overrides stale discovery auth, never a different runtime or missing adapter", () => {
  const runtime = makeRuntime({
    id: "claude",
    authStatus: { status: "unknown" },
  });
  const config = makeConfig({ preferred_runtime: "claude" });
  assert.equal(
    resolveAgentReadiness([runtime], config, "preferred", null).ready,
    false,
  );
  assert.equal(
    resolveAgentReadiness([runtime], config, "preferred", null, "claude").ready,
    true,
  );
  assert.equal(
    resolveAgentReadiness([runtime], config, "preferred", null, "codex").ready,
    false,
  );
  assert.equal(
    resolveAgentReadiness(
      [{ ...runtime, availability: "not_installed" }],
      config,
      "preferred",
      null,
      "claude",
    ).ready,
    false,
  );
});

test("saved keyless credits route keeps native prerequisites and bundled availability", () => {
  const bundled = makeRuntime({
    id: "buzz-agent",
    authStatus: { status: "not_applicable" },
  });
  const config = makeConfig({
    preferred_runtime: "buzz-agent",
    provider: "colony-credits",
  });
  assert.equal(
    resolveAgentReadiness([bundled], config, "preferred", null).ready,
    true,
  );
  assert.equal(
    resolveAgentReadiness([bundled], config, "preferred", undefined).ready,
    false,
  );
  assert.equal(
    resolveAgentReadiness([bundled], config, "preferred", { available: false })
      .ready,
    false,
  );
  assert.equal(
    resolveAgentReadiness(
      [{ ...bundled, availability: "not_installed" }],
      config,
      "preferred",
      null,
    ).ready,
    false,
  );
});

test("resolveAgentReadiness_start_free_colony_gateway_uses_the_saved_keyless_route", () => {
  const colonyAgent = makeRuntime({
    id: "buzz-agent",
    label: "Signal Story Agent",
    command: "buzz-agent",
    authStatus: { status: "not_applicable" },
  });
  const config = makeConfig({
    preferred_runtime: "buzz-agent",
    provider: "colony-credits",
    model: "openai/gpt-4.1-mini:free",
  });
  assert.equal(
    resolveAgentReadiness(
      [colonyAgent],
      config,
      "preferred",
      null,
      "buzz-agent",
    ).ready,
    true,
  );
  assert.equal(
    resolveAgentReadiness([colonyAgent], config, "preferred", null, null).ready,
    true,
  );
});

// ---------------------------------------------------------------------------
// Shell tools: a Windows PC with no Git for Windows
// ---------------------------------------------------------------------------

const missingGit = {
  available: false,
  path: null,
  installInstructionsUrl: "https://git-scm.com/download/win",
  installHint: "Install Git for Windows",
};

test("canSetUpShellTools_is_true_only_when_git_bash_is_missing_and_colony_can_fetch_its_own", () => {
  assert.equal(
    canSetUpShellTools({ ...missingGit, managedInstallSupported: true }),
    true,
  );
  assert.equal(canSetUpShellTools(missingGit), false);
  assert.equal(
    canSetUpShellTools({ ...missingGit, managedInstallSupported: false }),
    false,
  );
  // Already available: nothing to set up.
  assert.equal(
    canSetUpShellTools({
      ...missingGit,
      available: true,
      managedInstallSupported: true,
    }),
    false,
  );
  // Not Windows (null) and still checking (undefined).
  assert.equal(canSetUpShellTools(null), false);
  assert.equal(canSetUpShellTools(undefined), false);
});

test("the_colony_agent_prerequisite_offers_setup_copy_when_colony_can_fetch_shell_tools", () => {
  assert.deepEqual(
    resolveAgentPrerequisiteReadiness("buzz-agent", {
      ...missingGit,
      managedInstallSupported: true,
    }),
    { ready: false, reason: "git-bash", copy: SHELL_TOOLS_SETUP_COPY },
  );
});

test("the_colony_agent_prerequisite_keeps_the_git_for_windows_guide_when_colony_cannot_fetch_shell_tools", () => {
  assert.deepEqual(
    resolveAgentPrerequisiteReadiness("buzz-agent", missingGit),
    { ready: false, reason: "git-bash", copy: GIT_BASH_REQUIRED_COPY },
  );
});

test("the_colony_agent_is_ready_once_shell_tools_exist_and_other_runtimes_never_need_them", () => {
  assert.deepEqual(
    resolveAgentPrerequisiteReadiness("buzz-agent", {
      ...missingGit,
      available: true,
      path: "C:\\Users\\Judge\\Signal Story\\usr\\bin\\bash.exe",
      managedInstallSupported: true,
    }),
    { ready: true },
  );
  assert.deepEqual(
    resolveAgentPrerequisiteReadiness("claude", {
      ...missingGit,
      managedInstallSupported: true,
    }),
    { ready: true },
  );
});

test("setup_copy_is_plain_and_has_no_em_dash", () => {
  assert.ok(!SHELL_TOOLS_SETUP_COPY.includes("\u2014"));
  assert.match(SHELL_TOOLS_SETUP_COPY, /no admin prompt/);
});
