/**
 * Step chips (contract U7b): where an agent's tool step ran, shown above a reply
 * and as a live chip while the turn runs. The labels follow the harness's rule
 * (deterministic, at most 60 characters), so the live chip and the durable chip
 * read the same.
 */

/** Every step chip is a cloud step: the Mac lending that made "mac" is gone. */
export type StepWhere = "cloud";
export type StepChip = { label: string; where: StepWhere };
export type StepChips = { chips: StepChip[]; more: number };

const MAX_CHIPS = 3;
const MAX_LABEL = 60;
const MAX_COMMAND = 40;
const STEP_TAG = "colony_step";
const MORE_TAG = "colony_steps_more";

/** The chips on a reply, or null when it carries none. */
export function parseStepChips(
  tags: ReadonlyArray<ReadonlyArray<string>> | undefined,
): StepChips | null {
  if (!tags) return null;
  const chips: StepChip[] = [];
  let more = 0;
  for (const tag of tags) {
    if (tag[0] === STEP_TAG) {
      const label = tag[1]?.trim() ?? "";
      const where = tag[2];
      if (
        label.length === 0 ||
        label.length > MAX_LABEL ||
        // A "mac" chip comes from a step of the scrapped Mac lending: ignored.
        where !== "cloud" ||
        chips.length >= MAX_CHIPS
      ) {
        continue;
      }
      chips.push({ label, where });
    } else if (tag[0] === MORE_TAG) {
      const count = Number(tag[1]);
      if (Number.isInteger(count) && count > 0) more = count;
    }
  }
  return chips.length > 0 ? { chips, more } : null;
}

function fileName(args: Record<string, unknown>): string {
  const raw = [args.path, args.file_path, args.filePath].find(
    (value): value is string => typeof value === "string" && value.length > 0,
  );
  return raw ? (raw.split(/[\\/]/).filter(Boolean).pop() ?? raw) : "a file";
}

/** The harness's label for one tool call. */
export function stepChipLabel(
  toolName: string,
  args: Record<string, unknown>,
): string {
  const base = (toolName.split("__").pop() ?? toolName).trim();
  let label: string;
  switch (base) {
    case "shell": {
      const command = [args.command, args.cmd].find(
        (value): value is string => typeof value === "string",
      );
      label = `Ran ${(command ?? "a command").trim().slice(0, MAX_COMMAND)}`;
      break;
    }
    case "read_file":
      label = `Read ${fileName(args)}`;
      break;
    case "str_replace":
      label = `Edited ${fileName(args)}`;
      break;
    case "view_image":
      label = `Looked at ${fileName(args)}`;
      break;
    default:
      label = base;
  }
  return label.slice(0, MAX_LABEL);
}

type TranscriptTool = {
  type: string;
  toolName?: string;
  title?: string;
  buzzToolName?: string | null;
  status?: string;
  args?: Record<string, unknown>;
  channelId?: string | null;
  startedAt?: string;
  timestamp?: string;
};

/**
 * The step a running turn is on now (board 10.5): the newest tool still running
 * in this channel, from the owner's observer frames. Null when none runs.
 */
export function liveStepChip(
  items: readonly TranscriptTool[],
  channelId: string,
): StepChip | null {
  let newest: { item: TranscriptTool; at: number } | null = null;
  for (const item of items) {
    if (item.type !== "tool" || item.channelId !== channelId) continue;
    if (item.status !== "executing" && item.status !== "pending") continue;
    const at = Date.parse(item.startedAt ?? item.timestamp ?? "");
    const when = Number.isNaN(at) ? 0 : at;
    if (!newest || when >= newest.at) newest = { item, at: when };
  }
  if (!newest) return null;
  const { item } = newest;
  const name = item.toolName || item.title || "";
  return {
    label: stepChipLabel(name, item.args ?? {}),
    where: "cloud",
  };
}
