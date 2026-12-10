import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  AgentPortrait,
  Badge,
  type BadgeTone,
  Button,
  Card,
  FilterChip,
  HairlineRow,
  PageTitle,
  Table,
  isPlainLeftClick,
} from "@signal-story/ui";
import type { CSSProperties, ReactNode } from "react";
import type {
  Cursor,
  ThreadRow,
  ThreadsTab,
  ThreadsVm,
} from "./ThreadsScreen.vm.ts";

// admin/Threads: every thread that waits for you, in one table. Library parts for everything drawn: the title, the filter
// pills, the card and table, the chips and Open buttons, and the rows of the side card. The two arrangements the board
// draws that the library has no part for are the title row and the agent beside a name.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow.

export type ThreadsScreenProps = {
  vm: ThreadsVm;
  /** A tab was picked. The screen does not fetch: the parent loads the rows and hands back a new VM with that `tab`. */
  onTab?: (tab: ThreadsTab) => void;
  /**
   * A plain click on a row's Open link (`ThreadRow.id`). The link has an address (`#thread/<id>`), so a Cmd or Ctrl click
   * opens it in a new tab and never reaches this.
   */
  onOpen?: (id: string) => void;
  /** "Show more" (drawn only when the VM has a `next` cursor). */
  onMore?: (cursor: Cursor) => void;
};

const TITLE_ROW: CSSProperties = {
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
const FROM: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-8)",
};
const HASH: CSSProperties = { color: "var(--ss-color-muted)" };
const KEY: CSSProperties = { color: "var(--ss-color-muted)" };
const VALUE: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
  textAlign: "right",
};
// Words for screen readers only, in the box the copy check treats as hidden: 1px, clipped to nothing, out of the flow.
const HIDDEN: CSSProperties = {
  position: "absolute",
  width: 1,
  height: 1,
  margin: -1,
  padding: 0,
  overflow: "hidden",
  clipPath: "inset(50%)",
  whiteSpace: "nowrap",
  border: 0,
};

/** The part of a control's name the eye does not need ("Open" is drawn, "Open Zodwa Hair Studio preview" is read). */
function Hidden({ children }: { children: ReactNode }) {
  return <span style={HIDDEN}>{children}</span>;
}

const MORE: CSSProperties = { display: "flex", justifyContent: "center" };
const LIST: CSSProperties = { display: "flex", flexDirection: "column" };

const TAB_ORDER: readonly ThreadsTab[] = ["waiting", "following", "done"];

function chip(row: ThreadRow): { tone: BadgeTone; label: string } | null {
  if (row.action === "approve") {
    return {
      tone: "danger",
      label: row.lookFirst
        ? t("p6.threads.chip.approveOrLook")
        : t("p6.threads.chip.approve"),
    };
  }
  if (row.action === "call") {
    return { tone: "attention", label: t("p6.threads.chip.call") };
  }
  return null;
}

export function ThreadsScreen({
  vm,
  onTab,
  onOpen,
  onMore,
}: ThreadsScreenProps) {
  const count: Record<ThreadsTab, number> = {
    waiting: vm.counts.waiting,
    following: vm.counts.following,
    done: vm.counts.doneToday,
  };
  const label: Record<ThreadsTab, string> = {
    waiting: t("p6.threads.tabs.waiting"),
    following: t("p6.threads.tabs.following"),
    done: t("p6.threads.tabs.doneToday"),
  };
  return (
    <AdminShell
      nav={<AdminNav active="channels" counts={{ needs: vm.needsCount }} />}
    >
      <div style={TITLE_ROW}>
        <PageTitle surface="admin">{t("p6.threads.title")}</PageTitle>
        <div style={ACTIONS}>
          <Button size="admin-34" variant="secondary" href="#channels">
            {t("p6.threads.back")}
          </Button>
        </div>
      </div>
      {/* biome-ignore lint/a11y/useSemanticElements: a row of toggle pills, not a form group; a fieldset brings a border the board does not draw */}
      <div style={TABS} role="group" aria-label={t("p6.threads.tabs.label")}>
        {TAB_ORDER.map((tab) => (
          <FilterChip
            key={tab}
            label={label[tab]}
            count={count[tab]}
            selected={vm.tab === tab}
            onChange={(on) => {
              // Pressing the open tab asks for nothing new.
              if (on) onTab?.(tab);
            }}
          />
        ))}
      </div>
      <Card>
        <Table
          label={t("p6.threads.table")}
          columns={[
            { key: "thread", header: t("p6.threads.columns.thread") },
            { key: "channel", header: t("p6.threads.columns.channel") },
            { key: "sender", header: t("p6.threads.columns.sender") },
            { key: "last", header: t("p6.threads.columns.last") },
            {
              key: "status",
              header: t("p6.threads.columns.status"),
              hideHeader: true,
            },
            {
              key: "open",
              header: t("p6.threads.columns.action"),
              align: "right",
              hideHeader: true,
            },
          ]}
          rows={vm.rows.map((row) => {
            const state = chip(row);
            return {
              id: row.id,
              cells: {
                thread: <b>{row.title}</b>,
                channel: (
                  <>
                    <span style={HASH}>#</span> {row.channelSlug}
                  </>
                ),
                sender: (
                  <span style={FROM}>
                    <AgentPortrait agent={row.from.slug} size={28} decorative />
                    <b>{row.from.name}</b>
                  </span>
                ),
                last: row.lastText,
                status: state ? (
                  <Badge tone={state.tone}>{state.label}</Badge>
                ) : null,
                open: (
                  <Button
                    size="admin-34"
                    variant="secondary"
                    href={`#thread/${row.id}`}
                    onClick={(event) => {
                      if (!isPlainLeftClick(event)) return;
                      event.preventDefault();
                      onOpen?.(row.id);
                    }}
                  >
                    {t("p6.threads.open")} <Hidden>{row.title}</Hidden>
                  </Button>
                ),
              },
            };
          })}
        />
        {vm.next !== undefined ? (
          <div style={MORE}>
            <Button
              size="admin-34"
              variant="secondary"
              onClick={() => onMore?.(vm.next as Cursor)}
            >
              {t("p6.threads.more")}{" "}
              <Hidden>{t("p6.threads.moreHidden")}</Hidden>
            </Button>
          </div>
        ) : null}
      </Card>
      <Card title={t("p6.threads.panel.title")}>
        <div style={LIST}>
          {(["needs", "browser", "approve"] as const).map((id, index, all) => (
            <HairlineRow
              key={id}
              surface="admin"
              ruled={index < all.length - 1}
            >
              <span style={KEY}>{t(`p6.threads.panel.${id}.key`)}</span>
              <span style={VALUE}>{t(`p6.threads.panel.${id}.value`)}</span>
            </HairlineRow>
          ))}
        </div>
      </Card>
    </AdminShell>
  );
}
