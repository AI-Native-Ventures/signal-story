import { type ReactElement, type ReactNode, useEffect, useRef, useState } from "react";
import { Button } from "../../src/buttons/Button.tsx";
import { TextLink } from "../../src/buttons/TextLink.tsx";
import { ChoicePill } from "../../src/choices/ChoicePill.tsx";
import { Card } from "../../src/surfaces/Card.tsx";
import { EmptyState } from "../../src/surfaces/EmptyState.tsx";
import { Lane, QueueCard } from "../../src/surfaces/Lane.tsx";
import { Modal, ModalSurface } from "../../src/surfaces/Modal.tsx";
import { Notice } from "../../src/surfaces/Notice.tsx";
import { Panel } from "../../src/surfaces/Panel.tsx";
import { StatTile } from "../../src/surfaces/StatTile.tsx";
import type { Story } from "../types.ts";
import { coverageStories } from "./surfaces.coverage.tsx";
import {
  Bar,
  DayFigure,
  EarningsContent,
  ModalField,
  NoticeText,
  QuickRow,
  SheetStep,
  SummaryRow,
  LogoWord,
  sheetList,
} from "./surfaces.content.tsx";

// Surfaces family (inventory 2.12): cards, lanes, stat tiles, panels, notices, modal, empty states.
// Story ids all start with `surfaces-`, so `pnpm -C packages/ui test:visual --grep surfaces` runs this family.
//
// component-states.json draws no state for these components (the only card states there are the card links of
// Task 10), so every story with a ref is a variant story: one per variant, compared with the element on its
// example board. Stories with no ref (`surfaces-live-*`, `surfaces-notice-tones`) are for the interaction tests.
//
// Widths. A story's width is the width of the board element. Where the board gets it from a column rule, the
// number below is that rule worked out, not a measurement of text: admin pages are 1440 - 232 (nav) - 2 x 32
// (padding) = 1144 wide, phone bodies are 390 - 2 x 20 = 350. Notes beside each width give the rule. No story
// pins a size that comes from text: heights always come from the text itself.

const PAGE = "#FAFAFB";
const WHITE = "#FFFFFF";
const SCRIM_ADMIN = "#D9D9DE";
const noop = () => {};

/** Admin content column: 1440 - 232 - 64. */
const ADMIN_MAIN = 1144;
/** Phone body: 390 - 2 x 20. */
const PHONE_BODY = 350;
/** admin/Main: two columns `flex: 3 1 560` and `flex: 1 1 300` with a 16 gap split 1144 into 761 and 367. */
const MAIN_SIDE = 367;
/** admin/Outreach: five lanes `flex: 1 1 178` with a 12 gap, (1144 - 4 x 12) / 5 = 219.2, rounded down to 1/64. */
const LANE = 219.1875;
/** admin/Previews: six lanes `flex: 1 1 200` plus 24 padding (content-box) wrap four to a row in 1144, (1144 - 3 x 12) / 4. */
const LANE_PREVIEWS = 277;
/** The sixth Previews lane wraps to a second row beside the fifth, so it grows to (1144 - 12) / 2. */
const LANE_PREVIEWS_LAST = 566;
/** admin/Client: four tiles `flex: 1 1 200` with a 16 gap, (1144 - 3 x 16) / 4. */
const STAT_ROW = 274;
/** An admin modal: `max-width: 620` (the token) in a wider page. Inside it, content is 620 - 2 x 28. */
const MODAL = 620;
const MODAL_CONTENT = 564;

type Place = "admin" | "phone";

function story(
  id: string,
  surface: Place,
  width: number,
  background: string,
  ref: Story["ref"],
  render: () => ReactElement,
  extra: Partial<Story> = {},
): Story {
  return { id: `surfaces-${id}`, surface, width, background, ref, render, ...extra };
}

// ---------------------------------------------------------------------------------------------------------
// Card

const quickActions = story(
  "card-section",
  "admin",
  MAIN_SIDE,
  PAGE,
  { surface: "admin", board: "Main", selector: 'section:has(h2:text("Quick actions"))' },
  () => (
    <Card title="Quick actions">
      <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
        <QuickRow>Find more businesses</QuickRow>
        <QuickRow>Add an entrepreneur</QuickRow>
        <QuickRow>Change a price or template</QuickRow>
      </div>
    </Card>
  ),
  { interactive: true },
);

