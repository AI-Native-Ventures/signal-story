import { useState } from "react";
import { CropTarget } from "../../src/surfaces/CropTarget.tsx";
import { MediaCard } from "../../src/surfaces/MediaCard.tsx";
import { Notice } from "../../src/surfaces/Notice.tsx";
import { SpritePhoto } from "../../src/surfaces/SpritePhoto.tsx";
import { StatTile } from "../../src/surfaces/StatTile.tsx";
import { Thumb, ThumbPlaceholder } from "../../src/surfaces/Thumb.tsx";
import type { Story, StoryRef } from "../types.ts";
import { ADMIN_MAIN, PHONE_BODY, flexWidths, snap } from "./lists.kit.tsx";

// Coverage task C2, surfaces family (ids start with `surfaces-media`, `surfaces-thumb`, `surfaces-stat-soft`,
// `surfaces-stat-outlined`, `surfaces-notice-icon`, `surfaces-crop`).
//
// Widths are the boards' own layout rules worked out, never measured text:
// - admin/Leads: 51 cards `flex: 1 1 200` in a wrapping row 12 apart, five to a line in the 1144 column;
// - admin/Main: the soft tiles sit in a card (761 wide: `flex: 3 1 560` next to `flex: 1 1 300`, 16 apart, minus
//   20 padding and a 1px border on each side) in a row 10 apart, four to a line;
// - admin/Payments: the outlined tiles are `flex: 1 1 130` in a row 8 apart, four to a line in a 1144 card;
// - client/Posts: a three column grid 8 apart in the 350 body; admin/PreviewReview, BrowserApprovals and BrowserRun:
//   grids of 7, 3 and 5 tiles, 8, 8 and 12 apart.
//
// admin/Industry: the choice cards are `flex: 1 1 250` in a 1144 row with a 12 gap (277 wide), the photo 118 high. The
// unselected card is the tallest of its row (an item stretched by a taller sibling would not match, R16).

function ref(surface: StoryRef["surface"], board: string, selector: string, nth = 0): StoryRef {
  return { surface, board, selector, ...(nth ? { nth } : {}) };
}

const WHITE = "#FFFFFF";
const PAGE = "#FAFAFB";

const POST_1 = new URL("../../../../ui-refs/fixtures/images/sample-post-1.webp", import.meta.url).href;

// ---- Thumb and its placeholder ----

/** client/Posts: three columns 8 apart in the 350 body. */
const GRID_CELL = snap((PHONE_BODY - 2 * 8) / 3);

// admin/PreviewReview "First 7 posts": the card is the left column (`flex: 3 1 520` next to `flex: 2 1 320`) minus 42.
const PREVIEW_GRID = (flexWidths(ADMIN_MAIN, 16, [{ grow: 3, basis: 520 }, { grow: 2, basis: 320 }])[0] ?? 0) - 42;
// admin/BrowserApprovals: three cards `flex: 1 1 300` in a row of 1102, 12 apart, each with 16 padding and a 1px border.
const APPROVALS_GRID =
  (flexWidths(1102, 12, [{ grow: 1, basis: 300 }, { grow: 1, basis: 300 }, { grow: 1, basis: 300 }])[0] ?? 0) - 34;

const thumbs: Story[] = [
  {
    id: "surfaces-thumb-small",
    surface: "phone",
    width: 40,
    background: WHITE,
    ref: ref("client", "AllWeeks", 'img[style*="width: 40px; height: 50px"]'),
    render: () => <Thumb src={POST_1} alt="" size="small" />,
  },
  {
    id: "surfaces-thumb-large",
    surface: "phone",
    width: 104,
    background: WHITE,
    ref: ref("client", "Approve", 'img[style*="width: 104px"]'),
    render: () => <Thumb src={POST_1} alt="The coals are on" size="large" />,
  },
  {
    id: "surfaces-thumb-fluid",
    surface: "phone",
    width: GRID_CELL,
    background: WHITE,
    ref: ref("client", "Posts", 'img[style*="aspect-ratio: 4 / 5"]'),
    render: () => <Thumb src={POST_1} alt="Post 1: The coals are on" size="fluid" />,
  },
  // The placeholder tile: the height is the page's, the width is a grid cell.
  {
    id: "surfaces-thumb-placeholder-84",
    surface: "admin",
    width: snap((PREVIEW_GRID - 6 * 8) / 7),
    background: WHITE,
    ref: ref("admin", "PreviewReview", 'div[style*="height: 84px"][style*="border-radius: 10px"]'),
    render: () => <ThumbPlaceholder height={84}>1</ThumbPlaceholder>,
  },
  {
    id: "surfaces-thumb-placeholder-70",
    surface: "admin",
    width: snap((APPROVALS_GRID - 2 * 8) / 3),
    background: WHITE,
    ref: ref("admin", "BrowserApprovals", 'div[style*="height: 70px"][style*="border-radius: 10px"]'),
    render: () => <ThumbPlaceholder height={70}>Mon</ThumbPlaceholder>,
  },
  // admin/BrowserRun: five tiles 12 apart across a 1102 card, no caption.
  {
    id: "surfaces-thumb-placeholder-110",
    surface: "admin",
    width: snap((1102 - 4 * 12) / 5),
    background: WHITE,
    ref: ref("admin", "BrowserRun", 'div[style*="height: 110px"][style*="border-radius: 10px"]'),
    render: () => <ThumbPlaceholder height={110} />,
  },
];

