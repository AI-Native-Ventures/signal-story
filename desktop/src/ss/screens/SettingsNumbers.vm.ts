export type NumberQuality = "high" | "medium" | "low";

/** One WhatsApp sending number. */
export type SendingNumber = {
  id: string;
  /** "Number 1". */
  name: string;
  /** The brand the number sends as. */
  brand: string;
  /** Meta's quality rating for the number. */
  quality: NumberQuality;
  /** The most new chats the number may start in a day. */
  newChatsPerDay: number;
  sentToday: number;
  on: boolean;
};

/** The Settings, Sending numbers screen's view model. Times are "HH:MM" in Africa/Johannesburg. */
export type SettingsNumbersVm = {
  /** The unsaved bar shows on first paint (the board draws it). It also shows after any edit. */
  unsaved?: boolean;
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  numbers: SendingNumber[];
  /** The window starts here (editable) and ends at `windowEnd` (the end can only be narrowed on the server). */
  windowStart: string;
  windowEnd: string;
  /** Minutes between two messages: a random wait from `min` to `max`. */
  gapMinutes: { min: number; max: number };
  /** The admin approves each day's list. Fixed on until Phase 6, so the screen cannot switch it off. */
  approveEachList: true;
  slowDownOnQualityDrop: boolean;
};

/** What changed: only the fields the person edited, with parsed values. */
export type SettingsNumbersPatch = {
  numbers?: Array<{ id: string; newChatsPerDay?: number; on?: boolean }>;
  windowStart?: string;
  gapMinutes?: { min: number; max: number };
  slowDownOnQualityDrop?: boolean;
};
