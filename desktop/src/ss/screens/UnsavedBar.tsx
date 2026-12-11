import { t } from "@signal-story/i18n";
import { Button } from "@signal-story/ui";
import type { CSSProperties } from "react";

// The unsaved-changes bar of the Settings screens. The library's dark Notice is the same bar, but it names itself
// "Notice:" in visually hidden text, which the copy check reads (known library gap, R37), so it is built here from the
// same tokens. Swap it for Notice when the harness fix lands.
// Scanned by tools/pixel/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

const BAR: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
  padding: "var(--ss-space-14) var(--ss-space-18)",
  borderRadius: "var(--ss-radius-14)",
  background: "var(--ss-color-ink)",
  color: "var(--ss-color-surface)",
  fontSize: "var(--ss-type-admin-item-size)",
  fontWeight: "var(--ss-type-admin-item-weight)",
};
const TEXT: CSSProperties = {
  display: "flex",
  flexDirection: "column",
};
const FAILED: CSSProperties = {
  fontSize: "var(--ss-type-admin-meta-size)",
  fontWeight: "var(--ss-type-admin-meta-weight)",
};
const ACTIONS: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-10)",
};

export type UnsavedBarProps = {
  onUndo: () => void;
  onSave: () => void;
  /** A field shows an error: Save cannot be clicked. */
  saveBlocked?: boolean;
  /** A Save is in flight: Save shows its ring and Undo waits. */
  saving?: boolean;
  /** The last Save was refused and no field says why. */
  failed?: boolean;
  /** What the bar says when the last Save was refused. Defaults to the Settings screens' words. */
  failedText?: string;
};

/** "You have changes that are not saved." with Undo and Save changes. */
export function UnsavedBar({
  onUndo,
  onSave,
  saveBlocked = false,
  saving = false,
  failed = false,
  failedText,
}: UnsavedBarProps) {
  return (
    <div role="status" style={BAR}>
      <div style={TEXT}>
        <span>{t("unsavedBar.message")}</span>
        {failed ? (
          <span style={FAILED}>{failedText ?? t("unsavedBar.failed")}</span>
        ) : null}
      </div>
      <div style={ACTIONS}>
        <Button
          size="admin-40"
          variant="onDark"
          disabled={saving}
          onClick={onUndo}
        >
          {t("unsavedBar.undo")}
        </Button>
        <Button
          size="admin-40"
          variant="primary"
          loading={saving}
          disabled={saveBlocked}
          onClick={onSave}
        >
          {t("unsavedBar.save")}
        </Button>
      </div>
    </div>
  );
}
