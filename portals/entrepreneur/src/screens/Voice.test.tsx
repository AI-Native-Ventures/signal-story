// entrepreneur/Voice behaviour: the recorder (a fake microphone, MediaRecorder and clock), the 40 peaks, the upload, and the page that
// shows them. The pixels and the exact copy are checked by `pnpm -C portals/entrepreneur test:screens` (entrepreneur/Voice).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import {
  FakeClock,
  FakeMic,
  fakeEnv,
} from "../../tests/unit/entry/fake-recording.ts";
import { testing, installDom } from "../../tests/unit/entry/dom-kit.ts";
import { PEAK_COUNT, levelOf, peaksFromLevels } from "./peaks.ts";
import { type VoiceVm, canSend, uploadProblem } from "./Voice.vm.ts";
import {
  VOICE_PATH,
  type VoiceTake,
  VoiceUploadError,
  uploadVoiceNote,
  voiceForm,
} from "./voiceUpload.ts";

const fixture: VoiceVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/Voice.json",
    ),
    "utf8",
  ),
);

installDom();

/** The recorder hook over the fakes, with the test's own clock. */
async function recorder(
  options: {
    listen?: boolean;
    analyser?: boolean;
    lang?: string;
    setup?: (mic: FakeMic) => void;
  } = {},
) {
  const { renderHook, act } = await testing();
  const { useVoiceRecorder } = await import("./useVoiceRecorder.ts");
  const clock = new FakeClock();
  const mic = new FakeMic();
  options.setup?.(mic);
  const env = fakeEnv(clock, mic, options);
  const view = renderHook(() =>
    useVoiceRecorder({ maxSeconds: 30, env, lang: options.lang }),
  );
  const tap = () => act(async () => view.result.current.toggle());
  const wait = (ms: number) => act(async () => clock.advance(ms));
  return { ...view, act, clock, mic, tap, wait };
}

test("a take stops by itself at exactly 30 seconds", async () => {
  const { result, tap, wait, mic, clock } = await recorder();
  assert.equal(result.current.state, "idle");
  await tap();
  assert.equal(result.current.state, "recording");
  await wait(29_900);
  assert.equal(
    result.current.state,
    "recording",
    "29.9 seconds in, still going",
  );
  assert.equal(result.current.seconds, 29);
  assert.equal(mic.recorders[0]?.stops, 0);
  await wait(100);
  assert.equal(result.current.state, "recorded");
  assert.equal(result.current.seconds, 30);
  assert.equal(mic.recorders[0]?.stops, 1, "the recorder was stopped once");
  assert.ok((result.current.blob?.size ?? 0) > 0);
  assert.equal(mic.tracksStopped, 1, "the microphone is let go");
  assert.equal(mic.contextsClosed, 1);
  assert.equal(clock.pending, 0, "no timer is left running");
  await wait(5_000);
  assert.equal(result.current.seconds, 30);
});

test("a tap stops the take early with the seconds that went by", async () => {
  const { result, tap, wait } = await recorder();
  await tap();
  await wait(12_400);
  assert.equal(result.current.seconds, 12);
  await tap();
  assert.equal(result.current.state, "recorded");
  assert.equal(result.current.seconds, 12);
});

test("a take stopped at 12.6 seconds reports 12, the seconds the person saw ticking", async () => {
  const { result, tap, wait } = await recorder();
  await tap();
  await wait(12_600);
  assert.equal(result.current.seconds, 12, "the clock floors while recording");
  await tap();
  assert.equal(result.current.state, "recorded");
  assert.equal(result.current.seconds, 12, "the uploaded seconds floor too");
});

test("a recorder that errors and never fires onstop still settles the take", async () => {
  const { result, tap, wait, mic, clock, act } = await recorder({
    setup: (m) => {
      m.stopSilent = true;
    },
  });
  await tap();
  await wait(2_000);
  act(() => mic.recorders[0]?.onerror?.());
  assert.equal(
    result.current.state,
    "recording",
    "no onstop yet: the watchdog has not fired",
  );
  await wait(1_000);
  assert.equal(
    result.current.state,
    "recorded",
    "the watchdog settles the take",
  );
  assert.ok(
    (result.current.blob?.size ?? 0) > 0,
    "the audio handed over is kept",
  );
  assert.equal(clock.pending, 0, "no timer is left running");
  await tap();
  assert.equal(result.current.state, "recording", "a new take can start");
});

