import { t } from "@signal-story/i18n";
import {
  AgentPortrait,
  AgentTarget,
  Badge,
  BrowserBanner,
  BrowserFrame,
  BrowserPage,
  Button,
  Card,
  CardLink,
  PostPreviewCard,
  SettingRow,
  Switch,
  ThumbPlaceholder,
  navigateClick,
  CardHead,
  CheckList,
  Eyebrow,
} from "@signal-story/ui";
import { type CSSProperties, type MouseEvent, useId } from "react";
import { useSyncedState } from "../../screens/useSyncedState.ts";
import { BrowserShell } from "../BrowserShell.tsx";
import type { NowItem, NowVm } from "./NowScreen.vm.ts";

// admin/Browser: what the agents' browser is doing now. Left: what waits for a person, what is working, what is next. Middle:
// the tab the driving agent has stopped in, drawn as a picture of its page. Right: what it asks, the checks behind the ask,
// and its steps. Library parts and tokens only (scripts/ss-screen-rules.mjs).

const COLUMNS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const COLUMN: CSSProperties = {
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const LEFT: CSSProperties = { ...COLUMN, flex: "0 0 250px" };
const MIDDLE: CSSProperties = { ...COLUMN, flex: "3 1 460px" };
const RIGHT: CSSProperties = { ...COLUMN, flex: "1 1 280px" };
const LIST: CSSProperties = {
  margin: 0,
  padding: 0,
  listStyle: "none",
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
// CardLink pads 12 all round; the board pads these cards 12 high and 14 wide.
const ITEM: CSSProperties = {
  display: "flex",
  alignItems: "flex-start",
  gap: "var(--ss-space-10)",
  margin: "0 var(--ss-space-2)",
};
const ITEM_TEXT: CSSProperties = {
  flex: 1,
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-2)",
};
const ITEM_SITE: CSSProperties = {
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
  whiteSpace: "nowrap",
  overflow: "hidden",
  textOverflow: "ellipsis",
};
const ITEM_DOING: CSSProperties = {
  fontSize: "var(--ss-type-admin-caption-lh-size)",
  lineHeight: "var(--ss-type-admin-caption-lh-line-height)",
  color: "var(--ss-color-muted)",
};
const ITEM_BADGE: CSSProperties = {
  display: "flex",
  marginTop: "var(--ss-space-2)",
};
const NEXT: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-6)",
  margin: 0,
  padding: 0,
  listStyle: "none",
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};
const PLANNER_HEAD: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
};
const PLANNER_TITLE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const PLANNER_WEEK: CSSProperties = {
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-muted)",
};
const POSTS: CSSProperties = {
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  gap: "var(--ss-space-10)",
  margin: 0,
  padding: 0,
  listStyle: "none",
};
const TARGET_ROW: CSSProperties = {
  display: "flex",
  justifyContent: "flex-end",
};
// The page's own button is part of the picture: not a control here, only what the agent is about to press.
const PICTURE_BUTTON: CSSProperties = {
  display: "inline-flex",
  alignItems: "center",
  height: "2.5rem",
  padding: "0 22px",
  borderRadius: "var(--ss-radius-10)",
  background: "var(--ss-color-ink)",
  color: "var(--ss-color-surface)",
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const BUTTONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const STEPS: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  margin: 0,
  padding: 0,
  listStyle: "none",
};
const STEP: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-12)",
  padding: "var(--ss-space-10) 0",
  borderBottom: "var(--ss-border-hairline)",
};
// The board's last step is 8 high above and below with no rule under it.
const STEP_LAST: CSSProperties = {
  ...STEP,
  padding: "var(--ss-space-8) 0",
  borderBottom: "none",
};
const STEP_TIME: CSSProperties = {
  flex: "0 0 4rem",
  fontSize: "var(--ss-type-admin-th-size)",
  fontWeight: "var(--ss-type-admin-th-weight)",
  color: "var(--ss-color-muted)",
};
const STEP_TEXT: CSSProperties = {
  flex: 1,
  fontSize: "var(--ss-type-admin-meta-size)",
  lineHeight: "var(--ss-type-card-title-line-height)",
};

export type NowScreenProps = {
  vm: NowVm;
  /** A plain left click on an item in the lists. A Cmd, Ctrl or Shift click opens the link in a new tab. */
  onOpen?: (id: string, event: MouseEvent<HTMLElement>) => void;
  /** Approve the ask (the id of the item the frame shows). */
  onApprove?: (id: string) => void;
  onEdit?: (id: string) => void;
  onSkip?: (id: string) => void;
  /** Take over the tab. */
  onTakeOver?: (id: string) => void;
  onPause?: (id: string) => void;
  /** "Stop asking for this client" was switched; `on` is the value it asks for. The switch moves when the VM changes. */
  onStopAsking?: (id: string, on: boolean) => void;
};

function Item({
  item,
  selected,
  onOpen,
}: {
  item: NowItem;
  selected: boolean;
  onOpen: NowScreenProps["onOpen"];
}) {
  return (
    <li>
      <CardLink
        surface="admin"
        href={`#browser/now/${item.id}`}
        selected={selected}
        onClick={navigateClick(item.id, onOpen)}
      >
        <span style={ITEM}>
          <AgentPortrait agent={item.agent} size={32} />
          <span style={ITEM_TEXT}>
            <span style={ITEM_SITE}>{item.site}</span>
            <span style={ITEM_DOING}>{item.doing}</span>
            <span style={ITEM_BADGE}>
              <Badge
                tone={
                  item.state === "asks_to_schedule" ? "attention" : "neutral"
                }
              >
                {t(`p6.browserNow.state.${item.state}`)}
              </Badge>
            </span>
          </span>
        </span>
      </CardLink>
    </li>
  );
}

