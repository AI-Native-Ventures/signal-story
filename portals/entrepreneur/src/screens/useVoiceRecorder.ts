/**
 * The recorder behind the voice note page: one tap starts a take, the next stops it, and it stops by itself at
 * `maxSeconds`. It hands back the take (the audio, how long, the 40 peaks, and what the browser heard when it can
 * listen) and never uploads anything: the page decides what to do with a take.
 *
 *   const rec = useVoiceRecorder({ maxSeconds: 30 });
 *   rec.state        // "idle" | "recording" | "recorded" | "denied" | "unsupported"
 *   rec.toggle()     // start a take, or stop the one that is running
 *
 * Everything the browser provides (the microphone, MediaRecorder, the analyser, speech recognition and the clock) comes in
 * through `env`, so a test can hand in fakes. `browserEnv()` is the real one.
 */
import { useCallback, useEffect, useRef, useState } from "react";
import { PEAK_COUNT, levelOf, peaksFromLevels } from "./peaks.ts";

/** idle: nothing recorded yet (or no take since the page opened). denied: the person said no to the microphone. unsupported: this browser cannot record. */
export type RecorderState =
  | "idle"
  | "recording"
  | "recorded"
  | "denied"
  | "unsupported";

/** What the page needs from one take. */
export type Take = {
  state: RecorderState;
  /** Whole seconds recorded: counts up while recording, final once recorded. */
  seconds: number;
  /** The audio, null until a take is recorded. A new take drops the old one at once. */
  blob: Blob | null;
  /** The type the audio was recorded in, "" until a take is recorded. */
  mime: string;
  /** PEAK_COUNT numbers from 0 to 1 once recorded, empty before. */
  peaks: number[];
  /** What the browser's speech recognition heard, "" when it cannot listen or heard nothing. */
  transcript: string;
};

/** The types we ask for, best first: Chrome and Firefox record webm with opus, Safari records mp4. */
export const MIME_CHOICES = ["audio/webm;codecs=opus", "audio/mp4"] as const;

/** How often the take is sampled for its clock and its shape. */
const SAMPLE_MS = 100;

/** How long to wait for a stopping recorder's onstop before settling the take without it. */
const STOP_WATCHDOG_MS = 1000;

// The slices of the browser's recording interfaces this file uses. The DOM library has MediaRecorder and the analyser;
// speech recognition is not in it, and a fake only has to supply these.
export type RecorderLike = {
  state: string;
  ondataavailable: ((event: { data: Blob }) => void) | null;
  onstop: (() => void) | null;
  onerror: (() => void) | null;
  start(): void;
  stop(): void;
};
export type RecorderCtor = {
  new (stream: MediaStream, options?: { mimeType?: string }): RecorderLike;
  isTypeSupported(type: string): boolean;
};
export type AnalyserLike = {
  fftSize: number;
  frequencyBinCount: number;
  getByteTimeDomainData(into: Uint8Array<ArrayBuffer>): void;
};
export type AudioContextLike = {
  createMediaStreamSource(stream: MediaStream): {
    connect(node: unknown): void;
  };
  createAnalyser(): AnalyserLike;
  close(): Promise<void> | void;
};
export type RecognitionLike = {
  continuous: boolean;
  interimResults: boolean;
  lang: string;
  onresult:
    | ((event: {
        resultIndex: number;
        results: ArrayLike<{ isFinal: boolean; 0: { transcript: string } }>;
      }) => void)
    | null;
  onerror: (() => void) | null;
  onend: (() => void) | null;
  start(): void;
  stop(): void;
};

export type RecorderEnv = {
  getUserMedia?: (constraints: MediaStreamConstraints) => Promise<MediaStream>;
  MediaRecorder?: RecorderCtor;
  AudioContext?: new () => AudioContextLike;
  SpeechRecognition?: new () => RecognitionLike;
  now(): number;
  setInterval(run: () => void, ms: number): unknown;
  clearInterval(handle: unknown): void;
  setTimeout(run: () => void, ms: number): unknown;
  clearTimeout(handle: unknown): void;
};

type Host = {
  navigator?: {
    mediaDevices?: {
      getUserMedia(constraints: MediaStreamConstraints): Promise<MediaStream>;
    };
  };
  MediaRecorder?: RecorderCtor;
  AudioContext?: new () => AudioContextLike;
  webkitAudioContext?: new () => AudioContextLike;
  SpeechRecognition?: new () => RecognitionLike;
  webkitSpeechRecognition?: new () => RecognitionLike;
};

/** The real browser, read when the recorder starts (so a page that loads late, or a test that swaps a global, is seen). */
export function browserEnv(): RecorderEnv {
  const host = globalThis as unknown as Host;
  const media = host.navigator?.mediaDevices;
  return {
    getUserMedia: media
      ? (constraints) => media.getUserMedia(constraints)
      : undefined,
    MediaRecorder: host.MediaRecorder,
    AudioContext: host.AudioContext ?? host.webkitAudioContext,
    SpeechRecognition: host.SpeechRecognition ?? host.webkitSpeechRecognition,
    now: () => Date.now(),
    setInterval: (run, ms) => globalThis.setInterval(run, ms),
    clearInterval: (handle) =>
      globalThis.clearInterval(handle as ReturnType<typeof setInterval>),
    setTimeout: (run, ms) => globalThis.setTimeout(run, ms),
    clearTimeout: (handle) =>
      globalThis.clearTimeout(handle as ReturnType<typeof setTimeout>),
  };
}