const authCard = story(
  "card-auth",
  "admin",
  400,
  PAGE,
  { surface: "admin", board: "SignInSent", selector: "section" },
  () => (
    <Card variant="auth">
      <LogoWord />
      <h1 style={{ margin: 0, fontSize: 28, lineHeight: "34px", fontWeight: 700, letterSpacing: "-0.01em" }}>Check your email</h1>
      <p style={{ margin: 0, fontSize: 15, lineHeight: "22px", color: "#0B0B0E" }}>
        We sent a sign-in link to <b>ada@example.com</b>. It works for 15 minutes.
      </p>
      <div style={{ display: "flex", alignItems: "center", gap: 16 }}>
        <Button size="admin-34" variant="secondary" href="#again">
          Send again
        </Button>
        <TextLink href="#other">Use a different email</TextLink>
      </div>
    </Card>
  ),
  { interactive: true },
);

const darkCard = story(
  "card-dark",
  "admin",
  ADMIN_MAIN,
  PAGE,
  { surface: "admin", board: "Outreach", selector: 'section[style*="background: #0B0B0E"]' },
  () => (
    <Card variant="dark">
      <div style={{ flex: "1 1 220px", display: "flex", flexDirection: "column", gap: 4 }}>
        <span style={{ fontSize: 13, fontWeight: 600, color: "#C9C9D1" }}>Today</span>
        <span
          style={{
            fontSize: "var(--ss-type-day-total-size)",
            lineHeight: "var(--ss-type-day-total-line-height)",
            fontWeight: "var(--ss-type-day-total-weight)",
          }}
        >
          30 <span style={{ fontSize: 16, fontWeight: 600, color: "#C9C9D1" }}>of 60 offers sent</span>
        </span>
      </div>
      <div style={{ flex: "3 1 420px", display: "flex", flexWrap: "wrap", gap: 28 }}>
        <DayFigure value="14" caption="replied" />
        <DayFigure value="4" caption="said Build it" />
        <DayFigure value="13%" caption="of offers say Build it" />
        <DayFigure value="2" caption="said no thanks" />
        <DayFigure value="Green" caption="quality on both numbers" />
      </div>
    </Card>
  ),
);

// ---------------------------------------------------------------------------------------------------------
// Lane

// One recipe: the Outreach lane (admin/Pipeline and, since board batch 2, the six admin/Previews lanes draw it too).
const lane = story(
  "lane",
  "admin",
  LANE,
  PAGE,
  { surface: "admin", board: "Outreach", selector: 'section:has(h2:text("Next to send"))' },
  () => (
    <Lane
      title="Next to send"
      count={32}
      more={{
        label: "29 more",
        href: "#more",
        // Counts the clicks on window so test/surfaces.spec.ts can prove the link is wired to `more.onClick`.
        onClick: (event) => {
          event.preventDefault();
          const w = window as unknown as { __ssLane?: { more: number } };
          w.__ssLane = { more: (w.__ssLane?.more ?? 0) + 1 };
        },
      }}
    >
      <QueueCard href="#a" title="Sunrise Upholstery" subtitle="Upholstery, Soweto" footer={<span>Tomorrow 08:00</span>} />
      <QueueCard href="#b" title="Bongani Re-covers" subtitle="Upholstery, Tembisa" footer={<span>Tomorrow 08:04</span>} />
      <QueueCard href="#c" title="Lindiwe Tailoring" subtitle="Tailor, Vosloorus" footer={<span>Tomorrow 08:09</span>} />
    </Lane>
  ),
  { interactive: true },
);

const lanePreviews = story(
  "lane-previews",
  "admin",
  LANE_PREVIEWS,
  PAGE,
  { surface: "admin", board: "Previews", selector: 'section:has(h2:text-is("Building"))' },
  () => (
    <Lane title="Building" count={2} dot="info">
      <QueueCard href="#a" title="Mpho Catering" subtitle="Catering, Soweto" footer={<span>Started 09:14</span>} />
      <QueueCard href="#b" title="Jozi Glass" subtitle="Glass fitting, Tembisa" footer={<span>Started 09:40</span>} />
    </Lane>
  ),
  { interactive: true },
);

