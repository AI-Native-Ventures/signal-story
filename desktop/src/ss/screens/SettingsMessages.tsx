import { t } from "@signal-story/i18n";
import {
  Badge,
  type BadgeTone,
  Button,
  Card,
  ChoicePill,
  NumberField,
  SettingRow,
  SettingsLayout,
  Switch,
  Table,
  TextField,
  WithUnit,
} from "@signal-story/ui";
import { type CSSProperties, useId } from "react";
import type {
  MessageTemplate,
  ReadChatsIn,
  SettingsMessagesPatch,
  SettingsMessagesVm,
  TemplateKind,
  TemplateMeta,
} from "./SettingsMessages.vm.ts";
import { UnsavedBar } from "./UnsavedBar.tsx";
import { useSettingsDraft } from "./useSettingsDraft.ts";

// admin/SettingsMsgs: the WhatsApp templates, languages, notices and the words that stop all messages. Library
// components throughout; the frame is the library's SettingsLayout.
// Scanned by tools/pixel/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type SettingsMessagesScreenProps = {
  vm: SettingsMessagesVm;
  /** Called with each valid edit as it is made. */
  onChange?: (patch: SettingsMessagesPatch) => void;
  /**
   * Called once with everything changed since the last save, when Save is clicked and no field shows an error. The bar
   * and the edits stay until the promise resolves. Reject with a `SettingsSaveError` to show the server's message under
   * each field it names; any other rejection shows "Your changes were not saved. Try again." in the bar.
   * A new stop word is part of this patch (`stopWords`, the whole list): adding one changes the draft only, and Undo
   * takes it out again.
   */
  onSave?: (patch: SettingsMessagesPatch) => Promise<void> | void;
  onUndo?: () => void;
};

/** The saved settings, as the person edits them, then the field for the next word (not saved). */
type Draft = {
  english: boolean;
  french: boolean;
  readChatsIn: ReadChatsIn;
  maxNotices: string;
  quietStart: string;
  /** The end of quiet hours: read only. */
  quietEnd: string;
  chatStays: boolean;
  stopWords: string[];
  /** The "Add a word" field and its error: not part of what is saved. */
  newWord: string;
  wordError?: string;
};

const toDraft = (vm: SettingsMessagesVm): Draft => ({
  english: vm.english,
  french: vm.french,
  readChatsIn: vm.readChatsIn,
  maxNotices: String(vm.maxNoticesPerDay),
  quietStart: vm.quietStart,
  quietEnd: vm.quietEnd,
  chatStays: vm.chatStaysInApp,
  stopWords: vm.stopWords,
  newWord: "",
});

const TIME = /^([01]\d|2[0-3]):[0-5]\d$/;
const COUNT = /^\d{1,2}$/;

/** What counts as a change: the saved settings, not the word being typed. */
const saved = ({ newWord: _w, wordError: _e, ...settings }: Draft) => settings;

/**
 * A stop word is 4 to 40 characters after trimming and folding runs of spaces (letters, digits, apostrophes, hyphens and
 * the rest all count), with no control characters, and not already on the list. Capitals and composed or decomposed
 * accents do not make a word new.
 */
function checkStopWord(word: string, list: readonly string[]) {
  const length = [...word].length;
  if (length < 4) return t("settingsMessages.stopWords.errors.tooShort");
  if (length > 40) return t("settingsMessages.stopWords.errors.tooLong");
  if (/\p{Cc}/u.test(word))
    return t("settingsMessages.stopWords.errors.invalid");
  const same = (w: string) => w.normalize("NFC").toLowerCase();
  if (list.some((w) => same(w) === same(word)))
    return t("settingsMessages.stopWords.errors.duplicate");
  return undefined;
}

function patchOf(base: Draft, draft: Draft) {
  const patch: SettingsMessagesPatch = {};
  if (draft.english !== base.english) patch.english = draft.english;
  if (draft.french !== base.french) patch.french = draft.french;
  if (draft.readChatsIn !== base.readChatsIn)
    patch.readChatsIn = draft.readChatsIn;
  if (draft.maxNotices !== base.maxNotices && COUNT.test(draft.maxNotices))
    patch.maxNoticesPerDay = Number(draft.maxNotices);
  const quiet = draft.quietStart.trim();
  if (draft.quietStart !== base.quietStart && TIME.test(quiet))
    patch.quietStart = quiet;
  if (draft.chatStays !== base.chatStays)
    patch.chatStaysInApp = draft.chatStays;
  if (
    draft.stopWords.length !== base.stopWords.length ||
    draft.stopWords.some((w, i) => w !== base.stopWords[i])
  )
    patch.stopWords = draft.stopWords;
  return patch;
}

const KIND_TONE: Record<TemplateKind, BadgeTone> = {
  marketing: "attention",
  utility: "neutral",
  signInCode: "neutral",
};
const META_TONE: Record<TemplateMeta, BadgeTone> = {
  approved: "success",
  inReview: "attention",
  rejected: "danger",
};

