// mojiroku.com から配るリリースファイルと、その利用回数（ADR-0055, Issue #211 / #202）。
//
// - リリースファイルは R2 バケット `mojiroku-releases`（binding RELEASES）に置く。
//   レイアウト: `v{VERSION}/mojiroku-macos-aarch64.dmg`・`v{VERSION}/mojiroku-macos-aarch64.app.tar.gz`
//   （版ごとに上書きしない）と、バケット直下の `latest.json`（リリースのたびに最後に書き換える）。
// - R2 に latest.json が無い間は、従来どおり GitHub Releases の latest へフォールバックする。
//   これで「R2 の準備が済む前にデプロイしても壊れない」「CI が R2 へ上げ始めた版から切り替わる」。
// - 更新確認とダウンロードの回数を Analytics Engine（binding USAGE、dataset `mojiroku_usage`）に数える。
//   書くのはイベント名・アプリの版・OS ターゲット・アーキテクチャ・ボット判定の 0/1 だけ。
//   IP アドレス・User-Agent・識別子は書かない。
//
// index.ts（Worker の入口）から使う。入口のモジュールから関数を named export すると Workers が
// エントリポイントとして解釈しうるので、テスト用に export する関数はこのファイルに置く。

/** R2 の型のうち、この Worker が使う部分だけ（@cloudflare/workers-types は入れていない）。 */
export interface R2Object {
  size: number;
  httpEtag: string;
}
export interface R2ObjectBody extends R2Object {
  body: ReadableStream;
  text(): Promise<string>;
}
export interface R2Bucket {
  get(key: string): Promise<R2ObjectBody | null>;
  head(key: string): Promise<R2Object | null>;
}
/** Analytics Engine の書き込み口。writeDataPoint は非同期に送られ、await しない。 */
export interface AnalyticsEngineDataset {
  writeDataPoint(point: { blobs?: string[]; doubles?: number[]; indexes?: string[] }): void;
}

export interface ReleaseEnv {
  /** リリースファイルの R2 バケット。未設定（ローカル等）なら GitHub へフォールバックする。 */
  RELEASES?: R2Bucket;
  /** 利用回数の Analytics Engine データセット `mojiroku_usage`。未設定なら数えない。 */
  USAGE?: AnalyticsEngineDataset;
}

const GITHUB_LATEST = "https://github.com/daichi-hotta/mojiroku-releases/releases/latest/download";
const DMG = "mojiroku-macos-aarch64.dmg";
const UPDATE_ARCHIVE = "mojiroku-macos-aarch64.app.tar.gz";

/** /releases/v{VERSION}/{file}。返すのはこの 2 つのファイル名だけで、それ以外は 404（一覧も出さない）。 */
export const RELEASE_FILE =
  /^\/releases\/v(\d+\.\d+\.\d+(?:-[0-9A-Za-z.]+)?)\/(mojiroku-macos-aarch64\.(?:dmg|app\.tar\.gz))$/;

const CONTENT_TYPES: Record<string, string> = {
  [DMG]: "application/x-apple-diskimage",
  [UPDATE_ARCHIVE]: "application/gzip",
};

type Event = "update_check" | "download" | "dmg_file" | "update_file";

/**
 * 1 リクエストを 1 件数える。書くのは「何が・どの版で・どの OS 向けに」だけ。
 * IP アドレス・User-Agent・識別子は書かない（ADR-0055）。User-Agent はボット判定に使うだけで保存しない。
 * 書き込みの失敗で応答を壊さない（try で握り潰す）。
 *
 * blobs: [event, version, target, arch, bot]
 */
export function count(
  env: ReleaseEnv,
  event: Event,
  fields: { version?: string | null; target?: string | null; arch?: string | null; bot?: boolean },
): void {
  if (!env.USAGE) return;
  try {
    env.USAGE.writeDataPoint({
      indexes: [event],
      blobs: [
        event,
        label(fields.version),
        label(fields.target),
        label(fields.arch),
        fields.bot ? "1" : "0",
      ],
    });
  } catch {
    // 数えられなくても配信は続ける。
  }
}

/** クエリ由来の値は短い英数字だけ通す。任意の文字列（識別子の持ち込み）を保存しないため。 */
function label(value: string | null | undefined): string {
  if (!value) return "unknown";
  return /^[0-9A-Za-z._-]{1,32}$/.test(value) ? value : "other";
}

/**
 * deploy-landing.yml と release.yml が配信を確かめに来たときの `?v=`。アプリの起動ではないので数えない。
 * CI が起動するアプリのほうは、アプリ側が確認をやめる（MOJIROKU_NO_UPDATE_CHECK。ADR-0055）。
 */
const CI_CHECKS = ["deploy-check", "release-check"];

export function isCiCheck(version: string | null): boolean {
  return version !== null && CI_CHECKS.includes(version);
}

const BOT_UA =
  /bot|crawl|spider|slurp|curl|wget|python|go-http|java\/|okhttp|headless|preview|facebookexternalhit|scan|monitor/i;

