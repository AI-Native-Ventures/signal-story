import { type ReactElement, useState } from "react";
import { Button } from "../../src/buttons/Button.tsx";
import { AgentTarget } from "../../src/frames/AgentTarget.tsx";
import { BrowserBanner } from "../../src/frames/BrowserBanner.tsx";
import { BrowserFrame, BrowserPage, BrowserStrip } from "../../src/frames/BrowserFrame.tsx";
import { CoachMark, CoachMarkCard } from "../../src/frames/CoachMark.tsx";
import { DayBars } from "../../src/frames/DayBars.tsx";
import { LineChart } from "../../src/frames/LineChart.tsx";
import { MonthBars } from "../../src/frames/MonthBars.tsx";
import { PostPreviewCard } from "../../src/frames/PostPreviewCard.tsx";
import { Icon } from "../../src/icons/Icon.tsx";
import { ThumbPlaceholder } from "../../src/surfaces/Thumb.tsx";
import {
  WhatsAppBubble,
  WhatsAppDate,
  WhatsAppHeader,
  WhatsAppMock,
} from "../../src/frames/WhatsAppMock.tsx";
import { AgentPortrait } from "../../src/status/AgentPortrait.tsx";
import type { Story } from "../types.ts";

// Frames and overlays family (coverage task C3): charts, the agent's browser frame, the coach mark and the
// WhatsApp mock. Story ids all start with `frames-`, so `test:visual --grep frames-` runs this family.
//
// Widths. A story's width is the width of the board element, worked out from the board's own layout rule and not
// measured on one machine (R16). The admin content column is 1440 - 232 (nav) - 2 x 32 (padding) = 1144 wide.
// Each rule below says how the flex rows of its board split that 1144.
//
// The whole Browser and BrowserHandoff frames are exact since board batch 2 (the banner buttons are white and the
// 40 high primary is padded 16), so the banner geometry needs no computed-style stand-in.

const WHITE = "#FFFFFF";
/** The phone cover (rgba(11,11,14,0.62)) over a white page, for the corners of the coach card. */
const COVERED = "#686869";
const WALLPAPER = "#ECE5DD";

/** admin/Agent: the right column `flex: 1 1 320`, the left `flex: 2 1 560`: 560 + (1128 - 880) x 2/3 = 725.328125, less card padding and border (2 x 21). */
const AGENT_BARS = 683.328125;
/** admin/Payments: `flex: 3 1 520` beside `flex: 2 1 340`: 520 + (1128 - 860) x 3/5 = 680.796875, less 2 x 21. */
const PAYMENTS_BARS = 638.796875;
/** admin/Main: a full-width card: 1144 less 2 x 21. */
const MAIN_LINE = 1102;
/** admin/BrowserHandoff: `flex: 3 1 520` beside `flex: 1 1 300`: 520 + (1128 - 820) x 3/4 = 751. */
const HANDOFF_FRAME = 751;
/** admin/Browser: a 250 column, then `flex: 3 1 460` beside `flex: 1 1 280`: 460 + (1112 - 250 - 740) x 3/4 = 551.5. */
const BROWSER_FRAME = 551.5;
/** Inside a frame: its width less the 1px border on each side. */
const inner = (frame: number) => frame - 2;
/** Phone body: 390 - 2 x 20. */
const PHONE_BODY = 350;
/** The wallpaper's chat column: 390 - 2 x 14. */
const CHAT = 362;

const noop = () => {};

const q = (s: string) => s.replaceAll('"', '\\"');

function story(
  id: string,
  surface: Story["surface"],
  width: number,
  background: string,
  ref: Story["ref"],
  render: () => ReactElement,
  extra: Partial<Story> = {},
): Story {
  return { id: `frames-${id}`, surface, width, background, ref, render, ...extra };
}

// ---------------------------------------------------------------------------------------------------------
// Charts

const DAILY = [3, 4, 2, 5, 6, 4, 0, 3, 5, 7, 4, 6, 5, 5];

