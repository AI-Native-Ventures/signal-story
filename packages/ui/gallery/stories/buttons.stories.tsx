import { type ReactElement, useState } from "react";
import { Button, type ButtonProps } from "../../src/buttons/Button.tsx";
import { CardLink } from "../../src/buttons/CardLink.tsx";
import { IconButton, type IconButtonProps } from "../../src/buttons/IconButton.tsx";
import { RowLink, type RowLinkProps } from "../../src/buttons/RowLink.tsx";
import { TextLink, type TextLinkProps } from "../../src/buttons/TextLink.tsx";
import type { PreviewState } from "../../src/buttons/state.ts";
import type { Story, StoryRef } from "../types.ts";

// Buttons and links family (inventory 2.6 and 2.7). Story ids all start with `buttons-`, so
// `pnpm -C packages/ui test:visual --grep buttons` runs this family.
//
// Two groups of stories with a board ref:
//  1. one story per approved state of every component in component-states.json (buttons, icon buttons,
//     links, table row action, card links), compared with its cell on the Component states board;
//  2. one story per button, icon button and link variant, compared with the element on its example board.
// Then stories with no ref for the interaction and focus tests (`buttons-focus-*`, `buttons-activate-*`,
// `buttons-loading-*`).
//
// Colours and sizes inside story content (card text, badges) are copied from the board element.

declare global {
  interface Window {
    /** Click counts of the disabled and activation stories, by story id. Read by test/buttons.spec.ts. */
    __ssClicks?: Record<string, number>;
  }
}

function counter(id: string): () => void {
  return () => {
    window.__ssClicks = { ...window.__ssClicks, [id]: (window.__ssClicks?.[id] ?? 0) + 1 };
  };
}

type StateName = "default" | "hover" | "focus" | "pressed" | "selected" | "disabled" | "loading";

const PREVIEW: Partial<Record<StateName, PreviewState>> = {
  hover: "hover",
  focus: "focus",
  pressed: "pressed",
};

/** The Component states boards: component id prefix decides the surface board. */
type BoardName = "admin" | "client" | "entrepreneur";

function statesRef(board: BoardName, cid: string, state: StateName): StoryRef {
  return { surface: board, board: "ComponentStates", selector: `[data-cid="${cid}"][data-state="${state}"]` };
}

/** What a component renders in one state. `disabled` wires the click counter. */
type Draw = (state: StateName, onClick: () => void) => ReactElement;

type StateSpec = {
  cid: string;
  board: BoardName;
  states: readonly StateName[];
  /** Width of the board element (block-level components) or a width wide enough for the label. */
  width: number;
  background?: string;
  draw: Draw;
};

const ALL: readonly StateName[] = ["default", "hover", "focus", "pressed", "disabled", "loading"];
const NO_LOADING: readonly StateName[] = ["default", "hover", "focus", "pressed", "disabled"];
const CARD: readonly StateName[] = ["default", "hover", "focus", "pressed", "selected", "disabled"];

const WHITE = "#FFFFFF";
const DARK = "#0B0B0E";
/** Width of every block-level cell on the three states boards. */
const CELL = 147.75;

function buttonDraw(props: Omit<ButtonProps, "children" | "onClick">, label: string): Draw {
  return (state, onClick) => (
    <Button
      {...props}
      previewState={PREVIEW[state]}
      disabled={state === "disabled"}
      loading={state === "loading"}
      onClick={onClick}
    >
      {label}
    </Button>
  );
}

function iconDraw(props: Omit<IconButtonProps, "onClick">): Draw {
  return (state, onClick) => (
    <IconButton
      {...props}
      previewState={PREVIEW[state]}
      disabled={state === "disabled"}
      loading={state === "loading"}
      onClick={onClick}
    />
  );
}

function linkDraw(props: Omit<TextLinkProps, "children" | "onClick" | "previewState">, label: string): Draw {
  return (state, onClick) => (
    <TextLink {...props} previewState={PREVIEW[state]} disabled={state === "disabled"} onClick={onClick}>
      {label}
    </TextLink>
  );
}

