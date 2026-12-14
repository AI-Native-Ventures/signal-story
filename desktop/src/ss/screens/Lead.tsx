import { t } from "@signal-story/i18n";
import {
  AdminNav,
  AdminShell,
  Badge,
  Breadcrumb,
  Button,
  Card,
  ChoicePill,
  HairlineRow,
  Modal,
  PageTitle,
  ProgressBar,
  TextArea,
} from "@signal-story/ui";
import {
  type CSSProperties,
  type ReactNode,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";
import type { LeadTimelineEntry, LeadVm } from "./Lead.vm.ts";

// admin/Lead: one lead. Built from the library (shell, nav, cards, badges, buttons, hairline rows, text area, modal) and
// tokens. What stays here is arrangement only: the two columns, the "label and value" rows (the admin boards repeat them
// in every card, there is no library row for them yet), and the timeline rows. Scanned by tools/pixel/ss-screen-rules.mjs.

const MONTHS = [
  "jan",
  "feb",
  "mar",
  "apr",
  "may",
  "jun",
  "jul",
  "aug",
  "sep",
  "oct",
  "nov",
  "dec",
] as const;

/** Every day on this page is a Johannesburg day. */
const ZONE = "Africa/Johannesburg";
const dayFormat = new Intl.DateTimeFormat("en-US", {
  timeZone: ZONE,
  year: "numeric",
  month: "numeric",
  day: "numeric",
});

type Day = { year: number; month: number; day: number };

function dayOf(iso: string): Day {
  const parts = dayFormat.formatToParts(new Date(iso));
  const pick = (type: string) =>
    Number(parts.find((p) => p.type === type)?.value);
  return { year: pick("year"), month: pick("month"), day: pick("day") };
}

const sameDay = (a: Day, b: Day) =>
  a.year === b.year && a.month === b.month && a.day === b.day;

/** "Today", or "6 Dec". */
function dayLabel(iso: string, now: string): string {
  const day = dayOf(iso);
  if (sameDay(day, dayOf(now))) return t("lead.today");
  return `${day.day} ${t(`lead.month.short.${MONTHS[day.month - 1]}`)}`;
}

/** "2 December". */
function longDay(iso: string): string {
  const day = dayOf(iso);
  return `${day.day} ${t(`lead.month.long.${MONTHS[day.month - 1]}`)}`;
}

/** Newest first. Entries at the same instant keep the order they came in. */
function newestFirst(entries: LeadTimelineEntry[]): LeadTimelineEntry[] {
  return entries
    .map((entry, index) => ({ entry, index, at: Date.parse(entry.at) }))
    .sort((a, b) => b.at - a.at || a.index - b.index)
    .map((item) => item.entry);
}

const COLUMN: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-16)",
  minWidth: 0,
};
const ROWS: CSSProperties = { display: "flex", flexDirection: "column" };
const LABEL: CSSProperties = { color: "var(--ss-color-muted)" };
const VALUE: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
  textAlign: "right",
};
const WRAP_ROW: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
};

/** One "label ... value" line of a card. */
function Fact({
  label,
  last = false,
  children,
}: {
  label: string;
  last?: boolean;
  children: ReactNode;
}) {
  return (
    <HairlineRow surface="admin" ruled={!last}>
      <span style={LABEL}>{label}</span>
      <span style={VALUE}>{children}</span>
    </HairlineRow>
  );
}

/** A list of facts: the last one has no rule. */
function Facts({ rows }: { rows: [string, ReactNode][] }) {
  return (
    <div style={ROWS}>
      {rows.map(([label, value], i) => (
        <Fact key={label} label={label} last={i === rows.length - 1}>
          {value}
        </Fact>
      ))}
    </div>
  );
}

const SCORE: CSSProperties = {
  width: 28,
  fontSize: "var(--ss-type-phone-tile-label-size)",
  fontWeight: "var(--ss-type-phone-tile-label-weight)",
};
const FIT_LABEL: CSSProperties = {
  color: "var(--ss-color-muted)",
  fontSize: "var(--ss-type-admin-chip-size)",
  fontWeight: "var(--ss-type-admin-chip-weight)",
};
const WHEN: CSSProperties = {
  flex: "0 0 76px",
  color: "var(--ss-color-muted)",
  fontSize: "var(--ss-type-admin-th-size)",
  fontWeight: "var(--ss-type-admin-th-weight)",
};
const WHAT: CSSProperties = {
  flex: 1,
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
};
const LIST: CSSProperties = { margin: 0, padding: 0, listStyle: "none" };
const BODY: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
};

