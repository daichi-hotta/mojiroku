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
  const ref = new URLSearchParams(location.search).get("ref");
  if (!ref || window.mojirokuLeaving) return;

  const query = new URLSearchParams({ ref });
  fetch(`/arrival?${query}`, { method: "POST", keepalive: true }).catch(() => {});
  for (const link of document.querySelectorAll<HTMLAnchorElement>('a[href="/download"]')) {
    link.href = `/download?${query}`;
  }

  // Clear the query, so that a reload or a copied address does not count again. Names that other sites
  // add (fbclid) go too: with them, the header's link to /#download would load the page anew.
  history.replaceState(history.state, "", location.pathname + location.hash);
}
