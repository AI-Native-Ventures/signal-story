pub mod agent_management;
mod client;
mod commands;
mod error;
mod help_tree;
mod links;
mod validate;

#[cfg(test)]
mod brand_guard_tests;
#[cfg(test)]
mod brand_tests;

use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use client::BuzzClient;
use error::CliError;
use nostr::Keys;
use uuid::Uuid;

/// Run the Signal Story CLI from raw arguments (including `argv[0]`).
///
/// Returns a process exit code (0 = success).
///
/// # Example
///
/// ```ignore
/// let code = buzz_cli::run_from_args(std::env::args()).await;
/// std::process::exit(code);
/// ```
pub async fn run_from_args<I, S>(args: I) -> i32
where
    I: IntoIterator<Item = S>,
    S: Into<std::ffi::OsString> + Clone,
{
    // Install ring as the process-level rustls CryptoProvider. Required because the
    // release workflow builds all binaries in one cargo invocation, which unifies
    // features across the workspace and enables *both* ring (from buzz-acp/buzz-dev-mcp)
    // and aws-lc-rs (from reqwest's rustls feature via hyper-rustls). With both on,
    // rustls cannot auto-select a provider, and any code that reaches
    // ClientConfig::builder() — specifically the WSS path in publish_ephemeral_event
    // used by `agents draft-create`, `agents draft-update`, and `users set-presence`
    // — panics at rustls crypto/mod.rs. The `let _ =` swallow is intentional: when
    // buzz-dev-mcp delegates to run_from_args, it has already installed ring; the
    // double-install returns Err and is harmless.
    let _ = rustls::crypto::ring::default_provider().install_default();

    let cli = match parse_args(args) {
        Ok(cli) => cli,
        Err(e) => {
            if e.use_stderr() {
                error::print_error(&CliError::Usage(e.to_string()));
                return 1;
            } else {
                // --help and --version: print normally (intentional human output)
                let _ = e.print();
                return 0;
            }
        }
    };
    match run(cli).await {
        Ok(()) => 0,
        Err(e) => {
            error::print_error(&e);
            error::exit_code(&e)
        }
    }
}

/// Root help layout. Identical to clap's default except that `{subcommands}`
/// is dropped and the command tree arrives through `{after-help}` instead, so
/// the group list is not printed twice. `{options}` and `{subcommands}` emit no
/// heading of their own — clap writes those from `write_all_args`, which this
/// template bypasses — so the headings are spelled out here.
const ROOT_HELP_TEMPLATE: &str = "\
{before-help}{about-with-newline}
{usage-heading} {usage}{after-help}

Options:
{options}";

/// The root command with the agent-friendly command tree installed.
///
/// clap picks `after_long_help` for `--help` and falls back to `after_help`
/// for `-h`, which is what gives the two depths: `-h` keeps the group-level
/// summary, `--help` shows every subcommand under every group.
fn build_command() -> clap::Command {
    let cmd = Cli::command();
    let groups = help_tree::render(&cmd, 1);
    let full = help_tree::render(&cmd, usize::MAX);
    cmd.help_template(ROOT_HELP_TEMPLATE)
        .after_help(format!("Commands:\n{groups}"))
        .after_long_help(format!("Commands:\n{full}"))
}

fn parse_args<I, S>(args: I) -> Result<Cli, clap::Error>
where
    I: IntoIterator<Item = S>,
    S: Into<std::ffi::OsString> + Clone,
{
    let args: Vec<std::ffi::OsString> = args.into_iter().map(Into::into).collect();
    let name = invoked_name(args.first().map(std::ffi::OsString::as_os_str));
    let matches = build_command().bin_name(name).try_get_matches_from(args)?;
    Cli::from_arg_matches(&matches)
}

/// The command name usage lines print: the file stem of `argv[0]`.
///
/// The CLI answers to `colony` and to the legacy `buzz`, and it reports whichever
/// name it was invoked as. Falls back to `colony` when `argv[0]` is missing or empty.
fn invoked_name(arg0: Option<&std::ffi::OsStr>) -> String {
    arg0.and_then(|arg| std::path::Path::new(arg).file_stem())
        .and_then(|stem| stem.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("colony")
        .to_owned()
}

#[derive(Parser)]
#[command(
    name = "colony",
    about = "Signal Story CLI: work with your Signal Story community from the command line",
    long_about = "\
Signal Story CLI: work with your Signal Story community from the command line

Signal Story sets the relay, identity and owner attestation for agents it runs. To run \
the CLI by hand, pass --relay, --private-key (hex or nsec) and, optionally, \
--auth-tag (NIP-OA auth tag JSON).

The 'pack' subcommand runs locally and does not require a relay connection.

Exit codes: 0=ok  1=bad input  2=relay/network error  3=auth error  4=other  5=write conflict
Errors are JSON on stderr: {\"error\": \"<category>\", \"message\": \"<detail>\"}"
)]
struct Cli {
    /// Relay URL (http:// or https://). Defaults to the relay Signal Story configures.
    #[arg(
        long,
        env = "BUZZ_RELAY_URL",
        hide_env = true,
        default_value = "http://localhost:3000"
    )]
    relay: String,

    /// Nostr private key (hex or nsec). This is the CLI's identity.
    #[arg(
        long,
        env = "BUZZ_PRIVATE_KEY",
        hide_env = true,
        hide_env_values = true
    )]
    private_key: Option<String>,

    /// NIP-OA auth tag JSON (owner attestation). Injected into every signed event.
    #[arg(long, env = "BUZZ_AUTH_TAG", hide_env = true, hide_env_values = true)]
    auth_tag: Option<String>,

    /// Output format: 'json' (default, full fields) or 'compact' (reduced fields).
    #[arg(long, value_enum, default_value = "json")]
    format: OutputFormat,

    #[command(subcommand)]
    command: Cmd,
}

#[derive(Clone, clap::ValueEnum)]
pub enum ChannelType {
    #[value(name = "stream")]
    Stream,
    #[value(name = "forum")]
    Forum,
}

impl std::fmt::Display for ChannelType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stream => write!(f, "stream"),
            Self::Forum => write!(f, "forum"),
        }
    }
}

#[derive(Clone, clap::ValueEnum)]
pub enum ChannelVisibility {
    #[value(name = "open")]
    Open,
    #[value(name = "private")]
    Private,
}

impl std::fmt::Display for ChannelVisibility {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Open => write!(f, "open"),
            Self::Private => write!(f, "private"),
        }
    }
}

#[derive(Clone, clap::ValueEnum)]
pub enum PresenceStatus {
    #[value(name = "online")]
    Online,
    #[value(name = "away")]
    Away,
    #[value(name = "offline")]
    Offline,
}

#[derive(Clone, clap::ValueEnum)]
pub enum EmojiScope {
    #[value(name = "own")]
    Own,
    #[value(name = "workspace")]
    Workspace,
}

impl std::fmt::Display for PresenceStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Online => write!(f, "online"),
            Self::Away => write!(f, "away"),
            Self::Offline => write!(f, "offline"),
        }
    }
}

/// Output format for read commands.
#[derive(Clone, clap::ValueEnum, Default)]
pub enum OutputFormat {
    /// Full normalized JSON (default)
    #[default]
    #[value(name = "json")]
    Json,
    /// Reduced fields for agent scanning
    #[value(name = "compact")]
    Compact,
}

#[derive(Subcommand)]
enum Cmd {
    /// Draft owner-reviewed agent creation and updates
    #[command(subcommand)]
    Agents(AgentsCmd),
    /// Send, read, search, and manage messages
    #[command(subcommand)]
    Messages(MessagesCmd),
    /// Create, configure, and manage channels
    #[command(subcommand)]
    Channels(ChannelsCmd),
    /// Get and set channel canvas documents
    #[command(subcommand)]
    Canvas(CanvasCmd),
    /// Create and review private Open Design projects
    #[command(subcommand)]
    Design(DesignCmd),
    /// Add, remove, and list emoji reactions
    #[command(subcommand)]
    Reactions(ReactionsCmd),
    /// Manage your custom emoji set (workspace palette is the union of all members' sets)
    #[command(subcommand)]
    Emoji(EmojiCmd),
    /// Search and share GIFs via the relay's KLIPY proxy
    #[command(subcommand)]
    Gifs(GifsCmd),
    /// List, open, and manage direct messages
    #[command(subcommand)]
    Dms(DmsCmd),
    /// Look up users and manage profiles and presence
    #[command(subcommand)]
    Users(UsersCmd),
    /// Create, trigger, and manage workflows
    #[command(subcommand)]
    Workflows(WorkflowsCmd),
    /// Create, cancel, answer, and list company asks
    #[command(subcommand)]
    Asks(AsksCmd),
    /// Create and manage company goals
    #[command(subcommand)]
    Goals(GoalsCmd),
    /// Search Discovery for local businesses and save them as leads
    #[command(subcommand)]
    Discovery(DiscoveryCmd),
    /// Read leads found in Discovery, add notes and update their stage
    #[command(subcommand)]
    Leads(LeadsCmd),
    /// Outreach lists: named groups of leads you or the owner can point at in chat
    #[command(
        subcommand,
        long_about = "Outreach lists are named groups of leads (for example \"Melville guesthouses, Nov\"). A message that mentions a list holds a colony://list/<id> link: open it with `colony lists get <link>`, then act on its members. A list holds lead ids only, so changing a lead's record changes it everywhere. Anyone with Sales access, agents included, may create a list when it helps (say so in your reply and give the link), add or remove leads, rename it and set outreach status; only people archive. Use `colony lists status <link> <not-started|in-progress|done>` to record progress. A list never sends anything: a WhatsApp batch for a list still waits for the owner (`colony whatsapp batch create --list <link> --template <name>`)."
    )]
    Lists(ListsCmd),
    /// Discovery campaigns: the searches that found leads, shared with everyone
    #[command(subcommand)]
    Campaigns(CampaignsCmd),
    /// WhatsApp outreach: approved templates, batches the owner approves, replies and status
    #[command(
        subcommand,
        long_about = "WhatsApp outreach through the company's official WhatsApp Business number.\n\nRules:\n- Templates first: a new chat can only start with an approved template, and only through a batch the owner or an admin approves. Nothing in a pending batch is sent.\n- Free text only inside the 24 hour window after the contact last wrote to us.\n- Keep replies short and human. Never send more than one message in a row without a reply.\n- If a contact says stop, unsubscribe, no thanks or not interested they are opted out and every later send is refused. Never work around it.\n- A daily cap limits new chats; the owner can change it any time.\n\nStart with `colony whatsapp status` and `colony whatsapp templates`."
    )]
    Whatsapp(WhatsappCmd),
    /// Payment links: draft a card for the owner to approve, then work it through to paid
    #[command(
        subcommand,
        long_about = "Payment links from any provider the owner uses.\n\nRules:\n- You can only ask for money. Refunds, payouts, transfers, withdrawals and balance moves are refused by the relay, whatever was approved.\n- Draft a card; the owner approves it. Nothing reaches a client before that, and an edit after approval voids it.\n- You never see a provider key. The relay runs owner-approved recipes for you.\n- Paid is never your call: report what you saw and the owner or a verified notice settles it.\n\nStart with `colony pay connections`."
    )]
    Pay(PayCmd),
    /// Read and update company member positions
    #[command(subcommand)]
    Team(TeamCmd),
    /// Propose and manage employee duties
    #[command(subcommand)]
    Duties(DutiesCmd),
    /// Propose and manage structured employee lessons
    #[command(subcommand)]
    Lessons(LessonsCmd),
    /// Read and change the company's co-founder mode settings
    #[command(subcommand)]
    Cofounder(CofounderCmd),
    /// Read, propose and confirm the business brief
    #[command(subcommand)]
    Brief(BriefCmd),
    /// Run co-founder onboarding: questions, answers and the company map
    #[command(subcommand)]
    Onboarding(OnboardingCmd),
    /// Read and change who covers each company function
    #[command(subcommand)]
    Functions(FunctionsCmd),
    /// List and revoke the tools and accounts agents can use, and record capability gaps
    #[command(subcommand)]
    Access(AccessCmd),
    /// Propose co-founder plans for the owner to approve, and run approved plans
    #[command(subcommand)]
    Plans(PlansCmd),
    /// Design co-founder playbooks with the owner and run one copy per client job
    #[command(subcommand)]
    Playbooks(PlaybooksCmd),
    /// Read the scorecard per function, propose goals and write the Friday weekly review
    #[command(subcommand)]
    Numbers(NumbersCmd),
    /// One record per business from lead to client, project and money: read it, record milestones, copy emails and attach files
    #[command(subcommand)]
    Customers(CustomersCmd),
    /// Read and record employee AI allowances and AI spend evidence
    #[command(subcommand)]
    Spend(SpendCmd),
    /// List, bind and revoke company secret metadata
    #[command(subcommand)]
    Secrets(SecretsCmd),
    /// Create and manage company work items
    #[command(subcommand)]
    Work(WorkCmd),
    /// Start budgeted worker runs and read their status, output and cost
    #[command(subcommand)]
    Workers(WorkersCmd),
    /// Read and update Software Factory run records
    #[command(subcommand)]
    Factory(FactoryCmd),
    /// Review client invoices and record money evidence
    #[command(subcommand)]
    Money(MoneyCmd),
    /// List, grant, and revoke standing tool permissions
    #[command(subcommand)]
    Permissions(PermissionsCmd),
    /// Read the activity feed
    #[command(subcommand)]
    Feed(FeedCmd),
    /// Publish notes and manage the social graph (NIP-01/02)
    #[command(subcommand)]
    Social(SocialCmd),
    /// Publish and edit long-form NIP-23 notes — team knowledge base
    #[command(subcommand)]
    Notes(NotesCmd),
    /// Announce and discover git repositories (NIP-34)
    #[command(subcommand)]
    Repos(ReposCmd),
    /// Create and manage multi-repo projects (NIP-MP)
    #[command(subcommand)]
    Projects(ProjectsCmd),
    /// Send, get, list, and set status on git patches (NIP-34)
    #[command(subcommand)]
    Patches(PatchesCmd),
    /// Create, get, list, and set status on git issues (NIP-34)
    #[command(subcommand)]
    Issues(IssuesCmd),
    /// Open, update, list, and set status on git pull requests (NIP-34)
    #[command(subcommand)]
    Pr(PrCmd),
    /// Upload and download relay Blossom media
    #[command(subcommand)]
    Media(MediaCmd),
    /// Upload files to the relay's Blossom store
    #[command(subcommand)]
    Upload(UploadCmd),
    /// Read and purchase account credits
    #[command(subcommand)]
    Credits(CreditsCmd),
    /// Agent engram management — persistent memory per NIP-AE
    #[command(subcommand)]
    Mem(MemCmd),
    /// Persona pack operations (local, no relay connection needed)
    #[command(subcommand)]
    Pack(PackCmd),
    /// Community moderation — reports queue, bans, timeouts, audit trail
    #[command(subcommand)]
    Moderation(ModerationCmd),
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum RespondToArg {
    #[value(name = "owner-only")]
    OwnerOnly,
    #[value(name = "anyone")]
    Anyone,
}

impl RespondToArg {
    fn to_wire(self) -> String {
        match self {
            Self::OwnerOnly => "owner-only",
            Self::Anyone => "anyone",
        }
        .to_string()
    }
}

#[derive(Subcommand)]
pub enum AgentsCmd {
    /// Open a prefilled create-agent form in the owner's Signal Story app
    DraftCreate {
        /// Current channel UUID; the new agent is added here after save
        #[arg(long)]
        channel: String,
        /// Proposed agent name
        #[arg(long)]
        display_name: String,
        /// Proposed instructions; use '-' to read from stdin
        #[arg(long)]
        system_prompt: String,
    },
    /// Open a prefilled edit-agent form in the owner's Signal Story app
    DraftUpdate {
        /// Current channel UUID
        #[arg(long)]
        channel: String,
        /// Current name of the personal agent to update
        #[arg(long)]
        agent_name: String,
        #[arg(long)]
        display_name: Option<String>,
        /// Replacement instructions; use '-' to read from stdin
        #[arg(long)]
        system_prompt: Option<String>,
        #[arg(long)]
        runtime: Option<String>,
        #[arg(long)]
        provider: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long, value_enum)]
        respond_to: Option<RespondToArg>,
    },
    /// Submit a NIP-IA archive request for an identity (kind 9035)
    #[command(
        after_help = "Auth flow: when target != signer, the CLI fetches the target's kind:0 and \
attaches its owner-auth tag. On extraction failure it retries once (common cause: profile \
republish in progress). If the retry also fails, the command exits with an error — use \
--admin to bypass this guard when your key is a relay admin.\n\n\
Suggested --reason codes (unknown values are allowed): rotated, retired, \
bot-rebuilt, left-organization, spam\n\n\
Archiving a third-party identity is a human owner/admin action: an agent \
running with an owner attestation signs as itself, so it can only ever satisfy \
the self path (target == signer) — not the owner-of-agent path for another \
identity.\n\n\
Examples:\n  \
colony agents archive <PUBKEY> --reason retired\n  \
colony agents archive <PUBKEY> --reason bot-rebuilt --replaced-by <NEW_PUBKEY>"
    )]
    Archive {
        /// Target identity pubkey (hex)
        target_pubkey: String,
        /// Machine-readable reason code, max 64 UTF-8 bytes
        #[arg(long)]
        reason: Option<String>,
        /// Rotation pointer pubkey (hex); must differ from the target
        #[arg(long)]
        replaced_by: Option<String>,
        /// Optional human-readable note (not parsed for authorization)
        #[arg(long, default_value = "")]
        content: String,
        /// Allow sending without owner-auth attestation after extraction fails
        /// (relay-admin path). Use only when your key is a relay admin; ordinary
        /// owners do not need this flag. Without it, auth-extraction failure after
        /// one automatic retry is a hard error rather than a silent bare send.
        #[arg(long, default_value_t = false)]
        admin: bool,
    },
    /// Submit a NIP-IA unarchive request for an identity (kind 9036)
    #[command(
        after_help = "Auth flow: same as `archive` — retries kind:0 fetch once on \
extraction failure, then exits with an error if still unresolvable. Use --admin to bypass \
for relay-admin callers.\n\n\
Examples:\n  \
colony agents unarchive <PUBKEY> --reason returned"
    )]
    Unarchive {
        /// Target identity pubkey (hex)
        target_pubkey: String,
        /// Machine-readable reason code, max 64 UTF-8 bytes
        #[arg(long)]
        reason: Option<String>,
        /// Optional human-readable note (not parsed for authorization)
        #[arg(long, default_value = "")]
        content: String,
        /// Allow sending without owner-auth attestation after extraction fails
        /// (relay-admin path). Use only when your key is a relay admin; ordinary
        /// owners do not need this flag. Without it, auth-extraction failure after
        /// one automatic retry is a hard error rather than a silent bare send.
        #[arg(long, default_value_t = false)]
        admin: bool,
    },
    /// Read the relay's current NIP-IA archive snapshot (kind 13535)
    #[command(
        after_help = "Verifies the snapshot's NIP-11 `self` authorship, event id, signature, \
and NIP-70 `-` protection tag before trusting it. Any trust failure is a \
nonzero-exit error, never a false-empty success — this command's whole \
purpose is verification.\n\n\
Examples:\n  \
colony agents archived"
    )]
    Archived,
    /// Read the append-only configuration history for a company employee.
    History {
        /// Employee public key in lowercase hexadecimal form.
        #[arg(long)]
        employee_pubkey: String,
    },
    /// Append a new revision restoring an earlier employee configuration.
    Undo {
        /// Employee public key in lowercase hexadecimal form.
        #[arg(long)]
        employee_pubkey: String,
        /// Immutable revision event to undo to its before snapshot.
        #[arg(long)]
        revision_event_id: String,
    },
}

