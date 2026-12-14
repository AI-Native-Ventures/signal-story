/**
 * The voice note page (board entrepreneur/Voice): "Sell it to us in 30 seconds". The page shows the recorder's state and
 * the upload's; it records and sends nothing itself (useVoiceNote.ts joins the recorder and the upload to this view model).
 */
import type { RecorderState } from "./useVoiceRecorder.ts";

/** Why the upload failed, as a word the screen turns into a sentence. null: it did not. */
export type VoiceProblem =
  | "too_big"
  | "too_long"
  | "not_audio"
  | "network"
  | null;

export type VoiceVm = {
  /** Where the back arrow goes: the confirm the number page. */
  backHref: string;
  /** Who the person is told to call, as a phrase after "You are calling", for example "a hair salon owner". */
  who: string;
  /** The monthly price in the pitch, as shown, for example "R500". */
  price: string;
  state: RecorderState;
  /** Whole seconds recorded so far, or in the take. */
  seconds: number;
  /** The longest a take may be. The recorder stops by itself here. */
  maxSeconds: number;
  /** The take is on its way to the office: "Send my application" shows the loading look. */
  sending: boolean;
  problem: VoiceProblem;
};

/** "Send my application" works once a take exists and nothing is being sent. */
export function canSend(vm: VoiceVm): boolean {
  return vm.state === "recorded" && !vm.sending;
}

/** The record button works unless the take is being sent. */
export function canRecord(vm: VoiceVm): boolean {
  return !vm.sending;
}

/** The sentence under the title bar for a state that stops recording, or null when recording can go on. */
export function recorderProblem(vm: VoiceVm): "denied" | "unsupported" | null {
  return vm.state === "denied" || vm.state === "unsupported" ? vm.state : null;
}

/** A failed upload as the problem word the page shows: 413 too_big, 422 too_long, 415 not_audio, anything else network. */
export function uploadProblem(failure: {
  status: number;
  code?: string;
}): Exclude<VoiceProblem, null> {
  if (failure.status === 413) return "too_big";
  if (failure.status === 422 && failure.code === "too_long") return "too_long";
  if (failure.status === 415) return "not_audio";
  return "network";
}