/** ボットらしいかを User-Agent で雑に判定する（判定結果の 0/1 だけを保存し、UA 自体は保存しない）。 */
export function isBot(request: Request): boolean {
  const ua = request.headers.get("user-agent");
  return !ua || BOT_UA.test(ua);
}

/** R2 の latest.json を読む。無い・読めない・壊れているときは null（呼び出し側が GitHub へ倒す）。 */
async function r2Manifest(env: ReleaseEnv): Promise<{ text: string; version: string } | null> {
  if (!env.RELEASES) return null;
  try {
    const obj = await env.RELEASES.get("latest.json");
    if (!obj) return null;
    const text = await obj.text();
    const version = (JSON.parse(text) as { version?: unknown }).version;
    if (typeof version !== "string" || !/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.]+)?$/.test(version)) {
      return null;
    }
    return { text, version };
  } catch {
    return null;
  }
}

/**
 * Tauri v2 updater のマニフェスト配信。R2 の latest.json を 200 で返す。R2 にまだ無いときは、
 * 公開 mojiroku-releases の latest リリースに添付された latest.json をプロキシする（R2 移行前と同じ動き）。
 *
 * fail-closed: どちらからも取れないときは古い内容を返さず 503。アプリの checkForUpdate() は
 * 例外/取得失敗を握り潰して「更新なし」扱いにするため、503 は UI を壊さない。
 * 毎起動で叩かれるので 5 分キャッシュ（伝播は最大 5 分遅れるが無害）。
 */
export async function updaterManifest(env: ReleaseEnv): Promise<Response> {
  const headers = {
    "content-type": "application/json",
    "cache-control": "public, max-age=300",
  };
  const r2 = await r2Manifest(env);
  if (r2) return new Response(r2.text, { status: 200, headers });

  let r: Response;
  try {
    // cf.cacheTtl/cacheEverything は Cloudflare Workers のサブリクエストキャッシュ制御。
    // @cloudflare/workers-types を入れていないため RequestInit には無い → 型だけ拡張する。
    const init = {
      cf: { cacheTtl: 300, cacheEverything: true },
    } as RequestInit & { cf: { cacheTtl: number; cacheEverything: boolean } };
    r = await fetch(`${GITHUB_LATEST}/latest.json`, init);
  } catch {
    return new Response("manifest fetch failed", { status: 503 });
  }
  if (!r.ok) {
    // latest が無い/アセット未添付など。古い 200 を返さない（fail-closed）。
    return new Response("manifest unavailable", { status: 503 });
  }
  return new Response(r.body, { status: 200, headers });
}

/**
 * /download: 最新版の .dmg へ 302。R2 の latest.json の版の .dmg が R2 にあればそこへ、
 * 無ければ従来どおり GitHub Releases の latest へ。
 */
export async function download(url: URL, env: ReleaseEnv): Promise<Response> {
  const r2 = await r2Manifest(env);
  if (r2 && env.RELEASES) {
    const key = `v${r2.version}/${DMG}`;
    try {
      if (await env.RELEASES.head(key)) {
        return redirect(new URL(`/releases/${key}`, url).toString());
      }
    } catch {
      // R2 が読めなければ GitHub へ。
    }
  }
  return redirect(`${GITHUB_LATEST}/${DMG}`);
}

/** キャッシュさせない 302（最新版が変わったら即座に追従させる）。 */
function redirect(location: string): Response {
  return new Response(null, {
    status: 302,
    headers: { location, "cache-control": "no-store" },
  });
}

/**
 * /releases/v{VERSION}/{file}: R2 のファイルをそのまま流す。版ごとのファイルは上書きしないので
 * 1 年の immutable キャッシュ。HEAD は本文なし。Range（途中からの再開）には応じない（約 15 MB なので
 * 全体を取り直せば足りる。Tauri の updater も Range を使わない）。
 */
export async function releaseFile(
  request: Request,
  env: ReleaseEnv,
  version: string,
  name: string,
): Promise<Response> {
  if (request.method !== "GET" && request.method !== "HEAD") {
    return new Response("method not allowed", { status: 405, headers: { allow: "GET, HEAD" } });
  }
  if (!env.RELEASES) return notFound();
  const key = `v${version}/${name}`;
  let obj: R2ObjectBody | R2Object | null;
  try {
    obj = request.method === "HEAD" ? await env.RELEASES.head(key) : await env.RELEASES.get(key);
  } catch {
    return new Response("storage unavailable", { status: 503 });
  }
  if (!obj) return notFound();

  const headers = new Headers({
    "content-type": CONTENT_TYPES[name],
    "content-length": String(obj.size),
    etag: obj.httpEtag,
    "cache-control": "public, max-age=31536000, immutable",
  });
  if (name === DMG) headers.set("content-disposition", `attachment; filename="${DMG}"`);
  if (!("body" in obj)) return new Response(null, { status: 200, headers });

  if (name === DMG) count(env, "dmg_file", { version, bot: isBot(request) });
  else count(env, "update_file", { version });
  return new Response(obj.body, { status: 200, headers });
}

function notFound(): Response {
  return new Response("not found", { status: 404 });
}
