import { t } from "@signal-story/i18n";
import {
  type MouseEvent,
  type ReactNode,
  createContext,
  useContext,
} from "react";
import { PageTitle } from "../lists/PageTitle.tsx";
import { SectionTitle } from "../lists/SectionTitle.tsx";
import { AdminNav, type AdminNavId } from "./AdminNav.tsx";
import { AdminShell } from "./AdminShell.tsx";
import { SubNav } from "./SubNav.tsx";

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

/** The 15 sections in the order every Settings board lists them. */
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

/** What the app around a Settings page decides for the list of sections: where each link goes and which are switched off. */
export type SettingsNavRouting = {
  /** Sections that look switched off (they cannot be followed). */
  disabled?: readonly SettingsSectionId[];
  /** Where a section goes. Default `#settings-<id>`. */
  href?: (id: SettingsSectionId) => string;
  /** Called for a plain left click on a section link; call `preventDefault()` to navigate without a page load. */
  onNavigate?: (id: SettingsSectionId, event: MouseEvent<HTMLElement>) => void;
};

const RoutingContext = createContext<SettingsNavRouting>({});

/**
 * Gives every `SettingsLayout` below it the app's routing for the list of sections, as `AdminNavRoutingProvider` does for
 * the admin nav: the screens draw the whole board and know nothing about the router. A prop on a layout still wins.
 */
export function SettingsNavRoutingProvider({
  value,
  children,
}: {
  value: SettingsNavRouting;
  children: ReactNode;
}) {
  return (
    <RoutingContext.Provider value={value}>{children}</RoutingContext.Provider>
  );
}

export type SettingsLayoutProps = {
  /** The section on screen. */
  active: SettingsSectionId;
  /** The numbers at the right end of nav rows (the red "Needs a person" count). */
  counts?: Partial<Record<AdminNavId, number>>;
  /** The `h2` over the cards. */
  heading: string;
  /** Whatever follows the cards in the column, such as the unsaved-changes bar. */
  after?: ReactNode;
  /** Called for a plain left click on a section link (a Cmd, Ctrl or Shift click is left to the browser). */
  onNavigate?: (id: SettingsSectionId, event: MouseEvent<HTMLElement>) => void;
  /** The cards. */
  children: ReactNode;
};

/**
 * The admin Settings page: the admin nav (Settings current), the "Settings" title, the list of 15 sections and, beside
 * it, a column holding the section heading and its cards.
 */
export function SettingsLayout({
  active,
  counts,
  heading,
  after,
  onNavigate,
  children,
}: SettingsLayoutProps) {
  const routing = useContext(RoutingContext);
  const disabled = routing.disabled ?? [];
  const hrefOf = routing.href ?? ((id: SettingsSectionId) => `#settings-${id}`);
  const go = onNavigate ?? routing.onNavigate;
  return (
    <AdminShell nav={<AdminNav active="settings" counts={counts} />}>
      <PageTitle surface="admin">{t("shells.settingsLayout.title")}</PageTitle>
      <div className="ss-settings-layout">
        <SubNav
          label={t("shells.settingsLayout.label")}
          active={active}
          items={SECTIONS.map((id) => ({
            id,
            label: t(`shells.settingsLayout.items.${id}`),
            href: hrefOf(id),
            disabled: disabled.includes(id),
          }))}
          onNavigate={(id, event) => go?.(id as SettingsSectionId, event)}
        />
        <div className="ss-settings-layout__column">
          <SectionTitle>{heading}</SectionTitle>
          {children}
          {after}
        </div>
      </div>
    </AdminShell>
  );
}
