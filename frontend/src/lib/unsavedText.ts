// Text that is being typed and is only on the screen. A recording started or stopped from the menu bar or with its
// keys opens no other page over it (#630).
import { useEffect } from "react";

let open = 0;

/** Somebody is typing here, until cleanup. */
export function markUnsavedText(): () => void {
  open += 1;
  let marked = true;
  return () => {
    if (marked) open -= 1;
    marked = false;
  };
}

export const hasUnsavedText = (): boolean => open > 0;

/** For an editor whose text is lost when its page is left. */
export function useUnsavedText(typing: boolean): void {
  useEffect(() => (typing ? markUnsavedText() : undefined), [typing]);
}
