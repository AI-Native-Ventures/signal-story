/**
 * The "About you" page (board entrepreneur/ApplyForm): name, WhatsApp number, where you live, the languages you speak
 * and the hours you can work. The view model is the whole form, so the screen holds no copy of it: every change is a
 * new view model made by the functions below, and `applyRequest` is the body of POST /api/ss/team/apply.
 */

/**
 * What a person can say they speak, in the order the board draws the pills. `other` is a pill, not a language code:
 * it is posted as the word "other", so the office can see the person picked it. The store takes speaks as a list of
 * words (ss_entrepreneurs.speaks, Vec<String>) and no relay validation of the codes exists in this checkout; when
 * the apply endpoint lands, it must keep accepting "other" or this list changes with it.
 */
export const SPEAKS = ["en", "zu", "st", "ts", "xh", "other"] as const;
export type Speaks = (typeof SPEAKS)[number];

/** The hour choices, as the server stores them (ss_entrepreneurs.hours_per_week), in the order the board draws them. */
export const HOUR_CHOICES = ["under_10", "10_to_20", "over_20"] as const;
export type HoursChoice = (typeof HOUR_CHOICES)[number];

/** Why the last send failed, as a word the screen turns into a sentence. null: nothing failed. */
export type ApplyFormProblem = "closed" | "too_soon" | "network" | null;

export type ApplyFormVm = {
  /** Where the back arrow goes: the first page of the apply flow. */
  backHref: string;
  name: string;
  /** The WhatsApp number as typed. The server reads any South African way of writing it. */
  cell: string;
  /** Where the person lives. */
  area: string;
  /** The languages picked, in the order they were picked. */
  speaks: Speaks[];
  /** The hours picked, or null when none is. */
  hours: HoursChoice | null;
  /** The request is on its way: "Next" shows the loading look and ignores taps. */
  sending: boolean;
  problem: ApplyFormProblem;
};

/** The body of POST /api/ss/team/apply. `hoursPerWeek` is left out until a choice is made. */
export type ApplyRequest = {
  name: string;
  cell: string;
  area: string;
  speaks: Speaks[];
  hoursPerWeek?: HoursChoice;
};

/** An empty form, English not yet picked. */
export function emptyApplyForm(backHref: string): ApplyFormVm {
  return {
    backHref,
    name: "",
    cell: "",
    area: "",
    speaks: [],
    hours: null,
    sending: false,
    problem: null,
  };
}

/** The text of one field changed. A new edit clears the last failure. */
export function setText(
  vm: ApplyFormVm,
  field: "name" | "cell" | "area",
  value: string,
): ApplyFormVm {
  return { ...vm, [field]: value, problem: null };
}

/** A language pill was tapped: picked becomes unpicked and the other way round. A new pick goes to the end. */
export function toggleSpeaks(vm: ApplyFormVm, code: Speaks): ApplyFormVm {
  const speaks = vm.speaks.includes(code)
    ? vm.speaks.filter((c) => c !== code)
    : [...vm.speaks, code];
  return { ...vm, speaks, problem: null };
}

/** An hours pill was tapped. One choice at a time. */
export function pickHours(vm: ApplyFormVm, hours: HoursChoice): ApplyFormVm {
  return { ...vm, hours, problem: null };
}

const filled = (text: string) => text.trim() !== "";

/** The name, the WhatsApp number and where the person lives are all filled. */
export function fieldsFilled(vm: ApplyFormVm): boolean {
  return filled(vm.name) && filled(vm.cell) && filled(vm.area);
}

/** "Next" works once the three fields are filled, and nothing is being sent. */
export function canGoNext(vm: ApplyFormVm): boolean {
  return fieldsFilled(vm) && !vm.sending;
}

/** What "Next" posts. */
export function applyRequest(vm: ApplyFormVm): ApplyRequest {
  const body: ApplyRequest = {
    name: vm.name.trim(),
    cell: vm.cell.trim(),
    area: vm.area.trim(),
    speaks: [...vm.speaks],
  };
  if (vm.hours !== null) body.hoursPerWeek = vm.hours;
  return body;
}

/** "Next" was tapped and the request left: the loading look. */
export function sendStarted(vm: ApplyFormVm): ApplyFormVm {
  return { ...vm, sending: true, problem: null };
}

/**
 * The request failed. 403 apply_closed (only invited people may apply) and 409 too_soon (a recent no) get their own
 * sentence, anything else, a lost connection included, is "network". The person's answers stay as they typed them.
 */
export function sendFailed(
  vm: ApplyFormVm,
  failure: { status: number; code: string },
): ApplyFormVm {
  const problem: ApplyFormProblem =
    failure.status === 403 && failure.code === "apply_closed"
      ? "closed"
      : failure.status === 409 && failure.code === "too_soon"
        ? "too_soon"
        : "network";
  return { ...vm, sending: false, problem };
}
