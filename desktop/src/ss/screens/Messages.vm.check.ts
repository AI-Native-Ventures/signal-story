// A type test, run by `pnpm -C desktop typecheck`: the thread an entrepreneur sees must never carry a phone number.
// If `EntrepreneurThreadVm` (or anything inside it) gains a field called `ownerNumber`, `waId`, `phone`, or any name
// with "number", "phone" or "waId" in it (any case), this file stops compiling. Free text is not checked here: the
// server replaces numbers in a message body with "[number hidden]", and that is the real defence for text.
import type { EntrepreneurThreadVm, ThreadVm } from "./Messages.vm.ts";

/** Every property name anywhere inside `T`, however deep (objects, arrays, unions). */
type DeepKeys<T> = T extends readonly (infer Item)[]
  ? DeepKeys<Item>
  : T extends object
    ? { [K in keyof T & string]: K | DeepKeys<T[K]> }[keyof T & string]
    : never;

/** The names that look like a phone number: contain "number", "phone" or "waid", in any case. */
type NumberLike<K> = K extends string
  ? Lowercase<K> extends
      | `${string}number${string}`
      | `${string}phone${string}`
      | `${string}waid${string}`
    ? K
    : never
  : never;

type Expect<T extends true> = T;

// The entrepreneur thread has no number-like field at any depth.
export type EntrepreneurThreadHasNoNumber = Expect<
  [NumberLike<DeepKeys<EntrepreneurThreadVm>>] extends [never] ? true : false
>;

// Positive controls: the guard sees each spelling, so it cannot pass by looking at nothing.
export type SeesOwnerNumber = Expect<
  "ownerNumber" extends NumberLike<DeepKeys<ThreadVm>> ? true : false
>;
export type SeesWaId = Expect<
  "waId" extends NumberLike<DeepKeys<{ rows: { waId: string }[] }>>
    ? true
    : false
>;
export type SeesPhone = Expect<
  "phone" extends NumberLike<DeepKeys<{ a: { b: { phone: string } } }>>
    ? true
    : false
>;
export type SeesAnyCase = Expect<
  "WhatsAppNumber" extends NumberLike<DeepKeys<{ WhatsAppNumber: string }>>
    ? true
    : false
>;
