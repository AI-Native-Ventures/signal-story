import { t } from "@signal-story/i18n";
import { AdminNav, AdminShell, SearchField } from "@signal-story/ui";
import {
  type CSSProperties,
  useCallback,
  useId,
  useRef,
  useState,
} from "react";
import { ResultGroup } from "./ResultGroup.tsx";
import type { SearchTarget, SearchVm } from "./SearchScreen.vm.ts";

// admin/Search: the global search. The field, the count, and the matches in groups.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type SearchScreenProps = {
  vm: SearchVm;
  /** Called once with a row's typed target for a plain left click on it. */
  onOpen?: (target: SearchTarget) => void;
  /**
   * Called with the text in the field after each change. The caller decides when to search (it may wait for a pause).
   * The field is reset to `vm.query` whenever `vm.query` changes, so `vm.query` must be the text the person has typed, not
   * the query of the results on screen: drop an answer that is older than the field, or it will replace what was typed.
   */
  onQueryChange?: (query: string) => void;
  /** The `href` of a row's link. Defaults to `#<kind>-<id>`. Keep one identity from render to render. */
  hrefFor?: (target: SearchTarget) => string;
};

const defaultHref = (target: SearchTarget) => `#${target.kind}-${target.id}`;

const AREA: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-20)",
};

// The board draws the field's label off screen. Here the same words name the search landmark (aria-labelledby), so the
// copy matches the board and the landmark has one owner for its name.
const OFFSCREEN: CSSProperties = {
  position: "absolute",
  left: "-9999px",
};

const count = (total: number) =>
  total === 1
    ? t("p6.search.resultOne")
    : t("p6.search.resultMany", { count: total });

/** Global search results. */
export function SearchScreen({
  vm,
  onOpen,
  onQueryChange,
  hrefFor = defaultHref,
}: SearchScreenProps) {
  // The text in the field follows the model's query when that changes; typing in between is the person's own.
  const [typed, setTyped] = useState({ from: vm.query, text: vm.query });
  let text = typed.text;
  if (typed.from !== vm.query) {
    text = vm.query;
    setTyped({ from: vm.query, text });
  }

  // `onOpen` may be a new function every render; the rows get one that never changes, so typing leaves them alone.
  const latest = useRef(onOpen);
  latest.current = onOpen;
  const open = useCallback(
    (target: SearchTarget) => latest.current?.(target),
    [],
  );

  const labelId = useId();
  const asked = vm.query.trim() !== "";
  const none = asked && vm.total === 0;

  return (
    <AdminShell
      nav={
        <AdminNav
          active="home"
          counts={vm.needsCount ? { needs: vm.needsCount } : undefined}
        />
      }
    >
      {/* biome-ignore lint/a11y/useSemanticElements: role="search" is read by every test and reader tool; the <search> element is not yet in their role tables */}
      <div role="search" aria-labelledby={labelId} style={AREA}>
        <span id={labelId} style={OFFSCREEN}>
          {t("p6.search.label")}
        </span>
        <SearchField
          ariaLabel={t("p6.search.label")}
          size={56}
          value={text}
          trailingText={asked ? count(vm.total) : ""}
          trailingLive
          onChange={(value) => {
            setTyped((s) => ({ ...s, text: value }));
            onQueryChange?.(value);
          }}
        />
        {vm.groups
          .filter((g) => g.rows.length > 0)
          .map((group) => (
            <ResultGroup
              key={group.kind}
              group={group}
              hrefFor={hrefFor}
              onOpen={open}
            />
          ))}
        {none ? <p style={{ margin: 0 }}>{t("p6.search.nothing")}</p> : null}
      </div>
    </AdminShell>
  );
}
