import type { MouseEvent, ReactElement } from "react";
import { Button } from "../../src/buttons/Button.tsx";
import { IconButton } from "../../src/buttons/IconButton.tsx";
import { Switch } from "../../src/choices/Switch.tsx";
import { ChatInput } from "../../src/fields/ChatInput.tsx";
import { NumberField } from "../../src/fields/NumberField.tsx";
import { Icon, type IconName } from "../../src/icons/Icon.tsx";
import { SettingRow, WithUnit } from "../../src/lists/SettingRow.tsx";
import { Table } from "../../src/lists/Table.tsx";
import { Badge } from "../../src/status/Badge.tsx";
import { Card } from "../../src/surfaces/Card.tsx";
import { Notice } from "../../src/surfaces/Notice.tsx";
import { AdminNav, type AdminNavId } from "../../src/shells/AdminNav.tsx";
import { AdminShell } from "../../src/shells/AdminShell.tsx";
import { NavItem } from "../../src/shells/NavItem.tsx";
import { PhoneShell } from "../../src/shells/PhoneShell.tsx";
import { PhoneTopBar } from "../../src/shells/PhoneTopBar.tsx";
import { PillNav, type PillLink } from "../../src/shells/PillNav.tsx";
import { StickyFooter } from "../../src/shells/StickyFooter.tsx";
import { SettingsLayout } from "../../src/shells/SettingsLayout.tsx";
import { SubNav, SubNavItem, type SubNavLink } from "../../src/shells/SubNav.tsx";
import { TabBar, TabBarItem, type TabBarLink } from "../../src/shells/TabBar.tsx";
import { TopBarActions } from "../../src/shells/TopBarActions.tsx";
import { Tab, UnderlineTabs, type TabLink } from "../../src/shells/UnderlineTabs.tsx";
import { Count } from "../../src/status/Count.tsx";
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

/** The "Needs a person" count the boards draw on every admin nav. */
const NAV_COUNTS = { needs: 5 };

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

const BROWSER_PAGES: PillLink[] = [
  { id: "now", label: "Now", href: "#now", count: 3 },
  { id: "approvals", label: "Approvals", href: "#approvals", count: 16 },
  { id: "sites", label: "Sites and sign-ins", href: "#sites" },
  { id: "rules", label: "Rules", href: "#rules" },
  { id: "history", label: "History", href: "#history" },
];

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

