import { t } from "@signal-story/i18n";
import { Button, Icon, Panel } from "@signal-story/ui";
import { type CSSProperties, useRef, useState } from "react";
import { CallsFrame, type OpenLink } from "./CallsFrame.tsx";
import type { PausedVm } from "./Paused.vm.ts";

const PANEL: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-12)",
  alignItems: "flex-start",
};
const TITLE: CSSProperties = {
  fontSize: "var(--ss-type-title-md-size)",
  lineHeight: "var(--ss-type-title-md-line-height)",
  fontWeight: "var(--ss-type-title-md-weight)",
};
const TEXT: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-size)",
  lineHeight: "var(--ss-type-phone-bubble-line-height)",
};
const ACTION: CSSProperties = { alignSelf: "stretch", display: "flex" };

export type PausedScreenProps = {
  vm: PausedVm;
  /** "I am back. Give me calls." The app posts /api/ss/team/back. Called once, however often she taps. */
  onBack?: () => void;
  onOpen?: OpenLink;
};

/** entrepreneur/Paused: her calls are paused. One button brings her back. */
export function PausedScreen({ vm, onBack, onOpen }: PausedScreenProps) {
  // A second tap before the app has shown the ring must not post again. A new `submitting` value lets her try again.
  const sent = useRef(false);
  const [seen, setSeen] = useState(vm.submitting === true);
  if (seen !== (vm.submitting === true)) {
    setSeen(vm.submitting === true);
    sent.current = false;
  }
  const back = () => {
    if (vm.submitting === true || sent.current) return;
    sent.current = true;
    onBack?.();
  };
  return (
    <CallsFrame
      chrome={vm.chrome}
      waiting={vm.chrome.counts.toCall}
      onOpen={onOpen}
    >
      <Panel surface="phone" gap={12}>
        <div style={PANEL}>
          <Icon name="pause-circle" size={32} />
          <span style={TITLE}>{t("entrepreneur.paused.title")}</span>
          <span style={TEXT}>
            {t("entrepreneur.paused.text", { days: vm.inactiveDays })}
          </span>
          <span style={ACTION}>
            <Button
              size="phone-56"
              variant="primary"
              fullWidth
              loading={vm.submitting === true}
              onClick={back}
            >
              {t("entrepreneur.paused.back")}
            </Button>
          </span>
        </div>
      </Panel>
    </CallsFrame>
  );
}
