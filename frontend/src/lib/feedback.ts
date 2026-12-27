// Open the beta feedback form.
//
// Prefill app and OS versions to aid triage.
import { getVersion } from "@tauri-apps/api/app";
import { openUrl } from "@tauri-apps/plugin-opener";
import { arch, version as osVersion } from "@tauri-apps/plugin-os";

import { isWindows } from "./platform";

/** Public beta feedback URL. */
const FORM_BASE =
  "https://docs.google.com/forms/d/e/1FAIpQLSewPo-AEf6Hg3qRGi24eB5i4qBKkqLrtKrdI59BdKzEDae4IQ/viewform";

// Match entry IDs to the form schema.
const ENTRY_APP_VERSION = "entry.414119274"; // Prefilled app version
const ENTRY_OS_VERSION = "entry.12617430"; // Optional macOS version
const ENTRY_MAC_TYPE = "entry.1946377959"; // Required Mac type

// Map architectures to exact form option labels.
const MAC_TYPE_BY_ARCH: Record<string, string> = {
  aarch64: "Apple Silicon（M1以降）",
  x86_64: "Intel",
};

/**
 * Open feedback in the external browser.
 */
export async function openFeedbackForm(): Promise<void> {
  // Encode spaces as %20 as tested on macOS.
  const parts = ["usp=pp_url"];
  const add = (key: string, value: string) => parts.push(`${key}=${encodeURIComponent(value)}`);

  if (ENTRY_APP_VERSION) {
    try {
      add(ENTRY_APP_VERSION, await getVersion());
    } catch {
      /* Open even without the app version. */
    }
  }

  // Read version and architecture from plugin-os.
  try {
    add(ENTRY_OS_VERSION, isWindows ? `Windows ${osVersion()}` : osVersion());
  } catch {
    /* OS version unavailable. */
  }
  try {
    const macType = isWindows ? undefined : MAC_TYPE_BY_ARCH[arch()];
    if (macType) add(ENTRY_MAC_TYPE, macType); // Leave unknown architectures unselected.
  } catch {
    /* Architecture unavailable. */
  }

  await openUrl(`${FORM_BASE}?${parts.join("&")}`);
}