const lanePreviewsChange = story(
  "lane-previews-change",
  "admin",
  LANE_PREVIEWS_LAST,
  PAGE,
  { surface: "admin", board: "Previews", selector: 'section:has(h2:text-is("Change asked"))' },
  () => (
    <Lane title="Change asked" count={1} dot="accent">
      <QueueCard href="#a" title="Sizwe Auto Trim" subtitle="Auto trimmer, Soweto" footer={<span>Wants own photos</span>} />
    </Lane>
  ),
  { interactive: true },
);

// ---------------------------------------------------------------------------------------------------------
// Stat tile

const statTile = story(
  "stat-tile",
  "admin",
  STAT_ROW,
  PAGE,
  { surface: "admin", board: "Client", selector: 'section:has(> span:text("Pays a month"))' },
  () => <StatTile label="Pays a month" value="R1,000" />,
);

const statTileCaption = story(
  "stat-tile-caption",
  "admin",
  370.65625,
  PAGE,
  { surface: "admin", board: "Main", selector: 'section:has(> span:text("Paying clients"))', nth: 0 },
  () => (
    <StatTile label="Paying clients" value="42" caption="Goal: 500. 9 joined this month.">
      <Bar percent="8.4%" track="#F4F4F6" label="42 of 500 clients" />
    </StatTile>
  ),
);

const statTileDark = story(
  "stat-tile-dark",
  "admin",
  MAIN_SIDE,
  PAGE,
  { surface: "admin", board: "Main", selector: 'section:has(> span:text("The road to 500"))' },
  () => (
    <StatTile
      tone="dark"
      label="The road to 500"
      value="42"
      valueSuffix="of 500 clients"
      caption="458 to go. 9 joined this month, 1 left."
      captionLast
    >
      <Bar percent="8.4%" track="#2A2A35" label="42 of 500" />
    </StatTile>
  ),
);

const statTileAttention = story(
  "stat-tile-attention",
  "admin",
  MAIN_SIDE,
  PAGE,
  { surface: "admin", board: "Main", selector: 'section[style*="background: #FFF1E7"]' },
  () => (
    <StatTile
      tone="attention"
      label="Add-ons"
      value="R2,500"
      valueSuffix="a month"
      caption="5 of 42 clients have an add-on. The most popular is We post for you."
    >
      <TextLink href="#none-yet">See who has none yet</TextLink>
    </StatTile>
  ),
  { interactive: true },
);

// ---------------------------------------------------------------------------------------------------------
// Panel

const panelAdminRow = story(
  "panel-admin-row",
  "admin",
  MODAL_CONTENT,
  WHITE,
  { surface: "admin", board: "Invite", selector: 'div[style*="padding: 12px 14px; border-radius: 12px; background: #F4F4F6"]' },
  () => (
    <Panel surface="admin" layout="row">
      <span style={{ display: "flex", flexDirection: "column" }}>
        <span style={{ fontSize: 13, fontWeight: 700, color: "#4B4B54" }}>Apply page, open to anyone</span>
        <span style={{ fontSize: 15, fontWeight: 700 }}>signalstory.co.za/join</span>
      </span>
      <Button size="admin-34" variant="secondary" href="#copy">
        Copy link
      </Button>
    </Panel>
  ),
  { interactive: true },
);

/** admin/Main: the column is 761 wide (1144 - 16 - MAIN_SIDE); inside its card (20 padding, 1 border) the row is 719. */
const STAT_PANEL_ROW = 719;

// The board's tiles are the items of a wrapping flex row (`flex: 1 1 130px`), so their size follows the row. The
// story draws that row with the same rule and the same text, and the ref is the row.
const panelAdminStack = story(
  "panel-admin-stack",
  "admin",
  STAT_PANEL_ROW,
  WHITE,
  { surface: "admin", board: "Main", selector: 'div:has(> div > span:text("new chats sent today"))' },
  () => (
    <div style={{ display: "flex", flexWrap: "wrap", gap: 10 }}>
      {(
        [
          ["30 of 60", "new chats sent today", "#0B0B0E"],
          ["Green", "quality rating", "#2F5A1F"],
          ["14", "replies today", "#0B0B0E"],
          ["2", "blocked or reported this week", "#0B0B0E"],
          ["11", "opted out this week", "#0B0B0E"],
        ] as const
      ).map(([value, caption, colour]) => (
        <div key={caption} style={{ flex: "1 1 130px", minWidth: 0, display: "flex" }}>
          <Panel surface="admin" gap={2} fill>
            <span style={{ fontSize: 22, lineHeight: "28px", fontWeight: 700, color: colour }}>{value}</span>
            <span style={{ fontSize: 13, lineHeight: "18px", color: "#4B4B54" }}>{caption}</span>
          </Panel>
        </div>
      ))}
    </div>
  ),
);

