import { type AgentName, AgentPortrait } from "../status/AgentPortrait.tsx";
import { type ForcedState, controlAttributes } from "./shared.ts";

export type AgentChipProps = {
  agent: AgentName;
  /** The agent is in. Drawn with a 2px ink ring; out, a hairline ring and muted text. */
  selected: boolean;
  /** Called with the new value. Not called while disabled. */
  onChange: (selected: boolean) => void;
  disabled?: boolean;
  /** Story-only, see ForcedState. */
  forcedState?: ForcedState;
  /** The agent's name, as drawn beside the picture ("Designer"). It is the chip's accessible name. */
  children: string;
};

/**
 * An agent as a choice: its face and its name in a 40 high pill (the New channel board's "Agents in it"). A toggle
 * button: Space or Enter flips it, like a click. The picture is decoration, because the name is written beside it.
 * Hover, press and the focus ring are the ones every admin choice chip draws.
 */
export function AgentChip({ agent, selected, onChange, disabled, forcedState, children }: AgentChipProps) {
  return (
    <button
      type="button"
      aria-pressed={selected}
      className="ss-agent-chip"
      {...controlAttributes({ disabled, forcedState })}
      onClick={() => {
        if (!disabled) onChange(!selected);
      }}
    >
      <AgentPortrait agent={agent} size={28} decorative />
      {children}
    </button>
  );
}
