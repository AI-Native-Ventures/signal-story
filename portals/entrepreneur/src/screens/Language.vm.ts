import type { TeamFrameVm } from "./TeamFrame.tsx";

/**
 * Language (entrepreneur/Language), from GET /api/ss/team/me: her language code and the choices, each named in
 * its own language. Save posts the one picked code.
 */
export type LanguageOption = { code: string; name: string };

export type LanguageVm = {
  frame: TeamFrameVm;
  language: string;
  options: LanguageOption[];
};

/** What Save posts to PUT /api/ss/team/me/language. */
export type LanguageSend = { language: string };
