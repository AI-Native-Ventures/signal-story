import type { SettingValue } from "./settingsForm.ts";

/**
 * The Settings, Entrepreneurs screen's view model. `values` are the saved settings by key as the server stores them: text
 * words (`anyone`, `work_days`), whole numbers (counts, days, cents) and on/off. A key that is missing leaves its row disabled.
 */
export type SettingsTeamVm = {
  /** The unsaved bar shows on first paint (the board draws it). It also shows after any edit. */
  unsaved?: boolean;
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  /** The person may look and not change (a 403 on the settings): no bar, nothing editable. */
  readOnly?: boolean;
  values: Record<string, SettingValue | undefined>;
  agreement: {
    version: number;
    /** "8 December". */
    lastChanged: string;
    signed: number;
    of: number;
  };
};
