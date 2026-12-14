import { t } from "@signal-story/i18n";
import {
  Button,
  ChoiceCard,
  ChoiceCardText,
  FieldMessage,
  Icon,
  PageTitle,
  Panel,
  PhoneShell,
  PhoneTopBar,
  StickyFooter,
  TextArea,
} from "@signal-story/ui";
import {
  type ChangeEvent,
  type CSSProperties,
  type MouseEvent,
  useId,
  useRef,
  useState,
} from "react";
import type {
  ChangeKind,
  ChangeRequest,
  PreviewChangeVm,
} from "./PreviewChange.vm.ts";

const TITLE_BLOCK: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 6,
};
const INTRO: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
  color: "var(--ss-color-muted)",
};
// A fieldset groups the cards for assistive technology; its own border, padding and margin are taken off.
const GROUP: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 10,
  margin: 0,
  padding: 0,
  border: 0,
  minWidth: 0,
};
// The board's own label gap is 8, a little more than the library field's 6, so the label is drawn here.
const GROUP_TIGHT: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 8,
};
const GROUP_LABEL: CSSProperties = {
  fontSize: "var(--ss-type-phone-body-sm-size)",
  fontWeight: "var(--ss-type-phone-option-title-weight)",
};
const PHOTOS: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 8,
};
const PHOTOS_LINE: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: 8,
  fontSize: "var(--ss-type-phone-caption-size)",
  lineHeight: "var(--ss-type-phone-caption-line-height)",
  color: "var(--ss-color-muted)",
};
const NOTE: CSSProperties = {
  margin: 0,
  fontSize: "var(--ss-type-phone-body-sm-size)",
  lineHeight: "var(--ss-type-phone-body-sm-line-height)",
};
// The board draws a 22 picture icon and 10 between it and the words, a little more than the button's own icon slot.
const WITH_ICON: CSSProperties = {
  display: "flex",
  alignItems: "center",
  gap: 10,
};
const CLEAR_SLOT: CSSProperties = { display: "flex", flex: "none" };
const HIDDEN: CSSProperties = { display: "none" };

const KINDS: readonly ChangeKind[] = ["website", "posts", "details"];

export type PreviewChangeScreenProps = {
  vm: PreviewChangeVm;
  /** Send, with what the owner picked and typed. Not called while Send cannot be pressed. */
  onSend?: (request: ChangeRequest) => void;
  /** The back arrow. The router calls `preventDefault()` for a plain left click; without it the arrow is a plain link. */
  onBack?: (event: MouseEvent<HTMLElement>) => void;
};

function photosCount(count: number): string {
  return count === 1
    ? t("client.preview-change.photos.countOne", { count })
    : t("client.preview-change.photos.count", { count });
}

/** client/PreviewChange: what should change, in the owner's own words, with up to six photos. Nothing to pay yet. */
export function PreviewChangeScreen({
  vm,
  onSend,
  onBack,
}: PreviewChangeScreenProps) {
  // What the owner picked or typed holds only while the view model it was made against is still the one on screen: a new
  // `kind` or `text` from the host wins, so nothing stale is ever sent.
  const [picked, setPicked] = useState<{
    base: ChangeKind | null;
    kind: ChangeKind;
  } | null>(null);
  const [typed, setTyped] = useState<{ base: string; text: string } | null>(
    null,
  );
  const [photos, setPhotos] = useState<readonly File[]>([]);
  const [tooMany, setTooMany] = useState(false);
  const picker = useRef<HTMLInputElement>(null);
  const kindLabelId = useId();
  const errorId = useId();
  const textId = useId();

  const kind =
    picked !== null && picked.base === vm.kind ? picked.kind : vm.kind;
  const text = typed !== null && typed.base === vm.text ? typed.text : vm.text;
  const textTooLong = text.trim().length > vm.maxText;
  const canSend =
    kind !== null && text.trim().length > 0 && !textTooLong && !vm.sending;

  const pickPhotos = (event: ChangeEvent<HTMLInputElement>) => {
    const chosen = Array.from(event.target.files ?? []);
    // The same photo can be picked again straight away.
    event.target.value = "";
    if (chosen.length === 0) return;
    if (photos.length + chosen.length > vm.maxPhotos) {
      setTooMany(true);
      return;
    }
    setTooMany(false);
    setPhotos([...photos, ...chosen]);
  };

  return (
    <PhoneShell
      topBar={
        <PhoneTopBar
          backHref={vm.backHref}
          onBack={onBack}
          meta={vm.businessName}
        />
      }
      footer={
        <StickyFooter>
          <Button
            size="phone-56"
            variant="primary"
            loading={vm.sending}
            softDisabled={!canSend}
            onClick={() => {
              if (canSend && kind !== null)
                onSend?.({ kind, text: text.trim(), photos });
            }}
          >
            {t("client.preview-change.send")}
          </Button>
        </StickyFooter>
      }
    >
      <div style={TITLE_BLOCK}>
        <PageTitle surface="phone">
          {t("client.preview-change.title")}
        </PageTitle>
        <p style={INTRO}>{t("client.preview-change.intro")}</p>
      </div>
      <fieldset style={GROUP} aria-labelledby={kindLabelId}>
        <span style={GROUP_LABEL} id={kindLabelId}>
          {t("client.preview-change.kindLabel")}
        </span>
        {KINDS.map((id) => (
          <ChoiceCard
            key={id}
            selected={kind === id}
            onChange={() => setPicked({ base: vm.kind, kind: id })}
          >
            <ChoiceCardText title={t(`client.preview-change.kinds.${id}`)} />
          </ChoiceCard>
        ))}
      </fieldset>
      <div style={GROUP_TIGHT}>
        <label style={GROUP_LABEL} htmlFor={textId}>
          {t("client.preview-change.textLabel")}
        </label>
        <TextArea
          surface="phone"
          id={textId}
          placeholder={t("client.preview-change.textPlaceholder")}
          rows={3}
          error={
            textTooLong
              ? t("client.preview-change.textTooLong", { max: vm.maxText })
              : undefined
          }
          value={text}
          onChange={(value) => setTyped({ base: vm.text, text: value })}
        />
      </div>
      <div style={PHOTOS}>
        <Button
          size="phone-44"
          variant="secondary"
          fullWidth
          onClick={() => picker.current?.click()}
        >
          <span style={WITH_ICON}>
            <Icon name="image" size={22} />
            {t("client.preview-change.addPhotos")}
          </span>
        </Button>
        <input
          ref={picker}
          type="file"
          accept="image/*"
          multiple
          tabIndex={-1}
          aria-hidden="true"
          style={HIDDEN}
          onChange={pickPhotos}
        />
        {tooMany ? (
          <div role="alert">
            <FieldMessage id={errorId}>
              {t("client.preview-change.photos.tooMany", {
                max: vm.maxPhotos,
              })}
            </FieldMessage>
          </div>
        ) : null}
        {photos.length > 0 ? (
          <div style={PHOTOS_LINE}>
            <span>{photosCount(photos.length)}</span>
            <span style={CLEAR_SLOT}>
              <Button
                size="phone-text"
                variant="ghost"
                onClick={() => {
                  setPhotos([]);
                  setTooMany(false);
                }}
              >
                {t("client.preview-change.photos.clear")}
              </Button>
            </span>
          </div>
        ) : null}
      </div>
      <Panel surface="phone">
        <p style={NOTE}>{t("client.preview-change.note")}</p>
      </Panel>
    </PhoneShell>
  );
}
