# Voice Clock Android 0.9

Windows版のVoice Clock Studioで作成した `schedule.voiceclock.zip` を取り込み、曜日と時刻に合わせてWAVを再生するアプリです。取り込んだ設定は読み取り専用です。

## ビルド

このプロジェクトは [Android CLI](https://developer.android.com/tools/agents/android-cli) 1.1.17123800 の `android create` で作成しました。Ubuntu x64、JDK 17、Android SDK 36、Build Tools 36.0.0、NDK 28.2.13676358、Rust stableを使います。

```sh
sdkmanager 'platforms;android-36' 'build-tools;36.0.0' 'ndk;28.2.13676358'
rustup target add aarch64-linux-android x86_64-linux-android
./gradlew :app:testDebugUnitTest :app:lintDebug :app:assembleDebug
```

Gradleは `build-rust.sh` を実行し、UniFFIのKotlinバインディングとarm64-v8a・x86_64のネイティブライブラリを生成します。Android CIではエミュレーター上でもUniFFIからパックを取り込み、不正なパックの拒否と再取り込み時の置換をテストします。

## 0.9の実機受入

1. CIのテストAPKをAndroid実機にインストールし、Studio v0.9.0のパックを取り込みます。曜日別の音声・停止、次回時刻、クレジットを確認します。
2. 正確なアラームと通知を許可します。2分先に設定したアラームのWAVがロック中に鳴ることを確認し、通知の停止操作を試します。1回再生と停止までの繰り返しの両方を試します。
3. 一時停止した状態では鳴らず、再開後に未来の予定が表示されることを確認します。端末を再起動して初回ロック解除し、アプリを開かずに予約が復元されることを確認します。
4. 同じIDのプロジェクトからアラームを削除して再出力し、取り込んでも古い予定が鳴らないことを確認します。壊れたパックを選び、現在のパックが維持されることも確認します。
5. 端末、Androidバージョン、APKのCI run、試したパック、結果をPRの受入記録に残します。

## 同時リリース

実機受入後にマージし、対象コミットへ `voice-clock-v0.9.0` タグを付けます。リリース用ActionsはWindows ZIPと署名済みAPKをビルドし、同じプレリリースへ添付します。Android署名はリポジトリのActions Secrets `ANDROID_KEYSTORE_BASE64`、`ANDROID_KEYSTORE_PASSWORD`、`ANDROID_KEY_ALIAS`、`ANDROID_KEY_PASSWORD` を使います。公開後の更新には同じ署名鍵を使います。
