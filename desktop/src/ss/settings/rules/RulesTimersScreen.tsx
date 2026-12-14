import { RulesFrame } from "./RulesFrame.tsx";
import type { RulesPatch, RulesTimersVm } from "./RulesTimersScreen.vm.ts";
import {
  RULES_SECTION_HOOKS,
  type RulesSection,
  type RulesSectionHook,
} from "./sections.ts";

// admin/SettingsRules: Settings, Rules and timers. The frame draws whatever sections sections.ts lists.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type RulesTimersScreenProps = {
  vm: RulesTimersVm;
  /**
   * Called once per Save press, with every changed section in one patch (for example
   * `{ quiet: { quietHours: 48 }, sending: { newChatsPerDay: 25 } }`), and not at all while a field shows an error.
   * The wired route writes section by section (there is no relay endpoint that writes all five at once, and the sending
   * caps are per number), so a press can save some sections and refuse others: a section that went through stays saved,
   * a refused section keeps its edits and shows its error. Within Sending the hours and the caps are separate writes
   * too, so half of Sending can save while the other half is refused; the section then stays unsaved until a later Save
   * writes the rest. Without `onSave` a Save with edits is refused.
   * Reject with a `SettingsSaveError` to show the server's message under each field it names (the field names are the
   * VM's, except the sending hours, which are `start` and `end`); any other rejection shows "Your changes were not saved.
   * Try again." in the bar.
   */
  onSave?: (patch: RulesPatch) => Promise<void> | void;
  /** Called after Undo has put every section back. */
  onUndo?: () => void;
  /**
   * The sections to draw, in any order (the frame sorts them). Default: all five. The wired page passes the sections its
   * relay can serve (mountSections.ts). The list must not change while the screen is mounted: the hooks run in list order.
   */
  sectionHooks?: readonly RulesSectionHook[];
};

export type { RulesPatch };

/** Settings, Rules and timers. */
export function RulesTimersScreen({
  vm,
  onSave,
  onUndo,
  sectionHooks = RULES_SECTION_HOOKS,
}: RulesTimersScreenProps) {
  // The list is fixed for as long as the screen is mounted, so the hooks below run in the same order on every render.
  const sections: RulesSection[] = sectionHooks.map((useSection) =>
    // biome-ignore lint/correctness/useHookAtTopLevel: the list is fixed while mounted, so every render calls the same hooks in the same order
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