test("recognition restarts when the browser ends it mid-take, in the language it was given", async () => {
  const { result, tap, wait, mic, act } = await recorder({ lang: "zu-ZA" });
  await tap();
  const recognition = mic.recognitions[0];
  assert.ok(recognition);
  assert.equal(recognition.lang, "zu-ZA");
  assert.equal(recognition.starts, 1);
  act(() => recognition.end());
  assert.equal(recognition.starts, 2, "an end while recording restarts it");
  await wait(3_000);
  await tap();
  assert.equal(result.current.state, "recorded");
  assert.ok(recognition.stopped, "listening stops with the take");
  act(() => recognition.end());
  assert.equal(recognition.starts, 2, "an end after the stop restarts nothing");
});

test("a new tap starts a new take and drops the old blob at once", async () => {
  const { result, tap, wait, mic } = await recorder();
  await tap();
  await wait(4_000);
  await tap();
  const first = result.current.blob;
  assert.ok(first !== null);
  assert.equal(result.current.state, "recorded");
  await tap();
  assert.equal(result.current.state, "recording");
  assert.equal(
    result.current.blob,
    null,
    "the old audio is gone the moment a new take starts",
  );
  assert.deepEqual(
    [
      result.current.seconds,
      result.current.peaks.length,
      result.current.transcript,
    ],
    [0, 0, ""],
  );
  await wait(2_000);
  await tap();
  assert.equal(result.current.state, "recorded");
  assert.notEqual(result.current.blob, first);
  assert.equal(result.current.seconds, 2);
  assert.equal(mic.recorders.length, 2);
});

test("the type is audio/webm;codecs=opus, falls back to audio/mp4, and no type at all is unsupported", async () => {
  const both = await recorder();
  await both.tap();
  assert.equal(
    both.mic.recorders[0]?.options?.mimeType,
    "audio/webm;codecs=opus",
  );
  await both.tap();
  assert.equal(both.result.current.mime, "audio/webm;codecs=opus");
  assert.equal(both.result.current.blob?.type, "audio/webm;codecs=opus");

  const safari = await recorder({
    setup: (mic) => mic.supported.delete("audio/webm;codecs=opus"),
  });
  await safari.tap();
  assert.equal(safari.mic.recorders[0]?.options?.mimeType, "audio/mp4");
  await safari.tap();
  assert.equal(safari.result.current.mime, "audio/mp4");
  assert.equal(safari.result.current.blob?.type, "audio/mp4");

  const none = await recorder({ setup: (mic) => mic.supported.clear() });
  await none.tap();
  assert.equal(none.result.current.state, "unsupported");
  assert.equal(
    none.mic.requests,
    0,
    "no microphone request for a browser that cannot record",
  );
});

test("peaks are 40 values from 0 to 1 for a 3 second take and for a 30 second take", async () => {
  for (const seconds of [3, 30]) {
    const { result, tap, wait, mic } = await recorder();
    await tap();
    // A voice that gets louder and softer: the level moves a little every 100 ms.
    for (let step = 0; step < seconds * 10; step += 1) {
      mic.loudness = 0.1 + 0.8 * Math.abs(Math.sin(step / 7));
      await wait(100);
    }
    if (result.current.state === "recording") await tap();
    assert.equal(result.current.state, "recorded", `${seconds} s`);
    const { peaks } = result.current;
    assert.equal(peaks.length, 40, `${seconds} s`);
    assert.ok(
      peaks.every((p) => Number.isFinite(p) && p >= 0 && p <= 1),
      `${seconds} s: every peak is 0 to 1`,
    );
    assert.equal(Math.max(...peaks), 1, "the loudest bar is 1");
    assert.ok(Math.min(...peaks) < 1, "the bars differ");
  }
});

test("a browser without an analyser still records, with 40 flat peaks", async () => {
  const { result, tap, wait } = await recorder({ analyser: false });
  await tap();
  await wait(1_000);
  await tap();
  assert.equal(result.current.state, "recorded");
  assert.deepEqual(
    result.current.peaks,
    Array.from({ length: 40 }, () => 0),
  );
});

