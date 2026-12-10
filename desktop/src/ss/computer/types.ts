// The wire shapes of the computers and agents endpoints (crates/buzz-relay/src/ss/computers.rs and agents.rs), and the two
// seams the computer code runs through: the relay API and the native host. Both are injected, so the screens and the
// heartbeat can be tested with plain fakes and never touch a network, a disk or the operating system's key store.

export type ComputerPlatform = "macos" | "windows";

/** The AI runner check a computer reports with a heartbeat. */
export type AiStatus = {
  runner: "claude_code" | "codex";
  signedIn: boolean;
  testOk: boolean;
  /** RFC 3339. */
  checkedAt: string;
  detail: "ok" | "not_installed" | "not_signed_in" | "test_failed" | "timeout";
};

/** One computer as `GET /api/ss/computers` lists it. */
export type ComputerRecord = {
  id: string;
  name: string;
  platform: ComputerPlatform;
  appVersion: string;
  buildsFolder: string;
  buildsFolderBytes: number;
  lastHeartbeatAt: string;
  linkedAt: string;
  online: boolean;
  /** `home` while any agent runs on it, `standing_by` otherwise. */
  role: "home" | "standing_by";
  /** The slugs of the agents that run on it. */
  agents: string[];
  ai: AiStatus | null;
  thisComputer: boolean;
  jobsWaiting: number;
};

export type ComputersResponse = {
  computers: ComputerRecord[];
  /** Whether any agent has a home computer, over every computer, not only the ones listed. */
  agentsHaveHome: boolean;
  /** More computers exist than the list holds (it keeps the oldest 200 and this device's own). */
  truncated?: boolean;
};

export type HeartbeatBody = {
  appVersion: string;
  buildsFolder: string;
  buildsFolderBytes: number;
  ai?: AiStatus;
};

/** What the relay answers a failed call with. `code` is the relay's error code (`agents_have_a_home`, `device_signed_out`). */
export class ComputerApiError extends Error {
  readonly status: number;
  readonly code: string;
  constructor(status: number, code: string, message: string) {
    super(message);
    this.name = "ComputerApiError";
    this.status = status;
    this.code = code;
  }
}

/** The relay calls the computer screens make. The app wires these to `ssApi` (signed requests); tests pass fakes. */
export type ComputerApi = {
  /** `POST /api/ss/computers`: links this device as a computer. Linking twice returns the same id. */
  link(input: {
    name: string;
    platform: ComputerPlatform;
    appVersion: string;
  }): Promise<{ id: string }>;
  /** `POST /api/ss/computers/{id}/heartbeat`. */
  heartbeat(
    id: string,
    body: HeartbeatBody,
  ): Promise<{ heartbeatSeconds: number }>;
  /** `GET /api/ss/computers`. */
  list(): Promise<ComputersResponse>;
  /** `PATCH /api/ss/computers/{id}`. */
  rename(id: string, name: string): Promise<void>;
  /** `POST /api/ss/agents/home`: rejects with `agents_have_a_home` (409) when another computer already has them. */
  setHome(computerId: string): Promise<void>;
  /** The value in force of one `computers.*` setting. */
  getSetting(key: string): Promise<number>;
  /** Saves one `computers.*` setting (a new version). Rejects with a `SettingsSaveError` when the server refuses it. */
  saveSetting(key: string, value: number): Promise<void>;
  /** The connection check of Task 15. Left out until that task lands: the first run then treats step 4 as passed. */
  checkConnections?(): Promise<{ problem?: { name: string; message: string } }>;
};

/** What only the desktop shell can do. In the browser harness and in e2e these are stubs. */
export type NativeHost = {
  platform: ComputerPlatform;
  /** The version of the app that is running. */
  appVersion: string;
  /** The folder the person's home is in, as the shell knows it ("/Users/ada", "C:\\Users\\ada"). */
  homeDir: string;
  /** The operating system's name for the computer, offered as the default name. */
  deviceName: string;
  /** Opens the native folder picker. Resolves with the chosen folder, or `null` when the person cancels. */
  chooseFolder(startAt: string): Promise<string | null>;
  /** The size of a folder in bytes, counted by the shell (the web view cannot read the disk). Rejects when it cannot. */
  folderSize(path: string): Promise<number>;
  /** The AI runner check, when this computer runs one. */
  checkAi?(): Promise<AiStatus>;
};
