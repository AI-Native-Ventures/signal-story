import { t } from "@signal-story/i18n";
import { type CSSProperties, type KeyboardEvent, type PointerEvent, useRef, useState } from "react";
import { IconButton } from "../buttons/IconButton.tsx";

export type AudioPlayerProps = {
  /** The voice note's audio file. Nothing is requested until the person presses play. */
  src: string;
  /** Length in seconds. Shown after the waveform and used as the end of the scrub bar. */
  duration: number;
  /** The waveform: one number from 0 (quietest) to 1 (loudest) per bar. Decorative. */
  peaks: readonly number[];
  /** Where the note starts, in seconds. Defaults to the start. */
  startAt?: number;
};

/** Seconds as "m:ss". */
export function formatDuration(seconds: number): string {
  const whole = Math.max(0, Math.floor(seconds));
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}

/** How far one arrow key press moves the scrub bar, in seconds. */
const STEP = 5;

/**
 * A voice note player (admin/Application): the play button, the waveform with the played part dark, and the length.
 * The waveform is also the scrub bar: a slider that arrow keys, Home, End and a press or drag on the bars move.
 * The bars themselves are decorative and hidden from assistive technology; the slider speaks "0:11 of 0:31".
 */
export function AudioPlayer({ src, duration, peaks, startAt = 0 }: AudioPlayerProps) {
  const audio = useRef<HTMLAudioElement | null>(null);
  const [time, setTime] = useState(Math.min(Math.max(startAt, 0), duration));
  const [playing, setPlaying] = useState(false);
  const dragging = useRef(false);

  const clamp = (seconds: number) => Math.min(Math.max(seconds, 0), duration);

  const seek = (seconds: number) => {
    const next = clamp(seconds);
    setTime(next);
    if (audio.current) audio.current.currentTime = next;
  };

  const toggle = () => {
    const element = audio.current;
    if (!element) return;
    if (!element.paused) {
      element.pause();
      return;
    }
    if (Math.abs(element.currentTime - time) > 0.5) element.currentTime = time;
    // A refused or failed play leaves the button on "Play": the state follows the element's own events.
    element.play().catch(() => undefined);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    // Alt+Left, Cmd+Left and the like belong to the browser (back, forward); only the bare keys scrub.
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
    const keys: Record<string, number> = {
      ArrowRight: time + STEP,
      ArrowUp: time + STEP,
      ArrowLeft: time - STEP,
      ArrowDown: time - STEP,
      Home: 0,
      End: duration,
    };
    const next = keys[event.key];
    if (next === undefined) return;
    event.preventDefault();
    seek(next);
  };

  // A press maps onto the bars' own extent (first bar's left edge to last bar's right edge), not the wider box that holds
  // them, so pressing a bar lands on that bar's time and the dark bars follow the pointer.
  const seekFromPointer = (event: PointerEvent<HTMLElement>) => {
    const wave = event.currentTarget;
    const first = wave.firstElementChild?.getBoundingClientRect();
    const last = wave.lastElementChild?.getBoundingClientRect();
    const left = first?.left ?? wave.getBoundingClientRect().left;
    const width = (last?.right ?? wave.getBoundingClientRect().right) - left;
    if (width <= 0) return;
    seek(Math.min(Math.max((event.clientX - left) / width, 0), 1) * duration);
  };

  const played = Math.round((time / duration) * peaks.length);

  return (
    <div className="ss-audio-player">
      <audio
        ref={audio}
        src={src}
        preload="none"
        hidden
        onPlay={() => setPlaying(true)}
        onPause={() => setPlaying(false)}
        onEnded={() => {
          setPlaying(false);
          setTime(0);
        }}
        onError={() => setPlaying(false)}
        onTimeUpdate={(event) => {
          if (!dragging.current) setTime(clamp(event.currentTarget.currentTime));
        }}
      />
      <IconButton
        icon={playing ? "pause-filled" : "play-filled"}
        label={playing ? t("status.audio.pause") : t("status.audio.play")}
        size="round-dark"
        onClick={toggle}
      />
      <div
        className="ss-audio-player__wave"
        role="slider"
        tabIndex={0}
        aria-label={t("status.audio.position")}
        aria-valuemin={0}
        aria-valuemax={Math.round(duration)}
        aria-valuenow={Math.round(time)}
        aria-valuetext={t("status.audio.positionText", { time: formatDuration(time), total: formatDuration(duration) })}
        onKeyDown={onKeyDown}
        onPointerDown={(event) => {
          dragging.current = true;
          event.currentTarget.setPointerCapture(event.pointerId);
          seekFromPointer(event);
        }}
        onPointerMove={(event) => {
          if (dragging.current) seekFromPointer(event);
        }}
        onPointerUp={(event) => {
          dragging.current = false;
          event.currentTarget.releasePointerCapture(event.pointerId);
        }}
        onPointerCancel={() => {
          dragging.current = false;
        }}
      >
        {peaks.map((peak, index) => (
          <span
            // biome-ignore lint/suspicious/noArrayIndexKey: the bars are a fixed picture and never reorder
            key={index}
            aria-hidden="true"
            className="ss-audio-player__bar"
            data-played={index < played ? "true" : undefined}
            style={{ "--peak": peak } as CSSProperties}
          />
        ))}
      </div>
      <span className="ss-audio-player__duration">{formatDuration(duration)}</span>
    </div>
  );
}
