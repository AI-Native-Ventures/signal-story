# Colony cloud agents: Fly app and image

Each cloud agent runs on its own Fly Machine inside one Fly app, `colony-agents`.
The relay creates, starts, stops and destroys those machines through the Fly
Machines API (spec: `docs/superpowers/specs/2026-11-25-cloud-agents-design.md`).
This page covers the one-time setup, how the image is built and rolled, and the
kill switch. Nothing here is automatic: the owner or the coordinator runs each
step, and production stays locked until the owner unlocks it.

## What a machine gets

- Image: `Dockerfile.colony-agent` (Sprig stages: `buzz-acp`, `buzz-agent`,
  `buzz-dev-mcp`, `rg`, the `colony` CLI, git signing helpers, plus `jq`, and
  OpenCode pinned to v1.19.6 with a checked SHA-256, used only for the free
  route below). No Claude Code, Codex or plan sign-ins, and no provider keys.
- Config: only `COLONY_CLOUD_BOOT_URL` and a single-use `COLONY_CLOUD_BOOT_TOKEN`
  (expires after 300 s). The harness redeems the token at startup and receives
  its key, relay URL and AI session from the relay. No secret is ever written
  into the machine config.
- Volume: one Fly volume per agent mounted at `/data` (`/data/home`,
  `/data/workspace`, the wake ledger). Restart policy `no`; the harness exits
  after 10 idle minutes and the machine stops.
- Network: the app is on its own isolated network. Machines reach the relay only
  through its public `https://` and `wss://` address, never a private network.

## One-time setup (owner)

Prerequisite: the Fly invoice is paid. An overdue invoice blocks every create.

