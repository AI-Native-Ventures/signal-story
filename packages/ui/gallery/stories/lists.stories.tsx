import type { ReactNode } from "react";
import { Button } from "../../src/buttons/Button.tsx";
import { TextLink } from "../../src/buttons/TextLink.tsx";
import { ChoicePill } from "../../src/choices/ChoicePill.tsx";
import { Switch } from "../../src/choices/Switch.tsx";
import { NumberField } from "../../src/fields/NumberField.tsx";
import { Icon } from "../../src/icons/Icon.tsx";
import { ChatBubble } from "../../src/lists/ChatBubble.tsx";
import { HairlineRow } from "../../src/lists/HairlineRow.tsx";
import { type HeatCell, Heatmap } from "../../src/lists/Heatmap.tsx";
import { ListRow } from "../../src/lists/ListRow.tsx";
import { SettingRow, WithUnit } from "../../src/lists/SettingRow.tsx";
import { PageTitle } from "../../src/lists/PageTitle.tsx";
import { SectionTitle } from "../../src/lists/SectionTitle.tsx";
import { Table } from "../../src/lists/Table.tsx";
import { TickList } from "../../src/lists/TickList.tsx";
import { Badge } from "../../src/status/Badge.tsx";
import { IconTile } from "../../src/status/IconTile.tsx";
import { ProgressBar } from "../../src/status/ProgressBar.tsx";
import type { Story, StoryRef } from "../types.ts";
import { type CellState, cellStory, forced } from "./choices.kit.tsx";
import { ADMIN_MAIN, CARD_INSET, Fit, NameCell, PHONE_BODY, flexWidths, record } from "./lists.kit.tsx";
import { coverageStories } from "./lists.coverage.tsx";
import { liveStories } from "./lists.live.tsx";

// Lists and text family (inventory 2.13 to 2.15). Story ids all start with `lists-`, so
// `pnpm -C packages/ui test:visual --grep lists` runs this family.
//
// 1. The one state component of this family, phone.list-row, one story per approved state, compared with its
//    cell on the Component states board (admin.table-row-action belongs to Task 10: Button, size admin-34).
// 2. One story per variant, compared with the element on its example board: tables, the heat map, hairline
//    rows, list rows, chat bubbles, page and section titles.
// 3. `lists-live-*` stories with no ref: the interaction tests (test/lists.spec.ts) use them.
//
// Sizes. A board element that sits in a card is as wide as the flex rule of its page makes it, for example
// `flex: 2 1 560px` next to `flex: 1 1 320px` in the 1144 wide main column. Those widths are computed here
// with flexWidths() from the same numbers, never measured. Text-sized boxes (titles in a flex row, chat
// bubbles) get no width at all: the story wrapper is as wide as the text.

const noop = () => {};

function ref(surface: StoryRef["surface"], board: string, selector: string, nth = 0): StoryRef {
  return { surface, board, selector, ...(nth ? { nth } : {}) };
}

// ---- 1. component states: phone.list-row ----

const LIST_ROW_STATES: CellState[] = ["default", "hover", "focus", "pressed", "disabled"];

const listRowStates: Story[] = LIST_ROW_STATES.map((state) =>
  cellStory({
    id: `lists-list-row-phone-${state}`,
    surface: "phone",
    board: "client",
    cid: "phone.list-row",
    state,
    // The board's row of cells is as tall as the list row: 44 tile, 12 padding above and below, 1 rule, 6 cell padding.
    height: 81,
    render: () => (
      <ListRow
        href="#terms"
        icon="file-text"
        disabled={state === "disabled"}
        previewState={forced(state)}
        onClick={(event) => {
          event.preventDefault();
          record(`lists-list-row-phone-${state}`)();
        }}
      >
        Terms
      </ListRow>
    ),
  }),
);

// The entrepreneur board draws the same cell: one more story proves both boards agree.
const listRowEntrepreneur: Story = cellStory({
  id: "lists-list-row-phone-default-entrepreneur",
  surface: "phone",
  board: "entrepreneur",
  cid: "phone.list-row",
  state: "default",
  height: 81,
  render: () => (
    <ListRow href="#terms" icon="file-text" onClick={(event) => event.preventDefault()}>
      Terms
    </ListRow>
  ),
});

// ---- 2. variants ----

