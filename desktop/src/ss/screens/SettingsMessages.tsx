import { t } from "@signal-story/i18n";
import {
  Badge,
  type BadgeTone,
  Button,
  Card,
  ChoicePill,
  NumberField,
  Switch,
  Table,
  TextField,
} from "@signal-story/ui";
import { type CSSProperties, useId } from "react";
import {
  SettingRow,
  SettingsLayout,
  UnsavedBar,
  WithUnit,
} from "./SettingsLayout.tsx";
import type {
  MessageTemplate,
  ReadChatsIn,
  SettingsMessagesPatch,
  SettingsMessagesVm,
  TemplateKind,
  TemplateMeta,
} from "./SettingsMessages.vm.ts";
import { useSettingsDraft } from "./useSettingsDraft.ts";

// admin/SettingsMsgs: the WhatsApp templates, languages, notices and the words that stop all messages. Library
// components throughout; the frame is SettingsLayout.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type SettingsMessagesScreenProps = {
  vm: SettingsMessagesVm;
  /** Called with each valid edit as it is made. */
  onChange?: (patch: SettingsMessagesPatch) => void;
  /** Called once with everything changed since the last save. Not called while a field shows an error. */
  onSave?: (patch: SettingsMessagesPatch) => void;
  onUndo?: () => void;
  /** Called with a stop word that passed the checks, trimmed, when it is added to the list. */
  onAddStopWord?: (word: string) => void;
};

type Draft = {
  english: boolean;
  french: boolean;
  readChatsIn: ReadChatsIn;
  maxNotices: string;
  quietStart: string;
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
  chatStays: vm.chatStaysInApp,
  stopWords: vm.stopWords,
  newWord: "",
});

const TIME = /^([01]\d|2[0-3]):[0-5]\d$/;
const COUNT = /^\d{1,2}$/;

/** A stop word is 4 to 40 letters and spaces, and not already on the list (any capitals). */
function checkStopWord(word: string, list: readonly string[]) {
  if (word.length < 4) return t("settingsMessages.stopWords.errors.tooShort");
  if (word.length > 40) return t("settingsMessages.stopWords.errors.tooLong");
  if (!/^[\p{L} ]+$/u.test(word))
    return t("settingsMessages.stopWords.errors.letters");
  if (list.some((w) => w.toLowerCase() === word.toLowerCase()))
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
  onAddStopWord,
}: SettingsMessagesScreenProps) {
  const ids = useId();
  const { draft, base, shown, edit, undo, commit } = useSettingsDraft(
    vm,
    toDraft,
  );

  const change = (update: (d: Draft) => Draft) => {
    const next = update(draft);
    edit(() => next);
    const patch = patchOf(draft, next);
    // The words are reported by onAddStopWord when added, and in full on Save.
    delete patch.stopWords;
    if (Object.keys(patch).length > 0) onChange?.(patch);
  };

  const addWord = () => {
    const word = draft.newWord.trim().replace(/\s+/g, " ");
    const problem = checkStopWord(word, draft.stopWords);
    if (problem) {
      edit((d) => ({ ...d, wordError: problem }), true);
      return;
    }
    edit((d) => ({
      ...d,
      stopWords: [...d.stopWords, word],
      newWord: "",
      wordError: undefined,
    }));
    onAddStopWord?.(word);
  };

  const noticesError =
    COUNT.test(draft.maxNotices) === false
      ? t("settingsMessages.errors.number")
      : undefined;
  const quietError = TIME.test(draft.quietStart.trim())
    ? undefined
    : t("settingsMessages.errors.timeShape");
  const blocked = Boolean(noticesError || quietError);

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
      needsCount={vm.needsCount}
      heading={t("settingsMessages.title")}
      bar={
        shown ? (
          <UnsavedBar
            saveBlocked={blocked}
            onUndo={() => {
              undo();
              onUndo?.();
            }}
            onSave={() => {
              if (blocked) return;
              onSave?.(patchOf(base, draft));
              commit();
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
                error={noticesError}
                onChange={(value) =>
                  change((d) => ({ ...d, maxNotices: value }))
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
                error={quietError}
                onChange={(value) =>
                  change((d) => ({ ...d, quietStart: value }))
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
                error={draft.wordError}
                onChange={(value) =>
                  edit(
                    (d) => ({ ...d, newWord: value, wordError: undefined }),
                    true,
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
