import { t } from "@signal-story/i18n";
import { useCallback, useEffect, useState } from "react";
import { PeopleScreen } from "../screens/People.tsx";
import type { PeoplePatch } from "../screens/People.vm.ts";
import { SettingsSaveError } from "../screens/settingsSave.ts";
import { SsApiError } from "../api/client.ts";
import { InviteAdminScreen } from "../screens/InviteAdmin.tsx";
import type {
  InviteAdminDraft,
  InviteAdminVm,
  InviteRole,
} from "../screens/InviteAdmin.vm.ts";
import { SettingsFailed, SettingsLoading } from "./SettingsFailed.tsx";
import { useSettingsServices } from "./SettingsServices.tsx";
import { codeOf, isForbidden, isSignedOut } from "./errors.ts";
import { NEW_DEVICE_NOTICE, toPeopleVm } from "./peopleVm.ts";
import type { MeData, SettingsApi } from "./types.ts";
import { useLoad } from "./useLoad.ts";

// Settings, People and access, connected to the relay: the admins and the stand-in rules, a role change as one call, the
// batch (stand-in and the new-device notice) saved with the unsaved bar, and the invite dialog. The screen knows nothing of
// the relay; this loads, words the answers (peopleVm.ts) and sends what the screen reports.

export type PeoplePageProps = {
  /** "What each role can do" was followed. */
  onOpenRoles: () => void;
  /** The clock, for "Now" and "Yesterday". The app passes none. */
  now?: () => Date;
};

async function loadPeople(api: SettingsApi) {
  const [admins, standin, me] = await Promise.all([
    api.admins(),
    api.standin(),
    api.me(),
  ]);
  return { admins: admins.admins, standin, me };
}

/**
 * One batch step, keeping the relay's words by the setting they refused: the draft's field errors carry the message
 * for exactly the setting that was refused, and its status (so a 403 still reads as one). Other failures keep their
 * own shape, so the signed-out check above this still sees them.
 */
async function step<T>(key: string, send: () => Promise<T>): Promise<T> {
  try {
    return await send();
  } catch (e) {
    // A signed-out refusal keeps its own shape: the page hands it to the sign-in flow, not to a field.
    if (
      e instanceof SsApiError &&
      !(
        e.status === 401 &&
        (e.code === "not_signed_in" || e.code === "device_signed_out")
      )
    )
      throw new SettingsSaveError(
        { [key]: e.message !== e.code ? e.message : e.code },
        e.message,
        e.status,
      );
    throw e;
  }
}

/**
 * Saves what the batch changed, one relay call per setting, in order. The first refusal stops it; what was saved
 * stays saved. A stand-in change carries how long an approval waits with it, at the value the relay gave the page,
 * so the wait is never dropped by a save that does not touch it.
 */
async function savePeople(api: SettingsApi, me: MeData, patch: PeoplePatch) {
  if (patch.standInId !== undefined) {
    await step("people.stand_in_admin_id", () =>
      api.putSetting("people.stand_in_admin_id", patch.standInId),
    );
    if (patch.standInAfterMinutes !== undefined)
      await step("people.stand_in_after_minutes", () =>
        api.putSetting(
          "people.stand_in_after_minutes",
          patch.standInAfterMinutes,
        ),
      );
  }
  if (patch.dailyListSend !== undefined)
    await step("stand_in.daily_list_send", () =>
      api.putSetting("stand_in.daily_list_send", patch.dailyListSend),
    );
  if (patch.postsSchedule !== undefined)
    await step("stand_in.posts_schedule", () =>
      api.putSetting("stand_in.posts_schedule", patch.postsSchedule),
    );
  if (patch.newDevice !== undefined) {
    // The relay replaces the whole map, so every notice the admin already has is sent back with the one that changed.
    const notify: Record<string, boolean> = {};
    for (const [key, value] of Object.entries(me.notify))
      if (typeof value === "boolean") notify[key] = value;
    notify[NEW_DEVICE_NOTICE] = patch.newDevice;
    await step(NEW_DEVICE_NOTICE, () => api.updateMe({ notify }));
  }
}