/** A story with no wrapper: the component is the one root, the board element is the ref. */
function plain(args: {
  id: string;
  surface: "admin" | "phone";
  width: number;
  background?: string;
  ref: StoryRef;
  interactive?: boolean;
  render: () => ReactNode;
}): Story {
  return {
    id: args.id,
    surface: args.surface,
    width: args.width,
    background: args.background ?? "#FFFFFF",
    render: () => <>{args.render()}</>,
    ref: args.ref,
    interactive: args.interactive,
  };
}

// Admin cards: the main column holds a row of columns, a card fills its column minus its padding and border.
const columns = (...items: Array<{ grow: number; basis: number }>) => flexWidths(ADMIN_MAIN, 16, items);
const inCard = (width: number | undefined) => (width ?? 0) - CARD_INSET;

const AGENT_COLUMNS = columns({ grow: 2, basis: 560 }, { grow: 1, basis: 320 });
const MAIN_COLUMNS = columns({ grow: 3, basis: 560 }, { grow: 1, basis: 300 });
const HISTORY_COLUMNS = columns({ grow: 3, basis: 480 }, { grow: 2, basis: 300 });
const CHAT_COLUMNS = columns({ grow: 2, basis: 480 }, { grow: 1, basis: 260 });
// admin/AgentsControl: three cards, each `flex: 1 1 320px`, in a wrapping row 16 apart.
const THIRDS = columns({ grow: 1, basis: 320 }, { grow: 1, basis: 320 }, { grow: 1, basis: 320 });

const openAction = (
  <Button size="admin-34" variant="secondary" onClick={noop}>
    Open
  </Button>
);

