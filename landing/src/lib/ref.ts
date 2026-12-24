// Count which link brought a visitor, such as mojiroku.com/?ref=zenn (ADR-0075).
//
// The name in the link is all that is sent. It stays in the open page: no cookie and no storage.

declare global {
  interface Window {
    /** Set by the language redirect in Layout.astro. */
    mojirokuLeaving?: boolean;
  }
}

export function countRef() {
  const url = new URL(location.href);
  const ref = url.searchParams.get("ref");
  if (!ref || window.mojirokuLeaving) return;

  const query = new URLSearchParams({ ref });
  fetch(`/arrival?${query}`, { method: "POST", keepalive: true }).catch(() => {});
  for (const link of document.querySelectorAll<HTMLAnchorElement>('a[href="/download"]')) {
    link.href = `/download?${query}`;
  }

  // Take the name out of the address, so that a reload or a copied address does not count again.
  url.searchParams.delete("ref");
  history.replaceState(history.state, "", url);
}
