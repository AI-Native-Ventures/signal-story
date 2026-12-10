import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Avatar,
  Badge,
  type BadgeTone,
  Breadcrumb,
  Button,
  Card,
  FilterChip,
  isPlainLeftClick,
  Modal,
  Notice,
  PageTitle,
  StatTile,
  Table,
  type TableColumn,
  VisuallyHidden,
} from "@signal-story/ui";
import { type CSSProperties, type ReactNode, useState } from "react";
import { useGuardedAction } from "../shared/useGuardedAction.ts";
import { day, initials, monthName, rand } from "./entrepreneursFormat.ts";
import { PairRows, Pager, TwoLines } from "./EntrepreneursParts.tsx";
import {
  CALLS_VIEWS,
  type CallReason,
  type CallsView,
  type ClientRow,
  type EntrepreneurVm,
  earnsCents,
  type PartRole,
  type PersonState,
} from "./Entrepreneur.vm.ts";

// admin/Entrepreneur: one entrepreneur. The trail and name with Message, Pause and Give him calls, five figures, his calls and
// his clients (each one page of a longer list, paged by the caller), and at the right the agreement, his payouts and how to
// reach him. The money (two tiles, the client columns, the agreement terms and the payouts card) is drawn only when the model has
// `money`: for someone who runs the day the model has none, so none can be drawn.
//
// Message is a link to WhatsApp; Pause asks once, in a dialog, and then posts once; Give him calls posts once and says how many
// calls he was given. The dialog is not drawn on any board.

export type EntrepreneurScreenProps = {
  vm: EntrepreneurVm;
  /** Message was pressed: the WhatsApp link to open in the admin's browser. Without this the link opens as a link does. */
  onMessage?: (url: string) => void;
  /** Pause was confirmed. Sent once until it settles; the dialog closes when it succeeds. */
  onPause?: () => Promise<void> | void;
  /** Give him calls was pressed. Sent once until it settles. Return how many calls he was given. */
  onGiveCalls?: () =>
    | Promise<{ given: number } | undefined>
    | { given: number }
    | undefined;
  /** A chip of His calls was chosen. The rows change when the caller sends the next model. */
  onCallsView?: (view: CallsView) => void;
  onCallsPage?: (direction: "previous" | "next") => void;
  /** Open brief on a call row. */
  onOpenBrief?: (callId: string) => void;
  onClientsPage?: (direction: "previous" | "next") => void;
  onViewAgreement?: () => void;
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
  flex: "2 1 560px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const RIGHT: CSSProperties = {
  flex: "1 1 320px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const CHIPS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const BODY: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  color: "var(--ss-color-muted)",
};
const STATE_TONE: Record<PersonState, BadgeTone> = {
  active: "success",
  joining: "attention",
  paused: "neutral",
};
const REASON: Record<CallReason, { tone: BadgeTone; key: string }> = {
  previewUnopened: {
    tone: "attention",
    key: "p5.entrepreneur.calls.reason.previewUnopened",
  },
  offerIgnored: {
    tone: "neutral",
    key: "p5.entrepreneur.calls.reason.offerIgnored",
  },
  askedForPerson: {
    tone: "info",
    key: "p5.entrepreneur.calls.reason.askedForPerson",
  },
};
const VIEW_KEY: Record<CallsView, string> = {
  waiting: "p5.entrepreneur.calls.views.waiting",
  done: "p5.entrepreneur.calls.views.done",
};
const ROLE_KEY: Record<PartRole, string> = {
  brought: "p5.entrepreneur.clients.part.brought",
  yesAndPayment: "p5.entrepreneur.clients.part.yesAndPayment",
  payment: "p5.entrepreneur.clients.part.payment",
};

function Slot({ children }: { children: ReactNode }) {
  return <div style={TILE_SLOT}>{children}</div>;
}