const tables: Story[] = [
  // admin/Agent "When Business Result Took Cost": names with a second line, a status pill, a row action.
  plain({
    id: "lists-table-agent-jobs",
    surface: "admin",
    width: inCard(AGENT_COLUMNS[0]),
    ref: ref("admin", "Agent", "div:has(> table)"),
    interactive: true,
    render: () => (
      <Table
        label="Jobs"
        columns={[
          { key: "when", header: "When" },
          { key: "business", header: "Business" },
          { key: "result", header: "Result" },
          { key: "took", header: "Took", align: "right" },
          { key: "cost", header: "Cost", align: "right" },
          { key: "action", header: "Open", align: "right", hideHeader: true },
        ]}
        rows={[
          {
            id: "zodwa",
            cells: {
              when: "09:31",
              business: <NameCell name="Zodwa Hair Studio" sub="Hair salon, Vosloorus" />,
              result: <Badge tone="danger">Held back</Badge>,
              took: "3 h 50",
              cost: "R9",
              action: openAction,
            },
          },
          {
            id: "royal",
            cells: {
              when: "08:10",
              business: <NameCell name="Royal Furniture Repair" sub="Upholstery, Tembisa" />,
              result: <Badge tone="success">Sent to owner</Badge>,
              took: "4 h 05",
              cost: "R8",
              action: openAction,
            },
          },
          {
            id: "bravo",
            cells: {
              when: "Yesterday",
              business: <NameCell name="Bravo Upholstery" sub="Upholstery, Soweto" />,
              result: <Badge tone="success">Owner opened it</Badge>,
              took: "3 h 40",
              cost: "R7",
              action: openAction,
            },
          },
          {
            id: "tembisa",
            cells: {
              when: "Yesterday",
              business: <NameCell name="Tembisa Spares" sub="Car parts, Tembisa" />,
              result: <Badge tone="success">Owner paid</Badge>,
              took: "4 h 20",
              cost: "R8",
              action: openAction,
            },
          },
        ]}
      />
    ),
  }),
  // admin/Main "Entrepreneur Calls waiting ...": numbers right aligned, no actions.
  plain({
    id: "lists-table-main-entrepreneurs",
    surface: "admin",
    width: inCard(MAIN_COLUMNS[0]),
    ref: ref("admin", "Main", "div:has(> table)"),
    render: () => (
      <Table
        label="Entrepreneurs"
        columns={[
          { key: "name", header: "Entrepreneur" },
          { key: "calls", header: "Calls waiting", align: "right" },
          { key: "closed", header: "Closed this month", align: "right" },
          { key: "clients", header: "Clients", align: "right" },
          { key: "owed", header: "Owed this month", align: "right" },
        ]}
        rows={[
          {
            id: "thabo",
            cells: { name: <NameCell name="Thabo M." sub="Tembisa" />, calls: "6", closed: "2", clients: "10", owed: "R1,000" },
          },
          {
            id: "lerato",
            cells: { name: <NameCell name="Lerato K." sub="Soweto" />, calls: "5", closed: "1", clients: "8", owed: "R800" },
          },
          {
            id: "sipho",
            cells: { name: <NameCell name="Sipho N." sub="Vosloorus" />, calls: "3", closed: "1", clients: "4", owed: "R400" },
          },
        ]}
      />
    ),
  }),
  // admin/AgentHistory "Week of Jobs ...": plain text cells.
  plain({
    id: "lists-table-agent-history",
    surface: "admin",
    width: inCard(HISTORY_COLUMNS[0]),
    ref: ref("admin", "AgentHistory", "div:has(> table)"),
    render: () => (
      <Table
        label="Weeks"
        columns={[
          { key: "week", header: "Week of" },
          { key: "jobs", header: "Jobs", align: "right" },
          { key: "without", header: "Without a person", align: "right" },
          { key: "held", header: "Held back", align: "right" },
          { key: "paid", header: "Owners who paid", align: "right" },
          { key: "cost", header: "Cost", align: "right" },
        ]}
        rows={[
          { id: "dec1", cells: { week: "1 December", jobs: "29", without: "90%", held: "3", paid: "38%", cost: "R261" } },
          { id: "nov24", cells: { week: "24 November", jobs: "24", without: "88%", held: "3", paid: "35%", cost: "R214" } },
          { id: "nov17", cells: { week: "17 November", jobs: "19", without: "84%", held: "3", paid: "31%", cost: "R170" } },
          { id: "nov10", cells: { week: "10 November", jobs: "12", without: "75%", held: "3", paid: "25%", cost: "R109" } },
        ]}
      />
    ),
  }),
  // admin/Pipeline "Campaign Found Offers sent ...": the full width table, 8 columns, an empty cell.
  plain({
    id: "lists-table-pipeline-campaigns",
    surface: "admin",
    width: inCard(ADMIN_MAIN),
    ref: ref("admin", "Pipeline", "div:has(> table)"),
    render: () => (
      <Table
        label="Campaigns"
        columns={[
          { key: "campaign", header: "Campaign" },
          { key: "found", header: "Found", align: "right" },
          { key: "sent", header: "Offers sent", align: "right" },
          { key: "build", header: "Say Build it", align: "right" },
          { key: "previews", header: "Previews", align: "right" },
          { key: "paying", header: "Paying", align: "right" },
          { key: "rate", header: "Offer to paying", align: "right" },
          { key: "cost", header: "Cost per client", align: "right" },
        ]}
        rows={[
          ["Upholstery", "Soweto and Tembisa", "412", "380", "5.8%", "22", "9", "2.4%", "R34"],
          ["Shisa nyama and restaurants", "Tembisa", "260", "150", "6.0%", "9", "4", "2.7%", "R48"],
          ["Locksmiths", "East Rand", "180", "120", "5.0%", "6", "3", "2.5%", "R51"],
          ["Hair and beauty", "Vosloorus and Katlehong", "300", "300", "7.0%", "21", "8", "2.7%", "R29"],
          ["Funeral services", "Soweto", "540", "540", "5.6%", "30", "11", "2.0%", "R37"],
          ["Came to us", "Website, friends, entrepreneurs", "48", "None", "", "48", "5", "10.4%", "R0"],
        ].map(([name, sub, found, sent, build, previews, paying, rate, cost]) => ({
          id: name ?? "",
          cells: {
            campaign: <NameCell name={name ?? ""} sub={sub ?? ""} />,
            found,
            sent,
            build,
            previews,
            paying,
            rate,
            cost,
          },
        }))}
      />
    ),
  }),
];

