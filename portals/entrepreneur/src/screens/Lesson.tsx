import { t } from "@signal-story/i18n";
import {
  Button,
  Notice,
  PageTitle,
  Panel,
  PhoneShell,
  PhoneTopBar,
  StepMarker,
  StickyFooter,
  TickList,
} from "@signal-story/ui";
import {
  type CSSProperties,
  Fragment,
  type MouseEvent,
  type ReactNode,
} from "react";
import { AgreementScreen, type AgreementScreenProps } from "./Agreement.tsx";
import type {
  EarnRow,
  LessonBlock,
  LessonVm,
  NumberItem,
} from "./Lesson.vm.ts";

const STACK = (gap: string): CSSProperties => ({
  display: "flex",
  flexDirection: "column",
  gap,
});
const GROUP: CSSProperties = STACK("var(--ss-space-10)");
// The steps are 20 apart when each carries a quote to say (lesson "How a call goes") and 16 apart when each is a line of text.
const NUMBERS = (gap: string): CSSProperties => ({
  ...STACK(gap),
  margin: 0,
  padding: 0,
  listStyle: "none",
});
const NUMBER_ROW: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-14)",
  alignItems: "flex-start",
};
const NUMBER_TEXT: CSSProperties = { flex: 1, ...STACK("var(--ss-space-4)") };
const STRONG: CSSProperties = {
  fontSize: "var(--ss-type-phone-strong-size)",
  lineHeight: "var(--ss-type-phone-strong-line-height)",
  fontWeight: "var(--ss-type-phone-strong-weight)",
};
const BODY_SM: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
};
const MUTED: CSSProperties = { ...BODY_SM, color: "var(--ss-color-muted)" };
const PARAGRAPH: CSSProperties = {
  ...BODY_SM,
  margin: 0,
  color: "var(--ss-color-ink)",
};
const PRICE_BODY: CSSProperties = { flex: 1, ...STACK("var(--ss-space-6)") };
const PRICE: CSSProperties = {
  fontSize: "var(--ss-type-phone-strong-size)",
  fontWeight: "var(--ss-type-phone-strong-weight)",
};
const EARN_ROW: CSSProperties = {
  display: "flex",
  justifyContent: "space-between",
  gap: "var(--ss-space-12)",
  fontSize: "var(--ss-type-phone-body-size)",
  lineHeight: "var(--ss-type-phone-body-line-height)",
};
const EARN_VALUE: CSSProperties = {
  fontWeight: "var(--ss-type-phone-option-title-weight)",
  textAlign: "right",
};

/** `**word**` is bold. Everything else is text, so a lesson can never bring markup of its own. */
function emphasis(text: string): ReactNode {
  const out: ReactNode[] = [];
  const parts = text.split("**");
  for (let at = 0; at < parts.length; at++)
    out.push(
      at % 2 === 1 ? (
        <b key={at}>{parts[at]}</b>
      ) : (
        <Fragment key={at}>{parts[at]}</Fragment>
      ),
    );
  return out;
}

/** Keys for items that have no id of their own: the item's name and which time it comes up (the list never reorders). */
function keyed<T>(items: readonly T[], name: (item: T) => string) {
  const seen = new Map<string, number>();
  return items.map((item, position) => {
    const label = name(item);
    const time = (seen.get(label) ?? 0) + 1;
    seen.set(label, time);
    return { item, position, key: `${label}~${time}` };
  });
}

function NumberList({ items }: { items: NumberItem[] }) {
  return (
    <ol
      style={NUMBERS(
        items.some((item) => item.quote !== undefined)
          ? "var(--ss-space-20)"
          : "var(--ss-space-16)",
      )}
    >
      {keyed(items, (i) => i.title).map(({ item, position, key }) => {
        const line =
          item.quote !== undefined
            ? t("entrepreneur.lesson.quote", { text: item.quote })
            : item.text;
        return (
          <li key={key} style={NUMBER_ROW}>
            <StepMarker state="plain" n={position + 1} surface="phone" />
            <span style={NUMBER_TEXT}>
              <span style={STRONG}>{item.title}</span>
              {line !== undefined ? <span style={MUTED}>{line}</span> : null}
            </span>
          </li>
        );
      })}
    </ol>
  );
}

