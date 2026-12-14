// Page width per surface, read by the harness page (ss-harness.tsx, in a browser) and by the check (ss-screen-checks.ts,
// in Node), so it has no imports. Admin boards are 1440 wide, phone boards (client, entrepreneur) 390.
export const WIDTHS: Record<string, number> = {
  admin: 1440,
  client: 390,
  entrepreneur: 390,
};
