import { t } from "@signal-story/i18n";
import {
  type AgentName,
  AgentPortrait,
  Avatar,
  Button,
  Card,
  CheckBadge,
  ChatBubble,
  Checkbox,
  StatTile,
  ThumbPlaceholder,
} from "@signal-story/ui";
import { type CSSProperties, useId, useState } from "react";
import { BrowserShell } from "../BrowserShell.tsx";
import { VisuallyHidden } from "../VisuallyHidden.tsx";
import {
  type AnswerReviewGroupVm,
  type ApprovalCardVm,
  type ApprovalsVm,
  type SchedulePostsGroupVm,
  splitMinutes,
} from "./ApprovalsScreen.vm.ts";

// admin/BrowserApprovals: what the agents wait on you for. Four figures, then the groups: a week of posts per client with
// Look and Approve on each, and a Google review reply with Approve, Edit and "Ask <owner> first". "Approve the 15 posts"
// sends every ticked client's approval at once. Library parts and tokens only (scripts/ss-screen-rules.mjs).

const TILES: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
};
const TILE_SLOT: CSSProperties = {
  flex: "1 1 200px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
};
const WHO: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-8)",
};
const WHO_TEXT: CSSProperties = {
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const CARDS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-12)",
  margin: 0,
  padding: 0,
  listStyle: "none",
};
// A client's box: no library box has the board's 16 padding and 14 radius, so it is drawn here from tokens.
const CARD: CSSProperties = {
  flex: "1 1 300px",
  minWidth: 0,
  boxSizing: "border-box",
  padding: "var(--ss-space-16)",
  borderRadius: "var(--ss-radius-14)",
  border: "var(--ss-border-hairline)",
  background: "var(--ss-color-surface)",
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-12)",
};
const SPACER: CSSProperties = { flex: "1 1 300px" };
const ROW: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-10)",
};
const CLIENT: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-12)",
};
const NAME: CSSProperties = {
  display: "block",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};
