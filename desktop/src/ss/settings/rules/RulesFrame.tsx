import { t } from "@signal-story/i18n";
import { Card, SettingsLayout } from "@signal-story/ui";
import { useEffect, useRef, useState } from "react";
import { UnsavedBar } from "../../screens/UnsavedBar.tsx";
import type { RulesPatch } from "./RulesTimersScreen.vm.ts";
import { type RulesSection, orderSections } from "./sections.ts";
import { SectionInvalid } from "./useSectionDraft.ts";

// The page frame of Settings, Rules and timers: the Settings layout, one card per section in board order and one unsaved
// bar for all of them. It knows nothing about a section's fields: it asks each for `dirty`, `save`, `undo` and `render`.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type RulesFrameProps = {
  sections: readonly RulesSection[];
  /** The bar shows on first paint (the board draws it). The first edit, Undo or Save hands over to the sections. */
  unsaved?: boolean;
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  /**
   * Called once per Save press with the patch of every dirty section joined, or not at all when a field shows an error.
   * Resolve when the writes are done; reject to refuse the press: every edit stays in its draft. The wired route writes
   * section by section, so a rejected press may already have saved some sections; their drafts rebase onto the new saved
   * values and only the refused sections stay unsaved. With no `onSave` nothing can be saved, so a Save with edits is
   * refused.
   */
  onSave?: (patch: RulesPatch) => Promise<void> | void;
  /** Called after Undo has asked every section to undo. */
  onUndo?: () => void;
};

export function RulesFrame({
  sections,
  unsaved = false,
  needsCount,
  onSave,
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
      // The dirty sections as they were when Save was clicked. Each is asked once, in board order, for its patch, and the
      // patch is collected whole before anything is sent: a field with an error in any of them means nothing is sent.
      const todo = ordered.filter((s) => s.dirty());
      const patch: RulesPatch = {};
      for (const section of todo) {
        try {
          Object.assign(patch, section.save());
        } catch (error) {
          // A field with an error is the person's to fix. Anything else is a bug in the section: say so, and send nothing.
          if (!(error instanceof SectionInvalid))
            console.error(
              `Rules and timers: ${section.key} could not save`,
              error,
            );
          refused = true;
        }
      }
      if (!refused && todo.length > 0) {
        try {
          if (!onSave) throw new Error("onSave is not connected");
          if (Object.keys(patch).length > 0) await onSave(patch);
          for (const section of todo) section.settle();
        } catch (error) {
          refused = true;
          for (const section of todo) section.refuse(error);
        }
      }
    } finally {
      running.current = false;
      setSaving(false);
    }
    if (refused) {
      setFailed(true);
      setFocusAsk((n) => n + 1);
    } else setForced(false);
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
