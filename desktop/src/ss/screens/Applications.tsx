import { t } from "@signal-story/i18n";
import {
  Badge,
  Button,
  Card,
  CheckBadge,
  FilterChip,
  isPlainLeftClick,
  Notice,
  StatTile,
  Table,
  type TableColumn,
  VisuallyHidden,
} from "@signal-story/ui";
import {
  type CSSProperties,
  type MouseEvent,
  type ReactNode,
  useState,
} from "react";
import { useGuardedAction } from "../shared/useGuardedAction.ts";
import { day } from "./entrepreneursFormat.ts";
import {
  EntrepreneursLayout,
  type EntrepreneursTab,
} from "./EntrepreneursLayout.tsx";
import { PersonCell } from "./EntrepreneursParts.tsx";
import {
  APPLICATIONS_FILTERS,
  type ApplicantRow,
  type ApplicationsVm,
  type JoiningRow,
  type JoiningStep,
  joiningAction,
  roomFor,
} from "./Applications.vm.ts";
import { RatingBadge, sourceText } from "./ApplicationsParts.tsx";

// admin/Applications: the Applications page of Entrepreneurs. Four figures, a chip for each group of applicants with the
// applicants of the chosen group, and the people who are joining with what each still has to do. The chip on screen is the
// model's; choosing one reports it and the caller sends the model for that group. Nudge is sent once at a time; copying the
// apply link says when it is done.

export type ApplicationsScreenProps = {
  vm: ApplicationsVm;
  /** A tab other than Applications was pressed. */
  onTab?: (tab: EntrepreneursTab, event: MouseEvent<HTMLElement>) => void;
  /** A chip was chosen. */
  onFilter?: (filter: ApplicationsVm["filter"]) => void;
  /** An applicant's name or Open was pressed. */
  onOpenApplication?: (id: string) => void;
  /** "Copy the apply link" was pressed. The caller does the copy. Sent once until it settles. */
  onCopyApplyLink?: () => Promise<void> | void;
  /** Invite was pressed. */
  onInvite?: () => void;
  /** Nudge was pressed for someone who is joining. Sent once at a time. */
  onNudge?: (id: string) => Promise<void> | void;
  /** Review calls was pressed for someone who is joining. */
  onReviewCalls?: (id: string) => void;
};

const WRAP: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
};
const TILE_SLOT: CSSProperties = {
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr)",
  flex: "1 1 200px",
  minWidth: 0,
};
const CHIPS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const MUTED: CSSProperties = { color: "var(--ss-color-muted)" };
const EMPTY: CSSProperties = {
  margin: 0,
  color: "var(--ss-color-muted)",
};

function Slot({ children }: { children: ReactNode }) {
  return <div style={TILE_SLOT}>{children}</div>;
}

/** One step of joining: a tick, a bold count, a badge for an agreement that went out, or "Not yet". */
function stepCell(step: JoiningStep, countKey: string): ReactNode {
  switch (step.kind) {
    case "done":
      return <CheckBadge size={22} />;
    case "sent":
      return (
        <Badge tone="attention" inline>
          {t("p5.applications.joining.sent", { date: day(step.on, "short") })}
        </Badge>
      );
    case "progress":
      return <b>{t(countKey, { done: step.done, of: step.of })}</b>;
    default:
      return <span style={MUTED}>{t("p5.applications.joining.notYet")}</span>;
  }
}

