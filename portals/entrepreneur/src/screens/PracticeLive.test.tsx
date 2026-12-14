// entrepreneur/PracticeLive behaviour, with a fake recognizer and a fake clock: the timer counts from the start, a final
// sentence posts one turn, Mute stops listening, Hint shows the hint, End posts once, the owner's line polls every 1500 ms,
// and a browser with no recognizer says so. Pixels and exact copy: `pnpm -C portals/entrepreneur test:screens --grep PracticeLive`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import {
  type Clock,
  type PracticeLiveVm,
  callTimer,
} from "./PracticeLive.vm.ts";
import type { Recognition, RecognitionEvent } from "./useSpeechTurns.ts";

const fixture: PracticeLiveVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/PracticeLive.json",
    ),
    "utf8",
  ),
);
const START = 1_000_000;

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

before(() => {
  Object.assign(globalThis, {
    document: dom.window.document,
    window: dom.window,
    HTMLElement: dom.window.HTMLElement,
    Node: dom.window.Node,
    IS_REACT_ACT_ENVIRONMENT: true,
  });
});

afterEach(async () => {
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});

after(() => dom.window.close());

/** A recognizer the test drives by hand. */
function fakeRecognition() {
  const log = { starts: 0, stops: 0 };
  const rec: Recognition = {
    continuous: false,
    interimResults: true,
    lang: "",
    start() {
      log.starts += 1;
      rec.onstart?.();
    },
    stop() {
      log.stops += 1;
    },
    abort() {},
    onstart: null,
    onend: null,
    onresult: null,
    onerror: null,
  };
  const say = (text: string, isFinal = true) => {
    const event: RecognitionEvent = {
      resultIndex: 0,
      results: [{ isFinal, 0: { transcript: text }, length: 1 }],
    };
    rec.onresult?.(event);
  };
  return { rec, log, say };
}

/** A clock the test moves by hand; intervals fire when it moves past them. */
function fakeClock(startMs: number) {
  let nowMs = startMs;
  const timers = new Map<
    number,
    { run: () => void; ms: number; due: number }
  >();
  let next = 1;
  const clock: Clock = {
    now: () => nowMs,
    setInterval: (run, ms) => {
      const id = next++;
      timers.set(id, { run, ms, due: nowMs + ms });
      return id;
    },
    clearInterval: (handle) => {
      timers.delete(handle as number);
    },
  };
  const advance = (ms: number) => {
    const target = nowMs + ms;
    for (;;) {
      const due = [...timers.values()]
        .filter((timer) => timer.due <= target)
        .sort((a, b) => a.due - b.due)[0];
      if (due === undefined) break;
      nowMs = due.due;
      due.due += due.ms;
      due.run();
    }
    nowMs = target;
  };
  return { clock, advance, open: () => timers.size };
}

async function draw(
  vm: PracticeLiveVm,
  options: { speech?: boolean; clockAt?: number } = {},
) {
  const { createElement } = await import("react");
  const { render, within, fireEvent, act } = await import(
    "@testing-library/react"
  );
  const { PracticeLiveScreen } = await import("./PracticeLive.tsx");
  const speech = fakeRecognition();
  const time = fakeClock(options.clockAt ?? START + 72_000);
  const turns: string[] = [];
  let ends = 0;
  let polls = 0;
  const view = render(
    createElement(PracticeLiveScreen, {
      vm,
      onTurn: (text: string) => turns.push(text),
      onEnd: (event: { preventDefault(): void }) => {
        ends += 1;
        event.preventDefault();
      },
      onPoll: () => {
        polls += 1;
      },
      speech: options.speech === false ? () => null : () => speech.rec,
      clock: time.clock,
    }),
  );
  return {
    ...view,
    body: within(document.body),
    fireEvent,
    act,
    speech,
    time,
    turns,
    ends: () => ends,
    polls: () => polls,
  };
}

const live: PracticeLiveVm = { ...fixture, seconds: 0, startedAt: START };

test("the timer shows 1:12 at 72 seconds and counts on every second", async () => {
  const { body, act, time } = await draw(live);
  assert.equal(body.getByRole("timer").textContent, "1:12");
  act(() => time.advance(1000));
  assert.equal(body.getByRole("timer").textContent, "1:13");
  act(() => time.advance(59_000));
  assert.equal(body.getByRole("timer").textContent, "2:12");
});

