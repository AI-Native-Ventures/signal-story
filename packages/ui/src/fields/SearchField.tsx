import { Icon } from "../icons/Icon.tsx";
import { FieldSpinner, type PreviewState } from "./FieldShell.tsx";

export type SearchFieldProps = {
  /** Accessible name for the input, for example "Search clients". */
  ariaLabel: string;
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  disabled?: boolean;
  /** Shows the ring in place of the search icon and sets `aria-busy`. */
  loading?: boolean;
  /** Fixed input width in px. Without it the input fills the row. */
  inputWidth?: number;
  id?: string;
  previewState?: PreviewState;
};

/**
 * The admin search field: a 36 high hairline box with the search icon and a borderless input.
 * The box takes the focus ring, because the input inside has none of its own.
 */
export function SearchField({
  ariaLabel,
  value,
  onChange,
  placeholder,
  disabled,
  loading,
  inputWidth,
  id,
  previewState,
}: SearchFieldProps) {
  return (
    <label
      className="ss-search-field"
      aria-disabled={disabled ? true : undefined}
      aria-busy={loading ? true : undefined}
      data-preview={previewState}
    >
      {loading ? (
        <FieldSpinner />
      ) : (
        <span className="ss-search-field__icon">
          <Icon name="search" size={16} />
        </span>
      )}
      <input
        id={id}
        className="ss-search-field__input"
        type="search"
        value={value}
        placeholder={placeholder}
        disabled={disabled}
        aria-label={ariaLabel}
        style={inputWidth === undefined ? undefined : { width: `${inputWidth / 16}rem`, flex: "none" }}
        onChange={(event) => onChange(event.target.value)}
      />
    </label>
  );
}