test("peaksFromLevels: 40 bars for any length, nothing to scale is zeros, bad numbers are cleaned", () => {
  assert.equal(PEAK_COUNT, 40);
  for (const n of [0, 1, 5, 39, 40, 41, 300]) {
    const peaks = peaksFromLevels(
      Array.from({ length: n }, (_, i) => ((i * 37) % 100) / 100),
    );
    assert.equal(peaks.length, 40, `${n} samples`);
    assert.ok(
      peaks.every((p) => p >= 0 && p <= 1),
      `${n} samples`,
    );
  }
  assert.deepEqual(
    peaksFromLevels([]),
    Array.from({ length: 40 }, () => 0),
  );
  assert.deepEqual(
    peaksFromLevels([0, 0, 0]),
    Array.from({ length: 40 }, () => 0),
  );
  const odd = peaksFromLevels([Number.NaN, -3, 7, 0.5]);
  assert.ok(odd.every((p) => p >= 0 && p <= 1));
  assert.equal(Math.max(...odd), 1);
  // The loudest sample of each share of the take wins its bar.
  const ramp = peaksFromLevels(Array.from({ length: 400 }, (_, i) => i / 399));
  const [first, mid, last] = [ramp[0] ?? -1, ramp[20] ?? -1, ramp[39] ?? -1];
  assert.ok(last === 1 && first < mid && mid < last);
  assert.equal(levelOf(Uint8Array.from([128, 128, 128])), 0);
  assert.equal(levelOf(Uint8Array.from([128, 255, 0])), 1);
  assert.equal(levelOf(Uint8Array.from([192])), 0.5);
});

test("the microphone refused: the state is denied, and a later tap asks again", async () => {
  const { result, tap, mic } = await recorder({
    setup: (m) => (m.refuse = { name: "NotAllowedError" }),
  });
  await tap();
  assert.equal(result.current.state, "denied");
  assert.equal(mic.recorders.length, 0);
  mic.refuse = null;
  await tap();
  assert.equal(result.current.state, "recording");
  assert.equal(mic.requests, 2);
});

test("no microphone on the phone is unsupported, not denied", async () => {
  const { result, tap } = await recorder({
    setup: (m) => (m.refuse = { name: "NotFoundError" }),
  });
  await tap();
  assert.equal(result.current.state, "unsupported");
});

test("without speech recognition the transcript stays empty and the take is still good; with it the words come through", async () => {
  const quiet = await recorder({ listen: false });
  await quiet.tap();
  await quiet.wait(2_000);
  await quiet.tap();
  assert.equal(quiet.result.current.state, "recorded");
  assert.equal(quiet.result.current.transcript, "");
  assert.ok(quiet.result.current.blob !== null);

  const heard = await recorder();
  await heard.tap();
  const recognition = heard.mic.recognitions[0];
  assert.ok(recognition?.started);
  const { act } = await testing();
  act(() => recognition?.hear("Hello, I sell websites"));
  act(() => recognition?.hear("for R500 a month"));
  await heard.wait(3_000);
  await heard.tap();
  assert.equal(
    heard.result.current.transcript,
    "Hello, I sell websites for R500 a month",
  );
  assert.ok(recognition?.stopped, "listening stops with the take");
  act(() => recognition?.hear("and three posts a week"));
  assert.equal(
    heard.result.current.transcript,
    "Hello, I sell websites for R500 a month and three posts a week",
    "words that arrive just after the stop are kept",
  );
});

test("leaving the page mid take lets the microphone and the timers go", async () => {
  const { tap, wait, unmount, mic, clock } = await recorder();
  await tap();
  await wait(1_000);
  unmount();
  assert.equal(mic.tracksStopped, 1);
  assert.equal(clock.pending, 0);
});

test("a tap while the permission question is open does not start a second take", async () => {
  const { renderHook, act } = await testing();
  const { useVoiceRecorder } = await import("./useVoiceRecorder.ts");
  const clock = new FakeClock();
  const mic = new FakeMic();
  const env = fakeEnv(clock, mic);
  let allow: () => void = () => {};
  const open = new Promise<void>((resolve) => {
    allow = resolve;
  });
  const slow = {
    ...env,
    getUserMedia: async (c: MediaStreamConstraints) => {
      await open;
      return env.getUserMedia?.(c) as Promise<MediaStream>;
    },
  };
  const { result } = renderHook(() =>
    useVoiceRecorder({ maxSeconds: 30, env: slow }),
  );
  await act(async () => {
    result.current.toggle();
    result.current.toggle();
  });
  allow();
  await act(async () => {});
  assert.equal(mic.recorders.length, 1);
  assert.equal(result.current.state, "recording");
});

// ---------------------------------------------------------------- the page

