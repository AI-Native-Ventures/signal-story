import type { TeamMember } from "@/features/company-team/teamModels";
import type {
  FunctionId,
  FunctionSlotView,
} from "@/features/cofounder/cofounderRecords";
import type { CompanyMapWindowJob } from "@/features/cofounder/companyMapJobRoutes";
import type {
  PrebuiltHireCompletion,
  PrebuiltHireStartup,
} from "@/features/cofounder/prebuiltHireStorage";
import type { CompanyJobHead } from "@/features/cofounder/jobAssignments";

export type ProfileLookup = Record<
  string,
  { displayName: string | null; avatarUrl?: string | null }
>;

export type CompanyMapSummary = {
  total: number;
  byPart: Record<FunctionId, number>;
  byJob: Record<string, number>;
};

export type CompanyMapBoardProps = {
  companyId?: string;
  companyName: string;
  relayUrl?: string;
  members: TeamMember[];
  profiles: ProfileLookup;
  slots: FunctionSlotView[];
  companyJobHeads?: readonly CompanyJobHead[];
  liveFunctionIds: readonly FunctionId[];
  ownerName: string;
  ownerPubkey?: string;
  ownerAvatarUrl?: string | null;
  scoutPubkey?: string | null;
  /** Prebuilt heads are an owner-only map action. */
  canHirePrebuiltHeads?: boolean;
  onHireHead?: (functionId: FunctionId) => void;
  onHireAgent?: () => void;
  /**
   * Open the direct chat with a part's head. It reports its own failure to the
   * person, so the map never fails silently.
   */
  onOpenHeadChat?: (
    functionId: FunctionId,
    headPubkey: string,
  ) => void | Promise<void>;
  /** Retry a failed local agent start after the hire itself has completed. */
  onRetryPrebuiltHireStart?: (
    functionId: FunctionId,
    jobId?: string | null,
  ) => void;
  /** The newest successful map hire, used to reopen its direct chat. */
  recentPrebuiltHires?: Partial<Record<FunctionId, PrebuiltHireCompletion>>;
  /** Local host startup state for a recently hired head. */
  prebuiltHireStartups?: Partial<Record<string, PrebuiltHireStartup>>;
  summary: CompanyMapSummary | undefined;
  whatsAppChannelId?: string | null;
  mapWindowDepth?: number;
  mapWindowJob?: CompanyMapWindowJob | null;
  onMapWindowClose?: () => void;
  onMapWindowFit?: () => void;
};
