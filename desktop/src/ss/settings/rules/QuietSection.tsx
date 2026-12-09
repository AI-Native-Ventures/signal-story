import { t } from "@signal-story/i18n";
import { StepFlow, StepFlowItem } from "@signal-story/ui";
import type { RulesSection, RulesSectionContext } from "./sections.ts";
import { Quantity, countError, hasErrors } from "./rulesFields.tsx";
import { saveDraft, useSectionDraft } from "./useSectionDraft.ts";
import type { QuietValues } from "./RulesTimersScreen.vm.ts";

// "When an owner goes quiet": an offer or preview was sent, nobody answered. Settings outreach.ignored_hours and
// calls.max_tries (1 to 10).
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

type Draft = { quietHours: string; callTries: string };

const toDraft = (q: QuietValues): Draft => ({
  quietHours: String(q.quietHours),
  callTries: String(q.callTries),
});

export function useQuietSection({
  vm,
  onSave,
}: RulesSectionContext): RulesSection {
  const d = useSectionDraft(toDraft(vm.quiet));
  const { draft } = d;
  const errors = {
    quietHours: countError(draft.quietHours, 1, 999),
    callTries: countError(draft.callTries, 1, 10),
  };
  const title = t("p6.rules.sections.quiet");

  const patch = () => {
    const out: Partial<QuietValues> = {};
    if (draft.quietHours !== d.base.quietHours)
      out.quietHours = Number(draft.quietHours.trim());
    if (draft.callTries !== d.base.callTries)
      out.callTries = Number(draft.callTries.trim());
    return out;
  };

  return {
    key: "quiet",
    title,
    order: 1,
    dirty: () => d.dirty,
    undo: d.undo,
    save: () => {
      const sent = draft;
      const changes = patch();
      return saveDraft({
        invalid: hasErrors(errors),
        send: () =>
          Object.keys(changes).length > 0
            ? onSave?.({ quiet: changes })
            : undefined,
        done: () => d.saved(sent),
        refused: d.refused,
      });
    },
    render: () => (
      <StepFlow label={title}>
        <StepFlowItem title={t("p6.rules.quiet.offerSent")}>
          {t("p6.rules.quiet.agentSends")}
        </StepFlowItem>
        <StepFlowItem
          control={
            <Quantity
              value={draft.quietHours}
              unit={t("p6.rules.quiet.hoursUnit")}
              label={t("p6.rules.quiet.hoursLabel")}
              error={errors.quietHours ?? d.server.quietHours}
              onChange={(value) =>
                d.edit((x) => ({ ...x, quietHours: value }), ["quietHours"])
              }
            />
          }
        >
          {t("p6.rules.quiet.hoursText")}
        </StepFlowItem>
        <StepFlowItem
          control={
            <Quantity
              value={draft.callTries}
              unit={t("p6.rules.quiet.callsUnit")}
              label={t("p6.rules.quiet.callsLabel")}
              error={errors.callTries ?? d.server.callTries}
              onChange={(value) =>
                d.edit((x) => ({ ...x, callTries: value }), ["callTries"])
              }
            />
          }
        >
          {t("p6.rules.quiet.callsText")}
        </StepFlowItem>
        <StepFlowItem title={t("p6.rules.quiet.lost")} last>
          {t("p6.rules.quiet.lostText")}
        </StepFlowItem>
      </StepFlow>
    ),
  };
}
