/**
 * A plain 1px hairline between two groups inside a card (client/Invoice, admin/Payments). It stretches across the
 * column it sits in. Use `HairlineRow` when the line belongs under a row of content instead. It is decoration, so it
 * is hidden from assistive technology and not announced as a separator.
 */
export function Divider() {
  return <hr className="ss-divider" aria-hidden="true" />;
}
