import { Notice } from "@signal-story/ui";
import { UnsavedBar, type UnsavedBarProps } from "./UnsavedBar.tsx";

// What follows the cards of a Settings screen that can be refused for role: the "not allowed" banner (a 403) and the unsaved
// bar. The state behind it is `useSettingsDraft` (`visible`, `forbidden`, `saving`, `unplaced`, `saveChanges`).
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type SettingsSaveAreaProps = UnsavedBarProps & {
  /** The bar is on screen (`visible` from `useSettingsDraft`). */
  visible: boolean;
  /** The last Save was a 403 (`forbidden` from `useSettingsDraft`). */
  forbidden: boolean;
  /** What the banner says, for this screen ("Your role cannot change prices."). */
  forbiddenText: string;
};

/** The danger banner for a refused role, then the unsaved bar. */
export function SettingsSaveArea({
  visible,
  forbidden,
  forbiddenText,
  ...bar
}: SettingsSaveAreaProps) {
  return (
    <>
      {forbidden ? (
        <Notice surface="admin" tone="danger">
          {forbiddenText}
        </Notice>
      ) : null}
      {visible ? <UnsavedBar {...bar} /> : null}
    </>
  );
}
