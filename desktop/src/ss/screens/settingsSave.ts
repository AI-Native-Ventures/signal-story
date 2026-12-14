/** Field errors from the server, by setting key (`windowStart`, `gapMinutes`, `numbers.<id>.newChatsPerDay`, ...). */
export type SettingsFieldErrors = Record<string, string>;

/**
 * What a Settings screen's `onSave` rejects with when the server refuses a change (a 422 with one message per field).
 * The screen keeps the draft and the bar and shows each message under its field.
 */
export class SettingsSaveError extends Error {
  readonly fieldErrors: SettingsFieldErrors;
  /**
   * Another failure from the same press that no field can show (a section the relay could not
   * save at all), kept attached so a press with both kinds of failure surfaces both.
   */
  readonly cause?: unknown;
  constructor(
    fieldErrors: SettingsFieldErrors,
    message = "Settings not saved",
    cause?: unknown,
  ) {
    super(message);
    this.name = "SettingsSaveError";
    this.fieldErrors = fieldErrors;
    if (cause !== undefined) this.cause = cause;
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

/** True when the server refused the change because the person's role may not make it (a 403). */
export function isForbiddenError(error: unknown): boolean {
  return (error as { status?: unknown } | null)?.status === 403;
}
