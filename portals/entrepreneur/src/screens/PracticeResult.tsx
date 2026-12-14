import { t } from "@signal-story/i18n";
import {
  Badge,
  Button,
  CheckBadge,
  ChoiceError,
  HairlineRow,
  Icon,
  IconTile,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
} from "@signal-story/ui";
import { type CSSProperties, type MouseEvent, useId } from "react";
import type { PracticeCheckId, PracticeResultVm } from "./PracticeResult.vm.ts";

const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  alignItems: "flex-start",
  gap: "var(--ss-space-10)",
};
const LEDE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-lede-size)",
  lineHeight: "var(--ss-type-phone-lede-line-height)",
  color: "var(--ss-color-muted)",
};
const CHECKS: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  margin: 0,
  padding: 0,
  listStyle: "none",
};
const CHECK_TEXT: CSSProperties = {
  flex: 1,
  display: "flex",
  flexDirection: "column",
};
const CHECK_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-size)",
  lineHeight: "var(--ss-type-phone-body-line-height)",
  fontWeight: "var(--ss-type-phone-option-title-weight)",
};
const CHECK_TRY: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  color: "var(--ss-color-muted)",
};
const LISTEN: CSSProperties = { display: "flex" };
const LISTEN_LABEL: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-8)",
};
const AGAIN: CSSProperties = { display: "flex", flexDirection: "column" };

function Check({ id, ticked }: { id: PracticeCheckId; ticked: boolean }) {
  return (
    <HairlineRow as="li" surface="phone" align="start">
      {ticked ? (
        <CheckBadge size={28} />
      ) : (
        <IconTile size={28} tone="accent-tint" icon="alert-triangle" />
      )}
      <span style={CHECK_TEXT}>
        <span style={CHECK_LABEL}>
          {t(`entrepreneur.practice-result.checks.${id}`)}
        </span>
        {ticked ? null : (
          <span style={CHECK_TRY}>
            {t(`entrepreneur.practice-result.try.${id}`)}
          </span>
        )}
      </span>
    </HairlineRow>
  );
}

export type PracticeResultScreenProps = {
  vm: PracticeResultVm;
  /** "Listen to the call" was pressed. */
  onListen?: () => void;
  /** "Start my 5 trial calls", "Do the practice call again" or the back arrow was pressed. */
  onOpen?: (href: string, event: MouseEvent<HTMLElement>) => void;
};

/**
 * entrepreneur/Practice: how the practice call went. The four checks (a tick, or a line to try next time), a way to listen
 * back, and on to the trial calls, or the call again.
 */
export function PracticeResultScreen({
  vm,
  onListen,
  onOpen,
}: PracticeResultScreenProps) {
  const noticeId = useId();
  const again = (primary: boolean) => (
    <Button
      size={primary ? "phone-56" : "phone-text"}
      variant={primary ? "primary" : "ghost"}
      href={vm.againHref}
      disabled={!vm.supported}
      onClick={(event) => onOpen?.(vm.againHref, event)}
    >
      {t("entrepreneur.practice-result.again")}
    </Button>
  );
  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={vm.backHref}
          onBack={(event) => onOpen?.(vm.backHref, event)}
          meta={vm.name}
        />
      }
      footer={
        <StickyFooter>
          {vm.passed ? (
            <>
              <Button
                size="phone-56"
                variant="primary"
                href={vm.trialHref}
                onClick={(event) => onOpen?.(vm.trialHref, event)}
              >
                {t("entrepreneur.practice-result.start")}
              </Button>
              {again(false)}
            </>
          ) : (
            again(true)
          )}
          {vm.supported ? null : (
            <div style={AGAIN} role="alert">
              <ChoiceError id={noticeId}>
                {t("entrepreneur.practice-result.unsupported")}
              </ChoiceError>
            </div>
          )}
        </StickyFooter>
      }
    >
      <div style={TITLE_BLOCK}>
        <Badge tone={vm.passed ? "success" : "attention"}>
          {vm.passed
            ? t("entrepreneur.practice-result.passed")
            : t("entrepreneur.practice-result.notPassed")}
        </Badge>
        <PageTitle surface="phone">
          {t("entrepreneur.practice-result.title")}
        </PageTitle>
        <p style={LEDE}>
          {t("entrepreneur.practice-result.summary", {
            duration: vm.duration,
            owner: vm.owner,
          })}
        </p>
      </div>
      <ul
        style={CHECKS}
        aria-label={t("entrepreneur.practice-result.checksLabel")}
      >
        {vm.checks.map((check) => (
          <Check key={check.id} id={check.id} ticked={check.ticked} />
        ))}
      </ul>
      <div style={LISTEN}>
        {/* The board draws this icon at 18; the button's own icon slot is 20, so the icon is drawn here. */}
        <Button
          size="phone-44"
          variant="secondary"
          fullWidth
          onClick={() => onListen?.()}
        >
          <span style={LISTEN_LABEL}>
            <Icon name="play" size={18} />
            {t("entrepreneur.practice-result.listen")}
          </span>
        </Button>
      </div>
    </PhoneShell>
  );
}
