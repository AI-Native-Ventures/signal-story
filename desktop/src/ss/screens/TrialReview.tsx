import { t } from "@signal-story/i18n";
import {
  Badge,
  type BadgeTone,
  Button,
  Card,
  CheckBadge,
  FactRows,
  Table,
  TextArea,
  VisuallyHidden,
} from "@signal-story/ui";
import { type CSSProperties, useState } from "react";
import { useGuardedAction } from "../shared/useGuardedAction.ts";
import { useSyncedState } from "../shared/useSyncedState.ts";
import { EntrepreneursFrame } from "./EntrepreneursFrame.tsx";
import { PersonCell } from "./EntrepreneursParts.tsx";
import type { OwnerVerdict, TrialReviewVm } from "./TrialReview.vm.ts";

// admin/TrialReview: one entrepreneur's trial calls, judged: what she recorded, what the owner did and said, the note she sees
// in her app, End her trial and Pass her now, how a trial is judged, and the others on trial. Library parts and tokens.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

/** The words an owner's tap gets, and the chip's look. A tap that has not happened is "Not asked yet", never a cross. */
const VERDICT: Record<OwnerVerdict, { tone: BadgeTone; key: string }> = {
  helpful: { tone: "success", key: "trialReview.owner.helpful" },
  not_helpful: { tone: "danger", key: "trialReview.owner.notHelpful" },
  no_answer: { tone: "neutral", key: "trialReview.owner.noAnswer" },
  not_asked: { tone: "neutral", key: "trialReview.owner.notAsked" },
};

const HEAD: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
};
const BUTTONS: CSSProperties = { display: "flex", gap: "var(--ss-space-10)" };

export type TrialReviewScreenProps = {
  vm: TrialReviewVm;
  /** "Pass her now": the trial is passed. Called once however often it is pressed while it is in flight. */
  onPass?: (decision: {
    entrepreneurId: string;
    note: string;
  }) => Promise<void> | void;
  /** "End her trial". Same rule as `onPass`. */
  onEnd?: (decision: {
    entrepreneurId: string;
    note: string;
  }) => Promise<void> | void;
  /** "Open chat" on one call. */
  onOpenChat?: (callId: string) => void;
  /** "Open" on someone else on trial. */
  onOpenPerson?: (entrepreneurId: string) => void;
  /** The note changed (each edit). */
  onNoteChange?: (note: string) => void;
};

