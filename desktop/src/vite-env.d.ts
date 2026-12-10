/// <reference types="vite/client" />

interface ImportMetaEnv {
  readonly COLONY_GOOGLE_DESKTOP_CLIENT_ID?: string;
  /** `canary` for the team's early builds: held (not yet built) admin sections open as holding pages. */
  readonly VITE_SS_CHANNEL?: string;
}

declare const __COLONY_LOGO_DEV_TOKEN__: string;
