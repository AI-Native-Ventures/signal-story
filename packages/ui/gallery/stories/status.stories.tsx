import type { ReactElement } from "react";
import { Icon, type IconName } from "../../src/icons/Icon.tsx";
import { Checkbox } from "../../src/choices/Checkbox.tsx";
import { AgentPortrait, type AgentName, type AgentPortraitSize } from "../../src/status/AgentPortrait.tsx";
import { Avatar, type AvatarProps } from "../../src/status/Avatar.tsx";
import { Badge, type BadgeProps } from "../../src/status/Badge.tsx";
import { CheckBadge, type CheckBadgeProps } from "../../src/status/CheckBadge.tsx";
import { DatePill } from "../../src/status/DatePill.tsx";
import { Dot, type DotProps } from "../../src/status/Dot.tsx";
import { IconTile, type IconTileProps } from "../../src/status/IconTile.tsx";
import { ProgressBar, type ProgressBarProps } from "../../src/status/ProgressBar.tsx";
import { StatusBadge, type StatusBadgeStatus } from "../../src/status/StatusBadge.tsx";
import { StepMarker, type StepMarkerProps } from "../../src/status/StepMarker.tsx";
import { AudioPlayer } from "../../src/status/AudioPlayer.tsx";
import { StepFlow, StepFlowItem } from "../../src/status/StepFlow.tsx";
import { LogoPreview, Swatch, SwatchRow } from "../../src/status/Swatch.tsx";
import { NumberField } from "../../src/fields/NumberField.tsx";
import type { Story, StoryRef } from "../types.ts";

// Status and progress family (inventory 2.10, 2.11, 2.16). Story ids all start with `status-`, so
// `pnpm -C packages/ui test:visual --grep status` runs this family.
//
// Family boundary: everything in 2.10 that is a small non-interactive mark (badge, date pill, dot, avatar,
// icon tile, check badge, step marker), the progress bar from 2.11, and the seven connection and computer
// status badges from component-states.json (admin.badge.*). Not here: AgentPortrait (needs the sprite
// images), cards and notices (Task 14), nav and tabs (Task 16).
//
// Two groups of stories with a board ref:
//  1. one story per approved status badge on the admin Component states board ("Status looks"; those
//     cells carry no data-cid, so they are found by their label);
//  2. one story per variant, compared with an element on its example board. The boards are plain inline
//     styles with no classes, so each ref finds the element by its exact style text and label.
// Then stories with no ref for the interaction tests (`status-live-*`).
//
// Sizes: badges, dots, tiles and markers size from their own text or their size token. Nothing here
// pins a width measured on a Mac. The only block-level bars that fill a parent are the progress bars,
// and those use a board width that is written in the board's CSS (70, 64, or a fixed 350 and 316 column).

type Surface = "admin" | "phone";
type BoardName = "admin" | "client" | "entrepreneur";

const WHITE = "#FFFFFF";

const q = (s: string) => s.replaceAll('"', '\\"');
/** A board element picked by tag, a style fragment, and optionally its exact text. */
function el(tag: string, style: string, text?: string): string {
  return `${tag}[style*="${q(style)}"]${text === undefined ? "" : `:text-is("${q(text)}")`}`;
}
/** Dots have no text: match the whole style attribute. */
const exact = (tag: string, style: string) => `${tag}[style="${q(style)}"]`;

type Spec = {
  id: string;
  surface: Surface;
  /** Width of `[data-story]`. Small marks do not depend on it. */
  width?: number;
  background?: string;
  /** Missing when the board crop holds pixels the component does not draw (a photo or an icon behind the mark). */
  ref?: { surface: BoardName; board: string; selector: string; nth?: number };
  render: () => ReactElement;
};

function spec(s: Spec): Story {
  return {
    id: `status-${s.id}`,
    surface: s.surface,
    width: s.width ?? 240,
    background: s.background ?? WHITE,
    render: s.render,
    ref: s.ref as StoryRef | undefined,
  };
}

// ---- 1. approved states: the status badges on the admin Component states board ----