/** admin/Outreach: two panels `flex: 1 1 260` in the 1144 column with a 12 gap, (1144 - 12) / 2. */
const OUTLINED_PAIR = 566;

const panelAdminOutlined = story(
  "panel-admin-outlined",
  "admin",
  OUTLINED_PAIR,
  PAGE,
  { surface: "admin", board: "Outreach", selector: 'div[style*="gap: 8px; padding: 14px 16px; border-radius: 12px"]', nth: 0 },
  () => (
    <Panel surface="admin" tone="outlined" gap={8}>
      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
        <span style={{ fontSize: 15, fontWeight: 700 }}>
          Number 1 <span style={{ fontWeight: 500, color: "#4B4B54" }}>Signal Story</span>
        </span>
        <span
          style={{
            flex: "none",
            padding: "3px 10px",
            borderRadius: 8,
            background: "#DDEEF4",
            fontSize: 13,
            fontWeight: 700,
            color: "#0B4F66",
            whiteSpace: "nowrap",
          }}
        >
          Cap reached
        </span>
      </div>
      <Bar percent="100.0%" track="#F4F4F6" label="30 of 30 today" />
      <span style={{ fontSize: 13, color: "#4B4B54" }}>30 of 30 today</span>
    </Panel>
  ),
);

const panelAdminDashed = story(
  "panel-admin-dashed",
  "admin",
  ADMIN_MAIN,
  PAGE,
  { surface: "admin", board: "Campaign", selector: 'div[style*="dashed"]' },
  () => (
    <Panel surface="admin" tone="dashed" layout="row">
      <span style={{ fontSize: 16, fontWeight: 700 }}>Widen this search</span>
      <div style={{ display: "flex", flexWrap: "wrap", gap: 8 }}>
        <ChoicePill surface="admin" selected={false} onChange={noop}>
          Auto trimmers
        </ChoicePill>
        <ChoicePill surface="admin" selected={false} onChange={noop}>
          Furniture repair
        </ChoicePill>
        <ChoicePill surface="admin" selected={false} onChange={noop}>
          Curtains and blinds
        </ChoicePill>
        <Button size="admin-34" variant="secondary" href="#new">
          New campaign with these
        </Button>
      </div>
    </Panel>
  ),
  { interactive: true },
);

const panelPhone = story(
  "panel-phone",
  "phone",
  PHONE_BODY,
  WHITE,
  { surface: "client", board: "AddConfirm", selector: 'div[style*="background: #F4F4F6"][style*="padding: 16px"]' },
  () => (
    <Panel surface="phone" gap={8}>
      <SummaryRow label="Today, for 8 to 25 December" value="R300" bold />
      <SummaryRow label="From 25 December" value="R500 a month more" />
      <SummaryRow label="Your new monthly payment" value="R1,000" />
      <SummaryRow label="Paying with" value="Card ending 4821" />
    </Panel>
  ),
);

const panelPhoneOutlined = story(
  "panel-phone-outlined",
  "phone",
  PHONE_BODY,
  WHITE,
  { surface: "client", board: "AddOns", selector: 'div[style*="padding: 14px 16px; border-radius: 16px; border: 1.5px solid #E2E2E7"]', nth: 0 },
  () => (
    <Panel surface="phone" tone="outlined">
      <div style={{ flex: 1, minWidth: 0, display: "flex", flexDirection: "column", gap: 2 }}>
        <span style={{ fontSize: 17, lineHeight: "24px", fontWeight: 700 }}>We post for you</span>
        <span style={{ fontSize: 14, lineHeight: "20px", color: "#4B4B54" }}>We put every post up for you.</span>
        <span style={{ fontSize: 15, lineHeight: "22px", fontWeight: 700, marginTop: 2 }}>R500 a month</span>
      </div>
      <div style={{ flex: "none" }}>
        <Button size="phone-44" variant="secondary" href="#add">
          Add
        </Button>
      </div>
    </Panel>
  ),
  { interactive: true },
);

