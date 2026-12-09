// Type-level test, checked by `pnpm -C desktop typecheck` (and so by CI): a stop list row never carries a full phone
// number. If someone adds a field to StopRowVm (number, phone, msisdn, e164 ...), `Equal` stops being true and the
// type check fails here.
import type { StopListVm, StopRowVm } from "./StopList.vm.ts";

type Equal<A, B> =
  (<T>() => T extends A ? 1 : 2) extends <T>() => T extends B ? 1 : 2
    ? true
    : false;
type Expect<T extends true> = T;

/** The only fields a stop row may have. Add one here on purpose, in review, never by accident. */
type AllowedStopRowFields =
  | "id"
  | "business"
  | "endingDigits"
  | "said"
  | "when"
  | "campaign";

export type StopRowHasOnlyAllowedFields = Expect<
  Equal<keyof StopRowVm, AllowedStopRowFields>
>;
export type EndingDigitsIsText = Expect<
  Equal<StopRowVm["endingDigits"], string>
>;
export type RowsAreStopRows = Expect<Equal<StopListVm["rows"], StopRowVm[]>>;
