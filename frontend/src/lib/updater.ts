// In-app updates via Tauri v2.

import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";

export type UpdateProgress =
  | { status: "idle" }
  | { status: "downloading"; downloaded: number; total: number | null }
  | { status: "ready" }
  | { status: "error"; message: string };

/**
 * Check for updates. Return null if current.
 */
export async function checkForUpdate(): Promise<Update | null> {
  try {
    return await check();
  } catch (e) {
    console.warn("[updater] check failed:", e);
    return null;
  }
}

/**
 * Download, install and restart with progress updates.
 */
export async function downloadAndApply(
  update: Update,
  onProgress?: (p: UpdateProgress) => void,
): Promise<void> {
  let downloaded = 0;
  let total: number | null = null;

  await update.downloadAndInstall((event) => {
    switch (event.event) {
      case "Started":
        total = event.data.contentLength ?? null;
        onProgress?.({ status: "downloading", downloaded: 0, total });
        break;
      case "Progress":
        downloaded += event.data.chunkLength;
        onProgress?.({ status: "downloading", downloaded, total });
        break;
      case "Finished":
        onProgress?.({ status: "ready" });
        break;
    }
  });

  await relaunch();
}
