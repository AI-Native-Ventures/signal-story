import type { TeamFrameVm } from "./TeamFrame.tsx";

/**
 * Bring in a business (entrepreneur/MyLink): her own link, what she earns when a business joins through it, and the
 * businesses she has brought in so far. From GET /api/ss/team/link.
 */
export type BroughtInStage = "paying" | "preview" | "offer";

export type BroughtInRow = {
  id: string;
  name: string;
  /** Where the business is now. `on` is the plain day it paid first (paying), got its preview or got its offer. */
  stage: BroughtInStage;
  on: string;
};

export type MyLinkVm = {
  frame: TeamFrameVm;
  /** The share she earns on a business that joins through her link, as a whole percent. */
  percent: number;
  /** Her link without the scheme: "signalstory.co.za/t/thabo". */
  link: string;
  businesses: BroughtInRow[];
};

/** The link as it is copied and shared: with the scheme. */
export const linkUrl = (link: string): string => `https://${link}`;

/** The WhatsApp share address for a message (wa.me opens WhatsApp with the text ready to send). */
export const whatsappShareUrl = (message: string): string =>
  `https://wa.me/?text=${encodeURIComponent(message)}`;

/** How long "Copied" stays on the button. */
export const COPIED_MS = 2000;