1. Create the app on an isolated network (not the relay's network):

   ```sh
   fly apps create colony-agents --network colony-agents-isolated
   ```

2. Create a token scoped to that app only. Deploy-scoped tokens for the relay
   apps must not be reused here:

   ```sh
   fly tokens create deploy --app colony-agents --name colony-cloud-agents
   ```

3. Store the token in two places (never in the repo, a workflow input or a PR):
   - GitHub repository secret `COLONY_CLOUD_FLY_API_TOKEN`, so
     `.github/workflows/colony-agent-image.yml` can push images.
   - Relay Fly secret `COLONY_CLOUD_FLY_API_TOKEN`, so the relay can drive the
     Machines API. A machine-management token is a different thing from a
     registry push token; if Fly refuses one for the other job, create two
     tokens and use the matching one in each place.

4. Optional repository variable `COLONY_CLOUD_FLY_APP` (defaults to
   `colony-agents`).

## Relay secrets and settings

Set these on the relay app (canary first). All are read by the relay at start.

| Name | Purpose | Default |
|---|---|---|
| `COLONY_CLOUD_AGENTS` | `off`, `allowlist` or `on` | `off` |
| `COLONY_CLOUD_AGENTS_ALLOWLIST` | verified account emails, at most 64 | empty |
| `COLONY_CLOUD_FLY_API_TOKEN` | Machines API token for the agent app | none |
| `COLONY_CLOUD_FLY_APP` | agent Fly app | `colony-agents` |
| `COLONY_CLOUD_FLY_REGION` | machine region | `iad` |
| `COLONY_CLOUD_AGENT_IMAGE` | digest-pinned image, `...@sha256:...` | none |
| `COLONY_CLOUD_MACHINE_MEMORY_MB` | machine memory | `1024` |
| `COLONY_CLOUD_VOLUME_GB` | volume size | `1` |
| `COLONY_CLOUD_AGENTS_MAX_PER_ACCOUNT` | cloud agents per account | `2` |
| `COLONY_CLOUD_AGENTS_MAX_MACHINES` | machines across all accounts | `100` |
| `COLONY_CLOUD_DEFAULT_MODEL` | cloud model for new cloud agents; a paid model must be in `COLONY_CREDITS_ALLOWED_MODELS` | `colony-free` |

The image must be pinned by digest. A tag is refused, so a push to the registry
can never change what a running relay starts.

## Building and rolling the image

The workflow builds `linux/amd64` (Fly shared-cpu-1x), runs
`scripts/test-colony-agent-image.sh`, and then:

- On pull requests it stops after the smoke test. It never pushes.
- On a merge to `develop` that touches the agent crates or the Dockerfile it
  pushes `registry.fly.io/colony-agents:sha-<7>` and prints the digest-pinned
  reference in the job summary. If the repository secret is missing it says so
  in the summary and still passes.

Rolling a new image is a relay setting change, never a push side effect:

1. Copy the `registry.fly.io/colony-agents@sha256:...` line from the job summary.
2. Set it as `COLONY_CLOUD_AGENT_IMAGE` on the relay (canary first).
3. Running machines keep their image. Each machine takes the new digest the next
   time it is started after a sleep. Volumes are untouched.

To test the image locally without the relay (needs Docker, builds Rust, so it
is slow):

```sh
scripts/test-colony-agent-image.sh
```

## Free route (owner decision, 25 Nov 2026)

New cloud agents use the model value `colony-free`. Users pay nothing on it.

1. **`openCodeFree`** (first). The machine runs `opencode acp` with the free
   model `opencode/deepseek-v4.1-flash-free`. No credits session is minted.
   OpenCode state lives under `/data/home`, so it survives sleep.
2. **`openrouterFree`** (fallback). When OpenCode refuses or the free model has
   ended, the harness posts nothing, tells the relay
   (`POST /api/cloud-agents/{agent}/free-route-refused`, bearer home token) and exits with code
   76. The relay records the route for 6 hours and the next boot, started at once
   through the normal wake, runs `buzz-agent` on the credits gateway with a
   session limited to free models (`paid_allowed=false`, zero cost). The message
   is answered from the relay's unanswered catch-up, so it is not lost. At most
   one route switch happens per wake. After 6 hours the agent tries OpenCode again.
3. **Free AI is busy.** When the gateway's free chain is also used up
   (`DailyLimit` or every free model answers 429), the agent posts one notice per
   turn, tagged `["colony_notice","freeAiBusy"]`, with the text
   "Free AI is busy right now." The desktop shows it with "Top up" and
   "Move to This Mac".

A cloud agent can also name one of OpenCode's free models: the model value
`opencode/<id>` (for example `opencode/big-pickle`). It boots on `openCodeFree`
with `BUZZ_ACP_MODEL=opencode/<id>` and hands over to `openrouterFree` exactly
like `colony-free`. The relay lists these models from OpenCode's Zen list
(`https://opencode.ai/zen/v1/models`, ids ending `-free` or priced at zero): it
reads the list in the background every 6 hours (15 minutes after a failure),
with a 10 second timeout and a 2 MiB cap, keeps the last good list when a read
fails or comes back empty, and always offers the image's pinned model
(`opencode/deepseek-v4.1-flash-free`). A stored `opencode/<id>` model that
OpenCode no longer lists boots the pinned model.

Paid DeepSeek through credits stays an explicit choice of the owner.

The gateway's free chain is `COLONY_CREDITS_UPSTREAM_MODEL` followed by
`COLONY_CREDITS_UPSTREAM_FALLBACK_MODELS`. Every `:free` model shares one
OpenRouter account limit of 1,000 requests a day, across all users and agents.

Risk, in plain words: OpenCode's terms allow its free tier for your own use and
ban unattended automated processes. All agent machines leave through Fly's
shared egress, so OpenCode may rate-limit or block them. The free offer is
time-limited. The `openrouterFree` fallback is what keeps agents answering when
that happens.

## One home at a time

An agent works in one home: This Mac or Cloud. A cloud agent never reaches its
owner's Mac. The feature that lent the Mac to a cloud agent ("Use this Mac") was
removed because it left room for prompt injection; the relay refuses it and the
image carries no proxy for it.

## Kill switch and cost guard

- Set `COLONY_CLOUD_AGENTS=off` on the relay. The relay's reconcile pass stops
  every started machine. Volumes stay, so agents wake again when the flag is
  turned back on.
- Lower `COLONY_CLOUD_AGENTS_MAX_MACHINES` to stop new wakes beyond a count.
- Emergency, bypassing the relay: `fly machines list --app colony-agents` and
  `fly machines stop <id> --app colony-agents`. Do not destroy machines by hand
  unless you also delete the matching agent rows, or the relay will recreate them.

## Known gap in v1

The image has no headless browser. The Colony Agent reaches the web with shell
`curl`. A browser is a follow-up and is listed as not verified on the proof page.