function rowDraw(props: Omit<RowLinkProps, "children" | "onClick">, label: string): Draw {
  return (state, onClick) => (
    <RowLink
      {...props}
      previewState={PREVIEW[state]}
      disabled={state === "disabled"}
      loading={state === "loading"}
      onClick={onClick}
    >
      {label}
    </RowLink>
  );
}

// ---- card link content, copied from the cells on the boards (colours are the board colours) ----

function AdminCardBody({ muted }: { muted: boolean }) {
  const title = muted ? "#6A6A75" : "#0B0B0E";
  const sub = muted ? "#6A6A75" : "#4B4B54";
  return (
    <>
      <span style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
        <span style={{ fontSize: 15, fontWeight: 700, color: title }}>Thabo M.</span>
        <span style={{ fontSize: 13, color: sub }}>11:10</span>
      </span>
      <span
        style={{
          fontSize: 14,
          lineHeight: "20px",
          color: sub,
          whiteSpace: "nowrap",
          overflow: "hidden",
          textOverflow: "ellipsis",
        }}
      >
        Yes. Same time.
      </span>
    </>
  );
}

function PhoneCardBody({ muted }: { muted: boolean }) {
  const title = muted ? "#6A6A75" : "#0B0B0E";
  const sub = muted ? "#6A6A75" : "#4B4B54";
  return (
    <>
      <span style={{ display: "flex", justifyContent: "space-between", gap: 10, alignItems: "baseline" }}>
        <span style={{ fontSize: 17, lineHeight: "24px", fontWeight: 700, color: title }}>Bheki</span>
        <span style={{ fontSize: 13, color: sub }}>40 min</span>
      </span>
      <span
        style={{
          flex: "none",
          alignSelf: "flex-start",
          padding: "3px 10px",
          borderRadius: 8,
          background: muted ? "#F4F4F6" : "#DDEEF4",
          fontSize: 13,
          fontWeight: 700,
          color: muted ? "#6A6A75" : "#0B4F66",
          whiteSpace: "nowrap",
        }}
      >
        Wants to talk
      </span>
    </>
  );
}

function cardDraw(surface: "admin" | "phone"): Draw {
  return (state, onClick) => (
    <CardLink
      href="#card"
      surface={surface}
      previewState={PREVIEW[state]}
      selected={state === "selected"}
      disabled={state === "disabled"}
      onClick={(event) => {
        event.preventDefault();
        onClick();
      }}
    >
      {surface === "admin" ? <AdminCardBody muted={state === "disabled"} /> : <PhoneCardBody muted={state === "disabled"} />}
    </CardLink>
  );
}

