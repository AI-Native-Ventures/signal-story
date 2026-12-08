import { Cloud } from "lucide-react";

import { stepInTheCloud } from "@/features/agents/placement/placementCopy";
import {
  parseStepChips,
  type StepChip,
} from "@/features/agents/placement/stepChips";

/**
 * One step chip (board 10.4): the label, then a cloud and "in the cloud".
 * `live` adds the pulsing dot of the running step (10.5).
 */
export function StepChipView({
  chip,
  live = false,
}: {
  chip: StepChip;
  live?: boolean;
}) {
  return (
    <span
      className="inline-flex max-w-full flex-wrap items-center gap-x-2 gap-y-0.5 rounded-colony-control bg-colony-idle px-3 py-1 text-xs font-semibold text-colony-fg-secondary"
      data-testid={live ? "live-step-chip" : "step-chip"}
      data-where={chip.where}
    >
      {live ? (
        <span
          aria-hidden="true"
          className="size-2 shrink-0 animate-pulse rounded-full bg-colony-accent"
        />
      ) : null}
      <span className="min-w-0 break-words">{chip.label}</span>
      <span className="inline-flex shrink-0 items-center gap-1 text-colony-accent-ink">
        <Cloud aria-hidden="true" className="size-3.5" />
        {stepInTheCloud()}
      </span>
    </span>
  );
}

/** Stable keys for a list that may repeat a label: the label, then its run. */
function keyedChips(chips: StepChip[]) {
  const seen = new Map<string, number>();
  return chips.map((chip) => {
    const base = `${chip.where}:${chip.label}`;
    const run = (seen.get(base) ?? 0) + 1;
    seen.set(base, run);
    return { chip, key: `${base}#${run}` };
  });
}

function StepChipsForAgent({
  chips,
  more,
}: {
  chips: StepChip[];
  more: number;
}) {
  return (
    <div
      className="mb-1 mt-1 flex flex-wrap items-center gap-2"
      data-testid="step-chips"
    >
      {keyedChips(chips).map(({ chip, key }) => (
        <StepChipView chip={chip} key={key} />
      ))}
      {more > 0 ? (
        <span className="text-xs font-semibold text-muted-foreground">
          +{more} more
        </span>
      ) : null}
    </div>
  );
}

/** The chips above a reply's text; nothing when the reply carries none. */
export function MessageStepChips({
  agentPubkey,
  tags,
}: {
  agentPubkey: string | undefined;
  tags: ReadonlyArray<ReadonlyArray<string>> | undefined;
}) {
  const parsed = parseStepChips(tags);
  if (!parsed || !agentPubkey) return null;
  return <StepChipsForAgent chips={parsed.chips} more={parsed.more} />;
}
