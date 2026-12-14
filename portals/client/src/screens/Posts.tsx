import { t } from "@signal-story/i18n";
import {
  EmptyState,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  Thumb,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import {
  type NavigateHandler,
  PreviewFooter,
  PreviewTabs,
} from "./Preview.tsx";
import type { PostsVm } from "./Posts.vm.ts";

const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 6,
};
const INTRO: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  color: "var(--ss-color-muted)",
};
// Three pictures across, 8 apart. The list has no bullets and no margin of its own.
const GRID: CSSProperties = {
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  gap: 8,
  margin: 0,
  padding: 0,
  listStyle: "none",
};
const CELL: CSSProperties = { margin: 0, padding: 0, minWidth: 0 };
// The note after the last picture takes the other two columns of the last row.
const NOTE: CSSProperties = {
  gridColumn: "span 2",
  display: "flex",
  flexDirection: "column",
  justifyContent: "center",
  gap: 4,
  padding: 14,
  borderRadius: "var(--ss-radius-16)",
  background: "var(--ss-color-fill)",
};
const NOTE_TITLE: CSSProperties = {
  fontSize: "var(--ss-type-media-title-size)",
  lineHeight: "var(--ss-type-media-title-line-height)",
  fontWeight: "var(--ss-type-media-title-weight)",
};
const NOTE_DETAIL: CSSProperties = {
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  color: "var(--ss-color-muted)",
};

export type PostsScreenProps = {
  vm: PostsVm;
  /** Called with the address of every link on the screen and the click, as on the Preview screen. */
  onNavigate?: NavigateHandler;
};

/** The sentence under the title, with the count of posts in it. */
function lede(count: number, name: string): string {
  if (count <= 0) return t("client.posts.ledeNone", { name });
  if (count === 1) return t("client.posts.ledeOne", { count, name });
  return t("client.posts.lede", { count, name });
}

/** client/Posts (board "Your first week of posts"): the owner's posts as a grid of pictures, free with either plan. */
export function PostsScreen({ vm, onNavigate }: PostsScreenProps) {
  const count = vm.posts.length;
  return (
    <PhoneShell
      topBar={<PhoneTopBar meta={vm.businessName} />}
      footer={
        <PreviewFooter
          fromPrice={vm.fromPrice}
          links={vm.links}
          onNavigate={onNavigate}
        />
      }
    >
      <PreviewTabs
        active="posts"
        postCount={count}
        links={vm.links}
        onNavigate={onNavigate}
      />
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.posts.title")}</PageTitle>
        <p style={INTRO}>{lede(count, vm.businessName)}</p>
      </div>
      {count === 0 ? (
        <EmptyState
          icon="image"
          title={t("client.posts.empty.title")}
          description={t("client.posts.empty.detail")}
        />
      ) : (
        <ul style={GRID} aria-label={t("client.posts.listLabel")}>
          {vm.posts.map((post, index) => (
            <li key={post.id} style={CELL}>
              <Thumb
                size="fluid"
                src={post.pictureUrl}
                alt={t("client.posts.postAlt", {
                  n: index + 1,
                  title: post.title,
                })}
              />
            </li>
          ))}
          <li style={NOTE}>
            <span style={NOTE_TITLE}>{t("client.posts.more.title")}</span>
            <span style={NOTE_DETAIL}>{t("client.posts.more.detail")}</span>
          </li>
        </ul>
      )}
    </PhoneShell>
  );
}