const SPECS: readonly StateSpec[] = [
  // ---- admin buttons ----
  { cid: "admin.button.primary", board: "admin", states: ALL, width: 120, draw: buttonDraw({ size: "admin-40", variant: "primary" }, "Add lead") },
  { cid: "admin.button.secondary", board: "admin", states: ALL, width: 120, draw: buttonDraw({ size: "admin-40", variant: "secondary" }, "Cancel") },
  { cid: "admin.button.quiet", board: "admin", states: ALL, width: 120, draw: buttonDraw({ size: "admin-36", variant: "quiet" }, "Details") },
  { cid: "admin.button.on-dark", board: "admin", states: ALL, width: 120, background: DARK, draw: buttonDraw({ size: "admin-40", variant: "onDark" }, "Undo") },
  { cid: "admin.table-row-action", board: "admin", states: ALL, width: 120, draw: buttonDraw({ size: "admin-34", variant: "secondary" }, "Open") },
  // ---- admin icon buttons ----
  { cid: "admin.icon-button.small", board: "admin", states: ALL, width: 30, draw: iconDraw({ icon: "chevron-left", label: "Move back a stage", size: "small" }) },
  { cid: "admin.icon-button.round-dark", board: "admin", states: ALL, width: 44, draw: iconDraw({ icon: "play-filled", label: "Play", size: "round-dark" }) },
  // ---- admin links ----
  { cid: "admin.link.ink", board: "admin", states: NO_LOADING, width: 140, draw: linkDraw({ href: "#record", tone: "ink" }, "Open the record") },
  { cid: "admin.link.muted", board: "admin", states: NO_LOADING, width: 80, draw: linkDraw({ href: "#agents", tone: "muted" }, "Agents") },
  { cid: "admin.card-link", board: "admin", states: CARD, width: CELL, draw: cardDraw("admin") },
  // ---- phone buttons ----
  { cid: "phone.button.primary", board: "client", states: ALL, width: CELL, draw: buttonDraw({ size: "phone-56", variant: "primary" }, "Looks good") },
  { cid: "phone.button.secondary", board: "client", states: ALL, width: 120, draw: buttonDraw({ size: "phone-44", variant: "secondary" }, "Fix this") },
  // The pair secondary (phone-56 + secondary): beside a 56 high primary. Both Component states boards draw it; like the 44
  // secondary above it is compared with the client board.
  { cid: "phone.button.secondary-56", board: "client", states: ALL, width: 120, draw: buttonDraw({ size: "phone-56", variant: "secondary" }, "Fix this") },
  { cid: "phone.button.quiet-48", board: "client", states: ALL, width: CELL, draw: buttonDraw({ size: "phone-48", variant: "quiet" }, "Jan") },
  { cid: "phone.button.text", board: "client", states: ALL, width: CELL, draw: buttonDraw({ size: "phone-text", variant: "ghost" }, "Not now") },
  { cid: "phone.button.text-danger", board: "entrepreneur", states: ALL, width: CELL, draw: buttonDraw({ size: "phone-text", variant: "dangerText" }, "Leave") },
  // ---- phone links ----
  { cid: "phone.link.row-site", board: "client", states: ALL, width: CELL, draw: rowDraw({ href: "#site", tone: "site", icon: "globe" }, "My website") },
  { cid: "phone.link.row-messages", board: "client", states: ALL, width: CELL, draw: rowDraw({ href: "#messages", tone: "messages" }, "Messages") },
  { cid: "phone.card-link", board: "entrepreneur", states: CARD, width: CELL, draw: cardDraw("phone") },
  // ---- phone icon buttons ----
  { cid: "phone.icon-button.plain", board: "client", states: ALL, width: 44, draw: iconDraw({ icon: "chevron-left", label: "Back", size: "plain" }) },
  { cid: "phone.icon-button.accent", board: "client", states: ALL, width: 48, draw: iconDraw({ icon: "send", label: "Send", size: "accent" }) },
  { cid: "phone.icon-button.filled", board: "entrepreneur", states: ALL, width: 44, draw: iconDraw({ icon: "download", label: "Download", size: "filled" }) },
  { cid: "phone.icon-button.record", board: "entrepreneur", states: ALL, width: 112, draw: iconDraw({ icon: "mic", label: "Record", size: "record" }) },
];

function stateStories(): Story[] {
  const out: Story[] = [];
  for (const spec of SPECS) {
    const surface = spec.cid.startsWith("admin") ? "admin" : "phone";
    for (const state of spec.states) {
      const id = `buttons-${spec.cid.replaceAll(".", "-")}-${state}`;
      out.push({
        id,
        surface,
        width: spec.width,
        background: spec.background ?? WHITE,
        render: () => spec.draw(state, counter(id)),
        ref: statesRef(spec.board, spec.cid, state),
        disabled: state === "disabled",
      });
    }
  }
  return out;
}

// ---- variants: the element on an example board ----

type VariantArgs = {
  id: string;
  surface: "admin" | "phone";
  width: number;
  background?: string;
  ref: { surface: BoardName; board: string; selector: string; nth?: number };
  render: () => ReactElement;
};

function variant({ id, surface, width, background = WHITE, ref, render }: VariantArgs): Story {
  return { id: `buttons-variant-${id}`, surface, width, background, render, ref };
}

const noop = () => {};

