import type { BrowserChromeVm } from "../BrowserShell.vm.ts";

// admin/BrowserSites: the sites the agents use, how far they may go on each, and how trust is earned. Plain data.

/** What agents may do on a site. */
export type AgentsMay =
  | "prepare_you_approve"
  | "buy_from_balance"
  | "read_only";

export type SiteRowVm = {
  id: string;
  /** "Meta Business Suite". */
  label: string;
  /** The agents that use it: "Publisher", "Scout, Designer". */
  usedBy: string;
  agentsMay: AgentsMay;
  /** The most an agent does on it in an hour; null is no limit. */
  hourly: number | null;
};

/** A site that needs a sign-in: who is signed in and how the sign-in is. */
export type SignedInSiteVm = SiteRowVm & {
  /** The account signed in. */
  signedInAs: string;
  /** How the sign-in is. Only "good" is drawn. */
  signIn: "good";
};

export type TrustScope = "scheduling" | "anything";

export type EarnTrustVm = {
  /** Approvals with no change before an agent stops asking on a site. */
  afterApprovals: number;
  scope: TrustScope;
  /** One mistake takes the trust back. */
  oneMistakeTakesItBack: boolean;
};

export type SitesVm = BrowserChromeVm & {
  signedIn: SignedInSiteVm[];
  noSignIn: SiteRowVm[];
  clientPages: {
    facebookPages: number;
    instagram: { have: number; of: number };
    passwordsHeld: "none";
  };
  earnTrust: EarnTrustVm;
  signInsLive: "on_this_computer_locked";
  agentsCanReadPasswords: "never";
};

/** What a person has changed. Only the fields that changed are present. */
export type SitesPatch = { earnTrust?: Partial<EarnTrustVm> };

/** The most approvals a person can set; the field takes a whole number from 1 to this. */
export const MAX_AFTER_APPROVALS = 999;

/** "20" as typed: a whole number from 1 to 999, or undefined. */
export function parseApprovals(text: string): number | undefined {
  const trimmed = text.trim();
  if (!/^\d{1,3}$/.test(trimmed)) return undefined;
  const value = Number(trimmed);
  return value >= 1 && value <= MAX_AFTER_APPROVALS ? value : undefined;
}
