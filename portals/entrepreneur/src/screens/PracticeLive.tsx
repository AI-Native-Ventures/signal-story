import { t } from "@signal-story/i18n";
import {
  IconTile,
  isPlainLeftClick,
  Notice,
  Panel,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import {
  type CSSProperties,
  type MouseEvent,
  useEffect,
  useRef,
  useState,
} from "react";
import {
  type Clock,
  POLL_MS,
  type PracticeLiveVm,
  callTimer,
  elapsedSeconds,
  realClock,
} from "./PracticeLive.vm.ts";
import {
  browserRecognition,
  type RecognitionFactory,
  useSpeechTurns,
} from "./useSpeechTurns.ts";

const CENTRE: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
};
const OWNER: CSSProperties = {
  fontSize: "var(--ss-type-stat-sm-size)",
  lineHeight: "normal",
  fontWeight: "var(--ss-type-stat-sm-weight)",
};
const SUBTITLE: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "normal",
  color: "var(--ss-color-muted)",
};
const TIMER: CSSProperties = {
  fontSize: "var(--ss-type-day-total-size)",
  lineHeight: "normal",
  fontWeight: "var(--ss-type-day-total-weight)",
};
const SAID: CSSProperties = {
  alignSelf: "stretch",
  marginTop: "var(--ss-space-8)",
};
const SAID_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-badge-size)",
  lineHeight: "var(--ss-type-badge-line-height)",
  fontWeight: "var(--ss-type-badge-weight)",
  color: "var(--ss-color-muted)",
  textTransform: "uppercase",
};
const SAID_TEXT: CSSProperties = {
  fontSize: "var(--ss-type-phone-lede-size)",
  lineHeight: "var(--ss-type-coach-title-line-height)",
};
const HINT: CSSProperties = { alignSelf: "stretch" };
// The call controls: a 64 round tile with its word under it. No library part draws a labelled round control yet.
const CONTROL: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  gap: "var(--ss-space-6)",
  border: 0,
  background: "none",
  fontFamily: "inherit",
  fontSize: "var(--ss-type-helper-size)",
  fontWeight: "var(--ss-type-phone-option-title-weight)",
  textDecoration: "none",
  color: "var(--ss-color-ink)",
  cursor: "pointer",
};
const END: CSSProperties = { ...CONTROL, padding: 0 };

/** No speech, on purpose: a still picture of the call (the harness) that must not open the microphone. Passing this in shows the unsupported warning, because the browser has no recognizer to listen with. */
export const NO_SPEECH: RecognitionFactory = () => null;

export type PracticeLiveScreenProps = {
  vm: PracticeLiveVm;
  /** One call per sentence she says, once it is final. The app posts it (POST /api/ss/team/practice/{id}/turn). */
  onTurn?: (text: string) => void;
  /** "End" was pressed. Called once, however often she taps. The app posts it (POST .../practice/{id}/end) and goes on. */
  onEnd?: (event: MouseEvent<HTMLElement>) => void;
  /** Every 1500 ms while the call runs: the app asks again for the owner's line and the hint. */
  onPoll?: () => void;
  /** The browser's recognizer. The browser's own by default; a browser with none shows the unsupported warning. */
  speech?: RecognitionFactory;
  /** Counts the timer and the polling. The real clock by default. */
  clock?: Clock;
};

/**
 * entrepreneur/PracticeLive: the call with the agent who plays the owner. The timer, the owner's last line, and three
 * controls: Mute, Hint, End. Her words go to `onTurn` as she finishes each sentence.
 */
export function PracticeLiveScreen({
  vm,
  onTurn,
  onEnd,
  onPoll,
  speech,
  clock,
}: PracticeLiveScreenProps) {
  // No clock handed over means the real one: a wiring render with only a view model still ticks, polls and (below) warns when speech is missing, instead of silently idling.
  const activeClock = clock ?? realClock;
  const [now, setNow] = useState<number | null>(() => activeClock.now());
  const [hintOpen, setHintOpen] = useState(false);
  const ended = useRef(false);
  const poll = useRef(onPoll);
  poll.current = onPoll;

  // The timer ticks once a second and the app is asked for news every POLL_MS, both on the clock in use.
  useEffect(() => {
    setNow(activeClock.now());
    const tick = activeClock.setInterval(() => setNow(activeClock.now()), 1000);
    const ask = activeClock.setInterval(() => poll.current?.(), POLL_MS);
    return () => {
      activeClock.clearInterval(tick);
      activeClock.clearInterval(ask);
    };
  }, [activeClock]);

  const turns = useSpeechTurns({
    onTurn: (text) => onTurn?.(text),
    createRecognition: speech ?? browserRecognition,
  });
  const missingSpeech = !turns.supported;

  const end = (event: MouseEvent<HTMLElement>) => {
    // A modified click belongs to the browser (open in a new tab): it neither ends the call nor is stopped.
    if (!isPlainLeftClick(event)) return;
    if (ended.current) {
      event.preventDefault();
      return;
    }
    ended.current = true;
    onEnd?.(event);
  };

  return (
    <PhoneShell
      topBar={<PhoneTopBar meta={vm.name} />}
      footer={
        <StickyFooter direction="row" gap="none" justify="space-around">
          <button
            type="button"
            style={CONTROL}
            aria-pressed={turns.muted}
            onClick={() => turns.setMuted(!turns.muted)}
          >
            <IconTile size={64} icon="mic" />
            {turns.muted
              ? t("entrepreneur.practice-live.unmute")
              : t("entrepreneur.practice-live.mute")}
          </button>
          <button
            type="button"
            style={CONTROL}
            aria-pressed={hintOpen}
            onClick={() => setHintOpen(!hintOpen)}
          >
            <IconTile size={64} icon="help-circle" />
            {t("entrepreneur.practice-live.hint")}
          </button>
          <a href={vm.endHref} style={END} onClick={end}>
            <IconTile size={64} tone="danger" icon="phone" />
            {t("entrepreneur.practice-live.end")}
          </a>
        </StickyFooter>
      }
    >
      <div style={{ ...CENTRE, gap: "var(--ss-space-16)" }}>
        <IconTile size={96} icon="users" />
        <span style={OWNER}>{vm.owner}</span>
        <span style={SUBTITLE}>{t("entrepreneur.practice-live.subtitle")}</span>
        <span
          style={TIMER}
          role="timer"
          aria-label={t("entrepreneur.practice-live.timerLabel")}
        >
          {callTimer(elapsedSeconds(vm, now))}
        </span>
        {vm.ownerLine === null ? null : (
          <div style={SAID}>
            <Panel surface="phone" gap={4}>
              <span style={SAID_LABEL}>
                {t("entrepreneur.practice-live.said")}
              </span>
              <span style={SAID_TEXT}>
                {t("entrepreneur.practice-live.quote", { text: vm.ownerLine })}
              </span>
            </Panel>
          </div>
        )}
        {hintOpen ? (
          <div style={HINT}>
            <Notice
              surface="phone"
              tone="info"
              title={t("entrepreneur.practice-live.hint")}
            >
              {vm.hint ?? t("entrepreneur.practice-live.noHint")}
            </Notice>
          </div>
        ) : null}
        {missingSpeech ? (
          <div style={HINT}>
            <Notice surface="phone" tone="danger">
              {t("entrepreneur.practice-live.unsupported")}
            </Notice>
          </div>
        ) : null}
      </div>
    </PhoneShell>
  );
}