const STATUS_BADGES: { status: StatusBadgeStatus; label: string }[] = [
  { status: "connected", label: "Connected" },
  { status: "not-connected", label: "Not connected" },
  { status: "checking", label: "Checking" },
  { status: "needs-attention", label: "Needs attention" },
  { status: "online", label: "Online" },
  { status: "offline", label: "Offline" },
  { status: "standing-by", label: "Standing by" },
];

const stateStories: Story[] = STATUS_BADGES.map(({ status, label }) =>
  spec({
    id: `admin-badge-${status}-default`,
    surface: "admin",
    ref: { surface: "admin", board: "ComponentStates", selector: `span:text-is("${label}")` },
    render: () => <StatusBadge status={status} />,
  }),
);

// ---- 2. variants: elements on example boards ----

const badge = (
  id: string,
  surface: Surface,
  board: BoardName,
  boardName: string,
  text: string,
  props: Omit<BadgeProps, "children">,
  options: { background?: string; nth?: number } = {},
): Story =>
  spec({
    id: `badge-${id}`,
    surface,
    background: options.background,
    ref: { surface: board, board: boardName, selector: `span:text-is("${q(text)}")`, nth: options.nth },
    render: () => <Badge {...props}>{text}</Badge>,
  });

const badgeStories: Story[] = [
  badge("success", "admin", "admin", "Agent", "Sent to owner", { tone: "success" }),
  badge("neutral", "admin", "admin", "Agents", "Started", { tone: "neutral" }),
  badge("attention", "admin", "admin", "AgentTools", "Asks you", { tone: "attention" }),
  badge("info", "admin", "admin", "AgentWork", "Building", { tone: "info" }),
  badge("danger", "admin", "admin", "Agent", "Needs a person", { tone: "danger" }),
  badge("neutral-tag", "admin", "admin", "Agent", "Google listing and photos", { tone: "neutral" }),
  // Inline: the badge in a table cell or row (admin/Agent, Latest work), the same pill, but part of its line.
  badge("inline", "admin", "admin", "Agent", "Held back", { tone: "danger", inline: true }),
  // "Fits us now": the pixel ref is the white card on admin/Industry. admin/Leads draws it on a photo, so the
  // computed-style test in status.spec.ts also reads that instance.
  badge("small-on-white", "admin", "admin", "Industry", "Fits us now", { tone: "success", size: "small", onWhite: true }),
  badge("phone-success", "phone", "client", "Invoice", "Paid", { tone: "success" }),
  badge("phone-neutral", "phone", "client", "Refer", "Preview ready", { tone: "neutral" }),
  badge("phone-attention", "phone", "client", "AddOns", "For food businesses", { tone: "attention" }),
  badge("phone-info", "phone", "entrepreneur", "Calls", "Asked for a person", { tone: "info" }),
  badge("phone-attention-on-white", "phone", "entrepreneur", "CareList", "1 question waiting", { tone: "attention", onWhite: true }, { background: "#FFF1E7" }),
  spec({
    id: "date-pill-main",
    surface: "phone",
    background: "#ECE5DD",
    ref: { surface: "client", board: "Main", selector: 'div:text-is("Today")' },
    render: () => <DatePill>Today</DatePill>,
  }),
  spec({
    id: "date-pill",
    surface: "phone",
    background: "#ECE5DD",
    ref: { surface: "client", board: "Notice", selector: 'div:text-is("Today")' },
    render: () => <DatePill>Today</DatePill>,
  }),
];

// Dots. The boards draw each as an empty span, found by its whole style text.
const dot = (
  id: string,
  surface: Surface,
  board: BoardName,
  boardName: string,
  style: string,
  props: DotProps,
  background?: string,
): Story =>
  spec({
    id: `dot-${id}`,
    surface,
    background,
    ref: { surface: board, board: boardName, selector: exact("span", style) },
    render: () => <Dot {...props} />,
  });

const D10 = (color: string) => `width: 10px; height: 10px; border-radius: 5px; background: ${color}`;

