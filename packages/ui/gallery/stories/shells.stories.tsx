import type { MouseEvent, ReactElement } from "react";
import { Button } from "../../src/buttons/Button.tsx";
import { IconButton } from "../../src/buttons/IconButton.tsx";
import { Icon } from "../../src/icons/Icon.tsx";
import { AdminNav, type AdminNavId } from "../../src/shells/AdminNav.tsx";
import { AdminShell } from "../../src/shells/AdminShell.tsx";
import { NavItem } from "../../src/shells/NavItem.tsx";
import { PhoneShell } from "../../src/shells/PhoneShell.tsx";
import { PhoneTopBar } from "../../src/shells/PhoneTopBar.tsx";
import { StickyFooter } from "../../src/shells/StickyFooter.tsx";
import { SubNav, SubNavItem, type SubNavLink } from "../../src/shells/SubNav.tsx";
import { TabBar, TabBarItem, type TabBarLink } from "../../src/shells/TabBar.tsx";
import { Tab, UnderlineTabs, type TabLink } from "../../src/shells/UnderlineTabs.tsx";
import { Avatar } from "../../src/status/Avatar.tsx";
import { Dot } from "../../src/status/Dot.tsx";
import type { Story, StoryRef } from "../types.ts";
import { type CellState, cellStory, forced, record, variantStory } from "./choices.kit.tsx";

// Shells family (inventory 2.1 to 2.3, 2.5 and the shell parts of 5). Story ids all start with `shells-`, so
// `pnpm -C packages/ui test:visual --grep shells` runs this family.
//
// 1. One story per approved state (default, hover, focus, pressed, selected, disabled) of the four state components:
//    admin.nav-item, admin.subnav-item, admin.tab, phone.tab-bar-item, each against its cell on a Component states board.
// 2. One story per variant, against the element on its example board.
// 3. Shell stories: the real AdminShell and PhoneShell are drawn at full size and clipped to the chrome only (see
//    `clipped`). The board crop is the same chrome element, so page content that belongs to other families is not compared.
// 4. `shells-live-*` stories have no ref: keyboard and landmark tests (test/shells.spec.ts) and the focus test run on them.
//
// Sizes: regions the CSS fixes (nav 232 x 900, sub-nav 220, bars 390 wide, 56 and 64 high rows) are written as numbers.
// Text, counts and labels size from the font, so no story pins a width measured on one machine.

declare global {
  interface Window {
    /** Written by `navigate` below: one `<story>:<item>` entry per followed link. Read by test/shells.spec.ts. */
    __ssNav?: string[];
  }
}

const STATES: CellState[] = ["default", "hover", "focus", "pressed", "selected", "disabled"];

// ---------------------------------------------------------------------------------------------------------
// Story-only content copied from the boards. The count on "Needs a person" is a nav-specific red pill: Task 13
// has no component for it (Badge is a tinted label, Dot has no number), so it is drawn from the board markup here
// and passed in through the nav's slot. The nav itself draws no badge.
// ---------------------------------------------------------------------------------------------------------

const NEEDS_COUNT = (
  <span
    style={{
      minWidth: 22,
      height: 22,
      padding: "0 6px",
      boxSizing: "border-box",
      borderRadius: 11,
      background: "#8E1B1B",
      color: "#FFFFFF",
      fontSize: 12,
      fontWeight: 700,
      display: "flex",
      alignItems: "center",
      justifyContent: "center",
    }}
  >
    5
  </span>
);

const SETTINGS_PAGES: SubNavLink[] = [
  ["plans", "Plans and prices"],
  ["addons", "Add-ons"],
  ["rules", "Rules and timers"],
  ["pay", "Commission and billing"],
  ["team", "Entrepreneurs"],
  ["guide", "Training and guide"],
  ["msgs", "Messages"],
  ["numbers", "Sending numbers"],
  ["people", "People and access"],
  ["payfast", "Payment provider"],
  ["biz", "Business details"],
  ["log", "Activity log"],
  ["computer", "This computer"],
  ["connections", "Connections"],
  ["profile", "My profile"],
].map(([id, label]) => ({ id: id as string, label: label as string, href: `#${id}` }));

