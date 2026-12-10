import { t } from "@signal-story/i18n";
import {
  Avatar,
  Badge,
  Button,
  Card,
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
import { day, initials, rand } from "./entrepreneursFormat.ts";
import { ChangePersonModal } from "./ChangePersonModal.tsx";
import {
  EntrepreneursLayout,
  type EntrepreneursTab,
} from "./EntrepreneursLayout.tsx";
import { PairRows } from "./EntrepreneursParts.tsx";
import { candidatesFor, type SupportVm } from "./Support.vm.ts";

// admin/Support: who looks after whom. Four figures, a row for each client with the person looking after them and a Change
// button, how much room each person has, and the rule for when a person is away or leaves. Change opens a dialog (not drawn on
// any board) to move the client to someone with room; the dialog reports the move and the caller sends the next model. The
// money in two figures is drawn only when the model has `money` (never for someone who runs the day).

export type SupportScreenProps = {
  vm: SupportVm;
  /** A tab other than Support was pressed. */
  onTab?: (tab: EntrepreneursTab, event: MouseEvent<HTMLElement>) => void;
  /** The change dialog's Change was pressed: move this client to this person. Sent once until it settles. */
  onChangePerson?: (clientId: string, personId: string) => Promise<void> | void;
};

const TILE_ROW: CSSProperties = {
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
const COLUMNS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const LEFT: CSSProperties = {
  flex: "3 1 600px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const RIGHT: CSSProperties = {
  flex: "1 1 240px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const CLIENT: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-12)",
};
const STRONG: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};

function Slot({ children }: { children: ReactNode }) {
  return <div style={TILE_SLOT}>{children}</div>;
}

/** The Support page of Entrepreneurs. */
export function SupportScreen({
  vm,
  onTab,
  onChangePerson,
}: SupportScreenProps) {
  const [changing, setChanging] = useState<string | null>(null);
  const row = vm.rows.find((r) => r.id === changing);
  const columns: TableColumn[] = [
    {
      key: "client",
      header: t("p5.support.table.client"),
      rowHeader: true,
    },
    { key: "person", header: t("p5.support.table.person") },
    { key: "since", header: t("p5.support.table.since") },
    {
      key: "questions",
      header: t("p5.support.table.questions"),
      align: "right",
    },
    { key: "answers", header: t("p5.support.table.answers") },
    {
      key: "change",
      header: t("p5.support.table.change"),
      align: "right",
      hideHeader: true,
    },
  ];
  return (
    <EntrepreneursLayout
      active="support"
      needsCount={vm.needsCount}
      onTab={onTab}
    >
      <div style={TILE_ROW}>
        <Slot>
          <StatTile
            label={t("p5.support.tiles.paying")}
            value={vm.tiles.payingClients}
            caption={
              vm.money
                ? t("p5.support.tiles.payingMonth", {
                    amount: rand(vm.money.paysCents),
                  })
                : undefined
            }
          />
        </Slot>
        {vm.money ? (
          <Slot>
            <StatTile
              label={t("p5.support.tiles.payOut")}
              value={rand(vm.money.payoutCents)}
              caption={t("p5.support.tiles.perClient", {
                amount: rand(vm.money.perClientCents),
              })}
            />
          </Slot>
        ) : null}
        <Slot>
          <StatTile
            label={t("p5.support.tiles.questions")}
            value={vm.tiles.openQuestions}
          />
        </Slot>
        <Slot>
          <StatTile
            label={t("p5.support.tiles.slowest")}
            value={vm.tiles.slowestAnswer}
          />
        </Slot>
      </div>
      <div style={COLUMNS}>
        <div style={LEFT}>
          <Card title={t("p5.support.whoTitle")}>
            <Table
              label={t("p5.support.table.label")}
              columns={columns}
              rows={vm.rows.map((r) => ({
                id: r.id,
                cells: {
                  client: (
                    <span style={CLIENT}>
                      <span aria-hidden="true" style={{ display: "contents" }}>
                        <Avatar
                          initials={initials(r.client)}
                          size={36}
                          shape="square"
                        />
                      </span>
                      <span style={STRONG}>{r.client}</span>
                    </span>
                  ),
                  person: <b>{r.supporter}</b>,
                  since: day(r.since, "short"),
                  questions: r.openQuestions,
                  answers: (
                    <Badge
                      tone={r.answersIn.slow ? "attention" : "success"}
                      inline
                    >
                      {r.answersIn.text}
                    </Badge>
                  ),
                  change: (
                    <Button
                      size="admin-34"
                      variant="secondary"
                      onClick={() => setChanging(r.id)}
                    >
                      {t("p5.support.table.change")}
                      <VisuallyHidden>{` ${r.client}`}</VisuallyHidden>
                    </Button>
                  ),
                },
              }))}
            />
          </Card>
        </div>
        <div style={RIGHT}>
          <Card title={t("p5.support.roomTitle")}>
            <PairRows
              rows={vm.room.map((person) => ({
                id: person.id,
                label: person.name,
                value: t("p5.support.roomOf", {
                  taking: person.taking,
                  max: person.max,
                }),
              }))}
            />
          </Card>
          <Card title={t("p5.support.awayTitle")}>
            <PairRows
              rows={[
                {
                  id: "goTo",
                  label: t("p5.support.away.goTo"),
                  value: t("p5.support.away.goToValue"),
                },
                {
                  id: "cover",
                  label: t("p5.support.away.cover"),
                  value: t("p5.support.away.coverValue"),
                },
                {
                  id: "nobody",
                  label: t("p5.support.away.nobody"),
                  value: t("p5.support.away.nobodyValue"),
                },
              ]}
            />
          </Card>
        </div>
      </div>
      <ChangePersonModal
        client={
          row
            ? {
                id: row.id,
                name: row.client,
                supporter: row.supporter,
                openQuestions: row.openQuestions,
              }
            : null
        }
        candidates={row ? candidatesFor(vm.room, row.supporterId) : []}
        onClose={() => setChanging(null)}
        onConfirm={onChangePerson}
      />
    </EntrepreneursLayout>
  );
}
