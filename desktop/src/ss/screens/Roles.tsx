import { t } from "@signal-story/i18n";
import {
  Button,
  Card,
  CheckBadge,
  SettingsLayout,
  Table,
  VisuallyHidden,
  isPlainLeftClick,
} from "@signal-story/ui";
import type { CSSProperties } from "react";
import type { RolesVm } from "./Roles.vm.ts";

// admin/Roles: Settings, People and access, "What each role can do". One row per permission, one column per role, a tick
// where the role may do it. Every row and column comes from the view model (the relay's matrix): nothing here knows which role
// may do what. Library components throughout; the frame is the library's SettingsLayout.
// Scanned by scripts/ss-screen-rules.mjs: no literal colour, type size, weight, radius or shadow in this folder.

export type RolesScreenProps = {
  vm: RolesVm;
  /** "Back to people" was followed with a plain left click. */
  onBack?: () => void;
};

const NAME: CSSProperties = {
  fontWeight: "var(--ss-type-admin-emphasis-weight)",
};

/** Settings, What each role can do. */
export function RolesScreen({ vm, onBack }: RolesScreenProps) {
  const rows = vm.permissions.map((permission) => ({
    id: permission.id,
    cells: {
      permission: <span style={NAME}>{permission.label}</span>,
      ...Object.fromEntries(
        vm.roles.map((role) => [
          role.id,
          vm.allows[role.id]?.[permission.id] === true ? (
            <CheckBadge key="yes" size={22} label={t("admin.roles.allowed")} />
          ) : (
            <VisuallyHidden key="no">
              {t("admin.roles.notAllowed")}
            </VisuallyHidden>
          ),
        ]),
      ),
    },
  }));
  return (
    <SettingsLayout
      active="people"
      counts={vm.needsCount ? { needs: vm.needsCount } : undefined}
      heading={t("admin.roles.title")}
    >
      <Card
        title={t("admin.roles.card")}
        action={
          <Button
            size="admin-34"
            variant="secondary"
            href="#people"
            onClick={(event) => {
              if (!isPlainLeftClick(event)) return;
              event.preventDefault();
              onBack?.();
            }}
          >
            {t("admin.roles.back")}
          </Button>
        }
      >
        <Table
          label={t("admin.roles.tableLabel")}
          columns={[
            {
              key: "permission",
              header: t("admin.roles.permission"),
              hideHeader: true,
            },
            ...vm.roles.map((role) => ({ key: role.id, header: role.label })),
          ]}
          rows={rows}
        />
      </Card>
    </SettingsLayout>
  );
}
