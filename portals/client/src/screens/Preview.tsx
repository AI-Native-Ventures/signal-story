import { t } from "@signal-story/i18n";
import {
  Button,
  Dot,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  Segmented,
  StickyFooter,
} from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import type { PreviewLinks, PreviewVm } from "./Preview.vm.ts";

// Text has no library component yet, so it takes the type tokens: the board's 15 over 22 paragraph is the phone
// body-sm role (the only token with those numbers).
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
// The picture of the website: 380 high, clipped to the rounded frame, the top of the page showing.
const PICTURE_FRAME: CSSProperties = {
  height: 380,
  overflow: "hidden",
  borderRadius: "var(--ss-radius-16)",
  border: "1px solid var(--ss-color-hairline)",
  background: "var(--ss-color-fill)",
};
const PICTURE: CSSProperties = {
  display: "block",
  width: "100%",
  height: "100%",
  objectFit: "cover",
  objectPosition: "top",
};
// The three small links under the main button sit at the two edges and the middle, each as wide as its words.
const LINK_ROW: CSSProperties = {
  display: "flex",
  justifyContent: "space-between",
};
const LINK_SLOT: CSSProperties = { display: "flex", flex: "none" };
const LINK_WITH_DOT: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: 8,
};
const MUTED: CSSProperties = { color: "var(--ss-color-muted)" };

/** What a screen does with a link: the router takes the raw click (and calls preventDefault for a plain left click). */
export type NavigateHandler = (
  href: string,
  event?: MouseEvent<HTMLElement>,
) => void;

export type PreviewScreenProps = {
  vm: PreviewVm;
  /**
   * Called with the address of every link on the screen (the tabs, See the plans, Change something, Talk to us, Not for
   * me) and the click, when there is one. The router calls `preventDefault()` for a plain left click and navigates;
   * without it each one is a plain link. Open my website is not here: it always opens in a new tab.
   */
  onNavigate?: NavigateHandler;
};

const goTo =
  (href: string, onNavigate: NavigateHandler | undefined) =>
  (event: MouseEvent<HTMLElement>) =>
    onNavigate?.(href, event);

/** The tab label with its count: "My 7 posts", "My 1 post" and, while none are made yet, "My posts". */
function postsTab(count: number): string {
  if (count <= 0) return t("client.preview.tabs.postsNone");
  if (count === 1) return t("client.preview.tabs.postsOne", { count });
  return t("client.preview.tabs.posts", { count });
}

/** My website / My 7 posts. Picking the other one goes to it (the two are separate screens). */
export function PreviewTabs({
  active,
  postCount,
  links,
  onNavigate,
}: {
  active: "website" | "posts";
  postCount: number;
  links: PreviewLinks;
  onNavigate?: NavigateHandler;
}) {
  return (
    <Segmented
      surface="phone"
      label={t("client.preview.tabs.label")}
      value={active}
      options={[
        { value: "website", label: t("client.preview.tabs.website") },
        { value: "posts", label: postsTab(postCount) },
      ]}
      onChange={(value) => {
        if (value !== active && (value === "website" || value === "posts")) {
          onNavigate?.(links[value]);
        }
      }}
    />
  );
}

/** The footer of both preview tabs: the way to the plans, then change something, talk to us, not for me. */
export function PreviewFooter({
  fromPrice,
  links,
  onNavigate,
}: {
  fromPrice: string;
  links: PreviewLinks;
  onNavigate?: NavigateHandler;
}) {
  return (
    <StickyFooter>
      <Button
        size="phone-56"
        variant="primary"
        href={links.plans}
        onClick={goTo(links.plans, onNavigate)}
      >
        {t("client.preview.plans", { price: fromPrice })}
      </Button>
      <div style={LINK_ROW}>
        <span style={LINK_SLOT}>
          <Button
            size="phone-text"
            variant="ghost"
            href={links.change}
            onClick={goTo(links.change, onNavigate)}
          >
            {t("client.preview.change")}
          </Button>
        </span>
        <span style={LINK_SLOT}>
          <Button
            size="phone-text"
            variant="ghost"
            href={links.talk}
            onClick={goTo(links.talk, onNavigate)}
          >
            <span style={LINK_WITH_DOT}>
              {t("client.preview.talk")}
              <Dot tone="accent" size={9} />
            </span>
          </Button>
        </span>
        <span style={LINK_SLOT}>
          <Button
            size="phone-text"
            variant="ghost"
            href={links.notForMe}
            onClick={goTo(links.notForMe, onNavigate)}
          >
            <span style={MUTED}>{t("client.preview.notForMe")}</span>
          </Button>
        </span>
      </div>
    </StickyFooter>
  );
}

/** client/Preview: the new website, made for the owner, to open and look at. Nothing to pay yet. */
export function PreviewScreen({ vm, onNavigate }: PreviewScreenProps) {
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
        active="website"
        postCount={vm.postCount}
        links={vm.links}
        onNavigate={onNavigate}
      />
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.preview.title")}</PageTitle>
        <p style={INTRO}>
          {t("client.preview.intro", { name: vm.businessName })}
        </p>
      </div>
      <div style={PICTURE_FRAME}>
        <img
          src={vm.pictureUrl}
          alt={t("client.preview.pictureAlt", { name: vm.businessName })}
          style={PICTURE}
        />
      </div>
      <Button
        size="phone-44"
        variant="secondary"
        fullWidth
        href={vm.siteUrl}
        newTab
      >
        {t("client.preview.open")}
      </Button>
    </PhoneShell>
  );
}
