import type { TeamFrameVm } from "./TeamFrame.tsx";

/**
 * My photo (entrepreneur/MyPhoto), from GET /api/ss/team/me. Until she has a photo the board shows her initials
 * in the round tile; a photo file she picks is checked here and only then handed to the wiring to upload.
 */
export type MyPhotoVm = {
  frame: TeamFrameVm;
  /** Her initials for the tile before she has a photo ("TM"). */
  initials: string;
  hasPhoto: boolean;
};

/** The largest photo she can use, in bytes: 5 MB. */
export const MAX_PHOTO_BYTES = 5 * 1024 * 1024;

/**
 * What is wrong with a picked file, if anything: too big, or not an image at all. `null` is a usable photo.
 * The size is the file's own size as the browser reports it; nothing is read from it here.
 */
export function photoFileError(file: {
  size: number;
  type: string;
}): "tooBig" | "notImage" | null {
  if (file.size > MAX_PHOTO_BYTES) return "tooBig";
  if (!file.type.startsWith("image/")) return "notImage";
  return null;
}
