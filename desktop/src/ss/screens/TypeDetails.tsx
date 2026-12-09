import { t } from "@signal-story/i18n";
import {
  AdminNav,
  Button,
  ChoicePill,
  ModalSurface,
  SpritePhoto,
  isPlainLeftClick,
} from "@signal-story/ui";
import {
  type CSSProperties,
  type MouseEvent,
  type ReactNode,
  useId,
  useState,
} from "react";
import type { TypeDetailsVm } from "./TypeDetails.vm.ts";

// admin/TypeDetails: the business type card (a library modal surface) on the solid admin scrim, beside the admin nav.
// The page frame is built here because the shell's main area is the page colour, not the scrim.
const ROOT: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  boxSizing: "border-box",
  minHeight: 900,
  background: "var(--ss-color-surface)",
  color: "var(--ss-color-ink)",
  fontFamily: "var(--ss-font-text)",
};
const MAIN: CSSProperties = {
  flex: "999 1 560px",
  minWidth: 0,
  boxSizing: "border-box",
  padding: "48px var(--ss-space-32)",
  display: "flex",
  justifyContent: "center",
  alignItems: "flex-start",
  background: "var(--ss-color-scrim-admin)",
};
const INTRO: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "center",
  gap: "var(--ss-space-16)",
};
const PHOTO: CSSProperties = {
  flex: "0 0 200px",
  height: 120,
  borderRadius: "var(--ss-radius-14)",
  overflow: "hidden",
  background: "var(--ss-color-fill)",
};
// The board's 15 over 22 muted paragraph is the phone body-sm role (the only token with those numbers).
const DESCRIPTION: CSSProperties = {
  flex: "1 1 260px",
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  color: "var(--ss-color-muted)",
};
const SECTION: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: "var(--ss-space-8)",
};
const LABEL: CSSProperties = {
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
};
const PILLS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-8)",
};
/** The most tags that can be picked at once. */
const MAX_TAGS = 3;

function Section({ label, children }: { label: string; children: ReactNode }) {
  const id = useId();
  return (
    <div style={SECTION}>
      <span id={id} style={LABEL}>
        {label}
      </span>
      {/* biome-ignore lint/a11y/useSemanticElements: a fieldset brings its own border and padding; the library groups the same way */}
      <div role="group" aria-labelledby={id} style={PILLS}>
        {children}
      </div>
    </div>
  );
}

export type TypeDetailsScreenProps = {
  vm: TypeDetailsVm;
  /** A tag was picked or dropped (never called for a 4th pick). */
  onToggleTag?: (tag: string, selected: boolean) => void;
  /** "Show all 60" was pressed. */
  onShowAllTags?: () => void;
  /** "Find prospects": the tags picked. */
  onFind?: (tags: string[]) => void;
  /** An industry under "Find this type in" was chosen. */
  onIndustry?: (name: string) => void;
  /** A name under "Also try" was chosen. */
  onAlsoTry?: (name: string) => void;
  /** "Back to browsing". */
  onBack?: () => void;
};

type Local = {
  signature: string;
  picked: readonly string[];
  showAll: boolean;
};

const initial = (vm: TypeDetailsVm, signature: string): Local => ({
  signature,
  picked: vm.selectedTags
    .filter((tag) => vm.tags.includes(tag))
    .slice(0, MAX_TAGS),
  showAll: false,
});

/** A click on a link-button that the page handles itself: plain clicks only, so Cmd and Ctrl keep opening new tabs. */
const handle = (action: () => void) => (event: MouseEvent<HTMLElement>) => {
  if (!isPlainLeftClick(event)) return;
  event.preventDefault();
  action();
};

/** Discovery: business type details. Up to 3 tags narrow the search; "Show all" reveals every tag. */
export function TypeDetailsScreen({
  vm,
  onToggleTag,
  onShowAllTags,
  onFind,
  onIndustry,
  onAlsoTry,
  onBack,
}: TypeDetailsScreenProps) {
  // Derived from the view model: other content starts the picks and "Show all" again, and a pick that is no longer
  // in the tag list is dropped, so `onFind` never sends a tag that left the screen.
  const signature = JSON.stringify(vm);
  const [state, setState] = useState(() => initial(vm, signature));
  let local = state;
  if (state.signature !== signature) {
    local = initial(vm, signature);
    setState(local);
  }
  const { picked, showAll } = local;

  const full = picked.length >= MAX_TAGS;
  const toggle = (tag: string) => {
    const on = picked.includes(tag);
    if (!on && full) return;
    setState({
      ...local,
      picked: on ? picked.filter((p) => p !== tag) : [...picked, tag],
    });
    onToggleTag?.(tag, !on);
  };
  const tags = showAll ? vm.tags : vm.tags.slice(0, vm.visibleTagCount);

  return (
    <div style={ROOT}>
      <AdminNav active="leads" counts={{ needs: 5 }} />
      <main style={MAIN}>
        <ModalSurface
          surface="admin"
          eyebrow={t("typeDetails.eyebrow")}
          title={vm.name}
          style={{ maxWidth: 720 }}
          footer={
            <>
              <Button
                size="admin-34"
                variant="secondary"
                href="#industry"
                onClick={onBack ? handle(onBack) : undefined}
              >
                {t("typeDetails.back")}
              </Button>
              <Button
                size="admin-40"
                href="#campaign"
                onClick={onFind ? handle(() => onFind([...picked])) : undefined}
              >
                {t("typeDetails.find")}
              </Button>
            </>
          }
        >
          <div style={INTRO}>
            <div style={PHOTO}>
              <SpritePhoto sheet="businessTypes" cell={vm.photo} />
            </div>
            <span style={DESCRIPTION}>{vm.description}</span>
          </div>
          {/* The board draws these names, "Find this type in" and "Also try" as the same toggle pills (aria-pressed buttons).
              The library has no pill that is a plain button or link, so they keep the toggle look and role. The names
              here are display only: pressing one does nothing. The other two groups call a handler and never stay on. */}
          <Section label={t("typeDetails.aliases")}>
            {vm.aliases.map((name) => (
              <ChoicePill
                key={name}
                surface="admin"
                selected={false}
                onChange={() => {}}
              >
                {name}
              </ChoicePill>
            ))}
          </Section>
          <Section label={t("typeDetails.tags")}>
            {tags.map((tag) => {
              const on = picked.includes(tag);
              return (
                <ChoicePill
                  key={tag}
                  surface="admin"
                  selected={on}
                  disabled={!on && full}
                  onChange={() => toggle(tag)}
                >
                  {tag}
                </ChoicePill>
              );
            })}
            {showAll || vm.tags.length <= vm.visibleTagCount ? null : (
              <ChoicePill
                surface="admin"
                selected={false}
                onChange={() => {
                  setState({ ...local, showAll: true });
                  onShowAllTags?.();
                }}
              >
                {t("typeDetails.showAll", { count: vm.tags.length })}
              </ChoicePill>
            )}
          </Section>
          <Section label={t("typeDetails.findIn")}>
            {vm.findIn.map((name) => (
              <ChoicePill
                key={name}
                surface="admin"
                selected={false}
                onChange={() => onIndustry?.(name)}
              >
                {name}
              </ChoicePill>
            ))}
          </Section>
          <Section label={t("typeDetails.alsoTry")}>
            {vm.alsoTry.map((name) => (
              <ChoicePill
                key={name}
                surface="admin"
                selected={false}
                onChange={() => onAlsoTry?.(name)}
              >
                {name}
              </ChoicePill>
            ))}
          </Section>
        </ModalSurface>
      </main>
    </div>
  );
}
