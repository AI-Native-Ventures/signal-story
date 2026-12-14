import { t } from "@signal-story/i18n";
import { ListRow, PhoneField, PhoneShell } from "@signal-story/ui";
import type { CSSProperties, MouseEvent } from "react";
import { useState } from "react";
import type { GuideVm } from "./Guide.vm.ts";
import {
  TEAM_PATHS,
  TeamTabBar,
  TeamTopBar,
  type TeamNavigate,
} from "./TeamFrame.tsx";
import { TitleBlock } from "./TeamParts.tsx";

const COLUMN: CSSProperties = { display: "flex", flexDirection: "column" };
// The board's label for the ask field sits off screen, as drawn there: the field is named for screen readers only.
const OFFSCREEN_LABEL: CSSProperties = {
  position: "absolute",
  left: -9999,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};

export type GuideScreenProps = {
  vm: GuideVm;
  /** She typed in the ask field. The wiring searches with it; until she types, the view model's own text shows. */
  onQueryChange?: (query: string) => void;
  /** A topic was tapped. */
  onTopic?: (topicId: string) => void;
  onNavigate?: TeamNavigate;
};

/** entrepreneur/Guide: ask a question, and the topics she can read, in the server's order. */
export function GuideScreen({
  vm,
  onQueryChange,
  onTopic,
  onNavigate,
}: GuideScreenProps) {
  const [edit, setEdit] = useState<string | undefined>(undefined);
  const query = edit ?? vm.query;
  const go = (path: string) => (event: MouseEvent<HTMLElement>) =>
    onNavigate?.(path, event);
  return (
    <PhoneShell
      topBar={<TeamTopBar frame={vm.frame} onNavigate={onNavigate} />}
      tabBar={<TeamTabBar active="guide" onNavigate={onNavigate} />}
    >
      <TitleBlock title={t("entrepreneur.guide.title")} />
      <label htmlFor="guide-ask" style={OFFSCREEN_LABEL}>
        {t("entrepreneur.guide.searchLabel")}
      </label>
      <PhoneField
        id="guide-ask"
        placeholder={t("entrepreneur.guide.searchPlaceholder")}
        value={query}
        onChange={(value) => {
          setEdit(value);
          onQueryChange?.(value);
        }}
      />
      <div style={COLUMN}>
        {vm.topics.map((topic, index) => {
          const path = `${TEAM_PATHS.guide}/${topic.id}`;
          return (
            <ListRow
              key={topic.id}
              icon={topic.icon}
              href={path}
              ruled={index < vm.topics.length - 1}
              onClick={(event) => {
                onTopic?.(topic.id);
                go(path)(event);
              }}
            >
              {topic.title}
            </ListRow>
          );
        })}
      </div>
    </PhoneShell>
  );
}