const dayBars = story(
  "day-bars",
  "admin",
  AGENT_BARS,
  WHITE,
  { surface: "admin", board: "Agent", selector: 'div[role="img"][aria-label^="Previews built each day"]' },
  () => (
    <DayBars
      bars={DAILY.map((value, i) => ({ label: `Day ${i + 1}`, value, text: `${value} previews` }))}
      max={7}
      current={DAILY.length - 1}
      summary="Previews built each day for the last 14 days, between 0 and 7"
    />
  ),
);

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const MONEY = [0, 0, 0, 0, 0, 0, 2000, 5500, 9000, 15500, 22000, 27500];
const SHORT = ["", "", "", "", "", "", "R2k", "R5.5k", "R9k", "R15.5k", "R22k", "R27.5k"];
const rand = (n: number) => `R${n.toLocaleString("en-US")}`;

const monthBars = story(
  "month-bars",
  "admin",
  PAYMENTS_BARS,
  WHITE,
  { surface: "admin", board: "Payments", selector: 'svg[aria-label^="Money each month"]' },
  () => (
    <MonthBars
      bars={MONTHS.map((label, i) => ({
        label,
        period: `${label} 2026`,
        value: MONEY[i] ?? 0,
        valueLabel: SHORT[i] || undefined,
        text: rand(MONEY[i] ?? 0),
      }))}
      max={27500}
      current={11}
      summary="Money each month for the last 12 months, rising from nothing in June to R27,500 in December"
    />
  ),
);

const DECEMBER = [500, 1500, 1500, 2500, 4000, 4500, 5500];

const lineChart = story(
  "line-chart",
  "admin",
  MAIN_LINE,
  WHITE,
  { surface: "admin", board: "Main", selector: 'svg[aria-label^="New monthly revenue added in December"]' },
  () => (
    <LineChart
      points={DECEMBER.map((value, i) => ({
        value,
        label: `${i + 1} December`,
        text: `${rand(value)} added so far`,
      }))}
      days={31}
      max={8000}
      yTicks={[0, 2000, 4000, 6000, 8000].map((value) => ({ value, label: rand(value) }))}
      xTicks={[1, 5, 10, 15, 20, 25, 31].map((day) => ({ day, label: String(day) }))}
      mark="R5,500 so far, today"
      summary="New monthly revenue added in December, day by day. R500 on the 1st, rising to R5,500 by the 7th."
    />
  ),
);

// ---------------------------------------------------------------------------------------------------------
// Browser frame. Page content inside the frame is story content, copied from the board.

const FRAME_SELECTOR = 'div[style*="border-radius: 14px; overflow: hidden"]';
const BROWSER_PAGE_SELECTOR = `${FRAME_SELECTOR} > div[style*="padding: 20px"]`;

const browserStrip = story(
  "browser-strip",
  "admin",
  inner(HANDOFF_FRAME),
  WHITE,
  {
    surface: "admin",
    board: "BrowserHandoff",
    selector: 'div[style*="padding: 10px 14px"][style*="background: #F4F4F6"][style*="border-bottom: 1px solid #E2E2E7"]',
  },
  () => <BrowserStrip url="accounts.google.com" />,
);