function Timeline({
  entries,
  now,
}: {
  entries: LeadTimelineEntry[];
  now: string;
}) {
  const ordered = useMemo(() => newestFirst(entries), [entries]);
  return (
    <ul
      style={{ ...ROWS, ...LIST }}
      aria-label={t("lead.conversation.timeline")}
    >
      {ordered.map((entry, i) => {
        const last = i === ordered.length - 1;
        // The board draws the last line 8 above and below with no rule, the others 10 with a rule.
        return (
          <li
            // Index too: two equal entries (a replayed event) must both show; the list is never edited in place.
            // biome-ignore lint/suspicious/noArrayIndexKey: see above
            key={`${i}:${entry.at}:${entry.text}`}
            style={{
              display: "flex",
              gap: "var(--ss-space-12)",
              padding: `var(--ss-space-${last ? 8 : 10}) 0`,
              borderBottom: last ? undefined : "var(--ss-border-hairline)",
            }}
          >
            <span style={WHEN}>{dayLabel(entry.at, now)}</span>
            <span style={WHAT}>{entry.text}</span>
          </li>
        );
      })}
    </ul>
  );
}

function LostConfirm({
  name,
  reasons,
  open,
  onClose,
  onConfirm,
}: {
  name: string;
  reasons: string[];
  open: boolean;
  onClose: () => void;
  onConfirm: (reason: string) => void | Promise<void>;
}) {
  const [picked, setReason] = useState<string | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const sendingRef = useRef(false);
  // The pick only counts while that reason is still on offer: a changed list never confirms a reason nobody can see.
  const reason = picked !== null && reasons.includes(picked) ? picked : null;
  const close = () => {
    setReason(null);
    setFailed(null);
    onClose();
  };
  // The confirm stays open until the answer: a refusal keeps the pick and shows its reason, so pressing again retries.
  const confirm = async () => {
    if (reason === null || sendingRef.current) return;
    sendingRef.current = true;
    setSending(true);
    setFailed(null);
    try {
      await onConfirm(reason);
      close();
    } catch (error) {
      setFailed(error instanceof Error ? error.message : String(error));
    } finally {
      sendingRef.current = false;
      setSending(false);
    }
  };
  return (
    <Modal
      open={open}
      onClose={close}
      eyebrow={t("lead.lost.eyebrow")}
      title={t("lead.lost.title", { name })}
      footer={
        <>
          <Button size="admin-34" variant="secondary" onClick={close}>
            {t("lead.lost.cancel")}
          </Button>
          <Button
            size="admin-40"
            disabled={reason === null}
            loading={sending}
            onClick={() => void confirm()}
          >
            {t("lead.lost.confirm")}
          </Button>
        </>
      }
    >
      <p style={BODY}>{t("lead.lost.body")}</p>
      {failed !== null ? (
        <p role="alert" style={BODY}>
          {failed}
        </p>
      ) : null}
      <fieldset
        aria-label={t("lead.lost.reasons")}
        style={{
          ...WRAP_ROW,
          gap: "var(--ss-space-8)",
          border: "none",
          margin: 0,
          padding: 0,
          minWidth: 0,
        }}
      >
        {reasons.map((r) => (
          <ChoicePill
            key={r}
            surface="admin"
            selected={reason === r}
            onChange={() => {
              setReason(r);
              setFailed(null);
            }}
          >
            {r}
          </ChoicePill>
        ))}
      </fieldset>
    </Modal>
  );
}

export type LeadScreenProps = {
  vm: LeadVm;
  /** The confirm's pick, once, when the admin confirms. A returned promise that rejects keeps the confirm open with the error's message shown; it closes only on success. */
  onMarkLost?: (reason: string) => void | Promise<void>;
  onOpenChat?: () => void;
  onMakeClient?: () => void;
  /**
   * A written note, trimmed. Called when the admin presses "Record activity" with text in the note, or Cmd/Ctrl+Enter
   * in the note. The field is cleared only when the returned promise resolves; if it rejects the text stays and an
   * error shows under the field. A draft still in the field when the screen unmounts or the lead changes is sent
   * once more, through the handler of THAT lead (the old one), so no typed note is lost.
   */
  onNote?: (text: string) => void | Promise<void>;
};

