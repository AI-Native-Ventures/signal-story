import type { BriefVm } from "./Brief.vm.ts";

/**
 * The guide topic of one screen, as the help sheet shows it. Every screen has a topic (the same words as the page in the
 * guide), so the help icon in the top bar opens the sheet for whichever screen the person is on.
 */
export type HelpTopicVm = {
  /** The sheet's title, for example "Reading a call brief". */
  title: string;
  /** The steps, in order: a short title and one line each. */
  steps: { id: string; title: string; text: string }[];
  /** The full guide page of this topic. */
  guideHref: string;
};

/**
 * entrepreneur/HelpSheet: the sheet open over the call brief, which is the screen behind it. `brief` is that screen's own
 * view model, so the picture is what a person sees when they tap help on the brief.
 */
export type HelpSheetVm = {
  brief: BriefVm;
  help: HelpTopicVm;
};
