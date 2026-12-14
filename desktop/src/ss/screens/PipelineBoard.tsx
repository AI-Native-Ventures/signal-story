import { t } from "@signal-story/i18n";
import { IconButton, Notice } from "@signal-story/ui";
import {
  type CSSProperties,
  type DragEvent,
  type KeyboardEvent,
  type MouseEvent,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { count } from "./pipelineFormat.ts";
import {
  MoveRefused,
  PIPELINE_STAGES,
  type PipelineCardVm,
  type PipelineColumnVm,
  type PipelineStage,
} from "./Pipeline.vm.ts";

// The kanban of admin/Pipeline: seven stage columns of business cards. The column and card arrangements are this board's
// own (the library's Lane has a dot and a larger title, QueueCard pads 14 across; the board draws neither), so they are
// built here from tokens. The stage buttons are the library's small icon button.

const SCROLL: CSSProperties = {
  overflowX: "auto",
  paddingBottom: "var(--ss-space-6)",
};
const ROW: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-10)",
  alignItems: "flex-start",
  minWidth: 1500,
};
const LANE: CSSProperties = {
  flex: "1 1 0",
  minWidth: 0,
  boxSizing: "border-box",
  padding: "var(--ss-space-12)",
  borderRadius: "var(--ss-radius-16)",
  background: "var(--ss-color-kanban-lane)",
  color: "var(--ss-color-ink)",
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-10)",
};
const LANE_TARGET: CSSProperties = {
  outline: "var(--ss-focus-ring)",
  outlineOffset: "var(--ss-focus-ring-offset)",
};
const HEAD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
  padding: "var(--ss-space-2) var(--ss-space-4) var(--ss-space-4)",
};
const HEAD_ROW: CSSProperties = {
  display: "flex",
  alignItems: "baseline",
  justifyContent: "space-between",
  gap: "var(--ss-space-8)",
};
const STAGE_NAME: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-admin-label-size)",
  lineHeight: "var(--ss-type-admin-label-line-height)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const STAGE_COUNT: CSSProperties = {
  fontSize: "var(--ss-type-stat-md-size)",
  fontWeight: "var(--ss-type-stat-md-weight)",
};
const LINES: CSSProperties = {
  display: "flex",
  justifyContent: "space-between",
  gap: "var(--ss-space-8)",
  fontSize: "var(--ss-type-tab-label-size)",
  fontWeight: "var(--ss-type-tab-label-weight)",
  color: "var(--ss-color-muted)",
};
const STUCK: CSSProperties = {
  color: "var(--ss-color-danger)",
  fontWeight: "var(--ss-type-micro-weight)",
};
const CARD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-6)",
  padding: "var(--ss-space-12)",
  borderRadius: "var(--ss-radius-12)",
  background: "var(--ss-color-surface)",
  boxShadow: "var(--ss-shadow-card)",
  cursor: "grab",
};
const CARD_LIFTED: CSSProperties = {
  ...CARD,
  boxShadow: "var(--ss-shadow-modal)",
  outline: "var(--ss-focus-ring)",
  outlineOffset: "var(--ss-focus-ring-offset)",
};
const CARD_NAME: CSSProperties = {
  fontSize: "var(--ss-type-card-title-size)",
  lineHeight: "var(--ss-type-card-title-line-height)",
  fontWeight: "var(--ss-type-card-title-weight)",
};
const CARD_SUB: CSSProperties = {
  fontSize: "var(--ss-type-admin-caption-lh-size)",
  lineHeight: "var(--ss-type-admin-caption-lh-line-height)",
  color: "var(--ss-color-muted)",
};
const CARD_FOOT: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: "var(--ss-space-6)",
};
const CARD_NOTE: CSSProperties = {
  fontSize: "var(--ss-type-tab-label-size)",
  fontWeight: "var(--ss-type-tab-label-weight)",
  color: "var(--ss-color-muted)",
};
const BUTTONS: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-4)",
};
const MORE: CSSProperties = {
  padding: "var(--ss-space-4)",
  fontSize: "var(--ss-type-admin-th-size)",
  fontWeight: "var(--ss-type-admin-th-weight)",
  color: "var(--ss-color-muted)",
  textDecoration: "none",
};
// For screen readers only: out of the layout, so it adds no gap to the page.
const ANNOUNCER: CSSProperties = {
  position: "absolute",
  width: 1,
  height: 1,
  margin: -1,
  overflow: "hidden",
  clip: "rect(0 0 0 0)",
  whiteSpace: "nowrap",
};