async function draw(
  vm: VoiceVm,
  handlers: { onRecord?: () => void; onSend?: () => void } = {},
) {
  const { render, within, fireEvent } = await testing();
  const { VoiceScreen } = await import("./Voice.tsx");
  const view = render(<VoiceScreen vm={vm} {...handlers} />);
  return { ...view, fireEvent, body: within(document.body), VoiceScreen };
}

test("the board: the pitch, the record button, 0:00 of 0:30 and Send my application", async () => {
  const { body } = await draw(fixture);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Sell it to us in 30 seconds",
  );
  assert.ok(
    body.getByText(
      "Tell her why she needs a website and 3 posts a week for R500 a month.",
    ),
  );
  assert.ok(body.getByText("You are calling a hair salon owner"));
  assert.ok(body.getByRole("button", { name: "Record" }));
  assert.ok(body.getByText("Tap to record. You can try again."));
  const clock = body.getByText(
    (_, node) =>
      node?.tagName === "SPAN" && node.textContent === "0:00 of 0:30",
  );
  assert.ok(clock);
  assert.ok(body.getByRole("button", { name: "Send my application" }));
});

test("Send my application is disabled until a take exists, then calls onSend once per tap", async () => {
  const sent: number[] = [];
  const { body, fireEvent, rerender, VoiceScreen } = await draw(fixture, {
    onSend: () => sent.push(1),
  });
  const send = () => body.getByRole("button", { name: "Send my application" });
  assert.equal(send().getAttribute("aria-disabled"), "true");
  fireEvent.click(send());
  assert.equal(sent.length, 0);
  for (const state of ["recording", "denied", "unsupported", "idle"] as const) {
    rerender(
      <VoiceScreen vm={{ ...fixture, state }} onSend={() => sent.push(1)} />,
    );
    fireEvent.click(send());
  }
  assert.equal(sent.length, 0, "no take in any of those states");
  rerender(
    <VoiceScreen
      vm={{ ...fixture, state: "recorded", seconds: 12 }}
      onSend={() => sent.push(1)}
    />,
  );
  assert.equal(send().getAttribute("aria-disabled"), null);
  fireEvent.click(send());
  assert.equal(sent.length, 1);
  assert.equal(canSend({ ...fixture, state: "recorded" }), true);
  assert.equal(
    canSend({ ...fixture, state: "recorded", sending: true }),
    false,
  );
});

test("while sending, Send shows the loading look and a tap does nothing", async () => {
  const sent: number[] = [];
  const { body, fireEvent } = await draw(
    { ...fixture, state: "recorded", seconds: 12, sending: true },
    { onSend: () => sent.push(1) },
  );
  const send = body.getByRole("button", { name: "Send my application" });
  assert.equal(send.getAttribute("aria-busy"), "true");
  fireEvent.click(send);
  assert.equal(sent.length, 0);
  const record = body.getByRole("button", { name: "Record" });
  assert.equal(
    record.getAttribute("aria-disabled"),
    "true",
    "no new take while one is being sent",
  );
});

test("the clock and the hint follow the state; a tap on the round button calls onRecord", async () => {
  const taps: number[] = [];
  const { body, fireEvent, rerender, VoiceScreen } = await draw(fixture, {
    onRecord: () => taps.push(1),
  });
  fireEvent.click(body.getByRole("button", { name: "Record" }));
  assert.equal(taps.length, 1);
  rerender(
    <VoiceScreen
      vm={{ ...fixture, state: "recording", seconds: 7 }}
      onRecord={() => taps.push(1)}
    />,
  );
  assert.ok(
    body.getByText(
      (_, node) =>
        node?.tagName === "SPAN" && node.textContent === "0:07 of 0:30",
    ),
  );
  assert.ok(body.getByText("Recording. Tap to stop."));
  fireEvent.click(body.getByRole("button", { name: "Stop" }));
  assert.equal(taps.length, 2);
  rerender(
    <VoiceScreen
      vm={{ ...fixture, state: "recorded", seconds: 30 }}
      onRecord={() => taps.push(1)}
    />,
  );
  assert.ok(body.getByText("Tap to record again."));
  assert.ok(
    body.getByText(
      (_, node) =>
        node?.tagName === "SPAN" && node.textContent === "0:30 of 0:30",
    ),
  );
});

test("microphone refused shows the error state: Allow the microphone to record", async () => {
  const { body, rerender, VoiceScreen } = await draw({
    ...fixture,
    state: "denied",
  });
  assert.equal(
    body
      .getByRole("alert")
      .textContent?.includes("Allow the microphone to record"),
    true,
  );
  rerender(<VoiceScreen vm={{ ...fixture, state: "unsupported" }} />);
  assert.ok(
    body.getByText("This phone cannot record here. Try another browser."),
  );
  rerender(<VoiceScreen vm={{ ...fixture, state: "idle" }} />);
  assert.equal(body.queryByRole("alert"), null);
});

