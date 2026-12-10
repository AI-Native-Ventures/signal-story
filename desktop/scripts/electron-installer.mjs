import { spawn } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import semver from "semver";

const desktop = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const platformTargets = {
  "darwin-arm64": { flag: "mac", targets: ["dmg", "zip"], appBundle: true },
  "win32-x64": { flag: "win", targets: ["nsis"], appBundle: false },
};

export function createInstallerConfig({
  desktopPath,
  platform,
  arch,
  version,
  signed,
}) {
  const target = platformTargets[`${platform}-${arch}`];
  if (!target) {
    throw new Error("Installer target must be darwin-arm64 or win32-x64.");
  }
  if (!semver.valid(version)) {
    throw new Error(
      "The desktop package version must use semantic versioning.",
    );
  }

  const artifactLabel = signed ? "SIGNED" : "UNSIGNED";
  const config = {
    appId: "za.co.signalstory.admin.electron",
    productName: "Signal Story",
    asar: true,
    electronUpdaterCompatibility: ">= 2.16",
    artifactName: `Signal-Story-\${version}-${arch}-${artifactLabel}.\${ext}`,
    directories: { output: path.join(desktopPath, "dist-electron", "release") },
    publish: [
      {
        provider: "generic",
        url: "https://github.com/AI-Native-Ventures/signal-story/releases/latest/download/",
      },
    ],
    [target.flag]: {
      target: target.targets,
      icon: path.join(
        desktopPath,
        "src-tauri",
        "icons",
        platform === "win32" ? "icon.ico" : "icon.icns",
      ),
    },
  };

  if (platform === "win32") {
    config.win.verifyUpdateCodeSignature = signed;
    config.nsis = { oneClick: true, perMachine: false, allowElevation: true };
  }
  if (platform === "darwin") {
    config.mac = {
      ...config.mac,
      identity: signed ? undefined : null,
      hardenedRuntime: signed,
      gatekeeperAssess: false,
    };
    if (signed) {
      // A signed release signs, notarizes and staples the disk image after
      // electron-builder is done (scripts/sign-mac-disk-image.mjs). Stapling
      // rewrites the file, so its checksum must not be recorded here: keep the
      // disk image out of the update feed and build no blockmap for it. Macs
      // update from the zip, which stays in the feed.
      config.dmg = { sign: false, writeUpdateInfo: false };
    }
  }
  return config;
}

async function main(args) {
  // pnpm forwards a literal "--" ahead of script arguments, so accept it.
  const [platform, arch] = args[0] === "--" ? args.slice(1) : args;
  const packageJson = JSON.parse(
    await readFile(path.join(desktop, "package.json"), "utf8"),
  );
  const target = platformTargets[`${platform}-${arch}`];
  if (!target) {
    throw new Error("Installer target must be darwin-arm64 or win32-x64.");
  }
  const signed = process.env.COLONY_ELECTRON_SIGNED === "1";
  const config = createInstallerConfig({
    desktopPath: desktop,
    platform,
    arch,
    version: packageJson.version,
    signed,
  });
  const prepackaged = path.join(
    desktop,
    "dist-electron",
    `${platform}-${arch}`,
    ...(target.appBundle ? ["Signal Story.app"] : []),
  );
  const temporaryDirectory = await mkdtemp(
    path.join(os.tmpdir(), "colony-electron-builder-"),
  );
  const configPath = path.join(temporaryDirectory, "electron-builder.json");

  try {
    await writeFile(configPath, `${JSON.stringify(config, null, 2)}\n`);
    const command = process.platform === "win32" ? "pnpm.cmd" : "pnpm";
    const commandArgs = [
      "exec",
      "electron-builder",
      "--prepackaged",
      prepackaged,
      "--config",
      configPath,
      "--publish",
      "never",
      `--${target.flag}`,
      ...target.targets,
      `--${arch}`,
    ];
    const exitCode = await new Promise((resolve, reject) => {
      const child = spawn(command, commandArgs, {
        cwd: desktop,
        env: process.env,
        shell: process.platform === "win32",
        stdio: "inherit",
        windowsHide: true,
      });
      child.once("error", reject);
      child.once("exit", (code, signal) => {
        if (signal)
          reject(new Error(`electron-builder exited after ${signal}.`));
        else resolve(code ?? 1);
      });
    });
    if (exitCode !== 0) process.exitCode = exitCode;
  } finally {
    await rm(temporaryDirectory, { recursive: true, force: true });
  }
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  await main(process.argv.slice(2));
}
