import type { Page } from "@playwright/test";
import { bytesToHex } from "@noble/hashes/utils.js";
import { generateSecretKey, getPublicKey } from "nostr-tools/pure";
import realTemplateSeed from "../fixtures/whatsapp/wa-templates.json" with {
  type: "json",
};

import { installMockBridge } from "./bridge";
import {
  installWhatsAppNumbersMock,
  type WhatsAppNumbersMockOptions,
} from "./whatsappNumbersMock";
import {
  REFERENCE_AGENTS,
  REFERENCE_CHANNEL_IDS,
  REFERENCE_PROSPECT_IDS,
} from "../../src/testing/e2eReferenceWorkspace";
import { canManageWhatsAppContact } from "../../src/features/whatsapp-outreach/whatsappContactAccess";
import {
  cedarCafeLeadRecord,
  planeTreeCustomerRecord,
} from "../../src/testing/cofounderCustomerFixtures";
import type {
  AiPlanReservePreference,
  AiPlanUsage,
} from "../../src/shared/api/aiPlanUsage";

declare global {
  interface Window {
    __BUZZ_E2E_WHATSAPP_STATE__?: {
      commands: Array<{ kind: number; body: Record<string, unknown> }>;
      connectCalls: number;
      holdConnect?: boolean;
      releaseConnect?: () => void;
      notContactedCalls?: number;
    };
  }
}

export const OUTREACH_CHANNEL_ID = "e2e-whatsapp-outreach-channel";
export const WHATSAPP_BATCH_ID = "e2e-whatsapp-batch";
export const WHATSAPP_SECOND_BATCH_ID = "e2e-whatsapp-batch-second";
export const WHATSAPP_DECIDED_BATCH_ID = "0b2fdeca-0000-4000-8000-000000000018";
export const PLANE_TREE_WA_ID = "27821237135";
export const PLANE_TREE_LEAD_ID = REFERENCE_PROSPECT_IDS["form-field"];
const PLANE_TREE_REPLY_WINDOW_CLOSES_AT = new Date(
  Date.now() + 21 * 60 * 60 * 1000,
).toISOString();
export const CORNER_COTTAGE_WA_ID = "27725551188";
export const JACARANDA_WA_ID = "27821234410";
export const JACARANDA_LEAD_ID = REFERENCE_PROSPECT_IDS.stillroom;
export const LAVENDER_HILL_WA_ID = "27795552241";
export const GREEN_SHUTTER_WA_ID = "27605553422";
export const OAKLEAF_WA_ID = "27655551175";
export const QUIET_OWL_WA_ID = "27684441106";
export const QUEUED_LEAD_WA_ID = "27794441101";
const E2E_SELF_PUBKEY = "deadbeef".repeat(8);
/** A second person who can be given a call (an admin), beside the signed-in owner. */
export const E2E_CALL_CLOSER_PUBKEY = "c0ffee11".repeat(8);
export const E2E_CALL_CLOSER_NAME = "Zaina Ramadhani";
/** The agent that designs in the design pipeline specs. */
export const E2E_DESIGNER_PUBKEY = "d3516e51".repeat(8);
export const E2E_DESIGNER_NAME = "Designer";
/** A second agent in Outreach, so the picker has a real choice. */
export const E2E_OTHER_DESIGNER_PUBKEY = "0ddc0de5".repeat(8);
export const E2E_OTHER_DESIGNER_NAME = "Sketcher";
/** Company agents on this Mac for the out-of-the-box designer proofs. */
export const E2E_BRAND_HEAD_PUBKEY = "b2a4d0e1".repeat(8);
export const E2E_BRAND_HEAD_NAME = "Head of Brand";
export const E2E_CODEX_AGENT_PUBKEY = "c0dec0de".repeat(8);
export const E2E_CODEX_AGENT_NAME = "Codex helper";
export const E2E_CANVAS_URL =
  "https://claude.ai/artifact/3kFW6r8q6B3i8ZeK7DT25F";
export const E2E_SITE_URL = "https://red-fern.signalstory.co.za";
export const WAITING_DESIGN_WA_ID = "27711110001";
export const DESIGNING_WA_ID = "27711110002";
export const FAILED_DESIGN_WA_ID = "27711110003";
export const READY_DESIGN_WA_ID = "27711110004";
export const HOSTING_DESIGN_WA_ID = "27711110005";
export const HOST_FAILED_DESIGN_WA_ID = "27711110006";
export const ONLINE_DESIGN_WA_ID = "27711110007";
export const SHOWN_DESIGN_WA_ID = "27711110008";

function deskCustomerRecordMock() {
  const companyRelaySecret = generateSecretKey();
  const planeTreeRecord = planeTreeCustomerRecord({
    scoutPubkey: REFERENCE_AGENTS.scout.pubkey,
    ayaPubkey: REFERENCE_AGENTS.aya.pubkey,
    ownerPubkey: E2E_SELF_PUBKEY,
  });
  planeTreeRecord.partyId = PLANE_TREE_LEAD_ID;
  planeTreeRecord.leadId = PLANE_TREE_LEAD_ID;
  const cornerCottageRecord = cedarCafeLeadRecord({
    scoutPubkey: REFERENCE_AGENTS.scout.pubkey,
    ayaPubkey: REFERENCE_AGENTS.aya.pubkey,
    ownerPubkey: E2E_SELF_PUBKEY,
  });
  cornerCottageRecord.partyId = REFERENCE_PROSPECT_IDS["sunday-edit"];
  cornerCottageRecord.leadId = REFERENCE_PROSPECT_IDS["sunday-edit"];
  cornerCottageRecord.displayName = "Corner Cottage Parkhurst";
  return {
    relaySelf: getPublicKey(companyRelaySecret),
    companyMemberRelayPrivateKeyHex: bytesToHex(companyRelaySecret),
    companyCustomerRecords: [planeTreeRecord, cornerCottageRecord],
    cofounderSettings: {
      enabled: true,
      moneyPreference: "cheapest_first" as const,
      approvalSwitches: {
        approveEveryHire: false,
        approvePlaybookChanges: false,
        approveEveryDiscoveryCampaign: false,
      },
    },
  };
}

export type WhatsAppProofTheme = "light" | "dark";
export type WhatsAppMockActor = {
  businessName?: string;
  connected?: boolean;
  relayRole?: "owner" | "admin" | "member" | null;
  profileIsAgent?: boolean;
  profileOwnerPubkey?: string | null;
  workspaceName?: string;
  /** Seed the approved desk states without changing legacy inbox fixtures. */
  deskFixture?: boolean;
  /**
   * Seed leads in the design pipeline. `core` is one lead each in Approved for Design, Design
   * Ready, Ready to Show and Shown. `all` also holds every status line of the flow.
   */
  designFixture?: "core" | "all";
  /** No agent is in the Outreach channel, so nobody can be picked to design. */
  noDesigners?: boolean;
  /**
   * The company's own agents on this Mac: a Head of Brand (Claude, not in Outreach), a Codex
   * helper (not in Outreach) and Sketcher (Claude, already in Outreach). Replaces the Outreach
   * designers list, which then holds only Sketcher. The relay accepts the Head of Brand as a
   * designer once an agent has been added to the Outreach channel.
   */
  designAgents?: boolean;
  /** This many extra contacts in Contacted, so the Pipeline is proved with a long column. */
  bulkContacted?: number;
  /** Every mock relay call (query and command) waits this long, like a real round trip. */
  relayLatencyMs?: number;
  /** The relay refuses every stage move with this message. */
  rejectContactMoves?: string;
  /** Relay-owned candidates returned by the new Pipeline query. */
  notContactedLeads?: readonly {
    leadId: string;
    businessName: string;
    phone: string;
    website?: string | null;
    logoUrl?: string | null;
    placePhotoUrl?: string | null;
    listNames?: readonly string[];
  }[];
  /** Simulate a relay release that predates the Not contacted query. */
  notContactedUnsupported?: boolean;
  /** Seed owner-only outreach safety and unknown-send recovery states. */
  outreachSafetyFixture?: boolean;
  /** Make optional safety queries behave like an older relay that has no endpoint. */
  outreachSafetyUnsupported?: boolean;
  /** Seed one approved, unsent contact for Pipeline queue proofs. */
  queuedFixture?: boolean;
  /** A plain relay member can see an open Outreach channel without membership. */
  outreachChannelMember?: boolean;
  /** Seed definite Meta payment failures that an owner can recover. */
  paymentRetryCount?: number;
  /** Keep the failed subset separate from the total work waiting behind a pause. */
  paymentFailedCount?: number;
  /** Seed Meta's recipient engagement refusal (131049) and its delayed-retry affordance. */
  engagementLimit?: boolean;
  /**
   * Sending is held by Meta's RED quality rating, with this many messages waiting. Nothing
   * the owner can press lifts it. Also seeds undelivered messages and a long batch note on
   * the queued contact, the way a real busy desk looks.
   */
  qualityStop?: number;
  /** Make the relay refuse a manual owner pause command. */
  rejectSendingPause?: boolean;
  /**
   * Several WhatsApp numbers (see whatsappNumbersMock.ts). Left out, the company keeps the one
   * number every older fixture has, exactly as a relay from before several numbers answers.
   */
  numbers?: WhatsAppNumbersMockOptions;
  /** Safe normalized plan usage for AI plan reserve UI tests. */
  aiPlanUsage?: AiPlanUsage[];
  /** Initial local preference for AI plan reserve UI tests. */
  aiPlanReservePreference?: AiPlanReservePreference;
  batchVariant?:
    | "decided-card-pending"
    | "decided-card-approved"
    | "decided-card-rejected"
    | "decided-card-sent"
    | "decided-card-missing";
};

export async function setWhatsAppProofTheme(
  page: Page,
  theme: WhatsAppProofTheme,
  businessName = "Horizon Labs",
) {
  const relayUrl = (
    process.env.BUZZ_E2E_RELAY_URL ?? "http://localhost:3000"
  ).replace(/^http/u, "ws");
  await page.emulateMedia({ colorScheme: theme });
  await page.addInitScript(
    ({ selectedTheme, scopedRelayUrl, selectedBusinessName }) => {
      const themeName = selectedTheme === "dark" ? "buzz-dark" : "buzz";
      const pubkey = "deadbeef".repeat(8);
      // Appearance snapshots are newer durable preferences than the theme key.
      // Clear prior-run snapshots and the synchronous CSS cache so each proof
      // theme is applied from the scoped preference below.
      for (const key of Object.keys(window.localStorage)) {
        if (key.startsWith("colony.appearance.v1:")) {
          window.localStorage.removeItem(key);
        }
      }
      window.localStorage.removeItem("buzz-theme-cache");
      window.localStorage.setItem("buzz-theme", themeName);
      window.localStorage.setItem("buzz-follow-system", "false");
      window.localStorage.setItem("buzz-accent-color", "#5B45BE");
      window.localStorage.setItem(
        `buzz-community-theme.v1:${pubkey}:${encodeURIComponent(scopedRelayUrl)}`,
        JSON.stringify({
          version: 1,
          theme: themeName,
          accent: "#5B45BE",
          followSystem: false,
        }),
      );

      const communities = JSON.parse(
        window.localStorage.getItem("buzz-communities") ?? "[]",
      ) as Array<{
        id?: string;
        name?: string;
      }>;
      const activeId = window.localStorage.getItem("buzz-active-community-id");
      const active =
        communities.find((community) => community.id === activeId) ??
        communities[0];
      if (active) {
        active.name = selectedBusinessName;
        window.localStorage.setItem(
          "buzz-communities",
          JSON.stringify(communities),
        );
      }
    },
    {
      selectedTheme: theme,
      scopedRelayUrl: relayUrl,
      selectedBusinessName: businessName,
    },
  );
}

const templateTitles: Record<string, string> = {
  hl_vb: "Built a site for you",
  hl_hs_v1: "Has a website: open to a chat?",
  hl_hs_v2: "Has a website: refresh on your radar?",
  hl_hs_v3: "Has a website: short and friendly",
  hl_ns_v1: "No website: full offer",
  hl_ns_v2: "No website: worth a quick chat?",
  hl_ns_v3: "No website: I run Horizon Labs",
  hl_ns_v4: "No website: like to explore?",
  hl_ns_v5: "No website: get set up online",
  hl_fu_v1: "Follow-up: no pressure",
  hl_fu_v2: "Follow-up: checking in",
  hl_pay: "Deposit payment link",
};
const templates = realTemplateSeed
  .filter((template) => template.name.startsWith("hl_"))
  .map((template) => {
    const slots = [...template.body.matchAll(/\{\{(\d+)\}\}/gu)].reduce(
      (highest, match) => Math.max(highest, Number(match[1])),
      0,
    );
    return [
      template.name,
      templateTitles[template.name] ?? template.name.replaceAll("_", " "),
      template.category,
      slots,
      template.body,
      template.buttons,
    ] as const;
  });

