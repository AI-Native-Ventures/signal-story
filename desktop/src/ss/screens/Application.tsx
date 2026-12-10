import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  AudioPlayer,
  Avatar,
  Badge,
  Breadcrumb,
  Button,
  Card,
  Notice,
  PageTitle,
  StepMarker,
} from "@signal-story/ui";
import { type CSSProperties, type ReactNode, useState } from "react";
import { useGuardedAction } from "../shared/useGuardedAction.ts";
import { rand, initials } from "./entrepreneursFormat.ts";
import { PairRows } from "./EntrepreneursParts.tsx";
import type { ApplicationStep, ApplicationVm } from "./Application.vm.ts";
import { RatingBadge, sourceText } from "./ApplicationsParts.tsx";

// admin/Application: one application. Who applied, her voice note with the rating and four checks, her answers, the steps to
// start and the room there is. Decline, Waiting list and Approve are sent one at a time; Approve is drawn only for someone who
// holds ApproveEntrepreneurs (`vm.canApprove`), and when it comes back "full" the screen says so and points at the waiting
// list. The voice note is the library's player, which plays, scrubs and reports its own time.

// A caller that approves and returns nothing is read as approved, so `void` is part of the result on purpose.
// biome-ignore lint/suspicious/noConfusingVoidType: an async callback that returns nothing has the type Promise<void>
type ApproveResult = "full" | void;

export type ApplicationScreenProps = {
  vm: ApplicationVm;
  onDecline?: () => Promise<void> | void;
  onWaitingList?: () => Promise<void> | void;
  /** Resolve "full" when the server says there is no room (409). Anything else is approved. */
  onApprove?: () => Promise<ApproveResult> | ApproveResult;
};

const TOP: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const WHO: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "var(--ss-space-12)",
};
const NAME: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-14)",
};
const ACTIONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "flex-start",
  gap: "var(--ss-space-10)",
};
const COLUMNS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const LEFT: CSSProperties = {
  flex: "3 1 520px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const RIGHT: CSSProperties = {
  flex: "2 1 320px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const STEPS: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  margin: 0,
  padding: 0,
  listStyle: "none",
};
const STEP: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-12)",
  padding: "9px 0",
};
const MARK: CSSProperties = { flex: "none", display: "flex" };
const STEP_LABEL: CSSProperties = {
  flex: 1,
  fontSize: "var(--ss-type-admin-body-size)",
};
const STEP_NOTE: CSSProperties = {
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};
const MUTED: CSSProperties = {
  margin: 0,
  color: "var(--ss-color-muted)",
};

function Step({ step }: { step: ApplicationStep }) {
  const note =
    step.when ??
    (step.count === undefined
      ? undefined
      : t(
          step.id === "training"
            ? "p5.application.steps.lessons"
            : "p5.application.steps.calls",
          { count: step.count },
        ));
  const reached = step.state !== "todo";
  return (
    <li style={STEP}>
      <span style={MARK}>
        <StepMarker surface="admin" state={step.state} />
      </span>
      <span
        style={{
          ...STEP_LABEL,
          fontWeight: reached
            ? "var(--ss-type-admin-emphasis-weight)"
            : "var(--ss-type-helper-weight)",
          color: reached ? "var(--ss-color-ink)" : "var(--ss-color-muted)",
        }}
      >
        {t(`p5.application.steps.${step.id}`)}
      </span>
      {note === undefined ? null : <span style={STEP_NOTE}>{note}</span>}
    </li>
  );
}

