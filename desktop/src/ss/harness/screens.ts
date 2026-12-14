// The screen registry: one line per board a screen draws. Keys are `<surface>/<Board>` (ui-refs/html/<key>.html,
// ui-refs/fixtures/<key>.json). Keep it sorted. Each line loads `screens/<Name>.tsx` and takes `<Name>Screen`
// (screens.test.mjs checks this), so the file never imports a component and Node can read this list without JSX.
// The browser harness (main.tsx), the pixel check (tests/visual/ss-screens.browser.spec.ts) and the Electron harness
// (Task 10) all walk this list. One screen may serve several boards, each with its own fixture (a state per board).
import type { ComponentType } from "react";
import { addPhase6 } from "../../../tests/visual/screens.p6.ts";

/** Loads a screen component. `vm: never` lets every screen's own VM type fit in one list; the harness casts the fixture. */
export type ScreenLoader = () => Promise<ComponentType<{ vm: never }>>;

// biome-ignore format: one line per screen, so two workers adding a screen rarely touch the same line
// The Phase 1 to 5 entries, sorted by hand and tested as text (screens.test.mjs). Phase 6 entries are NOT written here.
export const SCREENS_BASE: Record<string, ScreenLoader> = {
  "admin/Accept": () => import("../screens/Accept.tsx").then((m) => m.AcceptScreen),
  "admin/AcceptExpired": () => import("../screens/Accept.tsx").then((m) => m.AcceptScreen),
  "admin/AddLead": () => import("../screens/AddLead.tsx").then((m) => m.AddLeadScreen),
  "admin/AgentsControlBanner": () => import("../screens/TestMode.tsx").then((m) => m.TestModeScreen),
  "admin/AgentsControlTestMode": () => import("../screens/TestMode.tsx").then((m) => m.TestModeScreen),
  "admin/Application": () => import("../screens/Application.tsx").then((m) => m.ApplicationScreen),
  "admin/Applications": () => import("../screens/Applications.tsx").then((m) => m.ApplicationsScreen),
  "admin/Batch": () => import("../screens/DailyList.tsx").then((m) => m.DailyListScreen),
  "admin/Campaign": () => import("../screens/Campaign.tsx").then((m) => m.CampaignScreen),
  "admin/Campaigns": () => import("../screens/Campaigns.tsx").then((m) => m.CampaignsScreen),
  "admin/Client": () => import("../screens/Client.tsx").then((m) => m.ClientScreen),
  "admin/ClientAccounts": () => import("../screens/SetupAccounts.tsx").then((m) => m.SetupAccountsScreen),
  "admin/Clients": () => import("../screens/Clients.tsx").then((m) => m.ClientsScreen),
  "admin/Commission": () => import("../screens/Commission.tsx").then((m) => m.CommissionScreen),
  "admin/Computer": () => import("../screens/Computer.tsx").then((m) => m.ComputerScreen),
  "admin/ConnCloudflare": () => import("../screens/ConnCloudflare.tsx").then((m) => m.ConnCloudflareScreen),
  "admin/ConnGitHub": () => import("../screens/ConnGitHub.tsx").then((m) => m.ConnGitHubScreen),
  "admin/ConnWhatsApp": () => import("../screens/ConnWhatsApp.tsx").then((m) => m.ConnWhatsAppScreen),
  "admin/ConnWhatsAppAdd": () => import("../screens/ConnWhatsAppAdd.tsx").then((m) => m.ConnWhatsAppAddScreen),
  "admin/Connections": () => import("../screens/Connections.tsx").then((m) => m.ConnectionsScreen),
  "admin/ConnectionsLater": () => import("../screens/Connections.tsx").then((m) => m.ConnectionsScreen),
  "admin/Credits": () => import("../screens/RevenueCredits.tsx").then((m) => m.RevenueCreditsScreen),
  "admin/Entrepreneur": () => import("../screens/Entrepreneur.tsx").then((m) => m.EntrepreneurScreen),
  "admin/Entrepreneurs": () => import("../screens/Entrepreneurs.tsx").then((m) => m.EntrepreneursScreen),
  "admin/FirstRun": () => import("../screens/FirstRun.tsx").then((m) => m.FirstRunScreen),
  "admin/FirstRunUnhealthy": () => import("../screens/FirstRun.tsx").then((m) => m.FirstRunScreen),
  "admin/Industry": () => import("../screens/DiscoveryIndustry.tsx").then((m) => m.DiscoveryIndustryScreen),
  "admin/Invite": () => import("../screens/Invite.tsx").then((m) => m.InviteScreen),
  "admin/InviteAdmin": () => import("../screens/InviteAdmin.tsx").then((m) => m.InviteAdminScreen),
  "admin/Lead": () => import("../screens/Lead.tsx").then((m) => m.LeadScreen),
  "admin/Leads": () => import("../screens/DiscoveryHome.tsx").then((m) => m.DiscoveryHomeScreen),
  "admin/LeadsList": () => import("../screens/LeadsList.tsx").then((m) => m.LeadsListScreen),
  "admin/Leaving": () => import("../screens/RevenueLeaving.tsx").then((m) => m.RevenueLeavingScreen),
  "admin/Main": () => import("../screens/Home.tsx").then((m) => m.HomeScreen),
  "admin/Messages": () => import("../screens/Messages.tsx").then((m) => m.MessagesScreen),
  "admin/Needs": () => import("../screens/Needs.tsx").then((m) => m.NeedsScreen),
  "admin/NewCampaign": () => import("../screens/NewCampaign.tsx").then((m) => m.NewCampaignScreen),
  "admin/Outreach": () => import("../screens/Outreach.tsx").then((m) => m.OutreachScreen),
  "admin/Payment": () => import("../screens/Payment.tsx").then((m) => m.PaymentScreen),
  "admin/Payments": () => import("../screens/Revenue.tsx").then((m) => m.RevenueScreen),
  "admin/Payouts": () => import("../screens/Payouts.tsx").then((m) => m.PayoutsScreen),
  "admin/Pipeline": () => import("../screens/Pipeline.tsx").then((m) => m.PipelineScreen),
  "admin/PostQueue": () => import("../screens/PostQueue.tsx").then((m) => m.PostQueueScreen),
  "admin/Posts": () => import("../screens/Posts.tsx").then((m) => m.PostsScreen),
  "admin/PreviewReview": () => import("../screens/PreviewReview.tsx").then((m) => m.PreviewReviewScreen),
  "admin/Previews": () => import("../screens/Previews.tsx").then((m) => m.PreviewsScreen),
  "admin/Profile": () => import("../screens/Profile.tsx").then((m) => m.ProfileScreen),
  "admin/Requests": () => import("../screens/Requests.tsx").then((m) => m.RequestsScreen),
  "admin/Roles": () => import("../screens/Roles.tsx").then((m) => m.RolesScreen),
  "admin/Settings": () => import("../screens/SettingsPlans.tsx").then((m) => m.SettingsPlansScreen),
  "admin/SettingsAddons": () => import("../screens/SettingsAddons.tsx").then((m) => m.SettingsAddonsScreen),
  "admin/SettingsBiz": () => import("../screens/SettingsBiz.tsx").then((m) => m.SettingsBizScreen),
  "admin/SettingsGuide": () => import("../screens/SettingsGuide.tsx").then((m) => m.SettingsGuideScreen),
  "admin/SettingsLog": () => import("../screens/ActivityLog.tsx").then((m) => m.ActivityLogScreen),
  "admin/SettingsMsgs": () => import("../screens/SettingsMessages.tsx").then((m) => m.SettingsMessagesScreen),
  "admin/SettingsNumbers": () => import("../screens/SettingsNumbers.tsx").then((m) => m.SettingsNumbersScreen),
  "admin/SettingsPay": () => import("../screens/SettingsPay.tsx").then((m) => m.SettingsPayScreen),
  "admin/SettingsPayfast": () => import("../screens/SettingsPayfast.tsx").then((m) => m.SettingsPayfastScreen),
  "admin/SettingsPeople": () => import("../screens/People.tsx").then((m) => m.PeopleScreen),
  "admin/SettingsTeam": () => import("../screens/SettingsTeam.tsx").then((m) => m.SettingsTeamScreen),
  "admin/Setup": () => import("../screens/SetupGoingLive.tsx").then((m) => m.SetupGoingLiveScreen),
  "admin/Setups": () => import("../screens/SetupAddOns.tsx").then((m) => m.SetupAddOnsScreen),
  "admin/SignIn": () => import("../screens/SignIn.tsx").then((m) => m.SignInScreen),
  "admin/SignInExpired": () => import("../screens/SignIn.tsx").then((m) => m.SignInScreen),
  "admin/SignInSent": () => import("../screens/SignIn.tsx").then((m) => m.SignInScreen),
  "admin/StopList": () => import("../screens/StopList.tsx").then((m) => m.StopListScreen),
  "admin/Support": () => import("../screens/Support.tsx").then((m) => m.SupportScreen),
  "admin/TrialReview": () => import("../screens/TrialReview.tsx").then((m) => m.TrialReviewScreen),
  "admin/TypeDetails": () => import("../screens/TypeDetails.tsx").then((m) => m.TypeDetailsScreen),
};

// Phase 6 adds its boards in desktop/tests/visual/p6/*.screens.ts (see screens.p6.ts). This is the list everyone walks: the
// two joined and sorted. A key written in both places throws here, at load, naming both files.
export const SCREENS: Record<string, ScreenLoader> = addPhase6(SCREENS_BASE);

/**
 * Only for a board whose screen is not the first `body > div`: the board element the screen draws, as a selector
 * (and `nth` when several match). Most screens need no entry.
 * A screen that draws only a PART of a board (a crop) has its own registry key and says which board it crops:
 * `board` is the board file name in the same surface folder (default: the key's own name), `selector` the board
 * element, and `shot` the element of the rendered screen to compare it with (default: the whole screen), so the
 * screen may also draw other parts that the crop leaves out.
 */
export const REF_SELECTORS: Record<
  string,
  { selector: string; nth?: number; board?: string; shot?: string }
> = {
  "admin/AgentsControlBanner": {
    board: "AgentsControl",
    selector: "main > div:first-child a",
    shot: '[data-crop="banner"]',
  },
  "admin/AgentsControlTestMode": {
    board: "AgentsControl",
    selector: 'section:has(h2:text-is("Test mode"))',
    shot: '[data-crop="testMode"]',
  },
};