#[derive(Subcommand)]
pub enum MessagesCmd {
    /// Send a message to a channel
    #[command(
        after_help = "Examples:\n  colony messages send --channel <UUID> --content \"hello\"\n  colony messages send --channel <UUID> --content \"@alice check this\"\n  echo \"hello from stdin\" | colony messages send --channel <UUID> --content -\n  colony messages send --channel <UUID> --doc --title \"5 signs you need social media\" --content - < post.md"
    )]
    Send {
        /// Channel UUID (from 'colony channels list')
        #[arg(long)]
        channel: String,
        /// Message text, supports @mentions and markdown. Use '-' to read from stdin. Agents: chat text over 60 words is refused; send an article, post or draft with --doc, and put code in a fence with its language.
        #[arg(long)]
        content: String,
        /// Send --content as a document card (a blog post, article, email or draft): Signal Story builds the fence, so no backticks are needed. The title is --title, or the text's first `# Title` line. Not word-capped.
        #[arg(long, default_value_t = false)]
        doc: bool,
        /// Title of the document card (with --doc)
        #[arg(long, requires = "doc")]
        title: Option<String>,
        /// Nostr event kind (default: channel default)
        #[arg(long)]
        kind: Option<u16>,
        /// Event ID to reply to (creates a thread)
        #[arg(long)]
        reply_to: Option<String>,
        /// Also publish to the Nostr network
        #[arg(long, default_value_t = false)]
        broadcast: bool,
        /// Attach file(s) — uploads and includes as imeta tags
        #[arg(long = "file")]
        files: Vec<String>,
        /// Pubkey to mention (hex or npub; repeatable). Supplying any explicit identity permits unresolved or ambiguous @Name text as presentation-only; uniquely resolved member names still notify.
        #[arg(long = "mention")]
        mentions: Vec<String>,
    },
    /// Send a code diff / patch to a channel
    SendDiff {
        /// Channel UUID
        #[arg(long)]
        channel: String,
        /// Diff/patch content (use '-' to read from stdin)
        #[arg(long)]
        diff: String,
        /// Repository URL (e.g. https://github.com/org/repo)
        #[arg(long)]
        repo: String,
        /// Commit SHA
        #[arg(long)]
        commit: String,
        /// Single file path within the repo
        #[arg(long)]
        file: Option<String>,
        /// Parent commit SHA for three-way diff context
        #[arg(long)]
        parent_commit: Option<String>,
        /// Source branch name
        #[arg(long)]
        source_branch: Option<String>,
        /// Target branch name
        #[arg(long)]
        target_branch: Option<String>,
        /// Pull request number
        #[arg(long)]
        pr: Option<u32>,
        /// Language hint (auto-detected from file extension if omitted)
        #[arg(long)]
        lang: Option<String>,
        /// Human-readable description of the change
        #[arg(long)]
        description: Option<String>,
        /// Event ID to reply to (creates a thread)
        #[arg(long)]
        reply_to: Option<String>,
    },
    /// Edit a previously sent message
    Edit {
        /// Event ID of the message to edit (64-char hex)
        #[arg(long)]
        event: String,
        /// New message content
        #[arg(long)]
        content: String,
    },
    /// Delete a message by event ID
    Delete {
        /// Event ID to delete (64-char hex)
        #[arg(long)]
        event: String,
        /// Optional moderation audit action UUID for the public tombstone
        #[arg(long)]
        action_id: Option<Uuid>,
        /// Optional machine-readable public reason code for the tombstone
        #[arg(long)]
        reason_code: Option<String>,
        /// Optional human-readable public reason for the tombstone
        #[arg(long)]
        public_reason: Option<String>,
    },
    /// Retrieve messages from a channel
    #[command(
        after_help = "Examples:\n  colony messages get --channel <UUID>\n  colony messages get --channel <UUID> --limit 50 --kinds 1,1984"
    )]
    Get {
        /// Channel UUID
        #[arg(long)]
        channel: String,
        /// Maximum number of results to return
        #[arg(long)]
        limit: Option<u32>,
        /// Unix timestamp — return messages before this time
        #[arg(long)]
        before: Option<i64>,
        /// Unix timestamp — return messages after this time
        #[arg(long)]
        since: Option<i64>,
        /// Comma-separated event kinds to filter (e.g. 1,1984)
        #[arg(long)]
        kinds: Option<String>,
    },
    /// Get the containing thread for a message or Signal Story message link
    #[command(
        after_help = "Examples:\n  colony messages thread --channel <UUID> --event <EVENT_ID>\n  colony messages thread --link 'colony://message?channel=<UUID>&id=<EVENT_ID>&thread=<ROOT_ID>'"
    )]
    Thread {
        /// Channel UUID; required unless --link is supplied
        #[arg(long, required_unless_present = "link", conflicts_with = "link")]
        channel: Option<String>,
        /// Message event ID (64-char hex); required unless --link is supplied
        #[arg(long, required_unless_present = "link", conflicts_with = "link")]
        event: Option<String>,
        /// Canonical colony://message deep link; uses the configured relay and identity
        #[arg(long, conflicts_with_all = ["channel", "event"])]
        link: Option<String>,
        /// Maximum number of results to return
        #[arg(long)]
        limit: Option<u32>,
        /// Maximum reply nesting depth to include
        #[arg(long)]
        depth_limit: Option<u32>,
    },
    /// Full-text search across messages
    #[command(
        after_help = "Examples:\n  colony messages search --query checkout\n  colony messages search --author npub1... --since 1783497600\n  colony messages search --author Aaron --query checkout --limit 20"
    )]
    Search {
        /// Search query string (optional when --author is given)
        #[arg(long)]
        query: Option<String>,
        /// Filter by author: 64-char hex pubkey, npub, or display name
        #[arg(long)]
        author: Option<String>,
        /// Unix timestamp — return messages after this time
        #[arg(long)]
        since: Option<i64>,
        /// Maximum number of results to return
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Upvote or downvote a forum post
    Vote {
        /// Event ID of the post to vote on (64-char hex)
        #[arg(long)]
        event: String,
        /// Vote direction: "up" or "down"
        #[arg(long)]
        direction: String,
    },
}

#[derive(Subcommand)]
pub enum ChannelsCmd {
    /// List channels visible to the current identity
    #[command(
        after_help = "Examples:\n  colony channels list\n  colony channels list --visibility open"
    )]
    List {
        /// Filter by visibility
        #[arg(long, value_enum)]
        visibility: Option<ChannelVisibility>,
        /// Only show channels where the current identity is a member
        #[arg(long, default_value_t = false)]
        member: bool,
        /// Maximum number of channels to return [default: 500]
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Get details for a single channel
    Get {
        /// Channel UUID
        #[arg(long)]
        channel: String,
    },
    /// Search channels by human-readable name
    #[command(
        after_help = "Examples:\n  colony channels search --query composer\n  colony channels search --query chat-composer --exact\n  colony channels search --query design --include-archived"
    )]
    Search {
        /// Search query (case-insensitive substring of channel name)
        #[arg(long)]
        query: String,
        /// Require an exact case-insensitive match instead of substring
        #[arg(long, default_value_t = false)]
        exact: bool,
        /// Include archived channels in results
        #[arg(long, default_value_t = false)]
        include_archived: bool,
        /// Maximum number of channel-metadata events to fetch from the relay
        #[arg(long, default_value_t = 1000)]
        limit: u32,
    },
    /// Create a new channel
    #[command(
        after_help = "Examples:\n  colony channels create --name general --type stream --visibility open\n  colony channels create --name design --type forum --visibility open --description \"Design discussions\"\n  colony channels create --name standup --type stream --visibility open --ttl 3600  # ephemeral, archived after 1h idle\n  colony channels create --name project-x --template \"Product Team\"  # type/visibility/canvas/roster from the template; explicit flags override"
    )]
    Create {
        /// Channel name
        #[arg(long)]
        name: String,
        /// Channel type. Required unless --template supplies one.
        #[arg(long = "type", value_enum, required_unless_present = "template")]
        channel_type: Option<ChannelType>,
        /// Channel visibility. Required unless --template supplies one.
        #[arg(long, value_enum, required_unless_present = "template")]
        visibility: Option<ChannelVisibility>,
        /// Channel description
        #[arg(long)]
        description: Option<String>,
        /// Make the channel temporary/ephemeral: idle lifetime in seconds. If
        /// omitted, the channel is permanent. The relay archives it once this
        /// many seconds pass without a new message.
        #[arg(long, value_name = "SECONDS")]
        ttl: Option<i64>,
        /// Apply a desktop-local channel template by name (case-insensitive):
        /// supplies default type/visibility/description/canvas, and resolves
        /// its agent roster against the relay to add as members.
        #[arg(long)]
        template: Option<String>,
        /// Override the channel-templates.json path (default: the desktop
        /// app's prod app-data dir). Mainly for the dev store or testing.
        #[arg(long, value_name = "PATH")]
        templates_file: Option<String>,
    },
    /// Update channel name, description, visibility, or ephemeral TTL
    #[command(
        after_help = "Examples:\n  colony channels update --channel <uuid> --name general\n  colony channels update --channel <uuid> --visibility open\n  colony channels update --channel <uuid> --visibility private"
    )]
    Update {
        /// Channel UUID
        #[arg(long)]
        channel: String,
        /// New channel name
        #[arg(long)]
        name: Option<String>,
        /// New channel description
        #[arg(long)]
        description: Option<String>,
        /// New channel visibility
        #[arg(long, value_enum)]
        visibility: Option<ChannelVisibility>,
        /// Make the channel ephemeral (or change its lifetime): seconds until
        /// the relay archives it after the last message. Conflicts with --no-ttl.
        #[arg(long, value_name = "SECONDS", conflicts_with = "no_ttl")]
        ttl: Option<i64>,
        /// Clear an existing TTL, making the channel permanent.
        #[arg(long)]
        no_ttl: bool,
    },
    /// Set the channel topic
    Topic {
        /// Channel UUID
        #[arg(long)]
        channel: String,
        /// New topic text
        #[arg(long)]
        topic: String,
    },
    /// Set the channel purpose
    Purpose {
        /// Channel UUID
        #[arg(long)]
        channel: String,
        /// New purpose text
        #[arg(long)]
        purpose: String,
    },
    /// Join a channel
    Join {
        /// Channel UUID
        #[arg(long)]
        channel: String,
    },
    /// Leave a channel
    Leave {
        /// Channel UUID
        #[arg(long)]
        channel: String,
    },
    /// Archive a channel
    Archive {
        /// Channel UUID
        #[arg(long)]
        channel: String,
    },
    /// Unarchive a channel
    Unarchive {
        /// Channel UUID
        #[arg(long)]
        channel: String,
    },
    /// Delete a channel permanently
    Delete {
        /// Channel UUID
        #[arg(long)]
        channel: String,
    },
    /// List members of a channel
    Members {
        /// Channel UUID
        #[arg(long)]
        channel: String,
    },
    /// Add a member to a channel
    #[command(name = "add-member")]
    AddMember {
        /// Channel UUID
        #[arg(long)]
        channel: String,
        /// Member pubkey (64-char hex)
        #[arg(long)]
        pubkey: String,
        /// Member role (owner, admin, member, guest, bot)
        #[arg(long)]
        role: Option<String>,
    },
    /// Remove a member from a channel
    #[command(name = "remove-member")]
    RemoveMember {
        /// Channel UUID
        #[arg(long)]
        channel: String,
        /// Member pubkey (64-char hex)
        #[arg(long)]
        pubkey: String,
    },
    /// Set your channel addition policy
    #[command(name = "set-add-policy")]
    SetAddPolicy {
        /// Policy: anyone | owner_only | nobody
        #[arg(long)]
        policy: String,
    },
}

#[derive(Subcommand)]
pub enum CanvasCmd {
    /// Get the canvas document for a channel
    Get {
        /// Channel UUID
        #[arg(long)]
        channel: String,
    },
    /// Set (replace) the canvas document for a channel
    Set {
        /// Channel UUID
        #[arg(long)]
        channel: String,
        /// Canvas content (markdown; use '-' to read from stdin)
        #[arg(long)]
        content: String,
    },
}

#[derive(Clone, clap::ValueEnum)]
pub enum DesignRuntime {
    Claude,
    Codex,
    Opencode,
    #[value(name = "colony")]
    ColonyBuzzAgent,
}

impl DesignRuntime {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Opencode => "opencode",
            Self::ColonyBuzzAgent => "colony-buzz-agent",
        }
    }
}

#[derive(Clone, Subcommand)]
pub enum DesignCmd {
    /// Start a private project from a brief and the saved business brand
    New {
        #[arg(long)]
        name: String,
        /// Design brief, under 16 KB
        #[arg(long)]
        brief: String,
        /// The same local runtime used by this agent
        #[arg(long, value_enum)]
        runtime: DesignRuntime,
        /// Current Signal Story channel for the owner review card
        #[arg(long, env = "BUZZ_GIT_ORIGIN_CHANNEL_ID", hide_env = true)]
        channel: Option<String>,
    },
    /// Run or continue a private design project
    Run {
        project_id: String,
        #[arg(long)]
        prompt: Option<String>,
    },
    /// Read project and owner review status
    Status { project_id: String },
    /// Return the safe local preview details for a project
    Preview { project_id: String },
    /// Copy project outputs into its private exports folder
    Export {
        project_id: String,
        #[arg(long, default_value = "html")]
        format: String,
        #[arg(long)]
        out: Option<std::path::PathBuf>,
    },
    /// Stop the project's local daemon
    Stop { project_id: String },
}

#[derive(Subcommand)]
pub enum ReactionsCmd {
    /// Add an emoji reaction to a message
    Add {
        /// Event ID (64-char hex)
        #[arg(long)]
        event: String,
        /// Emoji character (e.g. '👍') or custom emoji shortcode
        #[arg(long)]
        emoji: String,
        /// Image URL for a custom emoji reaction; when set, content becomes `:shortcode:`
        #[arg(long = "emoji-url")]
        emoji_url: Option<String>,
    },
    /// Remove an emoji reaction from a message
    Remove {
        /// Event ID (64-char hex)
        #[arg(long)]
        event: String,
        /// Emoji character to remove
        #[arg(long)]
        emoji: String,
    },
    /// List reactions on a message
    Get {
        /// Event ID (64-char hex)
        #[arg(long)]
        event: String,
    },
}

