import type { TeamFrameVm } from "./TeamFrame.tsx";

/**
 * Change my number (entrepreneur/ChangeNumber): the number she has now and the new WhatsApp number she wants.
 * Send the code posts the new number; the server sends a code to it and the next screen asks for it.
 */
export type ChangeNumberVm = {
  frame: TeamFrameVm;
  currentNumber: string;
  newNumber: string;
};

/** What Send the code posts to POST /api/ss/team/me/number/code. */
export type ChangeNumberSend = { currentNumber: string; newNumber: string };
