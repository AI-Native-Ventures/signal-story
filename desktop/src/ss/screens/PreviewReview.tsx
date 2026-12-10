import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Badge,
  type BadgeTone,
  Breadcrumb,
  Button,
  Card,
  FilterChip,
  HairlineRow,
  PageTitle,
  Panel,
  StepMarker,
  TextArea,
  ThumbPlaceholder,
} from "@signal-story/ui";
import { type CSSProperties, type ReactNode, useState } from "react";
import { useGuardedAction } from "../shared/useGuardedAction.ts";
import { useSyncedState } from "../shared/useSyncedState.ts";
import type {
  PreviewReviewState,
  PreviewReviewVm,
} from "./PreviewReview.vm.ts";

// admin/PreviewReview: one preview before the owner sees it. Designer's pictures of the site (never the live site, so no
// iframe), the checks it ran, and a note to send back. Library parts and tokens; the rows and grids are layout only.
// Scanned by scripts/ss-screen-rules.mjs.

/** The shortest note Designer can be sent back with. */
export const MIN_NOTE_LENGTH = 3;

export type PreviewReviewScreenProps = {
  vm: PreviewReviewVm;
  /** "Send to the owner" was pressed, with the note as written (trimmed). One press is one send. */
  onSend?: (note: string) => Promise<void> | void;
  /** "Send back to Designer" was pressed, with the note (trimmed, at least 3 characters). One press is one send. */
  onSendBack?: (note: string) => Promise<void> | void;
  /** A page tab was pressed. The parent answers with that page's `shotUrl`. */
  onPage?: (page: string) => void;
  /**
   * The picture was pressed (click, Enter or Space) while the view model has a `previewUrl`: the parent opens that address in
   * the system browser, never in the app (ruling R12). Not called when there is no `previewUrl`.
   */
  onOpenPreview?: (url: string) => void;
};

const HEAD: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-16)",
};
const TITLE: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "var(--ss-space-12)",
};
const ACTIONS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-10)",
};
const COLUMNS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
  alignItems: "flex-start",
};
const MAIN_COLUMN: CSSProperties = {
  flex: "3 1 520px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const SIDE_COLUMN: CSSProperties = {
  flex: "2 1 320px",
  minWidth: 0,
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
};
const TABS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
const PHOTOS: CSSProperties = {
  display: "grid",
  gridTemplateColumns: "repeat(3, minmax(0, 1fr))",
  gap: "var(--ss-space-10)",
};
const POSTS: CSSProperties = {
  display: "grid",
  gridTemplateColumns: "repeat(7, minmax(0, 1fr))",
  gap: "var(--ss-space-8)",
};
const SHOT: CSSProperties = {
  display: "block",
  width: "100%",
  maxWidth: 390,
  margin: "0 auto",
  borderRadius: "var(--ss-radius-10)",
};
const CHECKS: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  margin: 0,
  padding: 0,
  listStyle: "none",
};
const MARKER: CSSProperties = {
  flex: "none",
  display: "flex",
  marginTop: 1,
};
const CHECK_TEXT: CSSProperties = {
  flex: 1,
  fontSize: "var(--ss-type-admin-item-size)",
  fontWeight: "var(--ss-type-admin-item-weight)",
};
const CHECK_NOTE: CSSProperties = {
  display: "block",
  fontSize: "var(--ss-type-helper-size)",
  fontWeight: "var(--ss-type-helper-weight)",
  color: "var(--ss-color-muted)",
};
const FAILED: CSSProperties = {
  fontSize: "var(--ss-type-admin-meta-size)",
  fontWeight: "var(--ss-type-admin-meta-strong-weight)",
  color: "var(--ss-color-danger)",
};

const STATE_LOOK: Record<
  PreviewReviewState,
  { tone: BadgeTone; key: "heldBack" | "ready" | "sent" }
> = {
  "Held back": { tone: "danger", key: "heldBack" },
  Ready: { tone: "success", key: "ready" },
  Sent: { tone: "neutral", key: "sent" },
};

const OPENABLE: CSSProperties = { cursor: "pointer" };

/**
 * The picture of the page. With a preview address it is the way to open the preview in the system browser (the board draws no
 * link, so it carries no visible words: only a name for screen readers). Without one it is a plain picture and inert.
 */
function OpenablePicture({
  url,
  onOpen,
  label,
  children,
}: {
  url: string | null;
  onOpen?: (url: string) => void;
  label: string;
  children: ReactNode;
}) {
  if (url === null) return <>{children}</>;
  return (
    // biome-ignore lint/a11y/useSemanticElements: a button around the picture would restyle it; the role, name and keys are set here
    <div
      role="button"
      tabIndex={0}
      aria-label={label}
      style={OPENABLE}
      onClick={() => onOpen?.(url)}
      onKeyDown={(event) => {
        if (event.target !== event.currentTarget) return;
        if (event.key !== "Enter" && event.key !== " ") return;
        // Space would scroll the page, and a held key would open it again and again.
        event.preventDefault();
        if (!event.repeat) onOpen?.(url);
      }}
    >
      {children}
    </div>
  );
}