const visualBatchLeads = [
  [
    "Jacaranda Lane Guesthouse",
    "+27 82 123 4410",
    "stillroom",
    "jacaranda-lane",
  ],
  ["Koppie View Lodge", "+27 71 555 2286", "north-note", "koppie-view"],
  [
    "The Seventh Street Rooms",
    "+27 83 555 9031",
    "studio-local",
    "seventh-street",
  ],
  [
    "Bramble & Brick Guesthouse",
    "+27 72 555 5517",
    "woven-living",
    "bramble-brick",
  ],
  ["Leafy Stoep Guesthouse", "+27 84 555 1173", "little-kin", "leafy-stoep"],
  ["The Quiet Owl B&B", "+27 76 555 3842", null, "quiet-owl"],
  ["Marigold House", "+27 77 555 6604", "marigold-house", "marigold-house"],
  [
    "Melville Hill Cottages",
    "+27 84 555 7013",
    "melville-hill-cottages",
    "melville-hill-cottages",
  ],
  [
    "Corner Cottage Parkhurst",
    "+27 72 555 1188",
    "sunday-edit",
    "corner-cottage",
  ],
  [
    "Lavender Hill Guesthouse",
    "+27 79 555 2241",
    "gather-house",
    "lavender-hill",
  ],
  [
    "The Green Shutter B&B",
    "+27 60 555 3422",
    "common-ground",
    "green-shutter",
  ],
  ["Oakleaf Rooms", "+27 65 555 1175", "clay-collective", "oakleaf"],
  ["44 Stanley Stay", "+27 67 555 9453", null, "44-stanley"],
  ["Milpark House", "+27 61 555 1166", null, "milpark-house"],
  ["Richmond Avenue B&B", "+27 62 555 0391", null, "richmond-avenue"],
  [
    "Emmarentia Gardens Guesthouse",
    "+27 76 555 1084",
    null,
    "emmarentia-gardens",
  ],
  ["Brixton View Rooms", "+27 73 555 4827", null, "brixton-view"],
  ["Crosby House Guest Lodge", "+27 78 555 6204", null, "crosby-house"],
] as const;

const hlVbBody = String(
  templates.find(([name]) => name === "hl_vb")?.[4] ?? "",
);
const visualBatchContacts = visualBatchLeads.map(
  ([displayName, e164, leadSlug]) => ({
    waId: e164.replace(/\D/gu, ""),
    e164,
    displayName,
    leadId: leadSlug
      ? REFERENCE_PROSPECT_IDS[leadSlug as keyof typeof REFERENCE_PROSPECT_IDS]
      : null,
    ownerPubkey: null,
    threadRootEventId: null,
    lastInboundAt: null,
    windowOpen: false,
    windowClosesAt: null,
    optedOut: false,
    paused: false,
    pauseReason: null,
    unanswered: false,
  }),
);
const visualBatchRows = visualBatchLeads.map(
  ([_displayName, to, leadSlug, slug], idx) => {
    const materialLink = `https://preview.horizonlabs.example/${slug}/`;
    const params = ["guesthouses", "Melville", materialLink];
    const preview = hlVbBody
      .replace("{{1}}", params[0])
      .replace("{{2}}", params[1])
      .replace("{{3}}", params[2]);
    return {
      idx,
      to,
      leadId: leadSlug
        ? REFERENCE_PROSPECT_IDS[
            leadSlug as keyof typeof REFERENCE_PROSPECT_IDS
          ]
        : null,
      params,
      preview,
      state: "ready",
      skipReason: null,
    };
  },
);
const visualBatch = {
  contacts: visualBatchContacts,
  rows: visualBatchRows,
  materialLinks: visualBatchLeads.map(
    ([, , , slug]) => `https://preview.horizonlabs.example/${slug}/`,
  ),
};

const fixture = {
  status: {
    connected: true,
    connectionId: "e2e-whatsapp-connection",
    displayPhoneNumber: "+27 61 534 0627",
    verifiedName: "Horizon Labs",
    quality: "GREEN",
    phoneStatus: "CONNECTED",
    dailyNewChatCap: 30,
    newChatsSentToday: 12,
    accountRetryCount: 0,
    sendHealth: null,
    healthSummary: { notDeliveredByMeta: 0 },
    sendingPaused: false,
    pauseReason: null,
    ownerPaused: false,
    ownerPausedBy: null,
    ownerPausedAt: null,
    issues: [],
    outreachChannelId: OUTREACH_CHANNEL_ID,
    templatesSyncedAt: "2026-10-29T08:00:00+02:00",
    webhookUrl: "https://relay.example/hooks/whatsapp/e2e",
    templates: templates.map(
      ([name, title, category, slots, body, labels]) => ({
        title,
        name,
        proposedTitle: null,
        titleCustom: true,
        language: "en",
        category,
        status: "APPROVED",
        body,
        slots,
        buttons: labels.map((text) => ({ type: "QUICK_REPLY", text })),
      }),
    ),
  },
  contacts: [
    {
      waId: PLANE_TREE_WA_ID,
      e164: "+27 82 123 7135",
      displayName: "Thandeka",
      profileName: "Thandeka",
      businessName: "Plane Tree Guesthouse",
      website: "https://form-field.example",
      leadId: PLANE_TREE_LEAD_ID,
      ownerPubkey: null,
      threadRootEventId: "e2e-whatsapp-thread-plane-tree",
      lastInboundAt: "2026-10-29T09:14:00+02:00",
      windowOpen: true,
      windowClosesAt: PLANE_TREE_REPLY_WINDOW_CLOSES_AT,
      optedOut: false,
      paused: false,
      pauseReason: null,
      unanswered: false,
    },
    {
      waId: CORNER_COTTAGE_WA_ID,
      e164: "+27 72 555 1188",
      displayName: "Lwazi",
      profileName: "Lwazi",
      businessName: "Corner Cottage Parkhurst",
      website: "https://sunday-edit.example",
      leadId: REFERENCE_PROSPECT_IDS["sunday-edit"],
      ownerPubkey: null,
      threadRootEventId: "e2e-whatsapp-thread-corner-cottage",
      lastInboundAt: "2026-10-29T11:48:00+02:00",
      windowOpen: true,
      windowClosesAt: "2026-10-30T11:48:00+02:00",
      optedOut: false,
      paused: false,
      pauseReason: null,
      unanswered: true,
    },
    {
      waId: JACARANDA_WA_ID,
      e164: "+27 82 123 4410",
      displayName: "Mpho",
      profileName: "Mpho",
      businessName: "Jacaranda Lane Guesthouse",
      website: "https://stillroom.example",
      leadId: REFERENCE_PROSPECT_IDS.stillroom,
      ownerPubkey: null,
      threadRootEventId: "e2e-whatsapp-thread-jacaranda",
      lastInboundAt: null,
      windowOpen: false,
      windowClosesAt: null,
      optedOut: false,
      paused: false,
      pauseReason: null,
      unanswered: false,
      awaitingApproval: true,
    },
    {
      waId: LAVENDER_HILL_WA_ID,
      e164: "+27 79 555 2241",
      displayName: "Karen",
      profileName: "Karen",
      businessName: "Lavender Hill Guesthouse",
      leadId: REFERENCE_PROSPECT_IDS["gather-house"],
      ownerPubkey: null,
      threadRootEventId: "e2e-whatsapp-thread-lavender-hill",
      lastInboundAt: null,
      windowOpen: false,
      windowClosesAt: null,
      optedOut: false,
      paused: false,
      pauseReason: null,
      unanswered: false,
    },
    {
      waId: GREEN_SHUTTER_WA_ID,
      e164: "+27 60 555 3422",
      displayName: "Palesa",
      profileName: "Palesa",
      businessName: "The Green Shutter B&B",
      website: "https://common-ground.example",
      leadId: REFERENCE_PROSPECT_IDS["common-ground"],
      ownerPubkey: null,
      threadRootEventId: "e2e-whatsapp-thread-green-shutter",
      lastInboundAt: null,
      windowOpen: false,
      windowClosesAt: null,
      optedOut: false,
      paused: false,
      pauseReason: null,
      unanswered: false,
    },
    {
      waId: OAKLEAF_WA_ID,
      e164: "+27 65 555 1175",
      displayName: "Sam",
      profileName: "Sam",
      businessName: "Oakleaf Rooms",
      website: "https://clay-collective.example",
      leadId: REFERENCE_PROSPECT_IDS["clay-collective"],
      ownerPubkey: null,
      threadRootEventId: "e2e-whatsapp-thread-oakleaf",
      lastInboundAt: null,
      windowOpen: false,
      windowClosesAt: null,
      optedOut: true,
      paused: false,
      pauseReason: null,
      unanswered: false,
    },
    {
      waId: "27825550104",
      e164: "+27 82 555 0104",
      displayName: "Nomsa",
      profileName: "Nomsa",
      leadId: null,
      ownerPubkey: null,
      threadRootEventId: "e2e-whatsapp-thread-parkview",
      lastInboundAt: "2026-10-28T16:20:00+02:00",
      windowOpen: false,
      windowClosesAt: null,
      optedOut: true,
      paused: false,
      pauseReason: null,
      unanswered: false,
    },
    {
      waId: "27615550126",
      e164: "+27 61 555 0126",
      displayName: "+27 61 555 0126",
      profileName: null,
      leadId: null,
      ownerPubkey: null,
      threadRootEventId: "e2e-whatsapp-thread-melville-garden",
      lastInboundAt: "2026-10-28T14:03:00+02:00",
      windowOpen: false,
      windowClosesAt: null,
      optedOut: true,
      paused: false,
      pauseReason: null,
      unanswered: false,
    },
  ],
  batch: {
    batchId: WHATSAPP_BATCH_ID,
    status: "pending",
    createdBy: REFERENCE_AGENTS.scout.pubkey,
    template: "hl_vb",
    language: "en",
    note: "Melville guesthouses are ready for a first hello.",
    materialLinks: ["https://preview.horizonlabs.example/jacaranda-lane/"],
    decidedBy: null,
    decidedAt: null,
    createdAt: "2026-10-29T10:46:00+02:00",
    nextSendAt: null,
    rows: [
      {
        idx: 0,
        to: "+27 82 123 4410",
        leadId: JACARANDA_LEAD_ID,
        params: [
          "guesthouses",
          "Melville, Johannesburg",
          "https://preview.horizonlabs.example/jacaranda-lane/",
        ],
        preview:
          "Hey, my name's Pam from Horizon Labs 👋 I came across your business while looking for guesthouses in Melville, Johannesburg and went ahead and built something for you — take a look: https://preview.horizonlabs.example/jacaranda-lane/\n\nThis site could be yours. We can tailor it to your business and get it live quickly. Interested?",
        state: "ready",
        skipReason: null,
      },
      {
        idx: 1,
        to: "+27 71 555 2286",
        leadId: null,
        params: ["guesthouses", "Melville, Johannesburg"],
        preview:
          "Hey, I'm Pam from Horizon Labs 👋 I found your business while looking for guesthouses in Melville, Johannesburg and had a look at your website. We help businesses like yours improve their online presence — better website, stronger Google rankings, Google Business Profile, and AI tools to make day-to-day easier. Open to a quick chat?",
        state: "ready",
        skipReason: null,
      },
      {
        idx: 2,
        to: "+27 83 555 9031",
        leadId: null,
        params: ["guesthouses", "Melville, Johannesburg"],
        preview:
          "Hey, I'm Pam from Horizon Labs 👋 I found your business while looking for guesthouses in Melville, Johannesburg and had a look at your website. We help businesses like yours improve their online presence — better website, stronger Google rankings, Google Business Profile, and AI tools to make day-to-day easier. Open to a quick chat?",
        state: "ready",
        skipReason: null,
      },
    ],
    counts: { total: 3, ready: 3, sent: 0, failed: 0, dropped: 0 },
  },
  threads: {
    [PLANE_TREE_WA_ID]: {
      contact: null,
      messages: [
        {
          id: "e2e-wa-agent-template",
          waId: PLANE_TREE_WA_ID,
          direction: "out",
          kind: "template",
          text: "Hey, my name's Pam from Horizon Labs. I was looking for guesthouses in Parkhurst and came across your business. We specialise in improving websites, boosting Google rankings, getting Google Business Profiles sorted, and helping local businesses use AI to run things more efficiently. Is that something you'd be open to a quick chat about?",
          templateName: "hl_hs_v1",
          state: "read",
          errorCode: null,
          errorText: null,
          eventId: "e2e-wa-agent-template-event",
          senderPubkey: REFERENCE_AGENTS.scout.pubkey,
          createdAt: "2026-10-28T09:40:00+02:00",
        },
        {
          id: "e2e-wa-inbound-button",
          waId: PLANE_TREE_WA_ID,
          direction: "in",
          kind: "button",
          text: "Yes, tell me more",
          templateName: null,
          state: "read",
          errorCode: null,
          errorText: null,
          eventId: "e2e-wa-inbound-button-event",
          senderPubkey: null,
          createdAt: "2026-10-29T08:52:00+02:00",
        },
        {
          id: "e2e-wa-failed",
          waId: PLANE_TREE_WA_ID,
          direction: "out",
          kind: "media",
          text: "plane-tree-preview.png · Image · 6.2 MB",
          templateName: null,
          state: "failed",
          errorCode: "131026",
          errorText: "Not delivered. WhatsApp only takes images up to 5 MB.",
          eventId: "e2e-wa-failed-event",
          senderPubkey: REFERENCE_AGENTS.aya.pubkey,
          createdAt: "2026-10-29T08:55:00+02:00",
        },
        {
          id: "e2e-wa-agent-sent",
          waId: PLANE_TREE_WA_ID,
          direction: "out",
          kind: "text",
          text: "Great! Here’s how your site could look. It works well on phones and the Book now button comes straight to you, no booking fees.",
          templateName: null,
          state: "delivered",
          errorCode: null,
          errorText: null,
          eventId: "e2e-wa-agent-event",
          senderPubkey: REFERENCE_AGENTS.aya.pubkey,
          createdAt: "2026-10-29T08:56:00+02:00",
        },
        {
          id: "e2e-wa-inbound",
          waId: PLANE_TREE_WA_ID,
          direction: "in",
          kind: "text",
          text: "This looks great! What would it cost?",
          templateName: null,
          state: "read",
          errorCode: null,
          errorText: null,
          eventId: "e2e-wa-inbound-event",
          senderPubkey: null,
          createdAt: "2026-10-29T09:14:00+02:00",
        },
        {
          id: "e2e-wa-owner-reply",
          waId: PLANE_TREE_WA_ID,
          direction: "out",
          kind: "text",
          text: "Glad you like it, Thandeka. I’ll send you the options this afternoon. Is a quick call at 14:00 okay?",
          templateName: null,
          state: "sent",
          errorCode: null,
          errorText: null,
          eventId: "e2e-wa-owner-reply-event",
          senderPubkey: E2E_SELF_PUBKEY,
          createdAt: "2026-10-29T12:10:00+02:00",
        },
        {
          id: "e2e-wa-agent-draft",
          waId: PLANE_TREE_WA_ID,
          direction: "out",
          kind: "text",
          text: "Hi Thandeka, here’s what the new site includes: pages that work well on phones, a Book now button that comes straight to you, and your Google Business Profile set up. Basheer will call you at 14:00 to go through the options.",
          templateName: null,
          state: "draft",
          errorCode: null,
          errorText: null,
          eventId: null,
          senderPubkey: REFERENCE_AGENTS.aya.pubkey,
          createdAt: "2026-10-29T12:14:00+02:00",
        },
        {
          id: "e2e-wa-agent-draft-reject",
          waId: PLANE_TREE_WA_ID,
          direction: "out",
          kind: "text",
          text: "Would Tuesday morning work for a quick call?",
          templateName: null,
          state: "draft",
          errorCode: null,
          errorText: null,
          eventId: null,
          senderPubkey: REFERENCE_AGENTS.aya.pubkey,
          createdAt: "2026-10-29T12:16:00+02:00",
        },
      ],
    },
  },
  commands: [] as Array<{ kind: number; body: Record<string, unknown> }>,
  connectCalls: 0,
  holdConnect: false,
  releaseConnect: undefined as (() => void) | undefined,
};

