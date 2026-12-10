import { AdminNav } from "../../src/shells/AdminNav.tsx";
import { AdminScrimShell } from "../../src/shells/AdminScrimShell.tsx";
import { Button } from "../../src/buttons/Button.tsx";
import { CardHead } from "../../src/lists/CardHead.tsx";
import { CheckList } from "../../src/lists/CheckList.tsx";
import { Eyebrow } from "../../src/lists/Eyebrow.tsx";
import { FactRows } from "../../src/lists/FactRows.tsx";
import { VisuallyHidden } from "../../src/lists/VisuallyHidden.tsx";
import type { Story, StoryRef } from "../types.ts";
import { ADMIN_MAIN, CARD_INSET, flexWidths } from "./lists.kit.tsx";

// Parts that several screens share: the eyebrow, a card's head, label and value rows, a check list, text for screen readers
// only, and the admin page behind a dialog. Story ids start with `parts-`, so `pnpm -C packages/ui test:visual --grep parts-`
// runs this file. Each part with a drawing is compared with the element on a board that draws it; the two without one
// (visually hidden text draws nothing, the scrim page is the whole board) are for looking at and are exercised by
// test/parts.spec.ts and by the screens that use them.

function ref(board: string, selector: string): StoryRef {
  return { surface: "admin", board, selector };
}

// admin/Browser: the right column is `flex: 1 1 280px` next to a fixed 250 and a `3 1 460`, 16 apart; its card is 42 narrower.
const BROWSER_RIGHT = flexWidths(ADMIN_MAIN, 16, [
  { grow: 0, basis: 250 },
  { grow: 3, basis: 460 },
  { grow: 1, basis: 280 },
])[2];

// admin/AgentProblem: the dialog is 620 wide at most with 28 padding on each side.
const PROBLEM_CONTENT = 620 - 56;

export const stories: Story[] = [
  {
    id: "parts-eyebrow",
    surface: "admin",
    // The left column of admin/Browser is a fixed 250; the eyebrow is a flex item of its column, so it is that wide.
    width: 250,
    // On the page, not in a card: the page colour.
    background: "#FAFAFB",
    render: () => (
      <div style={{ display: "flex", flexDirection: "column" }}>
        <Eyebrow>Waiting for you</Eyebrow>
      </div>
    ),
    ref: ref("Browser", 'span:text-is("WAITING FOR YOU")'),
  },
  {
    id: "parts-card-head",
    surface: "admin",
    width: (BROWSER_RIGHT ?? 0) - CARD_INSET,
    background: "#FFFFFF",
    render: () => <CardHead eyebrow="Publisher asks">Schedule 3 posts for Royal Funeral Services?</CardHead>,
    ref: ref("Browser", 'div:has(> span:text-is("PUBLISHER ASKS"))'),
  },
  {
    id: "parts-check-list",
    surface: "admin",
    width: (BROWSER_RIGHT ?? 0) - CARD_INSET,
    background: "#FFFFFF",
    render: () => (
      <CheckList
        items={[
          { id: "page", label: "Right page", detail: "Name and page number match the client" },
          { id: "words", label: "Right words and pictures", detail: "Same as the client approved on Sunday" },
          { id: "not-there", label: "Not there already", detail: "Nothing scheduled for these days" },
        ]}
      />
    ),
    ref: ref("Browser", 'div:has(> div > span > span[role="img"][aria-label="Done"])'),
  },
  {
    id: "parts-fact-rows",
    surface: "admin",
    width: PROBLEM_CONTENT,
    background: "#FFFFFF",
    render: () => (
      <FactRows
        rows={[
          { id: "since", label: "Since", value: "Today, 10:12" },
          { id: "waiting", label: "Waiting because of it", value: "2 clients going live" },
          { id: "else", label: "Everything else", value: "Still running" },
        ]}
      />
    ),
    ref: ref("AgentProblem", 'div:has(> div > span:text-is("Since"))'),
  },
  // No ref: the text is read and never drawn. Live: the button's name is "Open Acme Hair", its visible word is "Open".
  {
    id: "parts-live-visually-hidden",
    surface: "admin",
    width: 400,
    background: "#FFFFFF",
    interactive: true,
    render: () => (
      <div style={{ padding: 16 }}>
        <Button size="admin-34" variant="secondary" href="#acme" onClick={(event) => event.preventDefault()}>
          Open
          <VisuallyHidden>Acme Hair</VisuallyHidden>
        </Button>
      </div>
    ),
  },
  // No ref: the whole page is the board, drawn by four screens whose pixel checks hold it (AddLead, NewCampaign,
  // TypeDetails, AgentProblem).
  {
    id: "parts-live-admin-scrim-shell",
    surface: "admin",
    width: 1440,
    background: "#FFFFFF",
    render: () => (
      <AdminScrimShell nav={<AdminNav active="agents" counts={{ needs: 5 }} />} minHeight={400}>
        <div style={{ width: "100%", maxWidth: 620, padding: 28, borderRadius: 20, background: "#FFFFFF" }}>A dialog on the scrim</div>
      </AdminScrimShell>
    ),
  },
];