// admin/Pipeline "Still paying, by the month they joined": the cohort heat map.
const H = (text: string, level: 21 | 30 | 49 | 67): HeatCell => ({ text, level });
const heatmaps: Story[] = [
  plain({
    id: "lists-heatmap-cohorts",
    surface: "admin",
    width: inCard(MAIN_COLUMNS[0]),
    ref: ref("admin", "Pipeline", "div:has(> table)", 1),
    render: () => (
      <Heatmap
        label="Still paying, by the month they joined"
        rowHeader="Joined in"
        countHeader="Clients"
        columns={["Month 1", "Month 2", "Month 3", "Month 4", "Month 5", "Month 6"]}
        rows={[
          { id: "july", label: "July", count: "4", cells: [H("100%", 67), H("100%", 67), H("100%", 67), H("75%", 21), H("75%", 21), H("75%", 21)] },
          { id: "august", label: "August", count: "5", cells: [H("100%", 67), H("100%", 67), H("80%", 30), H("80%", 30), H("80%", 30), null] },
          { id: "september", label: "September", count: "6", cells: [H("100%", 67), H("100%", 67), H("100%", 67), H("100%", 67), null, null] },
          { id: "october", label: "October", count: "10", cells: [H("100%", 67), H("90%", 49), H("90%", 49), null, null, null] },
          { id: "november", label: "November", count: "11", cells: [H("100%", 67), H("100%", 67), null, null, null, null] },
          { id: "december", label: "December", count: "9", cells: [H("100%", 67), null, null, null, null, null] },
        ]}
      />
    ),
  }),
];