const secondPendingBatch = {
  ...fixture.batch,
  batchId: WHATSAPP_SECOND_BATCH_ID,
  createdAt: "2026-10-29T09:46:00+02:00",
  rows: fixture.batch.rows.slice(1, 2).map((row, idx) => ({ ...row, idx })),
  counts: { total: 1, ready: 1, sent: 0, failed: 0, dropped: 0 },
};

const deskFirstBatchRows = [
  visualBatchLeads[0],
  visualBatchLeads[9],
  visualBatchLeads[10],
  visualBatchLeads[1],
  visualBatchLeads[2],
  visualBatchLeads[3],
  visualBatchLeads[4],
  visualBatchLeads[5],
  visualBatchLeads[6],
  visualBatchLeads[7],
  visualBatchLeads[8],
  visualBatchLeads[11],
].map(([name, to, leadSlug, slug], idx) => {
  const materialLink = `https://preview.horizonlabs.example/${slug}/`;
  const leadId = leadSlug
    ? REFERENCE_PROSPECT_IDS[leadSlug as keyof typeof REFERENCE_PROSPECT_IDS]
    : null;
  const preview =
    idx === 0
      ? "Hi, I'm Basheer from Horizon Labs. I came across Jacaranda Lane Guesthouse on Google Maps and built you a website, to show you what's possible. If you'd like to see it, is it okay if I give you a call?"
      : `Hi, I'm Basheer from Horizon Labs. I found ${name} while looking for guesthouses in Melville and built a website to show you what's possible. Would you be open to a quick call?`;
  return {
    idx,
    to,
    leadId,
    params: ["guesthouses", "Melville", materialLink],
    preview,
    state: "ready",
    skipReason: null,
  };
});

const deskFollowUpRows = [
  {
    idx: 0,
    to: "+27 65 555 1175",
    leadId: REFERENCE_PROSPECT_IDS["clay-collective"],
    params: [],
    preview:
      "Hi Sam, just checking in after my note about Oakleaf Rooms. No pressure if now is not the right time.",
    state: "ready",
    skipReason: null,
  },
  {
    idx: 1,
    to: "+27 82 555 0104",
    leadId: null,
    params: [],
    preview:
      "Hi Nomsa, just checking in after my note about Parkview Guest Rooms. No pressure if now is not the right time.",
    state: "ready",
    skipReason: null,
  },
  {
    idx: 2,
    to: "+27 76 333 4444",
    leadId: null,
    params: [],
    preview:
      "Hi Kabelo, just checking in after my note about Melville Garden Rooms. No pressure if now is not the right time.",
    state: "ready",
    skipReason: null,
  },
];

function designContact(
  waId: string,
  name: string,
  leadKey: keyof typeof REFERENCE_PROSPECT_IDS,
  stage: string,
  designBrief: Record<string, unknown> | null,
) {
  return {
    waId,
    e164: `+${waId}`,
    displayName: name,
    profileName: name,
    businessName: name,
    website: null,
    label: null,
    leadId: REFERENCE_PROSPECT_IDS[leadKey],
    ownerPubkey: null,
    threadRootEventId: `e2e-whatsapp-thread-${waId}`,
    lastInboundAt: "2026-11-27T10:00:00+02:00",
    lastContactedAt: "2026-11-26T09:00:00+02:00",
    lastOutboundState: "read",
    lastReplyAt: "2026-11-27T10:00:00+02:00",
    stage,
    stageSetBy: "deadbeef".repeat(8),
    stageChangedAt: "2026-11-28T10:00:00+02:00",
    windowOpen: false,
    windowClosesAt: null,
    optedOut: false,
    paused: false,
    pauseReason: null,
    unanswered: false,
    awaitingApproval: false,
    designBrief,
  };
}

function designBriefFixture(overrides: Record<string, unknown> = {}) {
  return {
    note: "No website. Busy Facebook page, 4.8 stars on Google.",
    links: ["https://facebook.com/redfernguesthouse"],
    designer: E2E_DESIGNER_PUBKEY,
    requestedAt: 1_795_000_000,
    startedAt: null,
    attempts: 0,
    failedReason: null,
    canvasUrl: null,
    readyAt: null,
    approvedAt: null,
    approvedBy: null,
    hostStartedAt: null,
    hostAttempts: 0,
    hostFailedReason: null,
    siteUrl: null,
    hostedAt: null,
    ...overrides,
  };
}

function designAgentsMock() {
  const personaId = "persona-head-of-brand";
  return {
    personas: [
      {
        id: personaId,
        displayName: "Head of Brand",
        systemPrompt: "You are Head of Brand.",
        runtime: "claude",
      },
    ],
    managedAgents: [
      {
        pubkey: E2E_BRAND_HEAD_PUBKEY,
        name: E2E_BRAND_HEAD_NAME,
        personaId,
        runtime: "claude",
        agentCommand: "claude-agent-acp",
        status: "running" as const,
      },
      {
        pubkey: E2E_CODEX_AGENT_PUBKEY,
        name: E2E_CODEX_AGENT_NAME,
        runtime: "codex",
        agentCommand: "codex-acp",
        status: "running" as const,
      },
      {
        pubkey: E2E_OTHER_DESIGNER_PUBKEY,
        name: E2E_OTHER_DESIGNER_NAME,
        runtime: "claude",
        agentCommand: "claude-agent-acp",
        status: "running" as const,
      },
    ],
  };
}

/** `count` contacts in Contacted, linked to the reference leads so each one resolves a business. */
function bulkContactedFixture(count: number) {
  const leadKeys = Object.keys(
    REFERENCE_PROSPECT_IDS,
  ) as (keyof typeof REFERENCE_PROSPECT_IDS)[];
  return Array.from({ length: count }, (_, index) => ({
    ...designContact(
      `2779${String(index).padStart(6, "0")}`,
      `Bulk Lodge ${index + 1}`,
      leadKeys[index % leadKeys.length],
      "contacted",
      null,
    ),
    lastInboundAt: null,
    lastReplyAt: null,
    unanswered: false,
  }));
}

const designCoreContacts = [
  designContact(
    WAITING_DESIGN_WA_ID,
    "Red Fern Guesthouse",
    "red-fern-guesthouse",
    "approved_for_design",
    designBriefFixture(),
  ),
  designContact(
    READY_DESIGN_WA_ID,
    "Richmond Avenue B&B",
    "richmond-avenue-bnb",
    "design_ready",
    designBriefFixture({
      startedAt: null,
      attempts: 1,
      canvasUrl: E2E_CANVAS_URL,
      readyAt: 1_795_000_900,
    }),
  ),
  designContact(
    ONLINE_DESIGN_WA_ID,
    "Saxonwold Guest Lodge",
    "saxonwold-guest-lodge",
    "ready_to_show",
    designBriefFixture({
      canvasUrl: E2E_CANVAS_URL,
      readyAt: 1_795_000_900,
      approvedAt: 1_795_001_000,
      approvedBy: "deadbeef".repeat(8),
      siteUrl: E2E_SITE_URL,
      hostedAt: 1_795_001_500,
    }),
  ),
  designContact(
    SHOWN_DESIGN_WA_ID,
    "Houghton View Rooms",
    "houghton-view-rooms",
    "shown",
    designBriefFixture({
      canvasUrl: E2E_CANVAS_URL,
      approvedAt: 1_795_001_000,
      siteUrl: "https://houghton-view.signalstory.co.za",
      hostedAt: 1_795_001_500,
    }),
  ),
];

const designExtraContacts = [
  designContact(
    DESIGNING_WA_ID,
    "Garden Gate Rooms",
    "garden-gate-rooms",
    "approved_for_design",
    designBriefFixture({ startedAt: 1_795_000_100, attempts: 1 }),
  ),
  designContact(
    FAILED_DESIGN_WA_ID,
    "Emmarentia Gardens",
    "emmarentia-gardens",
    "approved_for_design",
    designBriefFixture({
      startedAt: null,
      attempts: 1,
      failedReason: "Design was not available",
    }),
  ),
  designContact(
    HOSTING_DESIGN_WA_ID,
    "Parkview Guest Rooms",
    "parkview-guest-rooms",
    "design_ready",
    designBriefFixture({
      canvasUrl: E2E_CANVAS_URL,
      approvedAt: 1_795_001_000,
      approvedBy: "deadbeef".repeat(8),
      hostStartedAt: 1_795_001_100,
      hostAttempts: 1,
    }),
  ),
  designContact(
    HOST_FAILED_DESIGN_WA_ID,
    "Milpark House",
    "milpark-house",
    "design_ready",
    designBriefFixture({
      canvasUrl: E2E_CANVAS_URL,
      approvedAt: 1_795_001_000,
      approvedBy: "deadbeef".repeat(8),
      hostAttempts: 1,
      hostFailedReason: "Site name is taken",
    }),
  ),
];

