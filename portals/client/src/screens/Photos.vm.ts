/** Most photos in one send. The server enforces the same limit again (Task P4-T28). */
export const MAX_PHOTOS = 10;
/** Biggest photo, in bytes. The server enforces the same limit again (Task P4-T28). */
export const MAX_PHOTO_BYTES = 10_000_000;
/** The photo types we take: JPEG, PNG and HEIC (what an iPhone makes). */
export const PHOTO_TYPES = ["image/jpeg", "image/png", "image/heic"] as const;
/** The file types the pickers offer: the types above, and the extensions for a browser that gives a photo no type. */
export const PHOTO_ACCEPT = [
  ...PHOTO_TYPES,
  ".jpg",
  ".jpeg",
  ".png",
  ".heic",
].join(",");

/** Why a choice of photos was refused. */
export type PhotoProblem = "too_many" | "too_big" | "not_a_photo";

/** What the checks read of a file: a browser `File` has all three. */
export type PhotoFile = { name: string; type: string; size: number };

/** Photos plus a note: what the owner sends. */
export type PhotosSend = { files: File[]; note: string };

/**
 * client/Photos: take or choose photos, add a note, send. The form itself (the chosen photos, the typed note) is the
 * screen's own state; this holds what the app knows: whether a send is on its way or failed.
 */
export type PhotosVm = {
  /** The business name, the grey name in the top bar. */
  business: string;
  /** True while a send is on its way: Send shows its busy look and ignores taps. */
  sending: boolean;
  /** True when the last send failed: a message says so and Send can be tapped again. */
  sendFailed: boolean;
};

const EXTENSION = /\.(jpe?g|png|heic)$/i;

/** True for a JPEG, PNG or HEIC. A browser that gives no type (HEIC on a desktop) is read by its file extension. */
export function isPhoto(file: PhotoFile): boolean {
  if (file.type === "") return EXTENSION.test(file.name);
  return (PHOTO_TYPES as readonly string[]).includes(file.type.toLowerCase());
}

/**
 * The first reason `added` cannot join the `already` chosen photos, or null when they can. A choice is taken whole or not at
 * all, so the owner never has to guess which of their photos were kept. Order: a file that is not a photo, a photo that is
 * too big, then too many photos.
 */
export function checkPhotos(
  already: number,
  added: readonly PhotoFile[],
): PhotoProblem | null {
  if (added.some((file) => !isPhoto(file))) return "not_a_photo";
  if (added.some((file) => file.size > MAX_PHOTO_BYTES)) return "too_big";
  if (already + added.length > MAX_PHOTOS) return "too_many";
  return null;
}

/** Whether Send can act: a photo or a note is enough. */
export function canSendPhotos(
  files: readonly unknown[],
  note: string,
): boolean {
  return files.length > 0 || note.trim() !== "";
}
