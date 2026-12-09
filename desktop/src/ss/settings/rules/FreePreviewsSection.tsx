import { t } from "@signal-story/i18n";
import { ChoicePill, SettingRow, Switch } from "@signal-story/ui";
import { type CSSProperties, useId } from "react";
import type {
  ConfirmMode,
  FreePreviewsValues,
} from "./RulesTimersScreen.vm.ts";
import { Quantity, countError, hasErrors } from "./rulesFields.tsx";
import type { RulesSection, RulesSectionContext } from "./sections.ts";
import { saveDraft, useSectionDraft } from "./useSectionDraft.ts";

// "Free previews from the website": what a visitor must confirm, and the limits on free previews and their codes. The
// keys are the preview.* settings Phase 3 registers (P3-T09).
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

type Draft = {
  confirm: ConfirmMode;
  perContact: string;
  codeMinutes: string;
  wrongTries: string;
  perDevicePerDay: string;
  realEmailsOnly: boolean;
};

const toDraft = (v: FreePreviewsValues): Draft => ({
  confirm: v.confirm,
  perContact: String(v.perContact),
  codeMinutes: String(v.codeMinutes),
  wrongTries: String(v.wrongTries),
  perDevicePerDay: String(v.perDevicePerDay),
  realEmailsOnly: v.realEmailsOnly,
});

const LIST: CSSProperties = { display: "flex", flexDirection: "column" };
const PILLS: CSSProperties = { display: "flex", gap: "var(--ss-space-8)" };

const COUNTS = [
  ["perContact", "perContact", "perContact", undefined],
  ["codeMinutes", "codes", "codes", "minutes"],
  ["wrongTries", "wrongTries", "wrongTries", undefined],
  ["perDevicePerDay", "perDevice", "perDevice", undefined],
] as const;

export function useFreePreviewsSection({
  vm,
  onSave,
}: RulesSectionContext): RulesSection {
  const ids = useId();
  const d = useSectionDraft(toDraft(vm.freePreviews));
  const { draft } = d;
  const errors = {
    perContact: countError(draft.perContact, 1, 999),
    codeMinutes: countError(draft.codeMinutes, 1, 999),
    wrongTries: countError(draft.wrongTries, 1, 999),
    perDevicePerDay: countError(draft.perDevicePerDay, 1, 999),
  };

  return {
    key: "free_previews",
    title: t("p6.rules.sections.freePreviews"),
    order: 5,
    dirty: () => d.dirty,
    undo: d.undo,
    save: () => {
      const sent = draft;
      const changes: Partial<FreePreviewsValues> = {};
      if (draft.confirm !== d.base.confirm) changes.confirm = draft.confirm;
      for (const key of [
        "perContact",
        "codeMinutes",
        "wrongTries",
        "perDevicePerDay",
      ] as const) {
        if (draft[key] !== d.base[key])
          changes[key] = Number(draft[key].trim());
      }
      if (draft.realEmailsOnly !== d.base.realEmailsOnly)
        changes.realEmailsOnly = draft.realEmailsOnly;
      return saveDraft({
        invalid: hasErrors(errors),
        send: () =>
          Object.keys(changes).length > 0
            ? onSave?.({ freePreviews: changes })
            : undefined,
        done: () => d.saved(sent),
        refused: d.refused,
      });
    },
    render: () => (
      <div style={LIST}>
        <SettingRow
          labelId={`${ids}-confirm`}
          label={t("p6.rules.freePreviews.confirm")}
        >
          {/* biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border, legend placement and min-width the board does not draw */}
          <div role="group" aria-labelledby={`${ids}-confirm`} style={PILLS}>
            <ChoicePill
              surface="admin"
              selected={draft.confirm === "both"}
              onChange={() => d.edit((x) => ({ ...x, confirm: "both" }))}
            >
              {t("p6.rules.freePreviews.confirmBoth")}
            </ChoicePill>
            <ChoicePill
              surface="admin"
              selected={draft.confirm === "whatsapp"}
              onChange={() => d.edit((x) => ({ ...x, confirm: "whatsapp" }))}
            >
              {t("p6.rules.freePreviews.confirmWhatsapp")}
            </ChoicePill>
          </div>
        </SettingRow>
        {COUNTS.map(([field, label, , unit]) => (
          <SettingRow key={field} label={t(`p6.rules.freePreviews.${label}`)}>
            <Quantity
              value={draft[field]}
              unit={unit ? t(`p6.rules.freePreviews.${unit}`) : undefined}
              label={t(`p6.rules.freePreviews.${label}`)}
              error={errors[field] ?? d.server[field]}
              onChange={(value) =>
                d.edit((x) => ({ ...x, [field]: value }), [field])
              }
            />
          </SettingRow>
        ))}
        <SettingRow
          labelId={`${ids}-real`}
          label={t("p6.rules.freePreviews.realEmails")}
          note={t("p6.rules.freePreviews.realEmailsNote")}
        >
          <Switch
            surface="admin"
            labelledBy={`${ids}-real`}
            checked={draft.realEmailsOnly}
            onChange={(checked) =>
              d.edit((x) => ({ ...x, realEmailsOnly: checked }))
            }
          />
        </SettingRow>
      </div>
    ),
  };
}
