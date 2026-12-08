# Voice Clock Studio — Windows x64

Windows Reactor 0.101.0 (WinUI 3)、VOICEVOX Core 0.17.1、rodio 0.20 を使用。複数の音声素材と曜日別アラームを編集し、WAV と Voice Clock Pack v2 を一括出力する Windows アプリです。Android 側の再生アプリは別プロジェクトです。

[v0.9.0 プレビュー](https://github.com/zhuolabs/zundamon-voicevox-app/releases/tag/v0.9.0) は Windows CI 検証済みです。Windows 11 実機での操作・音声合成・再生は未確認です。承認済みの [仕様](docs/requirements-v1.0.md)、[進捗](docs/roadmap.md)、[使用説明書](USER_GUIDE.md) を参照してください。CI の結果は [Actions](https://github.com/zhuolabs/zundamon-voicevox-app/actions) から確認できます。

## 初回セットアップ（DirectML版）

1. [GitHub Releases](https://github.com/zhuolabs/zundamon-voicevox-app/releases/tag/v0.9.0) から `Voice-Clock-Studio-0.9.0-windows-x64.zip` をダウンロードし、展開します。
2. VOICEVOX Core **0.17.1** の公式ダウンローダーを用意します。配布 ZIP の `download.exe` を使えます。別途入手する場合は [公式リリース](https://github.com/VOICEVOX/voicevox_core/releases/tag/0.17.1) の [download-windows-x64.exe](https://github.com/VOICEVOX/voicevox_core/releases/download/0.17.1/download-windows-x64.exe) を取得し、アプリ EXE と同じフォルダに `download.exe` という名前で置きます。
3. アプリ EXE のあるフォルダでコマンドプロンプトを開き、以下を実行します（PowerShell でも可）。

~~~cmd
.\download.exe -o voicevox_core --exclude c-api --devices directml --models-pattern "[0-9]*.vvm"
~~~

4. 表示される音声モデル・ONNX Runtime の利用規約を読み、同意する場合のみ `y` を入力します。ダウンロードにはインターネット接続と十分な空き容量が必要です。
5. `voicevox_core/additional_libraries/` 内の `DirectML.dll` をアプリ EXE と同じフォルダにコピーしてください。ONNX Runtime の依存 DLL として参照できるようにするためです。
6. `zundamon-voicevox-app.exe` を起動します。DirectX 12 対応 GPU と適切なグラフィックスドライバーが必要です。本アプリは GPU モードを明示的に使用し、GPU 初期化に失敗した場合はエラーを表示します。

| 入手するもの | 用途 | ダウンローダーの展開先 |
| --- | --- | --- |
| VOICEVOX 音声モデル（読み上げ用 VVM） | キャラクターの音声 | `voicevox_core/models/vvms/` |
| Open JTalk システム辞書 | 日本語テキスト解析 | `voicevox_core/dict/` |
| VOICEVOX ONNX Runtime（Windows x64） | 音声合成の推論 | `voicevox_core/onnxruntime/lib/` |
| DirectML 追加ライブラリ | GPUによる推論 | `voicevox_core/additional_libraries/` |

C API バイナリと歌唱専用モデルは不要です。音声モデル等は再配布しません。自動取得スクリプトはありません。

詳細: [公式ダウンローダー説明（0.17.1）](https://github.com/VOICEVOX/voicevox_core/blob/0.17.1/docs/guide/user/downloader.md) / [GPUの使用について](https://github.com/VOICEVOX/voicevox_core/blob/0.17.1/docs/guide/user/gpu.md)。

## アプリが起動しない場合

本アプリは Framework-dependent 方式です。Windows App Runtime の DLL・言語リソースは同梱せず、PC にインストール済みのランタイムを利用します。既に対応ランタイムがある場合は追加操作は不要です。

起動できない場合は、Microsoft 公式の [Windows App SDK ダウンロード](https://learn.microsoft.com/ja-jp/windows/apps/windows-app-sdk/downloads) を開き、Windows App Runtime 2.6.4 対応の Windows App SDK（Stable）の Runtime downloads から x64 Installer（WindowsAppRuntimeInstall.exe）を取得して実行してください。その後アプリを再起動します。Windows App Runtime は .NET Desktop Runtime とは別のものです。

MSVC ランタイム不足が報告された場合は [Visual C++ 再頒布可能パッケージ x64](https://learn.microsoft.com/ja-jp/cpp/windows/latest-supported-vc-redist) もインストールしてください。ランタイムの自動インストール処理はありません。

## Windows x64 での検証

前提: Windows 11 推奨、Rust stable (x86_64-pc-windows-msvc)、Visual Studio Build Tools の C++ デスクトップ開発（MSVC、Windows SDK）、CMake、Git、インターネット接続。

PowerShell でリポジトリ直下に移動し、以下を実行します。

~~~powershell
powershell -ExecutionPolicy Bypass -File .\verify.ps1 -Launch
~~~

ビルドと単体テストを実行します。アセットは自動取得しません。GUI を起動する前に上記の「初回セットアップ」を行ってください。開発ビルドの EXE があるフォルダにも DirectML.dll を配置してください。`-Launch` 指定時は最後に GUI を起動します。

GitHub Actions は push / pull request / 手動実行で Windows x64 のビルド、単体テスト、配布アーティファクト生成を実施します。Windows App Runtime は同梱しません。公式ダウンローダー EXE を同梱しますが、CI では実行せず、音声モデル・辞書・VOICEVOX ONNX Runtime・DirectML は一切取得・再配布しません。実音声合成は実機で確認します。

run の Artifacts にある zundamon-voicevox-app-windows-x64 が配布物です。初回 CI で生成した Cargo.lock は cargo-lock アーティファクトから取得して固定できます。

## アセット配置

VOICEVOX_ASSET_DIR 環境変数、exe の隣、開発時のプロジェクト直下の順で voicevox_core を検索します。公式ダウンローダーによる配置:

~~~
voicevox_core/
  onnxruntime/lib/<推奨DLL名>
  dict/open_jtalk_dic_utf_8-1.11/sys.dic
  models/vvms/*.vvm
  additional_libraries/（DirectML DLL等）
~~~

旧配置 models/*.vvm も対応。読み上げ対応キャラクターから選択可能。歌唱専用スタイルは除外します。

## ファイル

- src/main.rs: Reactor の描画、Effect 実行
- src/viewmodel.rs: 状態と振る舞い、単体テスト
- src/engine.rs: モデル読み込み、音声合成、WAV 保存とテスト
- src/playback.rs: rodio による再生
- verify.ps1: ビルドと検証
- package.ps1: 配布用ファイル生成
- [USER_GUIDE.md](USER_GUIDE.md): 使用説明書
- [FIRST_RUN_TESTS.md](FIRST_RUN_TESTS.md): 実機確認手順

## ライセンス・クレジット

同梱する公式ダウンローダーは [VOICEVOX Core 0.17.1](https://github.com/VOICEVOX/voicevox_core/releases/tag/0.17.1) の配布バイナリです。上流の MIT ライセンスを VOICEVOX-DOWNLOADER-LICENSE.txt に同梱しています。

生成音声を使用する際は各キャラクターの規約に従い、必要なクレジット（例: VOICEVOX:ずんだもん）を表示してください。各依存ライブラリ、モデルのライセンスも確認してください。
