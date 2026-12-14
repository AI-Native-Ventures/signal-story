/**
 * Joins the recorder and the upload to the voice note page's view model. The route (P5-T43) calls it, hands the view
 * model and the two taps to `VoiceScreen`, and moves on in `onSent`:
 *
 *   const note = useVoiceNote({ backHref: "/join/code", who, price, upload: uploadVoiceNote, onSent: goToSent });
 *   <VoiceScreen vm={note.vm} onRecord={note.onRecord} onSend={note.onSend} />
 *
 * One tap on "Send my application" is one upload: a second tap while the first is on its way does nothing, and after a
 * failed send the next tap sends again. After a send the relay accepted the button stays in its loading look until the
 * route moves on (`onSent`), so nothing can send the same note twice.
 */
import { useCallback, useRef, useState } from "react";
import type { VoiceProblem, VoiceVm } from "./Voice.vm.ts";
import { uploadProblem } from "./Voice.vm.ts";
import { type RecorderEnv, useVoiceRecorder } from "./useVoiceRecorder.ts";
import type { VoiceTake } from "./voiceUpload.ts";

export type UseVoiceNoteOptions = {
  backHref: string;
  who: string;
  price: string;
  /** The longest take, in seconds. The recorder stops by itself here. Default 30. */
  maxSeconds?: number;
  /** Sends a take. Resolves when the relay has it, throws `{ status, code }` when it did not (uploadVoiceNote does). */
  upload: (take: VoiceTake) => Promise<void>;
  /**
   * Called once the relay has the take, and expected to move the page on. Required on purpose: the button stays
   * in its loading look after a send the relay accepted, so a caller that forgets to move on is caught at compile
   * time here instead of stranding the person on this page.
   */
  onSent: () => void;
  /** The language speech recognition listens in, for example "zu-ZA". Default "en-ZA". */
  lang?: string;
  /** The browser's recording parts. Real ones when left out. */
  env?: RecorderEnv;
};

export function useVoiceNote({
  backHref,
  who,
  price,
  maxSeconds = 30,
  upload,
  onSent,
  lang,
  env,
}: UseVoiceNoteOptions) {
  const recorder = useVoiceRecorder({ maxSeconds, env, lang });
  const [sending, setSending] = useState(false);
  const [problem, setProblem] = useState<VoiceProblem>(null);
  // A ref, not the state: two taps in one frame both see the state as "not sending" until React has rendered.
  const inFlight = useRef(false);

  const vm: VoiceVm = {
    backHref,
    who,
    price,
    state: recorder.state,
    seconds: recorder.seconds,
    maxSeconds,
    sending,
    problem,
  };

  const { toggle } = recorder;
  const onRecord = useCallback(() => {
    if (inFlight.current) return;
    // A new take starts clean: the last failure is about the old one.
    setProblem(null);
    toggle();
  }, [toggle]);

  const { state, blob, mime, seconds, peaks, transcript } = recorder;
  const onSend = useCallback(async () => {
    if (inFlight.current || state !== "recorded" || blob === null) return;
    inFlight.current = true;
    setSending(true);
    setProblem(null);
    try {
      await upload({ blob, mime, seconds, peaks, transcript });
    } catch (failure) {
      const status =
        typeof failure === "object" && failure !== null && "status" in failure
          ? Number((failure as { status: unknown }).status)
          : 0;
      const code =
        typeof failure === "object" && failure !== null && "code" in failure
          ? String((failure as { code: unknown }).code)
          : "";
      setProblem(
        uploadProblem({ status: Number.isFinite(status) ? status : 0, code }),
      );
      inFlight.current = false;
      setSending(false);
      return;
    }
    onSent();
  }, [state, blob, mime, seconds, peaks, transcript, upload, onSent]);

  return { vm, onRecord, onSend };
}