#[derive(Subcommand)]
pub enum EmojiCmd {
    /// List the workspace custom emoji palette (union of every member's set)
    List,
    /// Add or update a custom emoji in your own set
    Set {
        /// Emoji shortcode, without surrounding colons
        #[arg(long)]
        shortcode: String,
        /// Image URL for the emoji
        #[arg(long)]
        url: String,
    },
    /// Remove a custom emoji from your own set
    Rm {
        /// Emoji shortcode, without surrounding colons
        #[arg(long)]
        shortcode: String,
    },
    /// Export custom emojis to stdout or a file
    Export {
        /// Write JSON to this file path instead of stdout
        #[arg(long)]
        file: Option<String>,
        /// Export your own set (default) or the full workspace palette
        #[arg(long, value_enum, default_value = "own")]
        scope: EmojiScope,
    },
    /// Import custom emojis from stdin or a file into your own set
    Import {
        /// Read JSON from this file path instead of stdin
        #[arg(long)]
        file: Option<String>,
        /// Replace your entire set instead of merging
        #[arg(long, default_value_t = false)]
        replace: bool,
        /// Print what would be published without writing
        #[arg(long, default_value_t = false)]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
pub enum GifsCmd {
    /// Search or browse trending GIFs via the relay's KLIPY proxy.
    ///
    /// Omitting --query returns trending GIFs. The output is a JSON array of
    /// GIF objects; paste the `cdn_url` field directly into
    /// `colony messages send --content` to share a GIF.
    Search {
        /// Search text; omit or leave empty for trending
        #[arg(long)]
        query: Option<String>,
        /// BCP 47 locale for provider results (default: $LANG or en_US)
        #[arg(long)]
        locale: Option<String>,
    },
    /// Report a selected GIF to the provider so it enters your Recents.
    ///
    /// The slug is the provider identifier in the search result objects.
    Share {
        /// Provider GIF slug from a search result
        #[arg(long)]
        slug: String,
    },
}

#[derive(Subcommand)]
pub enum DmsCmd {
    /// List direct message conversations
    List {
        /// Maximum number of results to return
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Open a new direct message with one or more users
    Open {
        /// User pubkey(s) to DM (64-char hex, 1-8)
        #[arg(long = "pubkey")]
        pubkeys: Vec<String>,
    },
    /// Add a member to an existing DM conversation
    AddMember {
        /// DM conversation UUID
        #[arg(long)]
        channel: String,
        /// User pubkey to add (64-char hex)
        #[arg(long)]
        pubkey: String,
    },
    /// Hide a DM conversation from your DM list
    Hide {
        /// DM conversation UUID
        #[arg(long)]
        channel: String,
    },
}

#[derive(Subcommand)]
pub enum UsersCmd {
    /// Look up user profiles by pubkey or name
    Get {
        /// User pubkey(s) to look up (64-char hex). Omit for your own profile
        #[arg(long = "pubkey")]
        pubkeys: Vec<String>,
        /// Search by display name (case-insensitive substring match)
        #[arg(long = "name")]
        name: Option<String>,
        /// Scope an exact-name agent lookup to its owner (`me`, hex, or npub)
        #[arg(long = "owner", requires = "name")]
        owner: Option<String>,
    },
    /// Update the current identity's profile
    #[command(name = "set-profile")]
    SetProfile {
        /// Display name
        #[arg(long)]
        name: Option<String>,
        /// Avatar URL
        #[arg(long)]
        avatar: Option<String>,
        /// Bio / about text
        #[arg(long)]
        about: Option<String>,
        /// NIP-05 identifier (e.g. user@example.com)
        #[arg(long)]
        nip05: Option<String>,
    },
    /// Get presence status for users
    Presence {
        /// Comma-separated pubkeys (64-char hex)
        #[arg(long)]
        pubkeys: String,
    },
    /// Set your presence status (online/away/offline)
    #[command(name = "set-presence")]
    SetPresence {
        /// Presence status
        #[arg(long, value_enum)]
        status: PresenceStatus,
    },
    /// Set your user status (NIP-38 kind:30315 — the "status" line on your profile)
    #[command(name = "set-status")]
    SetStatus {
        /// Status text (required unless --clear)
        #[arg(long, required_unless_present = "clear")]
        text: Option<String>,
        /// Optional emoji shown before the status text
        #[arg(long)]
        emoji: Option<String>,
        /// Remove your status entirely
        #[arg(long, conflicts_with_all = ["text", "emoji"])]
        clear: bool,
    },
}

#[derive(Subcommand)]
pub enum WorkflowsCmd {
    /// List workflows in a channel
    List {
        /// Channel UUID
        #[arg(long)]
        channel: String,
    },
    /// Get details for a single workflow
    Get {
        /// Workflow UUID
        #[arg(long)]
        workflow: String,
    },
    /// Create a workflow from a YAML definition
    Create {
        /// Channel UUID
        #[arg(long)]
        channel: String,
        /// Workflow YAML definition
        #[arg(long)]
        yaml: String,
    },
    /// Update a workflow's YAML definition
    Update {
        /// Channel UUID the workflow belongs to
        #[arg(long)]
        channel: String,
        /// Workflow UUID
        #[arg(long)]
        workflow: String,
        /// Updated workflow YAML definition
        #[arg(long)]
        yaml: String,
    },
    /// Delete a workflow
    Delete {
        /// Workflow UUID
        #[arg(long)]
        workflow: String,
    },
    /// Trigger a workflow run
    #[command(
        after_help = "Examples:\n  colony workflows trigger --workflow <UUID>\n  colony workflows trigger --workflow <UUID> --inputs '{\"key\":\"value\"}'"
    )]
    Trigger {
        /// Workflow UUID
        #[arg(long)]
        workflow: String,
        /// JSON object of input variables passed to the workflow as event content
        #[arg(long)]
        inputs: Option<String>,
    },
    /// List runs for a workflow
    Runs {
        /// Workflow UUID
        #[arg(long)]
        workflow: String,
        /// Maximum number of results to return
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Approve or deny a workflow step
    #[command(
        after_help = "Examples:\n  colony workflows approve --token <UUID>\n  colony workflows approve --token <UUID> --approved false --note \"needs revision\""
    )]
    Approve {
        /// The approval token UUID (from the approval request)
        #[arg(long)]
        token: String,
        /// Approve (true) or deny (false) the step
        #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
        approved: bool,
        /// Optional note to include with the approval/denial
        #[arg(long)]
        note: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum AsksCmd {
    /// List current ask heads in a channel
    List {
        /// Channel UUID
        #[arg(long)]
        channel: String,
    },
    /// Create an ask from an AskRecord JSON object, or read it from stdin with '-'
    Create {
        /// Channel UUID containing the thread
        #[arg(long)]
        channel: String,
        /// AskRecord JSON with askId and threadRootEventId, or '-' for stdin
        #[arg(long)]
        ask: String,
    },
    /// Propose a typed employee hire in an existing channel thread
    ProposeHire {
        /// Channel UUID containing the thread
        #[arg(long)]
        channel: String,
        /// Existing thread root event ID
        #[arg(long)]
        thread_root: String,
        /// HireProposal JSON with the selected real role and runtime values, or '-' for stdin
        #[arg(long)]
        proposal: String,
        /// Function slot the new employee will lead (sales, operations, customer_success, finance, brand)
        #[arg(long, value_parser = commands::functions::parse_function)]
        function: Option<buzz_core::company_functions::CompanyFunction>,
    },
    /// Cancel an open ask at its exact current head
    Cancel {
        /// Channel UUID containing the ask
        #[arg(long)]
        channel: String,
        /// Ask UUID
        #[arg(long)]
        ask: String,
        /// Current kind 30643 event ID
        #[arg(long)]
        expected_head_event_id: String,
        /// Reason for cancelling, or '-' to read from stdin
        #[arg(long)]
        reason: String,
    },
    /// Respond to an open ask at its exact current head
    Respond {
        /// Channel UUID containing the ask
        #[arg(long)]
        channel: String,
        /// Ask UUID
        #[arg(long)]
        ask: String,
        /// Current kind 30643 event ID
        #[arg(long)]
        expected_head_event_id: String,
        /// Ask outcome: approved, rejected, revision_requested, answered, chosen, confirmed, pass, fail
        #[arg(long, value_parser = ["approved", "rejected", "revision_requested", "answered", "chosen", "confirmed", "pass", "fail"])]
        outcome: String,
        /// Decision reason, or '-' to read from stdin
        #[arg(long)]
        reason: Option<String>,
        /// Question answer, or '-' to read from stdin
        #[arg(long)]
        answer: Option<String>,
        /// Selected choice option ID
        #[arg(long)]
        option_id: Option<String>,
        /// JSON array of checklist item IDs, or '-' to read from stdin
        #[arg(long)]
        checked_item_ids: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum GoalsCmd {
    /// Create a company goal from a JSON GoalRecord
    Create {
        /// GoalRecord JSON or a path to JSON; use - to read stdin
        #[arg(long)]
        record: String,
    },
    /// Update the editable fields of a goal
    Update {
        /// Goal UUID
        #[arg(long)]
        goal: String,
        /// Updated GoalRecord JSON or a path to JSON; use - to read stdin
        #[arg(long)]
        record: String,
    },
    /// Record progress with evidence
    Progress {
        /// Goal UUID
        #[arg(long)]
        goal: String,
        /// GoalProgress JSON or a path to JSON; use - to read stdin
        #[arg(long)]
        progress: String,
        /// Optional explicit status to save with this progress update
        #[arg(long)]
        status: Option<String>,
    },
    /// Explicitly set a goal to active, off_pace, or achieved
    Status {
        /// Goal UUID
        #[arg(long)]
        goal: String,
        /// One of: active, off_pace, achieved
        #[arg(long)]
        status: String,
        /// Why the status changed
        #[arg(long)]
        reason: String,
    },
    /// Archive a goal
    Archive {
        /// Goal UUID
        #[arg(long)]
        goal: String,
        /// Optional reason for the archive
        #[arg(long)]
        reason: Option<String>,
    },
    /// Restore an archived goal to active
    Restore {
        /// Goal UUID
        #[arg(long)]
        goal: String,
    },
    /// Delete a goal when it has no non-deleted sub-goals
    Delete {
        /// Goal UUID
        #[arg(long)]
        goal: String,
        /// Optional reason for the deletion
        #[arg(long)]
        reason: Option<String>,
    },
    /// List current company goal heads
    List {
        /// Maximum current goal heads to return, at most 10000
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Get one current goal head
    Get {
        /// Goal UUID
        #[arg(long)]
        goal: String,
    },
}

#[derive(Subcommand)]
pub enum DiscoveryCmd {
    /// Search Google Maps for local businesses. Searches count against the
    /// company's monthly Discovery limit; at the limit the command exits 2
    Search {
        /// What to look for, for example "guesthouses"
        #[arg(long)]
        query: String,
        /// City, region or area to search in, for example "Melville, Johannesburg"
        #[arg(long)]
        location: String,
        /// Country name or two-letter code, when the location does not name it
        #[arg(long)]
        country: Option<String>,
        /// Places per page, 1 through 50 (default 20)
        #[arg(long)]
        limit: Option<u32>,
        /// Pages to fetch, 1 through 5 (default 1)
        #[arg(long)]
        pages: Option<u32>,
        /// Industry label saved leads carry, for example "Tourism and Hospitality"
        /// (default "Local businesses"); only used with --save
        #[arg(long)]
        industry: Option<String>,
        /// Business type saved leads carry, for example "Guesthouses and inns"
        /// (default: the query); only used with --save
        #[arg(long)]
        vertical: Option<String>,
        /// Save every place that is not already a lead into the Sales channel
        /// and print {saved, skipped_existing, leads}
        #[arg(long)]
        save: bool,
    },
}

#[derive(Subcommand)]
pub enum LeadsCmd {
    /// List current leads, newest first
    List {
        /// Maximum leads to return, 1 through 500 (default 50)
        #[arg(long)]
        limit: Option<u32>,
        /// Only leads at this stage: qualified, in_conversation, proposal, won, or lost
        #[arg(long)]
        stage: Option<String>,
        /// Only leads whose name, place, contact, industry or website contains this text
        #[arg(long)]
        query: Option<String>,
    },
    /// Get one lead with its evidence and notes
    Get {
        /// Lead UUID or lead link
        #[arg(long)]
        lead: String,
    },
    /// Add a note, or a record of a contact attempt, to a lead
    Note {
        /// Lead UUID or lead link
        #[arg(long)]
        lead: String,
        /// Note text (1 through 2000 bytes), or '-' to read from stdin
        #[arg(long)]
        content: String,
        /// note (default) or contact
        #[arg(long)]
        kind: Option<String>,
    },
    /// Move a lead to qualified, in_conversation, proposal, or lost
    Stage {
        /// Lead UUID or lead link
        #[arg(long)]
        lead: String,
        /// One of: qualified, in_conversation, proposal, lost
        #[arg(long)]
        stage: String,
        /// Why the lead was lost; required for lost, rejected for other stages
        #[arg(long)]
        reason: Option<String>,
    },
    /// Record whether a lead fits the business
    Qualify {
        /// Lead UUID or lead link
        #[arg(long)]
        lead: String,
        /// One of: qualified, not_fit, unreviewed
        #[arg(long)]
        qualification: String,
    },
    /// Save a lead for follow-up, or remove it from the saved leads
    Save {
        /// Lead UUID or lead link
        #[arg(long)]
        lead: String,
        /// Remove the lead from the saved leads instead of saving it
        #[arg(long)]
        unsave: bool,
    },
}

/// Where a payment was seen, for `colony pay report`.
#[derive(Clone, clap::ValueEnum)]
pub enum PayReportSource {
    /// In the provider's dashboard
    Dashboard,
    /// In an email
    Gmail,
    /// The client said so
    ClientMessage,
}

#[derive(Subcommand)]
pub enum PayCmd {
    /// List the payment providers: route, status, default and the recipes the owner approved
    Connections,
    /// List payment link cards, most recently changed first
    Cards {
        /// Only cards in this state (draft, needs_you, creating_link, sent, payment_reported, paid, expired, cancelled, failed)
        #[arg(long)]
        state: Option<String>,
        /// Only cards for this customer record party id
        #[arg(long)]
        party: Option<String>,
        /// Only cards for this invoice (UUID)
        #[arg(long)]
        invoice: Option<String>,
        /// Maximum cards, 1 through 200 (default 50)
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Show one card and the head id the next command on it will name
    Card {
        /// Card id (UUID)
        #[arg(long)]
        card: String,
    },
    /// Draft a payment link card for the owner to approve
    Draft {
        /// Customer record party id
        #[arg(long)]
        party: String,
        /// Invoice the payment is against (UUID); it must be issued before the owner can approve
        #[arg(long)]
        invoice: String,
        /// Amount in minor units, for example 375000 for R3750.00
        #[arg(long)]
        amount: i64,
        /// Currency code, for example ZAR
        #[arg(long)]
        currency: String,
        /// What the payment is for, one line
        #[arg(long)]
        purpose: String,
        /// Send to this WhatsApp number, for example +27821234567
        #[arg(long, conflicts_with = "to_email")]
        to_whatsapp: Option<String>,
        /// Or send to this email address
        #[arg(long)]
        to_email: Option<String>,
        /// The recipient's name
        #[arg(long)]
        name: String,
        /// The one message that carries the link; it must contain {link} once
        #[arg(long)]
        message: String,
        /// Provider connection (UUID); default connection when omitted
        #[arg(long)]
        connection: Option<String>,
        /// Days the link stays open (1 through 90, default 14)
        #[arg(long)]
        expires_days: Option<u32>,
        /// Reuse a card id (UUID) to retry safely: one id is at most one card
        #[arg(long)]
        card_id: Option<String>,
    },
    /// Change a card; an edit after approval voids the approval
    Edit {
        /// Card id (UUID)
        #[arg(long)]
        card: String,
        /// New amount in minor units
        #[arg(long)]
        amount: Option<i64>,
        /// New purpose line
        #[arg(long)]
        purpose: Option<String>,
        /// New message (must contain {link} once)
        #[arg(long)]
        message: Option<String>,
        /// New WhatsApp number
        #[arg(long, conflicts_with = "to_email")]
        to_whatsapp: Option<String>,
        /// New email address
        #[arg(long)]
        to_email: Option<String>,
        /// The recipient's name (with a new address)
        #[arg(long)]
        name: Option<String>,
        /// New link life in days
        #[arg(long)]
        expires_days: Option<u32>,
        /// The head id you saw; read from the card when omitted
        #[arg(long)]
        expected: Option<String>,
    },
    /// Send a complete draft to the owner
    Submit {
        /// Card id (UUID)
        #[arg(long)]
        card: String,
        /// The head id you saw; read from the card when omitted
        #[arg(long)]
        expected: Option<String>,
    },
    /// Cancel your own draft (the owner cancels anything else)
    Cancel {
        /// Card id (UUID)
        #[arg(long)]
        card: String,
        /// Why
        #[arg(long)]
        reason: Option<String>,
        /// The head id you saw; read from the card when omitted
        #[arg(long)]
        expected: Option<String>,
    },
    /// Propose a request recipe from the provider's public docs (the owner approves it)
    RecipePropose {
        /// Connection id (UUID)
        #[arg(long)]
        connection: String,
        /// JSON file with the recipe
        #[arg(long)]
        file: std::path::PathBuf,
    },
    /// Propose how to read the provider's payment notices (the owner approves it)
    NoticeMapPropose {
        /// Connection id (UUID)
        #[arg(long)]
        connection: String,
        /// JSON file with the notice map
        #[arg(long)]
        file: std::path::PathBuf,
    },
    /// Run the owner-approved recipe for an approved card (API route)
    Run {
        /// Card id (UUID)
        #[arg(long)]
        card: String,
        /// Recipe id
        #[arg(long)]
        recipe: String,
        /// For a lookup recipe: the provider reference to look up
        #[arg(long)]
        reference: Option<String>,
    },
    /// Browser route: record the link you created and read back as the payer
    Created {
        /// Card id (UUID)
        #[arg(long)]
        card: String,
        /// The payment link URL
        #[arg(long)]
        url: String,
        /// The provider's reference for the link, if the page shows one
        #[arg(long)]
        reference: Option<String>,
        /// The amount the link shows the payer, in minor units
        #[arg(long)]
        shown_amount: i64,
        /// The currency the link shows the payer
        #[arg(long)]
        shown_currency: String,
        /// The head id you saw; read from the card when omitted
        #[arg(long)]
        expected: Option<String>,
    },
    /// Report a payment you saw; the owner or a verified notice settles it
    Report {
        /// Card id (UUID)
        #[arg(long)]
        card: String,
        /// Where you saw it
        #[arg(long, value_enum)]
        source: PayReportSource,
        /// Provider reference you saw
        #[arg(long)]
        reference: Option<String>,
        /// Amount you saw, in minor units
        #[arg(long)]
        amount: Option<i64>,
        /// Currency you saw
        #[arg(long)]
        currency: Option<String>,
        /// What you saw, one line
        #[arg(long)]
        note: String,
        /// The head id you saw; read from the card when omitted
        #[arg(long)]
        expected: Option<String>,
    },
    /// Browser route: ask whether the Create step may run without the on-screen confirmation
    StepCheck {
        /// Card id (UUID)
        #[arg(long)]
        card: String,
        /// The host the step runs on
        #[arg(long)]
        host: String,
        /// The page URL
        #[arg(long)]
        url: String,
        /// The button or step label
        #[arg(long)]
        label: String,
        /// The kind of step (only `create` can be allowed)
        #[arg(long, default_value = "create")]
        kind: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum OutreachStatusArg {
    #[value(name = "not-started")]
    NotStarted,
    #[value(name = "in-progress")]
    InProgress,
    #[value(name = "done")]
    Done,
}

#[derive(Subcommand)]
pub enum ListsCmd {
    /// List outreach lists, newest change first
    List {
        /// Only lists whose name or note contains this text
        #[arg(long)]
        query: Option<String>,
        /// Show archived lists instead of active ones
        #[arg(long)]
        archived: bool,
        /// Maximum lists to return, 1 through 500 (default 50)
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Get one list with each member's stage, phone, website and WhatsApp status
    Get {
        /// List UUID or colony://list/<uuid> link
        list: String,
    },
    /// Make a new list; give the leads it starts with
    Create {
        /// List name, for example "Melville guesthouses, Nov" (1 through 80 characters)
        #[arg(long)]
        name: String,
        /// Lead UUID or lead link to put in the list; repeat for several
        #[arg(long)]
        lead: Vec<String>,
        /// Start with every lead a Discovery campaign found (campaign UUID or link)
        #[arg(long)]
        from_campaign: Option<String>,
        /// A note shown on the list (up to 500 characters)
        #[arg(long)]
        note: Option<String>,
        /// Default WhatsApp template: its name, Signal Story title or template link
        #[arg(long)]
        template: Option<String>,
        /// Template language code when the name has several languages
        #[arg(long)]
        language: Option<String>,
    },
    /// Add leads to a list; leads already in it are ignored
    Add {
        /// List UUID or link
        list: String,
        /// Lead UUID or lead link; repeat for several
        #[arg(long, required = true)]
        lead: Vec<String>,
    },
    /// Remove leads from a list; leads not in it are ignored
    Remove {
        /// List UUID or link
        list: String,
        /// Lead UUID or lead link; repeat for several
        #[arg(long, required = true)]
        lead: Vec<String>,
    },
    /// Change a list's name or note (an empty --note clears it)
    Rename {
        /// List UUID or link
        list: String,
        /// New name
        #[arg(long)]
        name: Option<String>,
        /// New note
        #[arg(long)]
        note: Option<String>,
    },
    /// Mark outreach for a list as not started, in progress or done
    Status {
        /// List UUID or link
        list: String,
        /// New outreach status
        status: OutreachStatusArg,
    },
}

#[derive(Subcommand)]
pub enum CampaignsCmd {
    /// List Discovery campaigns, newest change first
    List {
        /// Only campaigns whose name, type, area or search text contains this text
        #[arg(long)]
        query: Option<String>,
        /// Show archived campaigns instead of active ones
        #[arg(long)]
        archived: bool,
        /// Maximum campaigns to return, 1 through 500 (default 50)
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Get one campaign with the leads it found
    Get {
        /// Campaign UUID or colony://campaign/<uuid> link
        campaign: String,
    },
}

#[derive(Subcommand)]
pub enum WhatsappCmd {
    /// Show the connected number, quality, daily cap, sends today and any issue
    Status,
    /// List approved templates: Signal Story title first, Meta name second, slots and buttons
    #[command(args_conflicts_with_subcommands = true)]
    Templates {
        /// Ask WhatsApp for the current list first (owner or admin)
        #[arg(long)]
        refresh: bool,
        #[command(subcommand)]
        cmd: Option<WhatsappTemplatesCmd>,
    },
    /// Rename a template (owner or admin) or propose a better title (agents, with --propose)
    TemplateTitle {
        /// Template title or Meta name
        #[arg(long)]
        template: String,
        /// Template language code
        #[arg(long, default_value = "en")]
        language: String,
        /// The Signal Story display title, for example "Voice note offer"
        #[arg(long)]
        title: String,
        /// Only propose the title; the owner or an admin accepts it by renaming
        #[arg(long)]
        propose: bool,
    },
    /// Prepare, review and decide batches of template messages
    #[command(subcommand)]
    Batch(WhatsappBatchCmd),
    /// Show the approved messages still waiting to be sent, per industry, or take some out
    #[command(args_conflicts_with_subcommands = true)]
    Queue {
        /// Only this approved batch
        #[arg(long)]
        batch: Option<String>,
        #[command(subcommand)]
        cmd: Option<WhatsappQueueCmd>,
    },
    /// Send one message: free text inside the 24 hour window, otherwise a template.
    /// An agent's message is a draft until an owner or admin approves it; their own send at once
    Send {
        /// Phone number, for example +27821234567
        #[arg(long)]
        contact: Option<String>,
        /// Or the contact's thread root (hex event id)
        #[arg(long)]
        thread: Option<String>,
        /// Free text (only inside the 24 hour window)
        #[arg(long)]
        text: Option<String>,
        /// Or an approved template title or Meta name
        #[arg(long)]
        template: Option<String>,
        /// Template language code
        #[arg(long, default_value = "en")]
        language: String,
        /// Template parameter in slot order; repeat for each slot
        #[arg(long)]
        param: Vec<String>,
        /// Reuse a request id (UUID) to retry safely: one id is at most one send
        #[arg(long)]
        request_id: Option<String>,
    },
    /// List the agent drafts waiting for an owner or admin to approve
    Drafts {
        /// Maximum drafts, 1 through 200 (default 50)
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Approve, edit or reject one agent draft (owner or admin)
    #[command(subcommand)]
    Draft(WhatsappDraftCmd),
    /// Review or change durable opt-out and never-contact safety entries (owner or admin)
    #[command(subcommand)]
    Safety(WhatsappSafetyCmd),
    /// Resolve a send whose delivery outcome is unknown (owner or admin)
    #[command(subcommand)]
    UnknownSend(WhatsappUnknownSendCmd),
    /// List contacts, most recently active first
    Contacts {
        /// Maximum contacts, 1 through 200 (default 50)
        #[arg(long)]
        limit: Option<u32>,
    },
    /// List contacts whose latest message has no reply yet
    Inbox {
        /// Maximum contacts, 1 through 200 (default 50)
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Show one contact's messages with delivery state. A message with a picture, sticker, voice
    /// note, file, location or contact card has a `media` object: `description` says what was sent
    /// and `url` (when `state` is `stored`) is the file on the company's media host
    Thread {
        /// Phone number, for example +27821234567
        #[arg(long)]
        contact: String,
        /// Maximum messages, 1 through 200 (default 50)
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Show the daily cap on new chats, or set it (owner or admin)
    Cap {
        /// New cap, 0 through 1000; leave out to show the current cap
        value: Option<i32>,
    },
    /// Move a contact to a pipeline stage: contacted, replied, wants_call, approved_for_design,
    /// design_ready, ready_to_show, shown, ready_to_call, call_booked, quote_sent, client or
    /// no_thanks. A business that stopped or is not on WhatsApp stays so. `ready_to_call` means
    /// the preparation is done and a person can phone them: add what they need with --link,
    /// --note and --assign. `approved_for_design` asks an agent for a website design: give the
    /// agent with --designer and what you found with --note and --link (up to 8, repeat it)
    Stage {
        /// Phone number, for example +27821234567
        wa_id: String,
        /// The stage
        stage: String,
        /// Where the prepared work is, for example https://preview.example/acme. With
        /// approved_for_design: an address of the business on the web; repeat for up to 8
        #[arg(long)]
        link: Vec<String>,
        /// What the person who calls needs to know. With approved_for_design: what you found
        /// about the business
        #[arg(long)]
        note: Option<String>,
        /// Hex pubkey of the person who will make the call, from `whatsapp closers`
        #[arg(long)]
        assign: Option<String>,
        /// With approved_for_design: the agent that makes the design, a hex pubkey or a name
        /// from `whatsapp designers`
        #[arg(long)]
        designer: Option<String>,
    },
    /// List the people a lead can be given to for its call: the owner, admins and Outreach
    /// members. Never an agent
    Closers,
    /// List the agents a website design can be given to: agents in the Outreach channel
    Designers,
    /// The website design pipeline: take a lead to design, report the design, put it online
    #[command(subcommand)]
    Design(WhatsappDesignCmd),
    /// Give a contact a name (shown instead of its WhatsApp profile name), or clear it
    Rename {
        /// Phone number, for example +27821234567
        wa_id: String,
        /// The name, for example "Plane Tree Hotel"
        label: Option<String>,
        /// Clear the name so the WhatsApp profile name shows again
        #[arg(long, conflicts_with = "label")]
        clear: bool,
    },
}

#[derive(Subcommand)]
pub enum WhatsappDesignCmd {
    /// Take the oldest lead waiting for you to design (designer agents). Prints its brief as
    /// JSON, or {"contact": null} when nothing waits. Run it until it prints null
    Next,
    /// Report the finished design of a lead (designer agents)
    Ready {
        /// Phone number of the lead, for example +27821234567
        contact: String,
        /// The Claude Design canvas: https://claude.ai/artifact/<id> or
        /// https://claude.ai/code/artifact/<id>
        #[arg(long)]
        canvas: String,
    },
    /// Report that a lead's design could not be made (designer agents)
    Failed {
        /// Phone number of the lead
        contact: String,
        /// Why, at most 500 characters
        #[arg(long)]
        reason: String,
    },
    /// Take the oldest approved design waiting for you to put online (designer agents).
    /// Prints its brief with the canvas as JSON, or {"contact": null}
    HostNext,
    /// Report the site that is online (designer agents). The lead moves to Ready to Show
    Hosted {
        /// Phone number of the lead
        contact: String,
        /// The address of the site, https only
        #[arg(long)]
        site: String,
    },
    /// Report that a lead's design could not be put online (designer agents)
    HostFailed {
        /// Phone number of the lead
        contact: String,
        /// Why, at most 500 characters
        #[arg(long)]
        reason: String,
    },
    /// Approve a finished design so the designer puts it online (owner or admin)
    Approve {
        /// Phone number of the lead
        contact: String,
    },
}

#[derive(Subcommand)]
pub enum WhatsappTemplatesCmd {
    /// Get one template: body with its slots, buttons, category, language and approval state
    Get {
        /// Template name, Signal Story title, or a colony://template/<name>?lang=<code> link
        template: String,
    },
}

#[derive(Subcommand)]
pub enum WhatsappQueueCmd {
    /// Take approved messages that still wait out of the queue, by the industry of their lead.
    /// They are never sent and cannot be put back. Only when the owner asks for it
    Remove {
        /// Keep this industry or vertical and take everything else out; repeat for each one.
        /// Use the names exactly as `whatsapp queue` shows them
        #[arg(long, conflicts_with_all = ["remove", "all"])]
        keep: Vec<String>,
        /// Take this industry or vertical out; repeat for each one
        #[arg(long, conflicts_with = "all")]
        remove: Vec<String>,
        /// Take every waiting message out
        #[arg(long)]
        all: bool,
        /// Only this approved batch
        #[arg(long)]
        batch: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum WhatsappDraftCmd {
    /// Approve a draft so the relay sends it; optionally edit the text or template parameters
    Approve {
        /// Draft message id (from `drafts`)
        #[arg(long)]
        draft: String,
        /// Edited text for a text draft
        #[arg(long)]
        text: Option<String>,
        /// Edited template parameter in slot order; repeat for each slot
        #[arg(long)]
        param: Vec<String>,
    },
    /// Reject a draft; it is never sent
    Reject {
        /// Draft message id (from `drafts`)
        #[arg(long)]
        draft: String,
    },
}

#[derive(Subcommand)]
pub enum WhatsappSafetyCmd {
    /// List active opt-out and never-contact entries
    List {
        /// Maximum entries, 1 through 200 (default 50)
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Add one number to the never-contact list with a durable reason
    NeverContact {
        /// Phone number, for example +27821234567
        #[arg(long)]
        wa_id: String,
        /// Why this number must not be contacted
        #[arg(long)]
        reason: String,
    },
    /// Undo one active never-contact entry
    UndoNeverContact {
        /// Phone number, for example +27821234567
        #[arg(long)]
        wa_id: String,
    },
    /// Undo one active opt-out entry
    UndoOptOut {
        /// Phone number, for example +27821234567
        #[arg(long)]
        wa_id: String,
    },
}

#[derive(Subcommand)]
pub enum WhatsappUnknownSendCmd {
    /// List sends whose provider outcome is still unknown
    List {
        /// Maximum sends, 1 through 200 (default 50)
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Record an owner check of the relay's last known state without resending
    Check {
        /// Unknown message id
        #[arg(long)]
        message: String,
    },
    /// Mark one unknown send delivered after checking the recipient or provider
    MarkDelivered {
        /// Unknown message id
        #[arg(long)]
        message: String,
        /// Required acknowledgement that the send reached the recipient
        #[arg(long)]
        confirm: bool,
    },
    /// Queue one new replacement after checking the original was not delivered
    Resend {
        /// Unknown message id
        #[arg(long)]
        message: String,
        /// Required acknowledgement that a new message may be sent
        #[arg(long)]
        confirm: bool,
    },
}

#[derive(Subcommand)]
pub enum WhatsappBatchCmd {
    /// Prepare a batch of template messages; it stays pending until the owner approves it
    Create {
        /// Approved template title or Meta name
        #[arg(long)]
        template: String,
        /// Template language code
        #[arg(long, default_value = "en")]
        language: String,
        /// Lead UUID or link to message; repeat for several leads
        #[arg(long)]
        lead: Vec<String>,
        /// Every active lead at this stage: qualified, in_conversation, proposal or lost
        #[arg(long)]
        stage: Option<String>,
        /// Every member of an outreach list (UUID or link). Members with no phone number,
        /// opted out, or whose lead is gone are skipped and listed with the reason
        #[arg(long, conflicts_with_all = ["lead", "stage", "params_file"])]
        list: Option<String>,
        /// JSON file: [{"lead": "<uuid>", "params": ["Thabo"]}, {"to": "+27...", "params": [...]}]
        #[arg(long)]
        params_file: Option<String>,
        /// Shared template parameter for --lead/--stage rows; repeat for each slot
        #[arg(long)]
        param: Vec<String>,
        /// Material link the owner should see with the batch; repeat for several
        #[arg(long)]
        material: Vec<String>,
        /// Note for the approver
        #[arg(long)]
        note: Option<String>,
        /// Campaign name, added to the note
        #[arg(long)]
        campaign: Option<String>,
        /// Reuse a batch id (UUID) to retry safely: one id is at most one batch
        #[arg(long)]
        batch_id: Option<String>,
    },
    /// List batches, newest first
    List {
        /// Only batches in this state: pending, approved, rejected or completed
        #[arg(long)]
        state: Option<String>,
    },
    /// Show one batch with every row, preview text and state
    Show {
        /// Batch UUID
        #[arg(long)]
        batch: String,
    },
    /// Approve a pending batch (owner or admin); rows then send paced inside the daily cap
    Approve {
        /// Batch UUID
        #[arg(long)]
        batch: String,
        /// Row index to drop before approving; repeat for several
        #[arg(long)]
        drop: Vec<i32>,
        /// JSON file of row edits: [{"idx": 2, "params": ["Naledi"]}]
        #[arg(long)]
        edit_file: Option<String>,
    },
    /// Reject a pending batch (owner or admin); nothing is sent
    Reject {
        /// Batch UUID
        #[arg(long)]
        batch: String,
    },
}

#[derive(Subcommand)]
pub enum TeamCmd {
    /// List current relay-signed member position heads
    List {
        /// Maximum current position heads to return, at most 10000
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Get one member position by member public key
    Get {
        /// Member public key in 64-character hex
        #[arg(long)]
        member: String,
    },
    /// Create or update a member title and reporting line
    SetPosition {
        /// Member public key in 64-character hex
        #[arg(long)]
        member: String,
        /// New title
        #[arg(long)]
        title: Option<String>,
        /// Manager public key in 64-character hex
        #[arg(long, conflicts_with = "clear_manager")]
        manager: Option<String>,
        /// Clear the manager and report directly to the company owner
        #[arg(long, conflicts_with = "manager")]
        clear_manager: bool,
    },
    /// Set a member title at the exact current head
    SetTitle {
        /// Member public key in 64-character hex
        #[arg(long)]
        member: String,
        /// New title
        #[arg(long)]
        title: String,
    },
    /// Set or clear the manager at the exact current head
    SetManager {
        /// Member public key in 64-character hex
        #[arg(long)]
        member: String,
        /// Manager public key in 64-character hex
        #[arg(long, conflicts_with = "clear_manager")]
        manager: Option<String>,
        /// Clear the manager and report directly to the company owner
        #[arg(long, conflicts_with = "manager")]
        clear_manager: bool,
    },
}

#[derive(Subcommand)]
pub enum DutiesCmd {
    /// Propose a scheduled duty in an existing channel conversation
    Propose {
        /// Channel UUID containing the conversation thread
        #[arg(long)]
        channel: String,
        /// Existing NIP-10 thread root event id
        #[arg(long)]
        thread_root: String,
        /// DutyProposal JSON or a path to JSON; use - to read stdin
        #[arg(long)]
        proposal: String,
    },
    /// List current duty heads, optionally for one employee
    List {
        /// Employee public key in 64-character hex
        #[arg(long)]
        employee: Option<String>,
        /// Maximum number of records to return, at most 10000
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Get one duty and its real workflow run history
    Get {
        /// Duty UUID
        #[arg(long)]
        duty: String,
        /// Maximum number of workflow runs to include
        #[arg(long)]
        runs: Option<u32>,
    },
    /// Update a duty's schedule, channel or instructions
    Update {
        /// Duty UUID
        #[arg(long)]
        duty: String,
        /// Replacement DutyProposal JSON or a path to JSON; use - for stdin
        #[arg(long)]
        proposal: String,
    },
    /// Pause a duty schedule
    Pause {
        /// Duty UUID
        #[arg(long)]
        duty: String,
    },
    /// Resume a paused duty schedule
    Resume {
        /// Duty UUID
        #[arg(long)]
        duty: String,
    },
    /// Delete a duty while retaining its run history
    Delete {
        /// Duty UUID
        #[arg(long)]
        duty: String,
    },
}

#[derive(Subcommand)]
pub enum WorkersCmd {
    /// Start a worker: one model call with no tools that cannot act or spend.
    /// Use it for research, drafts and variations, then check its output
    /// before handing it up
    Spawn {
        /// Short label shown on the function page
        #[arg(long)]
        label: String,
        /// What the worker should do, as text
        #[arg(long)]
        brief: Option<String>,
        /// Path to a file holding the brief; use - to read stdin
        #[arg(long)]
        brief_file: Option<String>,
        /// Model id; defaults to the one this employee runs on
        #[arg(long)]
        model: Option<String>,
        /// Most tokens the worker may write, 1 to 16000
        #[arg(long, default_value_t = 4000)]
        max_output_tokens: u32,
        /// Most model rounds, 1 to 8
        #[arg(long, default_value_t = 4)]
        max_rounds: u32,
        /// Seconds before the worker is stopped, 30 to 900
        #[arg(long, default_value_t = 600)]
        timeout_secs: u32,
        /// Wait up to 90 seconds for the worker and print its output. A longer run keeps
        /// going in the background: the command then prints status running. Do not
        /// start another worker because of that
        #[arg(long)]
        wait: bool,
        /// Start this worker although one of yours is already running. Only for a
        /// request that asked for several workers
        #[arg(long)]
        another: bool,
    },
    /// List workers (status, tokens, cost); a running worker past its deadline shows failed
    List {
        /// Only workers this employee started
        #[arg(long)]
        mine: bool,
    },
    /// Get one worker, including its output
    Get {
        /// Worker UUID
        id: String,
    },
    /// Cancel a running worker
    Cancel {
        /// Worker UUID
        id: String,
    },
    /// Internal: supervise a started worker in the background
    #[command(hide = true)]
    Supervise {
        /// Path to the worker spec file
        #[arg(long)]
        spec: String,
    },
}

#[derive(Subcommand)]
pub enum LessonsCmd {
    /// Propose a structured lesson with explicit evidence references
    Create {
        /// Employee public key in 64-character hex
        #[arg(long)]
        employee: String,
        /// LessonSnapshot JSON or a path to JSON; use - to read stdin
        #[arg(long)]
        record: String,
    },
    /// List current lesson heads, optionally for one employee
    List {
        /// Employee public key in 64-character hex
        #[arg(long)]
        employee: Option<String>,
        /// Maximum number of records to return, at most 10000
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Get one current lesson head
    Get {
        /// Lesson UUID
        #[arg(long)]
        lesson: String,
    },
    /// Edit a lesson and return it to candidate state
    Update {
        /// Lesson UUID
        #[arg(long)]
        lesson: String,
        /// Replacement LessonSnapshot JSON or a path to JSON; use - to stdin
        #[arg(long)]
        record: String,
    },
    /// Approve a candidate lesson with explicit confidence
    Approve {
        /// Lesson UUID
        #[arg(long)]
        lesson: String,
        /// Explicit confidence: low, moderate, or high
        #[arg(long, value_enum)]
        confidence: LessonConfidenceArg,
    },
    /// Deprecate a lesson from current guidance
    Deprecate {
        /// Lesson UUID
        #[arg(long)]
        lesson: String,
    },
    /// Restore a deprecated lesson as a candidate
    Restore {
        /// Lesson UUID
        #[arg(long)]
        lesson: String,
    },
}

#[derive(Subcommand)]
pub enum CofounderCmd {
    /// Print the co-founder settings, or the defaults when none are saved
    Get,
    /// Change the co-founder settings (owner or admin only)
    Set {
        /// Turn co-founder mode on or off: true or false
        #[arg(long, action = clap::ArgAction::Set, required = true)]
        enabled: bool,
        /// How to weigh price against quality: cheapest-first or best-option
        #[arg(long, value_enum)]
        money: Option<MoneyArg>,
        /// Ask before every hire: true or false
        #[arg(long, action = clap::ArgAction::Set)]
        approve_every_hire: Option<bool>,
        /// Ask before any playbook changes: true or false
        #[arg(long, action = clap::ArgAction::Set)]
        approve_playbook_changes: Option<bool>,
        /// Ask before every Discovery campaign: true or false
        #[arg(long, action = clap::ArgAction::Set)]
        approve_every_discovery_campaign: Option<bool>,
    },
}

#[derive(Subcommand)]
pub enum BriefCmd {
    /// Print the business brief and any proposal waiting for the owner
    Get,
    /// Offer a brief (or a revision) for the owner to confirm; changes nothing until then
    Propose(BriefFields),
    /// Confirm the proposed brief (owner or admin only)
    Confirm,
    /// Replace the confirmed brief with new text (owner or admin only)
    Edit(BriefFields),
    /// Drop the proposed brief (owner or admin only)
    Discard,
}

/// The words of a business brief.
#[derive(clap::Args)]
pub struct BriefFields {
    /// What the company sells
    #[arg(long)]
    pub what_you_sell: String,
    /// Who buys it
    #[arg(long)]
    pub who_buys: String,
    /// How the company talks to customers
    #[arg(long)]
    pub how_you_talk: String,
    /// Prices; leave out when none were found
    #[arg(long)]
    pub prices: Option<String>,
    /// Where this was read (repeat the flag, at most 8)
    #[arg(long = "source")]
    pub sources: Vec<String>,
}

#[derive(Subcommand)]
pub enum OnboardingCmd {
    /// Print where onboarding stands: steps, the open question, the proposed map
    Get,
    /// Start onboarding, or resume it without losing progress
    Start {
        /// The agent that leads co-founder work; required when an owner or admin starts it
        #[arg(long)]
        lead: Option<String>,
    },
    /// Ask the owner ONE question (only while none is open)
    Ask {
        /// Which step this question belongs to
        #[arg(long, value_enum)]
        step: OnboardingStepArg,
        /// The question, at most 200 characters
        #[arg(long)]
        text: String,
        /// For the accounts step: a short slug such as pinterest
        #[arg(long)]
        account_id: Option<String>,
        /// For the accounts step: the name shown to the owner
        #[arg(long)]
        account_label: Option<String>,
        /// For the accounts step: the https login page to open in the browser
        #[arg(long)]
        account_url: Option<String>,
    },
    /// Take the open question back
    Withdraw,
    /// Propose the company map: one placement per function (scout, empty or agent:<public key>)
    ProposeMap {
        /// The function to fill first
        #[arg(long, value_parser = commands::functions::parse_function)]
        first: buzz_core::company_functions::CompanyFunction,
        /// Sales: scout, empty or agent:<public key>
        #[arg(long, value_parser = commands::initiative::parse_placement)]
        sales: PlacementSpec,
        /// Operations: scout, empty or agent:<public key>
        #[arg(long, value_parser = commands::initiative::parse_placement)]
        operations: PlacementSpec,
        /// Customer Success: scout, empty or agent:<public key>
        #[arg(long, value_parser = commands::initiative::parse_placement)]
        customer_success: PlacementSpec,
        /// Finance: scout, empty or agent:<public key>
        #[arg(long, value_parser = commands::initiative::parse_placement)]
        finance: PlacementSpec,
        /// Brand: scout, empty or agent:<public key>
        #[arg(long, value_parser = commands::initiative::parse_placement)]
        brand: PlacementSpec,
    },
    /// Answer the open question (owner or admin only); money and approvals name the SAVED settings
    Answer {
        /// The step of the open question
        #[arg(long, value_enum)]
        step: OnboardingStepArg,
        /// Skip the question
        #[arg(long)]
        skipped: bool,
        /// Money step: must equal the saved setting (defaults to it)
        #[arg(long, value_enum)]
        money: Option<MoneyArg>,
        /// Approvals step: must equal the saved switch (defaults to it)
        #[arg(long, action = clap::ArgAction::Set)]
        approve_every_hire: Option<bool>,
        /// Approvals step: must equal the saved switch (defaults to it)
        #[arg(long, action = clap::ArgAction::Set)]
        approve_playbook_changes: Option<bool>,
        /// Approvals step: must equal the saved switch (defaults to it)
        #[arg(long, action = clap::ArgAction::Set)]
        approve_every_discovery_campaign: Option<bool>,
    },
    /// Approve the proposed company map (owner or admin only)
    ApproveMap,
    /// Turn the proposed company map down (owner or admin only)
    RejectMap,
    /// Finish onboarding once the brief, money, approvals and map are settled
    Complete,
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum OnboardingStepArg {
    Brief,
    Money,
    Approvals,
    Accounts,
}

/// How one function is covered in a proposed map.
#[derive(Clone, Debug)]
pub struct PlacementSpec {
    pub placement: buzz_core::company_onboarding::MapPlacement,
    pub lead_pubkey: Option<String>,
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum MoneyArg {
    #[value(name = "cheapest-first")]
    CheapestFirst,
    #[value(name = "best-option")]
    BestOption,
}

#[derive(Subcommand)]
pub enum FunctionsCmd {
    /// List all five functions in order; a function with no lead shows as empty
    List,
    /// Get one function: sales, operations, customer_success, finance or brand
    Get {
        /// Function id
        #[arg(value_parser = commands::functions::parse_function)]
        function: buzz_core::company_functions::CompanyFunction,
    },
    /// Put a member or agent in charge of a function (owner or admin only)
    Assign {
        /// Function id
        #[arg(value_parser = commands::functions::parse_function)]
        function: buzz_core::company_functions::CompanyFunction,
        /// Lead public key in hex
        #[arg(long)]
        lead: String,
    },
    /// Let Scout cover a function (owner or admin only)
    Cover {
        /// Function id
        #[arg(value_parser = commands::functions::parse_function)]
        function: buzz_core::company_functions::CompanyFunction,
    },
    /// Empty a function slot (owner or admin only)
    Clear {
        /// Function id
        #[arg(value_parser = commands::functions::parse_function)]
        function: buzz_core::company_functions::CompanyFunction,
    },
    /// Record which function slot an open hire proposal is for; completing the
    /// hire puts the new employee in that slot
    HireSlot {
        /// Hire UUID from the hire proposal
        hire_id: String,
        /// Function id
        #[arg(value_parser = commands::functions::parse_function)]
        function: buzz_core::company_functions::CompanyFunction,
    },
}

#[derive(Subcommand)]
pub enum AccessCmd {
    /// List every tool and account agents can use; revoked entries show as revoked
    List,
    /// Add an access entry (owner or admin only). Agents get new access only
    /// through `access gap propose`
    Grant {
        /// Access id: a-z, 0-9 and dashes; whatsapp, discovery and credits use their own id
        #[arg(long)]
        id: String,
        /// Name shown to people
        #[arg(long)]
        name: String,
        /// whatsapp, discovery, credits, browser-login, connected-account, calendar, esign, payment-link or other
        #[arg(long)]
        category: String,
        /// What it is used for
        #[arg(long)]
        used_for: String,
        /// What it costs, in plain words
        #[arg(long)]
        cost: String,
        /// Agent public key that uses it (repeat for more; none means every agent)
        #[arg(long = "agent")]
        agents: Vec<String>,
    },
    /// Revoke an access entry; it takes effect at once (owner or admin only)
    Revoke {
        /// Access id
        id: String,
        /// Why it was revoked
        #[arg(long)]
        reason: Option<String>,
    },
    /// Record a capability gap and follow it to a finished setup
    #[command(subcommand)]
    Gap(GapCmd),
}

#[derive(Subcommand)]
pub enum GapCmd {
    /// Record a capability gap: the options, the cheapest that works, the cost and the one human step
    Propose {
        /// CapabilityGap JSON, or '-' for stdin
        #[arg(long)]
        gap: String,
    },
    /// List capability gaps, newest first
    List,
    /// Show one capability gap
    Show {
        /// Gap UUID
        gap_id: String,
    },
    /// Approve the stated cost (owner or admin only)
    Approve {
        /// Gap UUID
        gap_id: String,
    },
    /// Decline the gap (owner or admin only)
    Decline {
        /// Gap UUID
        gap_id: String,
        /// Why
        #[arg(long)]
        reason: Option<String>,
    },
    /// Mark the human step done (owner or admin only)
    Done {
        /// Gap UUID
        gap_id: String,
    },
    /// Finish the setup after the owner said done; creates the access entry
    Complete {
        /// Gap UUID
        gap_id: String,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum PlanStatusArg {
    Proposed,
    Approved,
    Completed,
    Rejected,
    Cancelled,
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum PlanStepStatusArg {
    #[value(name = "in_progress", alias = "in-progress")]
    InProgress,
    Done,
    Skipped,
    Failed,
}

#[derive(Subcommand)]
pub enum PlansCmd {
    /// Propose a plan for the owner to approve, edit or reject. The plan is JSON
    /// (title, summary, currency, steps with owner, cost, timing and approval
    /// points). Only works while co-founder mode is on. Prints the new planId
    Propose {
        /// Path to the plan JSON file; use - to read stdin
        #[arg(long)]
        file: String,
    },
    /// List plans, newest first, with each step's status
    List {
        /// Only plans in this status
        #[arg(long, value_enum)]
        status: Option<PlanStatusArg>,
    },
    /// Show one plan in full, including its approval record
    Show {
        /// Plan UUID
        plan_id: String,
    },
    /// Replace the content of a plan that is still proposed (the proposer, the owner or an admin)
    Revise {
        /// Plan UUID
        plan_id: String,
        /// Path to the plan JSON file; use - to read stdin
        #[arg(long)]
        file: String,
    },
    /// Move a step of an approved plan along. A step with an approval point
    /// cannot start until the owner approved it
    Step {
        /// Plan UUID
        plan_id: String,
        /// Step id
        step_id: String,
        /// New status: in_progress, done, skipped or failed
        #[arg(long, value_enum)]
        status: PlanStepStatusArg,
        /// Note; required when the step failed
        #[arg(long)]
        note: Option<String>,
    },
    /// Ask the owner to approve a step's approval point
    RequestApproval {
        /// Plan UUID
        plan_id: String,
        /// Step id
        step_id: String,
        /// Note for the owner
        #[arg(long)]
        note: Option<String>,
    },
    /// Approve a plan (owner or admin only; agents are refused)
    Approve {
        /// Plan UUID
        plan_id: String,
        /// Revision being approved; defaults to the current one
        #[arg(long)]
        revision: Option<u32>,
        /// Note kept in the approval record
        #[arg(long)]
        note: Option<String>,
    },
    /// Reject a proposed plan (owner or admin only)
    Reject {
        /// Plan UUID
        plan_id: String,
        /// Revision being rejected; defaults to the current one
        #[arg(long)]
        revision: Option<u32>,
        /// Reason kept in the approval record
        #[arg(long)]
        note: Option<String>,
    },
    /// Stop a plan (the proposer, the owner or an admin)
    Cancel {
        /// Plan UUID
        plan_id: String,
        /// Reason
        #[arg(long)]
        note: Option<String>,
    },
    /// Approve a step's approval point (owner or admin only)
    ApproveStep {
        /// Plan UUID
        plan_id: String,
        /// Step id
        step_id: String,
        /// Note kept in the approval record
        #[arg(long)]
        note: Option<String>,
    },
    /// Reject a step's approval point; the step is skipped (owner or admin only)
    RejectStep {
        /// Plan UUID
        plan_id: String,
        /// Step id
        step_id: String,
        /// Reason kept in the approval record
        #[arg(long)]
        note: Option<String>,
    },
    /// Print the approval record: who approved or rejected what, and when
    Approvals {
        /// Only this plan
        #[arg(long)]
        plan: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum CustomersCmd {
    /// List customer records, most recently active first. The relay builds each
    /// from the company's own records; nobody writes a number or a timeline line
    List {
        /// Only this stage: lead or client
        #[arg(long)]
        stage: Option<String>,
    },
    /// Show one customer record: timeline, money, chats, project, milestones and files.
    /// The party id is the one the prospect and the client share
    Show {
        /// Party UUID
        party_id: String,
        /// Read the last stored record instead of asking the relay to recompute it
        #[arg(long)]
        no_refresh: bool,
    },
    /// Record that a lead is a client (owner, admin or the Sales lead; others are refused).
    /// Converting keeps every timeline entry; converting twice changes nothing
    Convert {
        /// Party UUID
        party_id: String,
        /// Note kept with the conversion
        #[arg(long)]
        note: Option<String>,
    },
    /// Record a milestone: a call booked, an agreement signed or anything else
    Milestone {
        /// Party UUID
        party_id: String,
        /// call_booked, agreement_signed or other
        #[arg(long)]
        kind: String,
        /// When it happened: Unix seconds or RFC 3339, for example 2026-10-29T10:00:00+02:00
        #[arg(long)]
        at: String,
        /// The line shown on the timeline; required for kind other, refused otherwise
        #[arg(long)]
        title: Option<String>,
        /// A note, for example the call time or who signed
        #[arg(long)]
        note: Option<String>,
        /// A Blossom file reference, for example the signed agreement
        #[arg(long)]
        file: Option<String>,
    },
    /// Copy an email you read in Gmail in the built-in browser onto the record.
    /// Give a short summary, never the whole email (4 KB at most)
    AttachEmail {
        /// Party UUID
        party_id: String,
        /// Sender
        #[arg(long)]
        from: String,
        /// Subject
        #[arg(long)]
        subject: String,
        /// When the email was sent: Unix seconds or RFC 3339
        #[arg(long)]
        date: String,
        /// A short summary of the email
        #[arg(long)]
        summary: String,
        /// A Blossom reference of an attachment of the email; repeat for up to 5
        #[arg(long = "file")]
        files: Vec<String>,
    },
    /// Attach a file stored in Blossom to the record
    AttachFile {
        /// Party UUID
        party_id: String,
        /// What the file is, for example "Agreement, signed"
        #[arg(long)]
        label: String,
        /// The Blossom file reference
        #[arg(long)]
        file: String,
    },
    /// Remove an email or file from the record (whoever added it, the owner or an admin)
    RemoveAttachment {
        /// Party UUID
        party_id: String,
        /// Attachment id from `customers show`
        attachment_id: String,
    },
}

#[derive(Subcommand)]
pub enum NumbersCmd {
    /// Print the scorecard of every function: what moved this week against the week before.
    /// The relay counts the company's own records; nobody writes a number
    Scorecard {
        /// Only this function: sales, operations, customer_success, finance or brand
        #[arg(long)]
        function: Option<String>,
        /// Read the last stored scorecard instead of asking the relay to recompute it
        #[arg(long)]
        no_refresh: bool,
    },
    /// Goals of a function: Scout proposes, the owner approves
    #[command(subcommand)]
    Goals(NumbersGoalsCmd),
    /// The Friday weekly review: the relay's numbers, Scout's words and the owner's decisions
    #[command(subcommand)]
    Review(NumbersReviewCmd),
}

#[derive(Subcommand)]
pub enum NumbersGoalsCmd {
    /// List goals, newest first
    List {
        /// Only goals in this status: proposed, approved, rejected or retired
        #[arg(long)]
        status: Option<String>,
        /// Only this function
        #[arg(long)]
        function: Option<String>,
    },
    /// Propose a goal for a function. A goal measures a number of its own function,
    /// for example sales/won or finance/cash_in. Only works while co-founder mode is on
    Propose {
        /// Function: sales, operations, customer_success, finance or brand
        #[arg(long)]
        function: String,
        /// Number: leads_found, contacted, replied, quotes, won, workers_started, workers_done,
        /// workers_failed, plans_approved, active_clients, cash_in, invoiced, owed, worker_cost
        /// or cost_per_win
        #[arg(long)]
        metric: String,
        /// Where the number should get to (money in cents)
        #[arg(long)]
        target: i64,
        /// Over which period: week (the latest seven days) or month (the month so far)
        #[arg(long)]
        period: String,
        /// What the owner reads, for example "5 new clients a month"
        #[arg(long)]
        title: String,
        /// Why you propose it
        #[arg(long)]
        reason: Option<String>,
    },
    /// Edit a proposed goal (owner or admin only; co-founder mode must be on)
    Edit {
        /// Goal UUID
        goal_id: String,
        /// New goal title
        #[arg(long)]
        title: String,
        /// Number measured by the goal
        #[arg(long)]
        metric: String,
        /// New target (money in minor units)
        #[arg(long)]
        target: i64,
        /// New period: week or month
        #[arg(long)]
        period: String,
        /// Updated reason for the proposal
        #[arg(long)]
        reason: Option<String>,
    },
    /// Approve a proposed goal (owner or admin only; agents are refused)
    Approve {
        /// Goal UUID
        goal_id: String,
        /// Note kept with the decision
        #[arg(long)]
        note: Option<String>,
    },
    /// Reject a proposed goal (owner or admin only)
    Reject {
        /// Goal UUID
        goal_id: String,
        /// Reason kept with the decision
        #[arg(long)]
        note: Option<String>,
    },
    /// Stop a goal (its proposer, the owner or an admin)
    Retire {
        /// Goal UUID
        goal_id: String,
        /// Reason
        #[arg(long)]
        note: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum NumbersReviewCmd {
    /// List weekly reviews, newest first
    List,
    /// Show one review in full: the week's numbers, wins, misses and decisions.
    /// Prints the latest when no Friday is given
    Show {
        /// The Friday, YYYY-MM-DD
        date: Option<String>,
    },
    /// Write the wins, misses and decisions of a review. The file is JSON with
    /// `wins`, `misses` (up to 5 lines each) and `decisions` (up to 5, each with
    /// decisionId, title, detail and function). The numbers are the relay's and never change
    Write {
        /// The Friday, YYYY-MM-DD
        date: String,
        /// Path to the review JSON file; use - to read stdin
        #[arg(long)]
        file: String,
    },
    /// Answer one decision of a review (owner or admin only; agents are refused)
    Decide {
        /// The Friday, YYYY-MM-DD
        date: String,
        /// Decision id
        decision_id: String,
        /// Answer: approved, declined or deferred
        #[arg(long)]
        choice: String,
        /// Note kept with the answer
        #[arg(long)]
        note: Option<String>,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum PlaybookStatusArg {
    Proposed,
    Active,
    Archived,
    Rejected,
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum JobStatusArg {
    Running,
    Completed,
    Cancelled,
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum JobStepStatusArg {
    #[value(name = "in_progress", alias = "in-progress")]
    InProgress,
    Done,
    Blocked,
    Skipped,
}

#[derive(Subcommand)]
pub enum PlaybooksCmd {
    /// Propose a playbook for the owner to approve. The playbook is JSON (title,
    /// summary, function, ordered steps with owner, inputs, outputs, tools and an
    /// optional approval point). With --playbook it proposes a change to an
    /// approved playbook instead, and --summary says what the change does. Only
    /// works while co-founder mode is on. A new playbook prints its playbookId
    Propose {
        /// Path to the playbook JSON file; use - to read stdin
        #[arg(long)]
        file: String,
        /// Propose a change to this approved playbook (UUID) instead of a new one
        #[arg(long)]
        playbook: Option<String>,
        /// One line saying what the change does; required with --playbook
        #[arg(long)]
        summary: Option<String>,
    },
    /// List playbooks, newest first, with their version and whether a change waits
    List {
        /// Only playbooks in this status
        #[arg(long, value_enum)]
        status: Option<PlaybookStatusArg>,
    },
    /// Show one playbook in full: approved version, waiting change, decision record and its jobs
    Show {
        /// Playbook UUID
        playbook_id: String,
    },
    /// Replace the content of the waiting proposal (the proposer, the owner or an admin)
    Revise {
        /// Playbook UUID
        playbook_id: String,
        /// Path to the playbook JSON file; use - to read stdin
        #[arg(long)]
        file: String,
        /// One line saying what the change does
        #[arg(long)]
        summary: Option<String>,
    },
    /// Take back the waiting proposal (the proposer, the owner or an admin)
    Withdraw {
        /// Playbook UUID
        playbook_id: String,
        /// Reason
        #[arg(long)]
        note: Option<String>,
    },
    /// Approve the waiting proposal; it becomes the next version (owner or admin only; agents are refused)
    Approve {
        /// Playbook UUID
        playbook_id: String,
        /// Proposal revision being approved; defaults to the waiting one
        #[arg(long)]
        revision: Option<u32>,
        /// Note kept in the decision record
        #[arg(long)]
        note: Option<String>,
    },
    /// Reject the waiting proposal (owner or admin only)
    Reject {
        /// Playbook UUID
        playbook_id: String,
        /// Proposal revision being rejected; defaults to the waiting one
        #[arg(long)]
        revision: Option<u32>,
        /// Reason kept in the decision record
        #[arg(long)]
        note: Option<String>,
    },
    /// Write the next version directly (owner or admin only)
    Edit {
        /// Playbook UUID
        playbook_id: String,
        /// Path to the playbook JSON file; use - to read stdin
        #[arg(long)]
        file: String,
        /// One line saying what changed
        #[arg(long)]
        summary: Option<String>,
    },
    /// Retire a playbook; running jobs finish, no new jobs start (owner or admin only)
    Archive {
        /// Playbook UUID
        playbook_id: String,
        /// Reason
        #[arg(long)]
        note: Option<String>,
    },
    /// Print the decision record: who approved what, and when, on playbooks and job steps
    Approvals {
        /// Only this playbook
        #[arg(long)]
        playbook: Option<String>,
    },
    /// Start a running copy of an approved playbook for one client job. Prints its jobId
    Start {
        /// Playbook UUID
        playbook_id: String,
        /// The job, for example the client's name
        #[arg(long)]
        title: String,
        /// The version you expect; refused when the playbook moved on
        #[arg(long)]
        version: Option<u32>,
    },
    /// List running copies with their current step, newest first
    Jobs {
        /// Only jobs of this playbook
        #[arg(long)]
        playbook: Option<String>,
        /// Only jobs in this status
        #[arg(long, value_enum)]
        status: Option<JobStatusArg>,
    },
    /// Show one running copy in full, including its approvals and hand-offs
    Job {
        /// Job UUID
        job_id: String,
    },
    /// Move the current step of a job along. A step with an approval point
    /// cannot start until the owner approved it
    Step {
        /// Job UUID
        job_id: String,
        /// Step id
        step_id: String,
        /// New status: in_progress, done, blocked or skipped
        #[arg(long, value_enum)]
        status: JobStepStatusArg,
        /// Note; required when the step is blocked
        #[arg(long)]
        note: Option<String>,
        /// Short progress line, for example "Round 1 of 2"
        #[arg(long)]
        progress: Option<String>,
    },
    /// Ask the owner to approve the current step's approval point
    RequestApproval {
        /// Job UUID
        job_id: String,
        /// Step id
        step_id: String,
        /// Note for the owner
        #[arg(long)]
        note: Option<String>,
    },
    /// Approve a step's approval point (owner or admin only; agents are refused)
    ApproveStep {
        /// Job UUID
        job_id: String,
        /// Step id
        step_id: String,
        /// Note kept in the approval record
        #[arg(long)]
        note: Option<String>,
    },
    /// Reject a step's approval point; the step is skipped (owner or admin only)
    RejectStep {
        /// Job UUID
        job_id: String,
        /// Step id
        step_id: String,
        /// Reason kept in the approval record
        #[arg(long)]
        note: Option<String>,
    },
    /// Hand a step to another function, agent, worker type or the founder
    HandOff {
        /// Job UUID
        job_id: String,
        /// Step id
        step_id: String,
        /// Hand it to a function: sales, operations, customer_success, finance or brand
        #[arg(long, value_parser = commands::functions::parse_function)]
        function: Option<buzz_core::company_functions::CompanyFunction>,
        /// Hand it to a named employee (public key in hex)
        #[arg(long)]
        agent: Option<String>,
        /// Hand it to a worker type, for example research
        #[arg(long)]
        worker: Option<String>,
        /// Hand it to the founder
        #[arg(long)]
        founder: bool,
        /// Why
        #[arg(long)]
        note: Option<String>,
    },
    /// Stop a job (whoever started it, the owner or an admin)
    Cancel {
        /// Job UUID
        job_id: String,
        /// Reason
        #[arg(long)]
        note: Option<String>,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum LessonConfidenceArg {
    #[value(name = "low")]
    Low,
    #[value(name = "moderate")]
    Moderate,
    #[value(name = "high")]
    High,
}

#[derive(Subcommand)]
pub enum SpendCmd {
    /// Read and update employee AI allowances
    #[command(subcommand)]
    Allowance(SpendAllowanceCmd),
    /// Read and record AI spend evidence
    #[command(subcommand)]
    Records(SpendRecordsCmd),
}

#[derive(Subcommand)]
pub enum SpendAllowanceCmd {
    /// List current relay-signed employee allowance heads
    List,
    /// Submit a typed EmployeeAllowanceAction JSON object or path; use - for stdin
    Set {
        #[arg(long)]
        action: String,
    },
}

#[derive(Subcommand)]
pub enum SpendRecordsCmd {
    /// List current relay-signed AI spend record heads
    List,
    /// Submit a typed AiSpendRecordAction JSON object or path; use - for stdin
    Set {
        #[arg(long)]
        action: String,
    },
}

#[derive(Subcommand)]
pub enum SecretsCmd {
    /// List secret binding names and statuses
    List {
        /// Maximum number of results to return
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Create a pending binding from metadata JSON or stdin; no value is accepted
    Bind {
        /// SecretBindingSpec JSON or '-' to read stdin
        #[arg(long)]
        record: String,
    },
    /// Revoke a binding by its UUID
    Revoke {
        /// Secret binding UUID
        #[arg(long)]
        binding_id: String,
    },
}

#[derive(Subcommand)]
pub enum WorkCmd {
    /// Create a company work item in a conversation channel
    Create {
        /// Channel UUID where the commitment lives
        #[arg(long)]
        channel: String,
        /// CompanyWorkItemInput JSON or a path to JSON; use - to read stdin
        #[arg(long)]
        record: String,
    },
    /// Update the editable fields of a company work item
    Update {
        /// Work-item UUID
        #[arg(long)]
        work: String,
        /// CompanyWorkItemInput JSON or a path to JSON; use - to read stdin
        #[arg(long)]
        record: String,
    },
    /// Change status to active, paused, blocked, or done_unverified
    Status {
        /// Work-item UUID
        #[arg(long)]
        work: String,
        /// Target status
        #[arg(long)]
        status: String,
        /// Why the status changed
        #[arg(long)]
        reason: String,
    },
    /// Verify submitted work with a verdict and evidence
    Verify {
        /// Work-item UUID
        #[arg(long)]
        work: String,
        /// One of: pass, revision_requested
        #[arg(long)]
        verdict: String,
        /// Why the reviewer chose this verdict
        #[arg(long)]
        reason: String,
        /// Evidence checked by the reviewer
        #[arg(long)]
        evidence: String,
    },
    /// Archive a company work item
    Archive {
        /// Work-item UUID
        #[arg(long)]
        work: String,
    },
    /// Restore an archived company work item
    Restore {
        /// Work-item UUID
        #[arg(long)]
        work: String,
    },
    /// List current company work heads
    List {
        /// Restrict results to one conversation channel
        #[arg(long)]
        channel: Option<String>,
        /// Maximum current work heads to return, at most 10000
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Get one current company work head
    Get {
        /// Work-item UUID
        #[arg(long)]
        work: String,
    },
    /// Set a company work due date using an RFC 3339 UTC timestamp
    DueDate {
        /// Work-item UUID
        #[arg(long)]
        work: String,
        /// Due date ending in Z
        #[arg(long)]
        date: String,
    },
    /// Clear a company work due date
    ClearDueDate {
        /// Work-item UUID
        #[arg(long)]
        work: String,
    },
    /// Propose a persisted commitment suggestion from a source message
    Suggest {
        /// Source conversation channel UUID
        #[arg(long)]
        channel: String,
        /// Stable suggestion UUID
        #[arg(long)]
        suggestion: String,
        /// CompanyWorkSuggestionInput JSON or a path to JSON; use - to read stdin
        #[arg(long)]
        record: String,
    },
    /// Accept a persisted suggestion and create the named work item
    AcceptSuggestion {
        /// Suggestion UUID
        #[arg(long)]
        suggestion: String,
        /// New work-item UUID
        #[arg(long)]
        work: String,
    },
    /// Dismiss a persisted commitment suggestion
    DismissSuggestion {
        /// Suggestion UUID
        #[arg(long)]
        suggestion: String,
    },
    /// Explicitly expire a persisted suggestion after its saved expiry
    ExpireSuggestion {
        /// Suggestion UUID
        #[arg(long)]
        suggestion: String,
    },
    /// Enable or update watchdog settings from an explicit config JSON value
    Watchdog {
        /// Work-item UUID
        #[arg(long)]
        work: String,
        /// CompanyWorkWatchdogConfig JSON or a path to JSON; use - to read stdin
        #[arg(long)]
        record: String,
    },
    /// Turn off saved watchdog settings for a work item
    WatchdogOff {
        /// Work-item UUID
        #[arg(long)]
        work: String,
    },
}

/// Commands for relay-backed Software Factory run records.
#[derive(Subcommand)]
pub enum FactoryCmd {
    /// List current Factory run records
    List,
    /// Read one Factory run record
    Get {
        /// Native Factory run UUID
        #[arg(long)]
        run: String,
    },
    /// Read and update preview metadata
    #[command(subcommand)]
    Preview(FactoryPreviewCmd),
    /// Link and update metadata for an existing pull request
    #[command(subcommand)]
    PullRequest(FactoryPullRequestCmd),
}

/// Preview metadata operations. These commands do not start a process.
#[derive(Subcommand)]
pub enum FactoryPreviewCmd {
    /// Save the command and local address for a future preview runtime
    Configure {
        /// Native Factory run UUID
        #[arg(long)]
        run: String,
        /// Development command to save, such as a project-specific script
        #[arg(long)]
        command: String,
        /// Actual local address the future preview runtime will bind
        #[arg(long)]
        url: String,
        /// Run owner pubkey when an administrator creates the first record
        #[arg(long)]
        owner_pubkey: Option<String>,
    },
    /// Record a preview state emitted by an external preview runtime
    Report {
        /// Native Factory run UUID
        #[arg(long)]
        run: String,
        /// FactoryPreviewState JSON, a JSON file path, or - for stdin
        #[arg(long)]
        record: String,
    },
}

/// Pull request metadata operations.
#[derive(Subcommand)]
pub enum FactoryPullRequestCmd {
    /// Link an existing pull request by supplying its metadata record
    Link {
        /// Native Factory run UUID
        #[arg(long)]
        run: String,
        /// FactoryPullRequest JSON, a JSON file path, or - for stdin
        #[arg(long)]
        record: String,
        /// Run owner pubkey when an administrator creates the first record
        #[arg(long)]
        owner_pubkey: Option<String>,
    },
    /// Refresh metadata for an already linked pull request
    Update {
        /// Native Factory run UUID
        #[arg(long)]
        run: String,
        /// FactoryPullRequest JSON, a JSON file path, or - for stdin
        #[arg(long)]
        record: String,
    },
    /// Remove the pull request link from a Factory run record
    Unlink {
        /// Native Factory run UUID
        #[arg(long)]
        run: String,
    },
}

#[derive(Subcommand)]
pub enum MoneyCmd {
    /// List and transition client invoices
    #[command(subcommand)]
    Invoices(MoneyInvoicesCmd),
    /// Record evidence for a payment already received outside Signal Story
    #[command(subcommand)]
    Payments(MoneyPaymentsCmd),
    /// Record a credit note, external refund, or write-off
    #[command(subcommand)]
    Adjustments(MoneyAdjustmentsCmd),
    /// Draft, review, or approve a follow-up intent without sending it
    #[command(subcommand)]
    FollowUps(MoneyFollowUpsCmd),
}

#[derive(Subcommand)]
pub enum MoneyInvoicesCmd {
    /// List invoice heads in one authorized client channel
    List {
        /// Client channel UUID
        #[arg(long)]
        channel: String,
    },
    /// Show an invoice and its recorded versions, payments, and adjustments
    Show {
        /// Client channel UUID
        #[arg(long)]
        channel: String,
        /// Invoice UUID
        #[arg(long)]
        invoice: String,
    },
    /// Issue the current draft invoice
    Issue {
        /// Client channel UUID
        #[arg(long)]
        channel: String,
        /// Invoice UUID
        #[arg(long)]
        invoice: String,
    },
    /// Void a draft or unpaid issued invoice with a reason
    Void {
        /// Client channel UUID
        #[arg(long)]
        channel: String,
        /// Invoice UUID
        #[arg(long)]
        invoice: String,
        /// Required reason for voiding
        #[arg(long)]
        reason: String,
    },
}

#[derive(Subcommand)]
pub enum MoneyPaymentsCmd {
    /// Record evidence for a payment already received outside Signal Story
    Record {
        /// Client channel UUID
        #[arg(long)]
        channel: String,
        /// Invoice UUID
        #[arg(long)]
        invoice: String,
        /// Positive integer amount in minor currency units
        #[arg(long)]
        amount_minor: i64,
        /// Evidence source, such as manual or a named provider
        #[arg(long, default_value = "manual")]
        provider: String,
        /// Provider transaction reference, required for named providers
        #[arg(long)]
        provider_reference: Option<String>,
        /// Payment currency, defaults to the invoice currency
        #[arg(long)]
        currency: Option<String>,
        /// Unix seconds when payment was received, defaults to now
        #[arg(long)]
        occurred_at: Option<i64>,
        /// Non-secret evidence reference
        #[arg(long)]
        evidence_ref: String,
    },
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum MoneyAdjustmentArg {
    #[value(name = "credit-note")]
    CreditNote,
    Refund,
    #[value(name = "write-off")]
    WriteOff,
}

impl MoneyAdjustmentArg {
    pub(crate) fn to_wire(self) -> buzz_core::business_records::MoneyAdjustmentType {
        match self {
            Self::CreditNote => buzz_core::business_records::MoneyAdjustmentType::CreditNote,
            Self::Refund => buzz_core::business_records::MoneyAdjustmentType::Refund,
            Self::WriteOff => buzz_core::business_records::MoneyAdjustmentType::WriteOff,
        }
    }
}

#[derive(Subcommand)]
pub enum MoneyAdjustmentsCmd {
    /// Record evidence for an adjustment already agreed or made outside Signal Story
    Create {
        /// Client channel UUID
        #[arg(long)]
        channel: String,
        /// Invoice UUID
        #[arg(long)]
        invoice: String,
        /// Adjustment kind
        #[arg(long, value_enum)]
        adjustment_type: MoneyAdjustmentArg,
        /// Positive integer amount in minor currency units
        #[arg(long)]
        amount_minor: i64,
        /// Date the adjustment took effect in Unix seconds, defaults to now
        #[arg(long)]
        occurred_at: Option<i64>,
        /// Required explanation
        #[arg(long)]
        reason: String,
        /// Non-secret evidence reference
        #[arg(long)]
        evidence_ref: String,
    },
}

#[derive(Subcommand)]
pub enum MoneyFollowUpsCmd {
    /// Draft a follow-up intent for an overdue invoice
    Draft {
        /// Client channel UUID
        #[arg(long)]
        channel: String,
        /// Invoice UUID
        #[arg(long)]
        invoice: String,
        /// Follow-up text to review, not send
        #[arg(long)]
        content: String,
        /// Intended follow-up time in Unix seconds
        #[arg(long)]
        due_at: Option<i64>,
        /// Follow-up UUID; generated when omitted
        #[arg(long)]
        follow_up: Option<String>,
    },
    /// Move a follow-up draft into review
    Review {
        /// Client channel UUID
        #[arg(long)]
        channel: String,
        /// Invoice UUID
        #[arg(long)]
        invoice: String,
        /// Follow-up UUID
        #[arg(long)]
        follow_up: String,
    },
    /// Approve follow-up intent without sending email or a reminder
    Approve {
        /// Client channel UUID
        #[arg(long)]
        channel: String,
        /// Invoice UUID
        #[arg(long)]
        invoice: String,
        /// Follow-up UUID
        #[arg(long)]
        follow_up: String,
    },
}

#[derive(Subcommand)]
pub enum PermissionsCmd {
    /// List current relay-signed standing permission heads
    List {
        /// Filter to one managed agent public key
        #[arg(long)]
        agent: Option<String>,
    },
    /// Grant a standing permission from a ToolPermissionRecord JSON object
    Grant {
        /// ToolPermissionRecord JSON or a path to JSON; use - to read stdin
        #[arg(long)]
        record: String,
    },
    /// Revoke an open permission at its exact current head
    Revoke {
        /// Permission UUID
        #[arg(long)]
        permission: String,
        /// Current kind 30645 event ID
        #[arg(long)]
        expected_head_event_id: String,
        /// Reason for revoking, or '-' to read from stdin
        #[arg(long)]
        reason: String,
    },
}

#[derive(Subcommand)]
pub enum FeedCmd {
    /// Get recent activity feed entries
    Get {
        /// Unix timestamp — return entries after this time
        #[arg(long)]
        since: Option<i64>,
        /// Maximum number of results to return
        #[arg(long)]
        limit: Option<u32>,
        /// Comma-separated feed types to include: mentions, needs_action, activity, agent_activity
        #[arg(long)]
        types: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum SocialCmd {
    /// Publish a text note (NIP-01 kind:1)
    #[command(name = "publish")]
    PublishNote {
        /// Text content of the note.
        #[arg(long)]
        content: String,
        /// 64-char hex event ID to reply to.
        #[arg(long)]
        reply_to: Option<String>,
    },
    /// Set your contact list (NIP-02 kind:3)
    #[command(name = "set-contacts")]
    SetContactList {
        /// JSON array of contacts: [{"pubkey":"hex","relay_url":"...","petname":"..."}]
        #[arg(long)]
        contacts: String,
    },
    /// Get a single event by ID
    #[command(name = "event")]
    GetEvent {
        /// 64-char hex event ID.
        #[arg(long)]
        event: String,
    },
    /// Get recent notes published by a user
    #[command(name = "notes")]
    GetUserNotes {
        /// 64-char hex pubkey of the author.
        #[arg(long)]
        pubkey: String,
        /// Maximum number of notes to return (default 50, max 100).
        #[arg(long)]
        limit: Option<u32>,
        /// Unix timestamp cursor — return notes created before this time.
        #[arg(long)]
        before: Option<i64>,
        /// Event ID cursor — return notes created before this event (composite pagination with --before).
        #[arg(long)]
        before_id: Option<String>,
    },
    /// Get a user's contact list
    #[command(name = "contacts")]
    GetContactList {
        /// 64-char hex pubkey.
        #[arg(long)]
        pubkey: String,
    },
    /// Publish a NIP-51/NIP-65 social list or set.
    #[command(name = "set-list")]
    SetList {
        /// Supported kind: 10000, 10001, 10002, 10003, 30000, or 30003.
        #[arg(long)]
        kind: u16,
        /// JSON array of Nostr tags, e.g. [["p","<hex>"],["d","friends"]].
        #[arg(long)]
        tags: String,
        /// Event content.
        #[arg(long, default_value = "")]
        content: String,
    },
    /// Get NIP-51/NIP-65 social lists or sets by author and kind.
    #[command(name = "list")]
    GetList {
        /// 64-char hex pubkey of the author.
        #[arg(long)]
        pubkey: String,
        /// Supported kind: 10000, 10001, 10002, 10003, 30000, or 30003.
        #[arg(long)]
        kind: u32,
        /// Optional d-tag for parameterized replaceable sets.
        #[arg(long)]
        d_tag: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum NotesCmd {
    /// Create or update a note. Idempotent upsert keyed by `(me, --name)`.
    ///
    /// `published_at` is preserved on edits (only set on first create).
    /// `--title` is required on first create; on subsequent edits the existing
    /// title is carried forward when `--title` is omitted, and `--title ""`
    /// explicitly clears it.
    #[command(
        after_help = "Examples:\n  echo '# Hello' | colony notes set --name hello --title 'Hello' --content -\n  colony notes set --name hello --tag onboarding --content - < draft.md"
    )]
    Set {
        /// Slug — becomes the `d` tag. `[a-z0-9._-]{1,80}`.
        #[arg(long)]
        name: String,
        /// Note title (NIP-23 `title` tag). Required on first create; omit to carry; `""` to clear.
        #[arg(long)]
        title: Option<String>,
        /// Short summary (NIP-23 `summary` tag). Omit to carry; `""` to clear.
        #[arg(long)]
        summary: Option<String>,
        /// Topic tag (NIP-23 `t` tag). May be repeated. Replaces (not merges) existing tags on edit; omit to carry forward.
        #[arg(long = "tag")]
        tags: Vec<String>,
        /// Clear all `t` tags on update. Mutually exclusive with `--tag`.
        /// Without this and without `--tag`, existing tags are carried forward.
        #[arg(long, default_value_t = false)]
        clear_tags: bool,
        /// Markdown body. Use `-` to read from stdin.
        #[arg(long)]
        content: String,
        /// Allow committing an empty body (refused by default to catch upstream pipeline failures).
        #[arg(long, default_value_t = false)]
        allow_empty: bool,
    },
    /// Read a note by `--naddr` (exact) or `--name <slug>` (cross-author lookup).
    Get {
        /// NIP-19 `naddr1…` or `30023:<pubkey>:<slug>` coordinate. Mutually exclusive with `--name`.
        #[arg(long)]
        naddr: Option<String>,
        /// Slug to look up across authors. Mutually exclusive with `--naddr`.
        #[arg(long)]
        name: Option<String>,
        /// Disambiguate `--name` to a specific author (hex pubkey, display name, or `me`).
        #[arg(long)]
        author: Option<String>,
        /// On an ambiguous `--name` (multiple authors), pick the most recently updated note
        /// instead of erroring. Mutually exclusive with `--author` and `--naddr`.
        #[arg(long, default_value_t = false)]
        latest: bool,
        /// Print only the markdown body, not the full event JSON.
        #[arg(long, default_value_t = false)]
        content_only: bool,
    },
    /// List notes. Defaults to your own.
    Ls {
        /// Hex pubkey, display name, `me`, or `all`.
        #[arg(long, default_value = "me")]
        author: Option<String>,
        /// Filter by NIP-23 `t` tag.
        #[arg(long)]
        tag: Option<String>,
        /// Max results (default 50, hard cap 200).
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Delete one of your own notes via NIP-09 (kind:5).
    ///
    /// Emits an a-tag-only deletion targeting the addressable coordinate
    /// `30023:<pubkey>:<slug>` (no `e` tag — an `e` tag would route around the
    /// relay's coordinate soft-delete and leave the note alive). Read-before-
    /// write gives a clean NotFound when there's nothing to delete.
    Rm {
        /// Slug of the note to delete. Only your own notes can be removed.
        #[arg(long)]
        name: String,
    },
}

#[derive(Subcommand)]
pub enum ReposCmd {
    /// Announce a git repository (NIP-34)
    Create {
        /// Repository identifier: [a-zA-Z0-9._-]{1,64}
        #[arg(long)]
        id: String,
        /// Human-readable display name
        #[arg(long)]
        name: Option<String>,
        /// Repository description
        #[arg(long)]
        description: Option<String>,
        /// Clone URL(s) — can be specified multiple times
        #[arg(long = "clone")]
        clone_urls: Vec<String>,
        /// Web browsing URL
        #[arg(long)]
        web: Option<String>,
        /// Preferred Nostr relay(s) for repo discovery — can be specified multiple times
        #[arg(long = "nostr-relay")]
        relays: Vec<String>,
        /// Channel UUID to bind the repo to. The channel binding is the
        /// git ACL: without it the relay 404s every clone/fetch/push until
        /// the author runs `colony repos bind` (issue #3527).
        #[arg(long)]
        channel: Option<String>,
    },
    /// Get a repository announcement
    Get {
        /// Repository identifier (d-tag)
        #[arg(long)]
        id: String,
        /// Owner pubkey (64-char hex). Omit to match any owner.
        #[arg(long)]
        owner: Option<String>,
    },
    /// List repository announcements
    List {
        /// Owner pubkey (64-char hex). Omit for your repos.
        #[arg(long)]
        owner: Option<String>,
        /// Maximum number of results
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Bind (or rebind) one of your repositories to a channel.
    ///
    /// The channel binding on the announcement is the git ACL: the relay
    /// authorizes clone/fetch/push by membership in the bound channel. A
    /// repo announced without it (e.g. by a vanilla NIP-34 client) returns
    /// 404 for everyone until its author binds it here.
    Bind {
        /// Repository identifier (d-tag).
        #[arg(long)]
        id: String,
        /// Channel UUID to bind. Replaces any existing binding.
        #[arg(long)]
        channel: String,
    },
    /// Manage branch and tag protection rules on one of your repositories.
    #[command(subcommand)]
    Protect(ReposProtectCmd),
    /// Inspect or change the relay-hosted repository's default branch.
    #[command(subcommand)]
    DefaultBranch(ReposDefaultBranchCmd),
}

/// Commands for the authoritative Git default branch, not announcement metadata.
#[derive(Subcommand)]
pub enum ReposDefaultBranchCmd {
    /// Read the default branch and observed manifest version.
    Get {
        /// Repository identifier.
        #[arg(long)]
        id: String,
        /// Repository owner (64-char hex). Defaults to your signing identity.
        #[arg(long)]
        owner: Option<String>,
    },
    /// Select an existing branch without moving or deleting any refs.
    Set {
        /// Repository identifier.
        #[arg(long)]
        id: String,
        /// Repository owner (64-char hex). Defaults to your signing identity.
        #[arg(long)]
        owner: Option<String>,
        /// Short branch name, e.g. main or release/v1 (not refs/heads/main).
        #[arg(long)]
        branch: String,
        /// Manifest digest returned by get. Omit to read it before updating.
        #[arg(long)]
        expected_manifest: Option<String>,
    },
}

/// Commands for inspecting and changing repository protection rules.
#[derive(Subcommand)]
pub enum ReposProtectCmd {
    /// List the repository's protection rules.
    List {
        /// Repository identifier (d-tag).
        #[arg(long)]
        id: String,
    },
    /// Create or replace the rule for an exact ref pattern.
    Set {
        /// Repository identifier (d-tag).
        #[arg(long)]
        id: String,
        /// Full ref pattern, such as refs/heads/main or refs/heads/*.
        #[arg(long = "ref")]
        ref_pattern: String,
        /// Minimum role allowed to push.
        #[arg(long)]
        push: Option<RepoPushRole>,
        /// Reject non-fast-forward updates.
        #[arg(long, default_value_t = false)]
        no_force_push: bool,
        /// Reject deletion of matching refs.
        #[arg(long, default_value_t = false)]
        no_delete: bool,
        /// Require the NIP-34 patch workflow instead of direct pushes.
        #[arg(long, default_value_t = false)]
        require_patch: bool,
    },
    /// Remove every protection rule for an exact ref pattern.
    Remove {
        /// Repository identifier (d-tag).
        #[arg(long)]
        id: String,
        /// Full ref pattern to remove.
        #[arg(long = "ref")]
        ref_pattern: String,
    },
}

/// Minimum channel role accepted by a repository push rule.
#[derive(Clone, Copy, clap::ValueEnum)]
pub enum RepoPushRole {
    /// Repository owner only.
    Owner,
    /// Repository owner or channel admin.
    Admin,
    /// Any channel member.
    Member,
}

/// Visibility of a multi-repo project listing.
#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub enum ProjectVisibility {
    /// Project appears in public listings (default).
    Listed,
    /// Project is hidden from public listings.
    Unlisted,
}

impl ProjectVisibility {
    pub fn as_str(self) -> &'static str {
        match self {
            ProjectVisibility::Listed => "listed",
            ProjectVisibility::Unlisted => "unlisted",
        }
    }
}

#[derive(Subcommand)]
pub enum ProjectsCmd {
    /// Create a new multi-repo project (NIP-MP kind:30621)
    ///
    /// With no `--repo`, creates a default repository bound to `--channel`.
    /// Fails with Conflict if the project already exists.
    Create {
        /// Project identifier (slug), up to 1024 bytes
        slug: String,
        /// Member repository coordinate: bare Signal Story repo id (e.g. `colony`) or full
        /// `30617:<owner-hex>:<repo-d>` for cross-owner or colon-bearing repo ids.
        /// Omit to create a default repository named after the slug (requires `--channel`).
        #[arg(long = "repo")]
        repo: Vec<String>,
        /// Display name (≤256 bytes)
        #[arg(long)]
        name: Option<String>,
        /// Description (≤2048 bytes)
        #[arg(long)]
        description: Option<String>,
        /// Associated channel UUID
        #[arg(long)]
        channel: Option<String>,
        /// Visibility: `listed` (default) or `unlisted`
        #[arg(long)]
        visibility: Option<ProjectVisibility>,
    },
    /// Get a project by slug
    Get {
        /// Project slug
        slug: String,
        /// Owner pubkey (64-char hex). Defaults to the current identity.
        #[arg(long)]
        owner: Option<String>,
    },
    /// List projects
    List {
        /// Owner pubkey (64-char hex). Defaults to the current identity.
        #[arg(long)]
        owner: Option<String>,
        /// Maximum number of results
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Add one or more member repositories to a project
    #[command(name = "add-repo")]
    AddRepo {
        /// Project slug
        slug: String,
        /// Member repository coordinate (bare id or full `30617:<owner-hex>:<repo-d>`)
        #[arg(long = "repo", required = true)]
        repo: Vec<String>,
    },
    /// Draft a project-linked channel for owner review in Signal Story
    #[command(name = "add-channel")]
    AddChannel {
        /// Project home channel UUID from the current ACP [Context]
        #[arg(long)]
        home_channel: String,
        /// New channel name
        #[arg(long)]
        name: String,
        /// Optional channel description
        #[arg(long)]
        description: Option<String>,
        /// Channel visibility
        #[arg(long, value_enum, default_value = "open")]
        visibility: ChannelVisibility,
        /// Optional temporary-channel lifetime in seconds
        #[arg(long)]
        ttl: Option<u64>,
        /// Optional Desktop channel-template name
        #[arg(long)]
        template: Option<String>,
    },
    /// Remove one or more member repositories from a project
    #[command(name = "remove-repo")]
    RemoveRepo {
        /// Project slug
        slug: String,
        /// Member repository coordinate to remove (bare id or full `30617:<owner-hex>:<repo-d>`)
        #[arg(long = "repo", required = true)]
        repo: Vec<String>,
    },
    /// Update project metadata (at least one setter or clearer required)
    #[command(group = clap::ArgGroup::new("mutation").required(true).multiple(true))]
    Update {
        /// Project slug
        slug: String,
        /// Set the display name
        #[arg(long, group = "mutation")]
        name: Option<String>,
        /// Remove the display name
        #[arg(long, group = "mutation", conflicts_with = "name")]
        clear_name: bool,
        /// Set the description
        #[arg(long, group = "mutation")]
        description: Option<String>,
        /// Remove the description
        #[arg(long, group = "mutation", conflicts_with = "description")]
        clear_description: bool,
        /// Set the associated channel UUID
        #[arg(long, group = "mutation")]
        channel: Option<String>,
        /// Remove the associated channel
        #[arg(long, group = "mutation", conflicts_with = "channel")]
        clear_channel: bool,
        /// Set visibility: `listed` or `unlisted`
        #[arg(long, group = "mutation")]
        visibility: Option<ProjectVisibility>,
        /// Remove the visibility tag (absence defaults to `listed`)
        #[arg(long, group = "mutation", conflicts_with = "visibility")]
        clear_visibility: bool,
    },
    /// Delete a project (head-based tombstone; verified after submit)
    Delete {
        /// Project slug
        slug: String,
    },
}

#[derive(Subcommand)]
pub enum PatchesCmd {
    /// Send a git patch (NIP-34 kind:1617)
    #[command(
        after_help = "Examples:\n  git format-patch -1 HEAD --stdout | colony patches send --repo-owner <hex> --repo-id myrepo --patch-file - --root\n  colony patches send --repo-owner <hex> --repo-id myrepo --patch-file 0001-fix.patch --reply-to <prev-patch-id>"
    )]
    Send {
        /// Repo owner pubkey (64-char hex)
        #[arg(long)]
        repo_owner: String,
        /// Repo identifier (d-tag)
        #[arg(long)]
        repo_id: String,
        /// Path to a `git format-patch` file, or '-' to read from stdin
        #[arg(long)]
        patch_file: String,
        /// Earliest-unique-commit of the repo
        #[arg(long)]
        euc: Option<String>,
        /// Additional recipient pubkey(s) — can be specified multiple times
        #[arg(long = "to")]
        to: Vec<String>,
        /// Previous patch event id (series) or original root (revision)
        #[arg(long)]
        reply_to: Option<String>,
        /// Mark as the first patch of a new series
        #[arg(long, default_value_t = false)]
        root: bool,
        /// Mark as the first patch of a new revision of an existing series
        #[arg(long, default_value_t = false)]
        root_revision: bool,
        /// Commit ID this patch produces when applied
        #[arg(long)]
        commit: Option<String>,
        /// Parent commit ID
        #[arg(long)]
        parent_commit: Option<String>,
        /// PGP signature of the commit
        #[arg(long)]
        commit_pgp_sig: Option<String>,
        /// Committer identity: 'name|email|timestamp|tz-offset-minutes'
        #[arg(long)]
        committer: Option<String>,
    },
    /// Get a patch by event id
    Get {
        /// Patch event id (64-char hex)
        #[arg(long)]
        event: String,
    },
    /// List patches for a repo
    List {
        /// Repo owner pubkey (64-char hex)
        #[arg(long)]
        repo_owner: String,
        /// Repo identifier (d-tag)
        #[arg(long)]
        repo_id: String,
        /// Filter by patch author pubkey
        #[arg(long)]
        author: Option<String>,
        /// Maximum number of results
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Set status on a patch (open/merged/closed/draft — NIP-34 kind:1630-1633)
    Status {
        /// Root patch event id (first patch of the series/revision)
        #[arg(long)]
        root: String,
        /// New status
        #[arg(long, value_parser = ["open", "merged", "closed", "draft"])]
        status: String,
        /// Markdown context for the status change ('-' to read from stdin)
        #[arg(long)]
        content: Option<String>,
        /// Repo owner pubkey — requires --repo-id
        #[arg(long, requires = "repo_id")]
        repo_owner: Option<String>,
        /// Repo identifier (d-tag) — requires --repo-owner
        #[arg(long, requires = "repo_owner")]
        repo_id: Option<String>,
        /// Earliest-unique-commit of the repo
        #[arg(long)]
        euc: Option<String>,
        /// Root id of the revision that was accepted (status=merged only)
        #[arg(long)]
        revision: Option<String>,
        /// Additional recipient pubkey(s) for the status event (besides the
        /// repo owner, which is tagged automatically when --repo-owner is
        /// given) — e.g. root/revision author. Can be specified multiple times.
        #[arg(long = "to")]
        to: Vec<String>,
        /// Applied patch event id — can be specified multiple times (status=merged only).
        /// Accepts `<id>`, `<id>:<relay-url>`, or `<id>:<relay-url>:<pubkey>`.
        #[arg(long = "q")]
        q: Vec<String>,
        /// Merge commit id (status=merged only)
        #[arg(long)]
        merge_commit: Option<String>,
        /// Commit id applied to the target branch — can be specified multiple times (status=merged only)
        #[arg(long = "applied-as-commit")]
        applied_as_commit: Vec<String>,
    },
}

#[derive(Subcommand)]
pub enum PrCmd {
    /// Open a git pull request (NIP-34 kind:1618)
    #[command(
        after_help = "Examples:\n  colony pr open --repo-owner <hex> --repo-id myrepo --subject 'Fix bug' --body-file - --commit $(git rev-parse HEAD) --clone https://relay/git/owner/myrepo --branch-name fix-bug\n  colony pr update --repo-owner <hex> --repo-id myrepo --pr <event> --pr-author <hex> --commit $(git rev-parse HEAD) --clone https://relay/git/owner/myrepo"
    )]
    Open {
        /// Repo owner pubkey (64-char hex)
        #[arg(long)]
        repo_owner: String,
        /// Repo identifier (d-tag)
        #[arg(long)]
        repo_id: String,
        /// Pull request subject/header
        #[arg(long, alias = "title")]
        subject: String,
        /// Pull request body markdown. Use '-' to read from stdin.
        #[arg(long, conflicts_with = "body_file")]
        body: Option<String>,
        /// Path to pull request body markdown, or '-' to read from stdin.
        #[arg(long, conflicts_with = "body")]
        body_file: Option<String>,
        /// Tip commit of the PR branch
        #[arg(long)]
        commit: String,
        /// Clone URL where the tip commit can be fetched — can be specified multiple times
        #[arg(long = "clone", required = true)]
        clone: Vec<String>,
        /// Recommended branch name
        #[arg(long)]
        branch_name: Option<String>,
        /// Most recent common ancestor with the target branch
        #[arg(long)]
        merge_base: Option<String>,
        /// Earliest-unique-commit of the repo
        #[arg(long)]
        euc: Option<String>,
        /// Label — can be specified multiple times
        #[arg(long = "label")]
        label: Vec<String>,
        /// Additional recipient pubkey(s) — can be specified multiple times
        #[arg(long = "to")]
        to: Vec<String>,
        /// Channel where this pull request originated (NIP-29 h-tag)
        #[arg(long)]
        channel: Option<String>,
        /// Root patch event id this PR revises
        #[arg(long)]
        revision_of: Option<String>,
    },
    /// Update a git pull request tip (NIP-34 kind:1619)
    Update {
        /// Repo owner pubkey (64-char hex)
        #[arg(long)]
        repo_owner: String,
        /// Repo identifier (d-tag)
        #[arg(long)]
        repo_id: String,
        /// Pull request event id being updated
        #[arg(long)]
        pr: String,
        /// Pull request author's pubkey
        #[arg(long)]
        pr_author: String,
        /// Updated tip commit of the PR branch
        #[arg(long)]
        commit: String,
        /// Clone URL where the updated tip commit can be fetched — can be specified multiple times
        #[arg(long = "clone", required = true)]
        clone: Vec<String>,
        /// Markdown context for the update. Use '-' to read from stdin.
        #[arg(long, conflicts_with = "body_file")]
        body: Option<String>,
        /// Path to markdown context for the update, or '-' to read from stdin.
        #[arg(long, conflicts_with = "body")]
        body_file: Option<String>,
        /// Most recent common ancestor with the target branch
        #[arg(long)]
        merge_base: Option<String>,
        /// Earliest-unique-commit of the repo
        #[arg(long)]
        euc: Option<String>,
        /// Additional recipient pubkey(s) — can be specified multiple times
        #[arg(long = "to")]
        to: Vec<String>,
    },
    /// Get a PR by event id
    Get {
        /// PR event id (64-char hex)
        #[arg(long)]
        event: String,
    },
    /// List PRs for a repo
    List {
        /// Repo owner pubkey (64-char hex)
        #[arg(long)]
        repo_owner: String,
        /// Repo identifier (d-tag)
        #[arg(long)]
        repo_id: String,
        /// Filter by PR author pubkey
        #[arg(long)]
        author: Option<String>,
        /// Filter by label
        #[arg(long)]
        label: Option<String>,
        /// Maximum number of results
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Set status on a PR (open/merged/closed/draft — NIP-34 kind:1630-1633)
    Status {
        /// Pull request event id
        #[arg(long)]
        pr: String,
        /// New status
        #[arg(long, value_parser = ["open", "merged", "closed", "draft"])]
        status: String,
        /// Markdown context for the status change. Use '-' to read from stdin.
        #[arg(long, conflicts_with = "body_file")]
        body: Option<String>,
        /// Path to markdown context for the status change, or '-' to read from stdin.
        #[arg(long, conflicts_with = "body")]
        body_file: Option<String>,
        /// Repo owner pubkey — requires --repo-id
        #[arg(long, requires = "repo_id")]
        repo_owner: Option<String>,
        /// Repo identifier (d-tag) — requires --repo-owner
        #[arg(long, requires = "repo_owner")]
        repo_id: Option<String>,
        /// Earliest-unique-commit of the repo
        #[arg(long)]
        euc: Option<String>,
        /// Additional recipient pubkey(s) for the status event (besides the
        /// repo owner, which is tagged automatically when --repo-owner is
        /// given) — e.g. PR author/reviewers. Can be specified multiple times.
        #[arg(long = "to")]
        to: Vec<String>,
        /// Merge commit id (status=merged only)
        #[arg(long)]
        merge_commit: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum IssuesCmd {
    /// Create a git issue (NIP-34 kind:1621)
    Create {
        /// Repo owner pubkey (64-char hex). Optional when `--channel` (or
        /// the channel this turn came from) names a project home.
        #[arg(long)]
        repo_owner: Option<String>,
        /// Repo identifier (d-tag). Optional when `--channel` (or
        /// the channel this turn came from) names a project home.
        #[arg(long)]
        repo_id: Option<String>,
        /// Project home channel. Infers the repository, creating one bound to
        /// this project when none exists. Defaults to the channel this turn came from.
        #[arg(long)]
        channel: Option<String>,
        /// Issue title
        #[arg(long, alias = "subject")]
        title: String,
        /// Issue body, markdown. Use '-' to read from stdin.
        #[arg(long)]
        content: String,
        /// Label — can be specified multiple times
        #[arg(long = "label")]
        label: Vec<String>,
        /// Additional recipient pubkey(s) — can be specified multiple times
        #[arg(long = "to")]
        to: Vec<String>,
    },
    /// Get an issue by event id
    Get {
        /// Issue event id (64-char hex)
        #[arg(long)]
        event: String,
    },
    /// List issues for a repo
    List {
        /// Repo owner pubkey (64-char hex)
        #[arg(long)]
        repo_owner: String,
        /// Repo identifier (d-tag)
        #[arg(long)]
        repo_id: String,
        /// Filter by issue author pubkey
        #[arg(long)]
        author: Option<String>,
        /// Filter by label
        #[arg(long)]
        label: Option<String>,
        /// Maximum number of results
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Set status on an issue (open/resolved/closed/draft — NIP-34 kind:1630-1633)
    Status {
        /// Issue event id
        #[arg(long)]
        issue: String,
        /// New status
        #[arg(long, value_parser = ["open", "resolved", "closed", "draft"])]
        status: String,
        /// Markdown context for the status change ('-' to read from stdin)
        #[arg(long)]
        content: Option<String>,
        /// Repo owner pubkey — requires --repo-id
        #[arg(long, requires = "repo_id")]
        repo_owner: Option<String>,
        /// Repo identifier (d-tag) — requires --repo-owner
        #[arg(long, requires = "repo_owner")]
        repo_id: Option<String>,
        /// Earliest-unique-commit of the repo
        #[arg(long)]
        euc: Option<String>,
        /// Additional recipient pubkey(s) for the status event (besides the
        /// repo owner, which is tagged automatically when --repo-owner is
        /// given) — e.g. the issue author. Can be specified multiple times.
        #[arg(long = "to")]
        to: Vec<String>,
    },
    /// Assign an issue to one or more people or agents. Only assignments
    /// signed by the issue author or repo owner are trusted by clients;
    /// anyone may assign themselves (sole assignee = your own pubkey).
    Assign {
        /// Issue event id (64-char hex)
        #[arg(long)]
        issue: String,
        /// Repo owner pubkey (64-char hex)
        #[arg(long)]
        repo_owner: String,
        /// Repo identifier (d-tag)
        #[arg(long)]
        repo_id: String,
        /// Assignee pubkey (64-char hex) — can be specified multiple times
        #[arg(long = "assignee", required = true)]
        assignee: Vec<String>,
        /// Human-readable assignee name(s) for the note body, e.g. "Thomas".
        /// Defaults to the truncated assignee pubkeys.
        #[arg(long)]
        label: Option<String>,
    },
    /// Remove one or more assignees from an issue. Issue authors and repo
    /// owners may remove anyone; other users may remove only themselves.
    Unassign {
        /// Issue event id (64-char hex)
        #[arg(long)]
        issue: String,
        /// Repo owner pubkey (64-char hex)
        #[arg(long)]
        repo_owner: String,
        /// Repo identifier (d-tag)
        #[arg(long)]
        repo_id: String,
        /// Assignee pubkey to remove — can be specified multiple times
        #[arg(long = "assignee", required = true)]
        assignee: Vec<String>,
        /// Human-readable assignee name(s) for the note body.
        /// Defaults to the truncated assignee pubkeys.
        #[arg(long)]
        label: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum UploadCmd {
    /// Upload a file to the relay's Blossom store
    File {
        /// Path to the file to upload
        #[arg(long)]
        file: String,
    },
}

#[derive(Subcommand)]
pub enum MediaCmd {
    /// Download relay media with Blossom get auth
    Get {
        /// Relay media URL or sha256[.ext] path segment
        input: String,
        /// Output path. Omit or use '-' to write raw bytes to stdout.
        #[arg(short, long)]
        output: Option<String>,
    },
}

/// Subcommands for `colony mem`.
#[derive(Subcommand)]
pub enum MemCmd {
    /// List non-tombstoned memory entries
    Ls {
        /// Owner pubkey (hex). Overrides the owner Signal Story configured for this agent.
        #[arg(long)]
        owner: Option<String>,
        /// Agent pubkey (hex) to read as this key's owner.
        #[arg(long)]
        agent: Option<String>,
        /// Emit JSON instead of tab-delimited lines.
        #[arg(long, default_value_t = false)]
        json: bool,
    },
    /// Print the value of a slug to stdout (no trailing newline)
    Get {
        slug: String,
        #[arg(long)]
        owner: Option<String>,
        /// Agent pubkey (hex) to read as this key's owner.
        #[arg(long)]
        agent: Option<String>,
    },
    /// Print sha256(value) in hex (use as `--base-hash` for `mem patch`).
    Hash {
        slug: String,
        #[arg(long)]
        owner: Option<String>,
        /// Agent pubkey (hex) to read as this key's owner.
        #[arg(long)]
        agent: Option<String>,
    },
    /// Set a slug's value. Pass `-` to read the value from stdin.
    Set {
        slug: String,
        value: String,
        #[arg(long)]
        owner: Option<String>,
        /// Allow committing an empty value. Without this, a zero-byte stdin
        /// read is rejected to prevent silent data loss from upstream
        /// pipeline failures.
        #[arg(long, default_value_t = false)]
        allow_empty: bool,
    },
    /// Apply a unified diff to a slug's current value (safer than set).
    ///
    /// Reads the diff from stdin or `--patch-file`. Refuses to apply if the
    /// slug has changed since `--base-hash` was captured, and refuses
    /// hunks whose context doesn't match the current value verbatim.
    Patch {
        slug: String,
        /// Read the patch from a file instead of stdin.
        #[arg(long)]
        patch_file: Option<String>,
        /// sha256 hex digest (lowercase) of the value the patch was generated
        /// against. Hashes the exact UTF-8 bytes returned by `colony mem get`,
        /// not normalized lines. Run `colony mem hash <slug>` to capture this
        /// before editing.
        #[arg(long)]
        base_hash: Option<String>,
        /// Skip the base-hash check. Unsafe if concurrent edits are possible —
        /// the patch will be applied against whatever the current value is,
        /// even if another agent rewrote it after the patch was generated.
        #[arg(long, default_value_t = false)]
        no_base_hash: bool,
        /// Echo the input patch + resulting sha256 and exit without writing.
        #[arg(long, default_value_t = false)]
        dry_run: bool,
        /// Allow committing an empty result.
        #[arg(long, default_value_t = false)]
        allow_empty: bool,
        #[arg(long)]
        owner: Option<String>,
    },
    /// Publish a tombstone for a slug (cannot be used on `core`).
    Rm {
        slug: String,
        #[arg(long)]
        owner: Option<String>,
    },
}

/// Subcommands for `colony credits`.
#[derive(Subcommand)]
pub enum CreditsCmd {
    /// Correct provisional Signal Story Agent usage from OpenRouter attribution (operator only).
    ReconcileAi {
        /// Original durable gateway request UUID.
        #[arg(long)]
        request_id: uuid::Uuid,
        /// Generation id established from OpenRouter activity.
        #[arg(long)]
        generation_id: String,
    },
    /// Show the account's available credit balance.
    Balance,
    /// Show account credit usage recorded by the server ledger.
    Usage,
    /// Show confirmed account credit transactions.
    History,
    /// List server-priced PayFast credit packs.
    Packs,
    /// Create a hosted PayFast checkout for one pack.
    Pay {
        /// Pack identifier from `colony credits packs`.
        pack_id: String,
        /// Email address sent to the checkout provider.
        #[arg(long)]
        email: String,
        /// Reuse this key to safely recover a checkout after an unknown result.
        #[arg(long)]
        idempotency_key: Option<String>,
    },
    /// Read one checkout intent by its reference.
    Verify {
        /// Reference returned by `colony credits pay`.
        reference: String,
    },
}

/// Subcommands for `colony pack`.
#[derive(Subcommand)]
pub enum PackCmd {
    /// Validate a persona pack directory
    Validate {
        /// Path to the pack directory
        path: String,
    },
    /// Inspect a persona pack — show metadata and effective config
    Inspect {
        /// Path to the pack directory
        path: String,
    },
}

/// Community moderation commands.
///
/// The community (tenant) is selected by the relay host in `--relay`.
/// Moderation commands are community-global and carry no channel scope. The
/// signing key must be a community owner/admin; the relay authorizes every
/// command.
#[derive(Subcommand)]
pub enum ModerationCmd {
    /// List reports in the moderation queue (newest first)
    #[command(
        after_help = "Examples:\n  colony moderation reports\n  colony moderation reports --status open --limit 20"
    )]
    Reports {
        /// Filter by status: open | resolved | dismissed | escalated (default: all)
        #[arg(long)]
        status: Option<String>,
        /// Maximum number of reports to return
        #[arg(long, default_value_t = 50)]
        limit: i64,
    },
    /// Resolve or dismiss a report (kind 9044)
    #[command(
        after_help = "Examples:\n  colony moderation resolve --report <REPORT_EVENT_ID> --status dismissed --action dismiss\n  colony moderation resolve --report <REPORT_EVENT_ID> --status resolved --action ban --reason \"rule 3\""
    )]
    Resolve {
        /// Hex event id of the kind:1984 report being resolved
        #[arg(long)]
        report: String,
        /// Resolution status: resolved | dismissed
        #[arg(long)]
        status: String,
        /// Action taken: delete | kick | ban | timeout | dismiss | escalate
        #[arg(long)]
        action: String,
        /// Optional reason — relayed to the reporter, so keep it tombstone-safe
        #[arg(long)]
        reason: Option<String>,
    },
    /// Ban a member from the community (kind 9040)
    #[command(
        after_help = "Examples:\n  colony moderation ban --pubkey <HEX>\n  colony moderation ban --pubkey <HEX> --expires-in 604800 --reason \"repeated spam\""
    )]
    Ban {
        /// Target member pubkey (hex)
        #[arg(long)]
        pubkey: String,
        /// Ban duration in seconds from now (omit for a permanent ban)
        #[arg(long, conflicts_with = "expires_at")]
        expires_in: Option<u64>,
        /// Absolute ban expiry as a unix timestamp (seconds)
        #[arg(long)]
        expires_at: Option<u64>,
        /// Optional private ban reason (audit only)
        #[arg(long)]
        reason: Option<String>,
    },
    /// Lift a member's ban (kind 9041)
    Unban {
        /// Target member pubkey (hex)
        #[arg(long)]
        pubkey: String,
    },
    /// Time out a member — a write-block, not a disconnect (kind 9042)
    #[command(
        after_help = "Examples:\n  colony moderation timeout --pubkey <HEX> --expires-in 3600\n  colony moderation timeout --pubkey <HEX> --expires-at 1783500000 --reason \"cool off\""
    )]
    Timeout {
        /// Target member pubkey (hex)
        #[arg(long)]
        pubkey: String,
        /// Timeout duration in seconds from now
        #[arg(long, conflicts_with = "expires_at")]
        expires_in: Option<u64>,
        /// Absolute timeout expiry as a unix timestamp (seconds)
        #[arg(long)]
        expires_at: Option<u64>,
        /// Optional private timeout reason (audit only)
        #[arg(long)]
        reason: Option<String>,
    },
    /// Clear a member's timeout early (kind 9043)
    Untimeout {
        /// Target member pubkey (hex)
        #[arg(long)]
        pubkey: String,
    },
    /// List currently-restricted members (active ban or timeout)
    Restricted,
    /// Read the moderation audit trail (newest first)
    Audit {
        /// Maximum number of audit rows to return
        #[arg(long, default_value_t = 50)]
        limit: i64,
    },
}

/// Normalize hand-authored `BUZZ_AUTH_TAG` input to strict JSON.
///
/// `.env` files and shell exports sometimes carry the tag in the unquoted
/// shorthand `[auth,<hex>,<conditions>,<hex>]` (quotes dropped by hand).
/// When the input is not valid JSON but is bracket-delimited, rewrite it as
/// a JSON array of the comma-separated fields (an empty field `,,` becomes
/// `""`, matching the canonical form `["auth","hex","","hex"]`).
///
/// This is presentation-layer leniency at the configuration edge only: the
/// output is always fed through the SDK's strict `parse_auth_tag` /
/// `verify_auth_tag`, which enforce structure, hex, the conditions grammar,
/// and the BIP-340 signature. Inputs that are already valid JSON — or not
/// recognizable as the shorthand — are returned unchanged so the strict
/// parser reports the error on the original bytes.
fn normalize_auth_tag_input(input: &str) -> String {
    let trimmed = input.trim();
    if serde_json::from_str::<serde_json::Value>(trimmed).is_ok() {
        return trimmed.to_owned();
    }
    if trimmed.starts_with('[') && trimmed.ends_with(']') {
        let fields: Vec<&str> = trimmed[1..trimmed.len() - 1]
            .split(',')
            .map(str::trim)
            .collect();
        // Only a plausible 4-field auth tag is rewritten; anything else is
        // passed through untouched for the strict parser to reject with an
        // error that references the caller's original input.
        if fields.len() == 4 && !fields.iter().any(|f| f.contains('"')) {
            // serde_json cannot fail serializing a Vec<&str>.
            return serde_json::to_string(&fields).expect("string array serializes");
        }
    }
    trimmed.to_owned()
}

async fn run(cli: Cli) -> Result<(), CliError> {
    let relay_url = client::normalize_relay_url(&cli.relay);

    // Pack commands are local-only — no relay connection needed.
    if let Cmd::Pack(ref sub) = cli.command {
        return match sub {
            PackCmd::Validate { path } => commands::pack::cmd_validate(path),
            PackCmd::Inspect { path } => commands::pack::cmd_inspect(path),
        };
    }

    // Design projects are local-first. The helper reads the current agent's
    // already-authorized runtime environment. Creating, checking, previewing,
    // exporting and stopping are local; `run` also posts its owner review card.
    if let Cmd::Design(ref sub) = cli.command {
        if !matches!(sub, DesignCmd::Run { .. }) {
            return commands::design::dispatch(sub).await;
        }
    }

    // Auth: private key is required for all relay operations.
    // The keypair IS the identity — no tokens, no other auth.
    let private_key_str = cli.private_key.ok_or_else(|| {
        CliError::Auth(
            "no identity key is configured (run this from a Signal Story agent, or pass --private-key)"
                .into(),
        )
    })?;
    let keys = Keys::parse(&private_key_str)
        .map_err(|e| CliError::Key(format!("invalid private key: {e}")))?;

    // NIP-OA: parse and verify the auth tag if provided.
    //
    // `BUZZ_AUTH_TAG` is hand-authored configuration, so the unquoted raw
    // shorthand `[auth,hex,,hex]` is normalized to JSON here — at this input
    // edge only. The SDK grammar and the `x-auth-tag` wire format stay strict
    // JSON; all validation and signature verification happen on the strict
    // path below, unchanged.
    let (auth_tag, auth_tag_json) = match cli.auth_tag {
        Some(ref input) if !input.is_empty() => {
            let json = normalize_auth_tag_input(input);
            let tag = buzz_sdk::nip_oa::parse_auth_tag(&json)
                .map_err(|e| CliError::Auth(format!("owner attestation is malformed: {e}")))?;
            buzz_sdk::nip_oa::verify_auth_tag(&json, &keys.public_key()).map_err(|e| {
                CliError::Auth(format!(
                    "owner attestation verification failed for pubkey {}: {e}",
                    keys.public_key().to_hex()
                ))
            })?;
            // Canonical wire form derives from the parsed-and-verified tag
            // (same shape as buzz-acp's RestClient), never from raw input.
            let canonical = serde_json::to_string(tag.as_slice()).map_err(|e| {
                CliError::Auth(format!("owner attestation serialization failed: {e}"))
            })?;
            (Some(tag), Some(canonical))
        }
        _ => (None, None),
    };

    let client = BuzzClient::new(relay_url, keys, auth_tag, auth_tag_json)?;

    match cli.command {
        Cmd::Agents(sub) => commands::agents::dispatch(sub, &client).await,
        Cmd::Messages(sub) => commands::messages::dispatch(sub, &client, &cli.format).await,
        Cmd::Channels(sub) => commands::channels::dispatch(sub, &client, &cli.format).await,
        Cmd::Canvas(sub) => commands::channels::dispatch_canvas(sub, &client).await,
        Cmd::Design(sub) => commands::design::dispatch_authenticated(&sub, &client).await,
        Cmd::Reactions(sub) => commands::reactions::dispatch(sub, &client).await,
        Cmd::Emoji(sub) => commands::emoji::dispatch(sub, &client).await,
        Cmd::Gifs(sub) => commands::gifs::dispatch(sub, &client).await,
        Cmd::Dms(sub) => commands::dms::dispatch(sub, &client).await,
        Cmd::Users(sub) => commands::users::dispatch(sub, &client, &cli.format).await,
        Cmd::Workflows(sub) => commands::workflows::dispatch(sub, &client).await,
        Cmd::Asks(sub) => commands::asks::dispatch(sub, &client).await,
        Cmd::Goals(sub) => commands::goals::dispatch(sub, &client).await,
        Cmd::Discovery(sub) => commands::discovery::dispatch(sub, &client).await,
        Cmd::Leads(sub) => commands::leads::dispatch(sub, &client).await,
        Cmd::Lists(sub) => commands::lists::dispatch(sub, &client).await,
        Cmd::Campaigns(sub) => commands::lists::dispatch_campaigns(sub, &client).await,
        Cmd::Whatsapp(sub) => commands::whatsapp::dispatch(sub, &client).await,
        Cmd::Pay(sub) => commands::pay::dispatch(sub, &client).await,
        Cmd::Team(sub) => commands::team::dispatch(sub, &client).await,
        Cmd::Duties(sub) => commands::company_duties_lessons::dispatch_duties(sub, &client).await,
        Cmd::Lessons(sub) => commands::company_duties_lessons::dispatch_lessons(sub, &client).await,
        Cmd::Cofounder(sub) => commands::cofounder::dispatch(sub, &client).await,
        Cmd::Brief(sub) => commands::initiative::dispatch_brief(sub, &client).await,
        Cmd::Onboarding(sub) => commands::initiative::dispatch_onboarding(sub, &client).await,
        Cmd::Functions(sub) => commands::functions::dispatch(sub, &client).await,
        Cmd::Access(sub) => commands::access::dispatch(sub, &client).await,
        Cmd::Plans(sub) => commands::plans::dispatch(sub, &client).await,
        Cmd::Playbooks(sub) => commands::playbooks::dispatch(sub, &client).await,
        Cmd::Numbers(sub) => commands::numbers::dispatch(sub, &client).await,
        Cmd::Customers(sub) => commands::customers::dispatch(sub, &client).await,
        Cmd::Spend(sub) => commands::spend::dispatch(sub, &client).await,
        Cmd::Secrets(sub) => commands::secrets::dispatch(sub, &client).await,
        Cmd::Work(sub) => commands::work::dispatch(sub, &client).await,
        Cmd::Workers(sub) => commands::workers::dispatch(sub, &client).await,
        Cmd::Factory(sub) => commands::factory::dispatch(sub, &client).await,
        Cmd::Money(sub) => commands::money::dispatch(sub, &client).await,
        Cmd::Permissions(sub) => commands::permissions::dispatch(sub, &client).await,
        Cmd::Feed(sub) => commands::feed::dispatch(sub, &client, &cli.format).await,
        Cmd::Social(sub) => commands::social::dispatch(sub, &client).await,
        Cmd::Notes(sub) => commands::notes::dispatch(sub, &client).await,
        Cmd::Repos(sub) => commands::repos::dispatch(sub, &client).await,
        Cmd::Projects(sub) => commands::projects::dispatch(sub, &client).await,
        Cmd::Patches(sub) => commands::patches::dispatch(sub, &client).await,
        Cmd::Issues(sub) => commands::issues::dispatch(sub, &client).await,
        Cmd::Pr(sub) => commands::pr::dispatch(sub, &client).await,
        Cmd::Media(sub) => commands::upload::dispatch_media(sub, &client).await,
        Cmd::Upload(sub) => commands::upload::dispatch(sub, &client).await,
        Cmd::Credits(sub) => commands::credits::dispatch(sub, &client).await,
        Cmd::Mem(sub) => commands::mem::dispatch(sub, &client).await,
        Cmd::Moderation(sub) => commands::moderation::dispatch(sub, &client, &cli.format).await,
        Cmd::Pack(_) => unreachable!("handled above"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn design_cli_parses_start_free_gateway_adapter_and_local_review_commands() {
        let cli = Cli::try_parse_from([
            "buzz",
            "design",
            "new",
            "--name",
            "Landing page",
            "--brief",
            "Design a private landing page",
            "--runtime",
            "colony",
            "--channel",
            "9a1657ac-f7aa-5db0-b632-d8bbeb6dfb50",
        ])
        .expect("design new accepts the Signal Story gateway runtime");
        assert!(matches!(
            cli.command,
            Cmd::Design(DesignCmd::New {
                runtime: DesignRuntime::ColonyBuzzAgent,
                ..
            })
        ));
        assert!(Cli::try_parse_from([
            "buzz",
            "design",
            "status",
            "b9517e2d-46d3-493d-9e46-aed2c6320505"
        ])
        .is_ok());
    }

    #[test]
    fn whatsapp_design_commands_parse_with_the_global_compact_flag() {
        // `--format` is a global flag: it goes before the subcommand and every design command
        // accepts it.
        let key = "ab".repeat(32);
        for args in [
            vec!["buzz", "--format", "compact", "whatsapp", "design", "next"],
            vec![
                "buzz",
                "--format",
                "compact",
                "whatsapp",
                "design",
                "host-next",
            ],
            vec!["buzz", "--format", "compact", "whatsapp", "designers"],
            vec![
                "buzz",
                "--format",
                "compact",
                "whatsapp",
                "design",
                "ready",
                "+27821234567",
                "--canvas",
                "https://claude.ai/artifact/abc",
            ],
            vec![
                "buzz",
                "whatsapp",
                "design",
                "failed",
                "+27821234567",
                "--reason",
                "No design",
            ],
            vec![
                "buzz",
                "whatsapp",
                "design",
                "hosted",
                "+27821234567",
                "--site",
                "https://acme.signalstory.co.za",
            ],
            vec![
                "buzz",
                "whatsapp",
                "design",
                "host-failed",
                "+27821234567",
                "--reason",
                "No DNS",
            ],
            vec!["buzz", "whatsapp", "design", "approve", "+27821234567"],
            vec![
                "buzz",
                "whatsapp",
                "stage",
                "+27821234567",
                "approved_for_design",
                "--designer",
                key.as_str(),
                "--note",
                "Open since 1998",
                "--link",
                "https://facebook.com/acme",
                "--link",
                "https://instagram.com/acme",
            ],
        ] {
            assert!(Cli::try_parse_from(args.clone()).is_ok(), "{args:?}");
        }
        // The reason and the canvas are required.
        assert!(
            Cli::try_parse_from(["buzz", "whatsapp", "design", "failed", "+27821234567"]).is_err()
        );
        assert!(
            Cli::try_parse_from(["buzz", "whatsapp", "design", "ready", "+27821234567"]).is_err()
        );
        assert!(
            Cli::try_parse_from(["buzz", "whatsapp", "design", "hosted", "+27821234567"]).is_err()
        );
        let cli = Cli::try_parse_from([
            "buzz",
            "whatsapp",
            "stage",
            "+27821234567",
            "approved_for_design",
            "--link",
            "a",
            "--link",
            "b",
        ])
        .expect("repeated --link parses");
        assert!(matches!(
            cli.command,
            Cmd::Whatsapp(WhatsappCmd::Stage { ref link, .. }) if link.len() == 2
        ));
    }

    /// Raw shorthand `[auth,hex,,hex]` normalizes to strict JSON; the empty
    /// conditions field becomes `""`.
    #[test]
    fn normalize_auth_tag_raw_shorthand() {
        let owner = "a".repeat(64);
        let sig = "b".repeat(128);

        let raw = format!("[auth,{owner},,{sig}]");
        let json = normalize_auth_tag_input(&raw);
        let parsed: Vec<String> = serde_json::from_str(&json).expect("output must be JSON");
        assert_eq!(parsed, vec!["auth", &owner, "", &sig]);

        // With conditions and surrounding whitespace (shell/.env artifacts).
        let raw = format!("  [auth, {owner} , kind=9, {sig}]  \n");
        let json = normalize_auth_tag_input(&raw);
        let parsed: Vec<String> = serde_json::from_str(&json).expect("output must be JSON");
        assert_eq!(parsed, vec!["auth", &owner, "kind=9", &sig]);
    }

    /// Valid JSON input passes through byte-identical (modulo outer trim) —
    /// the normalizer must never rewrite well-formed input.
    #[test]
    fn normalize_auth_tag_json_passthrough() {
        let owner = "a".repeat(64);
        let sig = "b".repeat(128);
        let json_in = serde_json::json!(["auth", owner, "kind=9", sig]).to_string();
        assert_eq!(normalize_auth_tag_input(&json_in), json_in);
    }

    /// Inputs that are neither JSON nor a plausible 4-field shorthand pass
    /// through unchanged, so the strict parser rejects the original bytes.
    #[test]
    fn normalize_auth_tag_leaves_garbage_untouched() {
        for garbage in [
            "not a tag",
            "[auth,too,few]",
            "[a,b,c,d,e]",
            r#"[auth,"quoted",x,y]"#, // quote chars => not the shorthand
            "[]",
            "{\"auth\":1}",
        ] {
            assert_eq!(normalize_auth_tag_input(garbage), garbage.trim());
        }
    }

    /// Smoke test: CLI definition is valid and parseable.
    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn lists_status_parses_each_documented_outreach_state() {
        let list = "123e4567-e89b-12d3-a456-426614174000";
        for (input, expected) in [
            ("not-started", OutreachStatusArg::NotStarted),
            ("in-progress", OutreachStatusArg::InProgress),
            ("done", OutreachStatusArg::Done),
        ] {
            let cli = Cli::try_parse_from(["buzz", "lists", "status", list, input])
                .expect("documented list status parses");
            assert!(matches!(
                cli.command,
                Cmd::Lists(ListsCmd::Status { status, .. }) if status == expected
            ));
        }
        assert!(Cli::try_parse_from(["buzz", "lists", "status", list, "started"]).is_err());
    }

    #[test]
    fn credits_checkout_accepts_a_stable_idempotency_key() {
        let cli = parse_args([
            "buzz",
            "credits",
            "pay",
            "starter",
            "--email",
            "founder@example.com",
            "--idempotency-key",
            "12a5736a-5297-4acd-8475-706652df92dc",
        ])
        .expect("credits command parses");
        assert!(matches!(
            cli.command,
            Cmd::Credits(CreditsCmd::Pay {
                idempotency_key: Some(_),
                ..
            })
        ));
    }

    #[test]
    fn messages_thread_accepts_link_or_explicit_identifiers() {
        let channel = "123e4567-e89b-12d3-a456-426614174000";
        let event = "a".repeat(64);
        let link = format!("buzz://message?channel={channel}&id={event}");

        assert!(
            Cli::try_parse_from(["buzz", "messages", "thread", "--link", link.as_str(),]).is_ok()
        );
        assert!(Cli::try_parse_from([
            "buzz",
            "messages",
            "thread",
            "--channel",
            channel,
            "--event",
            event.as_str(),
        ])
        .is_ok());
    }

    #[test]
    fn messages_thread_rejects_partial_or_mixed_targets() {
        let channel = "123e4567-e89b-12d3-a456-426614174000";
        let event = "a".repeat(64);
        let link = format!("buzz://message?channel={channel}&id={event}");

        assert!(Cli::try_parse_from(["buzz", "messages", "thread"]).is_err());
        assert!(Cli::try_parse_from(["buzz", "messages", "thread", "--channel", channel]).is_err());
        assert!(Cli::try_parse_from([
            "buzz",
            "messages",
            "thread",
            "--link",
            link.as_str(),
            "--event",
            event.as_str(),
        ])
        .is_err());
    }

    #[test]
    fn set_status_clear_rejects_text_and_emoji() {
        for extra in [["--text", "busy"], ["--emoji", "🎶"]] {
            let args = ["buzz", "users", "set-status", "--clear"]
                .into_iter()
                .chain(extra);
            assert!(
                Cli::try_parse_from(args).is_err(),
                "--clear must conflict with {}",
                extra[0]
            );
        }
    }

    #[test]
    fn set_status_requires_text_or_clear() {
        assert!(Cli::try_parse_from(["buzz", "users", "set-status"]).is_err());
        assert!(
            Cli::try_parse_from(["buzz", "users", "set-status", "--emoji", "🎶"]).is_err(),
            "--emoji alone must not imply a status"
        );
        assert!(Cli::try_parse_from(["buzz", "users", "set-status", "--clear"]).is_ok());
    }

    #[test]
    fn command_inventory_is_stable() {
        let expected_groups: Vec<&str> = vec![
            "access",
            "agents",
            "asks",
            "brief",
            "campaigns",
            "canvas",
            "channels",
            "cofounder",
            "credits",
            "customers",
            "design",
            "discovery",
            "dms",
            "duties",
            "emoji",
            "factory",
            "feed",
            "functions",
            "gifs",
            "goals",
            "issues",
            "leads",
            "lessons",
            "lists",
            "media",
            "mem",
            "messages",
            "moderation",
            "money",
            "notes",
            "numbers",
            "onboarding",
            "pack",
            "patches",
            "pay",
            "permissions",
            "plans",
            "playbooks",
            "pr",
            "projects",
            "reactions",
            "repos",
            "secrets",
            "social",
            "spend",
            "team",
            "upload",
            "users",
            "whatsapp",
            "work",
            "workers",
            "workflows",
        ];

        let cmd = Cli::command();
        let mut actual: Vec<String> = cmd
            .get_subcommands()
            .map(|s| s.get_name().to_string())
            .filter(|n| n != "help")
            .collect();
        actual.sort();

        assert_eq!(
            actual.len(),
            expected_groups.len(),
            "Expected {} groups, got {}. Actual: {:?}",
            expected_groups.len(),
            actual.len(),
            actual
        );
        assert_eq!(
            actual, expected_groups,
            "Command group inventory drift detected"
        );
    }

    #[test]
    fn factory_configuration_command_requires_explicit_values() {
        let run = "9a1657ac-f7aa-5db0-b632-d8bbeb6dfb50";
        assert!(Cli::try_parse_from([
            "buzz",
            "factory",
            "preview",
            "configure",
            "--run",
            run,
            "--command",
            "pnpm dev",
            "--url",
            "http://127.0.0.1:4000",
        ])
        .is_ok());
        assert!(Cli::try_parse_from([
            "buzz",
            "factory",
            "preview",
            "configure",
            "--run",
            run,
            "--command",
            "pnpm dev",
        ])
        .is_err());
    }

    #[test]
    fn secret_binding_cli_does_not_accept_a_value_argument_or_echo_it() {
        let sentinel = format!("credential-{}", Uuid::new_v4());
        let result = Cli::try_parse_from([
            "buzz",
            "secrets",
            "bind",
            "--record",
            "{}",
            "--value",
            sentinel.as_str(),
        ]);
        let error = match result {
            Ok(_) => panic!("the secret binding CLI has no credential value argument"),
            Err(error) => error,
        };
        assert!(!error.to_string().contains(&sentinel));
    }

    #[test]
    fn subcommand_names_are_stable() {
        fn names(cmd: &clap::Command, group: &str) -> Vec<String> {
            let group_cmd = cmd
                .get_subcommands()
                .find(|s| s.get_name() == group)
                .unwrap_or_else(|| panic!("group '{}' not found", group));
            let mut names: Vec<String> = group_cmd
                .get_subcommands()
                .map(|s| s.get_name().to_string())
                .filter(|n| n != "help")
                .collect();
            names.sort();
            names
        }

        let cmd = Cli::command();
        assert_eq!(
            names(&cmd, "agents"),
            vec![
                "archive",
                "archived",
                "draft-create",
                "draft-update",
                "history",
                "unarchive",
                "undo"
            ]
        );
        assert_eq!(
            names(&cmd, "asks"),
            vec!["cancel", "create", "list", "propose-hire", "respond"]
        );
        assert_eq!(
            names(&cmd, "messages"),
            vec![
                "delete",
                "edit",
                "get",
                "search",
                "send",
                "send-diff",
                "thread",
                "vote"
            ]
        );
        assert_eq!(
            names(&cmd, "channels"),
            vec![
                "add-member",
                "archive",
                "create",
                "delete",
                "get",
                "join",
                "leave",
                "list",
                "members",
                "purpose",
                "remove-member",
                "search",
                "set-add-policy",
                "topic",
                "unarchive",
                "update"
            ]
        );
        assert_eq!(names(&cmd, "canvas"), vec!["get", "set"]);
        assert_eq!(
            names(&cmd, "credits"),
            vec![
                "balance",
                "history",
                "packs",
                "pay",
                "reconcile-ai",
                "usage",
                "verify"
            ]
        );
        assert_eq!(names(&cmd, "reactions"), vec!["add", "get", "remove"]);
        assert_eq!(names(&cmd, "secrets"), vec!["bind", "list", "revoke"]);
        assert_eq!(
            names(&cmd, "emoji"),
            vec!["export", "import", "list", "rm", "set"]
        );
        assert_eq!(
            names(&cmd, "dms"),
            vec!["add-member", "hide", "list", "open"]
        );
        assert_eq!(
            names(&cmd, "users"),
            vec![
                "get",
                "presence",
                "set-presence",
                "set-profile",
                "set-status"
            ]
        );
        assert_eq!(
            names(&cmd, "workflows"),
            vec!["approve", "create", "delete", "get", "list", "runs", "trigger", "update"]
        );
        assert_eq!(
            names(&cmd, "work"),
            vec![
                "accept-suggestion",
                "archive",
                "clear-due-date",
                "create",
                "dismiss-suggestion",
                "due-date",
                "expire-suggestion",
                "get",
                "list",
                "restore",
                "status",
                "suggest",
                "update",
                "verify",
                "watchdog",
                "watchdog-off"
            ]
        );
        assert_eq!(
            names(&cmd, "goals"),
            vec![
                "archive", "create", "delete", "get", "list", "progress", "restore", "status",
                "update"
            ]
        );
        assert_eq!(names(&cmd, "discovery"), vec!["search"]);
        assert_eq!(
            names(&cmd, "leads"),
            vec!["get", "list", "note", "qualify", "save", "stage"]
        );
        assert_eq!(
            names(&cmd, "lists"),
            vec!["add", "create", "get", "list", "remove", "rename", "status"]
        );
        assert_eq!(names(&cmd, "campaigns"), vec!["get", "list"]);
        assert_eq!(
            names(&cmd, "team"),
            vec!["get", "list", "set-manager", "set-position", "set-title"]
        );
        assert_eq!(names(&cmd, "feed"), vec!["get"]);
        assert_eq!(
            names(&cmd, "social"),
            vec![
                "contacts",
                "event",
                "list",
                "notes",
                "publish",
                "set-contacts",
                "set-list"
            ]
        );
        assert_eq!(
            names(&cmd, "repos"),
            vec!["bind", "create", "default-branch", "get", "list", "protect"]
        );
        let repos = cmd
            .get_subcommands()
            .find(|subcommand| subcommand.get_name() == "repos")
            .expect("repos command");
        assert_eq!(names(repos, "default-branch"), vec!["get", "set"]);
        let protect = repos
            .get_subcommands()
            .find(|subcommand| subcommand.get_name() == "protect")
            .expect("repos protect command");
        let mut protect_names: Vec<String> = protect
            .get_subcommands()
            .map(|subcommand| subcommand.get_name().to_string())
            .filter(|name| name != "help")
            .collect();
        protect_names.sort();
        assert_eq!(protect_names, vec!["list", "remove", "set"]);
        assert_eq!(
            names(&cmd, "pr"),
            vec!["get", "list", "open", "status", "update"]
        );
        assert_eq!(
            names(&cmd, "patches"),
            vec!["get", "list", "send", "status"]
        );
        assert_eq!(
            names(&cmd, "projects"),
            vec![
                "add-channel",
                "add-repo",
                "create",
                "delete",
                "get",
                "list",
                "remove-repo",
                "update"
            ]
        );
        assert_eq!(
            names(&cmd, "issues"),
            vec!["assign", "create", "get", "list", "status", "unassign"]
        );
        assert_eq!(names(&cmd, "media"), vec!["get"]);
        assert_eq!(names(&cmd, "upload"), vec!["file"]);
        assert_eq!(names(&cmd, "pack"), vec!["inspect", "validate"]);
        assert_eq!(
            names(&cmd, "moderation"),
            vec![
                "audit",
                "ban",
                "reports",
                "resolve",
                "restricted",
                "timeout",
                "unban",
                "untimeout"
            ]
        );
    }

    #[test]
    fn subcommand_counts_are_stable() {
        let expected: Vec<(&str, usize)> = vec![
            ("agents", 7),
            ("asks", 5),
            ("campaigns", 2),
            ("canvas", 2),
            ("channels", 16),
            ("discovery", 1),
            ("dms", 4),
            ("emoji", 5),
            ("factory", 4),
            ("feed", 1),
            ("goals", 9),
            ("issues", 6),
            ("leads", 6),
            ("lists", 7),
            ("media", 1),
            ("messages", 8),
            ("money", 4),
            ("pack", 2),
            ("patches", 4),
            ("pay", 13),
            ("permissions", 3),
            ("pr", 5),
            ("projects", 8),
            ("reactions", 3),
            ("repos", 6),
            ("social", 7),
            ("upload", 1),
            ("users", 5),
            // Safety and unknown-send recovery are intentional owner-facing WhatsApp groups.
            ("whatsapp", 19),
            ("work", 16),
            ("workflows", 8),
        ];

        let cmd = Cli::command();
        for (group_name, expected_count) in &expected {
            let group = cmd
                .get_subcommands()
                .find(|s| s.get_name() == *group_name)
                .unwrap_or_else(|| panic!("group '{}' not found", group_name));
            let actual_count = group
                .get_subcommands()
                .filter(|s| s.get_name() != "help")
                .count();
            assert_eq!(
                actual_count, *expected_count,
                "Group '{}': expected {} subcommands, got {}",
                group_name, expected_count, actual_count
            );
        }
    }

    /// Collect all args (recursing into subcommands) whose env var name looks
    /// like a credential but does NOT have `hide_env_values` set.
    fn collect_unhidden_secret_args(cmd: &clap::Command) -> Vec<(String, String)> {
        const SECRET_PATTERNS: &[&str] = &["KEY", "SECRET", "TOKEN", "PASSWORD", "CRED", "AUTH"];

        let mut violations: Vec<(String, String)> = Vec::new();

        for arg in cmd.get_arguments() {
            if let Some(env_key) = arg.get_env() {
                let env_name = env_key.to_string_lossy().to_uppercase();
                let is_secret = SECRET_PATTERNS.iter().any(|pat| env_name.contains(pat));
                if is_secret && !arg.is_hide_env_values_set() {
                    violations.push((cmd.get_name().to_string(), env_name));
                }
            }
        }

        for sub in cmd.get_subcommands() {
            violations.extend(collect_unhidden_secret_args(sub));
        }

        violations
    }

    /// Every arg whose env var name contains KEY/SECRET/TOKEN/PASSWORD/CRED/AUTH
    /// must set `hide_env_values = true` to prevent credential leakage in --help.
    #[test]
    fn secret_env_args_hide_their_values_in_help() {
        let cmd = Cli::command();
        let violations = collect_unhidden_secret_args(&cmd);
        assert!(
            violations.is_empty(),
            "Found secret-bearing env args without hide_env_values=true. \
             Add `hide_env_values = true` to each:\n{}",
            violations
                .iter()
                .map(|(cmd, env)| format!("  command={cmd:?} env={env:?}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
    }

    // ── projects update mutation group ────────────────────────────────────────

    /// Project-channel requests accept the owner-review metadata.
    #[test]
    fn projects_add_channel_accepts_owner_review_fields() {
        assert!(Cli::try_parse_from([
            "buzz",
            "projects",
            "add-channel",
            "--home-channel",
            "11111111-1111-4111-8111-111111111111",
            "--name",
            "release-planning",
            "--visibility",
            "private",
            "--template",
            "Release team",
        ])
        .is_ok());
    }

    /// Multiple independent fields must be accepted in the same invocation.
    #[test]
    fn projects_update_multi_field_is_accepted() {
        assert!(
            Cli::try_parse_from([
                "buzz",
                "projects",
                "update",
                "my-slug",
                "--name",
                "X",
                "--description",
                "Y",
            ])
            .is_ok(),
            "--name and --description together must be accepted"
        );
    }

    /// A setter for one field and a clearer for a different field must be accepted.
    #[test]
    fn projects_update_setter_with_other_clearer_is_accepted() {
        assert!(
            Cli::try_parse_from([
                "buzz",
                "projects",
                "update",
                "my-slug",
                "--name",
                "X",
                "--clear-description",
            ])
            .is_ok(),
            "--name with --clear-description must be accepted"
        );
    }

    /// A setter and its own clearer are mutually exclusive — clap must reject this.
    #[test]
    fn projects_update_setter_with_own_clearer_is_rejected() {
        assert!(
            Cli::try_parse_from([
                "buzz",
                "projects",
                "update",
                "my-slug",
                "--name",
                "X",
                "--clear-name",
            ])
            .is_err(),
            "--name and --clear-name together must be rejected by clap"
        );
    }

    /// Providing no mutation options at all must be rejected by clap (required group).
    #[test]
    fn projects_update_no_mutation_is_rejected_by_clap() {
        // Without credentials, a valid parse would reach authentication and fail
        // with auth_error — but a clap-level rejection happens before any I/O.
        // We verify it's a clap error (not just any error) by checking the error
        // kind is not a runtime/auth failure — Cli::try_parse_from returns Err
        // immediately for argument violations.
        assert!(
            Cli::try_parse_from(["buzz", "projects", "update", "my-slug"]).is_err(),
            "update with no setters or clearers must be rejected at parse time"
        );
    }

    /// An unrecognised visibility token must be rejected by clap before any I/O.
    #[test]
    fn projects_create_invalid_visibility_is_rejected_by_clap() {
        assert!(
            Cli::try_parse_from([
                "buzz",
                "projects",
                "create",
                "my-slug",
                "--repo",
                "buzz",
                "--visibility",
                "chartreuse",
            ])
            .is_err(),
            "--visibility chartreuse must be rejected at parse time"
        );
    }

    /// An unrecognised visibility token on update must be rejected by clap before any I/O.
    #[test]
    fn projects_update_invalid_visibility_is_rejected_by_clap() {
        assert!(
            Cli::try_parse_from([
                "buzz",
                "projects",
                "update",
                "my-slug",
                "--visibility",
                "chartreuse",
            ])
            .is_err(),
            "--visibility chartreuse on update must be rejected at parse time"
        );
    }

    #[test]
    fn money_command_tree_accepts_requested_operations() {
        let channel = "11111111-1111-4111-8111-111111111111";
        let invoice = "22222222-2222-4222-8222-222222222222";
        let commands: &[&[&str]] = &[
            &["buzz", "money", "invoices", "list", "--channel", channel],
            &[
                "buzz",
                "money",
                "invoices",
                "show",
                "--channel",
                channel,
                "--invoice",
                invoice,
            ],
            &[
                "buzz",
                "money",
                "invoices",
                "issue",
                "--channel",
                channel,
                "--invoice",
                invoice,
            ],
            &[
                "buzz",
                "money",
                "invoices",
                "void",
                "--channel",
                channel,
                "--invoice",
                invoice,
                "--reason",
                "duplicate draft",
            ],
            &[
                "buzz",
                "money",
                "payments",
                "record",
                "--channel",
                channel,
                "--invoice",
                invoice,
                "--amount-minor",
                "1234",
                "--evidence-ref",
                "receipt-1",
            ],
            &[
                "buzz",
                "money",
                "adjustments",
                "create",
                "--channel",
                channel,
                "--invoice",
                invoice,
                "--adjustment-type",
                "credit-note",
                "--amount-minor",
                "100",
                "--reason",
                "scope reduced",
                "--evidence-ref",
                "credit-note-1",
            ],
            &[
                "buzz",
                "money",
                "follow-ups",
                "draft",
                "--channel",
                channel,
                "--invoice",
                invoice,
                "--content",
                "Review this balance",
            ],
            &[
                "buzz",
                "money",
                "follow-ups",
                "approve",
                "--channel",
                channel,
                "--invoice",
                invoice,
                "--follow-up",
                "33333333-3333-4333-8333-333333333333",
            ],
        ];
        for args in commands {
            assert!(
                Cli::try_parse_from(*args).is_ok(),
                "failed to parse {args:?}"
            );
        }
    }
}