const dotStories: Story[] = [
  dot("success", "admin", "admin", "Agents", D10("#2F5A1F"), { tone: "success" }),
  dot("muted", "admin", "admin", "Agents", D10("#8A8A94"), { tone: "muted" }),
  dot("danger", "admin", "admin", "Agents", D10("#8E1B1B"), { tone: "danger" }),
  dot("faint", "admin", "admin", "Browser", D10("#C9C9D1"), { tone: "faint" }, "#F4F4F6"),
  dot("info", "admin", "admin", "Outreach", D10("#0B4F66"), { tone: "info" }),
  dot("person", "admin", "admin", "Outreach", D10("#4B2E8F"), { tone: "person" }),
  dot("ink", "phone", "client", "Cancel", D10("#0B0B0E"), { tone: "ink" }),
  dot("unread", "admin", "admin", "Messages", "flex: none; width: 9px; height: 9px; border-radius: 5px; background: #FF6709", { tone: "accent", size: 9 }),
  // The ring dot sits on the bell icon on entrepreneur/AddBiz, so the crop's corners hold icon strokes: no pixel ref.
  // test/status.spec.ts checks its box and ring against the board's style text instead.
  spec({
    id: "dot-unread-ring",
    surface: "phone",
    render: () => <Dot tone="accent" size={9} ring />,
  }),
];

// Avatars.
const avatar = (
  id: string,
  surface: Surface,
  board: BoardName,
  boardName: string,
  style: string,
  props: AvatarProps,
  tag = "span",
): Story =>
  spec({
    id: `avatar-${id}`,
    surface,
    ref: { surface: board, board: boardName, selector: el(tag, style, props.initials) },
    render: () => <Avatar {...props} />,
  });

const avatarStories: Story[] = [
  avatar("admin-36-neutral", "admin", "admin", "Applications", "width: 36px; height: 36px; border-radius: 12px; background: #F4F4F6", { initials: "NP", size: 36, shape: "square" }),
  avatar("admin-36-person", "admin", "admin", "Entrepreneurs", "width: 36px; height: 36px; border-radius: 12px; background: #ECE6F8", { initials: "TM", size: 36, shape: "square", tone: "person" }),
  avatar("admin-28-peach", "admin", "admin", "Channels", "width: 28px; height: 28px; border-radius: 14px; background: #FFE8D6", { initials: "AM", size: 28, tone: "peach" }),
  avatar("admin-52-info", "admin", "admin", "Application", "width: 52px; height: 52px; border-radius: 12px; background: #DDEEF4", { initials: "NP", size: 52, shape: "square", tone: "info" }),
  avatar("admin-72-peach", "admin", "admin", "Accept", "width: 72px; height: 72px; border-radius: 36px; background: #FFE8D6", { initials: "NM", size: 72, tone: "peach" }),
  avatar("admin-88-peach", "admin", "admin", "Profile", "width: 88px; height: 88px; border-radius: 44px; background: #FFE8D6", { initials: "AM", size: 88, tone: "peach" }),
  avatar("phone-32-person", "phone", "entrepreneur", "Tip", "width: 32px; height: 32px; border-radius: 16px; background: #ECE6F8", { initials: "TM", size: 32, tone: "person" }),
  avatar("phone-40-pink", "phone", "entrepreneur", "Earn", "width: 40px; height: 40px; border-radius: 20px; background: #FBE8F0", { initials: "NB", size: 40, tone: "pink" }),
  avatar("phone-40-accent", "phone", "entrepreneur", "Earn", "width: 40px; height: 40px; border-radius: 20px; background: #FFF1E7", { initials: "MB", size: 40, tone: "accent" }),
  avatar("phone-44-neutral", "phone", "client", "People", "width: 44px; height: 44px; border-radius: 22px; background: #F4F4F6", { initials: "TM", size: 44 }),
  avatar("admin-56-peach", "admin", "admin", "Photo", "width: 56px; height: 56px; border-radius: 28px; background: #FFE8D6", { initials: "AM", size: 56, tone: "peach" }),
  avatar("phone-56-person", "phone", "client", "MyPerson", "width: 56px; height: 56px; border-radius: 28px; background: #ECE6F8", { initials: "LK", size: 56, tone: "person" }),
  avatar("phone-200-person", "phone", "entrepreneur", "MyPhoto", "width: 200px; height: 200px; border-radius: 100px; background: #ECE6F8", { initials: "TM", size: 200, tone: "person" }, "div"),
];