const deskPipelineAdditionalContacts = [
  {
    waId: "27794441101",
    e164: "+27 79 444 1101",
    displayName: "Kea",
    profileName: "Kea",
    businessName: "Linden Tree Lodge",
    website: "https://linden-tree-lodge.example",
    label: null,
    leadId: REFERENCE_PROSPECT_IDS["linden-tree-lodge"],
    ownerPubkey: null,
    threadRootEventId: "e2e-whatsapp-thread-linden-loft",
    lastInboundAt: null,
    lastContactedAt: "2026-10-28T09:30:00+02:00",
    lastOutboundState: "read",
    lastReplyAt: null,
    stage: "contacted",
    stageSetBy: "auto",
    stageChangedAt: "2026-10-28T09:30:00+02:00",
    windowOpen: false,
    windowClosesAt: null,
    optedOut: false,
    paused: false,
    pauseReason: null,
    unanswered: false,
    awaitingApproval: false,
  },
  {
    waId: "27664441102",
    e164: "+27 66 444 1102",
    displayName: "Zola",
    profileName: "Zola",
    businessName: "Greenside Courtyard Stay",
    website: "https://greenside-courtyard.example",
    label: null,
    leadId: REFERENCE_PROSPECT_IDS["greenside-courtyard"],
    ownerPubkey: null,
    threadRootEventId: "e2e-whatsapp-thread-greenside-cottage",
    lastInboundAt: null,
    lastContactedAt: "2026-10-28T09:20:00+02:00",
    lastOutboundState: null,
    lastReplyAt: null,
    stage: "contacted",
    stageSetBy: "auto",
    stageChangedAt: "2026-10-28T09:20:00+02:00",
    windowOpen: false,
    windowClosesAt: null,
    optedOut: false,
    paused: false,
    pauseReason: null,
    unanswered: false,
    awaitingApproval: false,
  },
  {
    waId: "27734441103",
    e164: "+27 73 444 1103",
    displayName: "Sipho",
    profileName: "Sipho",
    businessName: "Emmarentia Gardens Guesthouse",
    website: "https://emmarentia-gardens.example",
    label: null,
    leadId: REFERENCE_PROSPECT_IDS["emmarentia-gardens"],
    ownerPubkey: null,
    threadRootEventId: "e2e-whatsapp-thread-emmarentia-rose",
    lastInboundAt: "2026-10-29T10:18:00+02:00",
    lastContactedAt: "2026-10-27T09:30:00+02:00",
    lastOutboundState: null,
    lastReplyAt: "2026-10-29T10:18:00+02:00",
    stage: "replied",
    stageSetBy: "auto",
    stageChangedAt: "2026-10-29T10:18:00+02:00",
    windowOpen: true,
    windowClosesAt: "2026-10-30T10:18:00+02:00",
    optedOut: false,
    paused: false,
    pauseReason: null,
    unanswered: false,
    awaitingApproval: false,
  },
  {
    waId: "27724441104",
    e164: "+27 72 444 1104",
    displayName: "Pieter",
    profileName: "Pieter",
    businessName: "Westcliff Garden Suites",
    website: "https://westcliff-garden-suites.example",
    label: null,
    leadId: REFERENCE_PROSPECT_IDS["westcliff-garden-suites"],
    ownerPubkey: null,
    threadRootEventId: "e2e-whatsapp-thread-westcliff",
    lastInboundAt: "2026-10-30T14:00:00+02:00",
    lastContactedAt: "2026-10-27T09:00:00+02:00",
    lastOutboundState: null,
    lastReplyAt: "2026-10-30T14:00:00+02:00",
    stage: "call_booked",
    stageSetBy: "auto",
    stageChangedAt: "2026-10-30T14:00:00+02:00",
    windowOpen: true,
    windowClosesAt: "2026-10-31T14:00:00+02:00",
    optedOut: false,
    paused: false,
    pauseReason: null,
    unanswered: false,
    awaitingApproval: false,
  },
  {
    waId: "27763334444",
    e164: "+27 76 333 4444",
    displayName: "Kabelo",
    profileName: "Kabelo",
    businessName: "Melville Hill Cottages",
    website: "https://melville-hill-cottages.example",
    label: null,
    leadId: REFERENCE_PROSPECT_IDS["melville-hill-cottages"],
    ownerPubkey: null,
    threadRootEventId: "e2e-whatsapp-thread-melville-garden-business",
    lastInboundAt: null,
    lastContactedAt: "2026-10-22T10:00:00+02:00",
    lastOutboundState: null,
    lastReplyAt: null,
    stage: "quote_sent",
    stageSetBy: "auto",
    stageChangedAt: "2026-10-22T10:00:00+02:00",
    windowOpen: false,
    windowClosesAt: null,
    optedOut: false,
    paused: false,
    pauseReason: null,
    unanswered: false,
    awaitingApproval: false,
  },
  {
    waId: "27714441105",
    e164: "+27 71 444 1105",
    displayName: "Ayesha",
    profileName: "Ayesha",
    businessName: "The Stoop on Seventh",
    website: "https://stoop-on-seventh.example",
    label: null,
    leadId: REFERENCE_PROSPECT_IDS["stoop-on-seventh"],
    ownerPubkey: null,
    threadRootEventId: "e2e-whatsapp-thread-craighall",
    lastInboundAt: null,
    lastContactedAt: "2026-10-15T10:00:00+02:00",
    lastOutboundState: null,
    lastReplyAt: "2026-10-16T11:00:00+02:00",
    stage: "client",
    stageSetBy: "auto",
    stageChangedAt: "2026-10-16T11:00:00+02:00",
    windowOpen: false,
    windowClosesAt: null,
    optedOut: false,
    paused: false,
    pauseReason: null,
    unanswered: false,
    awaitingApproval: false,
  },
  {
    waId: "27684441106",
    e164: "+27 68 444 1106",
    displayName: "Palesa",
    profileName: "Palesa",
    businessName: "The Quiet Owl B&B",
    website: "https://quiet-owl-bb.example",
    label: null,
    leadId: REFERENCE_PROSPECT_IDS["quiet-owl-bb"],
    ownerPubkey: null,
    threadRootEventId: "e2e-whatsapp-thread-quiet-owl",
    lastInboundAt: "2026-10-27T14:00:00+02:00",
    lastContactedAt: "2026-10-26T09:00:00+02:00",
    lastOutboundState: null,
    lastReplyAt: "2026-10-27T14:00:00+02:00",
    stage: "no_thanks",
    stageSetBy: "auto",
    stageChangedAt: "2026-10-27T14:00:00+02:00",
    windowOpen: false,
    windowClosesAt: null,
    optedOut: true,
    paused: false,
    pauseReason: null,
    unanswered: false,
    awaitingApproval: false,
  },
  {
    waId: "27874441107",
    e164: "+27 87 444 1107",
    displayName: "Naledi",
    profileName: "Naledi",
    businessName: "Parkview Manor",
    website: "https://parkview-manor.example",
    label: null,
    leadId: REFERENCE_PROSPECT_IDS["parkview-manor"],
    ownerPubkey: null,
    threadRootEventId: "e2e-whatsapp-thread-parkview-manor",
    lastInboundAt: "2026-10-26T11:00:00+02:00",
    lastContactedAt: "2026-10-25T09:00:00+02:00",
    lastOutboundState: null,
    lastReplyAt: "2026-10-26T11:00:00+02:00",
    stage: "no_thanks",
    stageSetBy: "auto",
    stageChangedAt: "2026-10-26T11:00:00+02:00",
    windowOpen: false,
    windowClosesAt: null,
    optedOut: true,
    paused: false,
    pauseReason: null,
    unanswered: false,
    awaitingApproval: false,
  },
  {
    waId: "27884441108",
    e164: "+27 88 444 1108",
    displayName: "Musa",
    profileName: "Musa",
    businessName: "Bramble & Brick Guesthouse",
    website: "https://woven-living.example",
    label: null,
    leadId: REFERENCE_PROSPECT_IDS["woven-living"],
    ownerPubkey: null,
    threadRootEventId: "e2e-whatsapp-thread-westdene",
    lastInboundAt: "2026-10-24T11:00:00+02:00",
    lastContactedAt: "2026-10-24T09:00:00+02:00",
    lastOutboundState: null,
    lastReplyAt: "2026-10-24T11:00:00+02:00",
    stage: "stopped",
    stageSetBy: "auto",
    stageChangedAt: "2026-10-24T11:00:00+02:00",
    windowOpen: false,
    windowClosesAt: null,
    optedOut: true,
    paused: false,
    pauseReason: null,
    unanswered: false,
    awaitingApproval: false,
  },
  {
    waId: "27894441109",
    e164: "+27 89 444 1109",
    displayName: "Musa",
    profileName: "Musa",
    businessName: "The Red Fern Guesthouse",
    website: "https://red-fern-guesthouse.example",
    label: null,
    leadId: REFERENCE_PROSPECT_IDS["red-fern-guesthouse"],
    ownerPubkey: null,
    threadRootEventId: "e2e-whatsapp-thread-red-fern",
    lastInboundAt: null,
    lastContactedAt: "2026-10-23T09:00:00+02:00",
    lastOutboundState: null,
    lastReplyAt: null,
    stage: "not_on_whatsapp",
    stageSetBy: "auto",
    stageChangedAt: "2026-10-23T09:00:00+02:00",
    windowOpen: false,
    windowClosesAt: null,
    optedOut: false,
    paused: false,
    pauseReason: null,
    unanswered: false,
    awaitingApproval: false,
  },
  {
    waId: "27683735905",
    e164: "+27 68 373 5905",
    displayName: "+27 68 373 5905",
    profileName: null,
    businessName: null,
    website: null,
    label: null,
    leadId: null,
    ownerPubkey: null,
    threadRootEventId: "e2e-whatsapp-thread-unlinked",
    lastInboundAt: "2026-10-29T08:44:00+02:00",
    lastContactedAt: null,
    lastOutboundState: null,
    lastReplyAt: "2026-10-29T08:44:00+02:00",
    stage: "none",
    stageSetBy: "auto",
    stageChangedAt: "2026-10-29T08:44:00+02:00",
    windowOpen: true,
    windowClosesAt: "2026-10-30T08:44:00+02:00",
    optedOut: false,
    paused: false,
    pauseReason: null,
    unanswered: false,
    awaitingApproval: false,
  },
];

export async function installWhatsAppMockBridge(
  page: Page,
  theme: WhatsAppProofTheme = "light",
  actor: WhatsAppMockActor = {},
) {
  await page.emulateMedia({ colorScheme: theme });
  await installMockBridge(page, {
    referenceWorkspace: true,
    referenceWorkspaceBusinessName:
      actor.businessName ?? actor.workspaceName ?? "Horizon Labs",
    colony3Sidebar: true,
    whatsappGuesthouses: true,
    referenceWorkspaceRole: "owner",
    relayRequiresMembership: true,
    relayRole: actor.relayRole ?? "owner",
    aiPlanUsage: actor.aiPlanUsage,
    aiPlanReservePreference: actor.aiPlanReservePreference,
    ...(actor.deskFixture ? deskCustomerRecordMock() : {}),
    ...(actor.designAgents ? designAgentsMock() : {}),
    colony3Extras: {
      profiles: [
        {
          pubkey: E2E_SELF_PUBKEY,
          displayName: "Basheer Phiri",
          isAgent: actor.profileIsAgent ?? false,
          ownerPubkey: actor.profileOwnerPubkey ?? null,
        },
      ],
      channels: [
        {
          id: "e2e-whatsapp-general-channel",
          name: "general",
          description: "The company-wide conversation.",
          visibility: "open",
        },
        {
          id: OUTREACH_CHANNEL_ID,
          name: "Outreach",
          description: `Private WhatsApp conversations for ${actor.businessName ?? "your business"}.`,
          visibility:
            actor.outreachChannelMember === false ? "open" : "private",
          selfIsMember: actor.outreachChannelMember !== false,
          ...(actor.outreachChannelMember === false
            ? {}
            : { selfRole: "owner" }),
        },
        {
          id: "e2e-whatsapp-aya-dm",
          name: "Aya",
          description: "Direct messages with Aya.",
          channelType: "dm",
          members: [{ pubkey: REFERENCE_AGENTS.aya.pubkey, role: "member" }],
          selfRole: "owner",
        },
        {
          id: REFERENCE_CHANNEL_IDS.scoutDm,
          name: "Scout",
          description: "Direct messages with Scout.",
          channelType: "dm",
          members: [{ pubkey: REFERENCE_AGENTS.scout.pubkey, role: "member" }],
          selfRole: "owner",
        },
      ],
    },
  });
  await setWhatsAppProofTheme(
    page,
    theme,
    actor.businessName ?? actor.workspaceName,
  );
  await installWhatsAppRelayMock(page, actor);
}

/**
 * Only the WhatsApp relay mock (`window.__BUZZ_E2E_WHATSAPP__`), without the mock bridge around it.
 * A spec that builds its own shell, such as the map view, installs the bridge itself and then calls
 * this to answer the WhatsApp queries.
 */
