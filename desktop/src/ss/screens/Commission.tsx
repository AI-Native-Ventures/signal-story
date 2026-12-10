import { t } from "@signal-story/i18n";
import {
  Badge,
  Button,
  Card,
  ChatBubble,
  CheckBadge,
  DropdownTrigger,
  FactRows,
  StatTile,
  Table,
  VisuallyHidden,
} from "@signal-story/ui";
import { type CSSProperties, useState } from "react";
import { useGuardedAction } from "../shared/useGuardedAction.ts";
import { ChangeStepModal } from "./ChangeStepModal.tsx";
import {
  COMMISSION_STEPS,
  type CommissionStep,
  type CommissionVm,
  type GiveStep,
  SIGNAL_STORY,
  type StepChange,
} from "./Commission.vm.ts";
import { EntrepreneursFrame } from "./EntrepreneursFrame.tsx";
import { PersonCell } from "./EntrepreneursParts.tsx";
import { formatPercent, formatRand } from "./entrepreneursMoney.ts";
import { Pager, StatRow, StatSlot } from "./OutreachParts.tsx";

// admin/Commission: three tiles and a fourth, the open query with the evidence behind it, and who won each step for every
// client. Library parts and tokens. Every number (shares, earnings, totals) arrives worked out by the server: nothing is
// added up or rounded here. Without `can.changePrices` the page only reads: no Change, no query buttons.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

const MUTED: CSSProperties = { color: "var(--ss-color-muted)" };
const DANGER: CSSProperties = { color: "var(--ss-color-danger)" };
const BODY: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const HALF: CSSProperties = {
  flex: "1 1 300px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const BUTTONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-10)",
};

/** A step the entrepreneur won is a tick; one Signal Story kept is its name in muted text. */
function stepCell(held: boolean) {
  return held ? (
    <CheckBadge size={22} />
  ) : (
    <span style={MUTED}>{t("commission.won.signalStory")}</span>
  );
}

export type CommissionScreenProps = {
  vm: CommissionVm;
  /** "Give him the step": the query is decided in his favour. Called once however often it is pressed while it is in flight. */
  onGiveStep?: (give: GiveStep) => Promise<void> | void;
  /** "Keep it as it is": the query is closed with nothing changed. */
  onKeepAsItIs?: (queryId: string) => Promise<void> | void;
  /** "Ask him a question". */
  onAskQuestion?: (queryId: string) => Promise<void> | void;
  /** The "All entrepreneurs" button: the screen's owner shows its list. */
  onPickEntrepreneur?: () => void;
  /** "Save change" in the Change dialog: who holds each step of one client. */
  onChangeSteps?: (change: StepChange) => Promise<void> | void;
  onPage?: (direction: "previous" | "next") => void;
};

