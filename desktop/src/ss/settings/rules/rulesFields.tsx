import { t } from "@signal-story/i18n";
import { NumberField, WithUnit } from "@signal-story/ui";

// Shared by the sections of Rules and timers: the number-and-unit field and the checks every section uses.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

/** A whole number from `min` to `max`, as typed. Returns the words under the field, or nothing when it is fine. */
export function countError(text: string, min: number, max: number) {
  const value = text.trim();
  if (!/^\d+$/.test(value)) return t("p6.rules.errors.numbers");
  const n = Number(value);
  if (n < min || n > max) return t("p6.rules.errors.range", { min, max });
  return undefined;
}

export const TIME = /^([01]\d|2[0-3]):[0-5]\d$/;

/** Sending may only narrow the working day: 08:00 to 18:00 (the plan's "Settings added" table). */
export const SENDING_FLOOR = "08:00";
export const SENDING_CEILING = "18:00";

/** The words under the field when `errors` has a message for it. */
export const hasErrors = (errors: Record<string, string | undefined>) =>
  Object.values(errors).some(Boolean);

type QuantityProps = {
  value: string;
  unit?: string;
  /** The field's name for assistive technology: unique on the page. */
  label: string;
  error?: string;
  width?: 64 | 120;
  onChange: (value: string) => void;
};

/** A field with its unit after it ("72 hours"). */
export function Quantity({
  value,
  unit,
  label,
  error,
  width,
  onChange,
}: QuantityProps) {
  return (
    <WithUnit unit={unit}>
      <NumberField
        ariaLabel={label}
        value={value}
        error={error}
        width={width}
        inputMode={width === 120 ? "text" : "numeric"}
        onChange={onChange}
      />
    </WithUnit>
  );
}
