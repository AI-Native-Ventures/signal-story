/**
 * What happened so far with one business, and what to say back to what an owner often says. It is the second page of the
 * call brief (`/calls/{id}/history`), so like the brief it holds no number. The words of each entry and each answer are
 * the server's (the Messenger writes the answers, three at most) and are shown as given.
 */
export type BriefMoreVm = {
  /** Where the back arrow goes (the brief). */
  backHref: string;
  /** The signed-in person's initials, for the account link in the top bar. */
  initials: string;
  /** Alerts nobody has opened. Above 0 the bell has the orange dot. */
  unread: number;
  /** The business, for example "Corner Bakery". */
  business: string;
  /** Which try this call is (1) and how many there are (3): the last line, "Today. Yours. Try 1 of 3." */
  triesUsed: number;
  triesOf: number;
  /** What happened, oldest first. `at` is ISO with the +02:00 offset and is shown as "30 Nov". */
  timeline: { id: string; at: string; text: string }[];
  /** What owners say and what to answer, at most three. Empty: the section is left out. */
  ifSheSays: { id: string; quote: string; answer: string }[];
};

/** The answers the screen shows: three at most, and none with an empty quote or answer. */
export function sayBack(
  vm: Pick<BriefMoreVm, "ifSheSays">,
): BriefMoreVm["ifSheSays"] {
  return vm.ifSheSays
    .filter((item) => item.quote.trim() !== "" && item.answer.trim() !== "")
    .slice(0, 3);
}