// Icon tiles. The three-bar logo mark is board art, copied from the cell.
function LogoMark() {
  return (
    <svg aria-hidden="true" viewBox="0 0 309 372" width="18" height="22" style={{ flex: "none" }}>
      <rect x="0" y="31" width="85" height="309" rx="42.5" fill="#F27B35" />
      <rect x="112" y="0" width="85" height="372" rx="42.5" fill="#29ABE2" />
      <rect x="224" y="31" width="85" height="309" rx="42.5" fill="#7AC943" />
    </svg>
  );
}

const tile = (
  id: string,
  surface: Surface,
  board: BoardName,
  boardName: string,
  style: string,
  props: IconTileProps,
  options: { background?: string } = {},
): Story =>
  spec({
    id: `icon-tile-${id}`,
    surface,
    background: options.background,
    ref: { surface: board, board: boardName, selector: el("span", style) },
    render: () => <IconTile {...props} />,
  });

const tileStories: Story[] = [
  tile("phone-44", "phone", "client", "Account", "width: 44px; height: 44px; border-radius: 22px; background: #F4F4F6", { size: 44, icon: "phone" }),
  tile("admin-44-square", "admin", "admin", "Main", "width: 44px; height: 44px; border-radius: 12px; background: #F4F4F6", { size: 44, shape: "square", icon: "search" }),
  tile("phone-28-accent", "phone", "entrepreneur", "ClientView", "width: 28px; height: 28px; border-radius: 14px; background: #FFF1E7", { size: 28, tone: "accent-tint", icon: "alert-triangle" }),
  tile("phone-44-info", "phone", "entrepreneur", "Alerts", "width: 44px; height: 44px; border-radius: 22px; background: #DDEEF4", { size: 44, tone: "info-tint", icon: "message" }),
  tile("phone-48-outline", "phone", "entrepreneur", "Earn", "width: 48px; height: 48px; border-radius: 24px; border: 1.5px solid #0B0B0E", { size: 48, tone: "outline", icon: "users" }),
  tile("phone-64", "phone", "entrepreneur", "PracticeLive", "width: 64px; height: 64px; border-radius: 32px; background: #F4F4F6", { size: 64, icon: "mic" }),
  tile("phone-64-danger", "phone", "entrepreneur", "PracticeLive", "width: 64px; height: 64px; border-radius: 32px; background: #8E1B1B", { size: 64, tone: "danger", icon: "phone" }),
  tile("phone-72", "phone", "entrepreneur", "CallsEmpty", "width: 72px; height: 72px; border-radius: 36px; background: #F4F4F6", { size: 72, icon: "phone" }),
  tile("phone-96", "phone", "entrepreneur", "PracticeLive", "width: 96px; height: 96px; border-radius: 48px; background: #F4F4F6", { size: 96, icon: "users" }),
  tile("phone-36-ink", "phone", "client", "CallBack", "width: 36px; height: 36px; border-radius: 18px; background: #0B0B0E", { size: 36, tone: "ink", children: <LogoMark /> }),
  tile("phone-40-white", "phone", "client", "Notice", "width: 40px; height: 40px; border-radius: 20px; background: #FFFFFF", { size: 40, tone: "white", children: <LogoMark /> }, { background: "#075E54" }),
];

// Check badges and step markers.
const check = (
  id: string,
  surface: Surface,
  board: BoardName,
  boardName: string,
  selector: string,
  props: CheckBadgeProps,
): Story =>
  spec({
    id: `check-badge-${id}`,
    surface,
    ref: { surface: board, board: boardName, selector },
    render: () => <CheckBadge {...props} />,
  });

