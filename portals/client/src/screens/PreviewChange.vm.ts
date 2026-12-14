/** What the owner wants changed. The server stores these three words. */
export type ChangeKind = "website" | "posts" | "details";

/** What Send hands over: the kind, the owner's words as typed (trimmed) and the photos they picked. */
export type ChangeRequest = {
  kind: ChangeKind;
  text: string;
  photos: readonly File[];
};

/**
 * The PreviewChange screen's view model: the owner asks for a change to the preview before they pay. The screen keeps what
 * the owner picks and types until the view model changes under it; a new `kind` or `text` here replaces what is on screen.
 * A view model with the same values as before keeps what the owner did; to start over the host mounts the screen again (a new React key).
 */
export type PreviewChangeVm = {
  /** The business the preview is for, the grey name in the top bar. */
  businessName: string;
  /** Where the back arrow goes (the preview the owner came from). */
  backHref: string;
  /** The card that is picked when the screen opens. Null when the owner has not picked one. */
  kind: ChangeKind | null;
  /** The words in the box when the screen opens. */
  text: string;
  /** The most photos one request may carry (6). */
  maxPhotos: number;
  /** The most characters the owner's words may have (2000). Over it, the box shows its error and Send waits. */
  maxText: number;
  /** True while the request is being sent: Send shows its busy look and cannot be pressed again. */
  sending: boolean;
};