const rows: Story[] = [
  // admin/AgentChat "It can see": label left, bold value right, 10 above and below.
  plain({
    id: "lists-row-admin-between",
    surface: "admin",
    width: inCard(CHAT_COLUMNS[1]),
    ref: ref("admin", "AgentChat", 'div:has(> span:text-is("Its instructions"))'),
    render: () => (
      <HairlineRow surface="admin">
        <span style={{ color: "#4B4B54" }}>Its instructions</span>
        <span style={{ fontWeight: 700, textAlign: "right" }}>14</span>
      </HairlineRow>
    ),
  }),
  // admin/AgentRules: a rule of text with an Edit link, top aligned.
  plain({
    id: "lists-row-admin-start",
    surface: "admin",
    width: inCard(AGENT_COLUMNS[0]),
    ref: ref("admin", "AgentRules", 'div:has(> span:text-is("Give every business its own look. Never reuse a layout from another client."))'),
    interactive: true,
    render: () => (
      <HairlineRow surface="admin" align="start" justify="start">
        <span style={{ flex: 1, fontSize: 15, lineHeight: "22px" }}>
          Give every business its own look. Never reuse a layout from another client.
        </span>
        <span style={{ flex: "none" }}>
          <TextLink href="#edit-rule">Edit</TextLink>
        </span>
      </HairlineRow>
    ),
  }),
  // admin/AgentHistory: a date column and a line of text. The row sets no align-items, so its children stretch (23 admin rows).
  plain({
    id: "lists-row-admin-history",
    surface: "admin",
    width: inCard(HISTORY_COLUMNS[1]),
    ref: ref("admin", "AgentHistory", 'div:has(> span:text-is("5 Dec"))'),
    render: () => (
      <HairlineRow surface="admin" align="stretch" justify="start">
        <span style={{ flex: "0 0 64px", fontSize: 13, fontWeight: 700, color: "#4B4B54" }}>5 Dec</span>
        <span style={{ flex: 1, fontSize: 14, lineHeight: "20px" }}>You: never use stock photos of people.</span>
      </HairlineRow>
    ),
  }),
  // client/AllWeeks: a phone row with two lines of text.
  plain({
    id: "lists-row-phone-weeks",
    surface: "phone",
    width: PHONE_BODY,
    ref: ref("client", "AllWeeks", 'div[style*="gap: 12px; padding: 12px 0; border-bottom"]'),
    render: () => (
      <HairlineRow surface="phone" justify="start">
        <span style={{ flex: 1, display: "flex", flexDirection: "column" }}>
          <span style={{ fontSize: 17, lineHeight: "24px", fontWeight: 600, color: "#4B4B54" }}>Week 3</span>
          <span style={{ fontSize: 14, lineHeight: "20px", color: "#4B4B54" }}>Ready on Monday</span>
        </span>
      </HairlineRow>
    ),
  }),
  // entrepreneur/BriefMore: a date and a sentence. No align-items on the board either: the children stretch.
  plain({
    id: "lists-row-phone-start",
    surface: "phone",
    width: PHONE_BODY,
    ref: ref("entrepreneur", "BriefMore", 'div[style*="display: flex; gap: 12px; padding: 12px 0; border-bottom"]'),
    render: () => (
      <HairlineRow surface="phone" align="stretch" justify="start">
        <span style={{ flex: "0 0 56px", fontSize: 13, fontWeight: 700, color: "#4B4B54", paddingTop: 2 }}>30 Nov</span>
        <span style={{ flex: 1, fontSize: 15, lineHeight: "22px" }}>Offer sent on WhatsApp.</span>
      </HairlineRow>
    ),
  }),

  // admin/AgentsControl "The agent": the common admin row (118 of them), `flex-wrap: wrap`. Here the card is 328 wide,
  // so the 260 basis of the label and the two choice pills do not fit on one line and the pills drop under the label.
  plain({
    id: "lists-row-admin-wrap",
    surface: "admin",
    width: inCard(THIRDS[0]),
    ref: ref("admin", "AgentsControl", 'div[style*="flex-wrap: wrap"][style*="padding: 10px 0"]:has(> span:text-is("The agent"))'),
    render: () => (
      <HairlineRow surface="admin" wrap>
        <span style={{ flex: "1 1 260px", fontWeight: 600 }}>The agent</span>
        <span style={{ display: "flex", gap: 8 }}>
          <ChoicePill surface="admin" selected onChange={noop}>
            Pauses and tells me
          </ChoicePill>
          <ChoicePill surface="admin" selected={false} onChange={noop}>
            Keeps going
          </ChoicePill>
        </span>
      </HairlineRow>
    ),
  }),
  // admin/Main "Outreach number 1": wrap and 14 between (admin Main, 18 rows, and SettingsGuide).
  plain({
    id: "lists-row-admin-wrap-gap14",
    surface: "admin",
    width: inCard(MAIN_COLUMNS[0]),
    ref: ref("admin", "Main", 'div[style*="flex-wrap: wrap"][style*="gap: 14px"][style*="border-bottom"]'),
    render: () => (
      <HairlineRow surface="admin" wrap gap={14}>
        <div style={{ flex: "1 1 200px", minWidth: 0, display: "flex", flexDirection: "column" }}>
          <span style={{ fontSize: 15, lineHeight: "22px", fontWeight: 700 }}>Outreach number 1</span>
          <span style={{ fontSize: 13, lineHeight: "18px", color: "#4B4B54" }}>Signal Story</span>
        </div>
        <div style={{ flex: "2 1 220px", minWidth: 0, display: "flex", flexDirection: "column", gap: 6 }}>
          <span style={{ fontSize: 13, color: "#4B4B54" }}>30 of 30 new chats today</span>
          <ProgressBar value={100} label="30 of 30 new chats today" />
        </div>
        <Badge tone="info">Cap reached</Badge>
      </HairlineRow>
    ),
  }),
  // entrepreneur/QuizFail: a title over its answer, 2 apart, a column.
  plain({
    id: "lists-row-phone-column",
    surface: "phone",
    width: PHONE_BODY,
    ref: ref("entrepreneur", "QuizFail", 'div[style*="flex-direction: column; gap: 2px; padding: 12px 0"]'),
    render: () => (
      <HairlineRow surface="phone" direction="column">
        <span style={{ fontSize: 15, fontWeight: 700 }}>When is the first payment?</span>
        <span style={{ fontSize: 15, lineHeight: "22px", color: "#4B4B54" }}>Before the website goes live.</span>
      </HairlineRow>
    ),
  }),
  // admin/Search: the whole row is a link, with 12 padding (the admin rows without a link have 10).
  plain({
    id: "lists-row-admin-link",
    surface: "admin",
    width: inCard(ADMIN_MAIN),
    ref: ref("admin", "Search", 'a[style*="padding: 12px 0"][style*="border-bottom"]'),
    render: () => (
      <HairlineRow as="a" href="#corner-bakery" surface="admin" padding={12} inheritText>
        <span>
          <span style={{ display: "block", fontWeight: 700 }}>Corner Bakery</span>
          <span style={{ display: "block", fontSize: 13, color: "#4B4B54" }}>Tembisa. Paid today. Thabo M.</span>
        </span>
        <Badge tone="success">Client</Badge>
      </HairlineRow>
    ),
  }),
  // client/Payments: a phone row that is a link, with a tile, two lines, a badge and a chevron.
  plain({
    id: "lists-row-phone-link",
    surface: "phone",
    width: PHONE_BODY,
    ref: ref("client", "Payments", 'a[style*="padding: 12px 0"][style*="border-bottom"]'),
    render: () => (
      <HairlineRow as="a" href="#invoice" surface="phone">
        <IconTile size={44} icon="file-text" />
        <span style={{ flex: 1, display: "flex", flexDirection: "column" }}>
          <span style={{ fontSize: 17, lineHeight: "24px", fontWeight: 600 }}>25 November 2026</span>
          <span style={{ fontSize: 14, lineHeight: "20px", color: "#4B4B54" }}>R500. Invoice and receipt</span>
        </span>
        <Badge tone="success">Paid</Badge>
        <span style={{ flex: "none", display: "flex", color: "#4B4B54" }}>
          <Icon name="chevron-right" size={20} />
        </span>
      </HairlineRow>
    ),
  }),
];