function partOf(money: NonNullable<ClientRow["money"]>) {
  const first =
    money.role === "payment" && money.ofCents !== undefined
      ? t("p5.entrepreneur.clients.part.paymentOf", {
          percent: money.percent,
          of: rand(money.ofCents),
        })
      : t(ROLE_KEY[money.role], { percent: money.percent });
  const second = money.alsoSupport
    ? t("p5.entrepreneur.clients.alsoSupport")
    : money.addOn !== undefined
      ? t("p5.entrepreneur.clients.addOn", { addOn: money.addOn })
      : undefined;
  return <TwoLines first={first} second={second} />;
}

/** One entrepreneur. */
export function EntrepreneurScreen({
  vm,
  onMessage,
  onPause,
  onGiveCalls,
  onCallsView,
  onCallsPage,
  onOpenBrief,
  onClientsPage,
  onViewAgreement,
}: EntrepreneurScreenProps) {
  const { person, tiles, money } = vm;
  const [asking, setAsking] = useState(false);
  const [given, setGiven] = useState<number | null>(null);
  const pause = useGuardedAction(async () => {
    await onPause?.();
    setAsking(false);
  }, "Pause");
  const give = useGuardedAction(async () => {
    const result = await onGiveCalls?.();
    setGiven(result?.given ?? null);
  }, "Give calls");
  const messageUrl = `https://wa.me/${person.whatsapp}`;

  const callColumns: TableColumn[] = [
    { key: "business", header: t("p5.entrepreneur.calls.business") },
    { key: "why", header: t("p5.entrepreneur.calls.why") },
    { key: "tries", header: t("p5.entrepreneur.calls.tries") },
    { key: "waiting", header: t("p5.entrepreneur.calls.waiting") },
    {
      key: "open",
      header: t("p5.entrepreneur.calls.open"),
      align: "right",
      hideHeader: true,
    },
  ];
  const clientColumns: TableColumn[] = [
    {
      key: "client",
      header: t("p5.entrepreneur.clients.client"),
      rowHeader: true,
    },
    ...(money
      ? ([
          { key: "part", header: t("p5.entrepreneur.clients.part.label") },
          {
            key: "pays",
            header: t("p5.entrepreneur.clients.pays"),
            align: "right",
          },
          {
            key: "earns",
            header: t("p5.entrepreneur.clients.earns"),
            align: "right",
          },
          {
            key: "status",
            header: t("p5.entrepreneur.clients.status"),
            hideHeader: true,
          },
        ] satisfies TableColumn[])
      : []),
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
            label: t("p5.entrepreneur.trail"),
            href: "#entrepreneurs",
          },
        ]}
      />
      <div style={TOP}>
        <div style={WHO}>
          <PageTitle surface="admin">
            <span style={NAME}>
              <span aria-hidden="true" style={{ display: "contents" }}>
                <Avatar
                  initials={initials(person.name)}
                  size={36}
                  shape="square"
                  tone="person"
                />
              </span>
              {person.name}
            </span>
          </PageTitle>
          <Badge tone={STATE_TONE[person.state]}>{person.stateText}</Badge>
        </div>
        <div style={ACTIONS}>
          {given === null ? null : (
            <Badge tone={given > 0 ? "success" : "neutral"}>
              {t(
                given === 1
                  ? "p5.entrepreneur.give.givenOne"
                  : "p5.entrepreneur.give.givenMany",
                { count: given },
              )}
            </Badge>
          )}
          <Button
            size="admin-34"
            variant="secondary"
            href={messageUrl}
            onClick={(event) => {
              if (!onMessage || !isPlainLeftClick(event)) return;
              event.preventDefault();
              onMessage(messageUrl);
            }}
          >
            {t("p5.entrepreneur.message")}
          </Button>
          <Button
            size="admin-34"
            variant="secondary"
            disabled={person.state !== "active"}
            onClick={() => setAsking(true)}
          >
            {t("p5.entrepreneur.pause")}
          </Button>
          <Button
            size="admin-40"
            disabled={person.state !== "active"}
            loading={give.pending}
            onClick={() => give.run()}
          >
            {t("p5.entrepreneur.give.button")}
          </Button>
        </div>
      </div>
      {give.failed ? (
        <Notice surface="admin" tone="danger">
          {t("p5.entrepreneur.give.failed")}
        </Notice>
      ) : null}
      <div style={TILE_ROW}>
        <Slot>
          <StatTile
            label={t("p5.entrepreneur.tiles.clients")}
            value={tiles.clients}
          />
        </Slot>
        {money ? (
          <>
            <Slot>
              <StatTile
                label={t("p5.entrepreneur.tiles.bringsIn")}
                value={rand(money.bringsInCents)}
                caption={t("p5.entrepreneur.tiles.aMonth")}
              />
            </Slot>
            <Slot>
              <StatTile
                label={t("p5.entrepreneur.tiles.earns")}
                value={rand(earnsCents(money))}
                caption={t("p5.entrepreneur.tiles.earnsSplit", {
                  commission: rand(money.commissionCents),
                  support: rand(money.supportCents),
                })}
              />
            </Slot>
          </>
        ) : null}
        <Slot>
          <StatTile
            label={t("p5.entrepreneur.tiles.closes")}
            value={
              tiles.closesOneIn === null
                ? t("p5.entrepreneur.tiles.noCloses")
                : t("p5.entrepreneurs.oneIn", { n: tiles.closesOneIn })
            }
          />
        </Slot>
        <Slot>
          <StatTile
            label={t("p5.entrepreneur.tiles.waiting")}
            value={tiles.waiting}
            caption={t("p5.entrepreneur.tiles.oldest", {
              age: tiles.oldestWaiting,
            })}
          />
        </Slot>
      </div>
      <div style={COLUMNS}>
        <div style={LEFT}>
          <Card
            title={t("p5.entrepreneur.calls.title")}
            action={
              // biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border and legend the board does not draw
              <div
                role="group"
                aria-label={t("p5.entrepreneur.calls.viewLabel")}
                style={CHIPS}
              >
                {CALLS_VIEWS.map((view) => (
                  <FilterChip
                    key={view}
                    label={t(VIEW_KEY[view])}
                    count={vm.calls.counts[view]}
                    selected={vm.calls.view === view}
                    onChange={() => {
                      if (vm.calls.view !== view) onCallsView?.(view);
                    }}
                  />
                ))}
              </div>
            }
          >
            <Table
              label={t("p5.entrepreneur.calls.table")}
              columns={callColumns}
              rows={vm.calls.rows.map((row) => ({
                id: row.id,
                cells: {
                  business: <TwoLines first={row.business} second={row.area} />,
                  why: (
                    <Badge tone={REASON[row.reason].tone} inline>
                      {t(REASON[row.reason].key)}
                    </Badge>
                  ),
                  tries: t("p5.entrepreneur.calls.triesOf", {
                    tries: row.tries,
                    max: row.triesMax,
                  }),
                  waiting: row.waiting,
                  open: (
                    <Button
                      size="admin-34"
                      variant="secondary"
                      onClick={() => onOpenBrief?.(row.id)}
                    >
                      {t("p5.entrepreneur.calls.open")}
                      <VisuallyHidden>{` ${row.business}`}</VisuallyHidden>
                    </Button>
                  ),
                },
              }))}
            />
            <Pager page={vm.calls.page} onPage={onCallsPage} />
          </Card>
          <Card title={t("p5.entrepreneur.clients.title")}>
            <Table
              label={t("p5.entrepreneur.clients.table")}
              columns={clientColumns}
              rows={vm.clients.rows.map((row) => ({
                id: row.id,
                cells: {
                  client: <TwoLines first={row.business} second={row.area} />,
                  part: row.money ? partOf(row.money) : null,
                  pays: row.money ? rand(row.money.paysCents) : null,
                  earns: row.money ? rand(row.money.earnsCents) : null,
                  status: row.money ? (
                    <Badge
                      tone={row.money.status === "paid" ? "success" : "danger"}
                      inline
                    >
                      {t(`p5.entrepreneur.clients.status_${row.money.status}`)}
                    </Badge>
                  ) : null,
                },
              }))}
            />
            <Pager page={vm.clients.page} onPage={onClientsPage} />
          </Card>
        </div>
        <div style={RIGHT}>
          <Card
            title={t("p5.entrepreneur.agreement.title")}
            action={
              <Badge tone={vm.signedOn === null ? "attention" : "success"}>
                {t(
                  vm.signedOn === null
                    ? "p5.entrepreneur.agreement.notSigned"
                    : "p5.entrepreneur.agreement.signed",
                )}
              </Badge>
            }
          >
            <PairRows
              rows={[
                ...(vm.signedOn === null
                  ? []
                  : [
                      {
                        id: "signedOn",
                        label: t("p5.entrepreneur.agreement.signedOn"),
                        value: day(vm.signedOn),
                      },
                    ]),
                ...(money
                  ? [
                      {
                        id: "commission",
                        label: t("p5.entrepreneur.agreement.commission"),
                        value: t("p5.entrepreneur.agreement.commissionValue", {
                          percent: money.agreement.commissionPercent,
                        }),
                      },
                      {
                        id: "upgrades",
                        label: t("p5.entrepreneur.agreement.upgrades"),
                        value: t("p5.entrepreneur.agreement.upgradesValue"),
                      },
                      {
                        id: "support",
                        label: t("p5.entrepreneur.agreement.support"),
                        value: t("p5.entrepreneur.agreement.supportValue", {
                          amount: rand(money.agreement.supportPerClientCents),
                        }),
                      },
                      {
                        id: "paidWhile",
                        label: t("p5.entrepreneur.agreement.paidWhile"),
                        value: t("p5.entrepreneur.agreement.paidWhileValue"),
                      },
                    ]
                  : []),
              ]}
            />
            <Button
              size="admin-34"
              variant="secondary"
              onClick={() => onViewAgreement?.()}
            >
              {t("p5.entrepreneur.agreement.view")}
            </Button>
          </Card>
          {money ? (
            <Card title={t("p5.entrepreneur.payouts.title")}>
              <PairRows
                rows={money.payouts.map((payout) => ({
                  id: payout.month,
                  label: (
                    <>
                      {monthName(payout.month)}{" "}
                      <Badge
                        tone={payout.state === "due" ? "neutral" : "success"}
                        inline
                      >
                        {payout.state === "due" && payout.dueDate
                          ? t("p5.entrepreneur.payouts.due", {
                              day: day(payout.dueDate, "short"),
                            })
                          : t("p5.entrepreneur.payouts.paid")}
                      </Badge>
                    </>
                  ),
                  value: rand(payout.cents),
                }))}
              />
            </Card>
          ) : null}
          <Card title={t("p5.entrepreneur.contact.title")}>
            <PairRows
              rows={[
                {
                  id: "whatsapp",
                  label: t("p5.entrepreneur.contact.whatsapp"),
                  value: person.phone,
                },
                {
                  id: "area",
                  label: t("p5.entrepreneur.contact.area"),
                  value: person.area,
                },
                {
                  id: "bank",
                  label: t("p5.entrepreneur.contact.bank"),
                  value: t(
                    person.bankOnFile
                      ? "p5.entrepreneur.contact.bankOnFile"
                      : "p5.entrepreneur.contact.bankMissing",
                  ),
                },
              ]}
            />
          </Card>
        </div>
      </div>
      <Modal
        open={asking}
        onClose={() => {
          if (!pause.pending) setAsking(false);
        }}
        title={t("p5.entrepreneur.pauseAsk.title", { name: person.name })}
        footer={
          <>
            <Button
              size="admin-34"
              variant="secondary"
              onClick={() => setAsking(false)}
            >
              {t("p5.entrepreneur.pauseAsk.cancel")}
            </Button>
            <Button
              size="admin-40"
              loading={pause.pending}
              onClick={() => pause.run()}
            >
              {t("p5.entrepreneur.pauseAsk.confirm")}
            </Button>
          </>
        }
      >
        <p style={BODY}>
          {t("p5.entrepreneur.pauseAsk.body", { name: person.name })}
        </p>
        {pause.failed ? (
          <Notice surface="admin" tone="danger">
            {t("p5.entrepreneur.pauseAsk.failed")}
          </Notice>
        ) : null}
      </Modal>
    </AdminShell>
  );
}