test("without a start time the timer shows the view model's seconds", async () => {
  const { body } = await draw({ ...fixture, seconds: 72, startedAt: null });
  assert.equal(body.getByRole("timer").textContent, "1:12");
  assert.equal(callTimer(5), "0:05");
  assert.equal(callTimer(720), "12:00");
});

test("the owner, her last line and the practice caption come from the view model", async () => {
  const { body } = await draw(live);
  assert.ok(body.getByText("Sis Thandi, salon owner"));
  assert.ok(body.getByText("Practice. An agent is playing her."));
  assert.ok(body.getByText("“I am busy with a client. What is this about?”"));
  assert.ok(body.getByText("Nandi P."));
});

test("with no line from the owner yet there is no She just said panel", async () => {
  const { body } = await draw({ ...live, ownerLine: null });
  assert.equal(body.queryByText("She just said"), null);
});

test("the screen listens, and a final sentence posts exactly one turn with the text trimmed", async () => {
  const { speech, turns, act } = await draw(live);
  assert.equal(speech.log.starts, 1);
  assert.equal(speech.rec.continuous, true);
  assert.equal(speech.rec.interimResults, false);
  act(() => speech.say("  Hi, it is Nandi from Signal Story.  "));
  assert.deepEqual(turns, ["Hi, it is Nandi from Signal Story."]);
});

test("an interim guess and an empty sentence post nothing", async () => {
  const { speech, turns, act } = await draw(live);
  act(() => speech.say("Hi it is", false));
  act(() => speech.say("   "));
  assert.deepEqual(turns, []);
});

test("Mute stops the recognizer and sends nothing; Unmute listens again", async () => {
  const { body, speech, turns, fireEvent, act } = await draw(live);
  assert.equal(speech.log.starts, 1);
  fireEvent.click(body.getByRole("button", { name: "Mute" }));
  assert.equal(speech.log.stops >= 1, true, "muting stops listening");
  act(() => speech.say("this must not be sent"));
  assert.deepEqual(turns, [], "a late result after Mute is not posted");
  assert.equal(
    body.getByRole("button", { name: "Unmute" }).getAttribute("aria-pressed"),
    "true",
  );
  fireEvent.click(body.getByRole("button", { name: "Unmute" }));
  assert.equal(speech.log.starts, 2);
  act(() => speech.say("I am back"));
  assert.deepEqual(turns, ["I am back"]);
});

test("the browser ending its session restarts listening while she is not muted", async () => {
  const { speech, act } = await draw(live);
  act(() => speech.rec.onend?.());
  assert.equal(speech.log.starts, 2);
});

test("Hint shows the hint, and pressing it again hides it", async () => {
  const { body, fireEvent } = await draw(live);
  assert.equal(
    body.queryByText("Say who you are and why you are calling."),
    null,
  );
  fireEvent.click(body.getByRole("button", { name: "Hint" }));
  assert.ok(body.getByText("Say who you are and why you are calling."));
  fireEvent.click(body.getByRole("button", { name: "Hint" }));
  assert.equal(
    body.queryByText("Say who you are and why you are calling."),
    null,
  );
});

test("End reports once however often it is tapped", async () => {
  const { body, fireEvent, ends } = await draw(live);
  const end = body.getByRole("link", { name: "End" });
  assert.equal(
    end.getAttribute("href"),
    "/training/practice/result/practice-1",
  );
  fireEvent.click(end);
  fireEvent.click(end);
  fireEvent.click(end);
  assert.equal(ends(), 1);
});

test("the app is asked for news every 1500 ms, and the clock is let go when the screen closes", async () => {
  const { act, time, polls, unmount } = await draw(live);
  act(() => time.advance(1499));
  assert.equal(polls(), 0);
  act(() => time.advance(1));
  assert.equal(polls(), 1);
  act(() => time.advance(3000));
  assert.equal(polls(), 3);
  unmount();
  assert.equal(time.open(), 0, "no interval is left running");
});