/** The help, alerts and account cluster the entrepreneur boards draw, with 2 unread alerts. */
const cluster = <TopBarActions helpHref="#help" alertsHref="#alerts" accountHref="#me" unread={2} initials="TM" />;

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
    render: () => <AdminNav active={active} counts={NAV_COUNTS} />,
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
  // The Browser pages: a row of page links, "Now" selected (6 boards).
  variantStory({
    id: "shells-pill-nav-browser",
    surface: "admin",
    board: "admin",
    page: "Browser",
    selector: 'div:has(> a[href="BrowserApprovals.dc.html"])',
    width: 1144,
    background: PAGE,
    render: () => <PillNav label="Browser pages" items={BROWSER_PAGES} active="now" />,
  }),
  variantStory({
    id: "shells-pill-nav-history",
    surface: "admin",
    board: "admin",
    page: "BrowserRun",
    selector: 'div:has(> a[href="BrowserApprovals.dc.html"])',
    width: 1144,
    background: PAGE,
    render: () => <PillNav label="Browser pages" items={BROWSER_PAGES} active="history" />,
  }),
  // The count pill: red on the admin nav, ink on the channel list rows (admin/Channels draws both 22 high).
  {
    id: "status-count-danger",
    surface: "admin",
    width: 22,
    background: WHITE,
    render: () => <Count value={5} />,
    ref: { surface: "admin", board: "Channels", selector: `${NAV} span[style*="border-radius: 11px"]` },
  },
  {
    id: "status-count-ink",
    surface: "admin",
    width: 22,
    background: WHITE,
    render: () => <Count value={3} tone="ink" />,
    ref: { surface: "admin", board: "Channels", selector: 'span[style*="background: #0B0B0E"][style*="border-radius: 11px"]:text-is("3")' },
  },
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
  // Back and logo, no name at the right: the logo sits at the right edge (7 boards).
  phoneBar("shells-phone-top-bar-sign-in-code", "client", "Code", <PhoneTopBar backHref="#back" />),
  // The chat bar: back, a two line title, the call link (entrepreneur ChatClient and ChatLead).
  phoneBar(
    "shells-phone-top-bar-chat-client",
    "entrepreneur",
    "ChatClient",
    <PhoneTopBar backHref="#back" title="Nomsa" subtitle="Nomsa Beauty. You look after her." callHref="#call" />,
  ),
  phoneBar(
    "shells-phone-top-bar-chat-lead",
    "entrepreneur",
    "ChatLead",
    <PhoneTopBar backHref="#back" title="Ma Dlamini" subtitle="Corner Bakery. She sees this in her preview." callHref="#call" />,
  ),
  phoneBar("shells-phone-top-bar-lesson", "entrepreneur", "Lesson", <PhoneTopBar backHref="#back" meta="3 of 5" />),
  phoneBar("shells-phone-top-bar-calls", "entrepreneur", "Calls", <PhoneTopBar end={cluster} />),
  phoneBar(
    "shells-phone-top-bar-brief",
    "entrepreneur",
    "Brief",
    <PhoneTopBar backHref="#back" wordmark={false} end={cluster} />,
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

const noop = () => {};

/** The caption under a footer button: a 16 icon and 14 text, centred, 6 apart and 6 below the button. */
const CAPTION_ROW = {
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
  gap: "var(--ss-space-6)",
  marginTop: "var(--ss-space-6)",
  fontSize: "var(--ss-type-phone-meta-size)",
  color: "var(--ss-color-muted)",
} as const;

/** One call control: a 64 round tile with a 26 icon and a 13 label under it. Story markup, see the footer story. */
function CallControl({ icon, label, end = false, href }: { icon: IconName; label: string; end?: boolean; href?: string }) {
  const style = {
    display: "flex",
    flexDirection: "column",
    alignItems: "center",
    gap: "var(--ss-space-6)",
    border: 0,
    background: "none",
    // The browser's own button padding: the boards leave it, and space-around spreads the controls by their width.
    padding: href ? 0 : "1px 6px",
    fontFamily: "inherit",
    fontSize: "var(--ss-type-admin-caption-size)",
    fontWeight: 600,
    textDecoration: "none",
    color: "var(--ss-color-ink)",
  } as const;
  const tile = (
    <span
      style={{
        width: 64,
        height: 64,
        borderRadius: "var(--ss-radius-round)",
        background: end ? "var(--ss-color-danger)" : "var(--ss-color-fill)",
        color: end ? "var(--ss-color-surface)" : "var(--ss-color-ink)",
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
      }}
    >
      <Icon name={icon} size={26} />
    </span>
  );
  return href ? (
    <a href={href} style={style}>
      {tile}
      {label}
    </a>
  ) : (
    <button type="button" style={style}>
      {tile}
      {label}
    </button>
  );
}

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
  // A primary button and a caption under it (client Buy, Pay, Plans).
  {
    id: "shells-sticky-footer-caption",
    surface: "phone",
    width: 390,
    background: WHITE,
    render: () => (
      <StickyFooter>
        <Button size="phone-56" variant="primary" href="#pay">
          Pay R5,000
        </Button>
        <div style={CAPTION_ROW}>
          <Icon name="lock" size={16} />
          <span>Secure payment by PayFast.</span>
        </div>
      </StickyFooter>
    ),
    ref: { surface: "client", board: "Buy", selector: LAST_CHILD },
  },
  // One 44 high text button alone (entrepreneur Declined, MyLink, Waiting).
  {
    id: "shells-sticky-footer-text-only",
    surface: "phone",
    width: 390,
    background: WHITE,
    render: () => (
      <StickyFooter>
        <Button size="phone-44" variant="secondary" fullWidth href="#example">
          Hear a good example
        </Button>
      </StickyFooter>
    ),
    ref: { surface: "entrepreneur", board: "Declined", selector: LAST_CHILD },
  },
  // The chat composer: a row, gap 10, centred (client CallBack, CallDone, ChatPerson). The input and the send button
  // are Task 11 and Task 10 parts.
  {
    id: "shells-sticky-footer-composer",
    surface: "phone",
    width: 390,
    background: WHITE,
    render: () => (
      <StickyFooter direction="row" gap={10} align="center">
        <ChatInput ariaLabel="Your message" value="" placeholder="Type your question" onChange={noop} />
        <IconButton icon="send" label="Send" size="accent" onClick={noop} />
      </StickyFooter>
    ),
    ref: { surface: "client", board: "ChatPerson", selector: LAST_CHILD },
  },
  // Chips, then the composer, in a column with gap 10 (entrepreneur ChatClient, ChatLead).
  {
    id: "shells-sticky-footer-chat-actions",
    surface: "phone",
    width: 390,
    background: WHITE,
    render: () => (
      <StickyFooter gap={10}>
        <div style={{ display: "flex", flexWrap: "wrap", gap: "var(--ss-space-8)" }}>
          <Button size="phone-44" variant="secondary" onClick={noop}>
            Pass to Signal Story
          </Button>
          <Button size="phone-44" variant="secondary" onClick={noop}>
            Offer her more
          </Button>
        </div>
        <div style={{ display: "flex", alignItems: "center", gap: "var(--ss-space-8)" }}>
          <ChatInput ariaLabel="Message" weight="medium" value="" placeholder="Write to Nomsa" onChange={noop} />
          <IconButton icon="chevron-right" label="Send" size="accent" onClick={noop} />
        </div>
      </StickyFooter>
    ),
    ref: { surface: "entrepreneur", board: "ChatClient", selector: LAST_CHILD },
  },
  // Three round call controls spread across the width (entrepreneur PracticeLive). The controls are story markup:
  // no component draws a 64 px labelled round control yet.
  {
    id: "shells-sticky-footer-call-controls",
    surface: "phone",
    width: 390,
    background: WHITE,
    render: () => (
      <StickyFooter direction="row" gap="none" justify="space-around">
        <CallControl icon="mic" label="Mute" />
        <CallControl icon="help-circle" label="Hint" />
        <CallControl icon="phone" label="End" end href="#end" />
      </StickyFooter>
    ),
    ref: { surface: "entrepreneur", board: "PracticeLive", selector: LAST_CHILD },
  },
];