const tabs = (labels: string[]): TabLink[] => labels.map((label) => ({ id: label, label, href: `#${label}` }));

const CLIENT_TABS: TabBarLink[] = [
  { id: "Home", label: "Home", icon: "home", href: "#home" },
  { id: "Posts", label: "Posts", icon: "grid", href: "#posts" },
  { id: "Photos", label: "Photos", icon: "camera", href: "#photos" },
  { id: "My plan", label: "My plan", icon: "card", href: "#plan" },
];

const ENTREPRENEUR_TABS: TabBarLink[] = [
  { id: "Calls", label: "Calls", icon: "phone", href: "#calls" },
  { id: "Clients", label: "Clients", icon: "users", href: "#clients" },
  { id: "Earnings", label: "Earnings", icon: "card", href: "#earnings" },
  { id: "Guide", label: "Guide", icon: "book", href: "#guide" },
];

/**
 * The help, alerts and account cluster at the right of the entrepreneur top bar. Help and alerts are phone plain icon
 * buttons (Task 10); the unread dot is a Dot and the account is an Avatar (Task 13), each in its 44 px link.
 */
function EntrepreneurCluster() {
  const link = {
    flex: "none",
    position: "relative",
    width: 44,
    height: 44,
    display: "flex",
    alignItems: "center",
    justifyContent: "center",
    textDecoration: "none",
  } as const;
  return (
    <>
      <IconButton icon="help-circle" label="Help with this screen" size="plain" href="#help" />
      <a href="#alerts" aria-label="Alerts, 2 new" style={{ ...link, color: "#0B0B0E" }}>
        <Icon name="bell" size={22} />
        <span style={{ position: "absolute", top: 9, right: 9, display: "flex" }}>
          <Dot tone="accent" size={9} ring />
        </span>
      </a>
      <a href="#me" aria-label="My account" style={link}>
        <Avatar initials="TM" size={32} tone="person" />
      </a>
    </>
  );
}

/** A story's nav handler: stops the hash change (the gallery reloads on it) and logs `<story>:<item>`. */
function navigate(story: string) {
  return (id: string, event: MouseEvent<HTMLElement>) => {
    event.preventDefault();
    window.__ssNav = [...(window.__ssNav ?? []), `${story}:${id}`];
  };
}

/**
 * The real shell drawn at full size, shown through a window the size of one chrome region. The window is the story's
 * only root, so the screenshot is that region. `x` and `y` are where the region starts inside the shell: they follow
 * from the shell's own CSS (nav 232, main padding 28 32, top bar 56 + 1, bar 64 + 1 at the bottom of 844).
 */
function clipped(region: { width: number; height: number; x: number; y: number; shellWidth: number }, shell: ReactElement) {
  return (
    <div style={{ position: "relative", width: region.width, height: region.height, overflow: "hidden" }}>
      <div style={{ position: "absolute", left: -region.x, top: -region.y, width: region.shellWidth }}>{shell}</div>
    </div>
  );
}

const WHITE = "#FFFFFF";
/** The main area behind page content on the admin boards. */
const PAGE = "#FAFAFB";
const FIRST_CHILD = "body > div > div:first-child";
const LAST_CHILD = "body > div > div:last-child";
const NAV = 'nav[aria-label="Admin"]';

// ---------------------------------------------------------------------------------------------------------
// 1. States
// ---------------------------------------------------------------------------------------------------------

const navItemStates: Story[] = STATES.map((state) => {
  const id = `shells-nav-item-${state}`;
  return cellStory({
    id,
    surface: "admin",
    board: "admin",
    cid: "admin.nav-item",
    state,
    height: 56,
    render: () => (
      <NavItem
        icon="funnel"
        href="#pipeline"
        current={state === "selected"}
        disabled={state === "disabled"}
        previewState={forced(state)}
        onClick={record(id)}
      >
        Pipeline
      </NavItem>
    ),
  });
});

