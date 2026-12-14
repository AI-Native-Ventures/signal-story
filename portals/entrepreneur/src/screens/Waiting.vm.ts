/**
 * The waiting list page (board entrepreneur/Waiting): the person is good, there is no room yet. The position is the
 * server's (GET /api/ss/team/apply/status), one for the first in line.
 */
export type WaitingVm = {
  /** The person's name as it shows at the top right, for example "Nandi P.". */
  name: string;
  /** Their place in line, from 1. */
  position: number;
};
