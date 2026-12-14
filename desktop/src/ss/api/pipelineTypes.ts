// What the relay's leads and pipeline routes answer (crates/buzz-relay/src/ss/leads.rs and ss/pipeline/). Plain data: the
// screens' own view models are made from these in ss/leads/toVm.ts and ss/pipeline/toVm.ts.

/** A lead tab of the Leads list. The seven tabs add up to `all`. */
export type LeadTab =
  | "all"
  | "notContacted"
  | "offerSent"
  | "saidBuildIt"
  | "previewSent"
  | "withEntrepreneur"
  | "paying"
  | "lost";

export type LeadCounts = Record<LeadTab, number>;

/** The pipeline stage names the relay speaks. */
export type PipelineStageName =
  | "not_contacted"
  | "offer_sent"
  | "said_build_it"
  | "preview_sent"
  | "opened_not_paying"
  | "paying"
  | "lost";

export type WhatsappStatus = "replied" | "sent" | "inBatch" | "optedOut";

/** One row of `GET /api/ss/leads`. */
export type LeadRowJson = {
  id: string;
  name: string;
  contactName: string | null;
  /** Written the way people write it ("079 555 0176"). */
  phone: string | null;
  location: string | null;
  industryId: string | null;
  /** The tab the lead sits in. */
  stage: Exclude<LeadTab, "all">;
  pipelineStage: PipelineStageName;
  whatsapp: WhatsappStatus | null;
  entrepreneurId: string | null;
  campaignId: string | null;
  fitScore: number | null;
  stageChangedAt: string;
  lastActivityAt: string;
};

/** `GET /api/ss/leads`: one page, the counts (first page only, otherwise `null`) and the cursor of the next page. */
export type LeadsPageJson = {
  rows: LeadRowJson[];
  counts: LeadCounts | null;
  next: string | null;
};

/** `GET /api/ss/leads/{id}` and the answer to adding a lead. */
export type LeadDetailJson = {
  id: string;
  name: string;
  contactName: string | null;
  phone: string | null;
  email: string | null;
  website: string | null;
  industryId: string | null;
  businessTypeId: string | null;
  location: string | null;
  source: string | null;
  campaign: { id: string; name: string | null } | null;
  fit: {
    score: number | null;
    signals: unknown;
    ratingHundredths: number | null;
    reviewCount: number | null;
  };
  stage: Exclude<LeadTab, "all">;
  pipelineStage: PipelineStageName;
  lostReason: string | null;
  entrepreneurId: string | null;
  whatsapp: WhatsappStatus | null;
  language: string | null;
  foundAt: string | null;
  acceptedAt: string | null;
  stageChangedAt: string;
  lastActivityAt: string;
  stageHistory: {
    at: string;
    from: PipelineStageName | null;
    to: PipelineStageName;
    actorKind: string;
    evidenceKind: string;
  }[];
};

/** The seven fields the Add lead form sends. */
export type AddLeadBody = {
  name: string;
  contactName: string;
  waNumber: string;
  email?: string;
  website?: string;
  industry: string;
  location: string;
};

export type PipelineCardJson = {
  id: string;
  name: string;
  industryId: string | null;
  location: string | null;
  stageChangedAt: string;
  lastActivityAt: string;
  entrepreneurId: string | null;
  stuck: boolean;
};

export type PipelineColumnJson = {
  stage: PipelineStageName;
  count: number;
  moveOnPercent: number | null;
  stuck: number | null;
  more: boolean;
  cards: PipelineCardJson[];
};

export type PipelineCampaignJson = {
  id: string | null;
  name: string | null;
  place: string | null;
  found: number;
  offersSent: number;
  saidBuildIt: number;
  buildItPercent: number | null;
  previews: number | null;
  paying: number | null;
  offerToPayingPercent: number | null;
  costPerClient: number | null;
};

/** `GET /api/ss/pipeline`. */
export type PipelineBoardJson = {
  period: string;
  inPipeline: number;
  monthlyValueCents: number;
  columns: PipelineColumnJson[];
  whereTheyStop: { reason: string; percent: number }[];
  stuck: { kind: string; count: number }[];
  totals: { found: number; offersSent: number; saidBuildIt: number };
  byCampaign: PipelineCampaignJson[];
  keeping: unknown;
};

/** The answer to a move of a card or marking a lead lost. */
export type MoveJson = {
  stage: PipelineStageName;
  event: {
    id: string;
    businessId: string;
    from: PipelineStageName | null;
    to: PipelineStageName;
    at: string;
  };
};