const checkStories: Story[] = [
  check("admin-22", "admin", "admin", "FirstRun", 'span[role="img"][aria-label="Done"]', { size: 22 }),
  check("phone-28", "phone", "client", "Building", el("span", "width: 28px; height: 28px; margin: 0 2px; border-radius: 14px; background: #EAF6E3"), { size: 28, decorative: true }),
  check("phone-64", "phone", "client", "Building", el("span", "width: 64px; height: 64px; border-radius: 32px; background: #EAF6E3"), { size: 64, decorative: true }),
];

// The ink square with a white tick in admin/Batch is a selected row: the Task 12 Checkbox, not a CheckBadge.
const batchCheckbox: Story = spec({
  id: "batch-row-checkbox",
  surface: "admin",
  ref: {
    surface: "admin",
    board: "Batch",
    selector: 'span[style*="width: 20px; height: 20px; border-radius: 6px; box-sizing: border-box"][style*="background: #0B0B0E"]',
  },
  render: () => <Checkbox surface="admin" checked onChange={() => {}} label="Select row" />,
});

const step = (
  id: string,
  surface: Surface,
  board: BoardName,
  boardName: string,
  selector: string,
  props: StepMarkerProps,
): Story =>
  spec({
    id: `step-marker-${id}`,
    surface,
    ref: { surface: board, board: boardName, selector },
    render: () => <StepMarker {...props} />,
  });

const stepStories: Story[] = [
  step("admin-done", "admin", "admin", "FirstRun", 'span[role="img"][aria-label="Done"]', { state: "done", surface: "admin" }),
  step("admin-current", "admin", "admin", "FirstRun", el("span", "width: 22px; height: 22px; border-radius: 11px; box-sizing: border-box", "2"), { state: "current", n: 2, surface: "admin" }),
  step("admin-todo", "admin", "admin", "FirstRun", el("span", "border: 2px solid #C9C9D1", "3"), { state: "todo", n: 3, surface: "admin" }),
  step("admin-alert", "admin", "admin", "ConnCloudflare", 'span[role="img"][aria-label="No"]', { state: "alert", surface: "admin", label: "No" }),
  step("phone-done", "phone", "client", "Building", el("span", "width: 28px; height: 28px; margin: 0 2px; border-radius: 14px; background: #EAF6E3"), { state: "done", surface: "phone" }),
  step("phone-current", "phone", "client", "Building", el("span", "width: 32px; height: 32px; border-radius: 16px; background: #FF6709", "2"), { state: "current", n: 2, surface: "phone" }),
  step("phone-todo", "phone", "client", "Building", el("span", "width: 32px; height: 32px; border-radius: 16px; border: 1.5px solid #8A8A94", "3"), { state: "todo", n: 3, surface: "phone" }),
  step("phone-plain", "phone", "entrepreneur", "GuideTopic", el("span", "width: 32px; height: 32px; border-radius: 16px; background: #0B0B0E", "1"), { state: "plain", n: 1, surface: "phone" }),
  step("wizard-done", "admin", "admin", "ConnWhatsAppAdd", el("span", "width: 26px; height: 26px; border-radius: 13px; background: #2F5A1F"), { state: "done", surface: "wizard" }),
  step("wizard-current", "admin", "admin", "ConnWhatsAppAdd", el("span", "width: 26px; height: 26px; border-radius: 13px; background: #0B0B0E", "3"), { state: "current", n: 3, surface: "wizard" }),
  step("wizard-todo", "admin", "admin", "ConnWhatsAppAdd", el("span", "width: 26px; height: 26px; border-radius: 13px; background: #FFFFFF", "4"), { state: "todo", n: 4, surface: "wizard" }),
  step("guide-1", "admin", "admin", "SettingsGuide", el("span", "width: 28px; height: 28px; border-radius: 8px; background: #F4F4F6", "1"), { state: "plain", n: 1, surface: "guide" }),
];