const WHERE: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};
const DAYS: CSSProperties = {
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  gap: "var(--ss-space-8)",
  margin: 0,
  padding: 0,
  listStyle: "none",
};
const PASSED: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-6)",
  fontSize: "var(--ss-type-admin-caption-size)",
  fontWeight: "var(--ss-type-admin-chip-weight)",
  color: "var(--ss-color-success)",
};
const BUTTONS: CSSProperties = { display: "flex", gap: "var(--ss-space-8)" };
const REVIEW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const THREAD: CSSProperties = {
  flex: "1 1 320px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const WRAP_BUTTONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};

export type ApprovalsScreenProps = {
  vm: ApprovalsVm;
  /**
   * "Approve the 15 posts": the approval ids of every ticked client, in the order drawn, once. Return a promise to keep the
   * button busy until it settles (a rejected one frees it again); the button stays locked until the ticked clients change,
   * so one click is never sent twice.
   */
  onApproveAll?: (ids: string[]) => Promise<void> | void;
  /** Approve one approval (a client's week of posts, or the review reply). */
  onApprove?: (id: string) => void;
  /** Look at what the agent has made for one client. */
  onLook?: (id: string) => void;
  onEdit?: (id: string) => void;
  onAskFirst?: (id: string) => void;
};

function AgentOn({ agent, site }: { agent: AgentName; site: string }) {
  return (
    <span style={WHO}>
      <AgentPortrait agent={agent} size={28} decorative />
      <span style={WHO_TEXT}>
        {t("p6.browserApprovals.agentOn", {
          agent: t(`status.agents.${agent}`),
          site,
        })}
      </span>
    </span>
  );
}

function oldestText(minutes: number): string {
  const { hours, minutes: rest } = splitMinutes(minutes);
  if (hours === 0)
    return t("p6.browserApprovals.oldest.minutes", { minutes: rest });
  if (rest === 0) return t("p6.browserApprovals.oldest.hours", { hours });
  return t("p6.browserApprovals.oldest.both", { hours, minutes: rest });
}

function ClientCard({
  card,
  ticked,
  onTick,
  onLook,
  onApprove,
}: {
  card: ApprovalCardVm;
  ticked: boolean;
  onTick: (on: boolean) => void;
  onLook: ApprovalsScreenProps["onLook"];
  onApprove: ApprovalsScreenProps["onApprove"];
}) {
  return (
    <li style={CARD}>
      <div style={ROW}>
        <span style={CLIENT}>
          <Avatar initials={card.initials} size={36} shape="square" />
          <span>
            <span style={NAME}>{card.client}</span>
            <span style={WHERE}>{card.where}</span>
          </span>
        </span>
        <Checkbox
          surface="admin"
          checked={ticked}
          onChange={onTick}
          label={t("p6.browserApprovals.include", { client: card.client })}
        />
      </div>
      <ul style={DAYS}>
        {card.days.map((day) => (
          <li key={day}>
            <ThumbPlaceholder height={70}>{day}</ThumbPlaceholder>
          </li>
        ))}
      </ul>
      <div style={ROW}>
        <span style={PASSED}>
          <CheckBadge size={22} decorative />
          {t("p6.browserApprovals.checksPassed", { count: card.checksPassed })}
        </span>
        <span style={BUTTONS}>
          <Button
            size="admin-34"
            variant="secondary"
            onClick={() => onLook?.(card.id)}
          >
            {t("p6.browserApprovals.look")}
            <VisuallyHidden>
              {t("p6.browserApprovals.lookFor", { client: card.client })}
            </VisuallyHidden>
          </Button>
          <Button
            size="admin-34"
            variant="secondary"
            onClick={() => onApprove?.(card.id)}
          >
            {t("p6.browserApprovals.approve")}
            <VisuallyHidden>
              {t("p6.browserApprovals.approveFor", { client: card.client })}
            </VisuallyHidden>
          </Button>
        </span>
      </div>
    </li>
  );
}

function SchedulePosts({
  group,
  unticked,
  onTick,
  onLook,
  onApprove,
}: {
  group: SchedulePostsGroupVm;
  unticked: ReadonlySet<string>;
  onTick: (id: string, on: boolean) => void;
  onLook: ApprovalsScreenProps["onLook"];
  onApprove: ApprovalsScreenProps["onApprove"];
}) {
  return (
    <Card
      title={t("p6.browserApprovals.groups.schedule_posts")}
      action={<AgentOn agent={group.agent} site={group.site} />}
    >
      <ul style={CARDS}>
        {group.cards.map((card) => (
          <ClientCard
            key={card.id}
            card={card}
            ticked={!unticked.has(card.id)}
            onTick={(on) => onTick(card.id, on)}
            onLook={onLook}
            onApprove={onApprove}
          />
        ))}
        <li style={SPACER} aria-hidden="true" />
      </ul>
    </Card>
  );
}

function AnswerReview({
  group,
  onApprove,
  onEdit,
  onAskFirst,
}: {
  group: AnswerReviewGroupVm;
  onApprove: ApprovalsScreenProps["onApprove"];
  onEdit: ApprovalsScreenProps["onEdit"];
  onAskFirst: ApprovalsScreenProps["onAskFirst"];
}) {
  return (
    <Card
      title={t("p6.browserApprovals.groups.answer_review")}
      action={<AgentOn agent={group.agent} site={group.site} />}
    >
      <div style={REVIEW}>
        <div style={THREAD}>
          <ChatBubble
            from="them"
            surface="admin"
            label={t("p6.browserApprovals.reviewBy", {
              reviewer: group.reviewer,
              stars: group.stars,
              client: group.client,
            })}
          >
            {group.review}
          </ChatBubble>
        </div>
        <div style={THREAD}>
          <ChatBubble
            from="me"
            surface="admin"
            label={t("p6.browserApprovals.replyAs", { client: group.client })}
          >
            {group.reply}
          </ChatBubble>
        </div>
      </div>
      <div style={WRAP_BUTTONS}>
        <Button size="admin-40" onClick={() => onApprove?.(group.approvalId)}>
          {t("p6.browserApprovals.approve")}
        </Button>
        <Button
          size="admin-34"
          variant="secondary"
          onClick={() => onEdit?.(group.approvalId)}
        >
          {t("p6.browserApprovals.edit")}
        </Button>
        <Button
          size="admin-34"
          variant="secondary"
          onClick={() => onAskFirst?.(group.approvalId)}
        >
          {t("p6.browserApprovals.askFirst", { owner: group.owner })}
        </Button>
      </div>
    </Card>
  );
}

export function ApprovalsScreen({
  vm,
  onApproveAll,
  onApprove,
  onLook,
  onEdit,
  onAskFirst,
}: ApprovalsScreenProps) {
  const { stats } = vm;
  const tilesId = useId();
  // Clients the person has un-ticked. A client that is no longer on screen leaves no mark behind (read through `cards`).
  const [unticked, setUnticked] = useState<ReadonlySet<string>>(new Set());
  // The ticked set a click has been sent for: the button stays locked until what is ticked changes.
  const [sentFor, setSentFor] = useState<string | undefined>(undefined);

  const cards = vm.groups.flatMap((group) =>
    group.kind === "schedule_posts" ? group.cards : [],
  );
  const ticked = cards.filter((card) => !unticked.has(card.id));
  const ids = ticked.map((card) => card.id);
  const key = ids.join("\u0000");
  const posts = ticked.reduce((sum, card) => sum + card.days.length, 0);
  const locked = sentFor === key;

  function approveAll() {
    if (locked || ids.length === 0) return;
    setSentFor(key);
    const result = onApproveAll?.(ids);
    if (result && typeof result.then === "function") {
      result.then(undefined, () =>
        setSentFor((current) => (current === key ? undefined : current)),
      );
    }
  }

  const each =
    stats.clients > 0 && stats.posts % stats.clients === 0
      ? stats.posts / stats.clients
      : undefined;

  return (
    <BrowserShell
      needsCount={vm.needsCount}
      tabs={vm.tabs}
      active="approvals"
      actions={
        <Button
          size="admin-40"
          disabled={ids.length === 0}
          loading={locked}
          onClick={approveAll}
        >
          {t("p6.browserApprovals.approveAll", { posts })}
        </Button>
      }
    >
      {/* biome-ignore lint/a11y/useSemanticElements: a row of figures, not a form group */}
      <div style={TILES} role="group" aria-labelledby={tilesId}>
        <VisuallyHidden>
          <span id={tilesId}>{t("p6.browserApprovals.figures")}</span>
        </VisuallyHidden>
        <div style={TILE_SLOT}>
          <StatTile
            label={t("p6.browserApprovals.stats.waiting")}
            value={stats.waiting}
          />
        </div>
        <div style={TILE_SLOT}>
          <StatTile
            label={t("p6.browserApprovals.stats.posts")}
            value={stats.posts}
            caption={
              each === undefined
                ? t("p6.browserApprovals.stats.clients", {
                    clients: stats.clients,
                  })
                : t("p6.browserApprovals.stats.clientsEach", {
                    clients: stats.clients,
                    each,
                  })
            }
          />
        </div>
        <div style={TILE_SLOT}>
          <StatTile
            label={t("p6.browserApprovals.stats.oldest")}
            value={oldestText(stats.oldestMinutes)}
          />
        </div>
        <div style={TILE_SLOT}>
          <StatTile
            label={t("p6.browserApprovals.stats.noChange")}
            value={`${stats.approvedNoChangePercent}%`}
            caption={t("p6.browserApprovals.stats.last30")}
          />
        </div>
      </div>
      {vm.groups.map((group) =>
        group.kind === "schedule_posts" ? (
          <SchedulePosts
            key={group.id}
            group={group}
            unticked={unticked}
            onTick={(id, on) =>
              setUnticked((current) => {
                const next = new Set(current);
                if (on) next.delete(id);
                else next.add(id);
                return next;
              })
            }
            onLook={onLook}
            onApprove={onApprove}
          />
        ) : (
          <AnswerReview
            key={group.id}
            group={group}
            onApprove={onApprove}
            onEdit={onEdit}
            onAskFirst={onAskFirst}
          />
        ),
      )}
    </BrowserShell>
  );
}