const subNavItemStates: Story[] = STATES.map((state) => {
  const id = `shells-sub-nav-item-${state}`;
  return cellStory({
    id,
    surface: "admin",
    board: "admin",
    cid: "admin.subnav-item",
    state,
    height: 52,
    render: () => (
      <SubNavItem
        href="#addons"
        current={state === "selected"}
        disabled={state === "disabled"}
        previewState={forced(state)}
        onClick={record(id)}
      >
        Add-ons
      </SubNavItem>
    ),
  });
});

const tabStates: Story[] = STATES.map((state) => {
  const id = `shells-tab-${state}`;
  return cellStory({
    id,
    surface: "admin",
    board: "admin",
    cid: "admin.tab",
    state,
    height: 59,
    render: () => (
      <Tab
        href="#profile"
        current={state === "selected"}
        disabled={state === "disabled"}
        previewState={forced(state)}
        onClick={record(id)}
      >
        Profile
      </Tab>
    ),
  });
});

const tabBarItemStates: Story[] = STATES.map((state) => {
  const id = `shells-tab-bar-item-${state}`;
  return cellStory({
    id,
    surface: "phone",
    board: "client",
    cid: "phone.tab-bar-item",
    state,
    height: 76,
    render: () => (
      <TabBarItem
        icon="grid"
        href="#posts"
        current={state === "selected"}
        disabled={state === "disabled"}
        previewState={forced(state)}
        onClick={record(id)}
      >
        Posts
      </TabBarItem>
    ),
  });
});

// ---------------------------------------------------------------------------------------------------------
// 2. Variants
// ---------------------------------------------------------------------------------------------------------

/**
 * The nav stretches to the height of its board row. Only boards whose row is the 900 minimum are used: a taller row is
 * set by page content that wraps with the font, so its height would differ between platforms.
 */
function navVariant(id: string, board: string, active: AdminNavId): Story {
  return variantStory({
    id,
    surface: "admin",
    board: "admin",
    page: board,
    selector: NAV,
    width: 232,
    stretchTo: 900,
    background: WHITE,
    render: () => <AdminNav active={active} badges={{ needs: NEEDS_COUNT }} />,
  });
}

const variants: Story[] = [
  navVariant("shells-admin-nav-agents", "AgentHistory", "agents"),
  navVariant("shells-admin-nav-leads", "TypeDetails", "leads"),
  navVariant("shells-admin-nav-clients", "Clients", "clients"),
  navVariant("shells-admin-nav-channels", "ChannelNew", "channels"),
  variantStory({
    id: "shells-sub-nav-computer",
    surface: "admin",
    board: "admin",
    page: "Computer",
    selector: 'div:has(> a[href="SettingsAddons.dc.html"])',
    width: 220,
    background: PAGE,
    render: () => <SubNav label="Settings" items={SETTINGS_PAGES} active="computer" />,
  }),
  variantStory({
    id: "shells-sub-nav-connections",
    surface: "admin",
    board: "admin",
    page: "Connections",
    selector: 'div:has(> a[href="SettingsAddons.dc.html"])',
    width: 220,
    background: PAGE,
    render: () => <SubNav label="Settings" items={SETTINGS_PAGES} active="connections" />,
  }),
  ...(
    [
      ["agent", "Agent", ["Profile", "Instructions and limits", "Work", "History", "Talk"], "Profile"],
      ["agent-chat", "AgentChat", ["Profile", "Instructions and limits", "Work", "History", "Talk"], "Talk"],
      ["payments", "Payments", ["Overview", "Leaving", "Credits and refunds"], "Overview"],
      ["commission", "Commission", ["People", "Applications", "Trial calls", "Commission", "Payouts", "Support"], "Commission"],
    ] as const
  ).map(([slug, board, labels, active]) =>
    variantStory({
      id: `shells-underline-tabs-${slug}`,
      surface: "admin",
      board: "admin",
      page: board,
      selector: 'div:has(> a[style*="border-bottom: 3px solid"])',
      // The row fills the main column: 1440 less the nav (232) and the page padding (2 x 32).
      width: 1144,
      background: PAGE,
      render: () => <UnderlineTabs label="Pages" items={tabs([...labels])} active={active} />,
    }),
  ),
];