function PlannerPage() {
  return (
    <BrowserPage>
      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between" }}>
        <span style={{ fontSize: 16, fontWeight: 700 }}>Planner, Royal Funeral Services</span>
        <span style={{ fontSize: 13, color: "#4B4B54" }}>Week of 14 December</span>
      </div>
      <div style={{ display: "grid", gridTemplateColumns: "repeat(3, minmax(0, 1fr))", gap: 10 }}>
        <PostPreviewCard when="Mon, 15:00" picture={<ThumbPlaceholder height={64} />}>
          We are here day and night.
        </PostPreviewCard>
        <PostPreviewCard when="Wed, 15:00" picture={<ThumbPlaceholder height={64} />}>
          Plan ahead. It spares your family.
        </PostPreviewCard>
        <PostPreviewCard when="Fri, 15:00" picture={<ThumbPlaceholder height={64} />}>
          Thank you, Tembisa, for 20 years.
        </PostPreviewCard>
      </div>
      <div style={{ display: "flex", justifyContent: "flex-end" }}>
        <AgentTarget>
          <span
            style={{
              display: "inline-flex",
              alignItems: "center",
              height: 40,
              padding: "0 22px",
              borderRadius: 10,
              background: "#0B0B0E",
              color: "#FFFFFF",
              fontSize: 14,
              fontWeight: 700,
            }}
          >
            Schedule 3 posts
          </span>
        </AgentTarget>
      </div>
    </BrowserPage>
  );
}

const browserPage = story(
  "browser-page-planner",
  "admin",
  inner(BROWSER_FRAME),
  WHITE,
  { surface: "admin", board: "Browser", selector: BROWSER_PAGE_SELECTOR },
  () => <PlannerPage />,
);

function HandoffPage() {
  return (
    <BrowserPage>
      <div
        style={{
          alignSelf: "center",
          width: "100%",
          maxWidth: 360,
          display: "flex",
          flexDirection: "column",
          gap: 14,
          padding: "24px 0",
          boxSizing: "content-box",
        }}
      >
        <span style={{ fontSize: 20, fontWeight: 700 }}>Check it is you</span>
        <span style={{ fontSize: 14, lineHeight: "21px", color: "#4B4B54" }}>
          Enter the 6 digit code sent to the phone ending 42.
        </span>
        <span
          style={{
            height: 44,
            borderRadius: 10,
            border: "2px solid #FF6709",
            display: "flex",
            alignItems: "center",
            padding: "0 12px",
            fontSize: 15,
            color: "#4B4B54",
          }}
        >
          Code
        </span>
        <span
          style={{
            alignSelf: "flex-end",
            display: "inline-flex",
            alignItems: "center",
            height: 40,
            padding: "0 22px",
            borderRadius: 10,
            background: "#0B0B0E",
            color: "#FFFFFF",
            fontSize: 14,
            fontWeight: 700,
          }}
        >
          Next
        </span>
      </div>
    </BrowserPage>
  );
}

declare global {
  interface Window {
    /** Counts what the banner buttons did, so a test can tell a real button from a picture of one. */
    __ssBrowser?: { handBack: number; takeOver: number; pause: number };
  }
}

const bump = (key: "handBack" | "takeOver" | "pause") => () => {
  const now = window.__ssBrowser ?? { handBack: 0, takeOver: 0, pause: 0 };
  window.__ssBrowser = { ...now, [key]: now[key] + 1 };
};

const browserHandoff = story(
  "browser-frame-handoff",
  "admin",
  HANDOFF_FRAME,
  WHITE,
  { surface: "admin", board: "BrowserHandoff", selector: FRAME_SELECTOR },
  () => (
    <BrowserFrame
      url="accounts.google.com"
      banner={
        <BrowserBanner
          tone="dark"
          portrait={<AgentPortrait agent="success" size={28} decorative />}
          actions={
            <Button size="admin-40" variant="primary" onClick={bump("handBack")}>
              Hand back to Success
            </Button>
          }
        >
          Your turn. Success has stepped away from this tab.
        </BrowserBanner>
      }
    >
      <HandoffPage />
    </BrowserFrame>
  ),
  { interactive: true },
);

const browserAttention = story(
  "browser-frame-attention",
  "admin",
  BROWSER_FRAME,
  WHITE,
  { surface: "admin", board: "Browser", selector: FRAME_SELECTOR },
  () => (
    <BrowserFrame
      url="business.facebook.com/latest/planner"
      banner={
        <BrowserBanner
          tone="attention"
          portrait={<AgentPortrait agent="publisher" size={28} decorative />}
          actions={
            <>
              <Button size="admin-34" variant="secondary" onClick={bump("takeOver")}>
                Take over
              </Button>
              <Button size="admin-34" variant="secondary" onClick={bump("pause")}>
                Pause
              </Button>
            </>
          }
        >
          Publisher is driving. It has stopped at a button.
        </BrowserBanner>
      }
    >
      <PlannerPage />
    </BrowserFrame>
  ),
  { interactive: true },
);

