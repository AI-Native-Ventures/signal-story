import { t } from "@signal-story/i18n";
import {
  Button,
  IconButton,
  Notice,
  Panel,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
  formatDuration,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import { EntryTitle } from "./EntryTitle.tsx";
import {
  type VoiceVm,
  canRecord,
  canSend,
  recorderProblem,
} from "./Voice.vm.ts";

// The pitch card has no library component, so its two lines take the type tokens: the small capitals line is the badge
// role (13 over 700) and the pitch is the lede size over the coach card's 25 line height, the only token with that line.
const SCENARIO: CSSProperties = {
  fontSize: "var(--ss-type-badge-size)",
  fontWeight: "var(--ss-type-badge-weight)",
  color: "var(--ss-color-muted)",
  textTransform: "uppercase",
};
const PITCH: CSSProperties = {
  fontSize: "var(--ss-type-phone-lede-size)",
  lineHeight: "var(--ss-type-coach-title-line-height)",
};
// The recorder takes the free space under the card and centres its button, the clock and the hint in it.
const STAGE: CSSProperties = {
  flex: 1,
  display: "flex",
  flexDirection: "column",
  alignItems: "center",
  justifyContent: "center",
  gap: "var(--ss-space-14)",
};
// The clock is 28 over 700, which is the admin page title's size and weight; its line height is the browser's.
const CLOCK: CSSProperties = {
  fontSize: "var(--ss-type-h1-admin-size)",
  fontWeight: "var(--ss-type-h1-admin-weight)",
};
const CLOCK_OF: CSSProperties = {
  fontSize: "var(--ss-type-phone-lede-size)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
  color: "var(--ss-color-muted)",
};
const HINT: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "normal",
  color: "var(--ss-color-muted)",
};

export type VoiceScreenProps = {
  vm: VoiceVm;
  /** The round button calls this on every tap: it starts a take, or stops the one that is running. */
  onRecord?: () => void;
  /** "Send my application" calls this. It is never called before a take exists, or while one is being sent. */
  onSend?: () => void;
  /** The back arrow calls this on a click, as in the other entry screens. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
};

/** entrepreneur/Voice: sell it to us in 30 seconds. One tap records, the next stops, then send. */
export function VoiceScreen({
  vm,
  onRecord,
  onSend,
  onBack,
}: VoiceScreenProps) {
  const stopped = recorderProblem(vm);
  const hint =
    vm.state === "recording"
      ? t("entrepreneur.voice.hint.recording")
      : vm.state === "recorded"
        ? t("entrepreneur.voice.hint.recorded")
        : t("entrepreneur.voice.hint.idle");
  return (
    <PhoneShell
      topBar={<PhoneTopBar backHref={vm.backHref} onBack={onBack} />}
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            softDisabled={!canSend(vm)}
            loading={vm.sending}
            onClick={() => onSend?.()}
          >
            {t("entrepreneur.voice.send")}
          </Button>
        </StickyFooter>
      }
    >
      <EntryTitle
        gap={8}
        title={t("entrepreneur.voice.title", { seconds: vm.maxSeconds })}
        lede={t("entrepreneur.voice.lede")}
      />
      {stopped === null ? null : (
        <Notice surface="phone" tone="danger">
          {t(`entrepreneur.voice.problem.${stopped}`)}
        </Notice>
      )}
      {vm.problem === null ? null : (
        <Notice surface="phone" tone="danger">
          {t(`entrepreneur.voice.problem.${vm.problem}`)}
        </Notice>
      )}
      <Panel surface="phone" gap={8}>
        <span style={SCENARIO}>
          {t("entrepreneur.voice.calling", { who: vm.who })}
        </span>
        <span style={PITCH}>
          {t("entrepreneur.voice.pitch", { price: vm.price })}
        </span>
      </Panel>
      <div style={STAGE}>
        <IconButton
          icon="mic"
          size="record"
          label={
            vm.state === "recording"
              ? t("entrepreneur.voice.stop")
              : t("entrepreneur.voice.record")
          }
          disabled={!canRecord(vm)}
          onClick={() => onRecord?.()}
        />
        <span style={CLOCK}>
          {formatDuration(vm.seconds)}{" "}
          <span style={CLOCK_OF}>
            {t("entrepreneur.voice.of", { max: formatDuration(vm.maxSeconds) })}
          </span>
        </span>
        <span style={HINT}>{hint}</span>
      </div>
    </PhoneShell>
  );
}
