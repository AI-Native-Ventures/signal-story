import {
  EmptyState,
  SettingsLayout as LibrarySettingsLayout,
  SettingsNavRoutingProvider,
  type SettingsNavRouting,
  type SettingsSectionId,
} from "@signal-story/ui";
import { t } from "@signal-story/i18n";
import {
  type MouseEvent,
  type ReactNode,
  createContext,
  useContext,
  useMemo,
} from "react";

// The Settings list of 15 as the app routes it: where each item goes, which are built and which are not. The list itself
// (labels, order, look) is drawn by the library's SettingsLayout on every Settings board; this file gives it its links.
//
// A Settings item that is not built opens a holding page on a canary build (`SettingsHolding`) and looks switched off on any
// other, so nothing half built is in front of a client's admin. WHEN A TASK WIRES A SETTINGS PAGE (its route renders the real
// screen), it adds the item's id to BUILT_SETTINGS and changes nothing else here.

/** The address of each of the 15 items. */
export const SETTINGS_PATHS: Readonly<Record<SettingsSectionId, string>> = {
  plans: "/settings/plans",
  addons: "/settings/addons",
  rules: "/settings/rules",
  pay: "/settings/pay",
  entrepreneurs: "/settings/entrepreneurs",
  guide: "/settings/guide",
  messages: "/settings/messages",
  numbers: "/settings/numbers",
  people: "/settings/people",
  payfast: "/settings/payfast",
  biz: "/settings/biz",
  log: "/settings/activity",
  computer: "/settings/computer",
  connections: "/settings/connections",
  profile: "/settings/profile",
};

/** The items whose pages are built and routed. */
export const BUILT_SETTINGS: readonly SettingsSectionId[] = [
  "people",
  "log",
  "computer",
  "profile",
];

/** The item an address belongs to ("/settings/people/x" is People and access), or `null` for any other address. */
export function settingsItemAt(pathname: string): SettingsSectionId | null {
  const path = pathname.replace(/\/+$/, "");
  const ids = Object.keys(SETTINGS_PATHS) as SettingsSectionId[];
  return (
    ids.find(
      (id) =>
        path === SETTINGS_PATHS[id] ||
        path.startsWith(`${SETTINGS_PATHS[id]}/`),
    ) ?? null
  );
}

/** Whether an item is one a canary build shows as a holding page and any other build switches off. */
export function isHeldSetting(id: SettingsSectionId): boolean {
  return !BUILT_SETTINGS.includes(id);
}

/** The routing the library's Settings list is given on this build. */
export function settingsRouting(
  canary: boolean,
  open: (path: string) => void,
): SettingsNavRouting {
  const ids = Object.keys(SETTINGS_PATHS) as SettingsSectionId[];
  return {
    disabled: canary ? [] : ids.filter(isHeldSetting),
    href: (id) => `#${SETTINGS_PATHS[id]}`,
    onNavigate: (id, event: MouseEvent<HTMLElement>) => {
      event.preventDefault();
      open(SETTINGS_PATHS[id]);
    },
  };
}

const CanaryContext = createContext(false);

/** Whether the build this page is in is a canary build (set by `SettingsNavProvider`; `false` without one). */
export function useSettingsCanary(): boolean {
  return useContext(CanaryContext);
}

/** Gives every Settings page below it its list's links. The app shell puts this around the routes. */
export function SettingsNavProvider({
  canary,
  onNavigate,
  children,
}: {
  canary: boolean;
  onNavigate: (path: string) => void;
  children: ReactNode;
}) {
  const value = useMemo(
    () => settingsRouting(canary, onNavigate),
    [canary, onNavigate],
  );
  return (
    <CanaryContext.Provider value={canary}>
      <SettingsNavRoutingProvider value={value}>
        {children}
      </SettingsNavRoutingProvider>
    </CanaryContext.Provider>
  );
}

/** The page of a Settings item that is not built yet (canary builds only): the Settings frame and the holding words. */
export function SettingsHolding({ id }: { id: SettingsSectionId }) {
  const name = t(`shells.settingsLayout.items.${id}`);
  return (
    <LibrarySettingsLayout active={id} heading={name}>
      <EmptyState
        icon="clock"
        title={t("holding.heading")}
        description={t("holding.body", { section: name })}
      />
    </LibrarySettingsLayout>
  );
}