type Cards = Record<PipelineStage, PipelineCardVm[]>;

function fromVm(columns: PipelineColumnVm[]): Cards {
  const cards = {} as Cards;
  for (const stage of PIPELINE_STAGES) cards[stage] = [];
  for (const column of columns) cards[column.stage] = [...column.cards];
  return cards;
}

function locate(cards: Cards, id: string) {
  for (const stage of PIPELINE_STAGES) {
    const index = cards[stage].findIndex((card) => card.id === id);
    if (index >= 0) return { stage, index, card: cards[stage][index] };
  }
  return null;
}

/** The cards with one card taken out of where it is and put into `to` (at `index`, default the end). */
function place(
  cards: Cards,
  id: string,
  to: PipelineStage,
  index?: number,
): Cards {
  const found = locate(cards, id);
  if (!found) return cards;
  const next = {
    ...cards,
    [found.stage]: cards[found.stage].filter((card) => card.id !== id),
  };
  const list = [...next[to]];
  list.splice(index ?? list.length, 0, found.card);
  return { ...next, [to]: list };
}

const stageName = (stage: PipelineStage) => t(`pipeline.stages.${stage}`);
const neighbour = (stage: PipelineStage, step: -1 | 1) =>
  PIPELINE_STAGES[
    Math.min(
      PIPELINE_STAGES.length - 1,
      Math.max(0, PIPELINE_STAGES.indexOf(stage) + step),
    )
  ] as PipelineStage;

export type PipelineBoardProps = {
  columns: PipelineColumnVm[];
  /** Called when a card is dropped on another stage. A rejection puts the card back. */
  onMove?: (businessId: string, toStage: PipelineStage) => Promise<void>;
  onOpenCard?: (businessId: string) => void;
};

/**
 * The stage columns. A card moves by dragging it, by its two stage buttons, or by keyboard: Space lifts it, Left and Right
 * choose a column, Space drops it, Escape puts it down where it was. The card is shown in its new column at once; if
 * `onMove` rejects, it goes back to the place it came from and a notice says so.
 */
