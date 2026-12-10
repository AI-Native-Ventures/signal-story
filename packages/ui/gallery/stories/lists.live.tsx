import { Button } from "../../src/buttons/Button.tsx";
import { HairlineRow } from "../../src/lists/HairlineRow.tsx";
import { ChatBubble } from "../../src/lists/ChatBubble.tsx";
import { ListRow } from "../../src/lists/ListRow.tsx";
import { PageTitle } from "../../src/lists/PageTitle.tsx";
import { SectionTitle } from "../../src/lists/SectionTitle.tsx";
import { Table } from "../../src/lists/Table.tsx";
import type { Story } from "../types.ts";
import { record } from "./lists.kit.tsx";

// Stories with no board ref, for test/lists.spec.ts: tab order in a table, list row activation, the heading
// levels, and the chat bubble layout rules.

const JOBS = [
  { id: "zodwa", name: "Zodwa Hair Studio" },
  { id: "royal", name: "Royal Furniture Repair" },
  { id: "bravo", name: "Bravo Upholstery" },
] as const;

const liveTable: Story = {
  id: "lists-live-table",
  surface: "admin",
  width: 900,
  background: "#FFFFFF",
  interactive: true,
  render: () => (
    <Table
      label="Live jobs"
      columns={[
        { key: "name", header: "Business", rowHeader: true },
        { key: "took", header: "Took", align: "right" },
        { key: "open", header: "Open", hideHeader: true },
        { key: "message", header: "Message", hideHeader: true, align: "right" },
      ]}
      rows={JOBS.map((job) => ({
        id: job.id,
        cells: {
          name: job.name,
          took: "3 h 50",
          open: (
            <Button size="admin-34" variant="secondary" onClick={record(`open-${job.id}`)}>
              {`Open ${job.name}`}
            </Button>
          ),
          message: (
            <Button size="admin-34" variant="secondary" onClick={record(`message-${job.id}`)}>
              {`Message ${job.name}`}
            </Button>
          ),
        },
      }))}
    />
  ),
};

const liveTableDecorativeRow: Story = {
  id: "lists-live-table-decorative-row",
  surface: "admin",
  width: 900,
  background: "#FFFFFF",
  render: () => (
    <Table
      label="Tools by agent"
      columns={[
        { key: "tool", header: "Tool", rowHeader: true },
        { key: "scout", header: "Scout" },
      ]}
      rows={[
        { id: "names", decorative: true, cells: { tool: "Tool", scout: "Scout" } },
        { id: "maps", cells: { tool: "Search Google Maps", scout: "Can use it" } },
      ]}
    />
  ),
};

const liveListRow: Story = {
  id: "lists-live-list-row",
  surface: "phone",
  width: 350,
  background: "#FFFFFF",
  interactive: true,
  render: () => (
    <div style={{ display: "flex", flexDirection: "column" }}>
      <ListRow
        href="#people"
        icon="phone"
        caption="You and 1 other person"
        onClick={(event) => {
          event.preventDefault();
          record("lists-live-list-row")();
        }}
      >
        Who can sign in
      </ListRow>
      <ListRow href="#terms" icon="file-text" disabled>
        The terms
      </ListRow>
    </div>
  ),
};

const liveListRowButton: Story = {
  id: "lists-live-list-row-button",
  surface: "phone",
  width: 350,
  background: "#FFFFFF",
  interactive: true,
  render: () => (
    <div style={{ display: "flex", flexDirection: "column" }}>
      <ListRow icon="plus" caption="They sign in with their own number" onClick={record("lists-live-list-row-button")}>
        Add a person
      </ListRow>
      <ListRow icon="file-text-2" disabled onClick={record("lists-live-list-row-button-disabled")}>
        My agreement
      </ListRow>
    </div>
  ),
};

// The row that is one link (admin Search, client Payments). Padding gives the ring room inside the story box.
const liveRowLinkAdmin: Story = {
  id: "lists-live-row-link-admin",
  surface: "admin",
  width: 600,
  background: "#FFFFFF",
  interactive: true,
  render: () => (
    <div style={{ padding: 8 }}>
      <HairlineRow as="a" href="#corner-bakery" surface="admin" padding={12} inheritText onClick={record("lists-live-row-link-admin")}>
        <span style={{ fontWeight: 700 }}>Corner Bakery</span>
        <span>Client</span>
      </HairlineRow>
    </div>
  ),
};

const liveRowLinkPhone: Story = {
  id: "lists-live-row-link-phone",
  surface: "phone",
  width: 350,
  background: "#FFFFFF",
  interactive: true,
  render: () => (
    <div style={{ padding: 8 }}>
      <HairlineRow as="a" href="#invoice" surface="phone" onClick={record("lists-live-row-link-phone")}>
        <span>25 November 2026</span>
        <span>Paid</span>
      </HairlineRow>
    </div>
  ),
};

const liveHeadings: Story = {
  id: "lists-live-headings",
  surface: "admin",
  width: 600,
  background: "#FAFAFB",
  render: () => (
    <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
      <PageTitle surface="admin">Agents</PageTitle>
      <SectionTitle>Doing now</SectionTitle>
      <SectionTitle>Latest work</SectionTitle>
    </div>
  ),
};

const LONG =
  "Two of the three photos on her Google listing show a barber shop next door. I could not find others I was sure were hers, so I stopped instead of guessing.";

const liveChat: Story = {
  id: "lists-live-chat",
  surface: "admin",
  width: 700,
  background: "#FFFFFF",
  render: () => (
    <div role="log" aria-label="Live chat" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
      <ChatBubble from="me" surface="admin">
        Short question from me
      </ChatBubble>
      <ChatBubble from="them" surface="admin">
        {LONG}
      </ChatBubble>
      <ChatBubble from="agent" surface="admin" label="Designer">
        Short answer
      </ChatBubble>
      <ChatBubble from="me" surface="admin" label="You">
        {LONG}
      </ChatBubble>
    </div>
  ),
};

const liveChatTime: Story = {
  id: "lists-live-chat-time",
  surface: "phone",
  width: 350,
  background: "#FFFFFF",
  render: () => (
    <div role="log" aria-label="Live chat with times" style={{ display: "flex", flexDirection: "column", gap: 16 }}>
      <ChatBubble from="them" surface="phone" time="08:05" dateTime="2026-12-08T08:05">
        Hi Thabo. Can I get a page for my second branch?
      </ChatBubble>
      <ChatBubble from="me" surface="phone" time="09:33" dateTime="2026-12-08T09:33">
        {LONG}
      </ChatBubble>
    </div>
  ),
};

export const liveStories: Story[] = [
  liveTable,
  liveTableDecorativeRow,
  liveListRow,
  liveListRowButton,
  liveRowLinkAdmin,
  liveRowLinkPhone,
  liveHeadings,
  liveChat,
  liveChatTime,
];