// Phone top bars. The board element is the first child of the 390 x 844 board (390 wide, 56 + 1 hairline high).
const phoneBar = (id: string, surface: "client" | "entrepreneur", page: string, bar: ReactElement): Story => ({
  id,
  surface: "phone",
  width: 390,
  background: WHITE,
  render: () => bar,
  ref: { surface, board: page, selector: FIRST_CHILD },
});

const topBars: Story[] = [
  phoneBar("shells-phone-top-bar-account", "client", "Account", <PhoneTopBar backHref="#back" meta="Kasi Coals" />),
  phoneBar("shells-phone-top-bar-sign-in", "client", "SignIn", <PhoneTopBar />),
  phoneBar("shells-phone-top-bar-lesson", "entrepreneur", "Lesson", <PhoneTopBar backHref="#back" meta="3 of 5" />),
  phoneBar("shells-phone-top-bar-calls", "entrepreneur", "Calls", <PhoneTopBar end={<EntrepreneurCluster />} />),
  phoneBar(
    "shells-phone-top-bar-brief",
    "entrepreneur",
    "Brief",
    <PhoneTopBar backHref="#back" wordmark={false} end={<EntrepreneurCluster />} />,
  ),
];

const tabBars: Story[] = [
  ["shells-tab-bar-client-home", "client", "Home", CLIENT_TABS, "Home"],
  ["shells-tab-bar-client-plan", "client", "Account", CLIENT_TABS, "My plan"],
  ["shells-tab-bar-entrepreneur-calls", "entrepreneur", "Calls", ENTREPRENEUR_TABS, "Calls"],
  ["shells-tab-bar-entrepreneur-earnings", "entrepreneur", "Earn", ENTREPRENEUR_TABS, "Earnings"],
].map(([id, surface, page, items, active]) => ({
  id: id as string,
  surface: "phone" as const,
  width: 390,
  background: WHITE,
  render: () => <TabBar items={items as TabBarLink[]} active={active as string} />,
  ref: { surface: surface as StoryRef["surface"], board: page as string, selector: LAST_CHILD },
}));

const footers: Story[] = [
  {
    id: "shells-sticky-footer-one-action",
    surface: "phone",
    width: 390,
    background: WHITE,
    render: () => (
      <StickyFooter>
        <Button size="phone-56" variant="primary" href="#home">
          Back to home
        </Button>
      </StickyFooter>
    ),
    ref: { surface: "client", board: "BuyDone", selector: LAST_CHILD },
  },
  {
    id: "shells-sticky-footer-two-actions",
    surface: "phone",
    width: 390,
    background: WHITE,
    render: () => (
      <StickyFooter>
        <Button size="phone-56" variant="primary" href="#pay">
          Add and pay R300
        </Button>
        <Button size="phone-text" variant="ghost" href="#later">
          Not now
        </Button>
      </StickyFooter>
    ),
    ref: { surface: "client", board: "AddConfirm", selector: LAST_CHILD },
  },
];

// ---------------------------------------------------------------------------------------------------------
// 3. Shells. Each story draws the whole AdminShell or PhoneShell and crops one chrome region.
// ---------------------------------------------------------------------------------------------------------

// Roles board, Settings active. The nav crop is x 0 to 232, the full 900. The sub-nav crop is the 220 x 628 column
// that starts at x 264 (nav 232 + main padding 32) and y 82 (padding 28 + title row 34 + gap 20). The title row is a
// 34 px spacer here: the page title belongs to Task 15.
const adminShell = (
  <AdminShell nav={<AdminNav active="settings" badges={{ needs: NEEDS_COUNT }} />}>
    <div style={{ height: 34 }} />
    <div style={{ display: "flex", gap: 28, alignItems: "flex-start" }}>
      <SubNav label="Settings" items={SETTINGS_PAGES} active="people" />
    </div>
  </AdminShell>
);

// Client Home, Home active. The top crop is the 390 x 57 bar, the bottom crop the 390 x 65 tab bar at y 779.
// The body between them is empty here: the Home cards belong to Tasks 14 and 15.
const phoneShell = (
  <PhoneShell topBar={<PhoneTopBar meta="Kasi Coals" />} tabBar={<TabBar items={CLIENT_TABS} active="Home" />}>
    {null}
  </PhoneShell>
);

