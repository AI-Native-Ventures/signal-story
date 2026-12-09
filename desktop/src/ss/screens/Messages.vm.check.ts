// A type test, run by `pnpm -C desktop typecheck`: the thread an entrepreneur sees must never carry the owner's number.
// If `EntrepreneurThreadVm` (or anything inside it) gains a field called `ownerNumber`, this file stops compiling.
import type { EntrepreneurThreadVm, ThreadVm } from "./Messages.vm.ts";

/** True when `Key` is a property name anywhere inside `T`, however deep (objects, arrays, unions). */
type HasKeyDeep<T, Key extends string> = T extends readonly (infer Item)[]
  ? HasKeyDeep<Item, Key>
  : T extends object
    ? Key extends keyof T
      ? true
      : true extends { [K in keyof T]: HasKeyDeep<T[K], Key> }[keyof T]
        ? true
        : false
    : false;

type Expect<T extends true> = T;

// The entrepreneur thread has no ownerNumber at any depth.
export type EntrepreneurThreadHasNoNumber = Expect<
  HasKeyDeep<EntrepreneurThreadVm, "ownerNumber"> extends false ? true : false
>;

// The check itself works: the admin thread does have it (so the helper can see a field when there is one).
export type AdminThreadHasTheNumber = Expect<
  HasKeyDeep<ThreadVm, "ownerNumber">
>;