// Agent portraits: the box is `span[role=img]` named by the agent, found by name and size.
const portrait = (agent: AgentName, size: AgentPortraitSize, board: string): Story => {
  const name = agent.charAt(0).toUpperCase() + agent.slice(1);
  return spec({
    id: `agent-portrait-${agent}-${size}`,
    surface: "admin",
    ref: { surface: "admin", board, selector: `span[role="img"][aria-label="${name}"][style*="width: ${size}px;"]` },
    render: () => <AgentPortrait agent={agent} size={size} />,
  });
};

const portraitStories: Story[] = [
  // Every size the boards draw, on one face (the sprite crop is the same at each size).
  portrait("designer", 24, "Channels"),
  portrait("designer", 28, "BrowserRun"),
  portrait("designer", 32, "AgentTools"),
  portrait("designer", 36, "Agents"),
  portrait("designer", 40, "Agents"),
  portrait("designer", 56, "AgentProblem"),
  portrait("designer", 72, "Agent"),
  // Each face on the sheet.
  portrait("scout", 40, "Agents"),
  portrait("support", 40, "Agents"),
  portrait("messenger", 40, "Agents"),
  portrait("publisher", 40, "Agents"),
  portrait("bookkeeper", 40, "Agents"),
  // Success is its own picture, drawn to the box.
  portrait("success", 24, "Channels"),
  portrait("success", 28, "BrowserApprovals"),
  portrait("success", 32, "AgentTools"),
  portrait("success", 36, "Agents"),
  portrait("success", 40, "Agents"),
];

// Progress bars. Each ref is the track, found as the parent of a fill with a known width.
const bar = (
  id: string,
  surface: Surface,
  board: BoardName,
  boardName: string,
  selector: string,
  width: number,
  props: ProgressBarProps,
): Story =>
  spec({
    id: `progress-${id}`,
    surface,
    width,
    ref: { surface: board, board: boardName, selector },
    render: () => <ProgressBar {...props} />,
  });

const progressStories: Story[] = [
  bar("accent-92", "admin", "admin", "Batch", 'div[style*="width: 70px; height: 8px"]:has(> div[style*="width: 92%"])', 70, { value: 92, label: "Fit 92 of 100", width: 70 }),
  bar("muted-81", "admin", "admin", "Batch", 'div[style*="width: 70px; height: 8px"]:has(> div[style*="width: 81%"])', 70, { value: 81, label: "Fit 81 of 100", width: 70, tone: "muted" }),
  bar("ink-62", "admin", "admin", "Entrepreneurs", 'div[style*="width: 64px"]:has(> div[style*="width: 62%"])', 64, { value: 62, label: "62 of 100", width: 64, tone: "ink" }),
  bar("accent-75", "admin", "admin", "Entrepreneurs", 'div[style*="width: 64px"]:has(> div[style*="width: 75%"])', 64, { value: 75, label: "75 of 100", width: 64 }),
  bar("white-track-60", "phone", "entrepreneur", "Trial", 'div:has(> div[style*="width: 60%"])', 316, { value: 3, max: 5, label: "3 of 5 trial calls", track: "white" }),
];

// The training bar is `flex: 1` in a row with its count: the whole row is the board element, 350 wide.
const trainingRow: Story = spec({
  id: "progress-success-row",
  surface: "phone",
  width: 350,
  ref: { surface: "entrepreneur", board: "Training", selector: 'div:has(> div > div[style*="width: 40%"])' },
  render: () => (
    <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
      <div style={{ flex: 1 }}>
        <ProgressBar value={2} max={5} label="2 of 5 lessons" tone="success" />
      </div>
      <span style={{ fontSize: 15, fontWeight: 700 }}>2 of 5</span>
    </div>
  ),
});

// ---- stories for the tests (no board ref) ----

