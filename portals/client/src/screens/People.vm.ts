/**
 * What a person can do in the app. The owner runs the account; a helper only does posts and photos. The helper limit
 * line ("Posts and photos only") is part of the role definition and the same for every helper, so the screen derives
 * it from the role (client.people.helperCaption), never from per-person data: there is no per-person note field.
 */
export type PersonRole = "owner" | "helper";

export type Person = {
  id: string;
  name: string;
  /** Two letters in the round badge, for example "TM". */
  initials: string;
  /** The number they sign in with, as written (for example "082 555 0142"). */
  phone: string;
  role: PersonRole;
};

/** The Who can sign in screen's view model. */
export type PeopleVm = {
  /** The business, the grey name in the top bar. */
  businessName: string;
  /** Who is looking at the screen. A helper sees the list and nothing to press (gap G6). */
  viewer: PersonRole;
  people: readonly Person[];
};
