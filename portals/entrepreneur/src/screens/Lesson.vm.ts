import type { AgreementVm } from "./Agreement.vm.ts";
import { TRAINING_ORDER, trainingHref } from "./Training.vm.ts";

/**
 * The Lesson screen's view model. One screen draws every lesson: the blocks come from
 * GET /api/ss/team/training/steps/{slug}, so a lesson changes in the seed file, not in the code. `lessonVm` builds it.
 *
 * The block kinds (anything else is dropped, never guessed at):
 *   price_card   a plan: its price line and what it includes.
 *   number_list  numbered steps: a title and under it a quote (what to say) or a line of text.
 *   check_list   short facts, each with a tick.
 *   quote        one line to say, shown in quotes.
 *   callout      a grey box. `**word**` is shown bold.
 *   earn_table   label and value rows (what she earns). `strong` makes the value bold (the first row on the board).
 *   text         a plain paragraph.
 */
export type NumberItem = { title: string; text?: string; quote?: string };
export type EarnRow = { label: string; value: string; strong?: boolean };

export type LessonBlock =
  | { kind: "price_card"; price: string; text: string }
  | { kind: "number_list"; items: NumberItem[] }
  | { kind: "check_list"; items: string[] }
  | { kind: "quote"; text: string }
  | { kind: "callout"; text: string }
  | { kind: "earn_table"; rows: EarnRow[] }
  | { kind: "text"; text: string };

export const BLOCK_KINDS = [
  "price_card",
  "number_list",
  "check_list",
  "quote",
  "callout",
  "earn_table",
  "text",
] as const;

type LessonBase = {
  slug: string;
  title: string;
  /** Which of the five steps this lesson is, counting from 1: the header reads "{position} of {total}". */
  position: number;
  total: number;
  blocks: LessonBlock[];
  /** The back arrow: the training list. */
  backHref: string;
  /** "Next": the next lesson, or the quiz after the last lesson. */
  nextHref: string;
};

/**
 * `needsSignature: true` (a new agreement version came out since she signed) shows the Agreement first, with this
 * agreement. When the server says a signature is needed but no agreement payload came with it, `agreement` is null:
 * the screen fails closed with an explicit error and never draws the lesson. The server also answers 409
 * `sign_again` on the training pages until she has signed.
 */
export type LessonVm = LessonBase &
  (
    | { needsSignature: false }
    | { needsSignature: true; agreement: AgreementVm }
    | { needsSignature: true; agreement: null }
  );

/** What GET /api/ss/team/training/steps/{slug} sends. `blocks` is untyped on the wire, so `lessonVm` checks every one. */
export type LessonResponse = { slug: string; title: string; blocks: unknown[] };

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null;
const isText = (value: unknown): value is string => typeof value === "string";
const texts = (value: unknown): string[] =>
  Array.isArray(value) ? value.filter(isText) : [];

function numberItem(value: unknown): NumberItem | null {
  if (!isRecord(value) || !isText(value.title)) return null;
  return {
    title: value.title,
    ...(isText(value.text) ? { text: value.text } : {}),
    ...(isText(value.quote) ? { quote: value.quote } : {}),
  };
}

function earnRow(value: unknown): EarnRow | null {
  if (!isRecord(value) || !isText(value.label) || !isText(value.value))
    return null;
  return {
    label: value.label,
    value: value.value,
    ...(value.strong === true ? { strong: true } : {}),
  };
}

/** One block from the wire, or null for a kind or a shape the screen does not know. */
export function lessonBlock(value: unknown): LessonBlock | null {
  if (!isRecord(value)) return null;
  switch (value.kind) {
    case "price_card":
      return isText(value.price) && isText(value.text)
        ? { kind: "price_card", price: value.price, text: value.text }
        : null;
    case "number_list": {
      const items = (Array.isArray(value.items) ? value.items : [])
        .map(numberItem)
        .filter((i): i is NumberItem => i !== null);
      return { kind: "number_list", items };
    }
    case "check_list":
      return { kind: "check_list", items: texts(value.items) };
    case "quote":
      return isText(value.text) ? { kind: "quote", text: value.text } : null;
    case "callout":
      return isText(value.text) ? { kind: "callout", text: value.text } : null;
    case "earn_table": {
      const rows = (Array.isArray(value.rows) ? value.rows : [])
        .map(earnRow)
        .filter((r): r is EarnRow => r !== null);
      return { kind: "earn_table", rows };
    }
    case "text":
      return isText(value.text) ? { kind: "text", text: value.text } : null;
    default:
      return null;
  }
}

export type LessonOptions = {
  /** From /me: a new agreement version is out and she has not signed it. */
  needsSignature?: boolean;
  /** The agreement to show first. Required in practice when `needsSignature` is true: without it the view model blocks with `agreement: null` instead of drawing the lesson. */
  agreement?: AgreementVm;
};

/**
 * The server's lesson as the screen shows it. The position comes from the portal order (What we sell, How you earn, How a
 * call goes, then the Quiz and the Practice call), "Next" goes to the next lesson and, on the last lesson, to the quiz.
 */
export function lessonVm(
  response: LessonResponse,
  options: LessonOptions = {},
): LessonVm {
  const lessons = TRAINING_ORDER.filter(
    (slug) => slug !== "quiz" && slug !== "practice",
  );
  const index = (lessons as readonly string[]).indexOf(response.slug);
  const next = index >= 0 ? lessons[index + 1] : undefined;
  const base: LessonBase = {
    slug: response.slug,
    title: response.title,
    position: index >= 0 ? index + 1 : 1,
    total: TRAINING_ORDER.length,
    blocks: response.blocks
      .map(lessonBlock)
      .filter((b): b is LessonBlock => b !== null),
    backHref: "/training",
    nextHref: next === undefined ? trainingHref("quiz") : trainingHref(next),
  };
  if (options.needsSignature === true) {
    return options.agreement === undefined
      ? { ...base, needsSignature: true, agreement: null }
      : { ...base, needsSignature: true, agreement: options.agreement };
  }
  return { ...base, needsSignature: false };
}
