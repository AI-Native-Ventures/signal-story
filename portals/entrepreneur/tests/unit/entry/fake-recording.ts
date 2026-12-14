// The fakes the voice note tests record with: a clock the test moves, a microphone, MediaRecorder, an analyser and speech
// recognition. Nothing here touches a real microphone or the real clock.
import type {
  RecorderEnv,
  RecorderLike,
  RecognitionLike,
} from "../../../src/screens/useVoiceRecorder.ts";

type Timer = { id: number; at: number; every: number | null; run: () => void };

/** A clock that only moves when the test says so. `advance(ms)` runs every timer that falls due, in order. */
export class FakeClock {
  time = 1_000_000;
  private next = 1;
  private timers: Timer[] = [];

  now = () => this.time;
  setInterval = (run: () => void, ms: number): unknown => this.add(run, ms, ms);
  setTimeout = (run: () => void, ms: number): unknown =>
    this.add(run, ms, null);
  clearInterval = (handle: unknown): void => this.remove(handle);
  clearTimeout = (handle: unknown): void => this.remove(handle);

  /** How many timers are still waiting. */
  get pending(): number {
    return this.timers.length;
  }

  private add(run: () => void, ms: number, every: number | null): number {
    const id = this.next++;
    this.timers.push({ id, at: this.time + ms, every, run });
    return id;
  }

  private remove(handle: unknown): void {
    this.timers = this.timers.filter((timer) => timer.id !== handle);
  }

  advance(ms: number): void {
    const end = this.time + ms;
    for (;;) {
      const due = this.timers
        .filter((timer) => timer.at <= end)
        .sort((a, b) => a.at - b.at || a.id - b.id)[0];
      if (due === undefined) break;
      this.time = due.at;
      if (due.every === null) this.remove(due.id);
      else due.at += due.every;
      due.run();
    }
    this.time = end;
  }
}

/** The state of one fake microphone, shared by the fake stream, recorder and analyser. */
export class FakeMic {
  /** How loud the microphone is right now, 0 to 1. The analyser reads it. */
  loudness = 0;
  tracksStopped = 0;
  recorders: FakeRecorder[] = [];
  contextsClosed = 0;
  recognitions: FakeRecognition[] = [];
  /** Types the recorder says it can make. */
  supported = new Set<string>(["audio/webm;codecs=opus", "audio/mp4"]);
  /** The error the microphone request fails with, or null to allow it. */
  refuse: { name: string } | null = null;
  requests = 0;
  /** True: stop() hands over the data but never fires onstop, as a recorder that errored mid-take can. */
  stopSilent = false;
}

class FakeRecorder implements RecorderLike {
  state = "inactive";
  ondataavailable: ((event: { data: Blob }) => void) | null = null;
  onstop: (() => void) | null = null;
  onerror: (() => void) | null = null;
  stops = 0;
  readonly options: { mimeType?: string } | undefined;
  private readonly mic: FakeMic;
  constructor(mic: FakeMic, options: { mimeType?: string } | undefined) {
    this.options = options;
    this.mic = mic;
    mic.recorders.push(this);
  }
  start(): void {
    this.state = "recording";
  }
  stop(): void {
    this.stops += 1;
    this.state = "inactive";
    this.ondataavailable?.({
      data: new Blob(["voice"], { type: this.options?.mimeType ?? "" }),
    });
    if (!this.mic.stopSilent) this.onstop?.();
  }
}

class FakeRecognition implements RecognitionLike {
  continuous = false;
  interimResults = false;
  lang = "";
  onresult: RecognitionLike["onresult"] = null;
  onerror: (() => void) | null = null;
  onend: (() => void) | null = null;
  started = false;
  stopped = false;
  starts = 0;
  constructor(mic: FakeMic) {
    mic.recognitions.push(this);
  }
  start(): void {
    this.started = true;
    this.starts += 1;
  }
  stop(): void {
    this.stopped = true;
  }
  /** The browser ended recognition on its own, as Chrome does during a long take. */
  end(): void {
    this.onend?.();
  }
  /** The browser heard `text` (final). */
  hear(text: string): void {
    this.onresult?.({
      resultIndex: 0,
      results: [{ isFinal: true, 0: { transcript: text } }],
    });
  }
}

export type { FakeRecognition, FakeRecorder };

/** A recorder env over the fakes. `listen: false` leaves speech recognition out, as Firefox does. */
export function fakeEnv(
  clock: FakeClock,
  mic: FakeMic,
  options: { listen?: boolean; analyser?: boolean } = {},
): RecorderEnv {
  const { listen = true, analyser = true } = options;
  const stream = {
    getTracks: () => [
      {
        stop: () => {
          mic.tracksStopped += 1;
        },
      },
    ],
  } as unknown as MediaStream;
  class Recorder extends FakeRecorder {
    static isTypeSupported = (type: string) => mic.supported.has(type);
    constructor(_stream: MediaStream, opts?: { mimeType?: string }) {
      super(mic, opts);
    }
  }
  class Context {
    createAnalyser() {
      return {
        fftSize: 0,
        frequencyBinCount: 8,
        getByteTimeDomainData(into: Uint8Array) {
          into.fill(128 + Math.round(mic.loudness * 127));
        },
      };
    }
    createMediaStreamSource() {
      return { connect() {} };
    }
    close() {
      mic.contextsClosed += 1;
    }
  }
  class Recognition extends FakeRecognition {
    constructor() {
      super(mic);
    }
  }
  return {
    getUserMedia: async () => {
      mic.requests += 1;
      if (mic.refuse !== null)
        throw Object.assign(new Error("refused"), mic.refuse);
      return stream;
    },
    MediaRecorder: Recorder,
    AudioContext: analyser ? Context : undefined,
    SpeechRecognition: listen ? Recognition : undefined,
    now: clock.now,
    setInterval: clock.setInterval,
    clearInterval: clock.clearInterval,
    setTimeout: clock.setTimeout,
    clearTimeout: clock.clearTimeout,
  };
}
