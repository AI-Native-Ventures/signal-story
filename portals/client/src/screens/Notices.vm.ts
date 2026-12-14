/** The switches on the notices page, in the order they are drawn. */
export type NoticeSwitch =
  | "messages"
  | "posts"
  | "payments"
  | "changes"
  | "quiet";

/** The WhatsApp notices screen's view model. */
export type NoticesVm = {
  /** The business, the grey name in the top bar. */
  businessName: string;
  /** Which switches are on. */
  on: Record<NoticeSwitch, boolean>;
  /** Quiet at night starts and ends at these times, as written on the screen (for example "18:00"). */
  quietFrom: string;
  quietTo: string;
};
