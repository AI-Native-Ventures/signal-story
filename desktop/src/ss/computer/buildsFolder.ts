import type { ComputerPlatform, NativeHost } from "./types.ts";

/**
 * The default website builds folder: `~/SignalStory/builds` on macOS, `%USERPROFILE%\SignalStory\builds` on Windows.
 * The `~` and `%USERPROFILE%` forms are what the person reads; `resolveBuildsFolder` turns them into a real path for the shell.
 */
export function defaultBuildsFolder(platform: ComputerPlatform): string {
  return platform === "windows"
    ? "%USERPROFILE%\\SignalStory\\builds"
    : "~/SignalStory/builds";
}

/** The folder as the shell opens it: the home folder written out. A path that is already absolute is left alone. */
export function resolveBuildsFolder(
  folder: string,
  platform: ComputerPlatform,
  homeDir: string,
): string {
  const home = homeDir.replace(/[\\/]+$/, "");
  if (platform === "windows") {
    return folder.replace(/^%USERPROFILE%/i, home);
  }
  return folder === "~" || folder.startsWith("~/")
    ? `${home}${folder.slice(1)}`
    : folder;
}

/** A chosen absolute path shown the short way again when it is inside the home folder ("~/SignalStory/builds"). */
export function displayBuildsFolder(
  folder: string,
  platform: ComputerPlatform,
  homeDir: string,
): string {
  const home = homeDir.replace(/[\\/]+$/, "");
  if (platform === "windows") {
    return folder.toLowerCase().startsWith(`${home.toLowerCase()}\\`)
      ? `%USERPROFILE%${folder.slice(home.length)}`
      : folder;
  }
  return folder.startsWith(`${home}/`)
    ? `~${folder.slice(home.length)}`
    : folder;
}

/** "3.1 GB", "480 MB", "12 KB", "0 B": decimal units, one decimal only for GB. */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "0 B";
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`;
  if (bytes >= 1e6) return `${Math.round(bytes / 1e6)} MB`;
  if (bytes >= 1e3) return `${Math.round(bytes / 1e3)} KB`;
  return `${Math.round(bytes)} B`;
}

/** The relay stores a folder of at most 1024 characters and a size of 0 or more. */
export const MAX_FOLDER_LENGTH = 1024;

export type BuildsFolderInfo = {
  /** As shown and as sent to the relay. */
  folder: string;
  bytes: number;
};

/**
 * The folder and its size, counted by the native host. A folder the host cannot read is reported as 0 bytes rather than
 * stopping the first run: the size is information for the owner, not a condition.
 */
export async function readBuildsFolder(
  host: Pick<NativeHost, "platform" | "homeDir" | "folderSize">,
  folder: string,
): Promise<BuildsFolderInfo> {
  if (folder.length > MAX_FOLDER_LENGTH)
    throw new Error("The folder path is too long.");
  const real = resolveBuildsFolder(folder, host.platform, host.homeDir);
  let bytes = 0;
  try {
    const counted = await host.folderSize(real);
    if (Number.isFinite(counted) && counted >= 0) bytes = Math.floor(counted);
  } catch {
    bytes = 0;
  }
  return { folder, bytes };
}