const shells: Story[] = [
  {
    id: "shells-admin-shell-nav",
    surface: "admin",
    width: 232,
    background: WHITE,
    render: () => clipped({ width: 232, height: 900, x: 0, y: 0, shellWidth: 1440 }, adminShell),
    ref: { surface: "admin", board: "Roles", selector: NAV },
  },
  {
    id: "shells-admin-shell-sub-nav",
    surface: "admin",
    width: 220,
    background: WHITE,
    render: () => clipped({ width: 220, height: 628, x: 264, y: 82, shellWidth: 1440 }, adminShell),
    ref: { surface: "admin", board: "Roles", selector: 'div:has(> a[href="SettingsAddons.dc.html"])' },
  },
  {
    id: "shells-phone-shell-top-bar",
    surface: "phone",
    width: 390,
    background: WHITE,
    render: () => clipped({ width: 390, height: 57, x: 0, y: 0, shellWidth: 390 }, phoneShell),
    ref: { surface: "client", board: "Home", selector: FIRST_CHILD },
  },
  {
    id: "shells-phone-shell-tab-bar",
    surface: "phone",
    width: 390,
    background: WHITE,
    render: () => clipped({ width: 390, height: 65, x: 0, y: 779, shellWidth: 390 }, phoneShell),
    ref: { surface: "client", board: "Home", selector: LAST_CHILD },
  },
];

// ---------------------------------------------------------------------------------------------------------
// 4. Live stories, for the keyboard and landmark tests. No ref.
// ---------------------------------------------------------------------------------------------------------

const live: Story[] = [
  {
    id: "shells-live-admin-nav",
    surface: "admin",
    width: 232,
    background: WHITE,
    interactive: true,
    render: () => (
      <div style={{ display: "flex", height: 900 }}>
        <AdminNav active="settings" badges={{ needs: NEEDS_COUNT }} onNavigate={navigate("shells-live-admin-nav")} />
      </div>
    ),
  },
  {
    id: "shells-live-admin-nav-disabled",
    surface: "admin",
    width: 232,
    background: WHITE,
    interactive: true,
    render: () => (
      <div style={{ display: "flex", height: 900 }}>
        <AdminNav active="home" disabled={["pipeline"]} onNavigate={navigate("shells-live-admin-nav-disabled")} />
      </div>
    ),
  },
  {
    id: "shells-live-sub-nav",
    surface: "admin",
    width: 220,
    background: WHITE,
    interactive: true,
    render: () => (
      <div style={{ display: "flex" }}>
        <SubNav label="Settings" items={SETTINGS_PAGES.slice(0, 5)} active="addons" onNavigate={navigate("shells-live-sub-nav")} />
      </div>
    ),
  },
  {
    id: "shells-live-underline-tabs",
    surface: "admin",
    width: 700,
    background: WHITE,
    interactive: true,
    render: () => (
      <UnderlineTabs
        label="Agent pages"
        items={tabs(["Profile", "Instructions and limits", "Work", "History", "Talk"])}
        active="Work"
        onNavigate={navigate("shells-live-underline-tabs")}
      />
    ),
  },
  {
    id: "shells-live-tab-bar",
    surface: "phone",
    width: 390,
    background: WHITE,
    interactive: true,
    render: () => <TabBar items={CLIENT_TABS} active="Posts" onNavigate={navigate("shells-live-tab-bar")} />,
  },
  {
    id: "shells-live-phone-shell",
    surface: "phone",
    width: 390,
    background: WHITE,
    interactive: true,
    render: () => (
      <PhoneShell
        topBar={<PhoneTopBar backHref="#back" onBack={(e) => navigate("shells-live-phone-shell")("back", e)} meta="Kasi Coals" />}
        tabBar={<TabBar items={CLIENT_TABS} active="Home" onNavigate={navigate("shells-live-phone-shell")} />}
      >
        {null}
      </PhoneShell>
    ),
  },
];

export const stories: Story[] = [
  ...navItemStates,
  ...subNavItemStates,
  ...tabStates,
  ...tabBarItemStates,
  ...variants,
  ...topBars,
  ...tabBars,
  ...footers,
  ...shells,
  ...live,
];
