//! The three admin roles and the nine things an admin can be allowed to do.
//!
//! The matrix is the Roles board: Everything may do all nine, Run the day the first four,
//! See money only the revenue view. It is a pure function so the server, the screens and the
//! tests all read one source.

use serde::{Deserialize, Serialize};

/// What an admin may do. The order is the order of the Roles board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// See Home, the pipeline and what needs a person.
    SeeHomePipelineNeeds,
    /// Approve the daily list.
    ApproveDailyList,
    /// Check previews and answer chats.
    CheckPreviewsAnswerChats,
    /// Approve entrepreneurs.
    ApproveEntrepreneurs,
    /// See revenue.
    SeeRevenue,
    /// Approve payouts and refunds.
    ApprovePayoutsRefunds,
    /// Change prices and commission.
    ChangePricesCommission,
    /// Change agent instructions (and what the computers do).
    ChangeAgentInstructions,
    /// Connect accounts and invite admins (and change admin roles).
    ConnectAccountsInviteAdmins,
}

impl Permission {
    /// Every permission, in board order.
    pub const ALL: [Permission; 9] = [
        Permission::SeeHomePipelineNeeds,
        Permission::ApproveDailyList,
        Permission::CheckPreviewsAnswerChats,
        Permission::ApproveEntrepreneurs,
        Permission::SeeRevenue,
        Permission::ApprovePayoutsRefunds,
        Permission::ChangePricesCommission,
        Permission::ChangeAgentInstructions,
        Permission::ConnectAccountsInviteAdmins,
    ];

    /// The wire name (snake_case), the same text serde uses.
    pub fn as_str(self) -> &'static str {
        match self {
            Permission::SeeHomePipelineNeeds => "see_home_pipeline_needs",
            Permission::ApproveDailyList => "approve_daily_list",
            Permission::CheckPreviewsAnswerChats => "check_previews_answer_chats",
            Permission::ApproveEntrepreneurs => "approve_entrepreneurs",
            Permission::SeeRevenue => "see_revenue",
            Permission::ApprovePayoutsRefunds => "approve_payouts_refunds",
            Permission::ChangePricesCommission => "change_prices_commission",
            Permission::ChangeAgentInstructions => "change_agent_instructions",
            Permission::ConnectAccountsInviteAdmins => "connect_accounts_invite_admins",
        }
    }
}

/// An admin's role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Everything, including admins and connections.
    Everything,
    /// Runs the day: the daily list, previews, chats and entrepreneurs.
    RunTheDay,
    /// Sees the money and nothing else.
    SeeMoney,
}

impl Role {
    /// Every role, in board order.
    pub const ALL: [Role; 3] = [Role::Everything, Role::RunTheDay, Role::SeeMoney];

    /// The text stored in the database and sent over the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Everything => "everything",
            Role::RunTheDay => "run_the_day",
            Role::SeeMoney => "see_money",
        }
    }

    /// Read the stored text back. Anything else is `None` (never a default role).
    pub fn parse(text: &str) -> Option<Role> {
        Role::ALL.into_iter().find(|r| r.as_str() == text)
    }

    /// Whether this role holds `permission`.
    pub fn allows(self, permission: Permission) -> bool {
        use Permission::*;
        match self {
            Role::Everything => true,
            Role::RunTheDay => matches!(
                permission,
                SeeHomePipelineNeeds
                    | ApproveDailyList
                    | CheckPreviewsAnswerChats
                    | ApproveEntrepreneurs
            ),
            Role::SeeMoney => permission == SeeRevenue,
        }
    }

    /// The permissions this role holds, in board order.
    pub fn permissions(self) -> Vec<Permission> {
        Permission::ALL
            .into_iter()
            .filter(|p| self.allows(*p))
            .collect()
    }

    /// Whether moving from `self` to `to` would give the admin a permission they do not hold now.
    pub fn is_raised_by(self, to: Role) -> bool {
        Permission::ALL
            .into_iter()
            .any(|p| to.allows(p) && !self.allows(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_matrix_matches_roles_board() {
        use Permission::*;
        let run_the_day = [
            SeeHomePipelineNeeds,
            ApproveDailyList,
            CheckPreviewsAnswerChats,
            ApproveEntrepreneurs,
        ];
        for p in Permission::ALL {
            assert!(Role::Everything.allows(p));
            assert_eq!(Role::RunTheDay.allows(p), run_the_day.contains(&p));
            assert_eq!(Role::SeeMoney.allows(p), p == SeeRevenue);
        }
    }

    #[test]
    fn there_are_nine_permissions_with_unique_names() {
        let mut names: Vec<_> = Permission::ALL.iter().map(|p| p.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 9);
        for p in Permission::ALL {
            let json = serde_json::to_string(&p).unwrap();
            assert_eq!(json, format!("\"{}\"", p.as_str()));
        }
    }

    #[test]
    fn role_text_round_trips_and_unknown_text_is_refused() {
        for r in Role::ALL {
            assert_eq!(Role::parse(r.as_str()), Some(r));
            assert_eq!(
                serde_json::to_string(&r).unwrap(),
                format!("\"{}\"", r.as_str())
            );
        }
        assert_eq!(Role::parse("Everything"), None);
        assert_eq!(Role::parse(""), None);
        assert_eq!(Role::parse("owner"), None);
    }

    #[test]
    fn raising_means_gaining_a_permission() {
        assert!(Role::RunTheDay.is_raised_by(Role::Everything));
        assert!(Role::SeeMoney.is_raised_by(Role::RunTheDay));
        assert!(Role::RunTheDay.is_raised_by(Role::SeeMoney));
        assert!(!Role::Everything.is_raised_by(Role::SeeMoney));
        assert!(!Role::RunTheDay.is_raised_by(Role::RunTheDay));
    }
}
