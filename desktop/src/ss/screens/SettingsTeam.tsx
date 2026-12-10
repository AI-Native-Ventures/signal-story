import { t } from "@signal-story/i18n";
import {
  Badge,
  Button,
  Card,
  FactRows,
  SettingsLayout,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import { type SettingsFormProps, useSettingsForm } from "./SettingsForm.tsx";
import { settingsTeamSections } from "./settingsTeamSections.tsx";
import type { SettingsTeamVm } from "./SettingsTeam.vm.ts";

// admin/SettingsTeam: Settings, Entrepreneurs: who may join, when they are paused, what happens when they leave, bringing in
// others, and the agreement. The cards are data (settingsTeamSections.tsx) drawn by the shared settings form; the frame is the
// library's SettingsLayout. "Edit the agreement" and "Ask everyone to sign again" are drawn and open nothing yet.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

const BUTTONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-10)",
};

export type SettingsTeamScreenProps = {
  vm: SettingsTeamVm;
  /** Called with each valid edit as it is made. */
  onChange?: SettingsFormProps["onChange"];
  /** Called once with every changed key (the batch). A rejection with `status: 403` turns the page read only. */
  onSave?: SettingsFormProps["onSave"];
  onUndo?: () => void;
};

/** Settings, Entrepreneurs. */
export function SettingsTeamScreen({
  vm,
  onChange,
  onSave,
  onUndo,
}: SettingsTeamScreenProps) {
  const form = useSettingsForm({
    sections: settingsTeamSections(),
    values: vm.values,
    unsaved: vm.unsaved,
    readOnly: vm.readOnly,
    onChange,
    onSave,
    onUndo,
  });
  const { agreement } = vm;
  return (
    <SettingsLayout
      active="entrepreneurs"
      counts={vm.needsCount ? { needs: vm.needsCount } : undefined}
      heading={t("settingsTeam.title")}
      after={form.bar}
    >
      {form.cards}
      <Card
        title={t("settingsTeam.agreement.title")}
        action={
          <Badge tone="neutral">
            {t("settingsTeam.agreement.version", {
              version: agreement.version,
            })}
          </Badge>
        }
      >
        <FactRows
          rows={[
            {
              id: "changed",
              label: t("settingsTeam.agreement.lastChanged"),
              value: agreement.lastChanged,
            },
            {
              id: "signed",
              label: t("settingsTeam.agreement.signedBy"),
              value: t("settingsTeam.agreement.signedValue", {
                signed: agreement.signed,
                of: agreement.of,
              }),
            },
          ]}
        />
        {/* Drawn and open nothing yet (the agreement editor comes later). */}
        <div style={BUTTONS}>
          <Button size="admin-34" variant="secondary">
            {t("settingsTeam.agreement.edit")}
          </Button>
          <Button size="admin-34" variant="secondary">
            {t("settingsTeam.agreement.askAgain")}
          </Button>
        </div>
      </Card>
    </SettingsLayout>
  );
}