test("an upload failure has its own sentence per cause", async () => {
  const { body, rerender, VoiceScreen } = await draw({
    ...fixture,
    state: "recorded",
    seconds: 5,
    problem: "network",
  });
  assert.ok(
    body.getByText("That did not send. Check your connection and try again."),
  );
  const words: Record<string, string> = {
    too_big: "That recording is too big. Try a shorter one.",
    too_long: "That recording is too long. Try a shorter one.",
    not_audio: "That was not a sound recording. Try again.",
  };
  for (const [problem, sentence] of Object.entries(words)) {
    rerender(
      <VoiceScreen
        vm={{
          ...fixture,
          state: "recorded",
          seconds: 5,
          problem: problem as VoiceVm["problem"],
        }}
      />,
    );
    assert.ok(body.getByText(sentence), problem);
  }
  assert.deepEqual(
    [
      uploadProblem({ status: 413 }),
      uploadProblem({ status: 422, code: "too_long" }),
      uploadProblem({ status: 415, code: "not_audio" }),
      uploadProblem({ status: 500, code: "http_500" }),
      uploadProblem({ status: 0, code: "network" }),
      uploadProblem({ status: 422, code: "other" }),
    ],
    ["too_big", "too_long", "not_audio", "network", "network", "network"],
  );
});

// ---------------------------------------------------------------- the upload

const take = (over: Partial<VoiceTake> = {}): VoiceTake => ({
  blob: new Blob(["voice"], { type: "audio/webm;codecs=opus" }),
  mime: "audio/webm;codecs=opus",
  seconds: 12,
  peaks: Array.from({ length: 40 }, (_, i) => i / 40),
  transcript: "hello there",
  ...over,
});

test("the upload is one multipart POST with audio, seconds, peaks and transcript", async () => {
  const calls: Array<{ url: string; init: RequestInit }> = [];
  const send = (async (url: string, init: RequestInit) => {
    calls.push({ url, init });
    return new Response(null, { status: 200 });
  }) as unknown as typeof fetch;
  await uploadVoiceNote(take(), send);
  assert.equal(calls.length, 1);
  assert.equal(calls[0]?.url, "/api/ss/team/apply/voice");
  assert.equal(calls[0]?.url, VOICE_PATH);
  assert.equal(calls[0]?.init.method, "POST");
  assert.equal(calls[0]?.init.credentials, "same-origin");
  const form = calls[0]?.init.body as FormData;
  assert.ok(form instanceof FormData);
  assert.deepEqual(
    [...form.keys()],
    ["audio", "seconds", "peaks", "transcript"],
  );
  assert.equal(form.get("seconds"), "12");
  assert.equal(form.get("transcript"), "hello there");
  const peaks = JSON.parse(String(form.get("peaks"))) as number[];
  assert.equal(peaks.length, 40);
  const audio = form.get("audio") as File;
  assert.equal(audio.name, "voice.webm");
  assert.equal(
    voiceForm(take({ mime: "audio/mp4" })).get("audio") instanceof Blob,
    true,
  );
  assert.equal(
    (voiceForm(take({ mime: "audio/mp4" })).get("audio") as File).name,
    "voice.m4a",
  );
});

test("an empty transcript is still posted, as an empty field", () => {
  assert.equal(voiceForm(take({ transcript: "" })).get("transcript"), "");
});

test("the relay's refusals and a lost connection become a VoiceUploadError with the status and the word", async () => {
  const answer = (status: number, body: unknown) =>
    (async () =>
      new Response(JSON.stringify(body), {
        status,
      })) as unknown as typeof fetch;
  await assert.rejects(
    uploadVoiceNote(take(), answer(422, { error: "too_long" })),
    (e: unknown) =>
      e instanceof VoiceUploadError &&
      e.status === 422 &&
      e.code === "too_long",
  );
  await assert.rejects(
    uploadVoiceNote(take(), answer(413, {})),
    (e: unknown) =>
      e instanceof VoiceUploadError &&
      e.status === 413 &&
      e.code === "http_413",
  );
  const offline = (async () => {
    throw new TypeError("offline");
  }) as unknown as typeof fetch;
  await assert.rejects(
    uploadVoiceNote(take(), offline),
    (e: unknown) =>
      e instanceof VoiceUploadError && e.status === 0 && e.code === "network",
  );
});

