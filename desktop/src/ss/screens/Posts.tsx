import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Badge,
  type BadgeTone,
  Button,
  Card,
  FilterChip,
  PageTitle,
  StatTile,
  Table,
  VisuallyHidden,
  navigateClick,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import { GuardedButton } from "./GuardedButton.tsx";
import { ListPager } from "./ListPager.tsx";
import {
  POSTS_TABS,
  type PostGoesOut,
  type PostPlace,
  type PostRowVm,
  type PostStatus,
  type PostsTab,
  type PostsVm,
  rowAction,
} from "./Posts.vm.ts";
import { StatTileRow } from "./StatTileRow.tsx";

// admin/Posts: the posts Signal Story makes for clients. Four numbers, four tabs, and a table of posts with the one thing to
// do on each. Library parts and tokens only (scripts/ss-screen-rules.mjs).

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
const TABS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const LINE: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};
const BLOCK: CSSProperties = { display: "block" };

const STATUS_TONE: Record<PostStatus, BadgeTone> = {
  due_now: "attention",
  later_today: "neutral",
  client_said_ok: "success",
  waiting_for_ok: "neutral",
  posted: "success",
  clients_post: "neutral",
};

const STATUS_KEY: Record<PostStatus, string> = {
  due_now: "p4.posts.status.dueNow",
  later_today: "p4.posts.status.laterToday",
  client_said_ok: "p4.posts.status.clientSaidOk",
  waiting_for_ok: "p4.posts.status.waitingForOk",
  posted: "p4.posts.status.posted",
  clients_post: "p4.posts.status.clientsPost",
};

const TAB_KEY: Record<PostsTab, string> = {
  to_post: "p4.posts.tabs.toPost",
  waiting_for_ok: "p4.posts.tabs.waitingForOk",
  posted: "p4.posts.tabs.posted",
  clients_post: "p4.posts.tabs.clientsPost",
};

const PLACE_KEY: Record<PostPlace, string> = {
  facebook: "p4.posts.place.facebook",
  instagram: "p4.posts.place.instagram",
};

/** "Today 12:00", "Tomorrow 10:00", "Friday 10:00". */
export function goesOutText({ day, time }: PostGoesOut): string {
  const name =
    day === "today"
      ? t("p4.posts.day.today")
      : day === "tomorrow"
        ? t("p4.posts.day.tomorrow")
        : day.name;
  return t("p4.posts.goesOut", { day: name, time });
}

export type PostsScreenProps = {
  vm: PostsVm;
  /** "Today's posting queue". */
  onOpenQueue?: (event: MouseEvent<HTMLElement>) => void;
  /** "Make next week's posts". Async: the button shows its ring until it settles. */
  onMakeWeek?: () => Promise<void> | void;
  /** "Mark as posted" on a row, with that post's id. */
  onMarkPosted?: (id: string) => Promise<void> | void;
  /** A plain left click on a row's Open. A Cmd, Ctrl or Shift click opens its link in a new tab. */
  onOpen?: (id: string, event: MouseEvent<HTMLElement>) => void;
  /** A tab was chosen; the parent loads that tab and updates `vm.tab`. */
  onTab?: (tab: PostsTab) => void;
  onPrevious?: () => void;
  onNext?: () => void;
};

export function PostsScreen({
  vm,
  onOpenQueue,
  onMakeWeek,
  onMarkPosted,
  onOpen,
  onTab,
  onPrevious,
  onNext,
}: PostsScreenProps) {
  const rowCells = (row: PostRowVm) => ({
    client: <b style={BLOCK}>{row.client}</b>,
    post: (
      <>
        <b style={BLOCK}>{row.title}</b>
        <span style={LINE}>{row.line}</span>
      </>
    ),
    goesOut: goesOutText(row.goesOut),
    where: row.where.map((place) => t(PLACE_KEY[place])).join(", "),
    status: (
      <Badge tone={STATUS_TONE[row.status]} inline>
        {t(STATUS_KEY[row.status])}
      </Badge>
    ),
    action:
      rowAction(row.status) === "mark_posted" ? (
        <GuardedButton
          label={t("p4.posts.markPosted")}
          forName={`${row.client}, ${row.title}`}
          logLabel="Mark as posted"
          failedText={t("p4.posts.markFailed")}
          onRun={() => onMarkPosted?.(row.id)}
        />
      ) : (
        <Button
          size="admin-34"
          variant="secondary"
          href={`#posts/${row.id}`}
          onClick={navigateClick(row.id, onOpen)}
        >
          {t("p4.posts.open")}
          <VisuallyHidden>{`${row.client}, ${row.title}`}</VisuallyHidden>
        </Button>
      ),
  });

  return (
    <AdminShell
      nav={<AdminNav active="posts" counts={{ needs: vm.needsCount }} />}
    >
      <div style={HEADER}>
        <PageTitle surface="admin">{t("p4.posts.title")}</PageTitle>
        <div style={ACTIONS}>
          <Button
            size="admin-34"
            variant="secondary"
            href="#posts/queue"
            onClick={navigateClick("queue", (_id, event) =>
              onOpenQueue?.(event),
            )}
          >
            {t("p4.posts.queue")}
          </Button>
          <GuardedButton
            size="admin-40"
            variant="primary"
            label={t("p4.posts.makeWeek")}
            logLabel="Make next week's posts"
            failedText={t("p4.posts.makeWeekFailed")}
            onRun={onMakeWeek}
          />
        </div>
      </div>
      <StatTileRow>
        <StatTile
          label={t("p4.posts.tiles.madeThisWeek")}
          value={vm.madeThisWeek}
        />
        <StatTile
          label={t("p4.posts.tiles.forUsToPost")}
          value={vm.forUsToPost}
        />
        <StatTile
          label={t("p4.posts.tiles.postedSoFar")}
          value={vm.postedSoFar}
        />
        <StatTile
          label={t("p4.posts.tiles.waitingForOk")}
          value={vm.waitingForOk}
        />
      </StatTileRow>
      {/* biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border, legend placement and min-width the board does not draw */}
      <div role="group" aria-label={t("p4.posts.tabs.label")} style={TABS}>
        {POSTS_TABS.map((tab) => (
          <FilterChip
            key={tab}
            label={t(TAB_KEY[tab])}
            count={vm.tabCounts[tab]}
            selected={vm.tab === tab}
            onChange={() => {
              if (vm.tab !== tab) onTab?.(tab);
            }}
          />
        ))}
      </div>
      <Card>
        <Table
          label={t("p4.posts.tableLabel")}
          columns={[
            {
              key: "client",
              header: t("p4.posts.columns.client"),
              rowHeader: true,
            },
            { key: "post", header: t("p4.posts.columns.post") },
            { key: "goesOut", header: t("p4.posts.columns.goesOut") },
            { key: "where", header: t("p4.posts.columns.where") },
            { key: "status", header: t("p4.posts.columns.status") },
            {
              key: "action",
              header: t("p4.posts.columns.action"),
              hideHeader: true,
              align: "right",
            },
          ]}
          rows={vm.rows.map((row) => ({ id: row.id, cells: rowCells(row) }))}
        />
        <ListPager
          from={vm.range.from}
          to={vm.range.to}
          total={vm.range.total}
          hasPrevious={vm.hasPrevious}
          hasNext={vm.hasNext}
          onPrevious={onPrevious}
          onNext={onNext}
        />
      </Card>
    </AdminShell>
  );
}
