# Voice Clock Studio v1.0 roadmap
正式な範囲・受入条件: [requirements-v1.0.md](requirements-v1.0.md)。

2026-12-07: 基準コミット a35fd1f、Windows CI [47843177807](https://github.com/zhuolabs/zundamon-voicevox-app/actions/runs/47843177807) 成功。実機は未確認。

- [x] 仕様固定、音声・アラーム基本実装、v2 ZIP出力。
- [x] V2: 合成設定・共通設定・個別上書き・合成経路統一のコード/CI。
- [x] P1の上書き保存・ファイル選択・新規/開く時の確認・復元のコード/CI。
- [x] P1の終了時確認（破棄/取消に簡略化）。Win32サブクラスによる実装、c20e02f のCI #32成功。実機未確認。
- [x] V1/U1の即時編集・一覧・画面切り替えのコード/CI。
- [x] S1の複製、一覧、時分入力のコード/CI。
- [x] E1の出力先・件数進捗・取消・失敗時保護のコード/CI。
- [x] U2: 起動時の独立復元・メタデータ取得・遅延ロード・先行ロード・進捗表示のコード/CI。
- [ ] U2: 実機で起動から編集可能・話者選択までと、初回・再試聴から音声開始までを測定。
- [ ] UIレイアウトと操作の最終レビュー。グラフィカルな進捗バーは任意の改善（E1は件数表示が条件）。
- [x] Q1: プロジェクト→ZIP結合テスト CI成功 (62b7064、run 47846353607)。
- [x] R1: windows-reactor 0.101.0 更新（Runtime 2.6.4、c20e02f のCI #32成功、実機未確認）。
- [x] windows-pickers 0.101.0 移行（rfd撤去、所有ウィンドウ付き確認）のコード/CI。
- [ ] 実機でプロジェクトの開く・保存・別名保存、出力先の選択、未保存時の確認を回帰検証。
- [x] README・使用説明書・実機チェックリストを現状に更新。
- [ ] 設計書の最終整合、全受入条件の実機検証、最終CI、正式Release ZIP。
- Android Voice Clock 0.9 は独立したリリース。受入・公開条件は [Android README](../android/README.md) に記載。

チェック済みは当該コード/CIの到達点を意味し、実機受入完了とは異なる。R1/P1/V1/V2/S1/E1/U1/U2/Q1 の全条件を満たした時点で v1.0 を正式リリースする。


## 最新のWindows CIと実機受入

コミット `87664c7` の [Windows CI #36](https://github.com/zhuolabs/zundamon-voicevox-app/actions/runs/47855019466) でデバッグ・リリースビルド、テスト21件、配布用アーティファクト生成が成功。VOICEVOXの実音声テスト1件はスキップ。保存処理は、今回書き込んだ内容を次回の上書き確認に使用するよう修正済み。

実機の受入記録は [FIRST_RUN_TESTS.md](../FIRST_RUN_TESTS.md) に従い、Windows 11 x64、GPU・ドライバー、Windows App Runtime、VVM件数と測定条件を添えて残す。UI、実音声、起動・試聴の計測結果がそろった段階で正式リリースの判定を行う。

[v0.9.0](https://github.com/zhuolabs/zundamon-voicevox-app/releases/tag/v0.9.0) は Windows CI で作成した検証用プレビュー。実機受入は上記のとおり v1.0 に向けて実施する。

## Windows UIの再設計

- [x] 左ナビゲーション、全画面共通の保存、音声素材の共通設定、パック書き出し専用画面を実装。
- [x] アラームをプロジェクト全体で保存し、状態と再生方法をドロップダウンで選択する導線を実装。
- [ ] Windows実機で空のプロジェクトから作成・保存・書き出しまで確認。狭い幅、キーボード操作、VOICEVOXの試聴とエンジン準備中の表示を確認。
