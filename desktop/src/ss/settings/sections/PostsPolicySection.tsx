import { t } from "@signal-story/i18n";
import { HairlineRow, Switch } from "@signal-story/ui";
import { type CSSProperties, useId } from "react";
import type { SettingWrite } from "../../screens/SettingsAddons.vm.ts";
import type {
  PostsValues,
  RulesPatch,
  RulesTimersVm,
} from "../rules/RulesTimersScreen.vm.ts";
import type { RulesSection } from "../rules/sections.ts";
import { useSectionDraft } from "../rules/useSectionDraft.ts";

// "Posts we put up for clients" (admin/SettingsRules): two switches. Post on the day unless the client says stop
// (posts.post_on_day_default), and clients may switch to approving every post first (posts.client_can_require_ok). The Rules
// frame mounts it with one line in settings/rules/sections.ts.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

/** The setting each switch is written to. */
export const POSTS_POLICY_KEYS = {
  postOnTheDay: "posts.post_on_day_default",
  clientsCanApproveFirst: "posts.client_can_require_ok",
} as const;

/** A patch as the settings to write, one per changed key. */
export function postsPolicyWrites(
  patch: Partial<PostsValues> | undefined,
): SettingWrite[] {
  const writes: SettingWrite[] = [];
  for (const field of Object.keys(POSTS_POLICY_KEYS) as (keyof PostsValues)[]) {
    const value = patch?.[field];
    if (value !== undefined)
      writes.push({ key: POSTS_POLICY_KEYS[field], value });
  }
  return writes;
}

const LIST: CSSProperties = { display: "flex", flexDirection: "column" };
const LABEL: CSSProperties = { display: "flex", flexDirection: "column" };

export function usePostsPolicySection({
  vm,
}: {
  vm: RulesTimersVm;
}): RulesSection {
  const ids = useId();
  const d = useSectionDraft<PostsValues>(vm.posts);
  const { draft } = d;

  return {
    key: "posts",
    title: t("p6.rules.sections.posts"),
    order: 3,
    dirty: () => d.dirty,
    undo: d.undo,
    save: (): RulesPatch => {
      const changes: Partial<PostsValues> = {};
      if (draft.postOnTheDay !== d.base.postOnTheDay)
        changes.postOnTheDay = draft.postOnTheDay;
      if (draft.clientsCanApproveFirst !== d.base.clientsCanApproveFirst)
        changes.clientsCanApproveFirst = draft.clientsCanApproveFirst;
      return Object.keys(changes).length > 0 ? { posts: changes } : {};
    },
    settle: () => d.saved(draft),
    refuse: d.refused,
    render: () => (
      <div style={LIST}>
        <HairlineRow surface="admin">
          <span style={LABEL}>
            <span id={`${ids}-day`}>{t("p6.rules.posts.onTheDay")}</span>
            {d.server.postOnTheDay ? (
              <span>{d.server.postOnTheDay}</span>
            ) : null}
          </span>
          <Switch
            surface="admin"
            labelledBy={`${ids}-day`}
            checked={draft.postOnTheDay}
            onChange={(checked) =>
              d.edit((x) => ({ ...x, postOnTheDay: checked }), ["postOnTheDay"])
            }
          />
        </HairlineRow>
        <HairlineRow surface="admin">
          <span style={LABEL}>
            <span id={`${ids}-approve`}>
              {t("p6.rules.posts.approveFirst")}
            </span>
            {d.server.clientsCanApproveFirst ? (
              <span>{d.server.clientsCanApproveFirst}</span>
            ) : null}
          </span>
          <Switch
            surface="admin"
            labelledBy={`${ids}-approve`}
            checked={draft.clientsCanApproveFirst}
            onChange={(checked) =>
              d.edit(
                (x) => ({ ...x, clientsCanApproveFirst: checked }),
                ["clientsCanApproveFirst"],
              )
            }
          />
        </HairlineRow>
      </div>
    ),
  };
}
