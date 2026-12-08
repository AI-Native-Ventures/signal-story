import { t } from "@signal-story/i18n";

/** The six faces on the agents sprite, plus Success (its own picture). */
export type AgentName = "scout" | "designer" | "support" | "messenger" | "publisher" | "bookkeeper" | "success";
/** The sizes the boards draw. The corner radius for each is in the `agent-portrait` ladder in tokens.json. */
export type AgentPortraitSize = 24 | 28 | 32 | 36 | 40 | 56 | 72;

export type AgentPortraitProps = {
  agent: AgentName;
  size: AgentPortraitSize;
  /** Name for screen readers. Defaults to the agent's name ("Designer"). */
  label?: string;
  /** The name is written beside the picture: hide the picture from screen readers so it is read once. */
  decorative?: boolean;
};

// Self-hosted pictures from packages/ui/assets/images. Vite turns these into hashed asset URLs in the app and the gallery.
const SPRITE = new URL("../../assets/images/agents-sprite.jpg", import.meta.url).href;
const SUCCESS = new URL("../../assets/images/agent-success.jpg", import.meta.url).href;

/** An agent's face in a rounded square, cropped from the sprite sheet (Success is a single picture). */
export function AgentPortrait({ agent, size, label, decorative = false }: AgentPortraitProps) {
  return (
    <span
      className="ss-agent-portrait"
      data-agent={agent}
      data-size={size}
      {...(decorative ? { "aria-hidden": true } : { role: "img", "aria-label": label ?? t(`status.agents.${agent}`) })}
    >
      <img src={agent === "success" ? SUCCESS : SPRITE} alt="" draggable={false} />
    </span>
  );
}