const panelPhoneHero = story(
  "panel-phone-hero",
  "phone",
  PHONE_BODY,
  WHITE,
  { surface: "entrepreneur", board: "Earn", selector: 'div[style*="height: 204px"]' },
  () => (
    <Panel surface="phone" tone="hero">
      <EarningsContent />
    </Panel>
  ),
);

// ---------------------------------------------------------------------------------------------------------
// Notice

const noticeAdminAttention = story(
  "notice-admin-attention",
  "admin",
  MODAL_CONTENT,
  WHITE,
  { surface: "admin", board: "AddLead", selector: 'div[style*="background: #FFF1E7; border: 1px solid #FFD2B0"]' },
  () => (
    <Notice tone="attention" surface="admin" layout="row">
      <span style={{ fontSize: 14, fontWeight: 600 }}>This business already exists in Leads.</span>
      <TextLink href="#lead">Open the existing record</TextLink>
    </Notice>
  ),
  { interactive: true },
);

const noticeAdminDanger = story(
  "notice-admin-danger",
  "admin",
  ADMIN_MAIN,
  PAGE,
  { surface: "admin", board: "Agent", selector: 'div[style*="background: #FDECEC; border: 1px solid #8E1B1B"]' },
  () => (
    <Notice tone="danger" surface="admin" layout="row">
      <span style={{ fontSize: 15, fontWeight: 700, color: "#8E1B1B" }}>
        Held back Zodwa Hair Studio: the photos do not match the business.
      </span>
      <Button size="admin-34" variant="secondary" href="#open">
        Open
      </Button>
    </Notice>
  ),
  { interactive: true },
);

const noticeAdminBar = story(
  "notice-admin-bar",
  "admin",
  ADMIN_MAIN,
  PAGE,
  { surface: "admin", board: "AgentRules", selector: 'div[style*="padding: 14px 18px; border-radius: 14px; background: #0B0B0E"]' },
  () => (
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
  ),
  { interactive: true },
);

const noticePhoneDanger = story(
  "notice-phone-danger",
  "phone",
  PHONE_BODY,
  WHITE,
  { surface: "client", board: "HomeFailed", selector: 'div[style*="background: #FDECEC"]' },
  () => (
    <Notice tone="danger" surface="phone" title="Your payment didn't go through">
      <NoticeText>Your website is still up. We try your card again in 3 days.</NoticeText>
      <Button size="phone-56" variant="primary" href="#fix">
        Fix my payment
      </Button>
    </Notice>
  ),
  { interactive: true },
);

const noticePhoneSuccess = story(
  "notice-phone-success",
  "phone",
  PHONE_BODY,
  WHITE,
  { surface: "client", board: "Home", selector: 'div[style*="background: #EAF6E3"]' },
  () => (
    <Notice tone="success" surface="phone" title="Your website is live">
      <span style={{ fontSize: 20, lineHeight: "26px", fontWeight: 700 }}>kasicoals.co.za</span>
      <Button size="phone-44" variant="secondary" fullWidth onClick={noop}>
        Open my website
      </Button>
    </Notice>
  ),
  { interactive: true },
);

const noticePhoneSuccessRow = story(
  "notice-phone-success-row",
  "phone",
  PHONE_BODY,
  WHITE,
  { surface: "entrepreneur", board: "Brief", selector: 'div[style*="background: #EAF6E3"]' },
  () => (
    <Notice tone="success" surface="phone" layout="row">
      <span style={{ fontSize: 15, fontWeight: 600, color: "#2F5A1F" }}>If she pays, you earn</span>
      <span style={{ fontSize: 17, fontWeight: 700, color: "#2F5A1F" }}>R50 a month</span>
    </Notice>
  ),
);

const noticePhoneAttention = story(
  "notice-phone-attention",
  "phone",
  PHONE_BODY,
  WHITE,
  { surface: "entrepreneur", board: "Trial", selector: 'div[style*="background: #FFF1E7; border: 1px solid #FFD2B0"]' },
  () => (
    <Notice tone="attention" surface="phone">
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline" }}>
        <span style={{ fontSize: 17, fontWeight: 700 }}>Trial calls</span>
        <span style={{ fontSize: 15, fontWeight: 700 }}>3 of 5</span>
      </div>
      <Bar percent="60%" track="#FFFFFF" label="3 of 5 trial calls" />
      <NoticeText>We check how these go. After 5 you get your full list.</NoticeText>
    </Notice>
  ),
);

