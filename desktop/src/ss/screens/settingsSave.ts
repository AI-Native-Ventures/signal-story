/** Field errors from the server, by setting key (`windowStart`, `gapMinutes`, `numbers.<id>.newChatsPerDay`, ...). */
export type SettingsFieldErrors = Record<string, string>;

/**
 * What a Settings screen's `onSave` rejects with when the server refuses a change (a 422 with one message per field).
 * The screen keeps the draft and the bar and shows each message under its field.
 */
export class SettingsSaveError extends Error {
  readonly fieldErrors: SettingsFieldErrors;
  constructor(
    fieldErrors: SettingsFieldErrors,
    message = "Settings not saved",
  ) {
    super(message);
    this.name = "SettingsSaveError";
    this.fieldErrors = fieldErrors;
  }
}

/** The field errors a rejection carries, or none (a network failure, a 500). */
export function fieldErrorsOf(error: unknown): SettingsFieldErrors {
  const raw = (error as { fieldErrors?: unknown } | null)?.fieldErrors;
  if (raw === null || typeof raw !== "object") return {};
  return Object.fromEntries(
    Object.entries(raw).filter(
      (entry): entry is [string, string] => typeof entry[1] === "string",
    ),
  );
}
