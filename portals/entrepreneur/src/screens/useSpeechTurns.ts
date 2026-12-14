import { useEffect, useRef, useState } from "react";

/**
 * The part of the browser's SpeechRecognition (Chrome, Safari) the practice call uses. Typed here because the DOM lib does
 * not carry it, and so a test can hand over a fake.
 */
export type RecognitionResult = {
  isFinal: boolean;
  0: { transcript: string };
  length: number;
};
export type RecognitionEvent = {
  resultIndex: number;
  results: ArrayLike<RecognitionResult>;
};
export type Recognition = {
  continuous: boolean;
  interimResults: boolean;
  lang: string;
  start(): void;
  stop(): void;
  abort(): void;
  onstart: (() => void) | null;
  onend: (() => void) | null;
  onresult: ((event: RecognitionEvent) => void) | null;
  onerror: ((event: { error: string }) => void) | null;
};

/** Makes one recognizer, or null when this browser has none. */
export type RecognitionFactory = () => Recognition | null;

/** The browser's own recognizer (`SpeechRecognition`, or `webkitSpeechRecognition` in Chrome and Safari), or null. */
export const browserRecognition: RecognitionFactory = () => {
  const scope = globalThis as unknown as {
    SpeechRecognition?: new () => Recognition;
    webkitSpeechRecognition?: new () => Recognition;
  };
  const Make = scope.SpeechRecognition ?? scope.webkitSpeechRecognition;
  return Make === undefined ? null : new Make();
};

export type SpeechTurnsOptions = {
  /** One call per final sentence she said (never an interim guess), already trimmed, never empty. */
  onTurn: (text: string) => void;
  /** Where the recognizer comes from. The browser's own by default; a test hands over a fake. */
  createRecognition?: RecognitionFactory;
  /** What she speaks. South African English. */
  lang?: string;
};

export type SpeechTurns = {
  /** The microphone is open and the browser is listening. */
  listening: boolean;
  /** She muted herself: nothing is listened to or sent. */
  muted: boolean;
  setMuted: (muted: boolean) => void;
  /** This browser can listen at all. When it cannot, the screens say "Use Chrome or Safari". */
  supported: boolean;
};

/** Errors after which listening again would only fail again (no permission, no microphone): the hook stops for good. */
const FATAL = new Set([
  "not-allowed",
  "service-not-allowed",
  "audio-capture",
  "language-not-supported",
]);

/**
 * Listens while she talks (continuous, final results only) and gives each finished sentence to `onTurn`. Muting stops the
 * recognizer and unmuting starts it again. Closing the screen stops it. The browser ends a continuous session now and then
 * on its own: while she has not muted, it starts again.
 */
export function useSpeechTurns({
  onTurn,
  createRecognition = browserRecognition,
  lang = "en-ZA",
}: SpeechTurnsOptions): SpeechTurns {
  const [recognition] = useState(createRecognition);
  const [muted, setMuted] = useState(false);
  const [listening, setListening] = useState(false);
  const latest = useRef(onTurn);
  latest.current = onTurn;

  useEffect(() => {
    if (recognition === null || muted) return;
    let wanted = true;
    recognition.continuous = true;
    recognition.interimResults = false;
    recognition.lang = lang;
    recognition.onstart = () => setListening(true);
    recognition.onresult = (event) => {
      for (let at = event.resultIndex; at < event.results.length; at++) {
        const result = event.results[at];
        if (result === undefined || !result.isFinal) continue;
        const text = (result[0]?.transcript ?? "").trim();
        if (text !== "") latest.current(text);
      }
    };
    recognition.onerror = (event) => {
      if (FATAL.has(event.error)) {
        wanted = false;
        setListening(false);
      }
    };
    recognition.onend = () => {
      setListening(false);
      if (!wanted) return;
      try {
        recognition.start();
      } catch {
        // Already started: the browser is still listening.
      }
    };
    try {
      recognition.start();
    } catch {
      wanted = false;
    }
    return () => {
      wanted = false;
      recognition.onstart = null;
      recognition.onresult = null;
      recognition.onerror = null;
      recognition.onend = null;
      try {
        recognition.stop();
      } catch {
        // Not started: nothing to stop.
      }
      setListening(false);
    };
  }, [recognition, muted, lang]);

  return { listening, muted, setMuted, supported: recognition !== null };
}
