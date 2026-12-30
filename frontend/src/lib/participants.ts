// Rules for the names of a recording's participants, the same as `clean_participants` in Rust.
import type { Speaker } from "./types";

/** Why a name was not added. */
export interface ParticipantProblem {
  kind: "repeated" | "email" | "too_long" | "too_many";
  name: string;
}

/** What the field holds. It outlives a visit to another screen. */
export interface ParticipantList {
  names: string[];
  /** Typed but not added yet. */
  draft: string;
  problem: ParticipantProblem | null;
  /** The people of the speaker library, as the field last read them, and the guests of the event. */
  library: string[];
}

export const NO_PARTICIPANTS: ParticipantList = { names: [], draft: "", problem: null, library: [] };

export const MAX_PARTICIPANTS = 30;
export const MAX_PARTICIPANT_CHARS = 50;

const INVISIBLE = /[\u00AD\u200B\u200E\u200F\u202A-\u202E\u2060\u2066-\u2069\uFEFF]/g;
const SEPARATOR = /[,，、]/;

/** Compare names ignoring case and character width. */
export const nameKey = (name: string) => name.normalize("NFKC").toLowerCase();

/** Whether two names mean one person: 「佐藤 花子」 and 「佐藤花子」 do. The same as `person_key` in Rust. */
export const personKey = (name: string) => nameKey(name).replace(/\s/g, "");

/** Whether it is the label of a person in the same room (ADR-0085). The same as `is_room_label` in Rust. */
const isRoomLabel = (label: string) => /^(同席者|In-room )/.test(label);

/**
 * The only other speaker with this name, if the two can be joined (#606): neither is the user, and both
 * or none are in the same room.
 */
export function namesake(speakers: Speaker[], id: string, name: string): Speaker | null {
  const named = speakers.find((s) => s.id === id);
  const others = speakers.filter((s) => s.id !== id && personKey(s.display_name ?? "") === personKey(name));
  if (!named || others.length !== 1 || [id, others[0].id].includes("self")) return null;
  return isRoomLabel(named.label) === isRoomLabel(others[0].label) ? others[0] : null;
}

/** Whether the name, or a word of it, begins with the text, which is a [nameKey]. */
const beginsWord = (name: string, text: string) => ` ${nameKey(name)}`.includes(` ${text}`);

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
 * Add the typed names, separated by commas, written as in the library. Names that are not allowed
 * stay in `draft` to be corrected, and `problem` is about the first of them. A repeated name is on
 * the list already.
 */
export function addTyped(list: ParticipantList): ParticipantList {
  let names = list.names;
  const problems: ParticipantProblem[] = [];
  for (const part of list.draft.split(SEPARATOR)) {
    const key = nameKey(clean(part));
    const next = addName(names, list.library.find((name) => nameKey(name) === key) ?? part);
    names = next.names;
    if (next.problem) problems.push(next.problem);
  }
  const refused = problems.filter((p) => p.kind !== "repeated");
  const draft = refused.map((p) => p.name).join(", ");
  return { ...list, names, draft, problem: refused[0] ?? problems[0] ?? null };
}

/** What Stop saves. Names that are typed but not added count too, except the `refused` ones. */
export function finishParticipants(list: ParticipantList = NO_PARTICIPANTS): { names: string[]; refused: string } {
  const { names, draft } = addTyped(list);
  return { names, refused: draft };
}

/** The guests of the calendar event that can be added and are not on the list, once each (#523). */
export function guestsToAdd(names: string[], guests: string[] = []): string[] {
  const seen = new Set(names.map(nameKey));
  return guests
    .map(clean)
    .filter((name) => name !== "" && !addName([], name).problem && !seen.has(nameKey(name)) && seen.add(nameKey(name)));
}

/**
 * Add the guests in order. At the limit the rest stay out, and `problem` says why. Text that begins
 * the only added name, or a word of it, was a search for it, so Stop must not save it as one more
 * person. Other text stays, with its problem.
 */
export function addGuests(list: ParticipantList, guests: string[]): ParticipantList {
  let names = list.names;
  for (const guest of guests) {
    const next = addName(names, guest);
    if (next.problem) return { ...list, names, problem: next.problem };
    names = next.names;
  }
  const searched = guests.length === 1 && beginsWord(guests[0], nameKey(clean(list.draft)));
  const draft = searched ? "" : list.draft;
  return { ...list, names, draft, problem: draft === "" ? null : list.problem };
}

/** Whom to suggest: the guests first, written as in the library, then the other people. */
export function withGuests(library: string[], guests: string[] = []): string[] {
  return [...guests.map((guest) => library.find((name) => nameKey(name) === nameKey(guest)) ?? guest), ...library];
}

/**
 * Up to five people of the library that match the typed text and can be added, best first. The
 * first `guests` of them are [withGuests]: only a name that is all of the text comes before them.
 */
export function suggestPeople(list: ParticipantList, guests = 0): string[] {
  const query = nameKey(clean(list.draft));
  if (query === "") return [];
  // Two people of the library can have the same name, and only the name is saved.
  const seen = new Set(list.names.map(nameKey));
  const invited = new Set(list.library.slice(0, guests));
  const rank = (name: string) =>
    nameKey(name) === query ? 0 : invited.has(name) ? 1 : nameKey(name).startsWith(query) ? 2 : 3;
  return list.library
    .filter((name) => {
      const key = nameKey(name);
      // The library takes any name, also one that is not allowed here.
      return key.includes(query) && !seen.has(key) && !addName([], name).problem && seen.add(key);
    })
    .sort((a, b) => rank(a) - rank(b))
    .slice(0, 5);
}
