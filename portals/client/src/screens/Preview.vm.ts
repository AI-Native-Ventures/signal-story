/**
 * The owner's way around the preview: where each link goes. The router (P3-T52) fills them; the screen only draws them as
 * links, so Cmd-click and "open in a new tab" keep working.
 */
export type PreviewLinks = {
  /** The My website tab (the Preview screen). */
  website: string;
  /** The My 7 posts tab (the Posts screen). */
  posts: string;
  /** See the plans (the Plans screen). */
  plans: string;
  /** Change something (the PreviewChange screen). */
  change: string;
  /** Talk to us (the CallBack screen). */
  talk: string;
  /** Not for me (the NotForMe screen). */
  notForMe: string;
};

/**
 * The Preview screen's view model: the first thing a business owner sees after the message, before they have an account.
 * Nothing here needs a sign-in, and nothing says they owe anything yet.
 */
export type PreviewVm = {
  /** The business the website was made for, the grey name in the top bar. */
  businessName: string;
  /** The address of the preview itself. Open my website opens it in a new tab (it is not part of this app). */
  siteUrl: string;
  /** A picture of the new website on a phone, as an address the browser can load. */
  pictureUrl: string;
  /** How many posts were made, for the My 7 posts tab. 0 while they are still being made. */
  postCount: number;
  /** The cheapest plan per month as shown, for example "R500". */
  fromPrice: string;
  links: PreviewLinks;
};