const PILLS: CSSProperties = { display: "flex", gap: "var(--ss-space-8)" };
const AFTER: CSSProperties = {
  fontSize: "var(--ss-type-admin-label-size)",
  fontWeight: "var(--ss-type-admin-label-weight)",
  color: "var(--ss-color-muted)",
};
const CHIPS: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  gap: "var(--ss-space-6)",
  margin: 0,
  padding: 0,
  listStyle: "none",
};
const CHIP: CSSProperties = { display: "flex" };
const ADD: CSSProperties = {
  display: "flex",
  flexWrap: "wrap",
  alignItems: "flex-start",
  gap: "var(--ss-space-12)",
};
const ADD_FIELD: CSSProperties = { flex: "1 1 260px", maxWidth: 360 };
// The label of a text field sits above it; the button lines up with the field, not the label.
const ADD_BUTTON: CSSProperties = { paddingTop: "var(--ss-space-24)" };

/** Settings, Messages. */
export function SettingsMessagesScreen({
  vm,
  onChange,
  onSave,
  onUndo,
}: SettingsMessagesScreenProps) {
  const ids = useId();
  const { draft, base, visible, saving, failure, edit, undo, save } =
    useSettingsDraft(vm, toDraft, saved);
  const server = failure?.fields ?? {};

  /** Applies an edit to the draft and tells the parent what it changed, when the change is valid. */
  const change = (
    update: (d: Draft) => Draft,
    clears: readonly string[] = [],
  ) => {
    const next = update(draft);
    edit(() => next, clears);
    const patch = patchOf(draft, next);
    if (Object.keys(patch).length > 0) onChange?.(patch);
  };

  // Adding a word changes the draft and nothing else: Save sends the whole list, Undo takes the word out again.
  const addWord = () => {
    const word = draft.newWord.trim().replace(/\s+/g, " ").normalize("NFC");
    const problem = checkStopWord(word, draft.stopWords);
    if (problem) {
      edit((d) => ({ ...d, wordError: problem }));
      return;
    }
    change(
      (d) => ({
        ...d,
        stopWords: [...d.stopWords, word],
        newWord: "",
        wordError: undefined,
      }),
      ["stopWords"],
    );
  };

  const noticesError =
    COUNT.test(draft.maxNotices) === false
      ? t("settingsMessages.errors.number")
      : undefined;
  const quietError = TIME.test(draft.quietStart.trim())
    ? undefined
    : t("settingsMessages.errors.timeShape");
  const blocked = Boolean(noticesError || quietError);

  // A server message with no field on this screen to sit under still has to be said.
  const shownKeys = new Set([
    "maxNoticesPerDay",
    "quietStart",
    ...(vm.stopWordsEditable ? ["stopWords"] : []),
  ]);
  const unplaced =
    failure !== undefined &&
    (failure.general || Object.keys(server).some((k) => !shownKeys.has(k)));

  const templateRows = vm.templates.map((row: MessageTemplate) => ({
    id: row.id,
    cells: {
      name: <b>{row.name}</b>,
      kind: (
        <Badge tone={KIND_TONE[row.kind]}>
          {t(`settingsMessages.templates.kind.${row.kind}`)}
        </Badge>
      ),
      meta: (
        <Badge tone={META_TONE[row.meta]}>
          {t(`settingsMessages.templates.meta.${row.meta}`)}
        </Badge>
      ),
      edit: (
        <Button
          size="admin-34"
          variant="secondary"
          href={`#template-${row.id}`}
        >
          {t("settingsMessages.templates.edit")}
        </Button>
      ),
    },
  }));

  return (
    <SettingsLayout
      active="messages"
      counts={vm.needsCount ? { needs: vm.needsCount } : undefined}
      heading={t("settingsMessages.title")}
      after={
        visible ? (
          <UnsavedBar
            saveBlocked={blocked}
            saving={saving}
            failed={unplaced}
            onUndo={() => {
              undo();
              onUndo?.();
            }}
            onSave={() => {
              const patch = patchOf(base, draft);
              void save(() =>
                Object.keys(patch).length > 0 ? onSave?.(patch) : undefined,
              );
            }}
          />
        ) : undefined
      }
    >
      <Card
        title={t("settingsMessages.templates.title")}
        action={
          <Button size="admin-34" variant="secondary" href="#new-template">
            {t("settingsMessages.templates.newTemplate")}
          </Button>
        }
      >
        <Table
          label={t("settingsMessages.templates.title")}
          columns={[
            {
              key: "name",
              header: t("settingsMessages.templates.columns.template"),
            },
            {
              key: "kind",
              header: t("settingsMessages.templates.columns.kind"),
            },
            {
              key: "meta",
              header: t("settingsMessages.templates.columns.meta"),
            },
            { key: "edit", header: "", align: "right" },
          ]}
          rows={templateRows}
        />
      </Card>

      <Card title={t("settingsMessages.languages.title")}>
        <div>
          <SettingRow
            labelId={`${ids}-english`}
            label={t("settingsMessages.languages.english")}
            note={t("settingsMessages.languages.englishNote")}
          >
            <Switch
              surface="admin"
              labelledBy={`${ids}-english`}
              checked={draft.english}
              onChange={(checked) =>
                change((d) => ({ ...d, english: checked }))
              }
            />
          </SettingRow>
          <SettingRow
            labelId={`${ids}-french`}
            label={t("settingsMessages.languages.french")}
            note={t("settingsMessages.languages.frenchNote", {
              approved: vm.frenchApproved,
              total: vm.frenchTotal,
            })}
          >
            <Switch
              surface="admin"
              labelledBy={`${ids}-french`}
              checked={draft.french}
              onChange={(checked) => change((d) => ({ ...d, french: checked }))}
            />
          </SettingRow>
          <SettingRow label={t("settingsMessages.languages.others")}>
            <span style={AFTER}>
              {t("settingsMessages.languages.othersNote")}
            </span>
          </SettingRow>
          <SettingRow label={t("settingsMessages.languages.agentsWrite")}>
            <b>{t("settingsMessages.languages.agentsWriteValue")}</b>
          </SettingRow>
          <SettingRow label={t("settingsMessages.languages.readChats")}>
            <div style={PILLS}>
              <ChoicePill
                surface="admin"
                selected={draft.readChatsIn === "englishWithOriginal"}
                onChange={() =>
                  change((d) => ({ ...d, readChatsIn: "englishWithOriginal" }))
                }
              >
                {t("settingsMessages.languages.readEnglish")}
              </ChoicePill>
              <ChoicePill
                surface="admin"
                selected={draft.readChatsIn === "originalOnly"}
                onChange={() =>
                  change((d) => ({ ...d, readChatsIn: "originalOnly" }))
                }
              >
                {t("settingsMessages.languages.readOriginal")}
              </ChoicePill>
            </div>
          </SettingRow>
        </div>
      </Card>

      <Card title={t("settingsMessages.notices.title")}>
        <div>
          <SettingRow label={t("settingsMessages.notices.maxPerDay")}>
            <WithUnit>
              <NumberField
                ariaLabel={t("settingsMessages.notices.maxPerDayLabel")}
                value={draft.maxNotices}
                error={noticesError ?? server.maxNoticesPerDay}
                onChange={(value) =>
                  change(
                    (d) => ({ ...d, maxNotices: value }),
                    ["maxNoticesPerDay"],
                  )
                }
              />
            </WithUnit>
          </SettingRow>
          <SettingRow label={t("settingsMessages.notices.quiet")}>
            <WithUnit
              unit={t("settingsMessages.notices.quietEnd", {
                end: vm.quietEnd,
              })}
            >
              <NumberField
                inputMode="text"
                ariaLabel={t("settingsMessages.notices.quietLabel")}
                value={draft.quietStart}
                error={quietError ?? server.quietStart}
                onChange={(value) =>
                  change((d) => ({ ...d, quietStart: value }), ["quietStart"])
                }
              />
            </WithUnit>
          </SettingRow>
          <SettingRow
            labelId={`${ids}-stays`}
            label={t("settingsMessages.notices.chatStays")}
          >
            <Switch
              surface="admin"
              labelledBy={`${ids}-stays`}
              checked={draft.chatStays}
              onChange={(checked) =>
                change((d) => ({ ...d, chatStays: checked }))
              }
            />
          </SettingRow>
        </div>
      </Card>

      <Card title={t("settingsMessages.stopWords.title")}>
        <ul aria-label={t("settingsMessages.stopWords.title")} style={CHIPS}>
          {draft.stopWords.map((word) => (
            <li key={word} style={CHIP}>
              <Badge tone="neutral">{word}</Badge>
            </li>
          ))}
        </ul>
        {vm.stopWordsEditable ? (
          <form
            style={ADD}
            onSubmit={(event) => {
              event.preventDefault();
              addWord();
            }}
          >
            <div style={ADD_FIELD}>
              <TextField
                label={t("settingsMessages.stopWords.addLabel")}
                value={draft.newWord}
                error={draft.wordError ?? server.stopWords}
                onChange={(value) =>
                  edit(
                    (d) => ({ ...d, newWord: value, wordError: undefined }),
                    ["stopWords"],
                  )
                }
              />
            </div>
            <div style={ADD_BUTTON}>
              <Button size="admin-40" variant="secondary" type="submit">
                {t("settingsMessages.stopWords.add")}
              </Button>
            </div>
          </form>
        ) : null}
      </Card>
    </SettingsLayout>
  );
}
