import { t } from "@signal-story/i18n";
import {
  Button,
  ChoicePill,
  Panel,
  PhoneShell,
  StickyFooter,
  TickList,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import { useState } from "react";
import type { BreakSend, BreakVm } from "./Break.vm.ts";
import { formatDay } from "./formatDay.ts";
import { TEAM_PATHS, TeamTopBar, type TeamNavigate } from "./TeamFrame.tsx";
import { DetailPanel, TitleBlock } from "./TeamParts.tsx";

const GRID: CSSProperties = {
  display: "grid",
  gridTemplateColumns: "repeat(2, minmax(0, 1fr))",
  gap: "var(--ss-space-8)",
};
const NOTE_TEXT: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-size)",
  lineHeight: "var(--ss-type-phone-body-line-height)",
};

export type BreakScreenProps = {
  vm: BreakVm;
  /** A length was picked. The wiring asks GET /api/ss/team/break/preview for its days. */
  onChoice?: (days: number | null) => void;
  /** Pause was tapped with the length on screen. */
  onPause?: (body: BreakSend) => void;
  onNavigate?: TeamNavigate;
};

/** entrepreneur/Break: four lengths, what happens while she is away, and what the break costs her (the server's live preview). */
export function BreakScreen({
  vm,
  onChoice,
  onPause,
  onNavigate,
}: BreakScreenProps) {
  const [picked, setPicked] = useState<string | null>(null);
  const choice =
    vm.choices.find((c) => c.code === picked) ??
    vm.choices.find((c) => c.code === vm.selected) ??
    vm.choices[0];
  const openEnded = choice?.days === null;
  const preview = openEnded ? null : vm.preview;
  const send = (): BreakSend | undefined =>
    choice === undefined ? undefined : { code: choice.code, days: choice.days };
  const pauseLabel =
    choice === undefined
      ? t("entrepreneur.break.pause")
      : openEnded
        ? t("entrepreneur.break.pause")
        : preview === null
          ? t("entrepreneur.break.pause")
          : t("entrepreneur.break.pauseUntil", {
              day: formatDay(preview.returnOn),
            });
  return (
    <PhoneShell
      topBar={
        <TeamTopBar
          frame={vm.frame}
          backHref={TEAM_PATHS.account}
          onNavigate={onNavigate}
        />
      }
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            softDisabled={
              choice === undefined || (!openEnded && preview === null)
            }
            onClick={() => {
              const body = send();
              if (body !== undefined) onPause?.(body);
            }}
          >
            {pauseLabel}
          </Button>
        </StickyFooter>
      }
    >
      <TitleBlock
        title={t("entrepreneur.break.title")}
        lede={t("entrepreneur.break.forHowLong")}
        large
      />
      <div style={GRID}>
        {vm.choices.map((c) => (
          <ChoicePill
            key={c.code}
            surface="phone"
            fill
            selected={c.code === choice?.code}
            onChange={() => {
              setPicked(c.code);
              onChoice?.(c.days);
            }}
          >
            {t(`entrepreneur.break.choice.${c.code}`)}
          </ChoicePill>
        ))}
      </div>
      <TickList
        items={[
          { id: "calls", text: t("entrepreneur.break.lineCalls") },
          { id: "earn", text: t("entrepreneur.break.lineEarn") },
          { id: "paid", text: t("entrepreneur.break.linePaid") },
          ...(openEnded || preview === null
            ? []
            : [
                {
                  id: "return",
                  text: t("entrepreneur.break.lineReturn", {
                    day: formatDay(preview.returnOn),
                  }),
                },
              ]),
        ]}
      />
      {openEnded ? (
        <Panel surface="phone">
          <span style={NOTE_TEXT}>{t("entrepreneur.break.openEndedNote")}</span>
        </Panel>
      ) : preview === null ? null : (
        <DetailPanel
          rows={[
            {
              id: "away",
              label: t("entrepreneur.break.away", {
                choice: t(`entrepreneur.break.choice.${choice?.code}`),
              }),
              value: preview.lessLabel,
              strong: true,
            },
          ]}
        />
      )}
    </PhoneShell>
  );
}