/** One application. */
export function ApplicationScreen({
  vm,
  onDecline,
  onWaitingList,
  onApprove,
}: ApplicationScreenProps) {
  const [full, setFull] = useState(false);
  const decline = useGuardedAction(async () => {
    setFull(false);
    await onDecline?.();
  }, "Decline");
  const waiting = useGuardedAction(async () => {
    setFull(false);
    await onWaitingList?.();
  }, "Waiting list");
  const approve = useGuardedAction(async () => {
    setFull(false);
    const result = await onApprove?.();
    setFull(result === "full");
  }, "Approve");
  const busy = decline.pending || waiting.pending || approve.pending;
  const failed = decline.failed || waiting.failed || approve.failed;
  const { applicant, answers, checks, voice, room } = vm;

  const yesNo = (value: boolean) =>
    t(value ? "p5.application.voice.yes" : "p5.application.voice.no");
  const checkRows = checks
    ? [
        {
          id: "clear",
          label: t("p5.application.voice.clear"),
          value: yesNo(checks.clearAndEasy),
        },
        {
          id: "explained",
          label: t("p5.application.voice.explained"),
          value: yesNo(checks.explainedOffer),
        },
        {
          id: "price",
          label: t("p5.application.voice.price"),
          value:
            checks.priceCents === null
              ? t("p5.application.voice.no")
              : t("p5.application.voice.pricePerMonth", {
                  price: rand(checks.priceCents),
                }),
        },
        {
          id: "next",
          label: t("p5.application.voice.nextStep"),
          value: yesNo(checks.askedNextStep),
        },
      ]
    : [];

  const hours =
    answers.hoursNote === undefined
      ? String(answers.hoursAWeek)
      : t("p5.application.answers.hoursWithNote", {
          hours: answers.hoursAWeek,
          note: answers.hoursNote,
        });
  const sold = answers.soldByPhone
    ? answers.soldByPhoneNote === undefined
      ? t("p5.application.voice.yes")
      : t("p5.application.answers.soldWithNote", {
          note: answers.soldByPhoneNote,
        })
    : t("p5.application.voice.no");
  const answerRows: { id: string; label: ReactNode; value: ReactNode }[] = [
    {
      id: "area",
      label: t("p5.application.answers.area"),
      value: answers.area,
    },
    {
      id: "speaks",
      label: t("p5.application.answers.speaks"),
      value: answers.speaks,
    },
    { id: "hours", label: t("p5.application.answers.hours"), value: hours },
    { id: "sold", label: t("p5.application.answers.sold"), value: sold },
    {
      id: "phone",
      label: t("p5.application.answers.phone"),
      value: t(`p5.application.answers.${answers.phone}`),
    },
    {
      id: "whatsapp",
      label: t("p5.application.answers.whatsapp"),
      value: t(
        answers.whatsapp.confirmed
          ? "p5.application.answers.confirmed"
          : "p5.application.answers.notConfirmed",
        { number: answers.whatsapp.number },
      ),
    },
    {
      id: "source",
      label: t("p5.application.answers.cameFrom"),
      value: sourceText(answers.source),
    },
  ];

  return (
    <AdminShell
      nav={
        <AdminNav active="entrepreneurs" counts={{ needs: vm.needsCount }} />
      }
    >
      <Breadcrumb
        items={[
          {
            label: t("p5.application.trail.people"),
            href: "#entrepreneurs",
          },
          {
            label: t("p5.application.trail.applications"),
            href: "#entrepreneurs/applications",
          },
        ]}
      />
      <div style={TOP}>
        <div style={WHO}>
          <PageTitle surface="admin">
            <span style={NAME}>
              <span aria-hidden="true" style={{ display: "contents" }}>
                <Avatar
                  initials={initials(applicant.name)}
                  size={52}
                  shape="square"
                  tone="info"
                />
              </span>
              {applicant.name}
            </span>
          </PageTitle>
          <Badge tone="info">{applicant.stateText}</Badge>
        </div>
        <div style={ACTIONS}>
          <Button
            size="admin-34"
            variant="secondary"
            loading={decline.pending}
            disabled={busy && !decline.pending}
            onClick={() => decline.run()}
          >
            {t("p5.application.decline")}
          </Button>
          <Button
            size="admin-34"
            variant="secondary"
            loading={waiting.pending}
            disabled={busy && !waiting.pending}
            onClick={() => waiting.run()}
          >
            {t("p5.application.waitingList")}
          </Button>
          {vm.canApprove ? (
            <Button
              size="admin-40"
              loading={approve.pending}
              disabled={busy && !approve.pending}
              onClick={() => approve.run()}
            >
              {t("p5.application.approve")}
            </Button>
          ) : null}
        </div>
      </div>
      {full ? (
        <Notice surface="admin" tone="attention">
          {t("p5.application.full")}
        </Notice>
      ) : null}
      {failed ? (
        <Notice surface="admin" tone="danger">
          {t("p5.application.failed")}
        </Notice>
      ) : null}
      <div style={COLUMNS}>
        <div style={LEFT}>
          <Card
            title={t("p5.application.voice.title")}
            action={<RatingBadge rating={vm.rating} />}
          >
            {voice ? (
              <AudioPlayer
                src={voice.src}
                duration={voice.duration}
                peaks={voice.peaks}
                startAt={voice.startAt}
              />
            ) : (
              <p style={MUTED}>{t("p5.application.voice.none")}</p>
            )}
            {checkRows.length > 0 ? <PairRows rows={checkRows} /> : null}
          </Card>
          <Card title={t("p5.application.answers.title")}>
            <PairRows rows={answerRows} />
          </Card>
        </div>
        <div style={RIGHT}>
          <Card title={t("p5.application.steps.title")}>
            <ol style={STEPS}>
              {vm.steps.map((step) => (
                <Step key={step.id} step={step} />
              ))}
            </ol>
          </Card>
          <Card title={t("p5.application.room.title")}>
            <PairRows
              rows={[
                {
                  id: "active",
                  label: t("p5.application.room.active"),
                  value: t("p5.application.room.activeOf", {
                    active: room.active,
                    max: room.maxActive,
                  }),
                },
                {
                  id: "waiting",
                  label: t("p5.application.room.waiting"),
                  value: room.callsWaiting,
                },
                {
                  id: "others",
                  label: t("p5.application.room.others", {
                    area: answers.area,
                  }),
                  value:
                    room.othersInArea === 0
                      ? t("p5.application.room.none")
                      : room.othersInArea,
                },
              ]}
            />
          </Card>
        </div>
      </div>
    </AdminShell>
  );
}