const noticePhoneAttentionBrand = story(
  "notice-phone-attention-brand",
  "phone",
  PHONE_BODY,
  WHITE,
  { surface: "client", board: "Brand", selector: 'div[style*="background: #FFF1E7; border: 1px solid #FFD2B0"]' },
  () => (
    <Notice tone="attention" surface="phone">
      <span style={{ fontSize: 17, lineHeight: "24px", fontWeight: 700 }}>Want a new logo and look?</span>
      <NoticeText>A full rebrand comes with the R1,500 plan, along with a post every day.</NoticeText>
      <Button size="phone-56" variant="primary" fullWidth href="#plan">
        See the R1,500 plan
      </Button>
    </Notice>
  ),
  { interactive: true },
);

const noticePhoneInfo = story(
  "notice-phone-info",
  "phone",
  PHONE_BODY,
  WHITE,
  { surface: "entrepreneur", board: "ClientCare", selector: 'div[style*="background: #DDEEF4"]' },
  () => (
    <Notice tone="info" surface="phone">
      <div style={{ display: "flex", justifyContent: "space-between", gap: 10 }}>
        <span style={{ fontSize: 13, fontWeight: 700, color: "#0B4F66" }}>SHE ASKED, 3 HOURS AGO</span>
      </div>
      <span style={{ fontSize: 17, lineHeight: "24px", fontWeight: 600 }}>Can I get a page for my second branch?</span>
      <div style={{ display: "flex", gap: 8 }}>
        <div style={{ flex: 1, minWidth: 0, display: "flex" }}>
          <Button size="phone-56" variant="secondary" fullWidth onClick={noop}>
            Call her
          </Button>
        </div>
        <div style={{ flex: 1, minWidth: 0, display: "flex" }}>
          <Button size="phone-56" variant="primary" fullWidth href="#reply">
            Reply
          </Button>
        </div>
      </div>
    </Notice>
  ),
  { interactive: true },
);

// ---------------------------------------------------------------------------------------------------------
// Modal

const modalAdmin = story(
  "modal-admin",
  "admin",
  MODAL,
  SCRIM_ADMIN,
  { surface: "admin", board: "AddLead", selector: 'section[style*="box-shadow"]' },
  () => (
    <ModalSurface
      surface="admin"
      eyebrow="Add lead"
      title="Add a business to Leads."
      footer={
        <>
          <Button size="admin-34" variant="secondary" href="#cancel">
            Cancel
          </Button>
          <Button size="admin-40" variant="primary" href="#add">
            Add lead
          </Button>
        </>
      }
    >
      <div style={{ display: "flex", flexWrap: "wrap", gap: 14 }}>
        <ModalField id="a1" label="Business name" value="Bravo Upholstery" />
        <ModalField id="a2" label="Contact name" value="Vusi" />
        <ModalField id="a3" label="WhatsApp number" value="071 555 0133" />
        <ModalField id="a4" label="Email" optional />
        <ModalField id="a5" label="Website" optional />
        <ModalField id="a6" label="Industry" value="Upholstery" />
        <ModalField id="a7" label="Location" value="Soweto" />
      </div>
      <Notice tone="attention" surface="admin" layout="row">
        <span style={{ fontSize: 14, fontWeight: 600 }}>This business already exists in Leads.</span>
        <TextLink href="#lead">Open the existing record</TextLink>
      </Notice>
    </ModalSurface>
  ),
  { interactive: true },
);

const modalSheet = story(
  "modal-sheet",
  "phone",
  390,
  "#686869",
  { surface: "entrepreneur", board: "HelpSheet", selector: 'div[style*="radius: 22px 22px 0 0"]' },
  () => (
    <ModalSurface
      surface="phone"
      title="Reading a call brief"
      onClose={noop}
    >
      <ol style={sheetList}>
        <SheetStep n={1} title="The tag at the top" text="Why this business needs a person now." />
        <SheetStep n={2} title="What to say" text="Three points written for this owner. Use your own words." />
        <SheetStep n={3} title="If she pays, you earn" text="Your share, every month she stays." />
      </ol>
      <div style={{ display: "flex" }}>
        <Button size="phone-44" variant="secondary" fullWidth href="#guide">
          Open the full guide
        </Button>
      </div>
    </ModalSurface>
  ),
  { interactive: true },
);