/** The Applications page of Entrepreneurs. */
export function ApplicationsScreen({
  vm,
  onTab,
  onFilter,
  onOpenApplication,
  onCopyApplyLink,
  onInvite,
  onNudge,
  onReviewCalls,
}: ApplicationsScreenProps) {
  const [copied, setCopied] = useState(false);
  const copy = useGuardedAction(async () => {
    setCopied(false);
    await onCopyApplyLink?.();
    setCopied(true);
  }, "Copy the apply link");
  const [nudging, setNudging] = useState<string | null>(null);
  const nudge = useGuardedAction(async (id: string) => {
    setNudging(id);
    try {
      await onNudge?.(id);
    } finally {
      setNudging(null);
    }
  }, "Nudge");
  const { tiles } = vm;
  const room = roomFor(tiles);

  const applicantColumns: TableColumn[] = [
    {
      key: "applicant",
      header: t("p5.applications.table.applicant"),
      rowHeader: true,
    },
    { key: "cameFrom", header: t("p5.applications.table.cameFrom") },
    { key: "speaks", header: t("p5.applications.table.speaks") },
    {
      key: "hours",
      header: t("p5.applications.table.hours"),
      align: "right",
    },
    { key: "voice", header: t("p5.applications.table.voice") },
    { key: "applied", header: t("p5.applications.table.applied") },
    {
      key: "open",
      header: t("p5.applications.table.open"),
      hideHeader: true,
    },
  ];
  const joiningColumns: TableColumn[] = [
    {
      key: "person",
      header: t("p5.applications.joining.person"),
      rowHeader: true,
      hideHeader: true,
    },
    { key: "agreement", header: t("p5.applications.joining.agreement") },
    { key: "training", header: t("p5.applications.joining.training") },
    { key: "practice", header: t("p5.applications.joining.practice") },
    { key: "trial", header: t("p5.applications.joining.trial") },
    { key: "payout", header: t("p5.applications.joining.payout") },
    {
      key: "action",
      header: t("p5.applications.joining.nudge"),
      hideHeader: true,
    },
  ];

  const openHref = (id: string) => `#entrepreneurs/applications/${id}`;
  const applicantRow = (a: ApplicantRow) => ({
    id: a.id,
    cells: {
      applicant: (
        <PersonCell
          name={a.name}
          area={a.area}
          href={openHref(a.id)}
          onOpen={() => onOpenApplication?.(a.id)}
        />
      ),
      cameFrom: sourceText(a.source),
      speaks: a.speaks,
      hours: a.hoursAWeek,
      voice: <RatingBadge rating={a.rating} inline />,
      applied: a.applied,
      open: (
        <Button
          size="admin-34"
          variant="secondary"
          href={openHref(a.id)}
          onClick={(event) => {
            if (!onOpenApplication || !isPlainLeftClick(event)) return;
            event.preventDefault();
            onOpenApplication(a.id);
          }}
        >
          {t("p5.applications.table.open")}
          <VisuallyHidden>{` ${a.name}`}</VisuallyHidden>
        </Button>
      ),
    },
  });

  const joiningRow = (j: JoiningRow) => {
    const action = joiningAction(j);
    return {
      id: j.id,
      cells: {
        person: <PersonCell name={j.name} area={j.area} href="#" />,
        agreement: stepCell(j.agreement, "p5.applications.joining.calls"),
        training: stepCell(j.training, "p5.applications.joining.lessons"),
        practice: stepCell(j.practiceCall, "p5.applications.joining.calls"),
        trial: stepCell(j.trialCalls, "p5.applications.joining.calls"),
        payout: stepCell(j.payoutDetails, "p5.applications.joining.calls"),
        action:
          action === "review" ? (
            <Button
              size="admin-34"
              variant="secondary"
              href="#entrepreneurs/trial"
              onClick={(event) => {
                if (!onReviewCalls || !isPlainLeftClick(event)) return;
                event.preventDefault();
                onReviewCalls(j.id);
              }}
            >
              {t("p5.applications.joining.review")}
              <VisuallyHidden>{` ${j.name}`}</VisuallyHidden>
            </Button>
          ) : (
            <Button
              size="admin-34"
              variant="secondary"
              loading={nudge.pending && nudging === j.id}
              onClick={() => nudge.run(j.id)}
            >
              {t("p5.applications.joining.nudge")}
              <VisuallyHidden>{` ${j.name}`}</VisuallyHidden>
            </Button>
          ),
      },
    };
  };

  const actions = (
    <>
      <Button
        size="admin-34"
        variant="secondary"
        loading={copy.pending}
        onClick={() => copy.run()}
      >
        {copied && !copy.failed
          ? t("p5.applications.copied")
          : t("p5.applications.copyLink")}
      </Button>
      <Button
        size="admin-40"
        href="#entrepreneurs/invite"
        onClick={(event) => {
          if (!onInvite || !isPlainLeftClick(event)) return;
          event.preventDefault();
          onInvite();
        }}
      >
        {t("p5.applications.invite")}
      </Button>
    </>
  );

  return (
    <EntrepreneursLayout
      active="applications"
      needsCount={vm.needsCount}
      actions={actions}
      onTab={onTab}
    >
      {copy.failed ? (
        <Notice surface="admin" tone="danger">
          {t("p5.applications.copyFailed")}
        </Notice>
      ) : null}
      {nudge.failed ? (
        <Notice surface="admin" tone="danger">
          {t("p5.applications.joining.nudgeFailed")}
        </Notice>
      ) : null}
      <div style={WRAP}>
        <Slot>
          <StatTile
            label={t("p5.applications.tiles.new")}
            value={tiles.new}
            caption={t("p5.applications.tiles.oldest", {
              age: tiles.oldestNew,
            })}
          />
        </Slot>
        <Slot>
          <StatTile
            label={t("p5.applications.tiles.joining")}
            value={tiles.joining}
            caption={
              tiles.onTrialCalls > 0
                ? t("p5.applications.tiles.onTrial", {
                    count: tiles.onTrialCalls,
                  })
                : undefined
            }
          />
        </Slot>
        <Slot>
          <StatTile
            label={t("p5.applications.tiles.active")}
            value={t("p5.applications.tiles.activeOf", {
              active: tiles.active,
              max: tiles.maxActive,
            })}
            caption={
              room > 0
                ? t("p5.applications.tiles.room", { count: room })
                : t("p5.applications.tiles.full")
            }
          />
        </Slot>
        <Slot>
          <StatTile
            label={t("p5.applications.tiles.waiting")}
            value={tiles.waitingList}
          />
        </Slot>
      </div>
      <Card>
        {/* biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border and legend the board does not draw */}
        <div
          role="group"
          aria-label={t("p5.applications.filters.label")}
          style={CHIPS}
        >
          {APPLICATIONS_FILTERS.map((id) => (
            <FilterChip
              key={id}
              label={t(`p5.applications.filters.${id}`)}
              count={vm.counts[id]}
              selected={vm.filter === id}
              onChange={() => {
                if (vm.filter !== id) onFilter?.(id);
              }}
            />
          ))}
        </div>
        {vm.applicants.length === 0 ? (
          <p style={EMPTY}>{t("p5.applications.empty")}</p>
        ) : (
          <Table
            label={t("p5.applications.table.label")}
            columns={applicantColumns}
            rows={vm.applicants.map(applicantRow)}
          />
        )}
      </Card>
      <Card title={t("p5.applications.joining.title")}>
        <Table
          label={t("p5.applications.joining.label")}
          columns={joiningColumns}
          rows={vm.joining.map(joiningRow)}
        />
      </Card>
    </EntrepreneursLayout>
  );
}