const VARIANTS: Story[] = [
  // Admin primary, 40 + border: admin/AddLead "Add lead".
  variant({
    id: "admin-primary-40",
    surface: "admin",
    width: 120,
    ref: { surface: "admin", board: "AddLead", selector: 'a:text-is("Add lead")' },
    render: () => (
      <Button size="admin-40" variant="primary" onClick={noop}>
        Add lead
      </Button>
    ),
  }),
  // Admin secondary, the table-row and page-header size: admin/AddLead "Cancel".
  variant({
    id: "admin-secondary-34",
    surface: "admin",
    width: 120,
    ref: { surface: "admin", board: "AddLead", selector: 'a:text-is("Cancel")' },
    render: () => (
      <Button size="admin-34" variant="secondary" onClick={noop}>
        Cancel
      </Button>
    ),
  }),
  // Admin quiet outline: admin/Industry "Details".
  variant({
    id: "admin-quiet-36",
    surface: "admin",
    width: 120,
    ref: { surface: "admin", board: "Industry", selector: 'a:text-is("Details")' },
    render: () => (
      <Button size="admin-36" variant="quiet" onClick={noop}>
        Details
      </Button>
    ),
  }),
  // Outline on the dark unsaved-changes bar: admin/AgentRules "Undo".
  variant({
    id: "admin-on-dark-40",
    surface: "admin",
    width: 120,
    background: DARK,
    ref: { surface: "admin", board: "AgentRules", selector: 'a:text-is("Undo")' },
    render: () => (
      <Button size="admin-40" variant="onDark" onClick={noop}>
        Undo
      </Button>
    ),
  }),
  // Phone primary CTA, full width: client/AddConfirm.
  variant({
    id: "phone-primary-56",
    surface: "phone",
    width: 350,
    ref: { surface: "client", board: "AddConfirm", selector: 'a:text-is("Add and pay R300")' },
    render: () => (
      <Button size="phone-56" variant="primary" onClick={noop}>
        Add and pay R300
      </Button>
    ),
  }),
  // Phone primary CTA in a narrow cell: client/Months "Dec".
  variant({
    id: "phone-primary-56-narrow",
    surface: "phone",
    width: 81.5,
    ref: { surface: "client", board: "Months", selector: 'a:text-is("Dec")' },
    render: () => (
      <Button size="phone-56" variant="primary" onClick={noop}>
        Dec
      </Button>
    ),
  }),
  // Phone text button, full width: client/AddConfirm "Not now".
  variant({
    id: "phone-text-44",
    surface: "phone",
    width: 350,
    ref: { surface: "client", board: "AddConfirm", selector: 'a:text-is("Not now")' },
    render: () => (
      <Button size="phone-text" variant="ghost" onClick={noop}>
        Not now
      </Button>
    ),
  }),
  // Phone text button in danger red: entrepreneur/Leave.
  variant({
    id: "phone-text-danger-44",
    surface: "phone",
    width: 350,
    ref: { surface: "entrepreneur", board: "Leave", selector: 'button:text-is("Leave Signal Story")' },
    render: () => (
      <Button size="phone-text" variant="dangerText" onClick={noop}>
        Leave Signal Story
      </Button>
    ),
  }),
  // Phone secondary, label wide: client/AddOns "Add".
  variant({
    id: "phone-secondary-44",
    surface: "phone",
    width: 100,
    ref: { surface: "client", board: "AddOns", selector: 'a:text-is("Add")' },
    render: () => (
      <Button size="phone-44" variant="secondary" onClick={noop}>
        Add
      </Button>
    ),
  }),
  // Phone secondary that fills the row: client/Preview "Open my website".
  variant({
    id: "phone-secondary-44-full",
    surface: "phone",
    width: 350,
    ref: { surface: "client", board: "Preview", selector: 'button:text-is("Open my website")' },
    render: () => (
      <Button size="phone-44" variant="secondary" fullWidth onClick={noop}>
        Open my website
      </Button>
    ),
  }),
  // Phone secondary in a chat reply row: client/CallBack "How do I pay?".
  variant({
    id: "phone-secondary-44-reply",
    surface: "phone",
    width: 160,
    ref: { surface: "client", board: "CallBack", selector: 'button:text-is("How do I pay?")' },
    render: () => (
      <Button size="phone-44" variant="secondary" onClick={noop}>
        How do I pay?
      </Button>
    ),
  }),
  // Icon buttons.
  variant({
    id: "icon-small-30",
    surface: "admin",
    width: 30,
    ref: { surface: "admin", board: "Pipeline", selector: 'button[aria-label="Move back a stage"]' },
    render: () => <IconButton icon="chevron-left" label="Move back a stage" size="small" onClick={noop} />,
  }),
  variant({
    id: "icon-round-dark-44",
    surface: "admin",
    width: 44,
    ref: { surface: "admin", board: "Application", selector: 'button[aria-label="Play"]' },
    render: () => <IconButton icon="play-filled" label="Play" size="round-dark" onClick={noop} />,
  }),
  variant({
    id: "icon-plain-44",
    surface: "phone",
    width: 44,
    ref: { surface: "client", board: "Account", selector: 'a[aria-label="Back"]' },
    render: () => <IconButton icon="chevron-left" label="Back" size="plain" onClick={noop} />,
  }),
  variant({
    id: "icon-accent-48",
    surface: "phone",
    width: 48,
    ref: { surface: "client", board: "CallBack", selector: 'button[aria-label="Send"]' },
    render: () => <IconButton icon="send" label="Send" size="accent" onClick={noop} />,
  }),
  variant({
    id: "icon-filled-44",
    surface: "phone",
    width: 44,
    ref: { surface: "entrepreneur", board: "Statements", selector: 'button[aria-label="Download the December statement"]' },
    render: () => <IconButton icon="download" label="Download the December statement" size="filled" onClick={noop} />,
  }),
  variant({
    id: "icon-record-112",
    surface: "phone",
    width: 112,
    ref: { surface: "entrepreneur", board: "Voice", selector: 'button[aria-label="Record"]' },
    render: () => <IconButton icon="mic" label="Record" size="record" onClick={noop} />,
  }),
  // Links.
  variant({
    id: "link-ink",
    surface: "admin",
    width: 200,
    // The link sits on the accent-tint warning card on this board.
    background: "#FFF1E7",
    ref: { surface: "admin", board: "AddLead", selector: 'a:text-is("Open the existing record")' },
    render: () => (
      <TextLink href="#lead" tone="ink" onClick={(e) => e.preventDefault()}>
        Open the existing record
      </TextLink>
    ),
  }),
  variant({
    id: "link-ink-short",
    surface: "admin",
    width: 60,
    ref: { surface: "admin", board: "AgentRules", selector: 'a:text-is("Edit")' },
    render: () => (
      <TextLink href="#edit" tone="ink" onClick={(e) => e.preventDefault()}>
        Edit
      </TextLink>
    ),
  }),
  // Card link, phone: entrepreneur/Calls.
  variant({
    id: "card-link-phone",
    surface: "phone",
    width: 350,
    ref: { surface: "entrepreneur", board: "Calls", selector: 'a[href="Brief.dc.html"]' },
    render: () => (
      <CardLink href="#brief" surface="phone" onClick={(e) => e.preventDefault()}>
        <span style={{ display: "flex", justifyContent: "space-between", gap: 10, alignItems: "baseline" }}>
          <span style={{ fontSize: 17, lineHeight: "24px", fontWeight: 700 }}>Jozi Tiles</span>
          <span style={{ fontSize: 13, color: "#4B4B54" }}>40 min</span>
        </span>
        <span style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 10 }}>
          <span
            style={{
              flex: "none",
              alignSelf: "flex-start",
              padding: "3px 10px",
              borderRadius: 8,
              background: "#DDEEF4",
              fontSize: 13,
              fontWeight: 700,
              color: "#0B4F66",
              whiteSpace: "nowrap",
            }}
          >
            Asked for a person
          </span>
          <span style={{ fontSize: 14, color: "#4B4B54" }}>Tembisa</span>
        </span>
        <span style={{ fontSize: 14, fontWeight: 600 }}>R50 a month if they pay</span>
      </CardLink>
    ),
  }),
];

