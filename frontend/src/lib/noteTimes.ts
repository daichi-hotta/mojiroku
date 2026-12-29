// Times in the user's own note: "[12:34] text" at the start of a line is a moment of the recording.
import { formatTimestamp } from "@/lib/types";

// The brackets tell a moment from a time of day that somebody writes down ("10:30 lunch").
const TIME = /^\s*(?:[-*・]\s*)?\[(?:(\d{1,2}):([0-5]\d)|(\d{1,3})):([0-5]\d)\]\s*(.*)$/;

export interface NoteTime {
  /** As it stands in the note, without the brackets. */
  time: string;
  ms: number;
  text: string;
}

function read(line: string): NoteTime | null {
  const m = TIME.exec(line);
  if (!m) return null;
  const [, h, min, minutes, sec, text] = m;
  const total = (Number(h ?? 0) * 60 + Number(min ?? minutes)) * 60 + Number(sec);
  return { time: line.slice(line.indexOf("[") + 1, line.indexOf("]")), ms: total * 1000, text: text.trim() };
}

export const noteTimes = (note: string): NoteTime[] => note.split("\n").flatMap((line) => read(line) ?? []);

/**
 * What to insert and where: the time goes before the line of the cursor, or on a new line after it when that has
 * one. Without a cursor it gets a line of its own at the end.
 */
export function timeToInsert(note: string, cursor: number | null, ms: number): { at: number; text: string } {
  if (cursor === null) {
    const text = `[${formatTimestamp(ms)}] `;
    return { at: note.length, text: note === "" || note.endsWith("\n") ? text : `\n${text}` };
  }
  // A negative position counts as 0 there, which would find a line break at the very start.
  const start = cursor === 0 ? 0 : note.lastIndexOf("\n", cursor - 1) + 1;
  const next = note.indexOf("\n", cursor);
  const end = next < 0 ? note.length : next;
  const time = `[${formatTimestamp(ms)}] `;
  return read(note.slice(start, end)) ? { at: end, text: `\n${time}` } : { at: start, text: time };
}
