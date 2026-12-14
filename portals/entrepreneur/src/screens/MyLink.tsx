import { t } from "@signal-story/i18n";
import {
  Badge,
  Button,
  isPlainLeftClick,
  Panel,
  PhoneShell,
  StickyFooter,
  type BadgeTone,
} from "@signal-story/ui";
import {
  type CSSProperties,
  type MouseEvent,
  useEffect,
  useRef,
  useState,
} from "react";
import {
  COPIED_MS,
  type BroughtInRow,
  type MyLinkVm,
  linkUrl,
  whatsappShareUrl,
} from "./MyLink.vm.ts";
import { TEAM_PATHS, TeamTopBar, type TeamNavigate } from "./TeamFrame.tsx";
import { SectionLabel, TeamRow, TitleBlock } from "./TeamParts.tsx";
import { formatDay, formatMonth } from "./formatDay.ts";

const COLUMN: CSSProperties = { display: "flex", flexDirection: "column" };
const LINK_TEXT: CSSProperties = {
  fontSize: "var(--ss-type-h2-admin-size)",
  lineHeight: "normal",
  fontWeight: "var(--ss-type-h2-admin-weight)",
};
const BADGE_LINE: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-size)",
  fontWeight: "var(--ss-type-phone-strong-weight)",
};
const SHARE_LABEL: CSSProperties = {
  display: "block",
  minWidth: 0,
  padding: "0 var(--ss-space-6)",
  textAlign: "center",
  whiteSpace: "normal",
};
const ACTIONS: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-8)",
  marginTop: "var(--ss-space-4)",
};
const HALF: CSSProperties = { flex: 1, minWidth: 0, display: "flex" };

const TONE: Record<BroughtInRow["stage"], BadgeTone> = {
  paying: "success",
  preview: "attention",
  offer: "neutral",
};

/** The grey line under a business she brought in: since when it pays, or when its preview or offer went out. */
export function stageCaption(row: BroughtInRow): string {
  return row.stage === "paying"
    ? t("entrepreneur.my-link.since", { month: formatMonth(row.on) })
    : t(`entrepreneur.my-link.sent.${row.stage}`, { day: formatDay(row.on) });
}

export type MyLinkScreenProps = {
  vm: MyLinkVm;
  /** Copies the text. Defaults to the browser's clipboard. "Copied" shows only once it succeeds. */
  copy?: (text: string) => void | Promise<void>;
  /** How long "Copied" stays before the button goes back to Copy: COPIED_MS (2 seconds) in the app. Tests pass a short value. */
  copiedMs?: number;
  /** The WhatsApp share was tapped. When given, the page stays and the wiring opens the address (a new tab). */
  onShare?: (url: string) => void;
  onNavigate?: TeamNavigate;
};

/** entrepreneur/MyLink: her link, Copy and Share on WhatsApp, the businesses brought in, add one herself. */
export function MyLinkScreen({
  vm,
  copy,
  copiedMs = COPIED_MS,
  onShare,
  onNavigate,
}: MyLinkScreenProps) {
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const url = linkUrl(vm.link);
  const shareUrl = whatsappShareUrl(
    t("entrepreneur.my-link.shareMessage", { link: url }),
  );
  const go = (path: string) => (event: MouseEvent<HTMLElement>) =>
    onNavigate?.(path, event);

  const doCopy = () => {
    const write =
      copy ?? ((text: string) => navigator.clipboard.writeText(text));
    void Promise.resolve()
      .then(() => write(url))
      .then(() => {
        setCopied(true);
        clearTimeout(timer.current);
        timer.current = setTimeout(() => setCopied(false), copiedMs);
      })
      .catch(() => setCopied(false));
  };

  return (
    <PhoneShell
      topBar={
        <TeamTopBar
          frame={vm.frame}
          backHref={TEAM_PATHS.clients}
          onNavigate={onNavigate}
        />
      }
      footer={
        <StickyFooter>
          <Button
            size="phone-44"
            variant="secondary"
            fullWidth
            href={`${TEAM_PATHS.link}/add`}
            onClick={go(`${TEAM_PATHS.link}/add`)}
          >
            {t("entrepreneur.my-link.add")}
          </Button>
        </StickyFooter>
      }
    >
      <TitleBlock
        title={t("entrepreneur.my-link.title")}
        lede={t("entrepreneur.my-link.lede", { percent: vm.percent })}
        large
      />
      <Panel surface="phone" gap={8}>
        <SectionLabel>{t("entrepreneur.my-link.yourLink")}</SectionLabel>
        <span style={LINK_TEXT}>{vm.link}</span>
        <div style={ACTIONS}>
          <div style={HALF}>
            <Button
              size="phone-56"
              variant="secondary"
              icon="copy"
              fullWidth
              onClick={doCopy}
            >
              {copied
                ? t("entrepreneur.my-link.copied")
                : t("entrepreneur.my-link.copy")}
            </Button>
          </div>
          <div style={HALF}>
            <Button
              size="phone-56"
              variant="primary"
              fullWidth
              href={shareUrl}
              onClick={(event) => {
                if (onShare !== undefined && isPlainLeftClick(event)) {
                  event.preventDefault();
                  onShare(shareUrl);
                }
              }}
            >
              {/* The board's label is two lines in half the width, centred with a little room at each side. */}
              <span style={SHARE_LABEL}>{t("entrepreneur.my-link.share")}</span>
            </Button>
          </div>
        </div>
      </Panel>
      {vm.businesses.length === 0 ? null : (
        <div style={{ ...COLUMN, gap: "var(--ss-space-4)" }}>
          <SectionLabel>{t("entrepreneur.my-link.broughtIn")}</SectionLabel>
          <div style={COLUMN}>
            {vm.businesses.map((row, index) => (
              <TeamRow
                key={row.id}
                title={row.name}
                caption={stageCaption(row)}
                trailing={
                  // The badge is part of a 16 bold line, as the board draws it.
                  <span style={BADGE_LINE}>
                    <Badge tone={TONE[row.stage]} inline>
                      {t(`entrepreneur.my-link.stage.${row.stage}`)}
                    </Badge>
                  </span>
                }
                ruled={index < vm.businesses.length - 1}
              />
            ))}
          </div>
        </div>
      )}
    </PhoneShell>
  );
}