type Rendered = {
  id: string;
  surface: Surface;
  width?: number;
  background?: string;
  /** Has focusable controls: the generic focus test tabs to the first one. */
  interactive?: boolean;
  render: () => ReactElement;
};
const plain = (s: Rendered): Story => ({
  id: `status-${s.id}`,
  surface: s.surface,
  width: s.width ?? 240,
  background: s.background ?? WHITE,
  render: s.render,
  ...(s.interactive ? { interactive: true } : {}),
});

const ICON: IconName = "phone";

const testStories: Story[] = [
  plain({ id: "live-progress-partial", surface: "admin", width: 200, render: () => <ProgressBar value={42} max={500} label="42 of 500 clients" /> }),
  plain({ id: "live-progress-empty", surface: "admin", width: 200, render: () => <ProgressBar value={0} label="Nothing yet" /> }),
  plain({ id: "live-progress-full", surface: "admin", width: 200, render: () => <ProgressBar value={100} label="All done" /> }),
  plain({ id: "live-progress-over", surface: "admin", width: 200, render: () => <ProgressBar value={130} max={100} label="Over the cap" tone="muted" /> }),
  plain({ id: "live-progress-negative", surface: "admin", width: 200, render: () => <ProgressBar value={-5} max={100} label="Below zero" /> }),
  plain({ id: "live-progress-strong", surface: "admin", width: 200, render: () => <ProgressBar value={69} label="69 percent" tone="strong" /> }),
  plain({ id: "live-progress-dark", surface: "admin", width: 200, background: "#2A2A35", render: () => <ProgressBar value={8.4} label="8.4 percent" track="dark" /> }),
  plain({
    id: "live-status-all",
    surface: "admin",
    width: 400,
    render: () => (
      <div style={{ display: "flex", flexWrap: "wrap", gap: 8 }}>
        {STATUS_BADGES.map((b) => (
          <StatusBadge key={b.status} status={b.status} />
        ))}
      </div>
    ),
  }),
  plain({
    id: "live-row",
    surface: "admin",
    width: 400,
    render: () => (
      <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
        <Dot tone="success" label="Online" />
        <Dot tone="faint" />
        <Avatar initials="NP" size={36} shape="square" label="Nandi P." />
        <Avatar initials="TM" size={32} tone="person" />
        <IconTile size={44} icon={ICON} />
        <AgentPortrait agent="designer" size={32} />
        <AgentPortrait agent="scout" size={32} decorative />
        <CheckBadge size={22} />
        <CheckBadge size={64} decorative />
        <StepMarker state="current" n={2} surface="admin" />
        <StepMarker state="done" surface="admin" />
        <StepMarker state="alert" surface="admin" />
        <StepMarker state="todo" n={3} surface="phone" />
        <Icon name="check" size={14} />
      </div>
    ),
  }),
];

// ---- Coverage C1: step flow, swatches, logo preview, voice note player ----

const noop = () => undefined;

/** A field and its unit, as admin/SettingsRules draws it ("72 hours"). */
const Quantity = ({ value, unit }: { value: string; unit: string }) => (
  <span style={{ display: "inline-flex", alignItems: "center", gap: "var(--ss-space-6)" }}>
    <NumberField ariaLabel="Value" value={value} onChange={noop} />
    <span style={{ fontSize: "var(--ss-type-phone-caption-size)", color: "var(--ss-color-muted)" }}>{unit}</span>
  </span>
);

// The page column is 854 wide (a layout rule of the board, not text); the steps share it equally (flex 1 1 130).
const stepFlowStories: Story[] = [
  spec({
    id: "step-flow-rules",
    surface: "admin",
    width: 854,
    ref: { surface: "admin", board: "SettingsRules", selector: 'div:has(> div[style*="flex: 1 1 130px"])' },
    render: () => (
      <StepFlow label="When an owner goes quiet">
        <StepFlowItem title="Offer or preview sent">The agent sends the message</StepFlowItem>
        <StepFlowItem control={<Quantity value="72" unit="hours" />}>With no reply, an entrepreneur gets the call</StepFlowItem>
        <StepFlowItem control={<Quantity value="3" unit="calls" />}>Calls before giving up</StepFlowItem>
        <StepFlowItem title="Lost" last>
          The lead is closed
        </StepFlowItem>
      </StepFlow>
    ),
  }),
];