// ---------------------------------------------------------------------------------------------------------
// Coach mark

const COACH_BODY = "The business that has waited longest for a person is first. Tap it to see what to say.";

const coachCard = story(
  "coach-card",
  "phone",
  PHONE_BODY,
  COVERED,
  {
    surface: "entrepreneur",
    board: "Tip",
    selector: 'div[style*="padding: 18px"][style*="border-radius: 16px"]',
  },
  () => (
    <CoachMarkCard step={1} total={4} title="Start at the top" onSkip={noop} onNext={noop}>
      {COACH_BODY}
    </CoachMarkCard>
  ),
  { interactive: true },
);

declare global {
  interface Window {
    /** Counts how often the coach mark was skipped or moved on. */
    __ssCoach?: { skipped: number; next: number };
  }
}

function LiveCoach() {
  const [open, setOpen] = useState(false);
  const [step, setStep] = useState(1);
  const count = (key: "skipped" | "next") => {
    const now = window.__ssCoach ?? { skipped: 0, next: 0 };
    window.__ssCoach = { ...now, [key]: now[key] + 1 };
  };
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 12, padding: 20 }}>
      <button type="button" id="before">
        Before
      </button>
      <button type="button" id="opener" onClick={() => setOpen(true)}>
        Start the tour
      </button>
      <a href="#after" id="after">
        After
      </a>
      <CoachMark
        open={open}
        step={step}
        total={4}
        title="Start at the top"
        top="9.5rem"
        onSkip={() => {
          count("skipped");
          setOpen(false);
          setStep(1);
        }}
        onNext={() => {
          count("next");
          if (step >= 4) {
            setOpen(false);
            setStep(1);
          } else setStep(step + 1);
        }}
      >
        {COACH_BODY}
      </CoachMark>
    </div>
  );
}

const coachLive = story("coach-live", "phone", 390, WHITE, undefined, () => <LiveCoach />);

// ---------------------------------------------------------------------------------------------------------
// WhatsApp mock. The logo is the shells' `Brand` mark, the mock's default.

const waHeader = story(
  "whatsapp-header",
  "phone",
  390,
  WHITE,
  { surface: "client", board: "Notice", selector: `div[style*="${q("background: #075E54")}"]` },
  () => <WhatsAppHeader name="Signal Story" status="Business account" />,
);

const waDate = story(
  "whatsapp-date",
  "phone",
  CHAT,
  WALLPAPER,
  { surface: "client", board: "Notice", selector: 'div[style*="align-self: center"][style*="padding: 4px 12px"]' },
  () => <WhatsAppDate>Today</WhatsAppDate>,
);

const OPEN_MESSAGES = "Open my messages";

const waBubbleThem = story(
  "whatsapp-bubble-them",
  "phone",
  CHAT,
  WALLPAPER,
  { surface: "client", board: "Notice", selector: 'div[style*="border-radius: 4px 12px 12px 12px"]' },
  () => (
    <WhatsAppBubble time="14:20" action={OPEN_MESSAGES}>
      Lerato from Signal Story answered your question about Kasi Coals.
    </WhatsAppBubble>
  ),
);

const waBubbleUtility = story(
  "whatsapp-bubble-utility",
  "phone",
  CHAT,
  WALLPAPER,
  { surface: "entrepreneur", board: "Utility", selector: 'div[style*="border-radius: 4px 12px 12px 12px"]' },
  () => (
    <WhatsAppBubble time="09:12" action={OPEN_MESSAGES}>
      You have a new message from Thabo at Signal Story about Corner Bakery.
    </WhatsAppBubble>
  ),
);

