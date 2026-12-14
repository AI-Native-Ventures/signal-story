import { t } from "@signal-story/i18n";
import {
  Button,
  Icon,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  TabBar,
  type TabBarLink,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import { type ApprovePost, type ApproveVm, fixHref } from "./Approve.vm.ts";
import { FootLink, PostList, PostRow, PostsStepper } from "./PostsParts.tsx";
import type { PostDay } from "./WeekPosts.vm.ts";

const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 6,
};
const SUB: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  color: "var(--ss-color-muted)",
};
// Two buttons share the row: each sits in a half that fills its button. The board's two buttons are not quite equal (111 and 113
// wide at 390): its outlined one has a 2 px border (1.5 rounds to 2) that its filled one has not, and both grow from their own
// content box. The second half starts from that border's 2 px and so lands on the same widths.
const HALF: CSSProperties = { flex: 1, minWidth: 0, display: "flex" };
const HALF_OUTLINED: CSSProperties = { ...HALF, flex: "1 1 2px" };
const BUTTONS: CSSProperties = { display: "flex", gap: 8, marginTop: "auto" };
const ANSWERED: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: 6,
  height: 44,
  fontSize: "var(--ss-type-phone-caption-size)",
  fontWeight: "var(--ss-type-phone-name-weight)",
  color: "var(--ss-color-success)",
};

export type ApproveScreenProps = {
  vm: ApproveVm;
  /** The owner tapped Looks good on this post. */
  onOk?: (postId: string) => void;
  /**
   * The owner tapped Fix this on this post. "Fix this" is a link to the Change screen with the post attached
   * (`/change?post=<id>`); a router passes its own navigation here and prevents the page load.
   */
  onFix?: (postId: string, event: MouseEvent<HTMLElement>) => void;
};

/** The day as a word. Literal keys, so the source scan can read each one. */
function dayWord(day: PostDay): string {
  switch (day) {
    case "monday":
      return t("client.approve.days.monday");
    case "tuesday":
      return t("client.approve.days.tuesday");
    case "wednesday":
      return t("client.approve.days.wednesday");
    case "thursday":
      return t("client.approve.days.thursday");
    case "friday":
      return t("client.approve.days.friday");
    case "saturday":
      return t("client.approve.days.saturday");
    case "sunday":
      return t("client.approve.days.sunday");
    default:
      throw new Error(`unknown day: ${String(day)}`);
  }
}

function Answer({
  post,
  onOk,
  onFix,
}: {
  post: ApprovePost;
  onOk?: ApproveScreenProps["onOk"];
  onFix?: ApproveScreenProps["onFix"];
}) {
  if (post.answer === "ok") {
    return (
      <div style={ANSWERED}>
        <Icon name="check" size={18} strokeWidth={2.5} />
        {t("client.approve.answered")}
      </div>
    );
  }
  return (
    <div style={BUTTONS}>
      <div style={HALF}>
        <Button size="phone-56" fullWidth onClick={() => onOk?.(post.id)}>
          {t("client.approve.ok")}
        </Button>
      </div>
      <div style={HALF_OUTLINED}>
        <Button
          size="phone-56"
          variant="secondary"
          fullWidth
          href={fixHref(post.id)}
          onClick={(event) => onFix?.(post.id, event)}
        >
          {t("client.approve.fix")}
        </Button>
      </div>
    </div>
  );
}

/**
 * client/Approve: this week's posts and what the owner can say to each. Looks good answers it (the row then says so and
 * loses its buttons); Fix this opens the Ask for a change screen with the post attached. Posts the owner says nothing about
 * go out on the day.
 */
export function ApproveScreen({ vm, onOk, onFix }: ApproveScreenProps) {
  const tabs: TabBarLink[] = [
    {
      id: "home",
      label: t("client.approve.tabs.home"),
      icon: "home",
      href: "/",
    },
    {
      id: "posts",
      label: t("client.approve.tabs.posts"),
      icon: "grid",
      href: "/posts",
    },
    {
      id: "photos",
      label: t("client.approve.tabs.photos"),
      icon: "camera",
      href: "/photos",
    },
    {
      id: "plan",
      label: t("client.approve.tabs.plan"),
      icon: "card",
      href: "/billing",
    },
  ];
  return (
    <PhoneShell
      topBar={<PhoneTopBar meta={vm.business} />}
      tabBar={
        <>
          <FootLink href={vm.settingsHref}>
            {t("client.approve.footer")}
          </FootLink>
          <TabBar items={tabs} active="posts" />
        </>
      }
    >
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.approve.title")}</PageTitle>
        <p style={SUB}>{t("client.approve.sub")}</p>
      </div>
      <PostsStepper
        title={vm.label}
        hint={t("client.approve.stepper.allMonths")}
        hintHref={vm.allMonthsHref}
        older={
          vm.olderHref === null
            ? null
            : { href: vm.olderHref, label: t("client.approve.stepper.older") }
        }
        newer={
          vm.newerHref === null
            ? null
            : { href: vm.newerHref, label: t("client.approve.stepper.newer") }
        }
      />
      <PostList>
        {vm.posts.map((post) => (
          <PostRow
            key={post.id}
            imageUrl={post.imageUrl}
            imageAlt={post.imageAlt}
            when={t("client.approve.goesOut", {
              day: dayWord(post.day),
              time: post.time,
            })}
            text={post.text}
          >
            <Answer post={post} onOk={onOk} onFix={onFix} />
          </PostRow>
        ))}
      </PostList>
    </PhoneShell>
  );
}