export async function installWhatsAppRelayMock(
  page: Page,
  actor: WhatsAppMockActor = {},
) {
  const canManageContacts = canManageWhatsAppContact({
    role: actor.relayRole ?? "owner",
    isOutreachMember: actor.outreachChannelMember !== false,
    isManagedAgent: actor.profileIsAgent ?? false,
    ownerPubkey: actor.profileOwnerPubkey ?? null,
  });
  const canManageSafety =
    (actor.relayRole ?? "owner") === "owner" ||
    (actor.relayRole ?? "owner") === "admin";
  await page.addInitScript(
    (seed) => {
      const clone = <T>(value: T): T => JSON.parse(JSON.stringify(value)) as T;
      const {
        selfPubkey,
        callClosers,
        designers,
        designerCandidates,
        canManageContacts,
        canManageSafety,
        activeLeadIds,
        referenceProspectIds,
        visualBatch: visual,
        visualLeadBatchIds,
        visualNorthNoteLeadId,
        stillroomLeadId,
        scoutPubkey,
        decidedBatchId,
        batchVariant: seededBatchVariant,
        deskFixture,
        outreachSafetyFixture,
        outreachSafetyUnsupported,
        notContactedLeads,
        notContactedUnsupported,
        oakleafWaId,
        queuedFixture,
        queuedLeadWaId,
        deskFirstBatchRows,
        deskFollowUpRows,
        deskPipelineAdditionalContacts,
        designContacts,
        templates: templateSeed,
        initiallyConnected,
        paymentRetryCount,
        paymentFailedCount,
        qualityStop,
        engagementLimit,
        rejectSendingPause,
        bulkContacts,
        relayLatencyMs,
        rejectContactMoves,
        ...baseSeed
      } = seed;
      const state = Object.assign(clone(baseSeed), {
        suppressions: [] as Array<Record<string, unknown>>,
        businessStops: [] as Array<Record<string, unknown>>,
        unknownSends: [] as Array<Record<string, unknown>>,
        notContactedCalls: 0,
      });
      const routeSearch = new URLSearchParams(
        window.location.hash.split("?")[1] ?? "",
      );
      const batchVariant =
        seededBatchVariant ??
        new URLSearchParams(window.location.search).get("__waBatch") ??
        routeSearch.get("batch");
      const disconnected =
        initiallyConnected === false ||
        routeSearch.get("whatsapp") === "disconnected";
      const approvedBatch = batchVariant === "approved";
      const sendNowBatch = batchVariant === "send-now";
      const leadsBatch = batchVariant === "leads";
      const heldBatch = batchVariant === "held";
      const identityFallback = batchVariant === "identity";
      const missingJacarandaIdentity =
        heldBatch || identityFallback || sendNowBatch;
      const visualBatchScreen = approvedBatch || batchVariant === "visual";
      state.status.connected = !disconnected;
      state.status.templates = disconnected ? [] : clone(seed.status.templates);
      state.status.accountRetryCount =
        paymentFailedCount ?? paymentRetryCount ?? 0;
      state.batch.status =
        approvedBatch || sendNowBatch || leadsBatch ? "approved" : "pending";
      state.secondPendingBatch.status = state.batch.status;
      state.batch.decidedBy =
        approvedBatch || sendNowBatch || leadsBatch
          ? "deadbeef".repeat(8)
          : null;
      state.batch.decidedAt =
        approvedBatch || sendNowBatch || leadsBatch
          ? "2026-10-29T10:52:00+02:00"
          : null;
      if (
        batchVariant?.startsWith("decided-card-") &&
        [
          "decided-card-pending",
          "decided-card-approved",
          "decided-card-rejected",
          "decided-card-sent",
          "decided-card-missing",
        ].includes(batchVariant)
      ) {
        const tomorrow = new Intl.DateTimeFormat("en-CA", {
          timeZone: "Africa/Johannesburg",
          year: "numeric",
          month: "2-digit",
          day: "2-digit",
        })
          .formatToParts(new Date(Date.now() + 24 * 60 * 60 * 1000))
          .reduce<Record<string, string>>((parts, part) => {
            if (part.type !== "literal") parts[part.type] = part.value;
            return parts;
          }, {});
        const sendsAt = new Date(
          Date.UTC(
            Number(tomorrow.year),
            Number(tomorrow.month) - 1,
            Number(tomorrow.day),
            6,
          ),
        ).toISOString();
        const sourceRows =
          batchVariant === "decided-card-pending"
            ? state.batch.rows.slice(0, 2)
            : state.batch.rows.slice(0, 1);
        state.batch.batchId = decidedBatchId;
        state.batch.rows = sourceRows.map((sourceRow, idx) => ({
          ...sourceRow,
          idx,
          state: batchVariant === "decided-card-sent" ? "sent" : "ready",
          sendsAt,
        }));
        const readyCount =
          batchVariant === "decided-card-sent" ? 0 : state.batch.rows.length;
        state.batch.counts = {
          total: state.batch.rows.length,
          ready: readyCount,
          sent: batchVariant === "decided-card-sent" ? 1 : 0,
          failed: 0,
          dropped: 0,
        };
        state.batch.nextSendAt = sendsAt;
        if (batchVariant === "decided-card-approved") {
          state.batch.status = "approved";
          state.batch.decidedBy = selfPubkey;
          state.batch.decidedAt = "2026-10-29T10:52:00+02:00";
        } else if (batchVariant === "decided-card-rejected") {
          state.batch.status = "rejected";
          state.batch.decidedBy = selfPubkey;
          state.batch.decidedAt = "2026-10-29T10:52:00+02:00";
        } else if (batchVariant === "decided-card-sent") {
          state.batch.status = "completed";
          state.batch.decidedBy = selfPubkey;
          state.batch.decidedAt = "2026-10-29T10:52:00+02:00";
        } else if (batchVariant === "decided-card-missing") {
          state.batch.batchId = "missing-decided-card-batch";
        }
        state.secondPendingBatch.batchId = "different-e2e-pending-batch";
        state.secondPendingBatch.status = "pending";
      }
      const baseContacts = clone(seed.contacts);
      const deskContacts = deskFixture
        ? clone(deskPipelineAdditionalContacts)
        : [];
      if (visualBatchScreen) {
        state.status.newChatsSentToday = 16;
        state.contacts = clone(visual.contacts);
        state.batch.rows = clone(visual.rows);
        state.batch.materialLinks = clone(visual.materialLinks);
        state.batch.counts = {
          total: 18,
          ready: 18,
          sent: 0,
          failed: 0,
          dropped: 0,
        };
      }
      if (leadsBatch) {
        const batchLeadIds = new Set(visualLeadBatchIds);
        state.contacts = [
          ...baseContacts,
          {
            waId: "27715552286",
            e164: "+27 71 555 2286",
            displayName: "Koppie View Lodge",
            leadId: visualNorthNoteLeadId,
            ownerPubkey: null,
            threadRootEventId: "e2e-whatsapp-thread-koppie-view",
            lastInboundAt: null,
            windowOpen: false,
            windowClosesAt: null,
            optedOut: false,
            paused: false,
            pauseReason: null,
            unanswered: false,
          },
        ];
        state.batch.rows = visual.rows
          .filter((row) => row.leadId && batchLeadIds.has(row.leadId))
          .map((row, index) => ({
            ...row,
            state: index === 0 ? "ready" : "held",
            skipReason: index === 0 ? null : "The daily cap has been reached.",
          }));
        state.batch.counts = {
          total: state.batch.rows.length,
          ready: 1,
          sent: 0,
          failed: 0,
          dropped: 0,
        };
      }
      if (approvedBatch) {
        state.status.newChatsSentToday = 22;
        state.batch.nextSendAt = "2026-10-29T11:40:00+02:00";
        state.batch.rows = state.batch.rows.map((row, index) => ({
          ...row,
          state:
            index < 2
              ? "read"
              : index < 5
                ? "delivered"
                : index === 5
                  ? "sent"
                  : index === 7 || (index >= 14 && index < 17)
                    ? "held"
                    : "ready",
          skipReason:
            index === 7 || (index >= 14 && index < 17)
              ? "The daily cap has been reached."
              : null,
        }));
        state.batch.counts = {
          total: 18,
          ready: 8,
          sent: 6,
          failed: 0,
          dropped: 0,
        };
      }
      if (sendNowBatch) {
        const sendsAt = new Date(Date.now() + 60 * 60 * 1000).toISOString();
        state.status.newChatsSentToday = 4;
        state.batch.nextSendAt = sendsAt;
        state.batch.rows = state.batch.rows.map((row) => ({
          ...row,
          state: "ready",
          sendsAt,
        }));
        state.batch.counts = {
          total: state.batch.rows.length,
          ready: state.batch.rows.length,
          sent: 0,
          failed: 0,
          dropped: 0,
        };
      }
      const planeTreeWaId = baseContacts[0].waId;
      if (deskFixture) {
        state.status.newChatsSentToday = 16;
        state.status.templates = state.status.templates.map((template) => {
          if (template.name === "hl_vb") {
            return {
              ...template,
              buttons: [
                { type: "QUICK_REPLY", text: "Yes, call me" },
                { type: "QUICK_REPLY", text: "No thanks" },
                { type: "QUICK_REPLY", text: "Stop messages" },
              ],
            };
          }
          if (template.name === "hl_fu_v1") {
            return { ...template, title: "Quick follow up" };
          }
          return template;
        });
        state.batch.note = "Message 12 guesthouses in Melville";
        state.batch.rows = clone(deskFirstBatchRows).map((row) =>
          row.to.replace(/\D/gu, "") === "27795552241"
            ? { ...row, leadId: null }
            : row,
        );
        state.batch.materialLinks = deskFirstBatchRows
          .map((row) => row.params[2])
          .filter((link): link is string => Boolean(link));
        state.batch.counts = {
          total: 12,
          ready: 12,
          sent: 0,
          failed: 0,
          dropped: 0,
        };
        state.secondPendingBatch = {
          ...state.secondPendingBatch,
          status: "pending",
          template: "hl_fu_v1",
          note: "Follow up with 3 guesthouses that read but did not reply",
          materialLinks: [],
          rows: clone(deskFollowUpRows),
          counts: {
            total: 3,
            ready: 3,
            sent: 0,
            failed: 0,
            dropped: 0,
          },
        };
        const planeTree = baseContacts.find(
          (contact) => contact.waId === planeTreeWaId,
        );
        if (planeTree) {
          Object.assign(planeTree, {
            stage: "replied",
            stageSetBy: "auto",
            stageChangedAt: "2026-10-29T09:14:00+02:00",
            lastContactedAt: "2026-10-28T09:40:00+02:00",
            lastReplyAt: "2026-10-29T09:14:00+02:00",
            unanswered: true,
          });
        }
        const cornerCottage = baseContacts.find(
          (contact) => contact.waId === "27725551188",
        );
        if (cornerCottage) {
          Object.assign(cornerCottage, {
            displayName: "Lindiwe",
            profileName: "Lindiwe",
            businessName: "Corner Cottage Parkhurst",
            website: "https://sunday-edit.example",
            leadId: referenceProspectIds["sunday-edit"],
            optedOut: false,
            stage: "wants_call",
            stageSetBy: "auto",
            stageChangedAt: "2026-10-29T08:45:00+02:00",
            lastContactedAt: "2026-10-28T09:40:00+02:00",
            lastReplyAt: "2026-10-29T08:45:00+02:00",
            lastInboundAt: "2026-10-29T08:45:00+02:00",
            unanswered: true,
          });
        }
        const jacaranda = baseContacts.find(
          (contact) => contact.waId === "27821234410",
        );
        if (jacaranda) {
          Object.assign(jacaranda, {
            displayName: "Mpho",
            stage: "contacted",
            stageSetBy: "auto",
            stageChangedAt: "2026-10-29T09:40:00+02:00",
            lastContactedAt: "2026-10-29T09:40:00+02:00",
            lastOutboundState: "read",
          });
        }
        const greenShutter = baseContacts.find(
          (contact) => contact.waId === "27605553422",
        );
        if (greenShutter) {
          Object.assign(greenShutter, {
            displayName: "Palesa",
            optedOut: false,
            stage: "contacted",
            stageSetBy: "auto",
            stageChangedAt: "2026-10-28T10:30:00+02:00",
            lastContactedAt: "2026-10-28T10:30:00+02:00",
            lastOutboundState: null,
            unanswered: false,
          });
        }
        const oakleaf = baseContacts.find(
          (contact) => contact.waId === "27655551175",
        );
        if (oakleaf) {
          Object.assign(oakleaf, {
            displayName: "Sam",
            optedOut: false,
            stage: "contacted",
            stageSetBy: "auto",
            stageChangedAt: "2026-10-28T10:30:00+02:00",
            lastContactedAt: "2026-10-28T10:30:00+02:00",
          });
        }
        const parkview = baseContacts.find(
          (contact) => contact.waId === "27825550104",
        );
        if (parkview) {
          Object.assign(parkview, {
            optedOut: false,
            displayName: "Nomsa",
            profileName: "Nomsa",
            businessName: "Parkview Guest Rooms",
            website: "https://parkview-guest-rooms.example",
            leadId: referenceProspectIds["parkview-guest-rooms"],
            stage: "quote_sent",
            stageSetBy: "auto",
            stageChangedAt: "2026-10-23T10:00:00+02:00",
            lastContactedAt: "2026-10-23T10:00:00+02:00",
          });
        }
        const melville = baseContacts.find(
          (contact) => contact.waId === "27615550126",
        );
        if (melville) {
          Object.assign(melville, {
            optedOut: false,
            displayName: "+27 61 555 0126",
            profileName: null,
            businessName: null,
            website: null,
            leadId: null,
            stage: "none",
            stageSetBy: "auto",
            stageChangedAt: null,
            lastContactedAt: null,
          });
        }
        const lavender = baseContacts.find(
          (contact) => contact.waId === "27795552241",
        );
        if (lavender) {
          Object.assign(lavender, {
            leadId: referenceProspectIds["gather-house"],
            businessName: "Lavender Hill Guesthouse",
            profileName: "Karen Mokoena",
            displayName: "Karen Mokoena",
            website: null,
            stage: "contacted",
            stageSetBy: "auto",
            stageChangedAt: "2026-10-28T10:30:00+02:00",
            lastContactedAt: "2026-10-28T10:30:00+02:00",
          });
        }
        state.contacts = clone([
          ...baseContacts.filter((contact) => contact.waId === "27725551188"),
          ...baseContacts.filter((contact) => contact.waId === planeTreeWaId),
          ...baseContacts.filter(
            (contact) =>
              contact.waId !== "27725551188" &&
              contact.waId !== planeTreeWaId &&
              contact.waId !== "27615550126",
          ),
          ...deskContacts,
        ]);
      }
      if (deskFixture && queuedFixture) {
        const queueFields = {
          lastInboundAt: null,
          lastContactedAt: null,
          lastOutboundState: null,
          lastReplyAt: null,
          stage: "queued",
          stageSetBy: "auto",
          stageChangedAt: "2026-10-29T10:52:00+02:00",
          queuedFrom: qualityStop
            ? "Batch: Campaign Unmessaged new-site 1/2. New-site offer, part 1 of 2. No website, social link only, dead domain, error or parked page. Never-messaged SA mobiles, website template only, no posts. Left out: already messaged or in WhatsApp contacts, landlines/VoIP, no phone, Kenya numbers, repeats."
            : "Batch: Message 12 guesthouses in Melville",
          outreachStatus: "queued",
          unanswered: true,
          awaitingApproval: false,
        };
        const queuedDeskContact = deskContacts.find(
          (contact) => contact.waId === queuedLeadWaId,
        );
        const queuedStateContact = state.contacts.find(
          (contact) => contact.waId === queuedLeadWaId,
        );
        if (!queuedDeskContact || !queuedStateContact) {
          throw new Error("The queued Pipeline fixture contact is missing.");
        }
        Object.assign(queuedDeskContact, queueFields);
        Object.assign(queuedStateContact, queueFields);
      }
      // A disconnected initial status intentionally clears its templates, but
      // reconnecting should restore the seeded template catalog.
      const templatesForMock = clone(seed.status.templates);
      state.threads[planeTreeWaId].contact = clone(seed.contacts[0]);
      for (const contact of baseContacts.slice(1)) {
        state.threads[contact.waId] = { contact: clone(contact), messages: [] };
      }
      for (const contact of deskContacts) {
        state.threads[contact.waId] = { contact: clone(contact), messages: [] };
      }
      // Leads in the design pipeline come last so they never shift the older fixtures.
      for (const contact of bulkContacts) state.contacts.push(contact);
      for (const contact of designContacts) {
        state.contacts.push(clone(contact));
        state.threads[contact.waId] = { contact: clone(contact), messages: [] };
      }
      if (deskFixture) {
        state.threads[planeTreeWaId].contact = clone(baseContacts[0]);
        const cornerCottage = baseContacts.find(
          (contact) => contact.waId === "27725551188",
        );
        if (cornerCottage && state.threads[cornerCottage.waId]) {
          state.threads[cornerCottage.waId].messages = [
            {
              id: "e2e-wa-corner-cottage-quick-reply",
              waId: cornerCottage.waId,
              direction: "in",
              kind: "button",
              text: "Yes, call me",
              templateName: null,
              state: "read",
              errorCode: null,
              errorText: null,
              eventId: "e2e-wa-corner-cottage-quick-reply-event",
              senderPubkey: null,
              createdAt: "2026-10-29T08:44:00+02:00",
            },
            {
              id: "e2e-wa-corner-cottage-inbound",
              waId: cornerCottage.waId,
              direction: "in",
              kind: "text",
              text: "Can you call me tomorrow morning? Before 10 is best.",
              templateName: null,
              state: "read",
              errorCode: null,
              errorText: null,
              eventId: "e2e-wa-corner-cottage-inbound-event",
              senderPubkey: null,
              createdAt: "2026-10-29T08:45:00+02:00",
            },
          ];
        }
      }
      if (outreachSafetyFixture) {
        const quietOwl = state.contacts.find(
          (contact) => contact.waId === "27684441106",
        );
        const cornerCottage = state.contacts.find(
          (contact) => contact.waId === "27725551188",
        );
        const awaitingReply = state.contacts.find(
          (contact) => contact.waId === oakleafWaId,
        );
        if (!quietOwl || !cornerCottage || !awaitingReply) {
          throw new Error("The outreach safety fixture contacts are missing.");
        }
        Object.assign(cornerCottage, {
          businessOutreachStopped: true,
          businessStopReason: "Lindiwe opted out.",
        });
        Object.assign(awaitingReply, {
          hasSentOutbound: true,
          lastInboundAt: null,
          lastContactedAt: "2026-10-29T09:30:00+02:00",
        });
        const cornerThread = state.threads[cornerCottage.waId];
        if (cornerThread) cornerThread.contact = clone(cornerCottage);
        const awaitingReplyThread = state.threads[awaitingReply.waId];
        if (awaitingReplyThread) {
          awaitingReplyThread.contact = clone(awaitingReply);
        }
        state.suppressions.push(
          {
            id: "e2e-suppression-opt-out-quiet-owl",
            identityKind: "phone",
            identityValue: quietOwl.waId,
            scope: "opt_out",
            reason: "stop",
            matchedRule: "stop",
            source: "inbound",
            createdAt: "2026-10-27T14:00:00+02:00",
            undoneAt: null,
          },
          {
            id: "e2e-suppression-never-contact",
            identityKind: "phone",
            identityValue: "27824440000",
            scope: "never_contact",
            reason: "Owner requested no contact",
            matchedRule: null,
            source: "owner",
            createdAt: "2026-10-27T14:00:00+02:00",
            undoneAt: null,
          },
        );
        state.businessStops.push({
          businessId: String(cornerCottage.leadId ?? "corner-cottage"),
          sourceWaId: cornerCottage.waId,
          reason: "Lindiwe opted out.",
          matchedRule: "stop",
          createdAt: "2026-10-29T08:45:00+02:00",
        });
        state.unknownSends.push({
          id: "e2e-wa-unknown-send",
          waId: cornerCottage.waId,
          direction: "out",
          kind: "text",
          text: "Hello Lindiwe, I wanted to share an update.",
          templateName: null,
          state: "unconfirmed",
          errorCode: null,
          errorText: null,
          failureSummary: null,
          retryScope: null,
          canRetry: false,
          canRetryLater: false,
          eventId: null,
          senderPubkey: selfPubkey,
          createdAt: "2026-10-29T08:44:00+02:00",
        });
      }
      const jacarandaContact = missingJacarandaIdentity
        ? state.contacts.find((contact) => contact.waId === "27821234410")
        : null;
      const jacarandaThread = missingJacarandaIdentity
        ? state.threads["27821234410"]
        : null;
      if (jacarandaContact && jacarandaThread) {
        jacarandaContact.displayName =
          jacarandaContact.profileName ?? jacarandaContact.e164;
        jacarandaContact.leadId = null;
        jacarandaThread.contact = {
          ...jacarandaThread.contact,
          displayName:
            jacarandaThread.contact.profileName ?? jacarandaThread.contact.e164,
          leadId: null,
        };
        delete jacarandaContact.businessName;
        delete jacarandaContact.website;
        delete jacarandaThread.contact.businessName;
        delete jacarandaThread.contact.website;
        const templateBody =
          templateSeed.find(([name]) => name === "hl_vb")?.[4] ?? "";
        const params = [
          "guesthouses",
          "Melville, Johannesburg",
          "https://preview.horizonlabs.example/jacaranda-lane/",
        ];
        const heldPreview = templateBody.replace(
          /\{\{(\d+)\}\}/gu,
          (_slot, index: string) => params[Number(index) - 1] ?? "",
        );
        const heldBatchRow = state.batch.rows.find(
          (row) => row.to === jacarandaContact.e164,
        );
        if (heldBatchRow) {
          heldBatchRow.preview = heldPreview;
          if (heldBatch) heldBatchRow.state = "held";
          heldBatchRow.leadId = stillroomLeadId;
        }
        jacarandaThread.messages = [
          {
            id: "e2e-wa-jacaranda-sent-template",
            waId: "27821234410",
            direction: "out",
            kind: "template",
            text: heldPreview,
            templateName: "hl_vb",
            state: "sent",
            errorCode: null,
            errorText: null,
            eventId: "e2e-wa-jacaranda-sent-template-event",
            senderPubkey: scoutPubkey,
            createdAt: "2026-10-29T09:40:00+02:00",
          },
        ];
        if (heldBatch || sendNowBatch) {
          jacarandaThread.messages.push({
            id: "e2e-wa-jacaranda-held-template",
            waId: "27821234410",
            direction: "out",
            kind: "template",
            text: heldPreview,
            templateName: "hl_vb",
            state: "queued",
            errorCode: null,
            errorText: null,
            eventId: "e2e-wa-jacaranda-held-template-event",
            senderPubkey: scoutPubkey,
            createdAt: "2026-10-30T09:40:00+02:00",
            ...(sendNowBatch && heldBatchRow?.sendsAt
              ? { sendsAt: heldBatchRow.sendsAt }
              : {}),
          });
        }
      }
      const activeLeadIdSet = new Set(activeLeadIds as string[]);
      const normalizeContactView = (value: unknown) => {
        if (typeof value !== "object" || value === null) return;
        const contact = value as Record<string, unknown>;
        const label =
          typeof contact.label === "string" && contact.label.trim()
            ? contact.label
            : null;
        const profileName =
          typeof contact.profileName === "string" &&
          /[\p{L}\p{N}]/u.test(contact.profileName)
            ? contact.profileName
            : null;
        contact.profileName = profileName;
        contact.displayName =
          label ??
          profileName ??
          (typeof contact.e164 === "string" ? contact.e164 : null);
        contact.lastOutboundState ??= null;
        if (
          typeof contact.leadId !== "string" ||
          !activeLeadIdSet.has(contact.leadId)
        ) {
          delete contact.businessName;
          delete contact.website;
        }
      };
      for (const contact of state.contacts) normalizeContactView(contact);
      for (const thread of Object.values(state.threads)) {
        normalizeContactView(thread.contact);
      }
      if (paymentRetryCount && paymentRetryCount > 0) {
        Object.assign(state.status, {
          sendingPaused: true,
          pauseReason:
            "Meta says there is a payment problem on your WhatsApp Business account.",
          sendHealth: {
            code: "131042",
            message:
              "Meta blocked this send: payment problem on your WhatsApp account. Fix it in Meta Business Suite, WhatsApp Manager, Payment settings, then send again.",
            banner: `WhatsApp stopped sending. Meta says there is a payment problem on your WhatsApp Business account. Nothing was lost: ${paymentRetryCount} messages are waiting. Fix it in Meta, then press Resume and retry.`,
            fixSteps: [
              "Open Meta Business Suite.",
              "Open WhatsApp Manager, then Payment settings.",
              "Add or repair the payment method on this WhatsApp Business Account.",
            ],
            fixUrl:
              "https://business.facebook.com/latest/whatsapp_manager/payment_settings",
            at: "2026-11-05T08:14:00+02:00",
            paused: true,
            resumeRequestedAt: null,
            waitingCount: paymentRetryCount,
          },
        });
        const paymentMessage = state.threads[planeTreeWaId].messages.find(
          (message) => message.id === "e2e-wa-failed",
        );
        if (paymentMessage) {
          Object.assign(paymentMessage, {
            errorCode: "131042",
            errorText: "Business eligibility payment issue",
            failureSummary:
              "Meta blocked this send: payment problem on your WhatsApp account. Fix it in Meta Business Suite, WhatsApp Manager, Payment settings, then send again.",
            retryScope: "account",
            canRetry: true,
          });
        }
        const failureContact = state.contacts.find(
          (contact) => contact.waId === planeTreeWaId,
        );
        if (failureContact) {
          Object.assign(failureContact, {
            stage: "none",
            lastOutboundState: "failed",
            lastFailureSummary:
              "Meta blocked this send: payment problem on your WhatsApp account. Fix it in Meta Business Suite, WhatsApp Manager, Payment settings, then send again.",
          });
          state.threads[planeTreeWaId].contact = clone(failureContact);
        }
      }
      if (qualityStop && qualityStop > 0) {
        Object.assign(state.status, {
          sendingPaused: true,
          pauseReason: "Quality rating is RED. Sending stopped.",
          sendHealth: {
            code: "quality_red",
            message:
              "Meta's rating follows how people reacted to your messages over the last 7 days. Blocks and reports lower it.",
            banner: `WhatsApp is not sending. Meta rates this number's quality as low (RED). Nothing was lost: ${qualityStop} messages are waiting. Sending starts again by itself when the rating improves.`,
            fixSteps: [
              "Open WhatsApp Manager, then Phone numbers, to see the rating.",
              "The rating is checked regularly, and this stop lifts by itself when it leaves RED.",
            ],
            fixUrl:
              "https://business.facebook.com/latest/whatsapp_manager/phone_numbers",
            at: null,
            paused: true,
            resumeRequestedAt: null,
            waitingCount: 0,
          },
          healthSummary: { notDeliveredByMeta: 31 },
        });
      }
      if (engagementLimit) {
        Object.assign(state.status, {
          healthSummary: { notDeliveredByMeta: 12 },
        });
        const engagementMessage = state.threads[planeTreeWaId].messages.find(
          (message) => message.id === "e2e-wa-failed",
        );
        if (engagementMessage) {
          Object.assign(engagementMessage, {
            errorCode: "131049",
            errorText:
              "This message was not delivered to maintain healthy ecosystem engagement.",
            failureSummary:
              "Meta did not deliver this one. Meta limits marketing messages to people who have not been engaging with businesses. You were not charged. Try again in a few days or reach them another way.",
            retryScope: null,
            canRetry: false,
            canRetryLater: true,
            state: "failed",
          });
        }
        const engagementContact = state.contacts.find(
          (contact) => contact.waId === planeTreeWaId,
        );
        if (engagementContact) {
          Object.assign(engagementContact, {
            stage: "contacted",
            lastOutboundState: "failed",
            lastFailureSummary:
              "Meta did not deliver this one. Meta limits marketing messages to people who have not been engaging with businesses. You were not charged. Try again in a few days or reach them another way.",
            deliveryFailure: {
              code: "131049",
              summary:
                "Meta did not deliver this one. Meta limits marketing messages to people who have not been engaging with businesses. You were not charged. Try again in a few days or reach them another way.",
              retryAfter: null,
              canRetryLater: true,
            },
            paused: true,
            pauseReason: "Meta error 131049",
          });
          state.threads[planeTreeWaId].contact = clone(engagementContact);
        }
      }
      const globalWindow = window as Window & {
        __BUZZ_E2E_WHATSAPP_STATE__?: typeof state;
      };
      globalWindow.__BUZZ_E2E_WHATSAPP_STATE__ = state;
      // The agents in the Outreach channel. A candidate agent joins once the app has added an
      // agent to the channel (`add_channel_members`), as the relay would list it.
      const outreachAgents = () => {
        const log =
          (window as Window & { __BUZZ_E2E_COMMANDS__?: string[] })
            .__BUZZ_E2E_COMMANDS__ ?? [];
        return log.includes("add_channel_members")
          ? [...designers, ...designerCandidates]
          : designers;
      };
      window.__BUZZ_E2E_WHATSAPP__ = async (request) => {
        if (relayLatencyMs > 0) {
          await new Promise<void>((resolve) =>
            setTimeout(resolve, relayLatencyMs),
          );
        }
        if (request.action === "post") {
          if (request.path === "/api/whatsapp/connect") {
            state.connectCalls += 1;
            if (state.holdConnect) {
              await new Promise<void>((resolve) => {
                state.releaseConnect = resolve;
              });
            }
            state.status.connected = true;
            state.status.templates = clone(templatesForMock);
            return clone(state.status);
          }
          if (request.path === "/api/whatsapp/disconnect") {
            state.status.connected = false;
            state.status.templates = [];
            return clone(state.status);
          }
          if (request.path !== "/api/whatsapp/query") return {};
          const body = request.body ?? {};
          switch (body.what) {
            case "status":
              return clone(state.status);
            case "templates":
              return {
                templates: clone(
                  state.status.connected ? templatesForMock : [],
                ),
              };
            case "contacts":
              return { contacts: clone(state.contacts) };
            case "not_contacted": {
              state.notContactedCalls += 1;
              if (notContactedUnsupported) {
                throw Object.assign(
                  new Error(
                    "unknown query: use the supported WhatsApp queries",
                  ),
                  { status: 400 },
                );
              }
              const query =
                typeof body.search === "string"
                  ? body.search.trim().toLocaleLowerCase()
                  : "";
              const matching = (notContactedLeads ?? []).filter((lead) =>
                `${lead.businessName} ${lead.phone} ${(lead.listNames ?? []).join(" ")}`
                  .toLocaleLowerCase()
                  .includes(query),
              );
              const before =
                typeof body.before === "string" ? body.before : null;
              const start = before
                ? Math.max(
                    0,
                    matching.findIndex(
                      (lead) => lead.phone.replace(/\D/gu, "") === before,
                    ) + 1,
                  )
                : 0;
              const limit = typeof body.limit === "number" ? body.limit : 50;
              const page = matching.slice(start, start + limit);
              const hasMore = start + page.length < matching.length;
              return {
                notContacted: matching.length,
                leads: clone(page).map((lead) => ({
                  ...lead,
                  website: lead.website ?? null,
                  logoUrl: lead.logoUrl ?? null,
                  placePhotoUrl: lead.placePhotoUrl ?? null,
                  listNames: lead.listNames ?? [],
                  otherListCount: 0,
                })),
                nextCursor: hasMore
                  ? (page.at(-1)?.phone.replace(/\D/gu, "") ?? null)
                  : null,
              };
            }
            case "call_closers":
              return { closers: clone(callClosers) };
            case "designers":
              return { designers: clone(outreachAgents()) };
            case "suppressions":
              if (outreachSafetyUnsupported) return {};
              return {
                suppressions: clone(state.suppressions),
                businessStops: clone(state.businessStops),
              };
            case "unknown_sends":
              if (outreachSafetyUnsupported) return {};
              return { unknownSends: clone(state.unknownSends) };
            case "batches": {
              const requestedState = body.state;
              const batches = [state.batch, state.secondPendingBatch]
                .filter(
                  (batch) =>
                    requestedState === undefined ||
                    requestedState === batch.status,
                )
                .map((batch) => ({
                  batchId: batch.batchId,
                  status: batch.status,
                  createdBy: batch.createdBy,
                  template: batch.template,
                  language: batch.language,
                  rows: batch.counts,
                  createdAt: batch.createdAt,
                }));
              return {
                batches,
              };
            }
            case "batch":
              return clone(
                [state.batch, state.secondPendingBatch].find(
                  (batch) => batch.batchId === body.batchId,
                ) ?? state.batch,
              );
            case "drafts":
              return {
                drafts: clone(
                  state.threads[planeTreeWaId].messages
                    .filter((message) => message.state === "draft")
                    .map((message) => ({
                      ...message,
                      to: seed.contacts[0].e164,
                      params: [],
                    })),
                ),
              };
            case "thread":
              return clone(
                state.threads[String(body.waId)] ?? {
                  contact: null,
                  messages: [],
                },
              );
            default:
              return {};
          }
        }

        const kind = request.kind ?? 0;
        const body = request.body ?? {};
        if (
          kind === 47051 &&
          typeof body.sendingPaused === "boolean" &&
          rejectSendingPause
        ) {
          throw new Error("The relay refused the sending pause.");
        }
        if (
          kind === 47052 &&
          rejectContactMoves &&
          typeof body.stage === "string"
        ) {
          throw new Error(rejectContactMoves);
        }
        state.commands.push({ kind, body: clone(body) });
        if (kind === 47053) {
          if (outreachSafetyUnsupported) {
            throw new Error(
              "This relay does not support outreach safety actions.",
            );
          }
          if (!canManageSafety) {
            throw new Error(
              "Only the owner or an admin can change the safety ledger.",
            );
          }
          if (typeof body.waId !== "string") {
            throw new Error("The safety action requires a phone number.");
          }
          if (body.action === "opt_out_undo") {
            state.suppressions = state.suppressions.filter(
              (suppression) =>
                !(
                  suppression.scope === "opt_out" &&
                  suppression.identityValue === body.waId
                ),
            );
            const contact = state.contacts.find(
              (candidate) => candidate.waId === body.waId,
            );
            if (contact) {
              contact.optedOut = false;
              const thread = state.threads[contact.waId];
              if (thread) thread.contact = clone(contact);
            }
            return {};
          }
          if (body.action === "never_contact_add") {
            if (typeof body.reason !== "string" || !body.reason.trim()) {
              throw new Error("The never-contact action requires a reason.");
            }
            state.suppressions.push({
              id: `e2e-never-contact-${body.waId}`,
              identityKind: "phone",
              identityValue: body.waId,
              scope: "never_contact",
              reason: body.reason,
              matchedRule: null,
              source: "owner",
              createdAt: new Date().toISOString(),
              undoneAt: null,
            });
            return {};
          }
          if (body.action === "never_contact_undo") {
            state.suppressions = state.suppressions.filter(
              (suppression) =>
                !(
                  suppression.scope === "never_contact" &&
                  suppression.identityValue === body.waId
                ),
            );
            return {};
          }
          throw new Error("The relay rejected the safety action.");
        }
        if (kind === 47054) {
          if (outreachSafetyUnsupported) {
            throw new Error(
              "This relay does not support unknown-send recovery.",
            );
          }
          if (!canManageSafety) {
            throw new Error(
              "Only the owner or an admin can recover an unknown send.",
            );
          }
          if (typeof body.messageId !== "string") {
            throw new Error("The recovery action requires a message id.");
          }
          if (body.action === "check_status") {
            if (body.confirm !== undefined) {
              throw new Error(
                "Checking status must not confirm a recovery action.",
              );
            }
            return {};
          }
          if (
            (body.action === "mark_delivered" || body.action === "resend") &&
            body.confirm === true
          ) {
            state.unknownSends = state.unknownSends.filter(
              (message) => message.id !== body.messageId,
            );
            return {};
          }
          throw new Error("This recovery action needs explicit confirmation.");
        }
        if (kind === 47051) {
          if (typeof body.dailyNewChatCap === "number")
            state.status.dailyNewChatCap = body.dailyNewChatCap;
          if (typeof body.sendingPaused === "boolean") {
            const ownerPaused = body.sendingPaused;
            const automaticallyPaused =
              state.status.sendHealth?.paused === true;
            Object.assign(state.status, {
              ownerPaused,
              ownerPausedBy: ownerPaused ? selfPubkey : null,
              ownerPausedAt: ownerPaused ? "2026-11-07T10:42:00Z" : null,
              sendingPaused: ownerPaused || automaticallyPaused,
              pauseReason: ownerPaused
                ? "owner paused"
                : automaticallyPaused
                  ? state.status.pauseReason
                  : null,
            });
          }
          if (body.resumeAndRetry === true) {
            state.status.accountRetryCount = 0;
            Object.assign(state.status, {
              sendingPaused: false,
              pauseReason: null,
              sendHealth: null,
            });
            for (const thread of Object.values(state.threads)) {
              for (const message of thread.messages) {
                if (message.retryScope === "account") {
                  message.state = "queued";
                  message.failureSummary = null;
                  message.retryScope = null;
                  message.canRetry = false;
                }
              }
            }
          }
        }
        if (kind === 47052 && typeof body.waId === "string") {
          const contact = state.contacts.find(
            (candidate) => candidate.waId === body.waId,
          );
          if (contact) {
            if (!canManageContacts) {
              return {
                message:
                  "only the owner, admins, their agents and Outreach members can change a contact's stage or name",
              };
            }
            if (
              typeof body.retryLater === "object" &&
              body.retryLater !== null &&
              typeof (body.retryLater as { messageId?: unknown }).messageId ===
                "string" &&
              [3, 7, 14].includes(
                Number((body.retryLater as { days?: unknown }).days),
              )
            ) {
              const days = Number((body.retryLater as { days?: unknown }).days);
              Object.assign(contact, {
                paused: true,
                pauseReason: "Meta error 131049",
                deliveryFailure: {
                  code: "131049",
                  summary:
                    "Meta did not deliver this one. Meta limits marketing messages to people who have not been engaging with businesses. You were not charged. Try again in a few days or reach them another way.",
                  retryAfter: new Date(
                    Date.now() + days * 24 * 60 * 60 * 1000,
                  ).toISOString(),
                  canRetryLater: false,
                },
              });
              const thread = state.threads[contact.waId];
              if (thread) thread.contact = clone(contact);
              return {};
            }
            if (
              typeof body.label === "string" &&
              body.label.trim().length === 0
            ) {
              return { message: "label is empty; send null to clear it" };
            }
            if (typeof body.label === "string" && body.label.length > 120) {
              return { message: "label must be 120 characters or fewer" };
            }
            const manualStages = [
              "contacted",
              "replied",
              "wants_call",
              "approved_for_design",
              "design_ready",
              "ready_to_show",
              "shown",
              "ready_to_call",
              "call_booked",
              "quote_sent",
              "client",
              "no_thanks",
            ];
            if (
              typeof body.stage === "string" &&
              ["stopped", "no_thanks", "not_on_whatsapp"].includes(
                contact.stage,
              )
            ) {
              return {
                message:
                  "this business asked not to be messaged or is not on WhatsApp, so its stage cannot be changed",
              };
            }
            if (
              typeof body.stage === "string" &&
              !manualStages.includes(body.stage)
            ) {
              return { message: "invalid WhatsApp contact stage" };
            }
            if (
              body.label !== undefined &&
              body.label !== null &&
              typeof body.label !== "string"
            ) {
              return { message: "invalid WhatsApp contact label" };
            }
            // The call brief rides with the stage: a value sets, null clears, absent leaves.
            const briefChange =
              typeof body.callBrief === "object" && body.callBrief !== null
                ? (body.callBrief as Record<string, unknown>)
                : null;
            if (
              briefChange &&
              typeof briefChange.assignee === "string" &&
              !callClosers.some(
                (closer) => closer.pubkey === briefChange.assignee,
              )
            ) {
              return {
                message:
                  "callBrief.assignee must be a person who can open Outreach",
              };
            }
            // The design brief rides with the move to Approved for Design, in one request.
            const designChange =
              typeof body.designBrief === "object" && body.designBrief !== null
                ? (body.designBrief as Record<string, unknown>)
                : null;
            if (body.stage === "approved_for_design" && !designChange) {
              return { message: "approved_for_design needs a designBrief" };
            }
            if (designChange) {
              if (
                typeof designChange.designer !== "string" ||
                !outreachAgents().some(
                  (agent) => agent.pubkey === designChange.designer,
                )
              ) {
                return {
                  message:
                    "designBrief.designer must be an agent in the Outreach channel",
                };
              }
              if (
                !Array.isArray(designChange.links) ||
                designChange.links.length > 8
              ) {
                return { message: "designBrief.links takes at most 8 links" };
              }
            }
            const priorDesign = (
              contact as { designBrief?: Record<string, unknown> | null }
            ).designBrief;
            if (body.designApprove === true) {
              if (
                contact.stage !== "design_ready" ||
                !priorDesign?.designer ||
                !priorDesign?.canvasUrl
              ) {
                return {
                  message: "design_approve needs a design that is ready",
                };
              }
              if (priorDesign.approvedAt && !priorDesign.hostFailedReason) {
                return { message: "this design is already approved" };
              }
              Object.assign(priorDesign, {
                approvedAt: Math.floor(Date.now() / 1000),
                approvedBy: selfPubkey,
                hostStartedAt: null,
                hostFailedReason: null,
              });
            }
            if (typeof body.stage === "string") {
              contact.stage = body.stage;
              contact.stageSetBy = selfPubkey;
              contact.stageChangedAt = new Date().toISOString();
            }
            if (designChange) {
              // A new brief replaces the old one and starts the run again.
              Object.assign(contact, {
                designBrief: {
                  note: designChange.note ?? null,
                  links: designChange.links,
                  designer: designChange.designer,
                  requestedAt: Math.floor(Date.now() / 1000),
                  startedAt: null,
                  attempts: 0,
                  failedReason: null,
                  canvasUrl: null,
                  readyAt: null,
                  approvedAt: null,
                  approvedBy: null,
                  hostStartedAt: null,
                  hostAttempts: 0,
                  hostFailedReason: null,
                  siteUrl: null,
                  hostedAt: null,
                },
              });
            }
            if (briefChange) {
              const stored = (
                contact as { callBrief?: Record<string, unknown> | null }
              ).callBrief;
              const next: Record<string, unknown> = {
                link: stored?.link ?? null,
                note: stored?.note ?? null,
                assigneePubkey: stored?.assigneePubkey ?? null,
                updatedBy: selfPubkey,
                updatedAt: new Date().toISOString(),
              };
              if ("link" in briefChange) next.link = briefChange.link;
              if ("note" in briefChange) next.note = briefChange.note;
              if ("assignee" in briefChange) {
                next.assigneePubkey = briefChange.assignee;
              }
              Object.assign(contact, {
                callBrief:
                  next.link || next.note || next.assigneePubkey ? next : null,
              });
            }
            if (body.label === null || typeof body.label === "string") {
              contact.label = body.label;
              const profileName =
                typeof contact.profileName === "string" &&
                /[\p{L}\p{N}]/u.test(contact.profileName)
                  ? contact.profileName
                  : contact.e164;
              contact.displayName = body.label ?? profileName;
            }
            const thread = state.threads[contact.waId];
            if (thread) thread.contact = clone(contact);
          }
        }
        if (kind === 47049 && typeof body.draftId === "string") {
          const draft = state.threads[planeTreeWaId].messages.find(
            (message) => message.id === body.draftId,
          );
          if (draft) {
            if (typeof body.text === "string") draft.text = body.text;
            draft.state = body.decision === "approve" ? "sent" : "rejected";
          }
        }
        if (kind === 47049 && body.batchId === state.batch.batchId) {
          if (body.decision === "send_now") return {};
          const dropRows = Array.isArray(body.dropRows)
            ? (body.dropRows as number[])
            : [];
          const edits = Array.isArray(body.editRows)
            ? (body.editRows as Array<{ idx: number; params: string[] }>)
            : [];
          const templateBody =
            templateSeed.find(([name]) => name === state.batch.template)?.[4] ??
            "";
          state.batch.rows = state.batch.rows.map((row) => {
            const edit = edits.find((value) => value.idx === row.idx);
            const dropped = dropRows.includes(row.idx);
            const rolled = row.idx === 2;
            const keepReadyAfterApprove =
              batchVariant?.startsWith("decided-card-") &&
              body.decision === "approve";
            const params = edit?.params ?? row.params;
            return {
              ...row,
              params,
              preview: templateBody.replace(
                /\{\{(\d+)\}\}/gu,
                (_slot, index: string) => params[Number(index) - 1] ?? "",
              ),
              state: dropped
                ? "dropped"
                : rolled
                  ? "held"
                  : keepReadyAfterApprove
                    ? "ready"
                    : row.idx === 0
                      ? "sent"
                      : "ready",
              skipReason: rolled ? "The daily cap has been reached." : null,
            };
          });
          state.batch.status =
            body.decision === "approve" ? "approved" : "rejected";
          state.batch.decidedBy = selfPubkey;
          state.batch.decidedAt = "2026-10-29T10:52:00+02:00";
          state.batch.nextSendAt = "2026-10-29T11:40:00+02:00";
          const sent = state.batch.rows.filter(
            (row) => row.state === "sent",
          ).length;
          const dropped = state.batch.rows.filter(
            (row) => row.state === "dropped",
          ).length;
          const ready = state.batch.rows.filter(
            (row) => row.state === "ready",
          ).length;
          state.batch.counts = {
            total: state.batch.rows.length,
            ready,
            sent,
            failed: 0,
            dropped,
          };
        }
        if (
          kind === 47049 &&
          body.batchId === state.secondPendingBatch.batchId &&
          (body.decision === "approve" || body.decision === "reject")
        ) {
          state.secondPendingBatch.status =
            body.decision === "approve" ? "approved" : "rejected";
          state.secondPendingBatch.decidedBy = selfPubkey;
          state.secondPendingBatch.decidedAt = "2026-10-29T10:52:00+02:00";
        }
        return {};
      };
    },
    {
      ...fixture,
      initiallyConnected: actor.connected,
      selfPubkey: E2E_SELF_PUBKEY,
      designerCandidates: actor.designAgents
        ? [
            {
              pubkey: E2E_BRAND_HEAD_PUBKEY,
              role: "agent",
              name: E2E_BRAND_HEAD_NAME,
            },
          ]
        : [],
      designers: actor.noDesigners
        ? []
        : actor.designAgents
          ? [
              {
                pubkey: E2E_OTHER_DESIGNER_PUBKEY,
                role: "agent",
                name: E2E_OTHER_DESIGNER_NAME,
              },
            ]
          : [
              {
                pubkey: E2E_DESIGNER_PUBKEY,
                role: "agent",
                name: E2E_DESIGNER_NAME,
              },
              {
                pubkey: E2E_OTHER_DESIGNER_PUBKEY,
                role: "agent",
                name: E2E_OTHER_DESIGNER_NAME,
              },
            ],
      designContacts:
        actor.designFixture === "all"
          ? [...designCoreContacts, ...designExtraContacts]
          : actor.designFixture === "core"
            ? designCoreContacts
            : [],
      callClosers: [
        { pubkey: E2E_SELF_PUBKEY, role: "owner", name: "Basheer Phiri" },
        {
          pubkey: E2E_CALL_CLOSER_PUBKEY,
          role: "admin",
          name: E2E_CALL_CLOSER_NAME,
        },
      ],
      canManageContacts,
      canManageSafety,
      activeLeadIds: Object.values(REFERENCE_PROSPECT_IDS),
      referenceProspectIds: REFERENCE_PROSPECT_IDS,
      templates,
      visualBatch,
      secondPendingBatch,
      visualLeadBatchIds: [
        REFERENCE_PROSPECT_IDS["marigold-house"],
        REFERENCE_PROSPECT_IDS["melville-hill-cottages"],
      ],
      visualNorthNoteLeadId: REFERENCE_PROSPECT_IDS["north-note"],
      stillroomLeadId: REFERENCE_PROSPECT_IDS.stillroom,
      scoutPubkey: REFERENCE_AGENTS.scout.pubkey,
      decidedBatchId: WHATSAPP_DECIDED_BATCH_ID,
      batchVariant: actor.batchVariant ?? null,
      deskFixture: actor.deskFixture === true,
      outreachSafetyFixture: actor.outreachSafetyFixture === true,
      outreachSafetyUnsupported: actor.outreachSafetyUnsupported === true,
      notContactedLeads: actor.notContactedLeads ?? [],
      notContactedUnsupported: actor.notContactedUnsupported === true,
      oakleafWaId: OAKLEAF_WA_ID,
      queuedFixture: actor.queuedFixture === true,
      queuedLeadWaId: QUEUED_LEAD_WA_ID,
      deskFirstBatchRows,
      deskFollowUpRows,
      deskPipelineAdditionalContacts,
      paymentRetryCount: actor.paymentRetryCount ?? 0,
      qualityStop: actor.qualityStop ?? 0,
      paymentFailedCount: actor.paymentFailedCount,
      engagementLimit: actor.engagementLimit === true,
      rejectSendingPause: actor.rejectSendingPause === true,
      bulkContacts: bulkContactedFixture(actor.bulkContacted ?? 0),
      relayLatencyMs: actor.relayLatencyMs ?? 0,
      rejectContactMoves: actor.rejectContactMoves ?? "",
    },
  );
  // Registered after the relay mock above, so it can wrap what that mock answers.
  if (actor.numbers) await installWhatsAppNumbersMock(page, actor.numbers);
}

export async function gotoWhatsAppScreen(
  page: Page,
  hashPath: string,
  query = "",
) {
  const route = hashPath.startsWith("/") ? hashPath : `/${hashPath}`;
  const separator = route.includes("?") ? "&" : "?";
  const search = query ? `${separator}${query}` : "";
  const batchVariant = new URLSearchParams(query).get("batch");
  const fixtureSearch = batchVariant
    ? `?__waBatch=${encodeURIComponent(batchVariant)}`
    : "";
  await page.goto(`/${fixtureSearch}#${route}${search}`, {
    waitUntil: "domcontentloaded",
  });
  await page.reload({ waitUntil: "domcontentloaded" });
}