// ---- Media card ----

/** admin/Leads: five cards to a line, 12 apart, in the 1144 column. */
const LEADS_CARD = flexWidths(ADMIN_MAIN, 12, [1, 2, 3, 4, 5].map(() => ({ grow: 1, basis: 200 })))[0] ?? 0;

const LEADS_CARD_SELECTOR = 'a[href="Industry.dc.html"][style*="flex: 1 1 200px"]';

const media: Story[] = [
  {
    id: "surfaces-media-link",
    surface: "admin",
    width: LEADS_CARD,
    background: PAGE,
    // The first row of cards is 205 high only because one title wraps to two lines (the boards stretch a row). Rows
    // of one line titles are 185 high, so the refs are cards of those rows: each is as tall as its own text.
    ref: ref("admin", "Leads", LEADS_CARD_SELECTOR, 10),
    render: () => (
      <MediaCard
        href="#industry"
        photo={<SpritePhoto sheet="industries" cell={{ col: 4, row: 5 }} />}
        badge={{ tone: "success", label: "Fits us now" }}
        title="Healthcare"
        subtitle="56 business types"
      />
    ),
  },
  // The later cards carry no badge.
  {
    id: "surfaces-media-link-plain",
    surface: "admin",
    width: LEADS_CARD,
    background: PAGE,
    ref: ref("admin", "Leads", LEADS_CARD_SELECTOR, 35),
    render: () => (
      <MediaCard
        href="#industry"
        photo={<SpritePhoto sheet="industries" cell={{ col: 0, row: 3 }} />}
        title="Aerospace & Defence"
        subtitle="5 business types"
      />
    ),
  },
  // admin/Industry: four cards to a row, `flex: 1 1 250` in the 1144 column with a 12 gap, (1144 - 3 x 12) / 4 = 277.
  {
    id: "surfaces-media-choice",
    surface: "admin",
    width: 277,
    background: PAGE,
    interactive: true,
    ref: {
      surface: "admin",
      board: "Industry",
      selector: 'div[style*="flex: 1 1 250px"]:has(span:text-is("Furniture manufacturers"))',
    },
    render: () => (
      <MediaCard
        photo={<SpritePhoto sheet="businessTypes" cell={{ col: 0, row: 1 }} />}
        eyebrow="Makers & manufacturers"
        title="Furniture manufacturers"
        subtitle="furniture makers, Manufacture of wooden furniture"
        selected={false}
        onSelect={() => {}}
        detailsHref="#details"
      />
    ),
  },
  {
    id: "surfaces-media-choice-selected",
    surface: "admin",
    width: 277,
    background: PAGE,
    interactive: true,
    ref: {
      surface: "admin",
      board: "Industry",
      selector: 'div[style*="flex: 1 1 250px"]:has(span:text-is("Furniture & Upholstery Repair Businesses"))',
    },
    render: () => (
      <MediaCard
        photo={<SpritePhoto sheet="businessTypes" cell={{ col: 4, row: 0 }} />}
        eyebrow="Repair & upholstery"
        title="Furniture & Upholstery Repair Businesses"
        subtitle="upholsterers, furniture reupholstery"
        selected
        onSelect={() => {}}
        detailsHref="#details"
      />
    ),
  },
];

/**
 * Two choice cards that toggle, for the interaction tests (no board ref). The first card's Details goes through
 * `onDetails`: a plain click is caught here (no hash change) and named in the output line, a Ctrl click is not.
 */
function LiveChoices() {
  const [first, setFirst] = useState(false);
  const [second, setSecond] = useState(true);
  const [opened, setOpened] = useState("none");
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
      <MediaCard
        photo={<SpritePhoto sheet="businessTypes" cell={{ col: 0, row: 0 }} />}
        eyebrow="Shops & retailers"
        title="Antique and vintage furniture dealers"
        subtitle="antique furniture shops"
        selected={first}
        onSelect={() => setFirst((on) => !on)}
        detailsHref="#details-antique"
        onDetails={(event) => {
          event.preventDefault();
          setOpened("antique");
        }}
      />
      <MediaCard
        photo={<SpritePhoto sheet="businessTypes" cell={{ col: 4, row: 0 }} />}
        eyebrow="Repair & upholstery"
        title="Furniture & Upholstery Repair Businesses"
        selected={second}
        onSelect={() => setSecond((on) => !on)}
        detailsHref="#details-repair"
      />
      <output>Details opened: {opened}</output>
    </div>
  );
}