export function NowScreen({
  vm,
  onOpen,
  onApprove,
  onEdit,
  onSkip,
  onTakeOver,
  onPause,
  onStopAsking,
}: NowScreenProps) {
  const { driven } = vm;
  const agentName = t(`status.agents.${driven.agent}`);
  const stopId = useId();
  const waitingId = useId();
  const workingId = useId();
  const nextId = useId();
  const id = driven.itemId;
  // The switch moves when it is pressed and follows the view model after: per item, so another item never shows this one's press.
  const [stopAsking, setStopAsking] = useSyncedState(
    { id, on: driven.ask.stopAsking },
    (a, b) => a.id === b.id && a.on === b.on,
  );
  return (
    <BrowserShell needsCount={vm.needsCount} tabs={vm.tabs} active="now">
      <div style={COLUMNS}>
        <div style={LEFT}>
          <Eyebrow as="h2" id={waitingId}>
            {t("p6.browserNow.waiting")}
          </Eyebrow>
          <ul style={LIST} aria-labelledby={waitingId}>
            {vm.waiting.map((item) => (
              <Item
                key={item.id}
                item={item}
                selected={item.id === driven.itemId}
                onOpen={onOpen}
              />
            ))}
          </ul>
          <Eyebrow as="h2" id={workingId}>
            {t("p6.browserNow.working")}
          </Eyebrow>
          <ul style={LIST} aria-labelledby={workingId}>
            {vm.working.map((item) => (
              <Item
                key={item.id}
                item={item}
                selected={item.id === driven.itemId}
                onOpen={onOpen}
              />
            ))}
          </ul>
          <Eyebrow as="h2" id={nextId}>
            {t("p6.browserNow.next")}
          </Eyebrow>
          <ul style={NEXT} aria-labelledby={nextId}>
            {vm.next.map((line) => (
              <li key={line}>{line}</li>
            ))}
          </ul>
        </div>
        <div style={MIDDLE}>
          <BrowserFrame
            url={driven.url}
            banner={
              <BrowserBanner
                tone="attention"
                portrait={
                  <AgentPortrait agent={driven.agent} size={28} decorative />
                }
                actions={
                  <>
                    <Button
                      size="admin-34"
                      variant="secondary"
                      onClick={() => onTakeOver?.(id)}
                    >
                      {t("p6.browserNow.takeOver")}
                    </Button>
                    <Button
                      size="admin-34"
                      variant="secondary"
                      onClick={() => onPause?.(id)}
                    >
                      {t("p6.browserNow.pause")}
                    </Button>
                  </>
                }
              >
                {t("p6.browserNow.drivingStopped", { agent: agentName })}
              </BrowserBanner>
            }
          >
            <BrowserPage>
              <div style={PLANNER_HEAD}>
                <span style={PLANNER_TITLE}>{driven.planner.title}</span>
                <span style={PLANNER_WEEK}>{driven.planner.week}</span>
              </div>
              <ul style={POSTS}>
                {driven.planner.posts.map((post) => (
                  <li key={post.when}>
                    <PostPreviewCard
                      when={post.when}
                      picture={<ThumbPlaceholder height={64} />}
                    >
                      {post.text}
                    </PostPreviewCard>
                  </li>
                ))}
              </ul>
              <div style={TARGET_ROW}>
                <AgentTarget>
                  <span style={PICTURE_BUTTON}>{driven.planner.target}</span>
                </AgentTarget>
              </div>
            </BrowserPage>
          </BrowserFrame>
        </div>
        <div style={RIGHT}>
          <Card>
            <CardHead eyebrow={t("p6.browserNow.asks", { agent: agentName })}>
              {driven.ask.title}
            </CardHead>
            <CheckList
              items={driven.ask.checks.map((check) => ({
                id: check.key,
                label: t(`p6.browserNow.checks.${check.key}`),
                detail: check.detail,
              }))}
            />
            <div style={BUTTONS}>
              <Button size="admin-40" onClick={() => onApprove?.(id)}>
                {t("p6.browserNow.approve")}
              </Button>
              <Button
                size="admin-34"
                variant="secondary"
                onClick={() => onEdit?.(id)}
              >
                {t("p6.browserNow.edit")}
              </Button>
              <Button
                size="admin-34"
                variant="secondary"
                onClick={() => onSkip?.(id)}
              >
                {t("p6.browserNow.skip")}
              </Button>
            </div>
            <div>
              <SettingRow
                labelId={stopId}
                label={t("p6.browserNow.stopAsking")}
              >
                <Switch
                  surface="admin"
                  checked={stopAsking.on}
                  onChange={(on) => {
                    setStopAsking({ id, on });
                    onStopAsking?.(id, on);
                  }}
                  labelledBy={stopId}
                />
              </SettingRow>
            </div>
          </Card>
          <Card title={t("p6.browserNow.steps")}>
            <ol style={STEPS}>
              {driven.steps.map((step, index) => (
                <li
                  key={`${step.time}-${step.text}`}
                  style={index === driven.steps.length - 1 ? STEP_LAST : STEP}
                >
                  <span style={STEP_TIME}>{step.time}</span>
                  <span style={STEP_TEXT}>{step.text}</span>
                </li>
              ))}
            </ol>
          </Card>
        </div>
      </div>
    </BrowserShell>
  );
}
