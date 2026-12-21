# ADR-0054: Optional mojiroku accounts with Apple and Google sign-in, stored in Cloudflare D1

- Date: 2026-12-21
- Status: Proposed (draft for @daichi-hotta's review; nothing is built yet. The build waits until after the January launch work.)
- Related: Issue #266 (accounts), Issue #265 (claude.ai relay, the first feature behind an account),
  [ADR-0053](ADR-0053_Connect_Claude_on_the_same_Mac_and_reach_claude.ai_through_a_mojiroku_relay.md) (accounts as the local-only line),
  [ADR-0019](ADR-0019_連携のOAuthワンクリック化.md) (browser sign-in with a loopback redirect, Worker broker),
  [ADR-0025](ADR-0025_リモートMCPをOAuthゲートウェイとTunnelで公開.md) (today's single-user gateway), #254 (paid tier)

## Context

ADR-0053 makes a mojiroku account the line between local-only and server features. Without an
account, no meeting content reaches a server that mojiroku runs. With one, the user can turn on
server features one by one, starting with the claude.ai relay (#265). This ADR decides how the
account itself works, so that #266 can be built.

The account has three jobs. It proves to mojiroku's Workers that a request comes from a given person.
It lets the claude.ai connector's `/authorize` page (#265) sign in the same person in a browser. It
gives the user one place to delete everything mojiroku's servers hold about them.

The constraints come from earlier decisions. The app must work exactly as today without signing in.
The local tier keeps a $0 running cost. The first users are students, developers and hobbyists on
a Mac, and Windows may follow (#194).

## Decision

### 1. Sign-in: Sign in with Apple and Google; no email link for now

| | Sign in with Apple (chosen) | Google (chosen) | Email link or code (later, if asked) | Hosted auth service (Clerk, Firebase Auth, Supabase Auth) |
|---|---|---|---|---|
| Fit for the first users | Every Mac user has an Apple Account | Most students and developers have one; covers Windows later | Works for anyone with an inbox | Same providers as the first two |
| Running cost | $0 (the Apple Developer Program is already paid for Developer ID signing, ADR-0022) | $0 | Cloudflare Email Sending reaches arbitrary recipients only on Workers Paid ($5/month, 3,000 mails included) | Free tiers exist, but identities live with one more company |
| Work for mojiroku | A Services ID, a client-secret JWT signed with a key from the developer account, ID token checks | A Web-type OAuth client with `openid email` only, ID token checks | Mail domain setup, deliverability, rate limits against mail bombing | Less code, but a second dashboard and SDK, and moving away later is hard |
| Problems | Email may be a private relay address | Needs brand verification for the name and logo on the consent screen (minutes to 2 to 3 business days) | A link opened on the phone signs in the phone, not the Mac, so a typed code would be needed | Contradicts keeping every server piece on Cloudflare Workers like the existing gateway |

Apple and Google are chosen because neither needs mail sending, passwords or recovery flows. The
provider handles two-factor checks and lost-password recovery. Email sign-in is left out because
sending to any address breaks the $0 free tier and the cross-device link problem needs extra work.
If users without Apple or Google ask for it, add a 6-digit email code later, not a link.

Two settings are fixed for the providers.

- Google sign-in gets **its own Google Cloud project**, separate from the Calendar client of
  ADR-0019. That client asks for a sensitive scope and is unverified, with a 100-user cap. Sign-in
  needs only non-sensitive scopes, so it can be published and brand-verified on its own.
- mojiroku asks for no name or profile picture, only the provider's user ID and email.

Each provider identity is its own account. A user who signs in with Apple one day and Google the next
gets two accounts, and Settings shows which provider the current one uses. Linking accounts by
matching email addresses is not done: Apple relay addresses never match, and matching on email lets
whoever controls an address take over an account.

### 2. Flow: the browser signs in, the app receives a one-time code

```mermaid
sequenceDiagram
    participant App as mojiroku app
    participant Browser as Default browser
    participant Acc as account.mojiroku.com (Worker)
    participant IdP as Apple / Google
    App->>Browser: open /signin?client=mac&port=8765&state&code_challenge (PKCE S256)
    Browser->>Acc: choose "Continue with Apple" or "Google"
    Acc->>IdP: OpenID Connect authorize
    IdP->>Acc: callback with code
    Acc->>IdP: exchange code, verify ID token (signature, iss, aud, nonce, exp)
    Acc->>Browser: 302 to http://127.0.0.1:8765/?code&state
    Browser->>App: loopback receives code
    App->>Acc: POST /token (code + PKCE verifier)
    Acc->>App: refresh token + access token
```

This reuses the loopback listener, PKCE code and fixed ports (`8765` to `8767`) of ADR-0019
(`src-tauri/src/oauth.rs`). One thing changes from ADR-0019: the redirect carries a one-time code
that expires in 60 seconds, not the credential itself. The token is fetched by the app with the PKCE
verifier, so it never appears in browser history.

The same `/signin` page also serves the browser alone. After sign-in it sets an HttpOnly, Secure,
SameSite=Lax session cookie on `account.mojiroku.com` for 1 hour. The claude.ai `/authorize` page of
#265 and the web deletion page (section 5) use this cookie.

### 3. Tokens: only a refresh token is kept on the Mac

| Token | Form | Lifetime | Where it lives |
|---|---|---|---|
| Refresh token | 256-bit random, opaque | Expires after 180 days unused; replaced on every use | Mac keychain; D1 keeps only its SHA-256 hash |
| Access token | JWT signed by the account Worker (ES256), with the account ID and session ID | 15 minutes | App memory only |

The app asks for an access token only when it calls a server, for example when Settings › Account
opens or a server feature is turned on. It does not refresh on a timer, which keeps D1 writes low
(section 6). A refresh token that was already replaced and is used again signs out that session,
because it means the token was copied.

Other Workers check the JWT with the account Worker's public key and need no database read. A feature
that must stop within a minute of sign-out, such as the relay (#265), also checks its own device row
on each request instead of trusting a 15-minute token.

### 4. Storage: one D1 database owned by a new `account` Worker

A new Worker `workers/account` runs at `account.mojiroku.com` and owns one D1 database. The MCP
gateway and the later relay call it through a service binding; they do not bind its database. A
service binding call is not billed as an extra request.

D1 is chosen over KV for three reasons. KV is eventually consistent, so a sign-out or deletion could
take up to about a minute to reach every location. KV's free tier allows 1,000 writes a day, which
token rotation would use up quickly. Accounts need unique keys and deletes that cover several
tables, which D1 does in one batch.

The account stores the rows below and nothing else.

| Table | Columns | Why |
|---|---|---|
| `accounts` | `id` (random, not derived from the provider), `created_at`, `last_seen_at` | The account itself; `last_seen_at` for the inactivity rule in section 5 |
| `identities` | `provider` (`apple` / `google`), `subject` (the provider's user ID), `account_id`, `email`, `created_at`; unique on (`provider`, `subject`) | Find the account at sign-in; show "signed in as" in Settings |
| `sessions` | `id`, `account_id`, `client` (`mac` / `web`), `app_version`, `refresh_hash`, `created_at`, `last_used_at`, `revoked_at` | One row per signed-in Mac or browser; sign-out and token reuse checks |
| `apple_tokens` | `account_id`, Apple refresh token encrypted with AES-GCM under a Worker secret | Only to revoke the Apple grant when the account is deleted (Apple TN3194) |
| `devices` | Defined in #265 (device ID, secret hash, name) | The Macs registered for the relay |

What it does not store: names, profile pictures, IP addresses, meeting content of any kind,
recordings, transcripts, summaries or usage analytics. Worker log lines carry the account ID only,
never an email or a token.

### 5. Deletion: immediate, from the app or the web

Deletion starts from Settings › Account › Delete account, or from `account.mojiroku.com` after
signing in in a browser, for a user who no longer has the Mac.

| Step | What happens |
|---|---|
| 1 | One D1 batch deletes the account's rows in `devices`, `sessions`, `identities`, `apple_tokens` and `accounts` |
| 2 | For Apple accounts, the stored token is sent to Apple's `/auth/revoke`, so mojiroku disappears from the user's Apple Account settings |
| 3 | For Google accounts, no Google token is held; the confirmation page links to Google's third-party connections page |
| 4 | Server features revoke their own state: the relay closes the Mac's connection, deletes its Durable Object storage and revokes claude.ai grants (#265) |
| 5 | The app deletes the refresh token and device secret from the keychain and turns off every server feature |

Meetings on the Mac are not touched, and the confirmation dialog says so.

Apple's server-to-server notifications endpoint is registered too. A `consent-revoked` or
`account-delete` event deletes the account in the same way, so removing mojiroku from Apple Account
settings is enough.

Two copies outlive the delete for a short, fixed time. D1 Time Travel keeps a restorable history
for 7 days on Workers Free and 30 days on Workers Paid; it is always on. Workers Logs keep 7 days of
log lines, which hold account IDs only. The privacy policy therefore says that deleted account data
leaves backups within 30 days.

Accounts with no sign-in or token use for 2 years are deleted the same way, by a daily Cron Trigger.

### 6. Cost: inside the free tier until thousands of daily users

Each sign-in writes about 4 rows. Each access-token request writes 2 rows (the replaced session hash
and `last_seen_at`). Assume 1,000 accounts that each open Settings or use a server feature 5 times a
day.

| Resource | Free tier per day | Estimated use at 1,000 accounts |
|---|---|---|
| D1 rows written | 100,000 | about 10,000 |
| D1 rows read | 5,000,000 | under 50,000 |
| D1 storage | 5 GB | about 2 MB (about 2 KB per account) |
| Worker requests (account Worker) | 100,000, shared by all Workers on the account | about 5,000 |

The account Worker shares the 100,000-request daily limit with the landing Worker (`/oauth/*`,
`/updater/latest.json`) and the MCP gateway; static assets do not count. The relay (#265) will reach
that limit long before accounts do. Workers Paid ($5/month) raises it to 10 million requests and
50 million D1 row writes a month, which covers accounts far beyond the first year's users. Whether
that cost moves to the paid tier is decided in #254.

### 7. What the privacy policy and the app must say

Before accounts ship, the privacy policy (`landing/src/components/PrivacyPolicy.astro`) and the
app's privacy section say the following. Each statement must be true in the code.

- An account stores the provider, the provider's user ID, the email the provider gives, sign-in
  sessions and timestamps. Cloudflare stores it, in the United States or elsewhere.
- mojiroku's servers keep no meeting content. Nobody at mojiroku reads meeting content. It is never
  used to train AI.
- Without an account, nothing is sent to mojiroku's servers except the update check and the OAuth
  brokers of ADR-0019, which see tokens and never meetings.
- How to delete the account, and that backups drop it within 30 days.

The wording does not claim end-to-end encryption. The relay (#265) handles plain text in memory,
because claude.ai must read it.

## Consequences

- The app gains Settings › Account (sign in, signed-in email and provider, sign out, delete). No local
  feature asks for sign-in, and the landing page's "free, no sign-up" stays true.
- mojiroku now holds personal data (email addresses), so a breach of the account database would
  expose who uses mojiroku. It would not expose meetings, which never reach it.
- mojiroku runs one more Worker, one D1 database, an Apple Services ID with a signing key, and a Google
  Cloud project. The Apple client-secret JWT expires after at most 6 months and is re-signed by the
  Worker from the stored key, so it needs no manual renewal.
- README and ADR-0027's "local, nothing sent" claim are reworded to name the account line, as #266
  already lists.

## Open questions for review

1. Is 2 years of inactivity the right point for automatic deletion, or should unused accounts stay?
2. Should Google sign-in ship with Apple, or follow once Windows (#194) is decided?
