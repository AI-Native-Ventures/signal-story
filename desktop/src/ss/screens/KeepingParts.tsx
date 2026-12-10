import { t } from "@signal-story/i18n";
import {
  Avatar,
  Badge,
  Button,
  FilterChip,
  VisuallyHidden,
} from "@signal-story/ui";
import { Children, type CSSProperties, type ReactNode } from "react";
import { useGuardedAction } from "../shared/useGuardedAction.ts";
import {
  type PageVm,
  type PaymentVm,
  pagerRange,
  paymentLabel,
  paymentTone,
} from "./keeping.ts";

// The parts the Keeping clients screens share (Clients, Client, Requests, Setup going live, Add-ons and Client accounts): the
// row of figures, the filter chips, the pager, the avatar and name of a client, the payment badge and the row button that
// sends only once. Library components and tokens only.

const TILES: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-16)",
};
// Every tile fills its slot to the height of the row (a grid item stretches), with the board's 200 basis.
const TILE_SLOT: CSSProperties = {
  display: "grid",
  gridTemplateColumns: "minmax(0, 1fr)",
  flex: "1 1 200px",
  minWidth: 0,
};

/** The row of figures (`StatTile`s as children): they wrap and stay level. The Agents screens have the same row in their own folder. */
export function TileRow({ children }: { children: ReactNode }) {
  return (
    <div style={TILES}>
      {Children.toArray(children).map((tile, index) => (
        // The tiles never change order under one view model, so the position is their identity.
        // biome-ignore lint/suspicious/noArrayIndexKey: fixed positions
        <div key={index} style={TILE_SLOT}>
          {tile}
        </div>
      ))}
    </div>
  );
}

const CHIPS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};

export type Chip<Id extends string> = { id: Id; label: string; count: number };

/** Filter chips in a named group. The open chip is `selected` and the rows are the model's: a chip only reports its id. */
export function ChipGroup<Id extends string>({
  label,
  chips,
  selected,
  onChoose,
}: {
  label: string;
  chips: readonly Chip<Id>[];
  selected: Id;
  onChoose?: (id: Id) => void;
}) {
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset brings a border and legend the board does not draw
    <div role="group" aria-label={label} style={CHIPS}>
      {chips.map((chip) => (
        <FilterChip
          key={chip.id}
          label={chip.label}
          count={chip.count}
          selected={chip.id === selected}
          onChange={() => {
            if (chip.id !== selected) onChoose?.(chip.id);
          }}
        />
      ))}
    </div>
  );
}

const PAGER: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  fontSize: "var(--ss-type-admin-meta-size)",
  color: "var(--ss-color-muted)",
};
const PAGER_BUTTONS: CSSProperties = {
  display: "flex",
  gap: "var(--ss-space-8)",
};

/**
 * "1 to 8 of 42" with Previous and Next. A keyset pager: the buttons report the direction and the cursor the server gave for it,
 * and are off when the model says there is nothing that way.
 */
export function Pager({
  page,
  onPage,
}: {
  page: PageVm;
  onPage?: (direction: "previous" | "next", cursor: string | null) => void;
}) {
  return (
    <div style={PAGER}>
      <span>{pagerRange(page)}</span>
      <div style={PAGER_BUTTONS}>
        <Button
          size="admin-34"
          variant="secondary"
          disabled={!page.hasPrevious}
          onClick={() => onPage?.("previous", page.previousCursor)}
        >
          {t("keeping.pager.previous")}
        </Button>
        <Button
          size="admin-34"
          variant="secondary"
          disabled={!page.hasNext}
          onClick={() => onPage?.("next", page.nextCursor)}
        >
          {t("keeping.pager.next")}
        </Button>
      </div>
    </div>
  );
}

const CLIENT: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: "var(--ss-space-12)",
};
const CLIENT_NAME: CSSProperties = {
  display: "block",
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};

/** The client in a table row: the square initials and the business name. */
export function ClientCell({
  initials,
  name,
}: {
  initials: string;
  name: string;
}) {
  return (
    <span style={CLIENT}>
      <Avatar initials={initials} size={36} shape="square" />
      <span>
        <span style={CLIENT_NAME}>{name}</span>
      </span>
    </span>
  );
}

/** The payment state as a badge, in the board's colour pair for it. */
export function PaymentBadge({ payment }: { payment: PaymentVm }) {
  return (
    <Badge tone={paymentTone(payment)} inline>
      {paymentLabel(payment)}
    </Badge>
  );
}

const ROW_ACTION: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  alignItems: "flex-end",
  gap: "var(--ss-space-4)",
};
const FAILED: CSSProperties = {
  fontSize: "var(--ss-type-admin-caption-size)",
  color: "var(--ss-color-danger)",
};

/**
 * The one button at the end of a row (Open, Nudge, Help him). It names the row for screen readers, and while the action it
 * sends is still running it is busy and a second press sends nothing, so a double tap on Nudge messages a client once. When
 * the action fails the button comes back and the cell says so.
 */
export function RowAction({
  label,
  rowName,
  onAct,
}: {
  label: string;
  rowName: string;
  onAct?: () => Promise<void> | void;
}) {
  const guard = useGuardedAction(onAct, label);
  return (
    <span style={ROW_ACTION}>
      <Button
        size="admin-34"
        variant="secondary"
        loading={guard.pending}
        onClick={() => guard.run()}
      >
        {label}
        <VisuallyHidden>{` ${rowName}`}</VisuallyHidden>
      </Button>
      {guard.failed ? (
        <span role="alert" style={FAILED}>
          {t("keeping.actionFailed")}
        </span>
      ) : null}
    </span>
  );
}
