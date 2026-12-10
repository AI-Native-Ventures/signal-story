import assert from "node:assert/strict";
import { test } from "node:test";
import { formatDate, formatMoney, formatTime } from "./format.ts";
import { plural } from "./plural.ts";

// Narrow no-break space, the French thousands separator (built from the code point, never typed).
const NNBSP = String.fromCodePoint(0x202f);

test("money", () => {
  assert.equal(formatMoney(150000, "en"), "R1,500");
  assert.equal(formatMoney(150050, "en"), "R1,500.50");
  assert.equal(formatMoney(150000, "fr"), `R1${NNBSP}500`);
  assert.equal(formatMoney(150050, "fr"), `R1${NNBSP}500,50`);
});

test("money edge cases", () => {
  assert.equal(formatMoney(0, "en"), "R0");
  assert.equal(formatMoney(5, "en"), "R0.05");
  assert.equal(formatMoney(5, "fr"), "R0,05");
  assert.equal(formatMoney(99900, "fr"), "R999");
  assert.equal(formatMoney(100000, "fr"), `R1${NNBSP}000`);
  assert.equal(formatMoney(123456789, "en"), "R1,234,567.89");
  assert.equal(formatMoney(123456789, "fr"), `R1${NNBSP}234${NNBSP}567,89`);
  assert.equal(formatMoney(-150050, "en"), "-R1,500.50");
  assert.equal(formatMoney(-150000, "fr"), `-R1${NNBSP}500`);
  assert.equal(formatMoney(-5, "en"), "-R0.05");
});

test("money refuses a value that is not whole cents", () => {
  assert.throws(() => formatMoney(10.5, "en"), /whole number of cents/);
  assert.throws(() => formatMoney(Number.NaN, "en"), /whole number of cents/);
  assert.throws(
    () => formatMoney(Number.POSITIVE_INFINITY, "fr"),
    /whole number of cents/,
  );
  assert.throws(
    () => formatMoney(Number.MAX_SAFE_INTEGER + 2, "en"),
    /whole number of cents/,
  );
});

test("a locale tag with a region uses its language, an unknown language is refused", () => {
  assert.equal(formatMoney(150050, "fr-ZA"), `R1${NNBSP}500,50`);
  assert.equal(formatMoney(150050, "en-ZA"), "R1,500.50");
  assert.throws(() => formatMoney(100, "de"), /unsupported locale: de/);
  assert.throws(() => formatDate("2026-12-09T22:00:00Z", "de"), /unsupported/);
  assert.throws(() => plural(1, { one: "a", other: "b" }, "de"), /unsupported/);
});

test("dates and times in Johannesburg", () => {
  assert.equal(formatDate("2026-12-09T22:00:00Z", "fr"), "jeudi 10 décembre"); // 00:00 SAST on the 10th
  assert.equal(formatTime("2026-12-09T06:20:00Z"), "08:20");
});

test("the Johannesburg day boundary falls at 22:00 UTC", () => {
  assert.equal(
    formatDate("2026-12-09T21:59:59Z", "en"),
    "Wednesday 9 December",
  );
  assert.equal(
    formatDate("2026-12-09T22:00:00Z", "en"),
    "Thursday 10 December",
  );
  assert.equal(formatTime("2026-12-09T21:59:59Z"), "23:59");
  assert.equal(formatTime("2026-12-09T22:00:00Z"), "00:00");
});

test("an offset in the input is honoured and the output is still Johannesburg", () => {
  assert.equal(formatTime("2026-12-10T08:20:00+02:00"), "08:20");
  assert.equal(formatTime("2026-12-10T00:20:00-06:00"), "08:20");
  assert.equal(
    formatDate("2026-12-09T20:00:00-05:00", "en"),
    "Thursday 10 December",
  );
});

test("French and English date names", () => {
  assert.equal(formatDate("2026-02-28T10:00:00Z", "fr"), "samedi 28 février");
  assert.equal(formatDate("2026-08-14T10:00:00Z", "fr"), "vendredi 14 août");
  assert.equal(formatDate("2026-01-01T10:00:00Z", "fr"), "jeudi 1er janvier");
  assert.equal(formatDate("2026-01-01T10:00:00Z", "en"), "Thursday 1 January");
});

test("dates and times refuse text that is not a full timestamp with a zone", () => {
  assert.throws(() => formatDate("not a date", "en"), /invalid timestamp/);
  assert.throws(() => formatTime("2026-12-09"), /invalid timestamp/);
  // No zone designator would be read in the machine's zone, so it is refused.
  assert.throws(() => formatTime("2026-12-09T06:20:00"), /invalid timestamp/);
  assert.throws(() => formatTime("2026-13-45T06:20:00Z"), /invalid timestamp/);
});

test("dates that do not exist are refused, not rolled over", () => {
  assert.throws(
    () => formatDate("2026-02-30T10:00:00Z", "en"),
    /invalid timestamp/,
  );
  assert.throws(() => formatTime("2026-02-30T10:00:00Z"), /invalid timestamp/);
  // 2026 is not a leap year.
  assert.throws(
    () => formatDate("2026-02-29T10:00:00Z", "fr"),
    /invalid timestamp/,
  );
  assert.throws(
    () => formatDate("2026-04-31T10:00:00Z", "en"),
    /invalid timestamp/,
  );
  assert.throws(
    () => formatDate("1900-02-29T10:00:00Z", "en"),
    /invalid timestamp/,
  );
  assert.throws(() => formatTime("2026-12-09T24:00:00Z"), /invalid timestamp/);
  assert.throws(() => formatTime("2026-12-09T06:60:00Z"), /invalid timestamp/);
  // 2028 and 2000 are leap years.
  assert.equal(formatDate("2028-02-29T10:00:00Z", "en"), "Tuesday 29 February");
  assert.equal(formatDate("2000-02-29T10:00:00Z", "fr"), "mardi 29 février");
});

test("french treats 0 as singular", () => {
  assert.equal(
    plural(0, { one: "message", other: "messages" }, "fr"),
    "message",
  );
  assert.equal(
    plural(0, { one: "message", other: "messages" }, "en"),
    "messages",
  );
  assert.equal(
    plural(2, { one: "message", other: "messages" }, "fr"),
    "messages",
  );
});

test("plural one and other", () => {
  const forms = { one: "message", other: "messages" };
  assert.equal(plural(1, forms, "en"), "message");
  assert.equal(plural(1, forms, "fr"), "message");
  assert.equal(plural(2, forms, "en"), "messages");
  assert.equal(plural(100, forms, "fr"), "messages");
  assert.equal(plural(1.5, forms, "en"), "messages");
  assert.equal(plural(1.5, forms, "fr"), "message");
  assert.equal(plural(-1, forms, "en"), "message");
  assert.equal(plural(-2, forms, "fr"), "messages");
});