// ---------------------------------------------------------------------------------------------------------
// 3. Shells. Each story draws the whole AdminShell or PhoneShell and crops one chrome region.
// ---------------------------------------------------------------------------------------------------------

// Roles board, Settings active. The nav crop is x 0 to 232, the full 900. The sub-nav crop is the 220 x 628 column
// that starts at x 264 (nav 232 + main padding 32) and y 82 (padding 28 + title row 34 + gap 20). The title row is a
// 34 px spacer here: the page title belongs to Task 15.
const adminShell = (
  <AdminShell nav={<AdminNav active="settings" counts={NAV_COUNTS} />}>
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
// 3b. The Settings page (P2-T11). The whole admin/SettingsNumbers board: SettingsLayout around its two cards and the
//     unsaved-changes bar, so the nav, the title, the side list, the heading and the 28 and 16 gaps are all checked.
// ---------------------------------------------------------------------------------------------------------

const settingsNumbersPage = (
  <SettingsLayout
    active="numbers"
    counts={NAV_COUNTS}
    heading="Sending numbers"
    after={
      <Notice tone="dark" surface="admin" layout="row">
        <span style={{ fontSize: 15, fontWeight: 600 }}>You have changes that are not saved.</span>
        <div style={{ display: "flex", gap: 10 }}>
          <Button size="admin-40" variant="onDark" href="#undo">
            Undo
          </Button>
          <Button size="admin-40" variant="primary" href="#save">
            Save changes
          </Button>
        </div>
      </Notice>
    }
  >
    <Card>
      <Table
        label="Sending numbers"
        columns={[
          { key: "number", header: "Number" },
          { key: "brand", header: "Brand" },
          { key: "quality", header: "Meta quality" },
          { key: "chats", header: "New chats a day", align: "right" },
          { key: "sent", header: "Sent today", align: "right" },
          { key: "on", header: "On" },
        ]}
        rows={[
          ["Number 1", "Signal Story", 30],
          ["Number 2", "Horizon Labs", 0],
        ].map(([name, brand, sent]) => ({
          id: String(name),
          cells: {
            number: <b>{name}</b>,
            brand,
            quality: <Badge tone="success">High</Badge>,
            chats: (
              <WithUnit>
                <NumberField ariaLabel={`New chats a day for ${name}`} value="30" onChange={() => {}} />
              </WithUnit>
            ),
            sent,
            on: <Switch surface="admin" label={`${name} on or off`} checked onChange={() => {}} />,
          },
        }))}
      />
    </Card>
    <Card title="Sending">
      <div>
        <SettingRow label="Send between">
          <WithUnit unit="and 18:00">
            <NumberField width={120} inputMode="text" ariaLabel="Start time" value="08:00" onChange={() => {}} />
          </WithUnit>
        </SettingRow>
        <SettingRow label="One message every">
          <WithUnit unit="minutes">
            <NumberField inputMode="text" ariaLabel="Gap" value="3 to 6" onChange={() => {}} />
          </WithUnit>
        </SettingRow>
        <SettingRow labelId="story-approve" label="You approve each day's list">
          <Switch surface="admin" labelledBy="story-approve" checked onChange={() => {}} />
        </SettingRow>
        <SettingRow labelId="story-slow" label="Slow down if Meta quality drops">
          <Switch surface="admin" labelledBy="story-slow" checked onChange={() => {}} />
        </SettingRow>
      </div>
    </Card>
  </SettingsLayout>
);

const settingsPage: Story[] = [
  {
    id: "shells-settings-layout",
    surface: "admin",
    width: 1440,
    background: WHITE,
    render: () => settingsNumbersPage,
    ref: { surface: "admin", board: "SettingsNumbers", selector: "body > div" },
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
        <AdminNav active="settings" counts={NAV_COUNTS} onNavigate={navigate("shells-live-admin-nav")} />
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
        <AdminNav active="home" disabled={["pipeline"]} counts={{ needs: 0 }} onNavigate={navigate("shells-live-admin-nav-disabled")} />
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
    // The pill links (Browser pages). Padding gives the ring room inside the story box, so the focus test can see it.
    id: "shells-live-pill-nav",
    surface: "admin",
    width: 700,
    background: WHITE,
    interactive: true,
    render: () => (
      <div style={{ padding: 8 }}>
        <PillNav label="Browser pages" items={BROWSER_PAGES} active="now" onNavigate={navigate("shells-live-pill-nav")} />
      </div>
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
    // No unread alerts: the bell has no dot and its name drops "new". Also the chat bar's keyboard order.
    id: "shells-live-phone-top-bars",
    surface: "phone",
    width: 390,
    background: WHITE,
    interactive: true,
    render: () => (
      <div>
        <PhoneTopBar
          backHref="#back"
          wordmark={false}
          onBack={(e) => navigate("shells-live-phone-top-bars")("back", e)}
          end={<TopBarActions helpHref="#help" alertsHref="#alerts" accountHref="#me" initials="TM" />}
        />
        <PhoneTopBar
          backHref="#back2"
          title="Nomsa"
          subtitle="Nomsa Beauty. You look after her."
          callHref="#call"
          onCall={(e) => navigate("shells-live-phone-top-bars")("call", e)}
        />
      </div>
    ),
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
  ...settingsPage,
  ...live,
];