const listRows: Story[] = [
  // client/Account: title with a second line.
  plain({
    id: "lists-list-row-client-account",
    surface: "phone",
    width: PHONE_BODY,
    ref: ref("client", "Account", 'a[href="People.dc.html"]'),
    render: () => (
      <ListRow href="#people" icon="phone" caption="You and 1 other person">
        Who can sign in
      </ListRow>
    ),
  }),
  // entrepreneur/Guide: title only.
  plain({
    id: "lists-list-row-entrepreneur-guide",
    surface: "phone",
    width: PHONE_BODY,
    ref: ref("entrepreneur", "Guide", 'a[href="GuideTopic.dc.html"]'),
    render: () => (
      <ListRow href="#topic" icon="phone">
        Your calls for today
      </ListRow>
    ),
  }),
  // client/People: the row opens a sheet, so it is a button, not a link.
  plain({
    id: "lists-list-row-client-people",
    surface: "phone",
    width: PHONE_BODY,
    ref: ref("client", "People", 'button[style*="gap: 14px"][style*="border-bottom"]'),
    render: () => (
      <ListRow icon="plus" caption="They sign in with their own number" onClick={noop}>
        Add a person
      </ListRow>
    ),
  }),
  // entrepreneur/Me: a button row with a document tile.
  plain({
    id: "lists-list-row-entrepreneur-me",
    surface: "phone",
    width: PHONE_BODY,
    ref: ref("entrepreneur", "Me", 'button[style*="gap: 14px"][style*="border-bottom"]'),
    render: () => (
      <ListRow icon="file-text-2" caption="Signed 12 October" onClick={noop}>
        My agreement
      </ListRow>
    ),
  }),
  // entrepreneur/ClientCare: a button row with a pencil tile, the last row of its list, so no hairline.
  plain({
    id: "lists-list-row-entrepreneur-notes",
    surface: "phone",
    width: PHONE_BODY,
    ref: ref("entrepreneur", "ClientCare", 'button[style*="gap: 14px"]:not([style*="border-bottom"])'),
    render: () => (
      <ListRow icon="pencil" caption="Last: 2 December" ruled={false} onClick={noop}>
        My notes
      </ListRow>
    ),
  }),
  // A disabled button row: the test clicks it and presses Enter and Space, and nothing may fire.
  {
    id: "lists-list-row-button-disabled",
    surface: "phone",
    width: PHONE_BODY,
    background: "#FFFFFF",
    disabled: true,
    render: () => (
      <ListRow icon="plus" caption="They sign in with their own number" disabled onClick={record("lists-list-row-button-disabled")}>
        Add a person
      </ListRow>
    ),
  },
];

