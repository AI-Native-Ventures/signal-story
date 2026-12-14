import type { TeamFrameVm } from "./TeamFrame.tsx";

/**
 * Where we pay you (entrepreneur/Payout): the full payout details she fills in before her first payout.
 * The view model is a discriminated union on `state`, so the saved state cannot carry a full account number:
 * the server seals the full number and does not send it back, and the saved view holds only the bank and the
 * last 4 characters. Only the form state holds form fields, including the account number she typed.
 */
export type PayoutVm =
  | {
      state: "form";
      frame: TeamFrameVm;
      /** The form's starting values, as the server pre-fills them. */
      name: string;
      idNumber: string;
      bank: string;
      accountNumber: string;
      /** The banks she can choose from, as names: the bank dropdown's options. */
      banks: string[];
    }
  | {
      state: "saved";
      frame: TeamFrameVm;
      /** What is saved: the bank and the account's last 4 only. There is no account number field to leak. */
      saved: { bank: string; last4: string };
    };

/** What Save posts to PUT /api/ss/team/payout-details. */
export type PayoutSend = {
  nameOnId: string;
  idNumber: string;
  bank: string;
  accountNumber: string;
};

/** An ID number is 13 digits and nothing else (surrounding spaces are trimmed, as the send path trims). */
export function isValidIdNumber(value: string): boolean {
  return /^\d{13}$/.test(value.trim());
}

/** Can the details be saved as they stand? Every field is required, and the ID number is 13 digits. */
export function canSavePayout(fields: PayoutSend): boolean {
  return (
    fields.nameOnId.trim() !== "" &&
    isValidIdNumber(fields.idNumber) &&
    fields.bank.trim() !== "" &&
    fields.accountNumber.trim() !== ""
  );
}