media.push({
  id: "surfaces-media-live",
  surface: "admin",
  width: 340,
  background: PAGE,
  interactive: true,
  render: () => <LiveChoices />,
});

// ---- Sprite photo ----

// admin/Industry: the header picture is `flex: 1 1 320` next to a `flex: 2 1 420` text column in the 1102 card row,
// 320 + a third of the 362 left over, capped at 420. The business type picture on admin/TypeDetails is a 200 by 120 box.
const sprites: Story[] = [
  {
    id: "surfaces-sprite-photo-industry",
    surface: "admin",
    width: 420,
    background: WHITE,
    ref: ref("admin", "Industry", 'div[style*="height: 190px"]'),
    render: () => (
      <div style={{ height: 190, overflow: "hidden", background: "var(--ss-color-fill)" }}>
        <SpritePhoto sheet="industries" cell={{ col: 5, row: 1 }} />
      </div>
    ),
  },
  {
    id: "surfaces-sprite-photo-business-type",
    surface: "admin",
    width: 200,
    background: WHITE,
    ref: ref("admin", "TypeDetails", 'div[style*="flex: 0 0 200px"][style*="height: 120px"]'),
    render: () => (
      <div style={{ height: 120, borderRadius: 14, overflow: "hidden", background: "var(--ss-color-fill)" }}>
        <SpritePhoto sheet="businessTypes" cell={{ col: 4, row: 0 }} />
      </div>
    ),
  },
];

// ---- Stat tiles ----

/** admin/Main: the card is the left column (`flex: 3 1 560` next to `flex: 1 1 300`) minus 42; four tiles to a line, 10 apart. */
const MAIN_CARD = (flexWidths(ADMIN_MAIN, 16, [{ grow: 3, basis: 560 }, { grow: 1, basis: 300 }])[0] ?? 0) - 42;
const SOFT_TILE = snap((MAIN_CARD - 3 * 10) / 4);
/** admin/Payments: four tiles to a line, 8 apart, in a 1144 card (minus 42). */
const OUTLINED_TILE = snap((ADMIN_MAIN - 42 - 3 * 8) / 4);

const SOFT = 'div[style*="flex: 1 1 130px"][style*="background: #F4F4F6"]';

const stats: Story[] = [
  // The outlined tile as a link, with room around it for the focus ring (the board crop has none).
  {
    id: "surfaces-live-stat-link",
    surface: "admin",
    width: OUTLINED_TILE + 16,
    background: WHITE,
    interactive: true,
    render: () => (
      <div style={{ padding: 8 }}>
        <StatTile tone="outlined" href="#run" label="25 November run" value="R20,200" valueSuffix="from 33 clients" />
      </div>
    ),
  },
  {
    id: "surfaces-stat-soft-count",
    surface: "admin",
    width: SOFT_TILE,
    background: WHITE,
    ref: ref("admin", "Main", SOFT, 5),
    render: () => <StatTile tone="soft" label="active" value="3" />,
  },
  {
    id: "surfaces-stat-soft-money",
    surface: "admin",
    width: SOFT_TILE,
    background: WHITE,
    ref: ref("admin", "Main", SOFT, 8),
    render: () => <StatTile tone="soft" label="owed this month" value="R2,200" />,
  },
  // No ref: the board's "Green" tile is stretched by its neighbours' three line labels, so its box is not its own.
  {
    id: "surfaces-stat-soft-success",
    surface: "admin",
    width: SOFT_TILE,
    background: WHITE,
    render: () => <StatTile tone="soft" label="quality rating" value="Green" valueTone="success" />,
  },
  {
    id: "surfaces-stat-outlined",
    surface: "admin",
    width: OUTLINED_TILE,
    background: WHITE,
    ref: ref("admin", "Payments", 'a[style*="flex: 1 1 130px"]'),
    render: () => (
      <StatTile tone="outlined" href="#run" label="25 November run" value="R20,200" valueSuffix="from 33 clients" />
    ),
  },
];

// ---- Notice with a leading icon ----

const notices: Story[] = [
  {
    id: "surfaces-notice-icon-success",
    surface: "phone",
    width: PHONE_BODY,
    background: WHITE,
    ref: ref("client", "CallDone", 'div[style*="background: #EAF6E3"]'),
    render: () => (
      <Notice tone="success" surface="phone" icon="phone" title="Lerato will answer here today">
        We tell you on WhatsApp when she does. She has this chat, so you don&apos;t repeat yourself.
      </Notice>
    ),
  },
];

// ---- Photo crop target ----

const crops: Story[] = [
  {
    id: "surfaces-crop-target",
    surface: "admin",
    width: 200,
    background: WHITE,
    ref: ref("admin", "Photo", 'div[style*="width: 200px; height: 200px"]'),
    render: () => (
      <CropTarget>
        Drag to fit
        <br />
        inside the circle
      </CropTarget>
    ),
  },
];

export const coverageStories: Story[] = [...thumbs, ...media, ...sprites, ...stats, ...notices, ...crops];