/** The Trial calls tab of Entrepreneurs. */
export function TrialReviewScreen({
  vm,
  onPass,
  onEnd,
  onOpenChat,
  onOpenPerson,
  onNoteChange,
}: TrialReviewScreenProps) {
  const [note, setNote] = useSyncedState(vm.note);
  const [deciding, setDeciding] = useState<"pass" | "end">("pass");
  const { entrepreneur } = vm;
  // One guard for both decisions: while either is in flight, neither can be sent again.
  const decide = useGuardedAction(
    async (kind: "pass" | "end", text: string) => {
      const decision = { entrepreneurId: entrepreneur.id, note: text };
      await (kind === "pass" ? onPass?.(decision) : onEnd?.(decision));
    },
    "Trial decision",
  );
  const press = (kind: "pass" | "end") => {
    setDeciding(kind);
    decide.run(kind, note);
  };

  return (
    <EntrepreneursFrame active="trial" needsCount={vm.needsCount}>
      <Card>
        <div style={HEAD}>
          <PersonCell
            initials={entrepreneur.initials}
            name={entrepreneur.name}
            sub={t("trialReview.where", {
              place: entrepreneur.place,
              done: entrepreneur.callsDone,
              total: entrepreneur.callsTotal,
            })}
          />
          <div style={BUTTONS}>
            <Button
              size="admin-34"
              variant="secondary"
              disabled={decide.pending}
              loading={decide.pending && deciding === "end"}
              onClick={() => press("end")}
            >
              {t("trialReview.end")}
            </Button>
            <Button
              size="admin-40"
              disabled={decide.pending}
              loading={decide.pending && deciding === "pass"}
              onClick={() => press("pass")}
            >
              {t("trialReview.pass")}
            </Button>
          </div>
        </div>
        {decide.failed ? (
          <span role="alert">{t("trialReview.failed")}</span>
        ) : null}
        <Table
          label={t("trialReview.tableLabel")}
          columns={[
            {
              key: "number",
              header: t("trialReview.columns.number"),
              hideHeader: true,
            },
            { key: "business", header: t("trialReview.columns.business") },
            { key: "recorded", header: t("trialReview.columns.recorded") },
            { key: "inTime", header: t("trialReview.columns.inTime") },
            { key: "opened", header: t("trialReview.columns.opened") },
            { key: "verdict", header: t("trialReview.columns.verdict") },
            {
              key: "chat",
              header: t("trialReview.columns.chat"),
              align: "right",
              hideHeader: true,
            },
          ]}
          rows={vm.calls.map((call) => ({
            id: call.id,
            cells: {
              number: <b>{call.number}</b>,
              business: call.business,
              recorded: call.recorded,
              inTime: call.recordedInTime ? (
                <CheckBadge size={22} />
              ) : (
                <VisuallyHidden>{t("trialReview.notInTime")}</VisuallyHidden>
              ),
              opened: call.ownerOpenedLink ? (
                <CheckBadge size={22} />
              ) : (
                <VisuallyHidden>{t("trialReview.notOpened")}</VisuallyHidden>
              ),
              verdict: (
                <Badge tone={VERDICT[call.ownerSaid].tone}>
                  {t(VERDICT[call.ownerSaid].key)}
                </Badge>
              ),
              chat: (
                <Button
                  size="admin-34"
                  variant="secondary"
                  onClick={() => onOpenChat?.(call.id)}
                >
                  {t("trialReview.openChat")}
                </Button>
              ),
            },
          }))}
        />
        <TextArea
          label={t("trialReview.noteLabel", { name: entrepreneur.firstName })}
          value={note}
          onChange={(value) => {
            setNote(value);
            onNoteChange?.(value);
          }}
        />
      </Card>
      <Card title={t("trialReview.judged.title")}>
        <FactRows
          rows={[
            {
              id: "calls",
              label: t("trialReview.judged.calls.label"),
              value: t("trialReview.judged.calls.value"),
            },
            {
              id: "look",
              label: t("trialReview.judged.look.label"),
              value: t("trialReview.judged.look.value"),
            },
            {
              id: "asked",
              label: t("trialReview.judged.asked.label"),
              value: t("trialReview.judged.asked.value"),
            },
          ]}
        />
      </Card>
      <Card title={t("trialReview.also.title")}>
        <Table
          label={t("trialReview.also.tableLabel")}
          columns={[
            {
              key: "person",
              header: t("trialReview.also.columns.person"),
              hideHeader: true,
            },
            { key: "done", header: t("trialReview.also.columns.done") },
            { key: "waiting", header: t("trialReview.also.columns.waiting") },
            {
              key: "open",
              header: t("trialReview.also.columns.open"),
              align: "right",
              hideHeader: true,
            },
          ]}
          rows={vm.alsoOnTrial.map((row) => ({
            id: row.id,
            cells: {
              person: (
                <PersonCell
                  initials={row.initials}
                  name={row.name}
                  sub={row.place}
                />
              ),
              done:
                row.callsDone === null
                  ? t("trialReview.also.training")
                  : t("trialReview.also.callsDone", row.callsDone),
              waiting: row.waiting > 0 ? row.waiting : "",
              open: (
                <Button
                  size="admin-34"
                  variant="secondary"
                  onClick={() => onOpenPerson?.(row.id)}
                >
                  {t("trialReview.also.open")}
                </Button>
              ),
            },
          }))}
        />
      </Card>
    </EntrepreneursFrame>
  );
}
