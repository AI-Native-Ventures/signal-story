// The view model of Setup, Client accounts (admin/ClientAccounts): three figures and, for each client we post for, whether we
// have access to their Facebook page, Instagram, Google profile and website address.

/** Where one account stands. `notNeeded` is plain text on the board, every other state is a badge. */
export type AccountState =
  | "have"
  | "missing"
  | "notNeeded"
  | "claiming"
  | "pointing"
  | "mustLogIn"
  | "waitingForLogin";

export type AccountRowVm = {
  id: string;
  /** Two letters in the square avatar. */
  initials: string;
  business: string;
  facebook: AccountState;
  instagram: AccountState;
  google: AccountState;
  website: AccountState;
};

export type AccountsVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  tiles: {
    /** Clients we post for. */
    postedFor: number;
    /** Clients with an account we lack, which stops us posting. */
    accessMissing: number;
    googleCareClients: number;
  };
  rows: AccountRowVm[];
};