test("a browser with no recognizer says to use Chrome or Safari and never opens a microphone", async () => {
  const { body, speech } = await draw(live, { speech: false });
  assert.ok(body.getByText("Use Chrome or Safari"));
  assert.equal(speech.log.starts, 0);
});

test("a recognizer is not a warning: nothing says to use Chrome or Safari when it works", async () => {
  const { body } = await draw(live);
  assert.equal(body.queryByText("Use Chrome or Safari"), null);
});

test("a modified click on End is left to the browser and does not end the call", async () => {
  const { body, fireEvent, ends } = await draw(live);
  const end = body.getByRole("link", { name: "End" });
  fireEvent.click(end, { metaKey: true });
  assert.equal(ends(), 0);
  fireEvent.click(end);
  assert.equal(ends(), 1);
});

test("without a speech or clock port and no browser recognizer it warns instead of silently idling, and the timer still counts", async () => {
  const scope = globalThis as unknown as Record<string, unknown>;
  const savedRecognition = scope.SpeechRecognition;
  const savedWebkit = scope.webkitSpeechRecognition;
  delete scope.SpeechRecognition;
  delete scope.webkitSpeechRecognition;
  try {
    const { createElement } = await import("react");
    const { render, within } = await import("@testing-library/react");
    const { PracticeLiveScreen } = await import("./PracticeLive.tsx");
    render(
      createElement(PracticeLiveScreen, {
        vm: { ...live, seconds: 0, startedAt: Date.now() - 72_000 },
        onTurn: () => {},
        onEnd: () => {},
        onPoll: () => {},
      }),
    );
    const body = within(document.body);
    assert.ok(body.getByText("Use Chrome or Safari"));
    assert.equal(body.getByRole("timer").textContent, "1:12");
  } finally {
    if (savedRecognition === undefined) delete scope.SpeechRecognition;
    else scope.SpeechRecognition = savedRecognition;
    if (savedWebkit === undefined) delete scope.webkitSpeechRecognition;
    else scope.webkitSpeechRecognition = savedWebkit;
  }
});

test("without a speech port it uses the browser recognizer from the global scope, and shows no warning", async () => {
  const scope = globalThis as unknown as Record<string, unknown>;
  const savedRecognition = scope.SpeechRecognition;
  const savedWebkit = scope.webkitSpeechRecognition;
  const started: string[] = [];
  class FakeGlobalRecognition {
    continuous = false;
    interimResults = false;
    lang = "";
    onstart: (() => void) | null = null;
    onend: (() => void) | null = null;
    onresult: ((event: RecognitionEvent) => void) | null = null;
    onerror: ((event: { error: string }) => void) | null = null;
    start() {
      started.push(this.lang);
      this.onstart?.();
    }
    stop() {}
    abort() {}
  }
  scope.SpeechRecognition = FakeGlobalRecognition;
  delete scope.webkitSpeechRecognition;
  try {
    const { createElement } = await import("react");
    const { render, within } = await import("@testing-library/react");
    const { PracticeLiveScreen } = await import("./PracticeLive.tsx");
    render(
      createElement(PracticeLiveScreen, {
        vm: { ...live, seconds: 0, startedAt: Date.now() - 5_000 },
        onTurn: () => {},
        onEnd: () => {},
        onPoll: () => {},
      }),
    );
    const body = within(document.body);
    assert.deepEqual(started, ["en-ZA"]);
    assert.equal(body.queryByText("Use Chrome or Safari"), null);
    assert.equal(body.getByRole("timer").textContent, "0:05");
  } finally {
    if (savedRecognition === undefined) delete scope.SpeechRecognition;
    else scope.SpeechRecognition = savedRecognition;
    if (savedWebkit === undefined) delete scope.webkitSpeechRecognition;
    else scope.webkitSpeechRecognition = savedWebkit;
  }
});

test("a fatal microphone error stops listening for good instead of looping", async () => {
  const { speech, act } = await draw(live);
  act(() => speech.rec.onerror?.({ error: "not-allowed" }));
  act(() => speech.rec.onend?.());
  assert.equal(
    speech.log.starts,
    1,
    "no restart after the permission was refused",
  );
});
