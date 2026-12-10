import type { ReactNode } from "react";

// The shape of one card of a Settings page that is made of sections (Rules and timers, Commission and billing). A frame
// asks each section for `dirty`, `save`, `undo` and `render`, draws the card and its title, and owns the one unsaved bar.
// `RulesSection` (settings/rules/sections.ts) is this type with `RulesPatch` as its patch.

export type SettingsSection<Patch> = {
  key: string;
  title: string;
  /** Board order: 1 first. */
  order: number;
  dirty(): boolean;
  /**
   * Checks the fields and returns this section's part of the patch. Sends nothing. Throws `SectionInvalid` when a field
   * shows an error: the frame then sends nothing at all.
   */
  save(): Patch;
  /** The one write for this press succeeded: what `save` returned is now the saved copy. */
  settle(): void;
  /** The one write for this press was refused: keep every edit, and show the server's message under the fields it names. */
  refuse(error: unknown): void;
  undo(): void;
  /** The section's body (the frame draws the card and its title). */
  render(): ReactNode;
};
