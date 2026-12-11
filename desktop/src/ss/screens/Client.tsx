import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Badge,
  type BadgeTone,
  Button,
  Card,
  type Fact,
  FactRows,
  isPlainLeftClick,
  PageTitle,
  StatTile,
  Table,
  TextLink,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import type {
  ClientPostStatus,
  ClientRequestState,
  ClientVm,
} from "./Client.vm.ts";
import { broughtInLabel, formatRand } from "./keeping.ts";
import { PaymentBadge, TileRow } from "./KeepingParts.tsx";

// admin/Client: one paying client. The header with Message and Open their portal, four figures, then two columns: the website,
// the posts and requests of the week on the left, the contact, plan and history on the right. Cards that have nothing to show
// (no own address, no posts because the client does not have We post for you) are not drawn.

export type ClientScreenProps = {
  vm: ClientVm;
  /** The Clients link above the name was pressed. */
  onBack?: () => void;
  /** Message was pressed. */
  onMessage?: () => void;
  /** Open their portal was pressed. */
  onOpenPortal?: () => void;
  /** Open website was pressed. */
  onOpenWebsite?: () => void;
};

const BACK: CSSProperties = {
  padding: "6px 4px",
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const HEAD: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
  // The board draws the header 12 closer to the link than the page gap.
  marginTop: -12,
};
const WHO: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-6)",
};
const NAME_ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "var(--ss-space-10)",
};
const SUMMARY: CSSProperties = {
  fontSize: "var(--ss-type-admin-body-size)",
  color: "var(--ss-color-muted)",
};
const ACTIONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-10)",
};
const COLUMNS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const MAIN_COLUMN: CSSProperties = {
  flex: "2 1 520px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const SIDE_COLUMN: CSSProperties = {
  flex: "1 1 300px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const NAME: CSSProperties = {
  display: "block",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const DETAIL: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};
const HISTORY_ROW: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-12)",
  padding: "10px 0",
  borderBottom: "var(--ss-border-hairline)",
};
// The board draws the last line of the history 8 high instead of 10 and with no rule under it.
const HISTORY_LAST: CSSProperties = {
  ...HISTORY_ROW,
  padding: "8px 0",
  borderBottom: 0,
};
const HISTORY_WHEN: CSSProperties = {
  flex: "0 0 64px",
  fontSize: "var(--ss-type-admin-caption-size)",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
  color: "var(--ss-color-muted)",
};
const HISTORY_TEXT: CSSProperties = {
  flex: 1,
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
};
const HISTORY_LIST: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  margin: 0,
  padding: 0,
  listStyle: "none",
};

const POST_TONE: Record<ClientPostStatus, BadgeTone> = {
  posted: "success",
  clientOk: "success",
  waitingOk: "neutral",
};
const REQUEST_TONE: Record<ClientRequestState, BadgeTone> = {
  done: "success",
  usedInPosts: "success",
  successAnswered: "success",
  beingDone: "info",
  needsYou: "danger",
};

