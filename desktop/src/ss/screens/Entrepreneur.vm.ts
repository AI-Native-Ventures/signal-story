// The view model of one entrepreneur (admin/Entrepreneur): who, five figures, his calls and clients (each one page of a longer
// list), the agreement, his payouts and how to reach him. Plain data. Money is whole cents. `money` is the owner's numbers:
// it is null for someone who runs the day (Run the day), and then no money key exists anywhere in the model.

export type PersonState = "active" | "joining" | "paused";

/** Why a call is with this person. */
export type CallReason = "previewUnopened" | "offerIgnored" | "askedForPerson";

/** The calls list has two views, the way the chips on the board split it. */
export type CallsView = "waiting" | "done";
export const CALLS_VIEWS: readonly CallsView[] = ["waiting", "done"];

export type CallRow = {
  id: string;
  business: string;
  area: string;
  reason: CallReason;
  /** Tries so far, of the most allowed. */
  tries: number;
  triesMax: number;
  /** "3 hours", "1 day", "40 min". Worded by the server. */
  waiting: string;
};

/** One page of a list the server pages by cursor. The caller holds the cursors; the page says where it stands. */
export type PageState = {
  /** 1-based position of the first row on the page. */
  from: number;
  to: number;
  total: number;
  hasPrevious: boolean;
  hasNext: boolean;
};

/** What he did for a client. */
export type PartRole = "brought" | "yesAndPayment" | "payment";

export type ClientRow = {
  id: string;
  business: string;
  area: string;
  /** Absent for someone who runs the day. */
  money?: {
    role: PartRole;
    /** His share, in percent: 30 is "30%". */
    percent: number;
    /** When his share is of less than the client pays (an add-on is left out), what it is of. */
    ofCents?: number;
    /** He is also this client's support person. */
    alsoSupport?: boolean;
    /** The add-on the client added, when it is left out of his share ("We post for you alone"). */
    addOn?: string;
    paysCents: number;
    earnsCents: number;
    /** Paid: he was paid for this client. Paused: the client is paused and not paying. */
    status: "paid" | "paused";
  };
};

export type PayoutRow = {
  /** The month, "2026-12". */
  month: string;
  state: "due" | "paid";
  /** The day a due one is paid, "2026-12-31". */
  dueDate?: string;
  cents: number;
};

export type EntrepreneurVm = {
  needsCount: number;
  person: {
    id: string;
    name: string;
    state: PersonState;
    /** "Active", "Paused", "Agreement not signed". The badge beside the name. */
    stateText: string;
    area: string;
    /** As written for people: "072 555 0114". */
    phone: string;
    /** The number for a WhatsApp link: the international digits only, "27725550114". */
    whatsapp: string;
    bankOnFile: boolean;
  };
  tiles: {
    clients: number;
    closesOneIn: number | null;
    waiting: number;
    /** "3 hours". Worded by the server. */
    oldestWaiting: string;
  };
  calls: {
    view: CallsView;
    counts: { waiting: number; done: number };
    rows: CallRow[];
    page: PageState;
  };
  clients: {
    rows: ClientRow[];
    page: PageState;
  };
  /** The day the agreement was signed, "2026-10-12", or null when it is not signed. */
  signedOn: string | null;
  money: EntrepreneurMoney | null;
};

export type EntrepreneurMoney = {
  bringsInCents: number;
  /** What he earns a month, and how it splits. */
  commissionCents: number;
  supportCents: number;
  agreement: {
    /** 10 is "10% for each stage". */
    commissionPercent: number;
    /** Support pay for each client a month. */
    supportPerClientCents: number;
  };
  payouts: PayoutRow[];
};

/** What he earns a month: commission and support together, in whole cents. */
export function earnsCents(money: EntrepreneurMoney): number {
  return money.commissionCents + money.supportCents;
}
