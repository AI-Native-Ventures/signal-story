/**
 * The voice note upload: one multipart POST to /api/ss/team/apply/voice with the audio, how long it is, its 40 peaks and
 * what the browser heard. The relay answers 413 over 1.5 MB, 422 too_long over 40 seconds and 415 for anything that is not
 * audio.
 *
 * The portal's JSON client (portalApi) cannot send a file, so this makes the one call itself: same origin, the session
 * cookie, and the browser writes the multipart boundary (no Content-Type is set here). A failure is a VoiceUploadError
 * with the HTTP status and the server's error word, the same two things an ApiError has, so a screen reads both alike.
 */

/** The voice note path under the team API. */
export const VOICE_PATH = "/api/ss/team/apply/voice";

/** What a finished take hands over. */
export type VoiceTake = {
  blob: Blob;
  mime: string;
  /** Whole seconds. */
  seconds: number;
  /** PEAK_COUNT numbers from 0 to 1. */
  peaks: number[];
  transcript: string;
};

/** A failed upload: `status` 0 is a lost connection. `code` is the server's error word (too_long, ...), never text to show. */
export class VoiceUploadError extends Error {
  readonly status: number;
  readonly code: string;
  constructor(status: number, code: string) {
    super(`${status} ${code}`);
    this.name = "VoiceUploadError";
    this.status = status;
    this.code = code;
  }
}

/** A file name the audio goes under: the relay reads the type from the part, the name only has to end right. */
function fileName(mime: string): string {
  return mime.startsWith("audio/mp4") ? "voice.m4a" : "voice.webm";
}

/** The form the relay reads: audio, seconds, peaks (a JSON array of numbers) and transcript. */
export function voiceForm(take: VoiceTake): FormData {
  const form = new FormData();
  form.append("audio", take.blob, fileName(take.mime));
  form.append("seconds", String(take.seconds));
  form.append("peaks", JSON.stringify(take.peaks));
  form.append("transcript", take.transcript);
  return form;
}

async function errorWord(response: Response): Promise<string> {
  try {
    const body: unknown = await response.json();
    if (
      body !== null &&
      typeof body === "object" &&
      "error" in body &&
      typeof body.error === "string" &&
      body.error !== ""
    ) {
      return body.error;
    }
  } catch {
    // Not JSON: fall through to the status.
  }
  return `http_${response.status}`;
}

/** Sends the take. Resolves when the relay accepted it, throws a VoiceUploadError when it did not. */
export async function uploadVoiceNote(
  take: VoiceTake,
  send: typeof fetch = (...args) => fetch(...args),
): Promise<void> {
  let response: Response;
  try {
    response = await send(VOICE_PATH, {
      method: "POST",
      credentials: "same-origin",
      body: voiceForm(take),
    });
  } catch {
    throw new VoiceUploadError(0, "network");
  }
  if (!response.ok)
    throw new VoiceUploadError(response.status, await errorWord(response));
}
