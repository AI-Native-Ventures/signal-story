// What "Save" and "Copy text" do on a post. They are plain browser work with no words and no state, so a screen can
// hand its own in (a test, or the app later) and the defaults here are what a phone does.

/** The file name a saved picture gets: the last part of its address, or "post.webp" when there is none. */
export function pictureFileName(url: string): string {
  const path = url.split(/[?#]/, 1)[0] ?? "";
  const last = path.split("/").pop() ?? "";
  return last === "" ? "post.webp" : last;
}

/**
 * Downloads the picture at `url`. The bytes are fetched first and saved from a local address, because a browser ignores the
 * `download` attribute on a link to another site and would open the picture instead of saving it.
 */
export async function savePicture(url: string): Promise<void> {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`picture fetch failed: ${response.status}`);
  const blob = await response.blob();
  const local = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = local;
  link.download = pictureFileName(url);
  document.body.appendChild(link);
  link.click();
  link.remove();
  // After the browser has taken the click: revoking at once can cancel the save in Safari.
  setTimeout(() => URL.revokeObjectURL(local), 1000);
}

/** Writes `text` to the clipboard. Throws when the browser refuses (no permission, no secure page). */
export async function copyText(text: string): Promise<void> {
  if (navigator.clipboard === undefined) throw new Error("no clipboard");
  await navigator.clipboard.writeText(text);
}
