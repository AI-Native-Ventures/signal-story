/** Where the preview stands. The server sends these words; the screen looks each one up (a badge colour and a label). */
export type PreviewReviewState = "Held back" | "Ready" | "Sent";

/** One of Designer's photo checks on the site. A flagged photo says so in its tile. */
export type PreviewReviewPhoto = { label: string; flagged: boolean };

/**
 * One check. `note` is the line under a flagged check ("2 photos show a barber shop"); a check that passed has none. Both
 * are data (the label is the check's own name).
 */
export type PreviewReviewCheck = {
  label: string;
  state: "pass" | "flag";
  note?: string;
};

/**
 * The check-one-preview page. The admin sees Designer's 390 wide review pictures, never the live site: AI-built pages do not
 * run inside the desktop app, so the screen holds no iframe.
 */
export type PreviewReviewVm = {
  /** The red count on the Needs a person link in the rail. */
  needsAPerson: number;
  business: string;
  state: PreviewReviewState;
  /** The page tabs, in order ("Home", "Prices", "Gallery", "Contact"), and the one whose picture is shown. */
  pages: string[];
  activePage: string;
  /** Designer's picture of the active page, 390 wide. `null` while there is none: the tile then says so in words. */
  shotUrl: string | null;
  /**
   * The address of the live preview. Pressing the picture opens it in the system browser (never inside the app). `null` while
   * there is none (the preview is not published yet): the picture is then inert.
   */
  previewUrl: string | null;
  photos: PreviewReviewPhoto[];
  /** The numbers of the first posts, in order (1 to 7). */
  posts: number[];
  checks: PreviewReviewCheck[];
  /** What the admin has written for Designer so far (a draft). Sent with either button. */
  note: string;
};