export function PipelineBoard({
  columns,
  onMove,
  onOpenCard,
}: PipelineBoardProps) {
  const [cards, setCards] = useState<Cards>(() => fromVm(columns));
  const cardsRef = useRef(cards);
  const [refused, setRefused] = useState<{
    name: string;
    stage: PipelineStage;
    reason?: string;
  } | null>(null);
  const [over, setOver] = useState<PipelineStage | null>(null);
  const [lift, setLift] = useState<{
    id: string;
    target: number;
  } | null>(null);
  const [said, setSaid] = useState("");
  const dragging = useRef<string | null>(null);
  const refocus = useRef<string | null>(null);
  const inFlight = useRef(
    new Map<
      string,
      {
        due: number;
        /** Moves issued for this card so far, and the number of the newest one the server accepted. */
        issued: number;
        acceptedSeq: number;
        failed: boolean;
        /** Why the relay refused, when it said so in words (`MoveRefused`). */
        reason?: string;
        focused: boolean;
        confirmed: { stage: PipelineStage; index?: number };
      }
    >(),
  );
  const root = useRef<HTMLDivElement>(null);

  const show = (next: Cards) => {
    cardsRef.current = next;
    setCards(next);
  };

  // A new view model (fresh data from the server) replaces whatever was moved here.
  const first = useRef(true);
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    const next = fromVm(columns);
    inFlight.current.clear();
    cardsRef.current = next;
    setCards(next);
    setRefused(null);
  }, [columns]);

  // A card that changes column is a new element: give the keyboard its focus back.
  useLayoutEffect(() => {
    const id = refocus.current;
    if (id === null) return;
    refocus.current = null;
    for (const el of root.current?.querySelectorAll<HTMLElement>(
      "[data-card]",
    ) ?? []) {
      if (el.dataset.card === id) el.focus();
    }
  });

  async function move(id: string, to: PipelineStage) {
    const from = locate(cardsRef.current, id);
    if (!from || from.stage === to) return;
    // What the server last confirmed for this card, and how many answers are still due. A card can be moved again before
    // the first answer comes back, so a refusal must restore to the confirmed place, not to where this move began.
    let record = inFlight.current.get(id);
    if (!record) {
      record = {
        due: 0,
        issued: 0,
        acceptedSeq: 0,
        failed: false,
        focused: false,
        confirmed: { stage: from.stage, index: from.index },
      };
      inFlight.current.set(id, record);
    }
    const mine = record;
    mine.due += 1;
    mine.issued += 1;
    const seq = mine.issued;
    // The card is a new element in its new column: if the keyboard was on it (or on its stage button), give it back.
    const active = document.activeElement as HTMLElement | null;
    if (active?.closest("[data-card]")?.getAttribute("data-card") === id) {
      mine.focused = true;
      refocus.current = id;
    }
    setRefused(null);
    show(place(cardsRef.current, id, to));
    let accepted = true;
    try {
      await onMove?.(id, to);
    } catch (error) {
      accepted = false;
      if (error instanceof MoveRefused) mine.reason = error.message;
    }
    // A new view model came in while this was pending: it is the truth, this answer is old.
    if (inFlight.current.get(id) !== mine) return;
    mine.due -= 1;
    // Only the newest accepted move sets the confirmed place: the server applied them in the order they were sent, so
    // an older answer that arrives late must not undo a newer one. A refusal never lowers it.
    if (accepted) {
      if (seq > mine.acceptedSeq) {
        mine.acceptedSeq = seq;
        mine.confirmed = { stage: to };
      }
    } else mine.failed = true;
    if (mine.due > 0) return;
    inFlight.current.delete(id);
    const now = locate(cardsRef.current, id);
    if (!now || now.stage === mine.confirmed.stage) return;
    show(
      place(cardsRef.current, id, mine.confirmed.stage, mine.confirmed.index),
    );
    if (mine.focused) refocus.current = id;
    if (mine.failed)
      setRefused({
        name: now.card.name,
        stage: mine.confirmed.stage,
        reason: mine.reason,
      });
  }

  function endDrag() {
    dragging.current = null;
    setOver(null);
  }

  function onDrop(event: DragEvent<HTMLElement>, stage: PipelineStage) {
    event.preventDefault();
    const id =
      dragging.current ?? event.dataTransfer?.getData("text/plain") ?? "";
    endDrag();
    if (id) void move(id, stage);
  }

  function onCardKey(
    event: KeyboardEvent<HTMLElement>,
    card: PipelineCardVm,
    stage: PipelineStage,
  ) {
    if (event.target !== event.currentTarget) return;
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const here = PIPELINE_STAGES.indexOf(stage);
    if (lift?.id === card.id) {
      if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
        event.preventDefault();
        const target = Math.min(
          PIPELINE_STAGES.length - 1,
          Math.max(0, lift.target + (event.key === "ArrowRight" ? 1 : -1)),
        );
        setLift({ id: card.id, target });
        setSaid(
          t("pipeline.move.over", {
            stage: stageName(PIPELINE_STAGES[target] as PipelineStage),
            position: target + 1,
            total: PIPELINE_STAGES.length,
          }),
        );
      } else if (event.key === " ") {
        event.preventDefault();
        const to = PIPELINE_STAGES[lift.target] as PipelineStage;
        setLift(null);
        if (to === stage) {
          setSaid(t("pipeline.move.cancelled", { name: card.name }));
          return;
        }
        refocus.current = card.id;
        setSaid(
          t("pipeline.move.dropped", { name: card.name, stage: stageName(to) }),
        );
        void move(card.id, to);
      } else if (event.key === "Escape") {
        event.preventDefault();
        setLift(null);
        setSaid(t("pipeline.move.cancelled", { name: card.name }));
      }
      return;
    }
    if (event.key === " ") {
      event.preventDefault();
      setLift({ id: card.id, target: here });
      setSaid(t("pipeline.move.picked", { name: card.name }));
    } else if (event.key === "Enter") {
      event.preventDefault();
      onOpenCard?.(card.id);
    }
  }

  function onCardClick(event: MouseEvent<HTMLElement>, id: string) {
    if ((event.target as HTMLElement).closest("button")) return;
    onOpenCard?.(id);
  }

  const targetStage = lift ? PIPELINE_STAGES[lift.target] : over;

  return (
    <>
      {refused ? (
        <Notice surface="admin" tone="danger">
          {t("pipeline.move.failed", {
            name: refused.name,
            stage: stageName(refused.stage),
          })}
          {refused.reason ? ` ${refused.reason}` : ""}
        </Notice>
      ) : null}
      <div ref={root} style={{ position: "relative" }}>
        <div style={SCROLL}>
          <div style={ROW}>
            {PIPELINE_STAGES.flatMap((stage) => {
              const column = columns.find((c) => c.stage === stage);
              return column ? [column] : [];
            }).map((column) => {
              const stage = column.stage;
              const shown = cards[stage];
              const total = column.count + shown.length - column.cards.length;
              const titleId = `pipeline-stage-${stage}`;
              return (
                <section
                  key={stage}
                  aria-labelledby={titleId}
                  style={
                    targetStage === stage ? { ...LANE, ...LANE_TARGET } : LANE
                  }
                  onDragOver={(event) => {
                    if (dragging.current === null) return;
                    event.preventDefault();
                    if (over !== stage) setOver(stage);
                  }}
                  onDragLeave={(event) => {
                    if (
                      !event.currentTarget.contains(event.relatedTarget as Node)
                    )
                      setOver((now) => (now === stage ? null : now));
                  }}
                  onDrop={(event) => onDrop(event, stage)}
                >
                  <div style={HEAD}>
                    <div style={HEAD_ROW}>
                      <h3 id={titleId} style={STAGE_NAME}>
                        {stageName(stage)}
                      </h3>
                      <span style={STAGE_COUNT}>{count(total)}</span>
                    </div>
                    <div style={LINES}>
                      <span>
                        {column.movePercent !== undefined
                          ? t("pipeline.column.moveOn", {
                              percent: column.movePercent,
                            })
                          : column.joinedThisMonth !== undefined
                            ? t("pipeline.column.joined", {
                                count: column.joinedThisMonth,
                              })
                            : null}
                      </span>
                      <span style={STUCK}>
                        {column.stuck
                          ? t("pipeline.column.stuck", { count: column.stuck })
                          : null}
                      </span>
                    </div>
                  </div>
                  {shown.map((card) => (
                    // biome-ignore lint/a11y/useSemanticElements: a card is a group of text and two buttons, not one button
                    <div
                      key={card.id}
                      role="group"
                      aria-roledescription={t("pipeline.move.role")}
                      aria-label={card.name}
                      data-card={card.id}
                      // biome-ignore lint/a11y/noNoninteractiveTabindex: the card takes focus so the keyboard can lift and move it
                      tabIndex={0}
                      draggable
                      style={lift?.id === card.id ? CARD_LIFTED : CARD}
                      onDragStart={(event) => {
                        dragging.current = card.id;
                        event.dataTransfer?.setData("text/plain", card.id);
                        if (event.dataTransfer)
                          event.dataTransfer.effectAllowed = "move";
                      }}
                      onDragEnd={endDrag}
                      onKeyDown={(event) => onCardKey(event, card, stage)}
                      onBlur={() => {
                        if (lift?.id === card.id) setLift(null);
                      }}
                      onClick={(event) => onCardClick(event, card.id)}
                    >
                      <span style={CARD_NAME}>{card.name}</span>
                      <span style={CARD_SUB}>{card.sub}</span>
                      <div style={CARD_FOOT}>
                        <span style={CARD_NOTE}>{card.note}</span>
                        <div style={BUTTONS}>
                          <IconButton
                            size="small"
                            icon="chevron-left"
                            label={t("pipeline.column.back")}
                            onClick={() =>
                              void move(card.id, neighbour(stage, -1))
                            }
                          />
                          <IconButton
                            size="small"
                            icon="chevron-right"
                            label={t("pipeline.column.next")}
                            onClick={() =>
                              void move(card.id, neighbour(stage, 1))
                            }
                          />
                        </div>
                      </div>
                    </div>
                  ))}
                  {column.hidden > 0 ? (
                    <a href="#leads" style={MORE}>
                      {t("pipeline.column.more", {
                        count: count(column.hidden),
                      })}
                    </a>
                  ) : (
                    // The board draws the link in every lane, empty when nothing is hidden (it is 18px of the lane).
                    // A span, not a link: an empty link is a tab stop that says nothing.
                    <span style={MORE} aria-hidden="true" />
                  )}
                </section>
              );
            })}
          </div>
        </div>
        <span style={ANNOUNCER} role="status" aria-live="polite">
          {said}
        </span>
      </div>
    </>
  );
}