// ---------------------------------------------------------------------------------------------------------
// Empty state. On the boards the empty state is `flex: 1` in a phone page, so its height is what is left under
// the fixed-height bars above and below it. `fill` reproduces that parent: a column of the same height, worked
// out from the page rule (844 tall, 56 + 1 top bar, 64 + 1 tab bar, 20 body padding, 32 title, 16 gap, 48 tabs).

const PAGE_BOTTOM = 844 - 65;
function fill(top: number, node: ReactNode): ReactElement {
  return <div style={{ display: "flex", flexDirection: "column", height: PAGE_BOTTOM - top }}>{node}</div>;
}

const emptyCalls = story(
  "empty-calls",
  "phone",
  PHONE_BODY,
  WHITE,
  { surface: "entrepreneur", board: "CallsEmpty", selector: 'div[style*="justify-content: center; gap: 12px; text-align: center"]' },
  () =>
    fill(
      189,
      <EmptyState
        icon="phone"
        title="No calls right now"
        description="We message you when one lands. Most arrive before 10:00."
        action={
          <Button size="phone-56" variant="primary" fullWidth href="#link">
            Bring in a business
          </Button>
        }
      />,
    ),
  { interactive: true },
);

const emptyClients = story(
  "empty-clients",
  "phone",
  PHONE_BODY,
  WHITE,
  { surface: "entrepreneur", board: "ClientsEmpty", selector: 'div[style*="justify-content: center; gap: 12px; text-align: center"]' },
  () =>
    fill(
      125,
      <EmptyState
        icon="users"
        title="No clients yet"
        description="A business shows here once it pays after your call."
        action={
          <Button size="phone-56" variant="primary" fullWidth href="#calls">
            Go to my calls
          </Button>
        }
      />,
    ),
  { interactive: true },
);

const emptyEarn = story(
  "empty-earn",
  "phone",
  PHONE_BODY,
  WHITE,
  { surface: "entrepreneur", board: "EarnEmpty", selector: 'div[style*="justify-content: center; gap: 12px; text-align: center"]' },
  () =>
    fill(
      390,
      <EmptyState
        icon="card"
        title="Your first client starts this"
        description="10% a month for each step you win."
        action={
          <Button size="phone-56" variant="primary" fullWidth href="#calls">
            Go to my calls
          </Button>
        }
      />,
    ),
  { interactive: true },
);

// ---------------------------------------------------------------------------------------------------------
// Stories with no board ref: the interaction tests drive these.

/** A page with an opener button and a live modal. Counts closes in `window.__ssModal`. */
declare global {
  interface Window {
    __ssModal?: { closed: number };
  }
}

function LiveModal({ surface }: { surface: "admin" | "phone" }) {
  const [open, setOpen] = useState(false);
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 12, padding: 20 }}>
      <button type="button" id="before">
        Before
      </button>
      <button type="button" id="opener" onClick={() => setOpen(true)}>
        Open the dialog
      </button>
      <a href="#after" id="after">
        After
      </a>
      <Modal
        open={open}
        surface={surface}
        title="Add a business"
        eyebrow="Add lead"
        onClose={() => {
          window.__ssModal = { closed: (window.__ssModal?.closed ?? 0) + 1 };
          setOpen(false);
        }}
        footer={
          <>
            <button type="button" id="cancel" onClick={() => setOpen(false)}>
              Cancel
            </button>
            <button type="button" id="save" onClick={() => setOpen(false)}>
              Save
            </button>
          </>
        }
      >
        <input id="name" aria-label="Business name" type="text" />
        <p id="blurb">Pick a name people know.</p>
      </Modal>
    </div>
  );
}

declare global {
  interface Window {
    /** Lets a test do what a parent does without a click: close or unmount modals that sit under another one. */
    __ssLab?: {
      setA: (open: boolean) => void;
      setB: (open: boolean) => void;
      setMounted: (mounted: boolean) => void;
      closes: { a: number; b: number };
    };
  }
}

/**
 * Four siblings of the gallery root, set up before any modal opens: one already `aria-hidden="true"`, one with
 * `aria-hidden="false"`, one already `inert`, and a plain one. A modal must leave the first three as it found them.
 */
