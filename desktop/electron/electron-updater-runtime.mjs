// electron-updater is CommonJS: Electron's ESM loader does not always see `autoUpdater` as a named export (Electron
// 44 does not), so it is read off the default export, which always works.
import electronUpdater from "electron-updater";
import { createMacSelfUpdater } from "./mac-self-update.mjs";
import {
  createElectronUpdaterService,
  resolveUpdateMetadataUrl,
  UPDATE_METADATA_URL,
} from "./updater-service.mjs";

const { autoUpdater } = electronUpdater;

export { autoUpdater };
export {
  createElectronUpdaterService,
  createMacSelfUpdater,
  resolveUpdateMetadataUrl,
  UPDATE_METADATA_URL,
};
