import { Icon } from "../icons/Icon.tsx";
import { Spinner } from "../buttons/Spinner.tsx";
import type { PreviewState } from "./FieldShell.tsx";

/**
 * The heights the admin boards draw: 36 is the approved search cell (Campaign, Clients, Payments), 38 the
 * Industry page, 44 the Main page header, 48 the Lead discovery bar, 56 the page search bar.
 */
export type SearchSize = 36 | 38 | 44 | 48 | 56;

export type SearchFieldProps = {
  /** Accessible name for the input, for example "Search clients". */
  ariaLabel: string;
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  disabled?: boolean;
  /** Shows the ring in place of the search icon and sets `aria-busy`. */
  loading?: boolean;
  /** Height in px, with the look the boards draw at that height. Default 36. */
  size?: SearchSize;
  /** Text after the input, for example "4 results". */
  trailingText?: string;
  /**
   * The trailing text is a status that is announced politely when it changes (a result count). The element stays in the
   * page while the text is empty, so the first count is announced too.
   */
  trailingLive?: boolean;
  /** Fixed input width in px. Without it the input fills the row. */
  inputWidth?: number;
  id?: string;
  previewState?: PreviewState;
};

/**
 * The admin search field: a hairline box with the search icon and a borderless input, 36 high by default
 * and in the four larger looks the boards draw (see `SearchSize`). The box takes the focus ring, because the
 * input inside has none of its own.
 */
export function SearchField({
  ariaLabel,
  value,
  onChange,
  placeholder,
  disabled,
  loading,
  size = 36,
  trailingText,
  trailingLive = false,
  inputWidth,
  id,
  previewState,
}: SearchFieldProps) {
  return (
    <label
      className="ss-search-field"
      aria-disabled={disabled ? true : undefined}
      aria-busy={loading ? true : undefined}
      data-size={size}
      data-preview={previewState}
    >
      {loading ? (
        <Spinner />
      ) : (
        <span className="ss-search-field__icon">
          <Icon name="search" size={size === 56 ? 22 : 16} />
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
      {trailingText || trailingLive ? (
        <span className="ss-search-field__trailing" role={trailingLive ? "status" : undefined}>
          {trailingText}
        </span>
      ) : null}
    </label>
  );
}
