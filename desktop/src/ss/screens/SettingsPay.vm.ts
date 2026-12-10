import type { SettingValue } from "./settingsForm.ts";

/**
 * The Settings, Commission and billing screen's view model. `values` are the saved settings by key as the server stores them: text
 * words (`anyone`, `work_days`), whole numbers (counts, days, cents) and on/off. A key that is missing (the billing and tell-a-friend rows wait on Phases 3 and 4) leaves its row disabled. `outreach.ignored_hours` is read only here, for the hints.
 */
export type SettingsPayVm = {
  /** The unsaved bar shows on first paint (the board draws it). It also shows after any edit. */
  unsaved?: boolean;
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  /** The person may look and not change (a 403 on the settings): no bar, nothing editable. */
  readOnly?: boolean;
  values: Record<string, SettingValue | undefined>;
};
