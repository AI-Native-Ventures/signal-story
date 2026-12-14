// entrepreneur/MyPhoto: a file over 5 MB (or not an image) is rejected with the error state and never handed
// on, a usable photo is handed to the wiring and only then can Save act, and the buttons report which was tapped.
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, installDom } from "../../tests/unit/dom.ts";
import { MyPhotoScreen } from "./MyPhoto.tsx";
import {
  MAX_PHOTO_BYTES,
  type MyPhotoVm,
  photoFileError,
} from "./MyPhoto.vm.ts";

installDom();
const vm = fixture<MyPhotoVm>("MyPhoto");

const file = (name: string, size: number, type: string) =>
  new File([new Uint8Array(Math.min(size, 1024))], name, { type });

test("the size and kind checks: over 5 MB and non-image files are refused", () => {
  assert.equal(MAX_PHOTO_BYTES, 5 * 1024 * 1024);
  assert.equal(
    photoFileError({ size: MAX_PHOTO_BYTES, type: "image/jpeg" }),
    null,
  );
  assert.equal(
    photoFileError({ size: MAX_PHOTO_BYTES + 1, type: "image/jpeg" }),
    "tooBig",
  );
  assert.equal(
    photoFileError({ size: 10, type: "application/pdf" }),
    "notImage",
  );
});

test("a photo over 5 MB shows the error state, hands nothing on, and Save will not act", async () => {
  const photos: File[] = [];
  let saves = 0;
  const { body, fireEvent } = await draw(MyPhotoScreen, {
    vm,
    onPhoto: (f) => photos.push(f),
    onSave: () => {
      saves += 1;
    },
  });
  const save = body.getByRole("button", { name: "Save" });
  assert.equal(save.getAttribute("aria-disabled"), "true");
  const big = file("big.jpg", MAX_PHOTO_BYTES + 1, "image/jpeg");
  Object.defineProperty(big, "size", { value: MAX_PHOTO_BYTES + 1 });
  fireEvent.change(body.getByLabelText("Choose from my phone"), {
    target: { files: [big] },
  });
  assert.ok(body.getByRole("alert"));
  assert.ok(body.getByText(/too big/));
  assert.deepEqual(photos, []);
  fireEvent.click(save);
  assert.equal(saves, 0);
});

test("a non-image file shows its own error words, not the button's, and hands nothing on", async () => {
  const photos: File[] = [];
  const { body, fireEvent } = await draw(MyPhotoScreen, {
    vm,
    onPhoto: (f) => photos.push(f),
  });
  fireEvent.change(body.getByLabelText("Choose from my phone"), {
    target: { files: [file("notes.pdf", 2048, "application/pdf")] },
  });
  const alert = body.getByRole("alert");
  assert.ok(alert.textContent?.includes("That is not a photo."));
  assert.deepEqual(photos, []);
});

test("a usable photo is handed on and Save then acts; the take and choose buttons report tapped", async () => {
  const photos: File[] = [];
  let saves = 0;
  let takes = 0;
  let chooses = 0;
  const { body, fireEvent } = await draw(MyPhotoScreen, {
    vm,
    onPhoto: (f) => photos.push(f),
    onTakePhoto: () => {
      takes += 1;
    },
    onChoosePhoto: () => {
      chooses += 1;
    },
    onSave: () => {
      saves += 1;
    },
  });
  fireEvent.click(body.getByRole("button", { name: "Take a photo" }));
  fireEvent.click(body.getByRole("button", { name: "Choose from my phone" }));
  assert.equal(takes, 1);
  assert.equal(chooses, 1);
  fireEvent.change(body.getByLabelText("Choose from my phone"), {
    target: { files: [file("face.jpg", 2048, "image/jpeg")] },
  });
  assert.equal(photos.length, 1);
  assert.equal(photos[0]?.name, "face.jpg");
  const save = body.getByRole("button", { name: "Save" });
  assert.equal(save.getAttribute("aria-disabled") ?? undefined, undefined);
  fireEvent.click(save);
  assert.equal(saves, 1);
});
