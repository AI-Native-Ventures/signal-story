/** The six buckets of the Outreach desk, left to right. */
export type OutreachBucketKey =
  | "next"
  | "sent"
  | "replied"
  | "buildIt"
  | "ignored"
  | "noThanks";

/** What stands on a card's last line, besides its time. The screen words each one. */
export type OutreachCardStatus =
  | "read"
  | "delivered"
  | "answered"
  | "previewBuilding";

/**
 * One business in a bucket. `line` is the business type and place, or the reply it sent (data). `when` is a time or
 * day already written in Africa/Johannesburg ("08:02", "Tomorrow 08:00", "Since Thursday"). `person` is the first name
 * and initial of the admin who owns it (the "Ignored 72 hours" bucket).
 */
export type OutreachCard = {
  id: string;
  name: string;
  line: string;
  when: string;
  status?: OutreachCardStatus;
  person?: string;
};

export type OutreachBucket = {
  key: OutreachBucketKey;
  /** How many businesses the bucket holds in all. The rest past `cards` show as "N more". */
  count: number;
  cards: OutreachCard[];
};

/** One sending number. `startsAt` is the time it starts sending ("08:00"), used by the `startsAt` state. */
export type OutreachNumber = {
  number: number;
  name: string;
  sent: number;
  cap: number;
  state: "capReached" | "startsAt";
  startsAt?: string;
};

export type OutreachVm = {
  /** Sending is paused: the button reads "Resume sending" and a notice says nothing goes out. */
  paused: boolean;
  /** The red count on the "Needs a person" nav item. */
  needsAPerson: number;
  today: {
    sent: number;
    cap: number;
    replied: number;
    buildIt: number;
    /** Whole percent of offers sent that said Build it. */
    buildItPercent: number;
    noThanks: number;
    quality: "green";
  };
  numbers: OutreachNumber[];
  buckets: OutreachBucket[];
};