export function PeoplePage({
  onOpenRoles,
  now = () => new Date(),
}: PeoplePageProps) {
  const services = useSettingsServices();
  const api = services?.api;
  const [error, setError] = useState<string | undefined>();
  const [inviting, setInviting] = useState<{ vm: InviteAdminVm } | undefined>();
  const { value, reload } = useLoad(
    () => (api ? loadPeople(api) : Promise.reject(new Error("no services"))),
    "people",
  );
  const signedOut = useCallback(
    (e: unknown) => {
      if (!isSignedOut(e)) return false;
      services?.onSignedOut();
      return true;
    },
    [services],
  );
  // A signed-out load hands over once, from an effect: calling the sign-in flow during render would start its
  // recheck again on every render the failure survives.
  const loadSignedOut = value.state === "failed" && isSignedOut(value.error);
  useEffect(() => {
    if (loadSignedOut) services?.onSignedOut();
  }, [loadSignedOut, services]);

  if (!api) return null;
  if (value.state === "loading")
    return (
      <SettingsLoading
        active="people"
        heading={t("admin.people.title")}
        label={t("admin.people.errors.loading")}
      />
    );
  if (value.state === "failed") {
    if (loadSignedOut) return null;
    return (
      <SettingsFailed
        active="people"
        heading={t("admin.people.title")}
        message={
          isForbidden(value.error)
            ? t("admin.people.errors.notAllowedPeople")
            : t("admin.people.errors.loadFailed")
        }
        retryLabel={t("admin.people.errors.retry")}
        // A 403 will not heal by retrying, so no Try again is offered: the state says so plainly and stops there.
        onRetry={isForbidden(value.error) ? undefined : () => void reload()}
      />
    );
  }

  const data = value.data;
  const vm = toPeopleVm(data, now(), { error });

  const openInvite = async () => {
    setError(undefined);
    try {
      const roles = await api.roles();
      const permissions = (role: InviteRole) => ({
        approveDailyList:
          roles.roles.find((r) => r.role === role)?.allows
            .approve_daily_list === true,
        changeInstructions:
          roles.roles.find((r) => r.role === role)?.allows
            .change_agent_instructions === true,
      });
      setInviting({
        vm: {
          name: "",
          email: "",
          role: "run_the_day",
          expireDays: "7",
          needsCount: 0,
          rolePermissions: {
            everything: permissions("everything"),
            run_the_day: permissions("run_the_day"),
            see_money: permissions("see_money"),
          },
        },
      });
    } catch (e) {
      if (!signedOut(e)) setError(t("admin.people.errors.inviteFailed"));
    }
  };

  const sendInvite = async (draft: InviteAdminDraft) => {
    try {
      await api.inviteAdmin({
        name: draft.name.trim(),
        email: draft.email.trim(),
        role: draft.role,
        days: Number(draft.expireDays),
      });
      setInviting(undefined);
      await reload();
    } catch (e) {
      if (signedOut(e)) return;
      const code = codeOf(e);
      const message =
        code === "too_soon"
          ? t("admin.people.errors.tooSoon")
          : e instanceof Error && e.message !== code
            ? e.message
            : t("admin.people.errors.inviteFailed");
      const onName = code === "invalid_field";
      setInviting((now) =>
        now
          ? {
              vm: {
                ...now.vm,
                ...draft,
                emailError: onName ? undefined : message,
                nameError: onName ? message : undefined,
              },
            }
          : now,
      );
    }
  };

  if (inviting)
    return (
      <InviteAdminScreen
        vm={inviting.vm}
        onSubmit={(draft) => void sendInvite(draft)}
        onCancel={() => setInviting(undefined)}
      />
    );

  return (
    <PeopleScreen
      vm={vm}
      onOpenRoles={onOpenRoles}
      onInvite={() => void openInvite()}
      onChangeRole={(adminId, role) => {
        setError(undefined);
        api
          .changeRole(adminId, role)
          .then(() => reload())
          .catch((e) => {
            if (signedOut(e)) return;
            setError(
              codeOf(e) === "last_everything_admin"
                ? t("admin.people.errors.lastEverything")
                : isForbidden(e)
                  ? t("admin.people.errors.notAllowed")
                  : t("admin.people.errors.roleFailed"),
            );
          });
      }}
      onSave={async (patch) => {
        try {
          await savePeople(api, data.me, patch);
        } catch (e) {
          if (signedOut(e)) throw e;
          // The batch may have partly saved before the refusal: re-read the relay first, so the screen and the
          // relay agree, and keep the relay's words for the setting that was refused before rethrowing.
          setError(
            e instanceof Error && e.message !== ""
              ? e.message
              : t("admin.people.errors.roleFailed"),
          );
          await reload().catch(() => undefined);
          throw e;
        }
        await reload();
      }}
    />
  );
}
