// Rules for the names of a recording's participants, the same as `clean_participants` in Rust.

/** What the field holds: the names, and the text that is typed but not added yet. */
export interface ParticipantList {
  names: string[];
  draft: string;
}

export const NO_PARTICIPANTS: ParticipantList = { names: [], draft: "" };

export const MAX_PARTICIPANTS = 30;
export const MAX_PARTICIPANT_CHARS = 50;

export type ParticipantProblem = "repeated" | "email" | "too_long" | "too_many";

const INVISIBLE = /[\u00AD\u200B\u200E\u200F\u202A-\u202E\u2060\u2066-\u2069\uFEFF]/g;
const SEPARATORS = /[,，、\n]/;

/** Compare names ignoring case and character width. */
export const nameKey = (name: string) => name.normalize("NFKC").toLowerCase();

const clean = (name: string) => name.replace(INVISIBLE, "").replace(/\p{Cc}/gu, " ").trim();

/** Whether the text ends a name, so that it is added without Enter. */
export const hasSeparator = (text: string) => SEPARATORS.test(text);

/**
 * Add the typed names, separated by commas. The first name that cannot be added stays in `draft`
 * with everything after it, and `problem` says why.
 */
export function addTyped(list: ParticipantList): ParticipantList & { problem: ParticipantProblem | null } {
  const names = [...list.names];
  const parts = list.draft.split(SEPARATORS).map(clean);
  for (const [i, name] of parts.entries()) {
    if (name === "") continue;
    const key = nameKey(name);
    const problem = key.includes("@")
      ? "email"
      : [...name].length > MAX_PARTICIPANT_CHARS
        ? "too_long"
        : names.some((n) => nameKey(n) === key)
          ? "repeated"
          : names.length >= MAX_PARTICIPANTS
            ? "too_many"
            : null;
    if (problem) return { names, draft: parts.slice(i).filter(Boolean).join(", "), problem };
    names.push(name);
  }
  return { names, draft: "", problem: null };
}

/** The names to save at Stop. A name that is typed but not added counts too, if it is allowed. */
export const namesToSave = (list: ParticipantList | undefined) => (list ? addTyped(list).names : []);

/** Up to five people of the library that match the typed text and are not on the list. */
export function suggestPeople(list: ParticipantList, library: string[]): string[] {
  const query = nameKey(clean(list.draft));
  if (query === "") return [];
  const taken = new Set(list.names.map(nameKey));
  return library.filter((name) => nameKey(name).includes(query) && !taken.has(nameKey(name))).slice(0, 5);
}
