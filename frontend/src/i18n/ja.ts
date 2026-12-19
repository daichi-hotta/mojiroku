// UI 文言辞書（日本語・形の単一情報源）。
// en.ts は Dict 型（= typeof ja）に従うため、キーの欠落・構造ズレは tsc が検出する。
// 命名: 名前空間 = feature 名（sidebar/home/detail/settings/...）。可変部は関数で持つ。
// ⚠️ ここは UI 表示の言語。文字起こし・要約など「コンテンツの言語」は settings.language /
// transcribe_language（Rust 側）が決める（P4 で配線）。

const ja = {
  common: {
    save: "保存",
    cancel: "キャンセル",
    delete: "削除",
    close: "閉じる",
    open: "開く",
    retry: "再試行",
    loading: "読み込み中…",
    clickToRename: "クリックで改名",
  },

  app: {
    meetingBar: {
      backToMeeting: "会議へ戻る",
      saving: "保存中…",
      stopAndSave: "停止して保存",
    },
    // 会議開始の自動録音プロンプト（ADR-0026）。
    meetingStartPrompt: {
      heading: "会議が始まりました",
      body: (title: string) => `「${title}」を記録しますか？`,
      record: "この会議を記録",
      dismiss: "閉じる",
    },
    systemAudioDenied:
      "画面とシステムオーディオの収録を許可してください（システム設定 > プライバシーとセキュリティ）",
    longRecordingWarn:
      "録音 90 分超 — 長時間会議はメモリ使用が増えます。区切って保存すると安全です",
    autoStopAtLimit: "3 時間に達したため自動保存して停止します（長時間会議のメモリ保護）",
  },

  sidebar: {
    collapse: "サイドバーを畳む",
    expand: "サイドバーを広げる",
    newRecording: "新しい録音",
    newShort: "新規",
    meetingRecording: "記録中の会議",
    micRecording: "録音中",
    nav: {
      history: "履歴",
      speakers: "話者ライブラリ",
      settings: "設定",
    },
    recordingDot: "録音中",
    recent: "最近",
    recentEmpty: "まだありません",
    sendFeedback: "フィードバックを送る",
  },

  home: {
    title: "新しい録音",
    scenePrompt: "どんな場面を記録しますか？",
    online: {
      title: "オンライン会議",
      desc: "相手の声と自分の声を録る",
      recording: "記録中",
    },
    inPerson: {
      title: "対面・ひとりで",
      desc: "マイクの音だけ録る",
    },
    file: {
      title: "音声ファイル",
      desc: "録音済みのファイルを文字起こし",
    },
    busyDesc: "会議の記録中は使えません",
    upcoming: "これからの予定",
    recordThisMeeting: "この会議を記録",
    recordOnly: {
      label: "音声だけ保存",
      title: "音声だけ保存（後から文字起こし）",
      desc: "停止/取り込み時は文字起こしせず音声だけ保存します。後で詳細画面の「文字起こしを実行」から処理できます。",
    },
    micBusy: "録音中です。停止してからお試しください",
    meetingBusy: "会議を記録中です。停止してからお試しください",
    unsupportedFile: "対応していないファイル形式です",
    audioFilterName: "音声ファイル",
  },


  history: {
    title: "履歴",
    searchPlaceholder: "タイトルや話した内容で検索",
    clearSearch: "検索をクリア",
    filters: {
      all: "すべて",
      week: "今週",
      untranscribed: "未文字起こし",
    },
    count: (n: number) => `${n}件`,
    countMatch: (n: number) => `${n}件 一致`,
    empty: {
      noMatch: (q: string) => `『${q}』に一致する履歴はありません`,
      noneFiltered: "この条件に合う履歴はありません",
      none: "まだ履歴がありません",
      hint: "ホームで音声を文字起こしすると残ります",
    },
    state: {
      processing: "処理中",
      failed: "失敗",
      untranscribed: "未文字起こし",
      noSpeech: "発話なし",
      summarized: "要約あり",
      transcribed: "文字起こし済み",
    },
    deleted: "削除しました",
    renamed: "タイトルを変更しました",
    renameTitle: "タイトルを変更",
    rename: "名前を変える",
    transcribe: "文字起こしする",
    keep: "残す",
    generateTitle: "文字起こしからタイトルを生成",
    titleGenerated: "タイトルを生成しました",
    generateTitleCloudTitle: "クラウドでタイトルを生成しますか？",
    generateTitleCloudBody:
      "議事録を自分の API キーで作る設定になっているため、文字起こしをクラウドの AI に送ってタイトルを作ります。",
    generateTitleCloudConfirm: "送信して生成",
    deleteConfirmTitle: "録音を削除しますか？",
    deleteConfirmBody: (title: string) =>
      `『${title}』と、その文字起こし・要約をすべて削除します。元に戻せません。`,
  },

  // 初回のモデル準備（#112）。
  setup: {
    readyNextMeeting: "モデルの準備ができました。この会議のライブ文字起こしは表示されませんが、停止して保存すると文字起こしされます。次の会議からはライブでも表示されます。",
    home: {
      title: "はじめに文字起こしモデルを用意します",
      body: "文字起こしに使うモデルをダウンロードします。録音はダウンロード前でもできます。",
    },
    meeting: {
      title: "ライブ文字起こしにはモデルが必要です",
      body: "モデルが無くても録音と保存はできます。会議中に文字起こしを見るには、先にダウンロードしてください。",
    },
    live: {
      title: "ライブ文字起こしはこの会議では表示されません",
      body: "文字起こしモデルがまだありません。録音は続いており、停止して保存すると文字起こしされます。今ダウンロードすると、次の会議から表示されます。",
    },
  },

  meeting: {
    translation: {
      title: "ライブ翻訳",
      preview: "プレビュー",
      target: "翻訳先",
      japanese: "日本語",
      english: "英語",
      enable: "翻訳する",
      disable: "オフにする",
      description: "ライブ文字起こしをこの Mac の中で翻訳します。翻訳し終えた行は会議と一緒に保存されます。",
      downloadHint: "メモリ 16GB 以上と 5.68GB のモデルが必要です。会議の前に設定画面でモデルを取得してください。",
      about: "説明",
      retained: "翻訳し終えた行は、画面を移っても、言語を変えても、翻訳をオフにしても残ります。",
      savedTitle: "ライブ翻訳",
      savedHint: "会議中に保存した翻訳です。最終的な文字起こしとは言い回しが異なることがあります。",
      savedEmpty: "この録音には保存されたライブ翻訳がありません。",
      saveInvalid: "翻訳を保存の形に整えられませんでした。録音は続いており、翻訳も残っています。",
      savedFailed: "保存された翻訳を読み込めませんでした。",
      historyFull: "翻訳の保存件数が上限に達しました。録音は続きます。新しい翻訳を始めるには、いったん停止して保存してください。",
      temporary: "一時的なプレビューです。オフにする・言語を変える・画面を離れる・録音を止めると消え、保存されません。",
      preparing: "翻訳を準備しています…",
      downloading: "モデルをダウンロードしています…",
      waiting: "ほかのローカル AI 処理が終わるのを待っています…",
      translating: "翻訳しています…",
      listening: "ライブ文字起こしを待っています…",
      pending: "待機中",
      unavailable: "この Mac ではライブ翻訳を使えません（メモリ 16GB 以上が必要）。録音は続きます。",
      failed: "翻訳を一時停止しました。ネットワークと空き容量を確認してから再試行してください。録音は続きます。",
      retry: "翻訳を再試行",
      skipped: "追いつくため、古い行の一部を飛ばしました。",
      results: "翻訳結果",
      tooLong: "この行は長すぎてライブでは翻訳できません。",
      rowFailed: "翻訳できませんでした。",
      rowSkipped: "追いつくため飛ばしました。",
      rowQueued: "翻訳を待っています…",
      sameLanguage: (language: string) =>
        `この会議は${language}で文字起こししているため、${language}への翻訳では内容が変わりません。別の言語の会議を訳すには、会議を始める前に設定で文字起こしの言語をその言語にしてください。`,
      show: "ライブ翻訳を開く",
      hide: "ライブ翻訳を閉じる",
    },
    idle: {
      title: "会議を記録",
      desc: "Zoom / Google Meet などの会議を、相手（システム音声）と自分（マイク）の両方からローカルでキャプチャ。停止すると話者分離つきで文字起こしして保存します。",
      permTitle: "システム音声の許可が必要です",
      permBody:
        "システム設定 > プライバシーとセキュリティ > 画面とシステムオーディオの収録 で mojiroku を許可してから、開始してください。",
      permStart: "許可を確認して開始",
      start: "会議の録音を開始",
      privacy: "音声はこの Mac の中だけで処理 · クラウド送信なし",
      headphoneHint:
        "ヘッドホン推奨 — スピーカー再生だと相手の声がマイクに回り込み「あなた」に誤帰属することがあります。",
    },
    live: {
      title: "会議を記録中",
      subtitle: "ローカルで録音中 · 停止すると話者分離つきで文字起こしして保存します",
      meterCapturing: "システム音声＋マイク 録音中",
      micLevel: "マイク（自分）の入力",
      systemLevel: "システム音声（相手）の入力",
      silentWarning: "しばらく音を拾えていません。マイクのミュートや、会議アプリの音声出力先を確認してください。録音は続いています。",
      discard: "破棄",
      privacy: "ボットは参加していません · 音声はこのMacの中だけで処理 · クラウド送信なし",
      transcriptLabel: "ライブ文字起こし",
      draftFooter:
        "ライブ表示は下書きです（保存時に話者分離つきで作り直します）。ヘッドホン推奨 — スピーカー再生だと相手の声がマイクに回り込み「あなた」に誤帰属することがあります。",
      warmupTitle: "システム音声＋マイクを録音中",
      warmupHint: "話し始めるとライブ文字起こしがここに表示されます",
      aiNotesLabel: "ライブ AI ノート",
      aiNotesAfterStop: "停止後に作成",
      aiNotesDetail:
        "保存後の詳細画面で、AI議事録・要約・アクションアイテムをローカルで作成できます。",
    },
    discardConfirm: {
      title: "この録音を破棄しますか？",
      body: "ここまでの会議音声は保存されず破棄されます。元に戻せません。",
      confirm: "破棄する",
    },
  },

  speakers: {
    title: "話者ライブラリ",
    privacyNote: "声の特徴（ベクトル）だけを端末内に保存。音声そのものは保存しません。",
    addPlaceholder: "人物名を入力して登録（例: 田中さん）",
    add: "登録",
    registered: "登録済みの話者",
    empty:
      "まだ登録された話者はいません。上で登録するか、録音の詳細画面で話者をライブラリに対応づけてください。",
    identifiedCount: (n: number) => `${n} 件で識別`,
    cancelDelete: "取消",
    footer: "録音の詳細画面で、その録音の話者をここに登録した人物へ対応づけられます。",
  },

  // バックグラウンドジョブ（ADR-0024）。詳細ビューの処理中表示・完了/失敗トースト。
  job: {
    canceling: "中断しています…",
    canceledToast: "処理を中断しました",
    cancelConfirmTitle: "処理を中断しますか？",
    cancelConfirmBody: "途中までの結果は保存されません。録音はそのまま残り、あとでやり直せます。",
    cancelConfirm: "中断する",
    processing: "ローカルで処理中",
    queued: "順番待ち（他の処理の完了を待っています）",
    elapsed: "経過",
    remaining: (min: number) => (min <= 1 ? "残り約1分" : `残り約${min}分`),
    cancel: "中断",
    transcribeCompletedNamed: (name: string) => `「${name}」の文字起こしが完了しました`,
    diarizeCompletedNamed: (name: string) => `「${name}」の話者分離が完了しました`,
    open: "開く",
    transcribeCompleted: "文字起こしが完了しました",
    diarizeCompleted: "話者分離が完了しました",
    failedToast: "処理に失敗しました",
    // stage キー → 表示名（core の on_progress の stage 名と一致。未知キーは stageLabel でフォールバック）。
    stages: {
      queued: "順番待ち",
      download: "モデルをダウンロード",
      download_llm: "モデルをダウンロード",
      decode: "音声をデコード",
      transcribe: "文字起こし",
      diarization: "話者を分離",
      merge: "話者を対応付け",
    } as Record<string, string>,
  },

  ui: {
    /** ConfirmDialog の既定の確認ボタン（削除など取り消し不可な操作）。 */
    confirmDelete: "削除する",
    more: "その他",
  },

  composite: {
    translated: "訳",
    /** 発言単位の話者訂正（Issue #19）。 */
    speakerUnknown: "?",
    clickToFixSpeaker: "クリックで話者を訂正",
    playFromHere: "ここから再生",
    fixSpeakerHeading: "この発言の話者",
    fixSpeakerToUnknown: "話者不明に戻す",
    speakerFixed: "話者を訂正しました",
    speakerUnchanged: "すでにその話者です",
    valueProps: {
      local: { title: "ローカル完結", body: "録音も推論も Mac の中だけ。送信なし。" },
      free: { title: "基本無料", body: "ローカル推論で API 不要。維持費 $0。" },
      speakers: { title: "話者つき議事録", body: "誰が話したかつきで要約・議事録に。" },
    },
    previewTag: "プレビュー",
    previewTagTitle:
      "この画面はデザインプレビュー（モックデータ）。バックエンドは未実装です。",
  },

  recording: {
    micLevel: "マイクの入力",
    silentWarning: "マイクの音を拾えていません。マイクがミュートされていないか、入力装置が正しいか確認してください。",
    discard: "保存せずに終了",
    discarded: "録音を破棄しました",
    saved: "録音を保存しました",
    discardConfirmTitle: "保存せずに終了しますか？",
    discardConfirmBody: "ここまでの録音は消えます。元に戻せません。",
    keepRecording: "録音を続ける",
    status: "録音中",
    stopAndSave: "停止して保存",
    stopAndSaveOnly: "停止して音声だけ保存",
  },


  update: {
    newVersion: (version: string) => `新しいバージョン ${version}`,
    whatsNew: "変更点を見る",
    failed: "更新に失敗しました",
    openFailed: "変更点のページを開けませんでした",
    updating: "更新中…",
    updateNow: "更新して再起動",
    later: "後で",
  },

  detail: {
    loadFailed: "録音を表示できませんでした",
    backToHistory: "履歴に戻る",
    // 詳細画面の新しい形（右の列なし・議事録／文字起こしタブ・下の再生バー）。
    page: {
      tabs: { minutes: "議事録", transcript: "文字起こし", translations: "翻訳" },
      redo: "作り直す",
      minutesMore: "決まったこと・やること・話の流れも作れます。",
      minutesNone: "まだ議事録がありません。",
      minutesNeedsTranscript: "文字起こしが終わると、議事録を作れます。",
      draftNote: "仮の文字起こしです。会議中に出した文字をそのまま表示しています。",
      untranscribedTitle: "まだ文字起こししていません",
      transcribe: "文字起こしする",
      alsoDiarize: "話者も分ける",
      diarize: "話者を分ける",
      working: { transcribe: "文字起こししています…", diarize: "話者を分けています…" } as Record<string, string>,
      workingHint: "ほかの画面に移っても処理は続きます。",
      queuedTitle: "順番を待っています",
      queuedHint: "前の処理が終わると始まります。",
      stop: "やめる",
      failed: { transcribe: "文字起こしできませんでした", diarize: "話者を分けられませんでした" } as Record<string, string>,
      retry: "もう一度試す",
      rediarize: "話者分離をやり直す",
      deleteTitle: "この録音を削除しますか？",
      deleteBody: "録音・文字起こし・議事録が消えます。元に戻せません。",
      deleteConfirm: "削除する",
      translationsHint: "会議中に作った翻訳です。",
      back15: "15 秒戻る",
    },
    speakerName: {
      title: (name: string) => `${name} に名前をつける`,
      listen: "声を聞く",
      placeholder: "名前",
      save: "保存",
      fromLibrary: "話者ライブラリから選ぶ",
      saveToLibrary: "話者ライブラリにも登録する",
      linkedTo: (name: string) => `話者ライブラリの「${name}」とつながっています`,
      unlink: "外す",
      all: (n: number) => `話者（${n}人）`,
      more: (n: number) => `ほか ${n} 人`,
    },
    // 詳細画面の UI ラベル（lib/templates.ts のエクスポート出力見出しとは別物）。
    templateNames: {
      minutes: "議事録",
      summary: "要約",
      action_items: "やること",
    } as Record<string, string>,
    regenerate: "再生成",
    // 会議と一緒に保存したライブ文字起こし（#154・ADR-0048）。
    liveTranscript: {
      unfinished: "停止時に未確定",
    },
    noTranscriptTitle: "まだ文字起こしされていません",
    needsTranscript: "文字起こしが終わると使えます",
    needsJobDone: "処理が終わると使えます",
    // 後付け処理（ADR-0024）。
    runDiarize: "話者分離を実行",
    runDiarizeDesc: "誰が話したかを後から解析して発話に割り当てます。",
    summaryStale: "内容が古い可能性",
    summaryStaleTitle: "文字起こしまたは話者が更新されました。作り直しをおすすめします。",
    createMinutes: "議事録を作成",
    find: {
      open: "文字起こし内を検索",
      placeholder: "文字起こし内を検索",
      count: (i: number, n: number) => `${i} / ${n}`,
      prev: "前の一致",
      next: "次の一致",
    },
    audio: {
      play: "再生",
      pause: "一時停止",
      seek: "再生位置",
      spaceHint: "再生 / 一時停止（スペースキー）",
      follow: "再生位置に戻る",
      forward15: "15 秒進む",
      rate: (r: number) => `再生速度 ${r} 倍（押すと切り替え）`,
    },
    templateModal: {
      titleFor: (what: string) => `${what}を作成`,
      templates: {
        minutes: { title: "議事録", desc: "決定事項・宿題・論点つき" },
        summary: { title: "要約（3行）", desc: "要点だけ短く" },
        actionItems: { title: "アクションアイテム", desc: "担当・期限つきの ToDo" },
      },
      engineCloud: (provider: string) => `クラウド / ${provider}`,
      engineLocal: "ローカル / Metal",
      cloudBadge: (provider: string) => `クラウド（${provider}）· BYOK`,
      cloudWarn: (provider: string) =>
        `要約のため、文字起こし内容が ${provider} へ送信されます。`,
      localBadge: "ローカル · 無料",
      localNote: "すべて Mac の中で処理 · 送信なし。",
      engineHint: "作り方は 設定 › AIモデル で切り替えられます。",
      sendAndGenerate: (provider: string) => `${provider} に送信して作成`,
      replaceNote: (what: string) => `今の${what}を新しく作り直します。`,
      progressQueued: "他の処理（文字起こしなど）の完了を待っています…",
      progressDownload: (pct: number) => `要約モデルをDL中… ${pct}%`,
      progressGenerating: (engine: string) => `要約を生成中…（${engine}）`,
      created: "作成しました",
    },
    share: {
      /** 詳細画面右上のボタン。コピー・書き出し・送信・AI で開くをまとめたメニュー（#105）。 */
      button: "共有",
      secCopy: "コピー",
      minutesMd: "議事録（Markdown）",
      minutesMdSub: "見出し・箇条書きつき",
      summaryRow: "要約（3行）",
      transcript: "文字起こし",
      needMinutes: "議事録を作成してください",
      copied: "コピーしました",
      copyFailed: (e: string) => `コピーに失敗しました: ${e}`,
      secAi: "生成AIで開く",
      openChatGpt: "ChatGPTで開く",
      openClaude: "Claudeで開く",
      aiOpened: "プロンプトをコピーして開きました",
      aiOpenFailed: (e: string) => `AI で開けませんでした: ${e}`,
      secExport: "ファイルに書き出し",
      fmtObsidian: "Markdown（Obsidian）",
      fmtMarkdown: "Markdown",
      fmtText: "テキスト",
      fmtSrt: "SRT 字幕",
      obsidianNote: "Obsidian ノート",
      srtButton: ".srt 字幕",
      pdfButton: "PDF（印刷）",
      exported: "書き出しました",
      exportFailed: (e: string) => `書き出しに失敗しました: ${e}`,
      pdfFailed: (e: string) => `PDF を開けませんでした: ${e}`,
      exportNote:
        "Obsidian ノートは frontmatter + 要約 + 文字起こし。.md/.txt/.srt は文字起こし。PDF は印刷ダイアログから「PDF として保存」（要約 + 文字起こし）。",
      secIntegrations: "連携",
      notionTitle: "Notion に送る",
      notionSub: "要約 + 文字起こしをページとして作成",
      notionSending: "Notion に送信中…",
      notionSent: "Notion に送りました",
      notionFailed: (e: string) => `Notion 送信に失敗: ${e}`,
      slackTitle: "Slack に送る",
      slackSub: "要約を設定チャンネルへ投稿（文字起こしは送らない）",
      slackSending: "Slack に送信中…",
      slackSent: "Slack に送りました",
      slackFailed: (e: string) => `Slack 送信に失敗: ${e}`,
      integrationsNote:
        "外部サーバへ送信されます（Notion＝要約+文字起こし / Slack＝要約のみ）。設定は 設定 › 連携 から。",
      privacyFooter:
        "コピー・書き出しはローカル · 外部送信は AI / Notion / Slack を押したときだけ",
    },
  },

  integrations: {
    disconnectFailed: (e: string) => `解除に失敗: ${e}`,
    calendarGroup: "カレンダー",
    exportGroup: "送り先",
    connect: "連携する",
    connected: "連携済み",
    reconnect: "連携し直す",
    calendarCheckFailed: "予定を読めません",
    notionNoPage: "ページ未選択",
    disconnect: "解除",
    waitingBrowser: "ブラウザで許可を待っています…",
    calendar: {
      name: "Google カレンダー",
      desc: "予定の名前を、録音のタイトルに使います。",
      connectCta: "Google と連携",
      connectedToast: "Google カレンダーと連携しました",
      connectFailed: (e: string) => `連携に失敗: ${e}`,
      disconnectedToast: "カレンダーの連携を解除しました",
    },
    notion: {
      desc: "議事録と文字起こしを送れます。",
      connectCta: "Notion と連携",
      parentLabel: "送り先のページ",
      parentPlaceholder: "選択してください",
      noPages: "共有されたページがありません。「連携し直す」でページを選んでください。",
      noPagesToast: "連携しましたが、共有されたページがありません。「連携し直す」で送り先のページを選んでください。",
      connectedToast: "Notion と連携しました",
      connectFailed: (e: string) => `Notion 連携に失敗: ${e}`,
      disconnectedToast: "Notion の連携を解除しました",
    },
    slack: {
      desc: "要約を投稿できます。",
      connectCta: "Slack と連携",
      connectedToast: "Slack と連携しました",
      connectFailed: (e: string) => `Slack 連携に失敗: ${e}`,
      disconnectedToast: "Slack の連携を解除しました",
    },
  },

  settings: {
    title: "設定",
    nav: {
      general: "一般",
      models: "AIモデル",
      integrations: "連携",
      privacy: "プライバシー",
    },
    loadFailed: (e: string) => `設定の読み込みに失敗: ${e}`,
    saveFailed: (e: string) => `設定の保存に失敗: ${e}`,
    models: {
      transcriptionGroup: "文字起こし",
      standard: "標準",
      standardDesc: "速く仕上がります。",
      accurate: "高精度",
      accurateDesc: "時間はかかりますが、聞き取りが良くなることがあります。",
      liveMissing: "会議中の文字起こしに使うモデルがありません。",
      minutesGroup: "議事録",
      translationGroup: "翻訳",
      translation: "会議中の翻訳",
      fetch: "取得",
      savedBadge: "保存済み",
      pickerLabel: "使うモデル",
      auto: (label: string) => `おまかせ（${label}）`,
      needsDownload: "要取得",
      exceedsTier: "この Mac のメモリには大きすぎ、途中で止まることがあります。",
    },
    engine: {
      local: { title: "この Mac で作る" },
      cloud: { title: "自分の API キーで作る", desc: "OpenAI か Anthropic を使います。" },
      provider: "サービス",
      model: "モデル",
      apiKey: "API キー",
      keySavedBadge: "保存済み",
      keySavedPlaceholder: "（保存済み · 入力すると置きかえます）",
      keySavedToast: "API キーをキーチェーンに保存しました",
      keySaveFailed: (e: string) => `保存に失敗: ${e}`,
      keyDeletedToast: "API キーを削除しました",
      keyDeleteFailed: (e: string) => `削除に失敗: ${e}`,
      cloudNote: (provider: string) => `議事録を作るとき、文字起こしが ${provider} に送られます。`,
    },
    privacy: {
      storedHere: "録音・文字起こし・議事録は、この Mac に保存されます。",
      sentWhen: "次の操作をしたときだけ、内容が外部のサービスに送信されます。",
      sendExport: "Notion・Slack に送る",
      sendAi: "ChatGPT・Claude で開く",
      sendByok: "自分の API キーで議事録を作る",
    },
    general: {
      languageGroup: "言語",
      recordingGroup: "録音",
      aboutGroup: "アプリについて",
      version: "バージョン",
      diarize: {
        title: "話者を分ける",
        desc: "録音のあとに、誰が話したかを分けます。",
      },
      autoRecordPrompt: {
        title: "会議が始まるときに知らせる",
        desc: "カレンダーの連携が必要です。",
      },
    },
    language: {
      uiLabel: "アプリの言語",
      transcribeLabel: "文字起こしの言語",
      transcribeDesc: "音声認識に使う言語。もう一方の言語の発話は崩れることがあります。会議の言語に合わせてください（ライブ翻訳はこの言語から訳します）",
      names: { ja: "日本語", en: "English" } as Record<"ja" | "en", string>,
    },
  },

  // 非 React 純関数（lib/types・share・print・templates）が dicts[lang] 経由で参照する
  // 汎用整形文言。UI コンポーネントは従来どおり useI18n() の t を使う。
  format: {
    /** speaker_id "S1" → 既定ラベル。 */
    speakerLabel: (n: string) => `話者${n}`,
    durationMin: (m: number) => `${m}分`,
    durationHour: (h: number) => `${h}時間`,
    durationHourMin: (h: number, m: number) => `${h}時間${m}分`,
    eventToday: (time: string) => `今日 ${time}`,
    eventTomorrow: (time: string) => `明日 ${time}`,
    weekdays: ["日", "月", "火", "水", "木", "金", "土"],
    /** 話者一覧など列挙の区切り。 */
    listSeparator: "、",
    /** タイトル未設定の録音の表示名（#105）。種類と日時で見分けられるようにする。 */
    untitledTitle: (kind: string, when: string) => `${kind}（${when}）`,
    sourceKind: { file: "音声ファイル", mic: "マイク録音", live: "会議" } as Record<"file" | "mic" | "live", string>,
  },

  // ⚠️ エクスポート/印刷/AI プロンプトの**出力**文言（アプリ UI ラベルとは別物）。
  // templateLabels は Rust の export::template_label と両言語とも一致必須
  // （ズレると Notion/Slack 追記との整合が壊れる。両側のテストで固定）。
  output: {
    /** title 未設定時の既定タイトル。 */
    fallbackTitle: "会議",
    transcriptHeading: "文字起こし",
    aiPromptHead: (title: string) =>
      `以下は「${title}」の文字起こしです。要点・決定事項・アクションアイテム（担当つき）を日本語でまとめてください。\n\n`,
    templateLabels: {
      minutes: "議事録",
      summary: "要約",
      action_items: "アクションアイテム",
    },
    /** 未知テンプレ id の出力見出し（Rust 側フォールバックと一致）。 */
    templateFallback: "メモ",
  },

  // Rust コマンドの Err キー（"error.<domain>.<cause>[: detail]"）→ 表示文言。
  // translateError（i18n/index.tsx）が参照する。未知キーは原文フォールバックされるので、
  // ここに無いキーを Rust 側が返しても壊れない（生キーがそのまま出るだけ）。
  // ja/en のキー一致は translateError.test.ts が検証する（Record 型のため tsc では検出できない）。
  errors: {
    "error.mic.busy": "すでに録音中です",
    "error.mic.no_input_device": "マイク（入力デバイス）が見つかりません",
    "error.mic.input_config": "マイクの入力設定を取得できませんでした",
    "error.recording.empty": "録音データが空です",
    "error.recording.copy_failed": "音声ファイルの取り込みに失敗しました",
    "error.recording.mic_start": "マイクの録音開始に失敗しました",
    "error.recording.meeting_silent":
      "会議の音声がほぼ無音でした（許可の失効や相手/自分のミュートを確認してください）",
    "error.recording.not_found": "録音が見つかりません",
    "error.recording.unsupported_file": "対応していないファイル形式です",
    "error.recording.not_a_file": "通常のファイルではないため取り込めません（フォルダなどは選べません）",
    "error.system_audio.busy": "すでにシステム音声をキャプチャ中です",
    "error.system_audio.permission":
      "システム音声の権限を取得できませんでした（システム設定 > プライバシーとセキュリティ > 画面とシステムオーディオの収録 で mojiroku を許可してください）",
    "error.system_audio.no_display": "ディスプレイが見つかりません",
    "error.summarize.api_key_missing": "クラウド要約には API キーが必要です（設定 › AIモデル）",
    "error.summarize.sidecar_failed": "ローカル要約の実行に失敗しました",
    "error.summarize.timeout": "時間がかかりすぎたため中断しました",
    "error.title.sidecar_failed": "ローカルでのタイトル生成に失敗しました",
    "error.title.changed": "生成中にタイトルが変更されたため、生成したタイトルは使いませんでした",
    "error.title.not_generated": "タイトルを作れませんでした。もう一度試すか、手で入力してください",
    "error.title.model_missing":
      "要約モデルがまだありません。先に要約を一度作ると、タイトルも生成できるようになります",
    "error.model.download": "モデルのダウンロードに失敗しました（ネットワーク接続を確認してください）",
    // 証明書の検証失敗。回線ではなく、通信を検査する中間装置が原因のことが多い（Issue #31）。
    "error.model.download_tls":
      "モデルのダウンロード先の証明書を検証できませんでした。社内・学内ネットワークやセキュリティソフトが通信を検査していると起こります。別のネットワークでお試しください。",
    "error.model.download_incomplete":
      "モデルのダウンロードが途中で切断されました（ネットワーク接続を確認して再試行してください）",
    "error.model.checksum_mismatch":
      "ダウンロードしたモデルの検証に失敗しました（破損の可能性があります。再試行してください）",
    "error.export.notion_parent_missing": "Notion の書き出し先ページが未設定です（設定 › 連携 › Notion）",
    "error.export.notion_not_connected": "Notion と連携していません（設定 › 連携 › Notion）",
    "error.export.notion_unauthorized":
      "Notion のトークンが無効です（設定 › 連携 › Notion で連携し直してください）",
    "error.export.notion_page_access":
      "Notion のページにアクセスできません（ページがインテグレーションに共有されているか、ID/URL を確認してください）",
    "error.export.notion_api": "Notion への送信に失敗しました",
    "error.export.slack_not_connected": "Slack と連携していません（設定 › 連携 › Slack）",
    "error.export.slack_webhook_invalid":
      "Slack の Webhook が無効です（設定 › 連携 › Slack で連携し直してください）",
    "error.export.slack_api": "Slack への送信に失敗しました",
    "error.export.slack_no_summary":
      "Slack へ送る要約がありません（先に議事録・要約を作成してください）",
    "error.calendar.not_connected": "カレンダーが未連携です（設定 › 連携 › Google カレンダー）",
    "error.calendar.google_refresh":
      "Google トークンの更新に失敗しました（設定 › 連携 › Google カレンダー で連携し直してください）",
    "error.oauth.timeout": "連携がタイムアウトしました（ブラウザでの許可が完了しませんでした）",
    "error.oauth.denied": "連携が許可されませんでした（ブラウザで認可を完了してください）",
    "error.oauth.state_mismatch":
      "連携の応答を検証できませんでした（安全のため中断しました。もう一度お試しください）",
    "error.speaker.name_empty": "名前が空です",
    "error.speaker.unknown_for_recording": "この録音に存在しない話者です",
    "error.segment.not_found": "対象の発言が見つかりません（画面を開き直してください）",
    "error.secret.unknown_key": "不明なシークレット名です",
    "error.job.no_audio": "この録音の音声ファイルが見つかりません",
    "error.job.no_transcript": "先に文字起こしを実行してください",
    "error.job.no_pertrack": "この録音にはトラック別音声がありません",
    "error.recording.discard_failed": "録音は止めましたが、音声ファイルを削除できませんでした（次回の起動時に削除されます）",
    "error.job.canceled": "処理を中断しました",
    "error.job.no_speakers_found": "話者を検出できなかったため、今の話者の割り当てをそのまま残しました",
    "error.job.unknown_kind": "不明なジョブ種別です",
    "error.job.failed": "処理に失敗しました",
  } as Record<string, string>,
};

export default ja;
export type Dict = typeof ja;