/** One client: header, figures, website, posts, requests, contact, plan and history. */
export function ClientScreen({
  vm,
  onBack,
  onMessage,
  onOpenPortal,
  onOpenWebsite,
}: ClientScreenProps) {
  const { tiles, website, contact, plan } = vm;
  const websiteFacts: Fact[] = [
    {
      id: "liveAt",
      label: t("admin.client.website.liveAt"),
      value: website.liveAt,
    },
    ...(website.ownAddress === null
      ? []
      : [
          {
            id: "ownAddress",
            label: t("admin.client.website.ownAddress"),
            value: website.ownAddress,
          },
        ]),
    ...(website.lastChange === null
      ? []
      : [
          {
            id: "lastChange",
            label: t("admin.client.website.lastChange"),
            value: website.lastChange,
          },
        ]),
  ];
  const contactFacts: Fact[] = [
    {
      id: "owner",
      label: t("admin.client.contact.owner"),
      value: contact.owner,
    },
    {
      id: "whatsapp",
      label: t("admin.client.contact.whatsapp"),
      value: contact.whatsapp,
    },
    {
      id: "broughtIn",
      label: t("admin.client.contact.broughtIn"),
      value: broughtInLabel(contact.broughtIn),
    },
    {
      id: "joinedOn",
      label: t("admin.client.contact.joinedOn"),
      value:
        contact.joinedCents === null
          ? ""
          : t("admin.client.contact.perMonth", {
              amount: formatRand(contact.joinedCents),
            }),
    },
    ...(contact.earns === null
      ? []
      : [
          {
            id: "earns",
            label: t("admin.client.contact.earns"),
            value:
              contact.earns.cents === null
                ? ""
                : t("admin.client.contact.earnsValue", {
                    amount: formatRand(contact.earns.cents),
                    percent: contact.earns.percent,
                  }),
          },
        ]),
    {
      id: "lookedAfterBy",
      label: t("admin.client.contact.lookedAfterBy"),
      value: contact.lookedAfterBy,
    },
  ];
  const planFacts: Fact[] = [
    ...plan.lines.map((line) => ({
      id: line.id,
      label: line.label,
      value: formatRand(line.cents),
    })),
    {
      id: "nextPayment",
      label: t("admin.client.plan.nextPayment"),
      value: plan.nextPayment,
    },
    {
      id: "payingWith",
      label: t("admin.client.plan.payingWith"),
      value: plan.payingWith,
    },
  ];
  return (
    <AdminShell
      nav={<AdminNav active="clients" counts={{ needs: vm.needsCount }} />}
    >
      <div style={BACK}>
        <TextLink
          href="#clients"
          tone="muted"
          inheritText
          onClick={(event) => {
            if (!onBack || !isPlainLeftClick(event)) return;
            event.preventDefault();
            onBack();
          }}
        >
          {t("admin.client.back")}
        </TextLink>
      </div>
      <div style={HEAD}>
        <div style={WHO}>
          <div style={NAME_ROW}>
            <PageTitle surface="admin">{vm.name}</PageTitle>
            <PaymentBadge payment={vm.payment} />
          </div>
          <span style={SUMMARY}>
            {t("admin.client.summary", {
              trade: vm.trade,
              area: vm.area,
              since: vm.since,
            })}
          </span>
        </div>
        <div style={ACTIONS}>
          <Button
            size="admin-34"
            variant="secondary"
            onClick={() => onMessage?.()}
          >
            {t("admin.client.message")}
          </Button>
          <Button size="admin-40" onClick={() => onOpenPortal?.()}>
            {t("admin.client.openPortal")}
          </Button>
        </div>
      </div>
      <TileRow>
        <StatTile
          label={t("admin.client.tiles.pays")}
          value={formatRand(tiles.paysCents)}
        />
        <StatTile
          label={t("admin.client.tiles.paidSoFar")}
          value={formatRand(tiles.paidSoFarCents)}
        />
        <StatTile
          label={t("admin.client.tiles.posts")}
          value={tiles.postsMade}
        />
        <StatTile
          label={t("admin.client.tiles.requests")}
          value={tiles.openRequests}
        />
      </TileRow>
      <div style={COLUMNS}>
        <div style={MAIN_COLUMN}>
          <Card
            title={t("admin.client.website.title")}
            action={
              <Button
                size="admin-34"
                variant="secondary"
                onClick={() => onOpenWebsite?.()}
              >
                {t("admin.client.website.open")}
              </Button>
            }
          >
            <FactRows rows={websiteFacts} />
          </Card>
          {vm.posts === null ? null : (
            <Card
              title={t("admin.client.posts.title")}
              action={
                <Badge tone="info">{t("admin.client.posts.weCreate")}</Badge>
              }
            >
              <Table
                label={t("admin.client.posts.table")}
                columns={[
                  {
                    key: "post",
                    header: t("admin.client.posts.columns.post"),
                    rowHeader: true,
                  },
                  {
                    key: "goesOut",
                    header: t("admin.client.posts.columns.goesOut"),
                  },
                  {
                    key: "status",
                    header: t("admin.client.posts.columns.status"),
                  },
                ]}
                rows={vm.posts.map((post) => ({
                  id: post.id,
                  cells: {
                    post: (
                      <>
                        <span style={NAME}>{post.title}</span>
                        <span style={DETAIL}>{post.detail}</span>
                      </>
                    ),
                    goesOut: post.goesOut,
                    status: (
                      <Badge tone={POST_TONE[post.status]} inline>
                        {t(`admin.client.posts.status.${post.status}`)}
                      </Badge>
                    ),
                  },
                }))}
              />
            </Card>
          )}
          <Card title={t("admin.client.requests.title")}>
            <Table
              label={t("admin.client.requests.table")}
              columns={[
                {
                  key: "asked",
                  header: t("admin.client.requests.columns.asked"),
                },
                {
                  key: "request",
                  header: t("admin.client.requests.columns.request"),
                  rowHeader: true,
                },
                {
                  key: "status",
                  header: t("admin.client.requests.columns.status"),
                },
              ]}
              rows={vm.requests.map((request) => ({
                id: request.id,
                cells: {
                  asked: request.asked,
                  request: request.request,
                  status: (
                    <Badge tone={REQUEST_TONE[request.state]} inline>
                      {t(`admin.client.requests.state.${request.state}`)}
                    </Badge>
                  ),
                },
              }))}
            />
          </Card>
        </div>
        <div style={SIDE_COLUMN}>
          <Card title={t("admin.client.contact.title")}>
            <FactRows rows={contactFacts} />
          </Card>
          <Card title={t("admin.client.plan.title")}>
            <FactRows rows={planFacts} />
          </Card>
          <Card title={t("admin.client.history.title")}>
            <ul style={HISTORY_LIST}>
              {vm.history.map((entry, index) => (
                <li
                  key={entry.id}
                  style={
                    index === vm.history.length - 1 ? HISTORY_LAST : HISTORY_ROW
                  }
                >
                  <span style={HISTORY_WHEN}>{entry.when}</span>
                  <span style={HISTORY_TEXT}>{entry.text}</span>
                </li>
              ))}
            </ul>
          </Card>
        </div>
      </div>
    </AdminShell>
  );
}
