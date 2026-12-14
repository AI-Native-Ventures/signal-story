import { t } from "@signal-story/i18n";
import {
  Avatar,
  Button,
  PhoneShell,
  StickyFooter,
  TickList,
} from "@signal-story/ui";
import type { CSSProperties, ChangeEvent } from "react";
import { useRef, useState } from "react";
import { TEAM_PATHS, TeamTopBar, type TeamNavigate } from "./TeamFrame.tsx";
import { TitleBlock } from "./TeamParts.tsx";
import { type MyPhotoVm, photoFileError } from "./MyPhoto.vm.ts";

const COLUMN: CSSProperties = { display: "flex", flexDirection: "column" };
const AVATAR_WRAP: CSSProperties = {
  alignSelf: "center",
  margin: "var(--ss-space-12) 0",
};
const BUTTONS: CSSProperties = {
  ...COLUMN,
  gap: "var(--ss-space-10)",
};
const ERROR_TEXT: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  color: "var(--ss-color-danger)",
};
const HIDDEN_INPUT: CSSProperties = { display: "none" };

export type MyPhotoScreenProps = {
  vm: MyPhotoVm;
  /** A usable photo was picked: the wiring uploads it. Called only for an image under 5 MB. */
  onPhoto?: (file: File) => void;
  /** Take a photo was tapped, before the picker opens. */
  onTakePhoto?: () => void;
  /** Choose from my phone was tapped, before the picker opens. */
  onChoosePhoto?: () => void;
  /** Save was tapped with a photo picked. */
  onSave?: () => void;
  onNavigate?: TeamNavigate;
};

/** entrepreneur/MyPhoto: her photo beside her name, take or choose one, and what makes a good one. */
export function MyPhotoScreen({
  vm,
  onPhoto,
  onTakePhoto,
  onChoosePhoto,
  onSave,
  onNavigate,
}: MyPhotoScreenProps) {
  const inputRef = useRef<HTMLInputElement>(null);
  const [picked, setPicked] = useState<File | null>(null);
  const [error, setError] = useState<"tooBig" | "notImage" | null>(null);
  const ready = picked !== null || vm.hasPhoto;
  const openPicker = (which: "take" | "choose") => () => {
    if (which === "take") onTakePhoto?.();
    else onChoosePhoto?.();
    inputRef.current?.click();
  };
  const onFile = (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (file === undefined) return;
    const problem = photoFileError(file);
    if (problem !== null) {
      setError(problem);
      setPicked(null);
      return;
    }
    setError(null);
    setPicked(file);
    onPhoto?.(file);
  };
  return (
    <PhoneShell
      topBar={
        <TeamTopBar
          frame={vm.frame}
          backHref={TEAM_PATHS.account}
          onNavigate={onNavigate}
        />
      }
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            softDisabled={!ready}
            onClick={() => {
              if (ready) onSave?.();
            }}
          >
            {t("entrepreneur.my-photo.save")}
          </Button>
        </StickyFooter>
      }
    >
      <TitleBlock
        title={t("entrepreneur.my-photo.title")}
        lede={t("entrepreneur.my-photo.lede")}
        large
      />
      <div style={AVATAR_WRAP}>
        <Avatar initials={vm.initials} size={200} tone="person" />
      </div>
      <div style={BUTTONS}>
        <Button
          size="phone-44"
          variant="secondary"
          fullWidth
          onClick={openPicker("take")}
        >
          {t("entrepreneur.my-photo.take")}
        </Button>
        <Button
          size="phone-44"
          variant="secondary"
          fullWidth
          onClick={openPicker("choose")}
        >
          {t("entrepreneur.my-photo.choose")}
        </Button>
        <input
          ref={inputRef}
          type="file"
          accept="image/*"
          aria-label={t("entrepreneur.my-photo.choose")}
          style={HIDDEN_INPUT}
          onChange={onFile}
        />
        {error === null ? null : (
          <span role="alert" style={ERROR_TEXT}>
            {error === "tooBig"
              ? t("entrepreneur.my-photo.errorTooBig")
              : t("entrepreneur.my-photo.errorNotImage")}
          </span>
        )}
      </div>
      <TickList
        items={[
          { id: "face", text: t("entrepreneur.my-photo.ruleFace") },
          { id: "logos", text: t("entrepreneur.my-photo.ruleNoLogos") },
        ]}
      />
    </PhoneShell>
  );
}
