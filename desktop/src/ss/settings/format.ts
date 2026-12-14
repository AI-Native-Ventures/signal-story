import { t } from "@signal-story/i18n";

// How the Settings pages word a time and a name. Every time on screen is Africa/Johannesburg (the plan's rule), whatever
// zone the computer is in. `now` is passed in so a test can fix the clock.

const ZONE = "Africa/Johannesburg";
/** A device seen this recently is "Now". */
const NOW_WITHIN_MS = 5 * 60 * 1000;

type Parts = {
  year: number;
  month: number;
  day: number;
  hour: number;
  minute: number;
};

const PARTS = new Intl.DateTimeFormat("en-ZA", {
  timeZone: ZONE,
  year: "numeric",
  month: "numeric",
  day: "numeric",
  hour: "2-digit",
  minute: "2-digit",
  hourCycle: "h23",
});

function partsOf(date: Date): Parts {
  const out: Record<string, number> = {};
  for (const part of PARTS.formatToParts(date))
    if (part.type !== "literal") out[part.type] = Number(part.value);
  return out as unknown as Parts;
}

const dayNumber = (p: Parts) =>
  Math.floor(Date.UTC(p.year, p.month - 1, p.day) / 86_400_000);
const pad = (n: number) => String(n).padStart(2, "0");
const clock = (p: Parts) => `${pad(p.hour)}:${pad(p.minute)}`;

const monthOf = (month: number) => t(`admin.people.months.${month}`);
const monthShortOf = (month: number) => t(`admin.people.monthsShort.${month}`);

/** "Today 09:41", "Yesterday 16:20", "5 Dec 14:12" (with the year when it is not this year). A broken stamp words as empty. */
export function whenText(iso: string, now: Date): string {
  const at = new Date(iso);
  if (Number.isNaN(at.getTime())) return "";
  const a = partsOf(at);
  const n = partsOf(now);
  const days = dayNumber(n) - dayNumber(a);
  if (days === 0) return t("admin.activity-log.when.today", { time: clock(a) });
  if (days === 1)
    return t("admin.activity-log.when.yesterday", { time: clock(a) });
  const date = `${a.day} ${monthShortOf(a.month)}${a.year === n.year ? "" : ` ${a.year}`}`;
  return t("admin.activity-log.when.date", { date, time: clock(a) });
}

/** "Now", "Today", "Yesterday", "1 December" (with the year when it is not this year). `null` is a person who never signed in. A broken stamp words as empty. */
export function lastInText(iso: string | null, now: Date): string {
  if (iso === null) return t("admin.people.admins.neverIn");
  const at = new Date(iso);
  if (Number.isNaN(at.getTime())) return "";
  const seenAgo = now.getTime() - at.getTime();
  if (seenAgo >= 0 && seenAgo < NOW_WITHIN_MS)
    return t("admin.people.lastIn.now");
  const a = partsOf(at);
  const n = partsOf(now);
  const days = dayNumber(n) - dayNumber(a);
  if (days === 0) return t("admin.people.lastIn.today");
  if (days === 1) return t("admin.people.lastIn.yesterday");
  const date = `${a.day} ${monthOf(a.month)}${a.year === n.year ? "" : ` ${a.year}`}`;
  return t("admin.people.lastIn.date", { date });
}

/** Two letters for a picture: "Ada M." gives "AM", "Naledi" gives "N". */
export function initialsOf(name: string): string {
  const words = name
    .split(/\s+/)
    .map((w) => w.replace(/[^\p{L}\p{N}]/gu, ""))
    .filter(Boolean);
  const letters =
    words.length >= 2 ? [words[0], words[words.length - 1]] : words.slice(0, 1);
  return letters.map((w) => [...w][0]?.toUpperCase() ?? "").join("");
}

/** "08:00" from minutes after midnight (the stand-in settings keep their times that way). */
export function minuteText(minute: number): string {
  return `${pad(Math.floor(minute / 60))}:${pad(minute % 60)}`;
}