const waBubbleMe = story(
  "whatsapp-bubble-me",
  "phone",
  CHAT,
  WALLPAPER,
  { surface: "client", board: "Main", selector: 'div[style*="background: #DDF3D3"]' },
  () => <WhatsAppBubble from="me">Build it</WhatsAppBubble>,
);

const KASI_SITE = new URL("../../../../ui-refs/fixtures/images/sample-site-kasi-coals.webp", import.meta.url).href;
const MAIN_PICTURE = { src: KASI_SITE, alt: "A picture of the new Kasi Coals website" };
const MAIN_TEXT = "Hi Thabo. Your new website for Kasi Coals is ready, with your first week of posts. Have a look. Nothing to pay yet.";
const SEE_WEBSITE = (
  <>
    <Icon name="globe" size={20} />
    See my website
  </>
);

// client/Main: the received bubble with a picture, 150 high across the top, then the words, the time and the link. The
// board's picture is a file in ui-refs/fixtures/images, so the crop shows the real picture and the story loads the same file.
const waBubblePicture = story(
  "whatsapp-bubble-picture",
  "phone",
  CHAT,
  WALLPAPER,
  { surface: "client", board: "Main", selector: 'div[style*="border-radius: 4px 12px 12px 12px"]' },
  () => (
    <WhatsAppBubble picture={MAIN_PICTURE} time="09:14" action={SEE_WEBSITE}>
      {MAIN_TEXT}
    </WhatsAppBubble>
  ),
  { interactive: false },
);

const waMockMain = story(
  "whatsapp-mock-main",
  "phone",
  390,
  WHITE,
  { surface: "client", board: "Main", selector: "body > div" },
  () => (
    <div
      style={{
        width: 390,
        height: 844,
        boxSizing: "border-box",
        display: "flex",
        flexDirection: "column",
        background: "#FFFFFF",
        overflow: "hidden",
      }}
    >
      <WhatsAppMock
        name="Signal Story"
        status="Business account"
        alternative="A WhatsApp message from Signal Story: Hi Thabo. Your new website for Kasi Coals is ready, with your first week of posts. It has a picture of the website and a button, See my website."
      >
        <WhatsAppDate>Today</WhatsAppDate>
        <WhatsAppBubble from="me">Build it</WhatsAppBubble>
        <WhatsAppBubble picture={MAIN_PICTURE} time="09:14" action={SEE_WEBSITE}>
          {MAIN_TEXT}
        </WhatsAppBubble>
      </WhatsAppMock>
    </div>
  ),
);

const waMock = story(
  "whatsapp-mock",
  "phone",
  390,
  WHITE,
  { surface: "client", board: "Notice", selector: "body > div" },
  () => (
    // The board's page: 390 x 844 on white. The mock fills what the page leaves.
    <div
      style={{
        width: 390,
        height: 844,
        boxSizing: "border-box",
        display: "flex",
        flexDirection: "column",
        background: "#FFFFFF",
        overflow: "hidden",
      }}
    >
      <WhatsAppMock
        name="Signal Story"
        status="Business account"
       
        alternative="A WhatsApp message from Signal Story: Lerato from Signal Story answered your question about Kasi Coals. It has a button, Open my messages."
      >
        <WhatsAppDate>Today</WhatsAppDate>
        <WhatsAppBubble time="14:20" action={OPEN_MESSAGES}>
          Lerato from Signal Story answered your question about Kasi Coals.
        </WhatsAppBubble>
      </WhatsAppMock>
    </div>
  ),
);

export const stories: Story[] = [
  dayBars,
  monthBars,
  lineChart,
  browserStrip,
  browserPage,
  browserHandoff,
  browserAttention,
  coachCard,
  coachLive,
  waHeader,
  waDate,
  waBubbleThem,
  waBubbleUtility,
  waBubbleMe,
  waBubblePicture,
  waMock,
  waMockMain,
];
