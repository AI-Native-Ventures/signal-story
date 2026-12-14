import { t } from "@signal-story/i18n";
import type { CSSProperties } from "react";
import type { RulesPatch, SendingValues } from "./RulesTimersScreen.vm.ts";
import {
  Quantity,
  SENDING_CEILING,
  SENDING_FLOOR,
  SettingLine,
  TIME,
  countError,
  hasErrors,
} from "./rulesFields.tsx";
import type { RulesSection, RulesSectionContext } from "./sections.ts";
import { SectionInvalid, useSectionDraft } from "./useSectionDraft.ts";

// "Sending": new chats a day per number and the hours messages may go out. The hours may only narrow 08:00 to 18:00.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

type Draft = { newChatsPerDay: string; from: string; to: string };

const toDraft = (s: SendingValues): Draft => ({
  newChatsPerDay: String(s.newChatsPerDay),
  from: s.from,
  to: s.to,
});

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

export function useSendingSection({ vm }: RulesSectionContext): RulesSection {
  const d = useSectionDraft(toDraft(vm.sending));
  const { draft } = d;
  const hours = hoursErrors(draft);
  const errors = {
    newChatsPerDay: countError(draft.newChatsPerDay, 0, 999),
    from: hours.from,
    to: hours.to,
  };

  // Differing caps are relay truth the one shown number cannot hold. Until a save makes every cap the shown value, an
  // edited cap is still unsaved work even when the shown (lowest) cap happens to equal the typed value: the other
  // numbers may still hold their own caps. `unsettled` is what tells the two apart from a page that merely opened on
  // differing caps, which is clean and only noted.
  const capOutstanding =
    vm.sending.capsDiffer === true && d.unsettled("newChatsPerDay");

  return {
    key: "sending",
    title: t("p6.rules.sections.sending"),
    order: 4,
    dirty: () => d.dirty || capOutstanding,
    undo: d.undo,
    save: (): RulesPatch => {
      if (hasErrors(errors)) throw new SectionInvalid();
      const changes: Partial<SendingValues> = {};
      if (draft.newChatsPerDay !== d.base.newChatsPerDay || capOutstanding)
        changes.newChatsPerDay = Number(draft.newChatsPerDay.trim());
      if (draft.from !== d.base.from) changes.from = draft.from.trim();
      if (draft.to !== d.base.to) changes.to = draft.to.trim();
      return Object.keys(changes).length > 0 ? { sending: changes } : {};
    },
    settle: () => d.saved(draft),
    refuse: d.refused,
    render: () => (
      <>
        <SettingLine label={t("p6.rules.sending.newChats")}>
          <Quantity
            value={draft.newChatsPerDay}
            label={t("p6.rules.sending.newChats")}
            error={
              errors.newChatsPerDay ??
              d.server.newChatsPerDay ??
              (vm.sending.capsDiffer
                ? t("p6.rules.errors.capsDiffer")
                : undefined)
            }
            onChange={(value) =>
              d.edit(
                (x) => ({ ...x, newChatsPerDay: value }),
                ["newChatsPerDay"],
              )
            }
          />
        </SettingLine>
        <SettingLine label={t("p6.rules.sending.hours")}>
          <span style={PAIR}>
            <Quantity
              width={120}
              time
              value={draft.from}
              label={t("p6.rules.sending.fromLabel")}
              error={errors.from ?? d.server.start}
              onChange={(value) =>
                d.edit((x) => ({ ...x, from: value }), ["start"])
              }
            />
            <span>{t("p6.rules.sending.to")}</span>
            <Quantity
              time
              value={draft.to}
              label={t("p6.rules.sending.toLabel")}
              error={errors.to ?? d.server.end}
              onChange={(value) =>
                d.edit((x) => ({ ...x, to: value }), ["end"])
              }
            />
          </span>
        </SettingLine>
      </>
    ),
  };
}
