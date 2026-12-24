// Rules for the names of a recording's participants, the same as `clean_participants` in Rust.

/** What the field holds: the names, and the text that is typed but not added yet. */
export interface ParticipantList {
  names: string[];
  draft: string;
}

export const NO_PARTICIPANTS: ParticipantList = { names: [], draft: "" };

export const MAX_PARTICIPANTS = 30;
export const MAX_PARTICIPANT_CHARS = 50;

/** Why a name was not added. */
export interface ParticipantProblem {
  kind: "repeated" | "email" | "too_long" | "too_many";
  name: string;
}

const INVISIBLE = /[\u00AD\u200B\u200E\u200F\u202A-\u202E\u2060\u2066-\u2069\uFEFF]/g;
const SEPARATOR = /[,，、]/;

/** Compare names ignoring case and character width. */
export const nameKey = (name: string) => name.normalize("NFKC").toLowerCase();

const clean = (name: string) => name.replace(INVISIBLE, "").replace(/\p{Cc}/gu, " ").trim();

/** How many commas the text has. A new one ends a name, so that it is added without Enter. */
export const separators = (text: string) => text.split(SEPARATOR).length - 1;

/** An input drops line breaks, so a pasted list with one name per line needs commas instead. */
export const linesToCommas = (text: string) => text.trim().replace(/\s*[\r\n]+\s*/g, ", ");

/** Add one name as it is, also when it has a comma, as names of the library may. */
export function addName(names: string[], raw: string): { names: string[]; problem: ParticipantProblem | null } {
  const name = clean(raw);
  if (name === "") return { names, problem: null };
  const key = nameKey(name);
  const kind = key.includes("@")
    ? "email"
    : [...name].length > MAX_PARTICIPANT_CHARS
      ? "too_long"
      : names.some((n) => nameKey(n) === key)
        ? "repeated"
        : names.length >= MAX_PARTICIPANTS
          ? "too_many"
          : null;
  return kind ? { names, problem: { kind, name } } : { names: [...names, name], problem: null };
}

/**
 * Add the typed names, separated by commas. Names that are not allowed stay in `draft` to be
 * corrected, and `problem` is about the first of them. A repeated name is on the list already.
 */
export function addTyped(list: ParticipantList): ParticipantList & { problem: ParticipantProblem | null } {
  let names = list.names;
  const problems: ParticipantProblem[] = [];
  for (const part of list.draft.split(SEPARATOR)) {
    const next = addName(names, part);
    names = next.names;
    if (next.problem) problems.push(next.problem);
  }
  const refused = problems.filter((p) => p.kind !== "repeated");
  return { names, draft: refused.map((p) => p.name).join(", "), problem: refused[0] ?? problems[0] ?? null };
}

/** The names to save at Stop. Names that are typed but not added count too, if they are allowed. */
export const namesToSave = (list: ParticipantList | undefined) => (list ? addTyped(list).names : []);

/** Up to five people of the library that match the typed text and are not on the list, best first. */
export function suggestPeople(list: ParticipantList, library: string[]): string[] {
  const query = nameKey(clean(list.draft));
  if (query === "") return [];
  // Two people of the library can have the same name, and only the name is saved.
  const seen = new Set(list.names.map(nameKey));
  const rank = (name: string) => (nameKey(name) === query ? 0 : nameKey(name).startsWith(query) ? 1 : 2);
  return library
    .filter((name) => {
      const key = nameKey(name);
      return key.includes(query) && !seen.has(key) && seen.add(key);
    })
    .sort((a, b) => rank(a) - rank(b))
    .slice(0, 5);
}