// Chat bubbles. Each bubble is its own root: it is as wide as its text up to its max width, like the flex item
// it is on the boards. The wrapper width only has to be at least the bubble's largest outer width.
// The long texts were picked for their line breaks: every line has 8 px or more to spare and the next word
// overshoots by 8 px or more (measured on the board, see the report), so a break never sits on the edge.
const bubbles: Story[] = [
  plain({
    id: "lists-bubble-admin-me",
    surface: "admin",
    width: 600,
    ref: ref("admin", "AgentChat", 'div[style*="border-radius: 14px 4px 14px 14px"]'),
    render: () => (
      <ChatBubble from="me" surface="admin" label="You">
        Why did you hold back Zodwa Hair Studio?
      </ChatBubble>
    ),
  }),
  plain({
    id: "lists-bubble-admin-them",
    surface: "admin",
    width: 600,
    ref: ref("admin", "Commission", 'div[style*="border-radius: 4px 14px 14px 14px"]'),
    render: () => (
      <ChatBubble from="them" surface="admin" label="Thabo M.">
        I got the yes from Jozi Glass on my call on 2 December. I only have the payment step.
      </ChatBubble>
    ),
  }),
  plain({
    id: "lists-bubble-admin-agent",
    surface: "admin",
    width: 600,
    ref: ref("admin", "AgentChat", 'div[style*="border-radius: 4px 14px 14px 14px"]', 1),
    render: () => (
      <ChatBubble from="agent" surface="admin" label="Designer">
        Found 9 on her page from this year. I will rebuild with those, about 20 minutes. Should I always look at
        Facebook before Google?
      </ChatBubble>
    ),
  }),
  plain({
    id: "lists-bubble-phone-me",
    surface: "phone",
    width: PHONE_BODY,
    ref: ref("client", "CallDone", 'div[style*="border-radius: 16px 4px 16px 16px"]'),
    render: () => (
      <ChatBubble from="me" surface="phone">
        Can I pay R400 a month instead of R500?
      </ChatBubble>
    ),
  }),
  plain({
    id: "lists-bubble-phone-agent",
    surface: "phone",
    width: PHONE_BODY,
    ref: ref("client", "CallDone", 'div[style*="border-radius: 4px 16px 16px 16px"]'),
    render: () => (
      <ChatBubble from="agent" surface="phone">
        That is not something I can decide. I have passed it to a person at Signal Story.
      </ChatBubble>
    ),
  }),
  // entrepreneur/ChatLead and ChatClient: each bubble sits in a column at most 280 wide with the time 2 under it.
  // The ref is the whole column, so the time is compared too.
  plain({
    id: "lists-bubble-entrepreneur-me",
    surface: "phone",
    width: PHONE_BODY,
    ref: ref(
      "entrepreneur",
      "ChatLead",
      'div:has(> div[style*="border-radius: 16px 4px 16px 16px"]):has(> span[style*="font-size: 12px"])',
      1,
    ),
    render: () => (
      <ChatBubble from="me" surface="phone" time="09:33">
        No problem. Send me the new prices here and we change them today.
      </ChatBubble>
    ),
  }),
  plain({
    id: "lists-bubble-entrepreneur-them",
    surface: "phone",
    width: PHONE_BODY,
    ref: ref(
      "entrepreneur",
      "ChatClient",
      'div:has(> div[style*="border-radius: 4px 16px 16px 16px"]):has(> span[style*="font-size: 12px"])',
    ),
    render: () => (
      <ChatBubble from="them" surface="phone" time="08:05">
        Hi Thabo. Can I get a page for my second branch?
      </ChatBubble>
    ),
  }),
];

// Titles.
const PAGE_BG = "#FAFAFB";
const titles: Story[] = [
  // admin/Leads "Lead discovery": a flex item in the page header row, as wide as its text.
  {
    id: "lists-title-page-admin",
    surface: "admin",
    width: ADMIN_MAIN,
    background: PAGE_BG,
    render: () => (
      <Fit>
        <PageTitle surface="admin">Lead discovery</PageTitle>
      </Fit>
    ),
    ref: ref("admin", "Leads", "h1"),
  },
  // admin/Accept: the sign-in card is 440 wide with 32 padding and a 1px border, so the title wraps at 374.
  {
    id: "lists-title-page-admin-wrap",
    surface: "admin",
    width: 440 - 2 * 32 - 2,
    background: "#FFFFFF",
    render: () => <PageTitle surface="admin">Ada invited you to run Signal Story</PageTitle>,
    ref: ref("admin", "Accept", "h1"),
  },
  // client/Account: a block in the 350 wide body column.
  {
    id: "lists-title-page-phone",
    surface: "phone",
    width: PHONE_BODY,
    background: "#FFFFFF",
    render: () => <PageTitle surface="phone">My account</PageTitle>,
    ref: ref("client", "Account", "h1"),
  },
  // entrepreneur/Brief: a flex item beside other text, as wide as its text.
  {
    id: "lists-title-page-phone-fit",
    surface: "phone",
    width: PHONE_BODY,
    background: "#FFFFFF",
    render: () => (
      <Fit>
        <PageTitle surface="phone">Corner Bakery</PageTitle>
      </Fit>
    ),
    ref: ref("entrepreneur", "Brief", "h1"),
  },
  // admin/Agent "Doing now": a card title in a flex row, as wide as its text.
  {
    id: "lists-title-section-admin",
    surface: "admin",
    width: inCard(AGENT_COLUMNS[0]),
    background: "#FFFFFF",
    render: () => (
      <Fit>
        <SectionTitle>Doing now</SectionTitle>
      </Fit>
    ),
    ref: ref("admin", "Agent", 'h2:text-is("Doing now")'),
  },
];

