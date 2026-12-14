import type { TeamFrameVm } from "./TeamFrame.tsx";

/**
 * Offer a client she looks after more (entrepreneur/OfferMore), from GET /api/ss/team/clients/{businessId}/offer-more.
 * Every figure is the server's: what each add-on costs, what it earns her (`earnMoreCents`), and the part month price
 * (the Phase 3 part month port, the 30 day rule). The screen never works a price out. Money is whole cents, days are
 * plain Johannesburg dates.
 */
export type OfferAddon = {
  /** The add-on's code, sent back as `addon` when she offers it. */
  code: string;
  name: string;
  /** What it costs the client a month. */
  priceCents: number;
  /** What it earns her a month more (the share of the price). */
  earnMoreCents: number;
  /** What the client pays if she adds it today, and for which days. */
  firstPayment: { cents: number; from: string; to: string };
  /** What it costs a month after that, and from which day. */
  then: { cents: number; from: string };
};

export type OfferMoreVm = {
  frame: TeamFrameVm;
  businessId: string;
  /** The owner's first name ("Nomsa"). */
  ownerFirstName: string;
  /** What the client pays a month now. */
  paysCents: number;
  addons: OfferAddon[];
  /** The add-on that starts picked. */
  selected: string;
};

/** What the Send button posts to POST /api/ss/team/chats/{businessId}/quick. */
export type OfferMoreSend = { kind: "offer_more"; addon: string };
