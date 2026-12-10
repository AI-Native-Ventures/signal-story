import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Badge,
  CardLink,
  EmptyState,
  FilterChip,
  isPlainLeftClick,
  PageTitle,
} from "@signal-story/ui";
import { type CSSProperties, useState } from "react";
import { useGuardedAction } from "../shared/useGuardedAction.ts";
import { useSyncedState } from "../shared/useSyncedState.ts";
import { NeedsChatPanel } from "./NeedsChatPanel.tsx";
import type {
  NeedsQuery,
  NeedsRowVm,
  NeedsTab,
  NeedsVm,
  NeedsWho,
} from "./Needs.vm.ts";

// admin/Needs: everything waiting for a person, in one list with the open item beside it. This screen is the whole board, so
// later phases only register kinds on the server (a row carries its own label and colour); they never edit this file.
// Library parts and tokens; the rows and wraps are layout only. Scanned by scripts/ss-screen-rules.mjs.

export type NeedsScreenProps = {
  vm: NeedsVm;
  /** A tab or a filter was pressed: the server answers with the rows for it. Not called for the one that is already on. */
  onQuery?: (query: NeedsQuery) => void;
  /** A row was opened (click, or Enter on the focused row): the server answers with its detail. */
  onSelect?: (id: string) => void;
  /**
   * "Send reply" was pressed, with the text (trimmed). The row leaves the list at once; if this rejects it comes back with
   * the draft in the box and a notice. One reply is sent at a time.
   */
  onReply?: (id: string, text: string) => Promise<void> | void;
  /** "Done" was pressed. The row leaves the list at once and comes back if this rejects. */
  onDone?: (id: string) => Promise<void> | void;
  /** "Give to an entrepreneur" was pressed (it cannot be until `vm.canGiveToEntrepreneur`). */
  onGiveToEntrepreneur?: (id: string) => Promise<void> | void;
  /** "Call" was pressed instead of answering in the chat. */
  onCallInstead?: (id: string) => void;
  /** "Open the lead" was pressed, with the lead's id. */
  onOpenLead?: (leadId: string) => void;
};