function EarnTable({ rows }: { rows: EarnRow[] }) {
  return (
    <Panel surface="phone" gap={8}>
      {keyed(rows, (r) => r.label).map(({ item: row, key }) => (
        <div key={key} style={EARN_ROW}>
          <span style={{ color: "var(--ss-color-muted)" }}>{row.label}</span>
          <span
            style={{
              ...EARN_VALUE,
              ...(row.strong
                ? { fontWeight: "var(--ss-type-phone-strong-weight)" }
                : {}),
            }}
          >
            {row.value}
          </span>
        </div>
      ))}
    </Panel>
  );
}

function Block({
  block,
}: {
  block: Exclude<LessonBlock, { kind: "price_card" }>;
}) {
  switch (block.kind) {
    case "number_list":
      return <NumberList items={block.items} />;
    case "check_list":
      return (
        <TickList
          items={block.items.map((text, index) => ({
            id: String(index),
            text,
          }))}
        />
      );
    case "quote":
      return (
        <p style={MUTED}>
          {t("entrepreneur.lesson.quote", { text: block.text })}
        </p>
      );
    case "callout":
      return (
        <Panel surface="phone" gap={8}>
          <span style={BODY_SM}>{emphasis(block.text)}</span>
        </Panel>
      );
    case "earn_table":
      return <EarnTable rows={block.rows} />;
    case "text":
      return <p style={PARAGRAPH}>{block.text}</p>;
  }
}

/** The blocks in order. Price cards that follow each other sit together, 10 apart, as on the board. */
function Blocks({ blocks }: { blocks: LessonBlock[] }) {
  const out: ReactNode[] = [];
  for (let at = 0; at < blocks.length; at++) {
    const block = blocks[at];
    if (block === undefined) continue;
    if (block.kind !== "price_card") {
      out.push(<Block key={at} block={block} />);
      continue;
    }
    const cards: Array<Extract<LessonBlock, { kind: "price_card" }>> = [];
    let end = at;
    while (end < blocks.length) {
      const next = blocks[end];
      if (next === undefined || next.kind !== "price_card") break;
      cards.push(next);
      end++;
    }
    const first = at;
    out.push(
      <div key={first} style={GROUP}>
        {keyed(cards, (c) => c.price).map(({ item: card, key }) => (
          <Panel key={key} surface="phone" tone="outlined">
            <div style={PRICE_BODY}>
              <span style={PRICE}>{card.price}</span>
              <span style={MUTED}>{card.text}</span>
            </div>
          </Panel>
        ))}
      </div>,
    );
    at = end - 1;
  }
  return <>{out}</>;
}

export type LessonScreenProps = {
  vm: LessonVm;
  /** The back arrow or "Next" was pressed. The router passes its own navigation here and prevents the page load. */
  onOpen?: (href: string, event: MouseEvent<HTMLElement>) => void;
  /** Handlers for the Agreement that comes first when `vm.needsSignature` is true. */
  agreement?: Omit<AgreementScreenProps, "vm">;
};

/**
 * entrepreneur/Lesson, Lesson1 and Lesson2: one screen for every lesson, drawn from its blocks. A person who has an
 * agreement to sign sees the Agreement first.
 */
export function LessonScreen({ vm, onOpen, agreement }: LessonScreenProps) {
  if (vm.needsSignature && vm.agreement !== null)
    return <AgreementScreen vm={vm.agreement} {...agreement} />;
  if (vm.needsSignature) {
    // Fail closed: the server needs a signature but no agreement came with it, so the lesson must not draw.
    return (
      <PhoneShell
        topBar={
          <PhoneTopBar
            backHref={vm.backHref}
            onBack={(event) => onOpen?.(vm.backHref, event)}
            meta={t("entrepreneur.lesson.position", {
              n: vm.position,
              total: vm.total,
            })}
          />
        }
      >
        <Notice surface="phone" tone="danger">
          {t("entrepreneur.lesson.signatureRequired")}
        </Notice>
      </PhoneShell>
    );
  }
  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={vm.backHref}
          onBack={(event) => onOpen?.(vm.backHref, event)}
          meta={t("entrepreneur.lesson.position", {
            n: vm.position,
            total: vm.total,
          })}
        />
      }
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            href={vm.nextHref}
            onClick={(event) => onOpen?.(vm.nextHref, event)}
          >
            {t("entrepreneur.lesson.next")}
          </Button>
        </StickyFooter>
      }
    >
      <PageTitle surface="phone">{vm.title}</PageTitle>
      <Blocks blocks={vm.blocks} />
    </PhoneShell>
  );
}
