// Builds the `tudoli` CLI and places it where Tauri expects sidecar binaries:
// src-tauri/binaries/tudoli-<target-triple>[.exe]
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, chmodSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const release = process.argv.includes("--release");
const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const triple = execFileSync("rustc", ["--print", "host-tuple"]).toString().trim();
const ext = process.platform === "win32" ? ".exe" : "";

execFileSync("cargo", ["build", "-p", "tudoli-cli", ...(release ? ["--release"] : [])], {
  cwd: root,
  stdio: "inherit",
});

const src = join(root, "target", release ? "release" : "debug", `tudoli${ext}`);
const destDir = join(root, "apps", "desktop", "src-tauri", "binaries");
mkdirSync(destDir, { recursive: true });
const dest = join(destDir, `tudoli-${triple}${ext}`);
copyFileSync(src, dest);
if (!ext) chmodSync(dest, 0o755);
console.log(`sidecar ready: ${dest}`);
