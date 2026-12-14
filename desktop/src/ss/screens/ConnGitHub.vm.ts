import {
  type ConnDetailStatus,
  type ConnPage,
  type ConnectionRowLike,
  connDetailStatus,
  detailText,
} from "./ConnDetail.vm.ts";

/** One change an agent saved to a website, as the "Latest changes" table lists it. */
export type GithubChange = {
  id: string;
  /** The website's store name, for example `corner-bakery`. */
  website: string;
  /** What changed, in words. */
  change: string;
  /** Which agent made it. */
  by: string;
  /** When, already in Africa/Johannesburg words ("Today 09:53", "Yesterday", "5 December"). */
  when: string;
};

/**
 * Settings, Connections, GitHub. Everything about websites and changes arrives only once those exist (a later phase); until
 * then the page shows the organisation and how the account is doing.
 */
export type ConnGitHubVm = {
  needsCount?: number;
  status: ConnDetailStatus;
  /** Why the account needs a person: the last check's failure code. */
  errorCode?: string;
  /** The GitHub organisation the websites are kept in. */
  org: string;
  /** The test repository made when the account was connected, shown so an admin can find it. */
  testRepo?: string;
  websites?: { total: number; live: number; previews: number };
  changesThisWeek?: number;
  rolledBack?: number;
  changes?: ConnPage & { rows: GithubChange[] };
};

/**
 * The page's view model from the connection's row. The check's detail names the organisation and the test repository; the
 * website figures are left out until the websites exist.
 */
export function connGitHubVmFromRow(
  row: ConnectionRowLike,
  needsCount?: number,
): ConnGitHubVm {
  const testRepo = detailText(row.detail, "testRepo");
  return {
    ...(needsCount ? { needsCount } : {}),
    status: connDetailStatus(row.status),
    ...(row.lastErrorCode ? { errorCode: row.lastErrorCode } : {}),
    org: detailText(row.detail, "org") ?? "",
    ...(testRepo ? { testRepo } : {}),
  };
}
