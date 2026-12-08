/**
 * A plain 1px hairline between two groups inside a card (client/Invoice, admin/Payments). It stretches across the
 * column it sits in. Use `HairlineRow` when the line belongs under a row of content instead. A separator is
 * announced as one, so keep them to real breaks between groups.
 */
export function Divider() {
  return <hr className="ss-divider" />;
}
