import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Button,
  HairlineRow,
  PageTitle,
  SectionTitle,
  SubNav,
} from "@signal-story/ui";
import type { CSSProperties, ReactNode } from "react";

// The frame every Settings board shares: the admin nav, the "Settings" title, the side list of sections and the
// column of cards beside it. Built from library components and the boards' literal layout sizes (no Settings
// layout component exists in packages/ui yet; the arrangement is flex rules only).
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type SettingsSectionId =
  | "plans"
  | "addons"
  | "rules"
  | "pay"
  | "entrepreneurs"
  | "guide"
  | "messages"
  | "numbers"
  | "people"
  | "payfast"
  | "biz"
  | "log"
  | "computer"
  | "connections"
  | "profile";

/** The 15 sections in the order every Settings board draws them. */
const SECTIONS: readonly SettingsSectionId[] = [
  "plans",
  "addons",
  "rules",
  "pay",
  "entrepreneurs",
  "guide",
  "messages",
  "numbers",
  "people",
  "payfast",
  "biz",
  "log",
  "computer",
  "connections",
  "profile",
];

const ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-28)",
  alignItems: "flex-start",
};
const COLUMN: CSSProperties = {
  flex: "999 1 560px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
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
const BAR_ACTIONS: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-10)",
};

/**
 * The unsaved-changes bar. The library's dark Notice is the same bar but names itself "Notice:" in hidden text, which
 * the copy check reads, so it is built here from the same tokens until the harness is fixed. `saveBlocked` keeps Save
 * from being clicked while a field shows an error.
 */
export function UnsavedBar({
  onUndo,
  onSave,
  saveBlocked = false,
}: {
  onUndo: () => void;
  onSave: () => void;
  saveBlocked?: boolean;
}) {
  return (
    <div role="status" style={BAR}>
      <span>{t("settingsLayout.unsaved")}</span>
      <div style={BAR_ACTIONS}>
        <Button size="admin-40" variant="onDark" onClick={onUndo}>
          {t("settingsLayout.undo")}
        </Button>
        <Button
          size="admin-40"
          variant="primary"
          disabled={saveBlocked}
          onClick={onSave}
        >
          {t("settingsLayout.save")}
        </Button>
      </div>
    </div>
  );
}

const LABEL: CSSProperties = {
  flex: "1 1 260px",
  fontSize: "var(--ss-type-admin-item-size)",
  fontWeight: "var(--ss-type-admin-item-weight)",
};
const NOTE: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-admin-caption-size)",
  fontWeight: "var(--ss-type-admin-caption-weight)",
  color: "var(--ss-color-muted)",
};
const CONTROL: CSSProperties = {
  display: "inline-flex",
  alignItems: "center",
  gap: "var(--ss-space-6)",
};
const UNIT: CSSProperties = {
  fontSize: "var(--ss-type-admin-meta-size)",
  fontWeight: "var(--ss-type-admin-meta-weight)",
  color: "var(--ss-color-muted)",
};

/** One setting: its words on the left (with an optional line under), its control on the right, a hairline under. */
export function SettingRow({
  labelId,
  label,
  note,
  children,
}: {
  labelId?: string;
  label: ReactNode;
  note?: ReactNode;
  children: ReactNode;
}) {
  return (
    <HairlineRow surface="admin" wrap>
      <span id={labelId} style={LABEL}>
        {label}
        {note !== undefined ? <span style={NOTE}>{note}</span> : null}
      </span>
      {children}
    </HairlineRow>
  );
}

/** A control with the words beside it ("and 18:00", "minutes"). With no words the board still draws the 6px gap. */
export function WithUnit({
  unit = "",
  children,
}: {
  unit?: string;
  children: ReactNode;
}) {
  return (
    <span style={CONTROL}>
      {children}
      <span style={UNIT}>{unit}</span>
    </span>
  );
}

export type SettingsLayoutProps = {
  active: SettingsSectionId;
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  /** The `h2` over the cards. */
  heading: string;
  /** The unsaved bar, when it shows. */
  bar?: ReactNode;
  /** A plain left click on a section link. */
  onNavigate?: (id: SettingsSectionId) => void;
  children: ReactNode;
};

/** The admin Settings page: nav, title, section list, and the cards of one section. */
export function SettingsLayout({
  active,
  needsCount,
  heading,
  bar,
  onNavigate,
  children,
}: SettingsLayoutProps) {
  return (
    <AdminShell
      nav={
        <AdminNav
          active="settings"
          counts={needsCount ? { needs: needsCount } : undefined}
        />
      }
    >
      <PageTitle surface="admin">{t("settingsLayout.title")}</PageTitle>
      <div style={ROW}>
        <SubNav
          label={t("settingsLayout.nav.label")}
          active={active}
          items={SECTIONS.map((id) => ({
            id,
            label: t(`settingsLayout.nav.items.${id}`),
            href: `#settings-${id}`,
          }))}
          onNavigate={(id, event) => {
            if (onNavigate) {
              event.preventDefault();
              onNavigate(id as SettingsSectionId);
            }
          }}
        />
        <div style={COLUMN}>
          <SectionTitle>{heading}</SectionTitle>
          {children}
          {bar}
        </div>
      </div>
    </AdminShell>
  );
}
