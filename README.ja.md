<img src="logo-hz.png" alt="Symbi">

> **3.0 Rust API への移行:** 新しい構造体フィールドと隔離バックエンドの半順序については[外向きアクセス制御](docs/ja/outbound-capabilities.md)を参照してください。[リリース検証ガイド](docs/ja/release-verification.md)でダウンロードを確認してください。

[English](README.md) | [中文简体](README.zh-cn.md) | [Español](README.es.md) | [Português](README.pt.md) | **日本語** | [Deutsch](README.de.md)

[![Build](https://img.shields.io/github/actions/workflow/status/thirdkeyai/symbiont/docker-build.yml?branch=main)](https://github.com/thirdkeyai/symbiont/actions)
[![Crates.io](https://img.shields.io/crates/v/symbi)](https://crates.io/crates/symbi)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)
[![Docs](https://img.shields.io/badge/docs-online-brightgreen)](https://docs.symbiont.dev)
[![YouTube](https://img.shields.io/badge/YouTube-%40ThirdKeyAI-FF0000?logo=youtube&logoColor=white)](https://www.youtube.com/@ThirdKeyAI)

[![OATS Reference Implementation](https://img.shields.io/badge/OATS-Reference%20Implementation-1f6feb)](https://openagenttruststack.org)
[![DOI Typestate Loops](https://zenodo.org/badge/DOI/10.5281/zenodo.19896446.svg)](https://doi.org/10.5281/zenodo.19896446)
[![DOI ToolClad](https://zenodo.org/badge/DOI/10.5281/zenodo.19957596.svg)](https://doi.org/10.5281/zenodo.19957596)
[![DOI Empirical Eval](https://zenodo.org/badge/DOI/10.5281/zenodo.20043247.svg)](https://doi.org/10.5281/zenodo.20043247)

---

**本番環境向けポリシー制御エージェントランタイム。**
*同じエージェント。安全なランタイム。*

![A Cedar policy denies a live agent's privileged tool call](https://raw.githubusercontent.com/ThirdKeyAI/Symbiont/main/docs/media/cedar-demo.gif)

> **ここで見えているもの：** 実際のモデル (`claude-haiku-4.5`) がエージェントフリートの一覧表示を要求します。Cedar の `forbid` ルールが**毎回のリトライで**その呼び出しを拒否します — コード変更は不要、ポリシーだけです。[コマンド1つで再現する ↓](#ポリシーゲートがツールを拒否する様子を見る--セットアップ不要コマンド1つ) · [▶ 完全なウォークスルー](https://www.youtube.com/watch?v=RPyKpqKz5ik)

Symbiont は、明示的なポリシー、アイデンティティ、監査制御の下で AI エージェントとツールを実行するための Rust ネイティブランタイムです。

多くのエージェントフレームワークはオーケストレーションに注力しています。Symbiont は、エージェントが実際のリスクを伴う実環境で動作する場面に注力しています：信頼されていないツール、機密データ、承認境界、監査要件、再現可能な適用。

---

**Symbiont 2.0：** 更新前に[移行ガイド](docs/migration-2.0.md)と[リリースの検証](docs/ja/release-verification.md)を確認してください。プロンプトキャッシュとガバナンス下の改善機能は明示的な有効化が必要なオプションです。既存エージェントで自動的に有効になることはありません。

## なぜ Symbiont か

AI エージェントはデモは簡単ですが、信頼を得るのは難しいものです。

エージェントがツールの呼び出し、ファイルへのアクセス、メッセージの送信、外部サービスの呼び出しを行えるようになると、プロンプトとグルーコードだけでは不十分です。必要なのは：

* **ポリシー適用** — エージェントに許可される操作の制御 — 組み込み DSL と [Cedar](https://www.cedarpolicy.com/) 認可
* **ツール検証** — 盲目的な信頼に頼らない実行 — [SchemaPin](https://github.com/ThirdKeyAI/SchemaPin) による MCP ツールの暗号化検証
* **ツール契約** — ツールの実行方法を規定 — [ToolClad](https://github.com/ThirdKeyAI/ToolClad) による宣言的な引数検証、スコープ強制、インジェクション防止
* **エージェントアイデンティティ** — 誰が操作しているかの把握 — [AgentPin](https://github.com/ThirdKeyAI/AgentPin) ドメイン固定 ES256 アイデンティティ
* **サンドボックス化** — リスクの高いワークロードの隔離 — Docker、gVisor (`runsc`)、または Firecracker microVM をエージェントごとに選択
* **監査証跡** — 何が起こり、なぜ起こったかの記録 — 暗号化的に改ざん防止されたログ
* **承認ゲート** — 機密アクションへの対応 — ポリシーが要求する場合の実行前の人間によるレビュー

Symbiont はそのレイヤーのために構築されています。

### Open Agent Trust Stack (OATS) — リファレンス実装

Symbiont は **[Open Agent Trust Stack (OATS)](https://openagenttruststack.org) のリファレンス実装**です — 事後的なインターセプトではなく、構造的な強制を通じて AI エージェントの実行を保護するためのオープン仕様（CC BY 4.0）です（「許可されるものを定義し、それ以外はすべて構造的に表現不能にする」）。OATS 仕様は Symbiont の本番運用経験に根ざしており、Symbiont の設計は OATS のレイヤーを直接トレースしています：

| OATS Layer | Symbiont mapping |
|---|---|
| **Layer 1 — ORGA Loop**（typestate で強制された Observe-Reason-Gate-Act） | `crates/runtime/src/reasoning/` — typestate で強制されたフェーズ。ポリシーゲートはコンパイル時にスキップ不能です。[Wanger 2026 / DOI 10.5281/zenodo.19896446](https://doi.org/10.5281/zenodo.19896446) を参照。 |
| **Layer 2 — Tool Contracts** | [ToolClad](https://github.com/ThirdKeyAI/ToolClad) の宣言的な `.clad.toml` マニフェスト + `crates/runtime/src/toolclad/` 内の `agent_summary` typestate フェンス。[Wanger 2026 / DOI 10.5281/zenodo.19957596](https://doi.org/10.5281/zenodo.19957596) を参照。 |
| **Layer 3 — Identity** | MCP ツール向けの [SchemaPin](https://github.com/ThirdKeyAI/SchemaPin) + [AgentPin](https://github.com/ThirdKeyAI/AgentPin) ES256 ドメイン固定エージェントアイデンティティ。 |
| **Layer 4 — Policy Engine** | Cedar ポリシーゲート（`crates/runtime/src/reasoning/cedar_gate.rs`）+ エージェント間呼び出し向けの `CommunicationPolicyGate`。両者とも v1.14.0 以降デフォルトでフェイルクローズです。 |
| **Layer 5 — Audit Journal** | 推論ループ内のハッシュチェーン化された Ed25519 署名付き `BufferedJournal`。`crates/runtime/src/logging.rs` 内の暗号化されたモデル I/O ログ。 |

Symbiont は **OATS Extended**（C1–C7 + E1–E8）に準拠しています。仕様の基礎となる構造的強制ランタイムの実証的比較は [Wanger 2026 / DOI 10.5281/zenodo.20043247](https://doi.org/10.5281/zenodo.20043247) を参照してください。

---

## クイックスタート

### ポリシーゲートがツールを拒否する様子を見る — セットアップ不要、コマンド1つ

Cedar の `forbid` が特権ツールをブロックする一方、安全なツールは通過します。公開イメージに対してこれをコピー＆ペーストしてください（クローン不要、ビルド不要）：

```bash
docker run --rm --entrypoint sh ghcr.io/thirdkeyai/symbi:latest -c '
mkdir -p /tmp/p && cat > /tmp/p/policy.cedar <<EOF
forbid(principal, action == Symbi::Action::"tool_call::list_agents",   resource);
permit(principal, action == Symbi::Action::"tool_call::system_health", resource);
EOF
echo "{\"tool_name\":\"list_agents\"}"   | symbi policy evaluate --stdin --policies /tmp/p --json
echo "{\"tool_name\":\"system_health\"}" | symbi policy evaluate --stdin --policies /tmp/p --json'
```

```json
{"decision":"deny","reason":"deny policies matched: policy_0","tool":"list_agents", ...}
{"decision":"allow","reason":"allow policies matched: policy_1","tool":"system_health", ...}
```

これは、ランタイムがライブの推論ループに組み込むのと同じ Cedar ゲートです — まさに上のデモで示された拒否そのものです。

### CLI をインストール

```bash
# Linux / macOS — 最新版を ~/.symbi/bin にインストール
curl -fsSL https://raw.githubusercontent.com/ThirdKeyAI/Symbiont/main/scripts/install.sh | bash
export PATH="$HOME/.symbi/bin:$PATH"
symbi --help
```

リポジトリのインストーラーは、展開前に HTTPS のリリース一覧に記載された SHA-256 を `sha256sum` または `shasum` で検証します。最新版を `~/.symbi/bin` にインストールしますが、独立した Sigstore ID 検証は行いません。インストーラーはバイナリをインストールするだけです。シェルのプロファイルを編集せず、プロジェクトファイルやトークンも作成しません。インストール先のルートを変える場合は `bash` プロセスに `SYMBI_INSTALL_DIR` を設定してください。バージョンを固定する場合は手動でダウンロードします。 [2.0 リリースの検証](docs/ja/release-verification.md).

サンドボックスはホストに依存します。macOS では、エージェントは Docker ティア（`tier1`）で実行されます。Landlock、gVisor、Firecracker、およびファイルブローカーの機能には Linux が必要です。Windows ではガバナンス下の実行はサポートされていません。[プラットフォームのサポート](docs/ja/getting-started.md#platform-support)を参照してください。

### 前提条件

* Docker（推奨）または Rust 1.89+

### プロジェクトをスキャフォールドして実行する（Docker、約 60 秒）

```bash
# 1. 現在のディレクトリにプロジェクトを作成します。
#    symbiont.toml、agents/、policies/、docker-compose.yml、および
#    新たに生成された SYMBIONT_MASTER_KEY を含む .env を生成します。
docker run --rm -v $(pwd):/workspace ghcr.io/thirdkeyai/symbi:latest \
  init --profile assistant --no-interact --dir /workspace

# 2. ランタイムを起動します。.env を自動的に読み込みます。
docker compose up
```

これだけです — Runtime API は `http://localhost:8080`、HTTP Input は `http://localhost:8081` で動作します。
ビルド済みエージェントを参照するには `symbi init --catalog list`（または Docker の同等コマンド）を使用してください。

### その他の Docker レシピ

```bash
# プロジェクトなしのアドホックランタイム（一時的、マスターキーなし）
docker run --rm -p 8080:8080 -p 8081:8081 ghcr.io/thirdkeyai/symbi:latest up

# MCP サーバーのみ
docker run --rm -p 8080:8080 ghcr.io/thirdkeyai/symbi:latest mcp

# エージェント定義を解析（`.symbi`。レガシーの `.dsl` も受け付けます）
docker run --rm -v $(pwd):/workspace ghcr.io/thirdkeyai/symbi:latest \
  dsl -f /workspace/agent.symbi
```

### ソースからビルド

```bash
cargo build --release
./target/release/symbi --help

# ローカルでプロジェクトをスキャフォールドし、ランタイムを起動します
./target/release/symbi init --profile assistant --no-interact
./target/release/symbi up
```

> 本番デプロイメントの場合は、信頼されていないツール実行を有効にする前に `SECURITY.md` と[デプロイメントガイド](https://docs.symbiont.dev/getting-started)を確認してください。

---

## 仕組み

Symbiont はエージェントの意図と実行権限を分離します：

1. **エージェントが提案** — 推論ループ（Observe-Reason-Gate-Act）を通じてアクションを提案
2. **ランタイムが評価** — 各アクションをポリシー、アイデンティティ、信頼チェックに照らして評価
3. **ポリシーが決定** — 許可されたアクションは実行され、拒否されたアクションはブロックまたは承認にルーティング
4. **すべてが記録** — すべての決定に対する改ざん防止監査証跡

モデル出力が実行権限として扱われることはありません。ランタイムが実際に何が起こるかを制御します。

### 例：信頼されていないツールがポリシーによりブロックされる

エージェントが未検証の MCP ツールを呼び出そうとします。ランタイムは：

1. SchemaPin 検証ステータスを確認 — ツール署名が存在しないか無効
2. Cedar ポリシーを評価 — `forbid(action == Action::"tool_call") when { !resource.verified }`
3. 実行をブロックし、完全なコンテキストとともに拒否をログに記録
4. オプションで、手動承認のためにオペレーターにルーティング

コード変更は不要です。ポリシーが実行を制御します。

---

## DSL 例

```symbiont
agent secure_analyst(input: DataSet) -> Result {
    policy access_control {
        allow: read(input) if input.verified == true
        deny: send_email without approval
        audit: all_operations
    }

    with memory = "persistent", requires = "approval" {
        result = analyze(input);
        return result;
    }
}
```

完全な文法（`metadata`、`schedule`、`webhook`、`channel` ブロックを含む）については [DSL ガイド](https://docs.symbiont.dev/dsl-guide)を参照してください。

> **ファイル拡張子：** Symbiont のエージェント定義は正規の拡張子として `.symbi` を使用します（例：`agents/assistant.symbi`）。レガシーの `.dsl` 拡張子は後方互換性のために今後も無期限に解析され続けますが、`symbi init` でスキャフォールドされる新しいプロジェクトおよびこのリポジトリ内のすべての例は `.symbi` を使用します。

---

## コア機能

| 機能 | 説明 |
|-----------|-------------|
| **ポリシーエンジン** | エージェントアクション、ツール呼び出し、リソースアクセスに対するきめ細かな [Cedar](https://www.cedarpolicy.com/) 認可 |
| **ツール検証** | 実行前の MCP ツールスキーマの [SchemaPin](https://github.com/ThirdKeyAI/SchemaPin) 暗号化検証 |
| **ツール契約** | [ToolClad](https://github.com/ThirdKeyAI/ToolClad) 宣言的契約による引数検証、スコープ強制、Cedar ポリシー生成 |
| **エージェントアイデンティティ** | エージェントおよびスケジュールタスク向けの [AgentPin](https://github.com/ThirdKeyAI/AgentPin) ドメイン固定 ES256 アイデンティティ |
| **推論ループ** | ポリシーゲートとサーキットブレーカーを備えた型状態強制の Observe-Reason-Gate-Act サイクル |
| **サンドボックス化** | Docker、gVisor (`runsc`)、または Firecracker microVM — DSL の `with { sandbox = ... }` ブロックでエージェントごとに選択可能 |
| **監査ログ** | すべてのポリシー決定に対する構造化レコード付き改ざん防止ログ |
| **シークレット管理** | Vault/OpenBao 統合、AES-256-GCM 暗号化ストレージ、エージェントごとのスコープ |
| **MCP 統合** | ガバナンス付きツールアクセスを備えたネイティブ Model Context Protocol サポート |

追加機能：ツール/スキルコンテンツの脅威スキャン（40 ルール、10 攻撃カテゴリ）、Cron スケジューリング、永続エージェントメモリ、ハイブリッド RAG 検索（LanceDB/Qdrant）、Webhook 検証、配信ルーティング、OTLP テレメトリ、HTTP セキュリティ強化、[Claude Code](https://github.com/thirdkeyai/symbi-claude-code) および [Gemini CLI](https://github.com/thirdkeyai/symbi-gemini-cli) 向けガバナンスプラグイン。詳細は[完全なドキュメント](https://docs.symbiont.dev)を参照してください。

代表的なベンチマークは[ベンチマークハーネス](crates/runtime/benches/performance_claims.rs)と[閾値テスト](crates/runtime/tests/performance_claims.rs)で確認できます。

---

## セキュリティモデル

Symbiont はシンプルな原則に基づいて設計されています：**モデル出力は実行権限として信頼されるべきではない。**

アクションはランタイム制御を通過します：

* **ゼロトラスト** — すべてのエージェント入力はデフォルトで信頼されない
* **ポリシーチェック** — すべてのツール呼び出しとリソースアクセスの前に Cedar 認可
* **ツール検証** — SchemaPin によるツールスキーマの暗号化検証
* **サンドボックス境界** — エージェントごとに隔離レベルを選択：Docker（デフォルト）、gVisor（`runsc` syscall フィルター）、または Firecracker（microVM）
* **オペレーター承認** — 機密アクションに対する人間によるレビューゲート
* **シークレット制御** — Vault/OpenBao バックエンド、暗号化ローカルストレージ、エージェント名前空間
* **監査ログ** — すべての決定の暗号化的改ざん防止レコード

信頼されていないコードやリスクの高いツールを実行する場合、脆弱なローカル実行モデルだけを境界として頼るべきではありません。[`SECURITY.md`](SECURITY.md) と[セキュリティモデルドキュメント](https://docs.symbiont.dev/security-model)を参照してください。

---

## ワークスペース

| クレート | 説明 |
|-------|-------------|
| `symbi` | 統合 CLI バイナリ |
| `symbi-runtime` | コアエージェントランタイムおよび実行エンジン |
| `symbi-dsl` | DSL パーサーおよびエバリュエーター |
| `symbi-channel-adapter` | Slack/Teams/Mattermost アダプター |
| `repl-core` / `repl-proto` / `repl-cli` | インタラクティブ REPL および JSON-RPC サーバー |
| `repl-lsp` | Language Server Protocol サポート |
| `symbi-shell` | オーサリング、オーケストレーション、リモートアタッチのためのインタラクティブ TUI（Beta） |
| `symbi-a2ui` | 管理ダッシュボード（Lit/TypeScript、アルファ版） |

ガバナンスプラグイン: [`symbi-claude-code`](https://github.com/thirdkeyai/symbi-claude-code) | [`symbi-gemini-cli`](https://github.com/thirdkeyai/symbi-gemini-cli)

---

## ドキュメント

* [はじめに](https://docs.symbiont.dev/getting-started)
* [セキュリティモデル](https://docs.symbiont.dev/security-model)
* [ランタイムアーキテクチャ](https://docs.symbiont.dev/runtime-architecture)
* [推論ループガイド](https://docs.symbiont.dev/reasoning-loop)
* [DSL ガイド](https://docs.symbiont.dev/dsl-guide)
* [API リファレンス](https://docs.symbiont.dev/api-reference)

本番環境での Symbiont の導入を検討している場合は、セキュリティモデルとはじめにドキュメントから始めてください。

---

## SDK

アプリケーションから Symbiont ランタイムと連携するための公式クライアント SDK：

| 言語 | パッケージ | リポジトリ |
|------|-----------|-----------|
| **JavaScript/TypeScript** | [symbiont-sdk-js](https://www.npmjs.com/package/symbiont-sdk-js) | [GitHub](https://github.com/ThirdKeyAI/symbiont-sdk-js) |
| **Python** | [symbiont-sdk](https://pypi.org/project/symbiont-sdk/) | [GitHub](https://github.com/ThirdKeyAI/symbiont-sdk-python) |

> **本番環境での推奨：** JS および Python の SDK は、アプリケーション統合やプロトタイピングを目的とした HTTP クライアントです。本番環境のエージェントワークロードには、Symbiont の完全な typestate ベースの安全性保証 — 機能認可、ポリシー適用、ライフサイクル不変条件がランタイムではなくコンパイル時に強制される — を活用するため、**Rust 実装**の上に直接構築することを推奨します。動的言語のクライアントは、リクエストがランタイム境界を越えた後にしかこれらのプロパティを検証できません。

---

## ライセンス

* **Community エディション**（Apache 2.0）：コアランタイム、DSL、ポリシーエンジン、ツール検証、サンドボックス化、エージェントメモリ、スケジューリング、MCP 統合、RAG、監査ログ、すべての CLI/REPL ツール。
* **Enterprise エディション**（商用ライセンス）：コンプライアンス監査エクスポート、AI 駆動ツールレビュー、暗号化マルチエージェント協調、監視ダッシュボード、専用サポート。（3 つのサンドボックスバックエンド — Docker、gVisor、Firecracker — はすべて OSS です。）

エンタープライズライセンスについては [ThirdKey](https://thirdkey.ai) にお問い合わせください。

---

<div align="right">
  <img src="symbi-trans.png" alt="Symbi ロゴ" width="120">
</div>
