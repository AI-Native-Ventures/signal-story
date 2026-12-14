/**
 * The Roles screen's view model: the role by permission matrix, as the relay serves it (`GET /api/ss/roles`, read from
 * `Role::allows`) and worded for display by the page that loads it. The screen holds no matrix of its own.
 */
export type RolesVm = {
  /** The red count on "Needs a person" in the nav. */
  needsCount?: number;
  /** The columns, in the relay's order: "Everything", "Run the day, not money", "See money only". */
  roles: { id: string; label: string }[];
  /** The rows, in the relay's order. */
  permissions: { id: string; label: string }[];
  /** `allows[role][permission]`: this role may do this. A missing entry means no. */
  allows: Record<string, Record<string, boolean>>;
};
