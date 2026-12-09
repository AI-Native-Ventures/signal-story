import { t } from "@signal-story/i18n";
import type { CSSProperties } from "react";
import type { SendingValues } from "./RulesTimersScreen.vm.ts";
import {
  Quantity,
  SENDING_CEILING,
  SENDING_FLOOR,
  TIME,
  countError,
  hasErrors,
} from "./rulesFields.tsx";
import type { RulesSection, RulesSectionContext } from "./sections.ts";
import { saveDraft, useSectionDraft } from "./useSectionDraft.ts";

// "Sending": new chats a day per number and the hours messages may go out. The hours may only narrow 08:00 to 18:00.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

type Draft = { newChatsPerDay: string; from: string; to: string };

const toDraft = (s: SendingValues): Draft => ({
  newChatsPerDay: String(s.newChatsPerDay),
  from: s.from,
  to: s.to,
});

const ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
};
const LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-item-size)",
  fontWeight: "var(--ss-type-admin-item-weight)",
};
const PAIR: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-8)",
};

/** The error under each hours field, or nothing. Times compare as text: "HH:MM" sorts like the clock. */
function hoursErrors(draft: Draft) {
  const from = draft.from.trim();
  const to = draft.to.trim();
  const out: { from?: string; to?: string } = {};
  if (!TIME.test(from)) out.from = t("settingsNumbers.errors.timeShape");
  else if (from < SENDING_FLOOR)
    out.from = t("settingsNumbers.errors.windowFloor", {
      floor: SENDING_FLOOR,
    });
  if (!TIME.test(to)) out.to = t("settingsNumbers.errors.timeShape");
  else if (to > SENDING_CEILING)
    out.to = t("p6.rules.errors.endCeiling", { ceiling: SENDING_CEILING });
  if (!out.from && !out.to && from >= to)
    out.from = t("settingsNumbers.errors.windowOrder", { end: to });
  return out;
}

export function useSendingSection({
  vm,
  onSave,
}: RulesSectionContext): RulesSection {
  const d = useSectionDraft(toDraft(vm.sending));
  const { draft } = d;
  const hours = hoursErrors(draft);
  const errors = {
    newChatsPerDay: countError(draft.newChatsPerDay, 0, 999),
    from: hours.from,
    to: hours.to,
  };

  return {
    key: "sending",
    title: t("p6.rules.sections.sending"),
    order: 4,
    dirty: () => d.dirty,
    undo: d.undo,
    save: () => {
      const sent = draft;
      const changes: Partial<SendingValues> = {};
      if (draft.newChatsPerDay !== d.base.newChatsPerDay)
        changes.newChatsPerDay = Number(draft.newChatsPerDay.trim());
      if (draft.from !== d.base.from) changes.from = draft.from.trim();
      if (draft.to !== d.base.to) changes.to = draft.to.trim();
      return saveDraft({
        invalid: hasErrors(errors),
        send: () =>
          Object.keys(changes).length > 0
            ? onSave?.({ sending: changes })
            : undefined,
        done: () => d.saved(sent),
        refused: d.refused,
      });
    },
    render: () => (
      <>
        <div style={ROW}>
          <span style={LABEL}>{t("p6.rules.sending.newChats")}</span>
          <Quantity
            value={draft.newChatsPerDay}
            label={t("p6.rules.sending.newChats")}
            error={errors.newChatsPerDay ?? d.server.newChatsPerDay}
            onChange={(value) =>
              d.edit(
                (x) => ({ ...x, newChatsPerDay: value }),
                ["newChatsPerDay"],
              )
            }
          />
        </div>
        <div style={ROW}>
          <span style={LABEL}>{t("p6.rules.sending.hours")}</span>
          <span style={PAIR}>
            <Quantity
              width={120}
              value={draft.from}
              label={t("p6.rules.sending.fromLabel")}
              error={errors.from ?? d.server.start}
              onChange={(value) =>
                d.edit((x) => ({ ...x, from: value }), ["start"])
              }
            />
            <span>{t("p6.rules.sending.to")}</span>
            <Quantity
              value={draft.to}
              label={t("p6.rules.sending.toLabel")}
              error={errors.to ?? d.server.end}
              onChange={(value) =>
                d.edit((x) => ({ ...x, to: value }), ["end"])
              }
            />
          </span>
        </div>
      </>
    ),
  };
}