const HEADER: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const FILTER_ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
};
const CHIPS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const BODY: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const LIST: CSSProperties = {
  flex: "1 1 320px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-10)",
};
const PANEL_SLOT: CSSProperties = {
  flex: "2 1 520px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
};
// The board pads a row 12 down and 14 across; the library's card link pads 12 all round, so the text takes the other 2.
const ROW_TEXT: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-6)",
  padding: "0 2px",
};
const ROW_TOP: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-8)",
};
const AGE: CSSProperties = {
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};
const ROW_NAME: CSSProperties = {
  fontSize: "var(--ss-type-admin-emphasis-size)",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const ROW_SUMMARY: CSSProperties = {
  fontSize: "var(--ss-type-admin-meta-size)",
  lineHeight: "var(--ss-type-card-title-line-height)",
  color: "var(--ss-color-muted)",
};
const OWNER: CSSProperties = {
  fontSize: "var(--ss-type-badge-size)",
  fontWeight: "var(--ss-type-badge-weight)",
};
const OWNER_PERSON: CSSProperties = {
  ...OWNER,
  color: "var(--ss-color-person)",
};

const TAB_LABEL: Record<NeedsTab, string> = {
  all: "needs.tab.all",
  chats: "needs.tab.chats",
  domains: "needs.tab.domains",
  previews: "needs.tab.previews",
  queries: "needs.tab.queries",
};
const WHO_LABEL: Record<NeedsWho, string> = {
  everyone: "needs.who.everyone",
  signal_story: "needs.who.signalStory",
  entrepreneurs: "needs.who.entrepreneurs",
};

type Action = "reply" | "done" | "give";

function Row({
  row,
  selected,
  onOpen,
}: {
  row: NeedsRowVm;
  selected: boolean;
  onOpen: () => void;
}) {
  return (
    <CardLink
      surface="admin"
      href={`#needs/${row.id}`}
      selected={selected}
      onClick={(event) => {
        if (!isPlainLeftClick(event)) return;
        event.preventDefault();
        onOpen();
      }}
    >
      <div style={ROW_TEXT}>
        <div style={ROW_TOP}>
          <Badge tone={row.tone}>{row.kindLabel}</Badge>
          <span style={AGE}>{row.age}</span>
        </div>
        <span style={ROW_NAME}>{row.name}</span>
        <span style={ROW_SUMMARY}>{row.summary}</span>
        <span style={row.owner.entrepreneur ? OWNER_PERSON : OWNER}>
          {t("needs.with", { name: row.owner.name })}
        </span>
      </div>
    </CardLink>
  );
}

/** The Needs a person page: tabs and filters, the list, and the open item with its chat. */
export function NeedsScreen({
  vm,
  onQuery,
  onSelect,
  onReply,
  onDone,
  onGiveToEntrepreneur,
  onCallInstead,
  onOpenLead,
}: NeedsScreenProps) {
  // The tab, the filter and the open row follow the view model, but show at once when pressed.
  const [tab, setTab] = useSyncedState(vm.tab);
  const [who, setWho] = useSyncedState(vm.who);
  const [selectedId, setSelectedId] = useSyncedState(vm.selectedId);
  // Rows that left the list before the server said so (a reply or "Done" is on its way). A new list from the server is the
  // truth and clears this, so a row the server still holds is not hidden for good.
  const rowsKey = vm.rows.map((row) => row.id).join("\n");
  const [hidden, setHidden] = useState<readonly string[]>([]);
  const [seenKey, setSeenKey] = useState(rowsKey);
  if (seenKey !== rowsKey) {
    setSeenKey(rowsKey);
    setHidden([]);
  }
  // A reply being written belongs to its row, so it stays when another row is opened or this one is put back.
  const [drafts, setDrafts] = useState<Readonly<Record<string, string>>>({});
  // What the last action was about: its notice shows only on that row's panel.
  const [acted, setActed] = useState<{ id: string; action: Action } | null>(
    null,
  );

  /** Takes a row out of the list, runs the action, and puts the row back if it is refused (the refusal is rethrown). */
  async function leave(id: string, run: () => Promise<void> | void) {
    setHidden((now) => (now.includes(id) ? now : [...now, id]));
    try {
      await run();
    } catch (error) {
      setHidden((now) => now.filter((other) => other !== id));
      throw error;
    }
  }

  const reply = useGuardedAction(
    onReply
      ? async (id: string, text: string) => {
          setActed({ id, action: "reply" });
          await leave(id, () => onReply(id, text));
          setDrafts((now) => {
            const { [id]: _sent, ...rest } = now;
            return rest;
          });
        }
      : undefined,
    "Send reply",
  );
  const done = useGuardedAction(
    onDone
      ? async (id: string) => {
          setActed({ id, action: "done" });
          await leave(id, () => onDone(id));
        }
      : undefined,
    "Done",
  );
  const give = useGuardedAction(
    onGiveToEntrepreneur
      ? async (id: string) => {
          setActed({ id, action: "give" });
          await onGiveToEntrepreneur(id);
        }
      : undefined,
    "Give to an entrepreneur",
  );

  const rows = vm.rows.filter((row) => !hidden.includes(row.id));
  const open = rows.some((row) => row.id === selectedId) ? selectedId : null;
  const detail = vm.detail && vm.detail.id === open ? vm.detail : null;
  const pending: Action | null = reply.pending
    ? "reply"
    : done.pending
      ? "done"
      : give.pending
        ? "give"
        : null;

  const choose = (next: NeedsQuery) => {
    if (next.tab === tab && next.who === who) return;
    setTab(next.tab);
    setWho(next.who);
    onQuery?.(next);
  };

  return (
    <AdminShell
      nav={<AdminNav active="needs" counts={{ needs: vm.needsAPerson }} />}
    >
      <div style={HEADER}>
        <PageTitle surface="admin">{t("needs.title")}</PageTitle>
      </div>
      <div style={FILTER_ROW}>
        <div style={CHIPS}>
          {vm.tabs.map((item) => (
            <FilterChip
              key={item.tab}
              label={t(TAB_LABEL[item.tab])}
              count={item.count}
              selected={item.tab === tab}
              onChange={() => choose({ tab: item.tab, who })}
            />
          ))}
        </div>
        <div style={CHIPS}>
          {vm.filters.map((item) => (
            <FilterChip
              key={item.who}
              label={t(WHO_LABEL[item.who])}
              count={item.count}
              selected={item.who === who}
              onChange={() => choose({ tab, who: item.who })}
            />
          ))}
        </div>
      </div>
      {rows.length === 0 ? (
        <EmptyState icon="check" title={t("needs.empty")} />
      ) : (
        <div style={BODY}>
          <div style={LIST}>
            {rows.map((row) => (
              <Row
                key={row.id}
                row={row}
                selected={row.id === open}
                onOpen={() => {
                  setSelectedId(row.id);
                  onSelect?.(row.id);
                }}
              />
            ))}
          </div>
          {detail ? (
            <div style={PANEL_SLOT}>
              <NeedsChatPanel
                detail={detail}
                reply={drafts[detail.id] ?? ""}
                onReplyChange={(text) =>
                  setDrafts((now) => ({ ...now, [detail.id]: text }))
                }
                canGiveToEntrepreneur={vm.canGiveToEntrepreneur !== false}
                pending={acted?.id === detail.id ? pending : null}
                failed={
                  acted?.id === detail.id &&
                  (acted.action === "reply"
                    ? reply.failed
                    : acted.action === "done"
                      ? done.failed
                      : give.failed)
                }
                onSendReply={() => {
                  const text = (drafts[detail.id] ?? "").trim();
                  if (text !== "") reply.run(detail.id, text);
                }}
                onDone={() => done.run(detail.id)}
                onGiveToEntrepreneur={() => give.run(detail.id)}
                onCall={onCallInstead && (() => onCallInstead(detail.id))}
                onOpenLead={onOpenLead && (() => onOpenLead(detail.leadId))}
              />
            </div>
          ) : null}
        </div>
      )}
    </AdminShell>
  );
}