// Tick lists: client/Terms (nine lines), client/Plans (two lists of three) and client/Buy: one shape on every board.
const tick = (...lines: string[]) => lines.map((text, i) => ({ id: String(i), text }));
const tickLists: Story[] = [
  plain({
    id: "lists-tick-list-terms",
    surface: "phone",
    width: PHONE_BODY,
    ref: ref("client", "Terms", "ul"),
    render: () => (
      <TickList
        items={tick(
          "You pay R500 a month, on the 25th. There is no setup fee.",
          "We message you in the app. WhatsApp only tells you there is something new.",
          "Your first payment only covers the days left until the 25th.",
          "Your website goes live after your first payment.",
          "You can cancel any time. There is no contract period.",
          "If you cancel, your website comes down. Or you can buy it for R5,000.",
          "Your website address always belongs to you.",
          "You get 3 posts a week, ready for you to post.",
          "We only use your details to run your website and posts.",
        )}
      />
    ),
  }),
  plain({
    id: "lists-tick-list-plans",
    surface: "phone",
    // The list sits inside the selected plan card (peach, 326 wide inside its border and padding).
    width: 326,
    background: "#FFF1E7",
    ref: ref("client", "Plans", "ul"),
    render: () => <TickList items={tick("Your new website, kept online", "3 posts a week, ready to post", "Small changes any time")} />,
  }),
  plain({
    id: "lists-tick-list-buy",
    surface: "phone",
    width: PHONE_BODY,
    ref: ref("client", "Buy", "ul"),
    render: () => (
      <TickList
        items={tick(
          "We move the website address into your name.",
          "We move the website to your own free Cloudflare account.",
          "We send you the files and logins.",
        )}
      />
    ),
  }),
];

// ---- Settings rows (P2-T11): admin/SettingsNumbers and admin/SettingsMsgs ----
// The Settings column is the main column less the 220 side list and 28 gap; a card inside it loses its padding and border.
const SETTINGS_COLUMN = ADMIN_MAIN - 220 - 28;

const settingRows: Story[] = [
  // A label and a control with words after it ("and 18:00").
  plain({
    id: "lists-setting-row-control",
    surface: "admin",
    width: inCard(SETTINGS_COLUMN),
    ref: ref("admin", "SettingsNumbers", 'div:has(> span:text-is("Send between"))'),
    interactive: true,
    render: () => (
      <SettingRow label="Send between">
        <WithUnit unit="and 18:00">
          <NumberField width={120} inputMode="text" ariaLabel="Start time" value="08:00" onChange={noop} />
        </WithUnit>
      </SettingRow>
    ),
  }),
  // A control with no words after it: the board still draws the 6 px gap.
  plain({
    id: "lists-setting-row-bare",
    surface: "admin",
    width: inCard(SETTINGS_COLUMN),
    ref: ref("admin", "SettingsMsgs", 'div:has(> span:text-is("Most notices to one person a day"))'),
    interactive: true,
    render: () => (
      <SettingRow label="Most notices to one person a day">
        <WithUnit>
          <NumberField ariaLabel="Most notices" value="2" onChange={noop} />
        </WithUnit>
      </SettingRow>
    ),
  }),
  // A label with a line under it, and a switch.
  plain({
    id: "lists-setting-row-note",
    surface: "admin",
    width: inCard(SETTINGS_COLUMN),
    ref: ref("admin", "SettingsMsgs", 'div:has(> span:has-text("Every screen, message and template"))'),
    interactive: true,
    render: () => (
      <SettingRow labelId="story-english" label="English" note="Every screen, message and template">
        <Switch surface="admin" labelledBy="story-english" checked onChange={noop} />
      </SettingRow>
    ),
  }),
];

export const stories: Story[] = [
  ...listRowStates,
  listRowEntrepreneur,
  ...tables,
  ...heatmaps,
  ...rows,
  ...settingRows,
  ...listRows,
  ...bubbles,
  ...titles,
  ...tickLists,
  ...coverageStories,
  ...liveStories,
];