function useBodySiblings() {
  useEffect(() => {
    const made: HTMLElement[] = [];
    const add = (id: string, setup: (el: HTMLElement) => void) => {
      const el = document.createElement("div");
      el.id = id;
      el.textContent = id;
      setup(el);
      document.body.append(el);
      made.push(el);
    };
    add("pre-hidden", (el) => el.setAttribute("aria-hidden", "true"));
    add("pre-false", (el) => el.setAttribute("aria-hidden", "false"));
    add("pre-inert", (el) => {
      el.inert = true;
    });
    add("plain", () => {});
    return () => {
      for (const el of made) el.remove();
    };
  }, []);
}

/**
 * Two modals, B opened from inside A, and the body siblings above. `window.__ssLab` closes or unmounts them from
 * outside, as a parent would on a route change.
 */
function ModalLab() {
  useBodySiblings();
  const [a, setA] = useState(false);
  const [b, setB] = useState(false);
  const [mounted, setMounted] = useState(true);
  const closes = useRef({ a: 0, b: 0 });
  useEffect(() => {
    window.__ssLab = { setA, setB, setMounted, closes: closes.current };
    return () => {
      window.__ssLab = undefined;
    };
  }, []);
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 12, padding: 20 }}>
      <button type="button" id="open-a" onClick={() => setA(true)}>
        Open A
      </button>
      {mounted ? (
        <>
          <Modal
            open={a}
            title="Modal A"
            onClose={() => {
              closes.current.a += 1;
              setA(false);
            }}
          >
            <button type="button" id="open-b" onClick={() => setB(true)}>
              Open B
            </button>
            <input id="a-field" aria-label="A field" type="text" />
          </Modal>
          <Modal
            open={b}
            title="Modal B"
            onClose={() => {
              closes.current.b += 1;
              setB(false);
            }}
          >
            <input id="b-field" aria-label="B field" type="text" />
            <button type="button" id="b-last">
              B last
            </button>
          </Modal>
        </>
      ) : null}
    </div>
  );
}

/** One of each tone, so a test can read what a screen reader would. */
function Tones() {
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
      <Notice tone="danger" surface="phone" title="Your payment didn't go through">
        <NoticeText>We try again in 3 days.</NoticeText>
      </Notice>
      <Notice tone="attention" surface="phone">
        <NoticeText>Three trial calls left.</NoticeText>
      </Notice>
      <Notice tone="success" surface="phone" title="Your website is live">
        <NoticeText>kasicoals.co.za</NoticeText>
      </Notice>
      <Notice tone="info" surface="phone">
        <NoticeText>She asked a question.</NoticeText>
      </Notice>
    </div>
  );
}

const liveAdmin: Story = {
  id: "surfaces-live-modal-admin",
  surface: "admin",
  width: 600,
  background: WHITE,
  render: () => <LiveModal surface="admin" />,
  interactive: true,
};

const livePhone: Story = {
  id: "surfaces-live-modal-phone",
  surface: "phone",
  width: 350,
  background: WHITE,
  render: () => <LiveModal surface="phone" />,
  interactive: true,
};

const lab: Story = {
  id: "surfaces-live-modal-lab",
  surface: "admin",
  width: 600,
  background: WHITE,
  render: () => <ModalLab />,
  interactive: true,
};

const tones: Story = {
  id: "surfaces-notice-tones",
  surface: "phone",
  width: PHONE_BODY,
  background: WHITE,
  render: () => <Tones />,
};

export const stories: Story[] = [
  quickActions,
  authCard,
  darkCard,
  lane,
  lanePreviews,
  lanePreviewsChange,
  statTile,
  statTileCaption,
  statTileDark,
  statTileAttention,
  panelAdminRow,
  panelAdminStack,
  panelAdminOutlined,
  panelAdminDashed,
  panelPhone,
  panelPhoneOutlined,
  panelPhoneHero,
  noticeAdminAttention,
  noticeAdminDanger,
  noticeAdminBar,
  noticePhoneDanger,
  noticePhoneSuccess,
  noticePhoneSuccessRow,
  noticePhoneAttention,
  noticePhoneAttentionBrand,
  noticePhoneInfo,
  modalAdmin,
  modalSheet,
  emptyCalls,
  emptyClients,
  emptyEarn,
  liveAdmin,
  livePhone,
  lab,
  tones,
  ...coverageStories,
];