/** The first of MIME_CHOICES this recorder can make, or null when it can make none of them. */
export function pickMime(
  recorder: Pick<RecorderCtor, "isTypeSupported">,
): string | null {
  for (const type of MIME_CHOICES) {
    try {
      if (recorder.isTypeSupported(type)) return type;
    } catch {
      // A recorder that throws on a type cannot make it.
    }
  }
  return null;
}

const NO_TAKE: Take = {
  state: "idle",
  seconds: 0,
  blob: null,
  mime: "",
  peaks: [],
  transcript: "",
};

/** One running take: what has to be let go of when it ends. */
type Running = {
  id: number;
  recorder: RecorderLike;
  stream: MediaStream;
  context: AudioContextLike | null;
  recognition: RecognitionLike | null;
  tick: unknown;
  limit: unknown;
  watchdog: unknown;
  ctx: RecorderEnv;
  settle: (() => void) | null;
  settled: boolean;
  startedAt: number;
  levels: number[];
  transcript: string;
  stopping: boolean;
};

function errorName(error: unknown): string {
  return typeof error === "object" && error !== null && "name" in error
    ? String((error as { name: unknown }).name)
    : "";
}

export function useVoiceRecorder({
  maxSeconds = 30,
  env,
  lang = "en-ZA",
}: {
  maxSeconds?: number;
  env?: RecorderEnv;
  /** The language speech recognition listens in. The route passes the applicant's language; default "en-ZA". */
  lang?: string;
} = {}) {
  const [take, setTake] = useState<Take>(NO_TAKE);
  const running = useRef<Running | null>(null);
  // Counts every start. A permission answer or a stop that arrives for an older start is dropped.
  const generation = useRef(0);
  const asking = useRef(false);
  const envRef = useRef(env);
  envRef.current = env;
  const unmounted = useRef(false);

  const release = useCallback((run: Running, ctx: RecorderEnv) => {
    ctx.clearInterval(run.tick);
    ctx.clearTimeout(run.limit);
    ctx.clearTimeout(run.watchdog);
    for (const track of run.stream.getTracks()) track.stop();
    try {
      void run.context?.close();
    } catch {
      // The context is already closed.
    }
  }, []);

  /** Ends the running take (a tap, or the clock) and lets the recorder's own stop event deliver the audio. */
  const stop = useCallback(() => {
    const run = running.current;
    if (run === null || run.stopping) return;
    run.stopping = true;
    try {
      if (run.recorder.state !== "inactive") run.recorder.stop();
    } catch {
      // A recorder that is already stopped has nothing more to give.
    }
    try {
      run.recognition?.stop();
    } catch {
      // Recognition that never started has nothing to stop.
    }
    // Watchdog: a recorder that errors can stop without ever firing onstop, and then nothing settles the take.
    // Only arm it while this take is still running (a recorder that fired onstop inside stop() already settled,
    // and left no timer behind). A second later, settle it from what was handed over.
    if (running.current === run) {
      run.watchdog = run.ctx.setTimeout(() => {
        if (running.current === run) run.settle?.();
      }, STOP_WATCHDOG_MS);
    }
  }, []);

  const start = useCallback(async () => {
    if (asking.current || running.current !== null) return;
    const ctx = envRef.current ?? browserEnv();
    const Recorder = ctx.MediaRecorder;
    const mime = Recorder === undefined ? null : pickMime(Recorder);
    if (
      ctx.getUserMedia === undefined ||
      Recorder === undefined ||
      mime === null
    ) {
      setTake({ ...NO_TAKE, state: "unsupported" });
      return;
    }
    const id = generation.current + 1;
    generation.current = id;
    asking.current = true;
    let stream: MediaStream;
    try {
      stream = await ctx.getUserMedia({ audio: true });
    } catch (error) {
      asking.current = false;
      if (unmounted.current || generation.current !== id) return;
      const name = errorName(error);
      // No microphone at all, or one that cannot do what we ask, is not a refusal: this phone cannot record.
      const cannot =
        name === "NotFoundError" ||
        name === "OverconstrainedError" ||
        name === "NotSupportedError";
      setTake({ ...NO_TAKE, state: cannot ? "unsupported" : "denied" });
      return;
    }
    asking.current = false;
    if (unmounted.current || generation.current !== id) {
      for (const track of stream.getTracks()) track.stop();
      return;
    }

    // A new take: the old audio is dropped now, not when the new one ends.
    setTake({ ...NO_TAKE, state: "recording" });

    const chunks: Blob[] = [];
    let recorder: RecorderLike;
    try {
      recorder = new Recorder(stream, { mimeType: mime });
    } catch {
      for (const track of stream.getTracks()) track.stop();
      setTake({ ...NO_TAKE, state: "unsupported" });
      return;
    }

    let context: AudioContextLike | null = null;
    let analyser: AnalyserLike | null = null;
    try {
      if (ctx.AudioContext !== undefined) {
        context = new ctx.AudioContext();
        analyser = context.createAnalyser();
        analyser.fftSize = 256;
        context.createMediaStreamSource(stream).connect(analyser);
      }
    } catch {
      // No shape without an analyser: the peaks are zeros and the take is still good.
      analyser = null;
    }

    const run: Running = {
      id,
      recorder,
      stream,
      context,
      recognition: null,
      tick: null,
      limit: null,
      watchdog: null,
      ctx,
      settle: null,
      settled: false,
      startedAt: ctx.now(),
      levels: [],
      transcript: "",
      stopping: false,
    };

    // What the browser hears, when it can listen. It is a bonus: any failure here leaves the transcript empty.
    if (ctx.SpeechRecognition !== undefined) {
      try {
        const recognition = new ctx.SpeechRecognition();
        recognition.continuous = true;
        recognition.interimResults = false;
        recognition.lang = lang;
        recognition.onresult = (event) => {
          for (let i = event.resultIndex; i < event.results.length; i += 1) {
            const result = event.results[i];
            if (result?.isFinal)
              run.transcript =
                `${run.transcript} ${result[0].transcript}`.trim();
          }
          // The last words can arrive just after the stop: keep the take's transcript current.
          setTake((now) =>
            now.state === "recorded" && generation.current === run.id
              ? { ...now, transcript: run.transcript }
              : now,
          );
        };
        recognition.onerror = () => {};
        recognition.onend = () => {
          // Browsers end recognition on their own during a long take. While this take runs, start it again; a
          // take that is stopping (or already settled) stays stopped.
          if (run.stopping || running.current !== run) return;
          try {
            recognition.start();
          } catch {
            // It ended for good: the transcript stays as heard so far.
          }
        };
        recognition.start();
        run.recognition = recognition;
      } catch {
        run.recognition = null;
      }
    }

    recorder.ondataavailable = (event) => {
      if (event.data.size > 0) chunks.push(event.data);
    };
    recorder.onerror = () => stop();
    // Settling the take, from the recorder's onstop or from the stop watchdog when onstop never comes. The seconds
    // floor, as the ticking clock the person watched floored: a 12.6 second tap reports 12, not 13.
    const settle = () => {
      if (run.settled) return;
      run.settled = true;
      release(run, ctx);
      if (running.current === run) running.current = null;
      if (unmounted.current || generation.current !== run.id) return;
      const elapsed = Math.max(0, ctx.now() - run.startedAt);
      const seconds = Math.min(maxSeconds, Math.floor(elapsed / 1000));
      setTake({
        state: "recorded",
        seconds,
        blob: new Blob(chunks, { type: mime }),
        mime,
        peaks: peaksFromLevels(run.levels, PEAK_COUNT),
        transcript: run.transcript,
      });
    };
    run.settle = settle;
    recorder.onstop = settle;

    running.current = run;
    run.tick = ctx.setInterval(() => {
      if (run.stopping) return;
      if (analyser !== null) {
        const bytes = new Uint8Array(analyser.frequencyBinCount);
        analyser.getByteTimeDomainData(bytes);
        run.levels.push(levelOf(bytes));
      }
      const seconds = Math.min(
        maxSeconds,
        Math.floor((ctx.now() - run.startedAt) / 1000),
      );
      setTake((now) =>
        now.state === "recording" && now.seconds !== seconds
          ? { ...now, seconds }
          : now,
      );
    }, SAMPLE_MS);
    // The limit is its own timer, so the take ends at maxSeconds whatever the sampling is doing.
    run.limit = ctx.setTimeout(stop, maxSeconds * 1000);
    try {
      recorder.start();
    } catch {
      release(run, ctx);
      running.current = null;
      setTake({ ...NO_TAKE, state: "unsupported" });
    }
  }, [lang, maxSeconds, release, stop]);

  /** One tap: stops the take that is running, or starts a new one (which drops the one before). */
  const toggle = useCallback(() => {
    if (running.current !== null) stop();
    else void start();
  }, [start, stop]);

  useEffect(() => {
    unmounted.current = false;
    return () => {
      unmounted.current = true;
      generation.current += 1;
      const run = running.current;
      if (run === null) return;
      running.current = null;
      const ctx = envRef.current ?? browserEnv();
      run.recorder.onstop = null;
      run.recorder.ondataavailable = null;
      try {
        if (run.recorder.state !== "inactive") run.recorder.stop();
      } catch {
        // Already stopped.
      }
      try {
        run.recognition?.stop();
      } catch {
        // Never started.
      }
      release(run, ctx);
    };
  }, [release]);

  return { ...take, start, stop, toggle };
}
