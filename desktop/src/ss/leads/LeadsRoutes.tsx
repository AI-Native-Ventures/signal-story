import { t } from "@signal-story/i18n";
import { useCallback, useState } from "react";
import { SsApiError } from "../api/client.ts";
import type { LeadTab } from "../api/pipelineTypes.ts";
import { AddLeadScreen } from "../screens/AddLead.tsx";
import type { AddLeadDraft, AddLeadVm } from "../screens/AddLead.vm.ts";
import { LeadScreen } from "../screens/Lead.tsx";
import { LeadsListScreen } from "../screens/LeadsList.tsx";
import type { LeadRowAction } from "../screens/LeadsList.vm.ts";
import { WireState, type WireStateWords } from "../shell/WireState.tsx";
import {
  addFailureText,
  addLeadBody,
  EMPTY_DRAFT,
  type IndustryName,
  leadVm,
  leadsListVm,
  STRONG_FIT_MIN,
} from "./toVm.ts";
import { type LeadsApi, useLead, useLeadsList } from "./useLeads.ts";

// The three leads pages: the list, one lead and Add lead. Each is its pure screen, the typed API behind it, and `onOpen`
// (the router glue) for every address it moves to. The pages keep no data of their own beyond what is on screen.

/** Where each part of the leads pages leads. One place, so a route that moves is changed once. */
export const LEADS_PATHS = {
  discover: "/discovery",
  campaigns: "/discovery/campaigns",
  leads: "/discovery/leads",
  add: "/discovery/leads/add",
  lead: (id: string) => `/discovery/leads/${encodeURIComponent(id)}`,
  chat: "/outreach/messages",
  batch: "/outreach/list",
  client: (id: string) => `/clients/${encodeURIComponent(id)}`,
} as const;

function words(): WireStateWords {
  return {
    title: t("admin.leads-wire.title"),
    loading: t("admin.leads-wire.state.loading"),
    failed: t("admin.leads-wire.state.failed"),
    forbidden: t("admin.leads-wire.state.forbidden"),
    notFound: t("admin.leads-wire.state.notFound"),
    retry: t("admin.leads-wire.state.retry"),
  };
}

const noIndustry: IndustryName = () => undefined;

export type LeadsListRouteProps = {
  api: LeadsApi;
  onOpen: (path: string) => void;
  /** The industry's name from its id (the taxonomy's lookup in the app). */
  industry?: IndustryName;
};

/** The Leads tab of Lead discovery, from the relay: the seven tabs with their counts, eight rows a page. */
export function LeadsListRoute({
  api,
  onOpen,
  industry = noIndustry,
}: LeadsListRouteProps) {
  const list = useLeadsList(api);
  const { loaded } = list;
  if (loaded.state !== "ready") {
    return (
      <WireState
        state={loaded.state}
        active="leads"
        words={words()}
        onRetry={list.reload}
      />
    );
  }
  const vm = leadsListVm(
    loaded.page.rows,
    loaded.page.counts,
    {
      stage: list.stage,
      offset: loaded.page.offset,
      hasPrevious: loaded.page.hasPrevious,
      hasNext: loaded.page.hasNext,
    },
    industry,
  );
  const open = (id: string, action: LeadRowAction) => {
    switch (action) {
      case "client":
        return onOpen(LEADS_PATHS.client(id));
      case "batch":
        return onOpen(LEADS_PATHS.batch);
      case "chat":
        return onOpen(LEADS_PATHS.chat);
      default:
        return onOpen(LEADS_PATHS.lead(id));
    }
  };
  return (
    <LeadsListScreen
      vm={vm}
      onTab={(tab) => onOpen(LEADS_PATHS[tab])}
      onFilter={(stage: LeadTab) => list.setStage(stage)}
      onPage={(direction) =>
        direction === "next" ? list.next() : list.previous()
      }
      onRow={open}
      onAddLead={() => onOpen(LEADS_PATHS.add)}
      onFindProspects={() => onOpen(LEADS_PATHS.discover)}
    />
  );
}

export type LeadRouteProps = {
  api: LeadsApi;
  id: string;
  onOpen: (path: string) => void;
  industry?: IndustryName;
  /** The strong-fit line (`discovery.strong_fit_min`). */
  strongMin?: number;
  /** The clock, for the page's "now" line; a test hands in its own. */
  now?: () => Date;
};

/** One lead: its fit, history, WhatsApp, contact and source, with Mark as lost. */
export function LeadRoute({
  api,
  id,
  onOpen,
  industry = noIndustry,
  strongMin = STRONG_FIT_MIN,
  now = () => new Date(),
}: LeadRouteProps) {
  const { loaded, reload } = useLead(api, id);
  // A refusal rejects with words the confirm can show: the relay's own message when it sent one, else the general
  // line. The lead is re-read only after a success; a refusal changes nothing and reloads nothing.
  const markLost = useCallback(
    async (reason: string) => {
      try {
        await api.markLost(id, reason);
      } catch (error) {
        throw new Error(
          error instanceof SsApiError && error.message !== error.code
            ? error.message
            : t("admin.leads-wire.markLostFailed"),
        );
      }
      reload();
    },
    [api, id, reload],
  );
  const note = useCallback(
    () => Promise.reject(new Error(t("admin.leads-wire.noteUnavailable"))),
    [],
  );
  if (loaded.state !== "ready") {
    return (
      <WireState
        state={loaded.state}
        active="leads"
        words={words()}
        onRetry={reload}
      />
    );
  }
  return (
    <LeadScreen
      vm={leadVm(loaded.lead, now(), industry, strongMin)}
      onMarkLost={markLost}
      onOpenChat={() => onOpen(LEADS_PATHS.chat)}
      onMakeClient={() => onOpen(LEADS_PATHS.client(id))}
      onNote={note}
    />
  );
}

export type AddLeadRouteProps = {
  api: LeadsApi;
  onOpen: (path: string) => void;
};

/**
 * Add lead. A business the relay already has (a 409 `lead_exists`) shows the duplicate notice with "Open the existing
 * record"; a field the relay turned away shows its reason; a lead that was added opens its page.
 */
export function AddLeadRoute({ api, onOpen }: AddLeadRouteProps) {
  const [extra, setExtra] = useState<Pick<AddLeadVm, "duplicate" | "error">>(
    {},
  );
  // The draft the form shows: kept here so a refused add keeps what was typed.
  const [draft, setDraft] = useState<AddLeadDraft>(EMPTY_DRAFT);
  const [sending, setSending] = useState(false);
  const submit = (typed: AddLeadDraft) => {
    if (sending) return;
    setSending(true);
    setDraft(typed);
    setExtra({});
    api.addLead(addLeadBody(typed)).then(
      (lead) => {
        setSending(false);
        onOpen(LEADS_PATHS.lead(lead.id));
      },
      (error: unknown) => {
        setSending(false);
        if (
          error instanceof SsApiError &&
          error.code === "lead_exists" &&
          typeof error.details?.existingId === "string"
        ) {
          setExtra({ duplicate: { id: error.details.existingId } });
          return;
        }
        setExtra({
          error:
            error instanceof SsApiError
              ? addFailureText(error.code, error.status)
              : addFailureText(undefined),
        });
      },
    );
  };
  return (
    <AddLeadScreen
      vm={{ draft, ...extra }}
      onSubmit={submit}
      onOpenExisting={(id) => onOpen(LEADS_PATHS.lead(id))}
      onCancel={() => onOpen(LEADS_PATHS.leads)}
    />
  );
}
