/** One device the admin is signed in on. */
export type ProfileDevice = {
  /** The device's key (what the relay signs out by). */
  id: string;
  /** "MacBook Pro, the desktop app". */
  name: string;
  /** "Johannesburg", or empty when the edge did not report a city. */
  city: string;
  /** Already worded: "Now", "Yesterday", "2 December". */
  lastUsed: string;
  /** The device this app is running on: it says "This one" and has no Sign out of its own. */
  current: boolean;
};

/**
 * My profile's view model. Everything is already worded for display by the page that loads it (`ss/settings/ProfilePage.tsx`).
 */
export type ProfileVm = {
  /** The unsaved bar shows on first paint (the board draws it). It also shows after any edit. */
  unsaved?: boolean;
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  /** Two letters in the picture: "AM". */
  initials: string;
  name: string;
  email: string;
  /** The cell number as stored, or empty. */
  cell: string;
  /** Change photo and Remove can be pressed. The relay takes no photo in Phase 1, so the page turns them off. */
  photoEditable?: boolean;
  /** The email is shown and cannot be changed (the relay takes no change of it). */
  emailLocked?: boolean;
  /** For each of the three notices: also by WhatsApp (true) or in the app only (false). */
  notices: {
    needsPerson: boolean;
    agentStops: boolean;
    paymentRun: boolean;
  };
  /** "17:00". */
  dailySummaryAt: string;
  /** The daily summary time is shown and cannot be changed (the relay keeps notices as on or off only). */
  dailySummaryLocked?: boolean;
  devices: ProfileDevice[];
  /** A refused sign out, in words, shown over the devices. */
  error?: string;
};

/** What Save changes hands over: only what changed. */
export type ProfilePatch = {
  name?: string;
  /** `null` clears the number. */
  cell?: string | null;
  notices?: Partial<ProfileVm["notices"]>;
};
