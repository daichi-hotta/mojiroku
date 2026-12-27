// The words of System Settings in macOS 27.3. They are in the language of macOS, which is not always
// that of mojiroku. `%@` is an app, as in Apple's own texts.
export interface MacTexts {
  search: string;
  /** The list on the left. Null is a gap. */
  sidebar: (string | null)[];
  pane: string;
  paneText: string;
  noApps: string;
  /** Under the name of an app in the list. */
  controlsAll: string;
  recent: string;
  chooseApp: string;
  dialogTitle: string;
  override: string;
  chooseApps: string;
  cancel: string;
  sheetTitle: string;
  sheetText: string;
  risks: string[];
  ok: string;
  undo: string;
  allow: string;
  /** The first word of `allow`, enough to find the button. */
  allowShort: string;
  confirmTitle: string;
  confirmText: string;
  usePassword: string;
}

export const MAC_TEXTS: Record<"ja" | "en", MacTexts> = {
  ja: {
    search: "検索",
    sidebar: [
      "サウンド", "集中モード", "スクリーンタイム", null,
      "ロック画面", "プライバシーとセキュリティ", "Touch IDとパスワード", "ユーザとグループ", null,
      "Game Center", "iCloud", "インターネットアカウント", "ウォレットとApple Pay", null,
      "キーボード", "トラックパッド", "プリンタとスキャナ",
    ],
    pane: "システムとアプリの保護の上書き",
    paneText: "システムとアプリの保護を上書きするアプリは、Macとアプリを完全に制御できるため、すべてのデータにアクセスできます。",
    noApps: "システムとアプリの保護を上書きできるアプリがここに表示されます。",
    controlsAll: "このMac全体とすべてのアプリを制御します",
    recent: "最近の要求",
    chooseApp: "アプリを選択…",
    dialogTitle: "“%@”が制御できるアプリを選択",
    override: "システム保護を上書き",
    chooseApps: "アプリを選択",
    cancel: "キャンセル",
    sheetTitle: "このMacでは、“%@”からデータを保護できなくなります。",
    sheetText: "続けるには、このアプリで実行できるようになる操作を確認してください。",
    risks: [
      "すべてのデータの読み取り、変更、削除、および書き出し",
      "非表示の写真と最近削除した写真を表示",
      "履歴を確認し、あなた本人としてウェブサイトで閲覧",
      "このMac、アプリ、および設定を制御",
      "すべての読み取りと監視",
    ],
    ok: "OK",
    undo: "取り消す",
    allow: "システムとアプリの保護の上書きを許可",
    allowShort: "許可",
    confirmTitle: "“%@”がシステム保護を上書きしてMacやアプリを制御できるようにすることを許可しますか?",
    confirmText: "許可するにはTouch IDを使用するかパスワードを入力してください。",
    usePassword: "パスワードを使用…",
  },
  en: {
    search: "Search",
    sidebar: [
      "Sound", "Focus", "Screen Time", null,
      "Lock Screen", "Privacy & Security", "Touch ID & Password", "Users & Groups", null,
      "Game Center", "iCloud", "Internet Accounts", "Wallet & Apple Pay", null,
      "Keyboard", "Trackpad", "Printers & Scanners",
    ],
    pane: "System & App Protection Override",
    paneText:
      "Apps that override system and app protections can fully control your Mac and apps, which allows them to gain access to all of your data.",
    noApps: "Apps that can override system and app protections will appear here.",
    controlsAll: "Control your entire Mac and all apps",
    recent: "Recently Requested",
    chooseApp: "Choose App…",
    dialogTitle: "Choose Apps for “%@” to Control",
    override: "Override System Protections",
    chooseApps: "Choose Apps",
    cancel: "Cancel",
    sheetTitle: "Your Mac will not be able to protect your data from “%@”.",
    sheetText: "To continue, review what this app will be able to do.",
    risks: [
      "Read, Change, Delete, and Export All Your Data",
      "View Hidden and Recently Deleted Photos",
      "View History and Browse As You on Websites",
      "Control Your Mac, Apps, and Settings",
      "Read and Monitor Everything",
    ],
    ok: "OK",
    undo: "Undo",
    allow: "Allow System & App Protection Override",
    allowShort: "Allow",
    confirmTitle: "Allow “%@” to override system protections so it can control your Mac and apps?",
    confirmText: "Touch ID or enter your password to allow this.",
    usePassword: "Use Password…",
  },
};