// The pair secondary (owner, 9 Dec 2026): outlined, 56 high like the primary beside it. entrepreneur/MyLink "Copy" has the copy
// icon and fills its half of the row (318 wide card row, gap 8: the board lays Copy out 156 wide, Share 154). The pair rows on client/Approve, entrepreneur/Tip and
// ClientCare are drawn by the coach mark and Notice stories.
const pairStories: Story[] = [
  {
    id: "buttons-pair-copy",
    surface: "phone",
    width: 156,
    background: WHITE,
    ref: { surface: "entrepreneur", board: "MyLink", selector: 'button:text-is("Copy")' },
    render: () => (
      <Button size="phone-56" variant="secondary" icon="copy" fullWidth onClick={noop}>
        Copy
      </Button>
    ),
  },
];

// ---- stories for the tests (no board ref) ----

/** Space around a control so its 3px ring plus 3px offset is inside the screenshot. */
function Ring({ children }: { children: ReactElement }) {
  return <div style={{ display: "inline-flex", padding: 8 }}>{children}</div>;
}

type FocusSpec = { id: string; surface: "admin" | "phone"; width: number; background?: string; draw: () => ReactElement };

const FOCUS: FocusSpec[] = [
  { id: "button-admin-primary", surface: "admin", width: 150, draw: () => <Button size="admin-40" variant="primary">Add lead</Button> },
  { id: "button-admin-secondary", surface: "admin", width: 150, draw: () => <Button size="admin-34" variant="secondary">Open</Button> },
  { id: "button-admin-quiet", surface: "admin", width: 150, draw: () => <Button size="admin-36" variant="quiet">Details</Button> },
  { id: "button-admin-on-dark", surface: "admin", width: 150, background: DARK, draw: () => <Button size="admin-40" variant="onDark">Undo</Button> },
  { id: "button-phone-primary", surface: "phone", width: 366, draw: () => <div style={{ width: 350 }}><Button size="phone-56" variant="primary">Looks good</Button></div> },
  { id: "button-phone-secondary", surface: "phone", width: 150, draw: () => <Button size="phone-44" variant="secondary">Fix this</Button> },
  { id: "button-phone-secondary-56", surface: "phone", width: 150, draw: () => <Button size="phone-56" variant="secondary">Fix this</Button> },
  { id: "button-phone-quiet", surface: "phone", width: 366, draw: () => <div style={{ width: 350 }}><Button size="phone-48" variant="quiet">Jan</Button></div> },
  { id: "button-phone-text", surface: "phone", width: 366, draw: () => <div style={{ width: 350 }}><Button size="phone-text" variant="ghost">Not now</Button></div> },
  { id: "icon-admin-small", surface: "admin", width: 60, draw: () => <IconButton icon="chevron-left" label="Move back a stage" size="small" /> },
  { id: "icon-admin-round-dark", surface: "admin", width: 70, draw: () => <IconButton icon="play-filled" label="Play" size="round-dark" /> },
  { id: "icon-phone-plain", surface: "phone", width: 70, draw: () => <IconButton icon="chevron-left" label="Back" size="plain" /> },
  { id: "icon-phone-accent", surface: "phone", width: 80, draw: () => <IconButton icon="send" label="Send" size="accent" /> },
  { id: "icon-phone-filled", surface: "phone", width: 70, draw: () => <IconButton icon="download" label="Download" size="filled" /> },
  { id: "icon-phone-record", surface: "phone", width: 140, draw: () => <IconButton icon="mic" label="Record" size="record" /> },
  { id: "link-ink", surface: "admin", width: 160, draw: () => <TextLink href="#record">Open the record</TextLink> },
  { id: "link-muted", surface: "admin", width: 100, draw: () => <TextLink href="#agents" tone="muted">Agents</TextLink> },
  { id: "link-row-site", surface: "phone", width: 366, draw: () => <div style={{ width: 350 }}><RowLink href="#site" tone="site" icon="globe">My website</RowLink></div> },
  { id: "link-row-messages", surface: "phone", width: 366, draw: () => <div style={{ width: 350 }}><RowLink href="#messages" tone="messages">Messages</RowLink></div> },
  { id: "card-link-admin", surface: "admin", width: 200, draw: () => <div style={{ width: 180 }}><CardLink href="#card" surface="admin"><AdminCardBody muted={false} /></CardLink></div> },
  { id: "card-link-phone", surface: "phone", width: 366, draw: () => <div style={{ width: 350 }}><CardLink href="#card" surface="phone"><PhoneCardBody muted={false} /></CardLink></div> },
];

