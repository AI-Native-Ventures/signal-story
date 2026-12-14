import { t } from "@signal-story/i18n";
import {
  Button,
  Icon,
  Notice,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  TabBar,
  type TabBarLink,
  VisuallyHidden,
} from "@signal-story/ui";
import { type CSSProperties, useState } from "react";
import { formatRand } from "./Home.vm.ts";
import { FootLink, PostList, PostRow, PostsStepper } from "./PostsParts.tsx";
import { copyText, savePicture } from "./postActions.ts";
import type { PostDay, WeekPost, WeekPostsVm } from "./WeekPosts.vm.ts";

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
// Two buttons share the row equally: each sits in a half that fills its button.
const HALF: CSSProperties = { flex: 1, minWidth: 0, display: "flex" };
// The board draws these two with an 18 icon and a 6 gap (the button's own icon slot is 20 and 8).
const LABEL: CSSProperties = { display: "flex", alignItems: "center", gap: 6 };
const BUTTONS: CSSProperties = {
  display: "flex",
  gap: 8,
  marginTop: "auto",
};

export type WeekPostsActions = {
  /** Saves the picture at this address to the phone. Defaults to a download. */
  savePicture?: (url: string) => Promise<void>;
  /** Puts this text on the clipboard. Defaults to `navigator.clipboard.writeText`. */
  copyText?: (text: string) => Promise<void>;
};

type Said = "saved" | "copied" | "saveFailed" | "copyFailed" | null;

/** The day as a word. Literal keys, so the source scan can read each one. */
function dayWord(day: PostDay): string {
  switch (day) {
    case "monday":
      return t("client.week-posts.days.monday");
    case "tuesday":
      return t("client.week-posts.days.tuesday");
    case "wednesday":
      return t("client.week-posts.days.wednesday");
    case "thursday":
      return t("client.week-posts.days.thursday");
    case "friday":
      return t("client.week-posts.days.friday");
    case "saturday":
      return t("client.week-posts.days.saturday");
    case "sunday":
      return t("client.week-posts.days.sunday");
    default:
      throw new Error(`unknown day: ${String(day)}`);
  }
}

/**
 * client/WeekPosts (this week) and client/LastWeek (an older week): the week's posts, each with Save (the picture) and
 * Copy text, and "Too busy? We post for you" under them unless we already post for the owner.
 */
export function WeekPostsScreen({
  vm,
  actions = {},
}: {
  vm: WeekPostsVm;
  actions?: WeekPostsActions;
}) {
  const [said, setSaid] = useState<Said>(null);
  const save = actions.savePicture ?? savePicture;
  const copy = actions.copyText ?? copyText;

  async function onSave(post: WeekPost) {
    setSaid(null);
    try {
      await save(post.imageUrl);
      setSaid("saved");
    } catch {
      setSaid("saveFailed");
    }
  }

  async function onCopy(post: WeekPost) {
    setSaid(null);
    try {
      await copy(post.text);
      setSaid("copied");
    } catch {
      setSaid("copyFailed");
    }
  }

  const tabs: TabBarLink[] = [
    {
      id: "home",
      label: t("client.week-posts.tabs.home"),
      icon: "home",
      href: "/",
    },
    {
      id: "posts",
      label: t("client.week-posts.tabs.posts"),
      icon: "grid",
      href: "/posts",
    },
    {
      id: "photos",
      label: t("client.week-posts.tabs.photos"),
      icon: "camera",
      href: "/photos",
    },
    {
      id: "plan",
      label: t("client.week-posts.tabs.plan"),
      icon: "card",
      href: "/billing",
    },
  ];

  return (
    <PhoneShell
      topBar={<PhoneTopBar meta={vm.business} />}
      tabBar={
        <>
          {vm.wePostCents === null ? null : (
            <FootLink href="/billing">
              {t("client.week-posts.teaser", {
                price: formatRand(vm.wePostCents),
              })}
            </FootLink>
          )}
          <TabBar items={tabs} active="posts" />
        </>
      }
    >
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.week-posts.title")}</PageTitle>
        <p style={SUB}>
          {vm.thisWeek
            ? t("client.week-posts.sub.thisWeek")
            : t("client.week-posts.sub.olderWeek")}
        </p>
      </div>
      {said === "saveFailed" ? (
        <Notice surface="phone" tone="danger">
          {t("client.week-posts.saveFailed")}
        </Notice>
      ) : null}
      {said === "copyFailed" ? (
        <Notice surface="phone" tone="danger">
          {t("client.week-posts.copyFailed")}
        </Notice>
      ) : null}
      <PostsStepper
        title={vm.label}
        hint={t("client.week-posts.stepper.allMonths")}
        hintHref={vm.allMonthsHref}
        older={
          vm.olderHref === null
            ? null
            : {
                href: vm.olderHref,
                label: t("client.week-posts.stepper.older"),
              }
        }
        newer={
          vm.newerHref === null
            ? null
            : {
                href: vm.newerHref,
                label: t("client.week-posts.stepper.newer"),
              }
        }
      />
      <PostList>
        {vm.posts.map((post) => (
          <PostRow
            key={post.id}
            imageUrl={post.imageUrl}
            imageAlt={post.imageAlt}
            when={
              vm.thisWeek
                ? t("client.week-posts.postOn", { day: dayWord(post.day) })
                : dayWord(post.day)
            }
            text={post.text}
          >
            <div style={BUTTONS}>
              <div style={HALF}>
                <Button
                  size="phone-44"
                  variant="secondary"
                  fullWidth
                  onClick={() => void onSave(post)}
                >
                  <span style={LABEL}>
                    <Icon name="download" size={18} />
                    {t("client.week-posts.save")}
                  </span>
                </Button>
              </div>
              <div style={HALF}>
                <Button
                  size="phone-44"
                  variant="secondary"
                  fullWidth
                  onClick={() => void onCopy(post)}
                >
                  <span style={LABEL}>
                    <Icon name="copy" size={18} />
                    {t("client.week-posts.copy")}
                  </span>
                </Button>
              </div>
            </div>
          </PostRow>
        ))}
      </PostList>
      <div role="status">
        {said === "saved" ? (
          <VisuallyHidden>{t("client.week-posts.saved")}</VisuallyHidden>
        ) : null}
        {said === "copied" ? (
          <VisuallyHidden>{t("client.week-posts.copied")}</VisuallyHidden>
        ) : null}
      </div>
    </PhoneShell>
  );
}
