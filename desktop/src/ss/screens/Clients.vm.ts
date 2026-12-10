import type { AddOnId, BroughtInVm, PageVm, PaymentVm } from "./keeping.ts";

// The view model of the Clients list (admin/Clients): the filter chips with their counts, the page of clients and the pager.

/** The filter chips, in the order the board draws them. */
export type ClientsFilterId =
  | "all"
  | "plan500"
  | "plan1500"
  | "addOn"
  | "paymentProblem"
  | "cancelling";

export const CLIENTS_FILTERS: readonly ClientsFilterId[] = [
  "all",
  "plan500",
  "plan1500",
  "addOn",
  "paymentProblem",
  "cancelling",
];

/** The three drop-downs beside the search box. */
export type ClientsDropdown = "trade" | "area" | "broughtIn";

export type ClientRowVm = {
  id: string;
  /** The business name, a proper name from the data. */
  name: string;
  /** "Beauty salon" and "Soweto": the line under the name reads "Beauty salon, Soweto". */
  trade: string;
  area: string;
  /** The plan's price in whole cents, or null when the admin may not see money (the cell stays empty). */
  planCents: number | null;
  addOns: AddOnId[];
  /** What the client pays a month, whole cents; null like `planCents`. */
  paysCents: number | null;
  payment: PaymentVm;
  /** "Sat 5 Dec", "Today", "October": counted by the server in Africa/Johannesburg, written as the board writes it. */
  joined: string;
  broughtIn: BroughtInVm;
};

export type ClientsVm = {
  /** The red count on the "Needs a person" nav row. */
  needsCount: number;
  /** The chip that is on. */
  filter: ClientsFilterId;
  /** How many clients each chip holds. */
  counts: Record<ClientsFilterId, number>;
  search: string;
  /** The chosen value of each drop-down, or none for its own name ("Trade"). */
  filters: { trade?: string; area?: string; broughtIn?: string };
  rows: ClientRowVm[];
  page: PageVm;
};
