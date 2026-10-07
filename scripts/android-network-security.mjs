import { copyFile, mkdir } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const releaseSource = fileURLToPath(new URL("../apps/native/src-tauri/android/release/", import.meta.url));

// Use a Release source-set overlay so the Debug dev-server policy stays intact.
// gen/android is disposable; every build restores these tracked resources.
export async function installReleaseNetworkSecurity(appDirectory) {
  const releaseDirectory = path.join(appDirectory, "src", "release");
  for (const relative of ["AndroidManifest.xml", "res/xml/renovel_network_security_config.xml"]) {
    const destination = path.join(releaseDirectory, relative);
    await mkdir(path.dirname(destination), { recursive: true });
    await copyFile(path.join(releaseSource, relative), destination);
  }
}
