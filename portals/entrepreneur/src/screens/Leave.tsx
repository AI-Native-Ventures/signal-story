import { t } from "@signal-story/i18n";
import {
  Button,
  Icon,
  Modal,
  PhoneField,
  PhoneShell,
  StickyFooter,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import { useState } from "react";
import { formatDay, formatMonth } from "./formatDay.ts";
import { formatRand } from "./formatRand.ts";
import type { LeaveSend, LeaveVm } from "./Leave.vm.ts";
import { TEAM_PATHS, TeamTopBar, type TeamNavigate } from "./TeamFrame.tsx";
import { TitleBlock } from "./TeamParts.tsx";

const COLUMN: CSSProperties = { display: "flex", flexDirection: "column" };
const ROW: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-12)",
  alignItems: "flex-start",
  padding: "var(--ss-space-12) 0",
};
const ROW_TEXT: CSSProperties = { ...COLUMN, flex: 1, minWidth: 0 };
const ROW_TITLE: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-size)",
  lineHeight: "var(--ss-type-phone-body-line-height)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};
const ROW_CAPTION: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  color: "var(--ss-color-muted)",
};
const TINT_TILE: CSSProperties = {
  flex: "none",
  width: "var(--ss-space-28)",
  height: "var(--ss-space-28)",
  borderRadius: "var(--ss-radius-full)",
  background: "var(--ss-color-accent-tint)",
  color: "var(--ss-color-accent-ink)",
  display: "flex",
  alignItems: "center",
  justifyContent: "center",
};
const GOOD_TILE: CSSProperties = {
  ...TINT_TILE,
  background: "var(--ss-color-success-tint)",
  color: "var(--ss-color-success)",
};
const MODAL_ACTIONS: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-8)",
};
const MODAL_BODY: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  color: "var(--ss-color-muted)",
};

export type LeaveScreenProps = {
  vm: LeaveVm;
  /** Stay was tapped. Nothing is posted; the wiring just leaves this page. */
  onStay?: () => void;
  /** The modal's Leave was tapped, with her reason. */
  onLeave?: (body: LeaveSend) => void;
  onNavigate?: TeamNavigate;
};

/** entrepreneur/Leave: what stops on her last day, why she is leaving, Stay or Leave (asked once more in a modal). */
export function LeaveScreen({
  vm,
  onStay,
  onLeave,
  onNavigate,
}: LeaveScreenProps) {
  const [edit, setEdit] = useState<string | undefined>(undefined);
  const reason = edit ?? vm.reason;
  const [confirmOpen, setConfirmOpen] = useState(false);
  const hasReason = reason.trim() !== "";
  const rows = [
    {
      id: "commission",
      tile: TINT_TILE,
      icon: "alert-triangle" as const,
      iconSize: 16,
      title: t("entrepreneur.leave.commissionStops"),
      caption: t("entrepreneur.leave.commissionCaption", {
        amount: formatRand(vm.commissionCents),
        clients: vm.clientCount,
      }),
    },
    {
      id: "support",
      tile: TINT_TILE,
      icon: "alert-triangle" as const,
      iconSize: 16,
      title: t("entrepreneur.leave.supportStops"),
      caption: t("entrepreneur.leave.supportCaption", {
        name: vm.supportBusinessName,
      }),
    },
    {
      id: "final",
      tile: GOOD_TILE,
      icon: "check" as const,
      iconSize: 14,
      title: t("entrepreneur.leave.finalPayout"),
      caption: t("entrepreneur.leave.finalCaption", {
        month: formatMonth(vm.finalMonth),
        day: formatDay(vm.finalPayDate),
      }),
    },
  ];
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
          <Button size="phone-56" variant="primary" onClick={() => onStay?.()}>
            {t("entrepreneur.leave.stay")}
          </Button>
          <Button
            size="phone-text"
            variant="dangerText"
            softDisabled={!hasReason}
            onClick={() => {
              if (hasReason) setConfirmOpen(true);
            }}
          >
            {t("entrepreneur.leave.leave")}
          </Button>
        </StickyFooter>
      }
    >
      <TitleBlock
        title={t("entrepreneur.leave.title")}
        lede={t("entrepreneur.leave.lede")}
        large
      />
      <div style={COLUMN}>
        {rows.map((row) => (
          <div
            key={row.id}
            style={{ ...ROW, borderBottom: "var(--ss-border-hairline)" }}
          >
            <span style={row.tile}>
              <Icon name={row.icon} size={row.iconSize} />
            </span>
            <span style={ROW_TEXT}>
              <span style={ROW_TITLE}>{row.title}</span>
              <span style={ROW_CAPTION}>{row.caption}</span>
            </span>
          </div>
        ))}
      </div>
      <PhoneField
        label={t("entrepreneur.leave.reason")}
        placeholder={t("entrepreneur.leave.reasonPlaceholder")}
        value={reason}
        onChange={setEdit}
      />
      <Modal
        surface="phone"
        title={t("entrepreneur.leave.confirmTitle")}
        open={confirmOpen}
        onClose={() => setConfirmOpen(false)}
        footer={
          <div style={MODAL_ACTIONS}>
            <Button
              size="phone-44"
              variant="secondary"
              onClick={() => setConfirmOpen(false)}
            >
              {t("entrepreneur.leave.stay")}
            </Button>
            <Button
              size="phone-44"
              variant="dangerText"
              onClick={() => {
                setConfirmOpen(false);
                onLeave?.({ reason: reason.trim() });
              }}
            >
              {t("entrepreneur.leave.leave")}
            </Button>
          </div>
        }
      >
        <p style={MODAL_BODY}>{t("entrepreneur.leave.confirmBody")}</p>
      </Modal>
    </PhoneShell>
  );
}
