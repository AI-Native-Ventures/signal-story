import { t } from "@signal-story/i18n";
import { Card, SettingsLayout } from "@signal-story/ui";
import { useEffect, useRef, useState } from "react";
import { UnsavedBar } from "../../screens/UnsavedBar.tsx";
import { type RulesSection, orderSections } from "./sections.ts";

// The page frame of Settings, Rules and timers: the Settings layout, one card per section in board order and one unsaved
// bar for all of them. It knows nothing about a section's fields: it asks each for `dirty`, `save`, `undo` and `render`.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type RulesFrameProps = {
  sections: readonly RulesSection[];
  /** The bar shows on first paint (the board draws it). The first edit, Undo or Save hands over to the sections. */
  unsaved?: boolean;
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  /** Called after Undo has asked every section to undo. */
  onUndo?: () => void;
};

export function RulesFrame({
  sections,
  unsaved = false,
  needsCount,
  onUndo,
}: RulesFrameProps) {
  const ordered = orderSections(sections);
  const anyDirty = ordered.some((s) => s.dirty());
  const [forced, setForced] = useState(unsaved);
  const [saving, setSaving] = useState(false);
  const [failed, setFailed] = useState(false);
  const [focusAsk, setFocusAsk] = useState(0);
  const body = useRef<HTMLDivElement>(null);
  const running = useRef(false);

  // The model's bar gives way to the sections as soon as one has an edit.
  if (forced && anyDirty) setForced(false);

  // A refused Save moves focus to the first field that shows an error (board order = page order).
  useEffect(() => {
    if (focusAsk === 0) return;
    body.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
  }, [focusAsk]);

  const save = async () => {
    if (running.current) return;
    running.current = true;
    setSaving(true);
    setFailed(false);
    let refused = false;
    try {
      // The dirty sections as they were when Save was clicked: each is saved once, in board order. A section that fails
      // does not stop the next, and keeps its own edit.
      for (const section of ordered.filter((s) => s.dirty())) {
        try {
          await section.save();
        } catch {
          refused = true;
        }
      }
    } finally {
      running.current = false;
      setSaving(false);
    }
    setForced(false);
    if (refused) {
      setFailed(true);
      setFocusAsk((n) => n + 1);
    }
  };

  const undo = () => {
    for (const section of ordered) section.undo();
    setForced(false);
    setFailed(false);
    onUndo?.();
  };

  return (
    <SettingsLayout
      active="rules"
      counts={needsCount ? { needs: needsCount } : undefined}
      heading={t("p6.rules.title")}
      after={
        forced || anyDirty || failed ? (
          <UnsavedBar
            saving={saving}
            failed={failed}
            onUndo={undo}
            onSave={() => void save()}
          />
        ) : undefined
      }
    >
      <div ref={body} style={{ display: "contents" }}>
        {ordered.map((section) => (
          <Card key={section.key} title={section.title}>
            {section.render()}
          </Card>
        ))}
      </div>
    </SettingsLayout>
  );
}