const focusStories: Story[] = FOCUS.map((f) => ({
  id: `buttons-focus-${f.id}`,
  surface: f.surface,
  width: f.width,
  background: f.background ?? WHITE,
  render: () => (
    <Ring>
      <>{f.draw()}</>
    </Ring>
  ),
  interactive: true,
}));

/** A button that counts clicks, for the Enter and Space tests. */
function activateStory(id: string, surface: "admin" | "phone", draw: (onClick: () => void) => ReactElement): Story {
  const storyId = `buttons-activate-${id}`;
  return {
    id: storyId,
    surface,
    width: 200,
    background: WHITE,
    render: () => draw(counter(storyId)),
  };
}

/** A button that starts loading when clicked: the test compares its box before and after. */
function LoadingToggle({ id, size, variant }: { id: string; size: ButtonProps["size"]; variant: ButtonProps["variant"] }) {
  const [loading, setLoading] = useState(false);
  const count = counter(id);
  return (
    <Button
      size={size}
      variant={variant}
      loading={loading}
      onClick={() => {
        count();
        setLoading(true);
      }}
    >
      Save changes
    </Button>
  );
}

function loadingStory(
  id: string,
  surface: "admin" | "phone",
  size: ButtonProps["size"],
  variant: ButtonProps["variant"],
  background = WHITE,
): Story {
  const storyId = `buttons-loading-${id}`;
  return {
    id: storyId,
    surface,
    width: 366,
    background,
    render: () => <LoadingToggle id={storyId} size={size} variant={variant} />,
  };
}

