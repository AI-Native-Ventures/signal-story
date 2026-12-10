import { t } from "@signal-story/i18n";
import { SettingsLayout } from "@signal-story/ui";
import { type SettingsFormProps, useSettingsForm } from "./SettingsForm.tsx";
import type { SettingsPayVm } from "./SettingsPay.vm.ts";
import { settingsPaySections } from "./settingsPaySections.tsx";

// admin/SettingsPay: Settings, Commission and billing: the three commission steps, a person for support, billing, and clients
// who tell a friend. The cards are data (settingsPaySections.tsx) drawn by the shared settings form on the library's
// SettingsLayout. The header figure is the sum of the three step rows as typed; the hints quote the saved settings.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type SettingsPayScreenProps = {
  vm: SettingsPayVm;
  /** Called with each valid edit as it is made. */
  onChange?: SettingsFormProps["onChange"];
  /** Called once with every changed key (the batch). A rejection with `status: 403` turns the page read only. */
  onSave?: SettingsFormProps["onSave"];
  onUndo?: () => void;
};

/** Settings, Commission and billing. */
export function SettingsPayScreen({
  vm,
  onChange,
  onSave,
  onUndo,
}: SettingsPayScreenProps) {
  const form = useSettingsForm({
    sections: settingsPaySections(vm.values),
    values: vm.values,
    unsaved: vm.unsaved,
    readOnly: vm.readOnly,
    onChange,
    onSave,
    onUndo,
  });
  return (
    <SettingsLayout
      active="pay"
      counts={vm.needsCount ? { needs: vm.needsCount } : undefined}
      heading={t("settingsPay.title")}
      after={form.bar}
    >
      {form.cards}
    </SettingsLayout>
  );
}
