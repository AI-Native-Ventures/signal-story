// The shapes of the relay's People, Roles, My profile and Activity log routes (crates/buzz-relay/src/ss/admins.rs,
// devices.rs, activity.rs, p6/standin/api.rs, settings.rs), and the calls the Settings pages make. The app wires the
// calls to `ssApi` (signed requests); tests pass fakes.

export type SettingsRole = "everything" | "run_the_day" | "see_money";

/** One admin as `GET /api/ss/admins` serves it. */
export type AdminRowData = {
  id: string;
  email: string;
  name: string;
  cell: string | null;
  photoMediaId: string | null;
  role: SettingsRole;
  status: "active" | "removed";
  notify: Record<string, unknown>;
  /** When they were last in, from their newest device. `null` when no device was ever used. */
  lastIn: { at: string; city: string | null } | null;
};

/** `GET /api/ss/roles`: the permissions in the order the relay lists them and what each role allows, read from `Role::allows`. */
export type RolesResponse = {
  permissions: string[];
  roles: Array<{ role: string; allows: Record<string, boolean> }>;
};

/** One device of the signed-in admin as `GET /api/ss/devices` serves it. */
export type DeviceRowData = {
  pubkey: string;
  name: string;
  platform: "macos" | "windows";
  lastSeenAt: string;
  lastCity: string | null;
  current: boolean;
};

/** The signed-in admin as `GET /api/ss/me` serves it. */
export type MeData = {
  id: string;
  email: string;
  name: string;
  cell: string | null;
  photoMediaId: string | null;
  role: SettingsRole;
  status: "active" | "removed";
  notify: Record<string, unknown>;
  permissions: string[];
};

/** What `PATCH /api/ss/me` accepts. Nothing else can be changed there (a role or an id in the body is a 400). */
export type MePatch = {
  name?: string;
  /** `null` clears the cell number. */
  cell?: string | null;
  /** Replaces the whole map: send every key. */
  notify?: Record<string, boolean>;
};

/** One line of the activity log as `GET /api/ss/activity` serves it. */
export type ActivityRowData = {
  id: number;
  at: string;
  actor: {
    kind: "person" | "agent" | "system";
    id: string | null;
    owner_admin_id: string | null;
  };
  action: string;
  target: { kind: string; id: string | null };
  details: unknown;
};

export type ActivityQuery = {
  /** `person:<admin id>`, `agent:<slug>` or `system`. */
  who?: string;
  /** One action, such as `admin.role_changed`. */
  what?: string;
  /** RFC 3339 instants. */
  from?: string;
  to?: string;
  /** The `next` of the page before. */
  cursor?: string;
};

export type ActivityPageData = { rows: ActivityRowData[]; next: string | null };

/** `GET /api/ss/standin`, as far as the People page reads it. */
export type StandInData = {
  standIn: {
    id: string;
    name: string;
    role: string;
    canApprove: boolean;
  } | null;
  afterMinutes: number;
  dailyList: { deadlineMinute: number; send: boolean };
  posts: { deadlineDay: number; deadlineMinute: number; schedule: boolean };
  moneyWaits: boolean;
};

export type InviteInput = {
  name: string;
  email: string;
  role: SettingsRole;
  days: number;
};

/** The relay calls the Settings pages make. */
export type SettingsApi = {
  admins(): Promise<{ admins: AdminRowData[] }>;
  changeRole(adminId: string, role: SettingsRole): Promise<void>;
  roles(): Promise<RolesResponse>;
  me(): Promise<MeData>;
  updateMe(patch: MePatch): Promise<MeData>;
  devices(): Promise<{ devices: DeviceRowData[] }>;
  signOutDevice(pubkey: string): Promise<void>;
  signOutEverywhere(): Promise<void>;
  activity(query: ActivityQuery): Promise<ActivityPageData>;
  standin(): Promise<StandInData>;
  /** `PUT /api/ss/settings/{key}`. */
  putSetting(key: string, value: unknown): Promise<void>;
  inviteAdmin(input: InviteInput): Promise<void>;
};

/** What the Settings pages need from the app: the relay calls and what to do when this computer was signed out. */
export type SettingsServices = {
  api: SettingsApi;
  /** This computer was signed out (Sign out everywhere, or this one): the app goes back to Sign in. */
  onSignedOut: () => void;
};