/** A button whose label changes on every click, so each click re-renders it without ever loading. */
function RerenderProbe() {
  const [count, setCount] = useState(0);
  return (
    <Button size="admin-40" variant="primary" onClick={() => setCount(count + 1)}>
      {`Saved ${count}`}
    </Button>
  );
}

/**
 * A Button in a host the test hides with CSS alone (no React commit), then starts loading. A hidden control reports a
 * 0 x 0 box to the observer; the loading look must still pin the last real box (loading.spec.ts, "measuring").
 */
function HiddenLoadProbe() {
  const [loading, setLoading] = useState(false);
  return (
    <div>
      <div id="probe-host">
        <Button size="admin-40" variant="primary" loading={loading}>
          Save changes
        </Button>
      </div>
      <button type="button" id="probe-start" onClick={() => setLoading(true)}>
        start loading
      </button>
    </div>
  );
}

/**
 * A Button whose href toggles while idle, so the element swaps between <a> and <button>, and whose label (so its width)
 * differs between the two. Loading must pin the box of the element that is in the page now, not the one that was removed.
 */
function HrefToggleProbe() {
  const [link, setLink] = useState(false);
  const [loading, setLoading] = useState(false);
  return (
    <div>
      <Button size="admin-40" variant="primary" href={link ? "#next" : undefined} loading={loading} onClick={(e) => e.preventDefault()}>
        {link ? "Open the record in the next window" : "Save"}
      </Button>
      <button type="button" id="probe-toggle" onClick={() => setLink(!link)}>
        toggle href
      </button>
      <button type="button" id="probe-start" onClick={() => setLoading(true)}>
        start loading
      </button>
    </div>
  );
}

