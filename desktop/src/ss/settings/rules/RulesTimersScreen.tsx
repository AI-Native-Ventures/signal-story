import { RulesFrame } from "./RulesFrame.tsx";
import type { RulesPatch, RulesTimersVm } from "./RulesTimersScreen.vm.ts";
import { RULES_SECTION_HOOKS, type RulesSection } from "./sections.ts";

// admin/SettingsRules: Settings, Rules and timers. The frame draws whatever sections sections.ts lists.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type RulesTimersScreenProps = {
  vm: RulesTimersVm;
  /**
   * Called once per Save press, with every changed section in one patch (for example
   * `{ quiet: { quietHours: 48 }, sending: { newChatsPerDay: 25 } }`), and not at all while a field shows an error. It is one
   * write: all of it is saved or none of it, and every edit stays until it is. Without it a Save with edits is refused.
   * Reject with a `SettingsSaveError` to show the server's message under each field it names (the field names are the
   * VM's, except the sending hours, which are `start` and `end`); any other rejection shows "Your changes were not saved.
   * Try again." in the bar. A refusal saves nothing and every edit stays.
   */
  onSave?: (patch: RulesPatch) => Promise<void> | void;
  /** Called after Undo has put every section back. */
  onUndo?: () => void;
};

export type { RulesPatch };

/** Settings, Rules and timers. */
export function RulesTimersScreen({
  vm,
  onSave,
  onUndo,
}: RulesTimersScreenProps) {
  // RULES_SECTION_HOOKS never changes, so the hooks below run in the same order on every render.
  const sections: RulesSection[] = RULES_SECTION_HOOKS.map((useSection) =>
    // biome-ignore lint/correctness/useHookAtTopLevel: the list is a constant, so every render calls the same hooks in the same order
    useSection({ vm }),
  );
  return (
    <RulesFrame
      sections={sections}
      unsaved={vm.unsaved}
      onSave={onSave}
      needsCount={vm.needsCount}
      onUndo={onUndo}
    />
  );
}
