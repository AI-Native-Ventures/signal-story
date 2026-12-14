// The sections of Rules and timers. The frame (RulesFrame.tsx) knows nothing about any one section: it takes a list of
// `RulesSection`s and draws them in board order under one unsaved bar. Each section is made by a hook (it holds its own
// draft). One Save press asks every dirty section for its patch and joins them into one patch for the route, which writes
// section by section: a section that went through stays saved even when another is refused. "When a payment fails" and
// "Posts we put up for clients" are Phase 4's (settings/sections/, P4-T17): one line each below.
import type { ReactNode } from "react";
import { useFreePreviewsSection } from "./FreePreviewsSection.tsx";
import { useQuietSection } from "./QuietSection.tsx";
import type { RulesPatch, RulesTimersVm } from "./RulesTimersScreen.vm.ts";
import { useSendingSection } from "./SendingSection.tsx";
import { usePaymentFailureSection } from "../sections/PaymentFailureSection.tsx";
import { usePostsPolicySection } from "../sections/PostsPolicySection.tsx";

export type RulesSection = {
  /** quiet, payment_fails, posts, sending, free_previews. */
  key: string;
  title: string;
  /** Board order: 1 first. */
  order: number;
  dirty(): boolean;
  /**
   * Checks the fields and returns this section's part of the patch (for example `{ quiet: { quietHours: 48 } }`). Sends
   * nothing. Throws when a field shows an error: the frame then sends nothing at all.
   */
  save(): RulesPatch;
  /** The press resolved: what `save` returned is now the saved copy. */
  settle(): void;
  /** The press was refused: keep every edit, and show the server's message under the fields it names. */
  refuse(error: unknown): void;
  undo(): void;
  /** The section's body (the frame draws the card and its title). */
  render(): ReactNode;
};

export type RulesSectionContext = { vm: RulesTimersVm };

export type RulesSectionHook = (context: RulesSectionContext) => RulesSection;

/** The sections the screen draws. A fixed list, so the hooks run in the same order every render. */
export const RULES_SECTION_HOOKS: readonly RulesSectionHook[] = [
  useQuietSection,
  usePaymentFailureSection,
  usePostsPolicySection,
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
