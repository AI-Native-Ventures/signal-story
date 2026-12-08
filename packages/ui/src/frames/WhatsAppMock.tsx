import type { ReactNode } from "react";
import { Brand } from "../shells/Brand.tsx";
import { IconTile } from "../status/IconTile.tsx";

export type WhatsAppMockProps = {
  /** The business name in the header. */
  name: string;
  /** The line under the name. */
  status: string;
  /** The round picture of the business, drawn in a white circle. Defaults to the Signal Story logo mark. */
  logo?: ReactNode;
  /**
   * What the mock says, in one sentence, for screen readers. The mock is a picture of a message, so it is one image
   * with this text and nothing inside it is read or focused.
   */
  alternative: string;
  /** The chat: `WhatsAppDate` and `WhatsAppBubble`s. */
  children: ReactNode;
};

/** The header of the mock: the business's circle and name on WhatsApp green. */
export function WhatsAppHeader({ name, status, logo = <Brand wordmark={false} /> }: Pick<WhatsAppMockProps, "name" | "status" | "logo">) {
  return (
    <div className="ss-wa__header">
      <IconTile size={40} tone="white">
        {logo}
      </IconTile>
      <span className="ss-wa__who">
        <span className="ss-wa__name">{name}</span>
        <span className="ss-wa__status">{status}</span>
      </span>
    </div>
  );
}

/**
 * An illustration of a WhatsApp message from the business, so a person knows what to look for on their phone: the
 * green header, the chat wallpaper and the bubbles. It is not part of the app and not interactive. It fills the
 * height its parent gives it.
 */
export function WhatsAppMock({ name, status, logo, alternative, children }: WhatsAppMockProps) {
  return (
    <div className="ss-wa" role="img" aria-label={alternative}>
      <WhatsAppHeader name={name} status={status} logo={logo} />
      <div className="ss-wa__wallpaper">{children}</div>
    </div>
  );
}

/** The small day label in the middle of the chat ("Today"). */
export function WhatsAppDate({ children }: { children: ReactNode }) {
  return <span className="ss-wa-date">{children}</span>;
}

export type WhatsAppBubblePicture = {
  src: string;
  /** What the picture shows, for a screen reader. */
  alt: string;
};

export type WhatsAppBubbleProps = {
  /** them: the business's message, white, with its time. me: the person's reply, green. */
  from?: "them" | "me";
  /** A picture across the top of the message (them only), as wide as the text and 150 high, cropped from the top. */
  picture?: WhatsAppBubblePicture;
  /** The time under the message (them only). */
  time?: string;
  /** A link-like row under the message, for example "Open my messages" (them only). It is drawn, not a link. */
  action?: ReactNode;
  children: ReactNode;
};

/** One bubble of the chat. */
export function WhatsAppBubble({ from = "them", picture, time, action, children }: WhatsAppBubbleProps) {
  return (
    <div className="ss-wa-bubble" data-from={from}>
      {from === "them" && picture !== undefined ? (
        <img className="ss-wa-bubble__picture" src={picture.src} alt={picture.alt} draggable={false} />
      ) : null}
      <span className="ss-wa-bubble__text">{children}</span>
      {from === "them" && time !== undefined ? <span className="ss-wa-bubble__time">{time}</span> : null}
      {from === "them" && action !== undefined ? <span className="ss-wa-bubble__action">{action}</span> : null}
    </div>
  );
}
