import { t } from "@signal-story/i18n";

/**
 * A line with a count that says "1 client" and "3 clients". `key` is the plural line; the singular line has the same key with
 * `One` on the end ("p4.revenue.sources.clients" and "p4.revenue.sources.clientsOne"). The count fills `{count}`.
 */
export function tCount(key: string, count: number): string {
  return t(count === 1 ? `${key}One` : key, { count });
}
