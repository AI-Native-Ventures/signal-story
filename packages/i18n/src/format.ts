import { languageOf } from "./plural.ts";

// Every time and every day boundary in the app is Africa/Johannesburg (UTC+2, no daylight saving),
// whatever zone the machine is set to.
const ZONE = "Africa/Johannesburg";

// Narrow no-break space, the French thousands separator. Built from the code point so the file holds no literal one.
const THIN_SPACE = String.fromCodePoint(0x202f);

/**
 * Money from whole cents, with the rand sign in front: R1,500 and R1,500.50 in English,
 * R1 500 and R1 500,50 (narrow no-break space) in French. Cents show only when they are not zero.
 * Written by hand, not through Intl, so Mac and Windows give the same bytes.
 */
export function formatMoney(cents: number, locale: string): string {
  if (!Number.isSafeInteger(cents)) {
    throw new Error(`money must be a whole number of cents: ${cents}`);
  }
  const french = languageOf(locale) === "fr";
  const negative = cents < 0;
  const abs = Math.abs(cents);
  const rands = Math.floor(abs / 100);
  const rest = abs % 100;
  const grouped = String(rands).replace(
    /\B(?=(\d{3})+(?!\d))/g,
    french ? THIN_SPACE : ",",
  );
  const decimals =
    rest === 0 ? "" : (french ? "," : ".") + String(rest).padStart(2, "0");
  return `${negative ? "-" : ""}R${grouped}${decimals}`;
}

const WEEKDAYS = {
  en: [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
  ],
  fr: ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"],
} as const;

const MONTHS = {
  en: [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
  ],
  fr: [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
  ],
} as const;

// A full timestamp with a zone. Text with no zone would be read in the machine's zone, so it is refused.
const TIMESTAMP =
  /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::(\d{2})(?:\.\d+)?)?(?:Z|[+-]\d{2}:\d{2})$/;

/** True when the written date and time exist: Date alone rolls 30 February over to 2 March. */
function exists(match: RegExpExecArray): boolean {
  const [year, month, day, hour, minute, second] = match
    .slice(1)
    .map((digits) => (digits === undefined ? 0 : Number(digits)));
  const leap = year % 4 === 0 && (year % 100 !== 0 || year % 400 === 0);
  const lengths = [31, leap ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
  return (
    month >= 1 &&
    month <= 12 &&
    day >= 1 &&
    day <= lengths[month - 1] &&
    hour <= 23 &&
    minute <= 59 &&
    second <= 59
  );
}

const parts = new Intl.DateTimeFormat("en-US", {
  timeZone: ZONE,
  hourCycle: "h23",
  year: "numeric",
  month: "numeric",
  day: "numeric",
  hour: "numeric",
  minute: "numeric",
});

type Wall = {
  year: number;
  month: number;
  day: number;
  hour: number;
  minute: number;
};

/** The calendar and clock reading in Johannesburg for an instant. */
function wallClock(iso: string): Wall {
  const match = TIMESTAMP.exec(iso);
  const date = new Date(iso);
  if (match === null || !exists(match) || Number.isNaN(date.getTime())) {
    throw new Error(`invalid timestamp: ${iso}`);
  }
  const wall: Record<string, number> = {};
  for (const part of parts.formatToParts(date)) {
    if (part.type !== "literal") wall[part.type] = Number(part.value);
  }
  return wall as Wall;
}

/** The day in Johannesburg, such as "jeudi 10 décembre" or "Thursday 10 December". No year. */
export function formatDate(iso: string, locale: string): string {
  const language = languageOf(locale);
  const { year, month, day } = wallClock(iso);
  const weekday = new Date(Date.UTC(year, month - 1, day)).getUTCDay();
  const dayText = language === "fr" && day === 1 ? "1er" : String(day);
  return `${WEEKDAYS[language][weekday]} ${dayText} ${MONTHS[language][month - 1]}`;
}

/** The time of day in Johannesburg on a 24 hour clock, such as "08:20". */
export function formatTime(iso: string): string {
  const { hour, minute } = wallClock(iso);
  return `${String(hour).padStart(2, "0")}:${String(minute).padStart(2, "0")}`;
}
