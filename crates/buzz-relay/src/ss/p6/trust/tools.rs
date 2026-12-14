//! The tools grid of the Agents screen: 14 things an agent can do by 7 agents.
//!
//! Each cell reads "yes", "asks" (it asks you first) or "no". Most cells are fixed. A cell that
//! reads "asks" because of a kind of ask that can be trusted follows the live trust mode: trusted
//! reads "yes", anything else reads "asks". Refunds stay "asks" whatever the mode, because a refund
//! over the line always asks.
//!
//! The rows, their order and the fixed cells are the AgentTools board; at the starting modes the
//! grid is exactly the board (a test compares it with the board's fixture).

use ss_p6_rules::trust::{ApprovalType, Mode};

/// The seven agents, in the board's column order.
pub(super) const AGENTS: [&str; 7] = [
    "scout",
    "messenger",
    "designer",
    "support",
    "success",
    "publisher",
    "bookkeeper",
];

/// What a cell is before the live trust mode is applied.
#[derive(Debug, Clone, Copy)]
pub(super) enum Cell {
    Yes,
    No,
    /// Always asks first.
    Asks,
    /// Reads "yes" when this kind of ask is trusted, "asks" otherwise.
    Follows(ApprovalType),
}

use Cell::{Asks, Follows, No, Yes};

/// One row of the grid: a stable key, the board's label and one cell per agent.
pub(super) struct ToolRow {
    pub key: &'static str,
    pub label: &'static str,
    pub cells: [Cell; 7],
}

/// The 14 rows, in the board's order.
pub(super) const ROWS: [ToolRow; 14] = [
    ToolRow {
        key: "search_google_maps",
        label: "Search Google Maps",
        cells: [Yes, No, No, No, No, No, No],
    },
    ToolRow {
        key: "send_whatsapp_offer",
        label: "Send a WhatsApp offer",
        cells: [No, Follows(ApprovalType::DailyListSend), No, No, No, No, No],
    },
    ToolRow {
        key: "send_whatsapp_notice",
        label: "Send a WhatsApp notice",
        cells: [No, Yes, No, Yes, Yes, No, Yes],
    },
    ToolRow {
        key: "chat_in_app",
        label: "Chat in the app",
        cells: [No, Yes, No, Yes, Yes, No, No],
    },
    ToolRow {
        key: "build_on_canvas",
        label: "Build on the design canvas",
        cells: [No, No, Yes, No, No, Yes, No],
    },
    ToolRow {
        key: "save_website_changes",
        label: "Save website changes, GitHub",
        cells: [No, No, Yes, No, No, Yes, No],
    },
    ToolRow {
        key: "put_website_live",
        label: "Put a website live, Cloudflare",
        cells: [No, No, Yes, No, No, No, No],
    },
    ToolRow {
        key: "point_address",
        label: "Point an address, Cloudflare",
        cells: [No, No, Yes, No, No, No, No],
    },
    ToolRow {
        key: "buy_address",
        label: "Buy an address, from the balance",
        cells: [No, No, Follows(ApprovalType::AddressBuy), No, No, No, No],
    },
    ToolRow {
        key: "stock_photos",
        label: "Stock photos",
        cells: [No, No, Yes, No, No, Yes, No],
    },
    ToolRow {
        key: "use_browser",
        label: "Use the browser",
        cells: [
            Yes,
            No,
            Yes,
            No,
            Follows(ApprovalType::ReviewReply),
            Follows(ApprovalType::PostsSchedule),
            No,
        ],
    },
    ToolRow {
        key: "charge_payfast",
        label: "Charge a client, PayFast",
        cells: [No, No, No, No, No, No, Yes],
    },
    ToolRow {
        key: "refund_client",
        label: "Refund a client",
        cells: [No, No, No, No, No, No, Asks],
    },
    ToolRow {
        key: "send_email",
        label: "Send email",
        cells: [No, No, No, No, No, No, Yes],
    },
];

/// The word a cell shows, given a way to look up the live mode of a kind.
pub(super) fn word(cell: Cell, mode_of: impl Fn(ApprovalType) -> Mode) -> &'static str {
    match cell {
        Yes => "yes",
        No => "no",
        Asks => "asks",
        Follows(kind) => {
            if mode_of(kind) == Mode::Trusted {
                "yes"
            } else {
                "asks"
            }
        }
    }
}
