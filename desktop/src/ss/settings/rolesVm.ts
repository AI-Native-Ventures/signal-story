import { t } from "@signal-story/i18n";
import type { RolesVm } from "../screens/Roles.vm.ts";
import type { RolesResponse } from "./types.ts";

/**
 * The Roles screen's model from `GET /api/ss/roles`. The matrix is the relay's, entry for entry: this only words the role
 * and permission names it sends. A role or permission the app has no words for is left out rather than shown as a raw code.
 */
export function toRolesVm(response: RolesResponse): RolesVm {
  const known = (key: string) => {
    try {
      return t(key);
    } catch {
      return undefined;
    }
  };
  const roles = response.roles.flatMap((r) => {
    const label = known(`admin.roles.role.${r.role}`);
    return label === undefined ? [] : [{ id: r.role, label }];
  });
  const permissions = response.permissions.flatMap((p) => {
    const label = known(`admin.roles.permissions.${p}`);
    return label === undefined ? [] : [{ id: p, label }];
  });
  return {
    roles,
    permissions,
    allows: Object.fromEntries(response.roles.map((r) => [r.role, r.allows])),
  };
}
