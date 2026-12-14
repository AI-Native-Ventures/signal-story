import { t } from "@signal-story/i18n";
import {
  Button,
  ChoiceError,
  Notice,
  PageTitle,
  PhoneShell,
  PhoneTopBar,
  TabBar,
  type TabBarLink,
  TextArea,
} from "@signal-story/ui";
import { type ChangeEvent, type CSSProperties, useRef, useState } from "react";
import {
  MAX_PHOTO_BYTES,
  MAX_PHOTOS,
  PHOTO_ACCEPT,
  type PhotoProblem,
  type PhotosSend,
  type PhotosVm,
  canSendPhotos,
  checkPhotos,
} from "./Photos.vm.ts";

const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 8,
};
const SUB: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-lede-size)",
  lineHeight: "var(--ss-type-phone-lede-line-height)",
  color: "var(--ss-color-muted)",
};
const TILES: CSSProperties = { display: "flex", gap: 12 };
const HINT: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  color: "var(--ss-color-muted)",
};
const CHOSEN: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: 12,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};
const PROBLEM_ID = "photos-problem";

// The board puts 8 between the label and the field (the library's own labelled field puts 6), so the label is drawn here.
const FIELD_ID = "photos-field";
const FIELD: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 8,
};
const FIELD_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  fontWeight: "var(--ss-type-phone-item-title-weight)",
};

export type PhotosScreenProps = {
  vm: PhotosVm;
  /** The owner tapped Send with these photos and this note (the note is trimmed). Only called when there is a photo or a note. */
  onSend?: (send: PhotosSend) => void;
};

/** The message for a refused choice. Literal keys, so the source scan can read each one. Exported for its guard test. */
export function problemText(problem: PhotoProblem): string {
  switch (problem) {
    case "too_many":
      return t("client.photos.problem.too_many", { max: MAX_PHOTOS });
    case "too_big":
      return t("client.photos.problem.too_big", {
        mb: MAX_PHOTO_BYTES / 1_000_000,
      });
    case "not_a_photo":
      return t("client.photos.problem.not_a_photo");
    default:
      throw new Error(`unknown photo problem: ${String(problem)}`);
  }
}

function chosenText(count: number): string {
  return count === 1
    ? t("client.photos.readyOne", { count })
    : t("client.photos.ready", { count });
}

/**
 * client/Photos: Take a photo and Choose photos open the phone's camera and photo picker, a note, and Send. A choice of
 * photos is checked at once (at most 10, each at most 10 MB, JPEG, PNG or HEIC) and taken whole or not at all. Send is
 * blocked until there is a photo or a note. The form is the screen's own state, the send is the app's (`onSend`).
 */
export function PhotosScreen({ vm, onSend }: PhotosScreenProps) {
  const [files, setFiles] = useState<File[]>([]);
  const [note, setNote] = useState("");
  const [problem, setProblem] = useState<PhotoProblem | null>(null);
  const camera = useRef<HTMLInputElement>(null);
  const library = useRef<HTMLInputElement>(null);

  function take(event: ChangeEvent<HTMLInputElement>) {
    const added = Array.from(event.target.files ?? []);
    // The same photo can be picked twice in a row: forget the value so the next pick always fires a change.
    event.target.value = "";
    if (added.length === 0) return;
    const refused = checkPhotos(files.length, added);
    setProblem(refused);
    if (refused === null) setFiles([...files, ...added]);
  }

  const tabs: TabBarLink[] = [
    {
      id: "home",
      label: t("client.photos.tabs.home"),
      icon: "home",
      href: "/",
    },
    {
      id: "posts",
      label: t("client.photos.tabs.posts"),
      icon: "grid",
      href: "/posts",
    },
    {
      id: "photos",
      label: t("client.photos.tabs.photos"),
      icon: "camera",
      href: "/photos",
    },
    {
      id: "plan",
      label: t("client.photos.tabs.plan"),
      icon: "card",
      href: "/billing",
    },
  ];

  return (
    <PhoneShell
      topBar={<PhoneTopBar meta={vm.business} />}
      tabBar={<TabBar items={tabs} active="photos" />}
    >
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">{t("client.photos.title")}</PageTitle>
        <p style={SUB}>{t("client.photos.sub")}</p>
      </div>
      <div style={TILES}>
        <Button
          size="phone-tile"
          variant="secondary"
          icon="camera"
          onClick={() => camera.current?.click()}
        >
          {t("client.photos.take")}
        </Button>
        <Button
          size="phone-tile"
          variant="secondary"
          icon="image"
          onClick={() => library.current?.click()}
        >
          {t("client.photos.choose")}
        </Button>
        <input
          ref={camera}
          type="file"
          accept={PHOTO_ACCEPT}
          capture="environment"
          hidden
          onChange={take}
        />
        <input
          ref={library}
          type="file"
          accept={PHOTO_ACCEPT}
          multiple
          hidden
          onChange={take}
        />
      </div>
      {problem === null ? null : (
        <div role="alert">
          <ChoiceError id={PROBLEM_ID}>{problemText(problem)}</ChoiceError>
        </div>
      )}
      {files.length === 0 ? null : (
        <div style={CHOSEN}>
          <span>{chosenText(files.length)}</span>
          <Button
            size="phone-text"
            variant="ghost"
            onClick={() => {
              setFiles([]);
              setProblem(null);
            }}
          >
            {t("client.photos.remove")}
          </Button>
        </div>
      )}
      <div style={FIELD}>
        <label htmlFor={FIELD_ID} style={FIELD_LABEL}>
          {t("client.photos.noteLabel")}
        </label>
        <TextArea
          surface="phone"
          id={FIELD_ID}
          placeholder={t("client.photos.notePlaceholder")}
          rows={3}
          value={note}
          onChange={setNote}
        />
      </div>
      {vm.sendFailed ? (
        <Notice surface="phone" tone="danger">
          {t("client.photos.sendFailed")}
        </Notice>
      ) : null}
      <Button
        size="phone-56"
        loading={vm.sending}
        softDisabled={!canSendPhotos(files, note)}
        onClick={() => onSend?.({ files, note: note.trim() })}
      >
        {t("client.photos.send")}
      </Button>
      <p style={HINT}>{t("client.photos.hint")}</p>
    </PhoneShell>
  );
}