/** Check one preview: what Designer built, what it checked, and the two things an admin can do about it. */
export function PreviewReviewScreen({
  vm,
  onSend,
  onSendBack,
  onPage,
  onOpenPreview,
}: PreviewReviewScreenProps) {
  // The note is the admin's to edit; a new draft from the server replaces it, the same draft rebuilt does not.
  const [note, setNote] = useSyncedState(vm.note);
  // The tab that is on follows the view model, but shows at once when pressed (the picture follows when the parent answers).
  const [page, setPage] = useSyncedState(vm.activePage);
  // Once a send has gone through, neither button sends again until the view model moves on (another preview, or a new
  // state). Until then the parent has not caught up (the state is not "Sent" yet), and a second press would send the owner
  // the same preview twice. The key is what the send was about; a send that finishes after the view model moved on is for
  // another key and locks nothing.
  const sendKey = `${vm.business}\n${vm.state}`;
  const [sentFor, setSentFor] = useState<string | null>(null);
  const done = sentFor === sendKey;
  const send = useGuardedAction(
    onSend &&
      (async (text: string) => {
        await onSend(text);
        setSentFor(sendKey);
      }),
    "Send to the owner",
  );
  const sendBack = useGuardedAction(
    onSendBack &&
      (async (text: string) => {
        await onSendBack(text);
        setSentFor(sendKey);
      }),
    "Send back to Designer",
  );

  const trimmed = note.trim();
  const look = STATE_LOOK[vm.state];
  const sent = vm.state === "Sent" || done;
  const busy = send.pending || sendBack.pending;
  const shotName = t("previewReview.shot", { page: vm.activePage });
  const shot = (
    <OpenablePicture
      url={vm.previewUrl}
      onOpen={onOpenPreview}
      label={t("previewReview.openPreview")}
    >
      {vm.shotUrl ? (
        <img
          src={vm.shotUrl}
          alt={t("previewReview.shotAlt", { page: vm.activePage })}
          style={SHOT}
        />
      ) : (
        <ThumbPlaceholder height={180}>{shotName}</ThumbPlaceholder>
      )}
    </OpenablePicture>
  );

  return (
    <AdminShell
      nav={<AdminNav active="previews" counts={{ needs: vm.needsAPerson }} />}
    >
      <Breadcrumb
        items={[{ label: t("previewReview.crumb"), href: "#previews" }]}
      />
      <div style={HEAD}>
        <div style={TITLE}>
          <PageTitle surface="admin">{vm.business}</PageTitle>
          <Badge tone={look.tone}>{t(`previewReview.state.${look.key}`)}</Badge>
        </div>
        <div style={ACTIONS}>
          <Button
            size="admin-34"
            variant="secondary"
            loading={sendBack.pending}
            disabled={sent || busy || trimmed.length < MIN_NOTE_LENGTH}
            onClick={() => sendBack.run(trimmed)}
          >
            {t("previewReview.sendBack")}
          </Button>
          <Button
            size="admin-40"
            loading={send.pending}
            disabled={sent || busy}
            onClick={() => send.run(trimmed)}
          >
            {t("previewReview.send")}
          </Button>
        </div>
      </div>
      {send.failed || sendBack.failed ? (
        <span role="alert" style={FAILED}>
          {t("previewReview.failed")}
        </span>
      ) : null}
      <div style={COLUMNS}>
        <div style={MAIN_COLUMN}>
          <Card
            title={t("previewReview.website")}
            action={
              <div style={TABS}>
                {vm.pages.map((name) => (
                  <FilterChip
                    key={name}
                    label={name}
                    selected={name === page}
                    onChange={() => {
                      setPage(name);
                      onPage?.(name);
                    }}
                  />
                ))}
              </div>
            }
          >
            <Panel surface="admin" tone="outlined" gap={10}>
              {shot}
              <div style={PHOTOS}>
                {vm.photos.map((photo, index) => (
                  // biome-ignore lint/suspicious/noArrayIndexKey: two photos can carry one label; the position is the identity
                  <ThumbPlaceholder key={index} height={110}>
                    {photo.flagged
                      ? t("previewReview.photoFlagged", { label: photo.label })
                      : photo.label}
                  </ThumbPlaceholder>
                ))}
              </div>
            </Panel>
          </Card>
          <Card title={t("previewReview.posts", { count: vm.posts.length })}>
            <div style={POSTS}>
              {vm.posts.map((n) => (
                <ThumbPlaceholder key={n} height={84}>
                  {n}
                </ThumbPlaceholder>
              ))}
            </div>
          </Card>
        </div>
        <div style={SIDE_COLUMN}>
          <Card title={t("previewReview.checks")}>
            <ul style={CHECKS}>
              {vm.checks.map((check) => (
                <HairlineRow
                  key={check.label}
                  as="li"
                  surface="admin"
                  align="start"
                  gap={12}
                >
                  <span style={MARKER}>
                    <StepMarker
                      surface="admin"
                      state={check.state === "flag" ? "alert" : "done"}
                      label={
                        check.state === "flag"
                          ? t("previewReview.flagged")
                          : undefined
                      }
                    />
                  </span>
                  <span style={CHECK_TEXT}>
                    {check.label}
                    {check.note ? (
                      <span style={CHECK_NOTE}>{check.note}</span>
                    ) : null}
                  </span>
                </HairlineRow>
              ))}
            </ul>
          </Card>
          <Card>
            <TextArea
              label={t("previewReview.noteLabel")}
              value={note}
              onChange={setNote}
            />
          </Card>
        </div>
      </div>
    </AdminShell>
  );
}