const testStories: Story[] = [
  { id: "buttons-live-rerender", surface: "admin", width: 200, background: WHITE, render: () => <RerenderProbe /> },
  { id: "buttons-live-hidden-then-load", surface: "admin", width: 366, background: WHITE, render: () => <HiddenLoadProbe /> },
  { id: "buttons-live-href-toggle", surface: "admin", width: 366, background: WHITE, render: () => <HrefToggleProbe /> },
  activateStory("button", "admin", (onClick) => <Button size="admin-40" variant="primary" onClick={onClick}>Add lead</Button>),
  activateStory("icon-button", "phone", (onClick) => <IconButton icon="send" label="Send" size="accent" onClick={onClick} />),
  activateStory("text-link", "admin", (onClick) => <TextLink href="#record" onClick={(e) => { e.preventDefault(); onClick(); }}>Open the record</TextLink>),
  activateStory("row-link", "phone", (onClick) => <RowLink href="#site" tone="site" onClick={(e) => { e.preventDefault(); onClick(); }}>My website</RowLink>),
  activateStory("card-link", "phone", (onClick) => <CardLink href="#card" surface="phone" onClick={(e) => { e.preventDefault(); onClick(); }}><PhoneCardBody muted={false} /></CardLink>),
  loadingStory("admin-40-primary", "admin", "admin-40", "primary"),
  loadingStory("admin-40-secondary", "admin", "admin-40", "secondary"),
  loadingStory("admin-36-quiet", "admin", "admin-36", "quiet"),
  loadingStory("admin-34-secondary", "admin", "admin-34", "secondary"),
  loadingStory("phone-44-secondary", "phone", "phone-44", "secondary"),
  loadingStory("phone-56-primary", "phone", "phone-56", "primary"),
  loadingStory("phone-56-secondary", "phone", "phone-56", "secondary"),
  // Every other size and variant, so the exact box is checked for all of them.
  loadingStory("admin-40-on-dark", "admin", "admin-40", "onDark", DARK),
  loadingStory("phone-48-quiet", "phone", "phone-48", "quiet"),
  loadingStory("phone-text-ghost", "phone", "phone-text", "ghost"),
  loadingStory("phone-text-danger", "phone", "phone-text", "dangerText"),
  // Href rendering: an anchor, and no href while disabled.
  {
    id: "buttons-href-link",
    surface: "admin",
    width: 200,
    background: WHITE,
    render: () => (
      <Button size="admin-40" variant="primary" href="#next" onClick={(e) => e.preventDefault()}>
        Next
      </Button>
    ),
  },
  {
    id: "buttons-href-disabled",
    surface: "admin",
    width: 200,
    background: WHITE,
    render: () => (
      <Button size="admin-40" variant="primary" href="#next" disabled onClick={counter("buttons-href-disabled")}>
        Next
      </Button>
    ),
    disabled: true,
  },
];

// Coverage C1: the photo action tiles on client/Photos (two buttons that open the camera and the photo picker).
// The tiles share the 350 px body equally with a 12 px gap, so each is 169 wide on any platform.
const tileStories: Story[] = [
  {
    id: "buttons-tile-photo-row",
    surface: "phone",
    width: 350,
    background: WHITE,
    interactive: true,
    ref: { surface: "client", board: "Photos", selector: 'div:has(> button:text-is("Take a photo"))' },
    render: () => (
      <div style={{ display: "flex", gap: "var(--ss-space-12)" }}>
        <Button size="phone-tile" variant="secondary" icon="camera" onClick={counter("buttons-tile-camera")}>
          Take a photo
        </Button>
        <Button size="phone-tile" variant="secondary" icon="image" onClick={counter("buttons-tile-library")}>
          Choose photos
        </Button>
      </div>
    ),
  },
];

export const stories: Story[] = [...stateStories(), ...VARIANTS, ...tileStories, ...pairStories, ...focusStories, ...testStories];
