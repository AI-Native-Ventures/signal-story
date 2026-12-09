// The sections of Rules and timers. The frame (RulesFrame.tsx) knows nothing about any one section: it takes a list of
// `RulesSection`s and draws them in board order under one unsaved bar. Each section is made by a hook (it holds its own
// draft). Phase 4 adds "When a payment fails" and "Posts we put up for clients" by replacing the two board crops below
// with its own hooks, one line each.
import type { ReactNode } from "react";
import { useFreePreviewsSection } from "./FreePreviewsSection.tsx";
import { usePaymentFailsCrop, usePostsCrop } from "./BoardCrops.tsx";
import { useQuietSection } from "./QuietSection.tsx";
import type { RulesPatch, RulesTimersVm } from "./RulesTimersScreen.vm.ts";
import { useSendingSection } from "./SendingSection.tsx";

export type RulesSection = {
  /** quiet, payment_fails, posts, sending, free_previews. */
  key: string;
  title: string;
  /** Board order: 1 first. */
  order: number;
  dirty(): boolean;
  /** Sends this section's patch. Rejects when the save did not happen; the section keeps its edit. */
  save(): Promise<void>;
  undo(): void;
  /** The section's body (the frame draws the card and its title). */
  render(): ReactNode;
};

export type RulesSectionContext = {
  vm: RulesTimersVm;
  /** Called once per saved section with that section's patch only. */
  onSave?: (patch: RulesPatch) => Promise<void> | void;
};

export type RulesSectionHook = (context: RulesSectionContext) => RulesSection;

/**
 * The sections the screen draws. A fixed list, so the hooks run in the same order every render. Phase 4 swaps the two crops
 * for its own hooks here.
 */
export const RULES_SECTION_HOOKS: readonly RulesSectionHook[] = [
  useQuietSection,
  usePaymentFailsCrop,
  usePostsCrop,
  useSendingSection,
  useFreePreviewsSection,
];

/** The sections in board order (a copy: the caller's list is not touched). */
export function orderSections<S extends { order: number }>(
  sections: readonly S[],
): S[] {
  return [...sections].sort((a, b) => a.order - b.order);
}

export function sectionTitles(sections: readonly RulesSection[]): string[] {
  return orderSections(sections).map((s) => s.title);
}
