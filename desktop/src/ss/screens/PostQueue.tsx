import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Avatar,
  Badge,
  Breadcrumb,
  Button,
  Card,
  DropdownTrigger,
  PageTitle,
  StatTile,
  Table,
  VisuallyHidden,
  navigateClick,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import { GuardedButton } from "./GuardedButton.tsx";
import {
  type PostQueueVm,
  type QueueRowVm,
  dueCount,
  queueAction,
} from "./PostQueue.vm.ts";
import { StatTileRow } from "./StatTileRow.tsx";

// admin/PostQueue: today's posts in time order, with the one thing to do on each. Library parts and tokens only
// (scripts/ss-screen-rules.mjs).

const HEADER: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const ACTIONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-10)",
};
const CLIENT: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-12)",
};

export type PostQueueScreenProps = {
  vm: PostQueueVm;
  /** "Mark all posted": every due row is marked posted. Async: the button shows its ring until it settles. */
  onMarkAllPosted?: () => Promise<void> | void;
  /** "Mark as posted" on a due row (shown when the browser cannot post). */
  onMarkPosted?: (id: string) => Promise<void> | void;
  /** "Post" on a due row (shown when the browser can post): the browser agent puts it up now. */
  onPostNow?: (id: string) => Promise<void> | void;
  /** A plain left click on a posted row's Open. */
  onOpen?: (id: string, event: MouseEvent<HTMLElement>) => void;
  /** The day button was pressed: the parent shows its day picker and updates `vm.dayLabel`. */
  onChooseDay?: () => void;
};

const WHERE_KEY = {
  both: "p4.queue.where.both",
  facebook: "p4.queue.where.facebook",
  instagram: "p4.queue.where.instagram",
} as const;

export function PostQueueScreen({
  vm,
  onMarkAllPosted,
  onMarkPosted,
  onPostNow,
  onOpen,
  onChooseDay,
}: PostQueueScreenProps) {
  const actionCell = (row: QueueRowVm) => {
    const action = queueAction(row, vm.browserPosting);
    if (action === "open") {
      return (
        <Button
          size="admin-34"
          variant="secondary"
          href={`#posts/${row.id}`}
          onClick={navigateClick(row.id, onOpen)}
        >
          {t("p4.queue.open")}
          <VisuallyHidden>{`${row.client}, ${row.post}`}</VisuallyHidden>
        </Button>
      );
    }
    return action === "post" ? (
      <GuardedButton
        label={t("p4.queue.post")}
        forName={`${row.client}, ${row.post}`}
        logLabel="Post"
        failedText={t("p4.queue.postFailed")}
        onRun={() => onPostNow?.(row.id)}
      />
    ) : (
      <GuardedButton
        label={t("p4.queue.markPosted")}
        forName={`${row.client}, ${row.post}`}
        logLabel="Mark as posted"
        failedText={t("p4.queue.markFailed")}
        onRun={() => onMarkPosted?.(row.id)}
      />
    );
  };

  return (
    <AdminShell
      nav={<AdminNav active="posts" counts={{ needs: vm.needsCount }} />}
    >
      <Breadcrumb items={[{ label: t("p4.queue.crumb"), href: "#posts" }]} />
      <div style={HEADER}>
        <PageTitle surface="admin">{t("p4.queue.title")}</PageTitle>
        <div style={ACTIONS}>
          <DropdownTrigger
            label={t("p4.queue.dayLabel", { day: vm.dayLabel })}
            onClick={() => onChooseDay?.()}
          >
            {vm.dayLabel}
          </DropdownTrigger>
          <GuardedButton
            label={t("p4.queue.markAll")}
            logLabel="Mark all posted"
            failedText={t("p4.queue.markAllFailed")}
            disabled={dueCount(vm.rows) === 0}
            onRun={onMarkAllPosted}
          />
        </div>
      </div>
      <StatTileRow>
        <StatTile
          label={t("p4.queue.tiles.toPostToday")}
          value={vm.toPostToday}
        />
        <StatTile label={t("p4.queue.tiles.posted")} value={vm.posted} />
        <StatTile label={t("p4.queue.tiles.late")} value={vm.late} />
        <StatTile
          label={t("p4.queue.tiles.clients")}
          value={vm.clientsWePostFor}
        />
      </StatTileRow>
      <Card>
        <Table
          label={t("p4.queue.tableLabel")}
          columns={[
            { key: "time", header: t("p4.queue.columns.time") },
            { key: "client", header: t("p4.queue.columns.client") },
            { key: "post", header: t("p4.queue.columns.post") },
            { key: "where", header: t("p4.queue.columns.where") },
            { key: "access", header: t("p4.queue.columns.access") },
            {
              key: "state",
              header: t("p4.queue.columns.state"),
              hideHeader: true,
            },
            {
              key: "action",
              header: t("p4.queue.columns.action"),
              hideHeader: true,
              align: "right",
            },
          ]}
          rows={vm.rows.map((row) => ({
            id: row.id,
            cells: {
              time: <b>{row.time}</b>,
              client: (
                <span style={CLIENT}>
                  <Avatar initials={row.initials} size={36} shape="square" />
                  <b>{row.client}</b>
                </span>
              ),
              post: row.post,
              where: t(WHERE_KEY[row.where]),
              access: (
                <Badge tone={row.access.ok ? "success" : "danger"} inline>
                  {row.access.ok
                    ? t("p4.queue.access.ok")
                    : t("p4.queue.access.missing", {
                        page: row.access.missing,
                      })}
                </Badge>
              ),
              state:
                row.state === "posted" ? (
                  <Badge tone="success" inline>
                    {t("p4.queue.state.posted", { time: row.postedAt ?? "" })}
                  </Badge>
                ) : (
                  <Badge tone="attention" inline>
                    {t("p4.queue.state.due")}
                  </Badge>
                ),
              action: actionCell(row),
            },
          }))}
        />
      </Card>
    </AdminShell>
  );
}
