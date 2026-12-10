// The view model of the Invite dialog (admin/Invite): the three fields and the two switches, the apply link, and the red
// count in the nav. Plain data.

export type InviteDraft = {
  name: string;
  whatsapp: string;
  area: string;
  /** Skip the voice note: the person goes straight to the agreement. Off unless the admin turns it on. */
  skipVoiceNote: boolean;
  /** Skip the waiting list: the person is invited even when there is no room. Off unless the admin turns it on. */
  skipWaitingList: boolean;
};

export type InviteVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  draft: InviteDraft;
  /** "signalstory.co.za/join" */
  applyLink: string;
};

/** A new invite: nothing filled in, both switches off. */
export function emptyDraft(): InviteDraft {
  return {
    name: "",
    whatsapp: "",
    area: "",
    skipVoiceNote: false,
    skipWaitingList: false,
  };
}

/** An invite can go once it has a name and a number. The area and the switches are optional. */
export function canSend(draft: InviteDraft): boolean {
  return draft.name.trim() !== "" && draft.whatsapp.trim() !== "";
}