// ---------------------------------------------------------------- the recorder and the upload joined

async function note(
  upload: (take: VoiceTake) => Promise<void>,
  onSent: () => void = () => {},
) {
  const { renderHook, act } = await testing();
  const { useVoiceNote } = await import("./useVoiceNote.ts");
  const clock = new FakeClock();
  const mic = new FakeMic();
  const env = fakeEnv(clock, mic);
  const view = renderHook(() =>
    useVoiceNote({
      backHref: "/join/code",
      who: "a hair salon owner",
      price: "R500",
      upload,
      onSent,
      env,
    }),
  );
  const record = async (seconds: number) => {
    await act(async () => view.result.current.onRecord());
    await act(async () => clock.advance(seconds * 1000));
    await act(async () => view.result.current.onRecord());
  };
  return { ...view, act, record, clock, mic };
}

test("Send posts the take once, however many times it is tapped while it uploads, and shows the loading look", async () => {
  const posts: VoiceTake[] = [];
  let finish: () => void = () => {};
  const upload = (t: VoiceTake) =>
    new Promise<void>((resolve) => {
      posts.push(t);
      finish = resolve;
    });
  const sent: number[] = [];
  const { result, act, record } = await note(upload, () => sent.push(1));
  await record(8);
  assert.equal(result.current.vm.state, "recorded");
  await act(async () => {
    void result.current.onSend();
    void result.current.onSend();
    void result.current.onSend();
  });
  assert.equal(posts.length, 1, "one POST");
  assert.equal(result.current.vm.sending, true, "the loading look");
  assert.deepEqual(
    [posts[0]?.seconds, posts[0]?.peaks.length, posts[0]?.mime],
    [8, 40, "audio/webm;codecs=opus"],
  );
  await act(async () => result.current.onRecord());
  assert.equal(
    result.current.vm.state,
    "recorded",
    "a tap on the round button does nothing while sending",
  );
  await act(async () => finish());
  assert.equal(sent.length, 1);
  assert.equal(
    result.current.vm.sending,
    true,
    "stays loading until the route moves on, so it cannot send twice",
  );
  await act(async () => {
    void result.current.onSend();
  });
  assert.equal(posts.length, 1);
});

test("a failed send shows its sentence, lets the person send again, and a new take clears the sentence", async () => {
  let fail = true;
  const posts: number[] = [];
  const upload = async () => {
    posts.push(1);
    if (fail) throw new VoiceUploadError(422, "too_long");
  };
  const sent: number[] = [];
  const { result, act, record } = await note(upload, () => sent.push(1));
  await record(5);
  await act(async () => result.current.onSend());
  assert.equal(result.current.vm.problem, "too_long");
  assert.equal(result.current.vm.sending, false);
  assert.equal(sent.length, 0);
  fail = false;
  await act(async () => result.current.onSend());
  assert.equal(posts.length, 2);
  assert.equal(sent.length, 1);

  const again = await note(async () => {
    throw new VoiceUploadError(0, "network");
  });
  await again.record(3);
  await again.act(async () => again.result.current.onSend());
  assert.equal(again.result.current.vm.problem, "network");
  await again.act(async () => again.result.current.onRecord());
  assert.equal(again.result.current.vm.problem, null);
});

test("Send before any take posts nothing", async () => {
  const posts: number[] = [];
  const { result, act } = await note(async () => {
    posts.push(1);
  });
  await act(async () => result.current.onSend());
  assert.equal(posts.length, 0);
});

test("no speech recognition: the upload still works with an empty transcript", async () => {
  const { renderHook, act } = await testing();
  const { useVoiceNote } = await import("./useVoiceNote.ts");
  const clock = new FakeClock();
  const mic = new FakeMic();
  const env = fakeEnv(clock, mic, { listen: false });
  const posts: VoiceTake[] = [];
  const { result } = renderHook(() =>
    useVoiceNote({
      backHref: "/join/code",
      who: "a hair salon owner",
      price: "R500",
      env,
      upload: async (t) => void posts.push(t),
      onSent: () => {},
    }),
  );
  await act(async () => result.current.onRecord());
  await act(async () => clock.advance(4_000));
  await act(async () => result.current.onRecord());
  await act(async () => result.current.onSend());
  assert.equal(posts.length, 1);
  assert.equal(posts[0]?.transcript, "");
});