/** The Commission tab of Entrepreneurs. */
export function CommissionScreen({
  vm,
  onGiveStep,
  onKeepAsItIs,
  onAskQuestion,
  onPickEntrepreneur,
  onChangeSteps,
  onPage,
}: CommissionScreenProps) {
  const [changing, setChanging] = useState<string | null>(null);
  const { query, tiles, can } = vm;
  // One guard for the three answers to a query: while one is in flight none can be sent again.
  const answer = useGuardedAction(async (kind: "give" | "keep" | "ask") => {
    if (query === null) return;
    if (kind === "give") {
      await onGiveStep?.({
        queryId: query.id,
        step: query.step,
        to: query.entrepreneur.id,
      });
    } else if (kind === "keep") await onKeepAsItIs?.(query.id);
    else await onAskQuestion?.(query.id);
  }, "Answer a commission query");
  const changingRow = vm.rows.find((row) => row.id === changing);

  const holdersOf = (rowId: string): Record<CommissionStep, string> => {
    const row = vm.rows.find((r) => r.id === rowId);
    const who = row?.entrepreneur?.id ?? SIGNAL_STORY;
    return Object.fromEntries(
      COMMISSION_STEPS.map((step) => [
        step,
        row?.steps[step] ? who : SIGNAL_STORY,
      ]),
    ) as Record<CommissionStep, string>;
  };

  const columns = [
    {
      key: "client",
      header: t("commission.columns.client"),
    },
    ...COMMISSION_STEPS.map((step) => ({
      key: step,
      header: t(`commission.columns.${step}`),
    })),
    { key: "entrepreneur", header: t("commission.columns.entrepreneur") },
    {
      key: "share",
      header: t("commission.columns.share"),
      align: "right" as const,
    },
    {
      key: "earns",
      header: t("commission.columns.earns"),
      align: "right" as const,
    },
    ...(can.changePrices
      ? [
          {
            key: "change",
            header: t("commission.columns.change"),
            align: "right" as const,
            hideHeader: true,
          },
        ]
      : []),
  ];

  return (
    <EntrepreneursFrame active="commission" needsCount={vm.needsCount}>
      <StatRow>
        <StatSlot>
          <StatTile
            label={t("commission.tiles.clients")}
            value={tiles.clientsWithCommission}
          />
        </StatSlot>
        <StatSlot>
          <StatTile
            label={t("commission.tiles.commission")}
            value={formatRand(tiles.commissionThisMonthCents)}
          />
        </StatSlot>
        <StatSlot>
          <StatTile
            label={t("commission.tiles.queries")}
            value={tiles.queriesOpen}
            caption={
              tiles.queriesOpen > 0 ? (
                <span style={DANGER}>{t("commission.tiles.needsYou")}</span>
              ) : undefined
            }
          />
        </StatSlot>
        <StatSlot>
          <StatTile
            label={t("commission.tiles.changed")}
            value={tiles.changedThisMonth}
          />
        </StatSlot>
      </StatRow>
      {query !== null ? (
        <Card
          title={t("commission.query.title")}
          action={<Badge tone="neutral">{query.age}</Badge>}
        >
          <div style={BODY}>
            <div style={HALF}>
              <ChatBubble
                from="them"
                surface="admin"
                label={query.entrepreneur.name}
              >
                {query.message}
              </ChatBubble>
            </div>
            <div style={HALF}>
              <FactRows
                rows={[
                  {
                    id: "offer",
                    label: t("commission.query.offerSent"),
                    value: query.evidence.offerSent,
                  },
                  {
                    id: "called",
                    label: t("commission.query.called", {
                      name: query.entrepreneur.firstName,
                    }),
                    value: t("commission.query.calledValue", {
                      date: query.evidence.calledOn,
                      minutes: query.evidence.callMinutes,
                    }),
                  },
                  {
                    id: "yes",
                    label: t("commission.query.ownerSaidYes"),
                    value: t("commission.query.ownerSaidYesValue", {
                      minutes: query.evidence.ownerSaidYesAfterMinutes,
                    }),
                  },
                  {
                    id: "record",
                    label: t("commission.query.onRecord"),
                    value: query.evidence.onRecord,
                  },
                ]}
              />
            </div>
          </div>
          {can.changePrices ? (
            <div style={BUTTONS}>
              <Button
                size="admin-40"
                disabled={answer.pending}
                onClick={() => answer.run("give")}
              >
                {t("commission.query.give")}
              </Button>
              <VisuallyHidden>
                {t("commission.query.afterGiving", {
                  business: query.business,
                  share: formatPercent(query.afterGiving.shareBps),
                  earns: formatRand(query.afterGiving.earnsCents),
                })}
              </VisuallyHidden>
              <Button
                size="admin-34"
                variant="secondary"
                disabled={answer.pending}
                onClick={() => answer.run("keep")}
              >
                {t("commission.query.keep")}
              </Button>
              <Button
                size="admin-34"
                variant="secondary"
                disabled={answer.pending}
                onClick={() => answer.run("ask")}
              >
                {t("commission.query.ask")}
              </Button>
            </div>
          ) : null}
          {answer.failed ? (
            <span role="alert">{t("commission.query.failed")}</span>
          ) : null}
        </Card>
      ) : null}
      <Card
        title={t("commission.won.title")}
        action={
          <DropdownTrigger onClick={() => onPickEntrepreneur?.()}>
            {vm.filterLabel}
          </DropdownTrigger>
        }
      >
        <Table
          label={t("commission.won.tableLabel")}
          columns={columns}
          rows={vm.rows.map((row) => ({
            id: row.id,
            cells: {
              client: (
                <PersonCell
                  initials={row.client.initials}
                  name={row.client.name}
                />
              ),
              brought_in: stepCell(row.steps.brought_in),
              got_yes: stepCell(row.steps.got_yes),
              got_payment: stepCell(row.steps.got_payment),
              entrepreneur: (
                <b>{row.entrepreneur?.name ?? t("commission.won.none")}</b>
              ),
              share: formatPercent(row.shareBps),
              earns: <b>{formatRand(row.earnsCents)}</b>,
              change: (
                <Button
                  size="admin-34"
                  variant="secondary"
                  onClick={() => setChanging(row.id)}
                >
                  {t("commission.won.change")}
                </Button>
              ),
            },
          }))}
        />
        <Pager page={vm.page} onPage={onPage} />
      </Card>
      {can.changePrices && changingRow !== undefined ? (
        <ChangeStepModal
          key={changingRow.id}
          open
          onClose={() => setChanging(null)}
          row={{
            id: changingRow.id,
            clientName: changingRow.client.name,
            holders: holdersOf(changingRow.id),
          }}
          holders={vm.holders}
          onSave={onChangeSteps}
        />
      ) : null}
    </EntrepreneursFrame>
  );
}