/**
 * One lead: why it fits, its history, WhatsApp, the opportunity, contact and source. The page keeps no copy of the
 * lead: a different lead (another `vm.id`) starts a fresh page, so an open confirm never carries over to it, and a
 * half-written note is handed to the old lead's `onNote` before the new page appears.
 */
export function LeadScreen(props: LeadScreenProps) {
  return <LeadPage key={props.vm.id} {...props} />;
}

function LeadPage({
  vm,
  onMarkLost,
  onOpenChat,
  onMakeClient,
  onNote,
}: LeadScreenProps) {
  const [lostOpen, setLostOpen] = useState(false);
  const [note, setNote] = useState("");
  const [saving, setSaving] = useState(false);
  const [noteFailed, setNoteFailed] = useState(false);
  const noteId = useId();
  const noteBox = useRef<HTMLFormElement>(null);
  // What the unmount flush needs: the draft as it is now, the handler as it is now (this lead's own), and the text
  // already on its way (so a note being recorded is not sent a second time).
  const draft = useRef("");
  const sending = useRef<string | null>(null);
  const onNoteRef = useRef(onNote);
  onNoteRef.current = onNote;

  const editNote = (value: string) => {
    draft.current = value;
    setNote(value);
    setNoteFailed(false);
  };

  useEffect(
    () => () => {
      const text = draft.current.trim();
      if (text === "" || sending.current === draft.current) return;
      // Nowhere to show a failure once the screen is gone.
      void (async () => onNoteRef.current?.(text))().catch(() => undefined);
    },
    [],
  );

  const recordNote = async () => {
    const raw = draft.current;
    const text = raw.trim();
    if (text === "") {
      noteBox.current?.querySelector("textarea")?.focus();
      return;
    }
    if (sending.current !== null) return;
    sending.current = raw;
    setSaving(true);
    setNoteFailed(false);
    try {
      await onNote?.(text);
      // Clear only what was sent: words typed while it was going stay.
      if (draft.current === raw) editNote("");
    } catch {
      setNoteFailed(true);
    } finally {
      sending.current = null;
      setSaving(false);
    }
  };

  // "With" and the commission line are Phase 5 data: no value, no row.
  const opportunityRows: [string, string][] = [
    [t("lead.opportunity.stage"), vm.stage],
    [t("lead.opportunity.plan"), vm.plan],
  ];
  if (vm.with !== undefined)
    opportunityRows.push([t("lead.opportunity.with"), vm.with]);
  if (vm.commission !== undefined)
    opportunityRows.push([t("lead.opportunity.commission"), vm.commission]);
  opportunityRows.push([t("lead.opportunity.nextStep"), vm.nextStep]);

  return (
    <div
      style={{
        display: "grid",
        gridTemplateRows: "minmax(1100px, auto)",
      }}
    >
      <AdminShell nav={<AdminNav active="leads" counts={vm.navCounts} />}>
        <Breadcrumb
          label={t("lead.breadcrumb.label")}
          items={[
            { label: t("lead.breadcrumb.discovery"), href: "#leads" },
            { label: t("lead.breadcrumb.all"), href: "#leads/all" },
          ]}
        />
        <div
          style={{
            ...WRAP_ROW,
            justifyContent: "space-between",
            gap: "var(--ss-space-16)",
          }}
        >
          <div style={{ ...WRAP_ROW, gap: "var(--ss-space-12)" }}>
            <PageTitle surface="admin">{vm.name}</PageTitle>
            <Badge tone="info">{vm.stage}</Badge>
            {vm.with !== undefined ? (
              <Badge tone="attention">
                {t("lead.withName", { name: vm.with })}
              </Badge>
            ) : null}
          </div>
          <div style={{ ...WRAP_ROW, gap: "var(--ss-space-10)" }}>
            <Button
              size="admin-34"
              variant="secondary"
              onClick={() => setLostOpen(true)}
            >
              {t("lead.actions.markLost")}
            </Button>
            <Button size="admin-34" variant="secondary" onClick={onOpenChat}>
              {t("lead.actions.openChat")}
            </Button>
            <Button size="admin-40" onClick={onMakeClient}>
              {t("lead.actions.makeClient")}
            </Button>
          </div>
        </div>
        <div
          style={{
            display: "flex",
            flexWrap: "wrap",
            gap: "var(--ss-space-16)",
            alignItems: "flex-start",
          }}
        >
          <div style={{ ...COLUMN, flex: "2 1 520px" }}>
            <Card
              title={t("lead.why.title")}
              action={
                <div style={{ ...WRAP_ROW, gap: "var(--ss-space-10)" }}>
                  <span style={SCORE}>{vm.fit.score}</span>
                  <ProgressBar
                    value={vm.fit.score}
                    label={t("lead.why.title")}
                    width={70}
                  />
                  <span style={FIT_LABEL}>{vm.fit.label}</span>
                </div>
              }
            >
              <div style={{ ...WRAP_ROW, gap: "var(--ss-space-6)" }}>
                {vm.fit.tags.map((tag, i) => (
                  // biome-ignore lint/suspicious/noArrayIndexKey: tags may repeat, the list never reorders
                  <Badge key={`${i}:${tag}`} tone="neutral">
                    {tag}
                  </Badge>
                ))}
              </div>
              <Facts
                rows={[
                  [t("lead.why.online"), vm.fit.onlineToday],
                  [t("lead.why.rating"), vm.fit.rating],
                  [t("lead.why.preview"), vm.fit.preview],
                ]}
              />
            </Card>
            <Card
              title={t("lead.conversation.title")}
              action={
                <Button
                  size="admin-34"
                  variant="secondary"
                  loading={saving}
                  onClick={() => void recordNote()}
                >
                  {t("lead.actions.recordActivity")}
                </Button>
              }
            >
              <Timeline entries={vm.timeline} now={vm.now} />
              <form
                ref={noteBox}
                onSubmit={(event) => event.preventDefault()}
                onKeyDown={(event) => {
                  if (
                    event.key === "Enter" &&
                    (event.metaKey || event.ctrlKey)
                  ) {
                    event.preventDefault();
                    void recordNote();
                  }
                }}
              >
                <TextArea
                  id={noteId}
                  label={t("lead.conversation.note")}
                  placeholder={t("lead.conversation.notePlaceholder")}
                  rows={2}
                  value={note}
                  onChange={editNote}
                  error={
                    noteFailed ? t("lead.conversation.noteError") : undefined
                  }
                />
              </form>
            </Card>
          </div>
          <div style={{ ...COLUMN, flex: "1 1 320px" }}>
            <Card
              title={t("lead.whatsapp.title")}
              action={<Badge tone="success">{vm.whatsapp.status}</Badge>}
            >
              <Facts
                rows={[
                  [t("lead.whatsapp.number"), vm.whatsapp.number],
                  [t("lead.whatsapp.firstMessage"), vm.whatsapp.firstMessage],
                  [t("lead.whatsapp.replyWindow"), vm.whatsapp.replyWindow],
                ]}
              />
              <Button size="admin-34" variant="secondary" href="#outreach">
                {t("lead.actions.goToOutreach")}
              </Button>
            </Card>
            <Card title={t("lead.opportunity.title")}>
              <Facts rows={opportunityRows} />
            </Card>
            <Card title={t("lead.contact.title")}>
              <Facts
                rows={[
                  [t("lead.contact.owner"), vm.contact.owner],
                  [
                    t("lead.contact.website"),
                    vm.contact.website ?? t("lead.contact.none"),
                  ],
                  [t("lead.contact.address"), vm.contact.address],
                ]}
              />
            </Card>
            <Card title={t("lead.source.title")}>
              <Facts
                rows={[
                  [t("lead.source.foundOn"), vm.source.foundOn],
                  [t("lead.source.campaign"), vm.source.campaign],
                  [t("lead.source.found"), longDay(vm.source.foundAt)],
                ]}
              />
            </Card>
          </div>
        </div>
      </AdminShell>
      <LostConfirm
        name={vm.name}
        reasons={vm.lostReasons}
        open={lostOpen}
        onClose={() => setLostOpen(false)}
        onConfirm={(reason) => onMarkLost?.(reason)}
      />
    </div>
  );
}