const BRAND = { ink: "var(--ss-color-mock-site-ink)", gold: "var(--ss-color-mock-site-gold)" };

const brandStories: Story[] = [
  spec({
    id: "swatch-row",
    surface: "phone",
    width: 350,
    ref: { surface: "client", board: "Brand", selector: 'div[style*="repeat(4"]:has(> div > div[style*="height: 56px"])' },
    render: () => (
      <SwatchRow label="My colours">
        <Swatch name="Charcoal" color="var(--ss-color-mock-site-ink)" />
        <Swatch name="Ember" color="var(--ss-color-mock-site-orange)" />
        <Swatch name="Flame" color="var(--ss-color-mock-site-gold)" />
        <Swatch name="Cream" color="var(--ss-color-mock-site-cream)" />
      </SwatchRow>
    ),
  }),
  spec({
    id: "logo-preview-card",
    surface: "phone",
    width: 350,
    ref: { surface: "client", board: "Brand", selector: 'div[style*="height: 140px"]' },
    render: () => <LogoPreview name="KASI COALS" tagline="SHISA NYAMA" background={BRAND.ink} color={BRAND.gold} />,
  }),
];

/** One second of silence as a WAV file, so the player has real audio to play without a network request. */
function silentWav(seconds: number): string {
  const rate = 8000;
  const samples = seconds * rate;
  const bytes = new Uint8Array(44 + samples).fill(128);
  const view = new DataView(bytes.buffer);
  const text = (offset: number, value: string) => {
    for (let i = 0; i < value.length; i++) bytes[offset + i] = value.charCodeAt(i);
  };
  text(0, "RIFF");
  view.setUint32(4, 36 + samples, true);
  text(8, "WAVEfmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, rate, true);
  view.setUint32(28, rate, true);
  view.setUint16(32, 1, true);
  view.setUint16(34, 8, true);
  text(36, "data");
  view.setUint32(40, samples, true);
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return `data:audio/wav;base64,${btoa(binary)}`;
}

/** The 40 bar heights admin/Application draws (8 to 30 px), as peaks from 0 to 1. */
const VOICE_HEIGHTS = [
  8, 14, 22, 12, 26, 18, 10, 24, 30, 16, 12, 22, 28, 14, 8, 18, 24, 12, 20, 26, 10, 16, 22, 8, 14, 20, 12, 24, 16, 10, 18, 26,
  12, 8, 20, 14, 22, 10, 16, 8,
];
const VOICE_PEAKS = VOICE_HEIGHTS.map((h) => (h - 8) / 22);

const audioStories: Story[] = [
  // The board shows the note stopped a little over a third in: 14 of 40 bars played, "0:31" total. The panel is 650.796875 wide:
  // the left column of a two column row whose flex bases are fixed (3 1 520 and 2 1 320), so no text decides it.
  // The id is written in full, so a search for `status-audio-player-voice-note` finds the story.
  {
    id: "status-audio-player-voice-note",
    surface: "admin",
    width: 650.796875,
    background: WHITE,
    ref: { surface: "admin", board: "Application", selector: 'div:has(> button[aria-label="Play"])' },
    render: () => <AudioPlayer src={silentWav(1)} duration={31} peaks={VOICE_PEAKS} startAt={10.85} />,
  },
  plain({
    id: "live-audio-player",
    surface: "admin",
    width: 650,
    interactive: true,
    render: () => <AudioPlayer src={silentWav(31)} duration={31} peaks={VOICE_PEAKS} />,
  }),
];

export const stories: Story[] = [
  ...stepFlowStories,
  ...brandStories,
  ...audioStories,
  ...stateStories,
  ...badgeStories,
  ...dotStories,
  ...avatarStories,
  ...tileStories,
  ...checkStories,
  batchCheckbox,
  ...portraitStories,
  ...stepStories,
  ...progressStories,
  trainingRow,
  ...testStories,
];
