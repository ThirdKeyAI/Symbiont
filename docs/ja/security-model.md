# セキュリティモデル

Symbiont がエージェントのアクションをどのように封じ込め、どのアクションの実行を許可するかを決定し、何が起きたかを記録するかを説明します。

## 目次


---

## 概要

このページは、3.0 ランタイムが実装している制御を説明します。[セキュリティ制御カタログ](/security/)は各制御をそのコードとテストに対応付け、実装状況と保存された検証エビデンスを区別しています。[封じ込めガイド](/containment-branch-guide)は、どのエントリーポイントが各境界を使用するか、そして各配備が何を用意する必要があるかを列挙しています。ここで説明する制御は、それらのページに列挙された経路にのみ適用されます。

### 信頼の前提

ランタイムとホストの管理者は信頼されます。以下の制御は、エージェント、モデル出力、ツール、およびそれらが読み取るコンテンツを制約します。ランタイムのバイナリ、その設定、またはホストを変更できる者に対しては保護しません。

### 原則

- **フェイルクローズ:** ポリシー、検証者、承認サーフェス、監査ストアのいずれかが欠けている場合、アクションは許可されるのではなく拒否されます。
- **最小権限:** サンドボックスはネットワークアクセスもホストマウントもない状態で起動し、各ツールはその呼び出しに付与されたファイルと認証情報のみを受け取ります。
- **厳密な認可:** ポリシーと承認の決定は、ツール名やその説明ではなく、実際に実行される準備済み呼び出しに結び付けられます。
- **主張よりエビデンス:** 対象となる実行は、署名されハッシュチェーン化されたジャーナルを書き込み、事後に検証できます。

---

## サンドボックス

コマンド、パーサー、MCP stdio サーバー、管理 CLI ワーカーは、設定で選択されたサンドボックス内で実行されます。DSL の `with sandbox = "..." { }` でエージェントごとに選択するか、`symbiont.toml` の `[sandbox] tier = "..."` でプロジェクトのデフォルトを設定します。ランタイムがリスクを評価してティアを選択することはありません。

| ティア | 設定名 | 境界 | 備考 |
|------|-------------|----------|-------|
| 開発ホスト | `none` (`tier0`) | なし | `SYMBIONT_ALLOW_UNISOLATED=1` が必要。本番環境では拒否 |
| Landlock | `landlock` | ネイティブプロセスに対するカーネルのアクセス制御 | Linux のみ。デーモン不要 |
| Tier 1 | `docker` (`tier1`) | コンテナ | デフォルト |
| Tier 2 | `gvisor` (`tier2`) | gVisor ユーザー空間カーネル上のコンテナ | `runsc` が必要 |
| Tier 3 | `firecracker` (`tier3`) | KVM microVM | カーネルと rootfs イメージが必要 |
| ホスト型 | `e2b` | このホスト上にはなし | 利用不可。後述 |

オンホストのティアはすべてオープンソースのランタイムに同梱されています。あるホストでどれが実行できるかは、そのオペレーティングシステムに依存します。[プラットフォームのサポート](/getting-started#platform-support)を参照してください。

> 強力な分離は基盤であり、追加販売の対象ではありません。コミュニティが依存する境界を自ら読み、監査し、再現できるように、各ティアはオープンソースのランタイムに留まります。ゲスト認証はその最も明快な例です。読むことのできないソースに対するフィンガープリントは何も証明しないため、ゲストサービスはまさにセキュリティ制御であるからこそオープンソースになっています。

### 保護されたプロジェクトパス

どのティアも、プロジェクト自身の設定や監査ストレージを露出させるマウントやルートを拒否します。対象は `symbiont.toml`、`toolclad.toml`、`mcp-config.toml`、`scope`、`agents`、`tools`、`policies`、`.symbiont`、`.git` です。このチェックは正規化されたパスに対して双方向に実行されるため、保護されたパスの親をマウントすることも拒否されます。

### 開発ホスト（`none`）

`tier = "none"` は、コマンドを通常のホストプロセスとして実行します。これはプロセスのライフサイクル制御を提供するものであり、封じ込めではありません。`SYMBIONT_ALLOW_UNISOLATED=1` が必要であり、`SYMBIONT_ENV=production` の場合は、この変数が設定されていても常に拒否されます。

<a id="landlock-daemon-free"></a>

### Landlock（ネイティブワーカー）

番号ではなく `landlock` という名前で指定します。このオプションの Linux バックエンドは、ネイティブプロセスと外部で管理される委譲スーパーバイザーを使用します。コンテナイメージもコンテナデーモンも不要です。既定は引き続き Docker です。[サービスのセットアップと移行](/landlock-supervision)を参照してください。

**設定：** エージェントごとに `with sandbox = "landlock"` を指定するか、`symbiont.toml` の `[sandbox] tier = "landlock"` を設定します。HTTP 登録エージェントとスケジュール済みエージェントは明示的に選択する必要があり、既定値は Docker/Tier1 のままです。読み取り専用および書き込み可能な上限は、他のバックエンドと共通の `[sandbox.roots]` から取得されます。`[sandbox.landlock]` には `abi_floor`、`require_network`、メモリ、CPU、PID、ライフタイム、出力の各上限と、その `supervisor` 設定が含まれます。既定かつ最小のサポート ABI は 6 になりました。これは古い設定がより低い下限を指定している場合も同様です。設定でより高い下限を指定した場合はそちらが適用されます。ネイティブのリトルエンディアン x86_64 または aarch64 と、動作する seccomp フィルタリングが必要です。

**使用例：**
- エージェントごとにコンテナデーモンを動かすのが現実的でないワークステーションやデスクトップ
- イメージを用意せずに、ローカルプロセスのファイルシステム到達範囲、ソケット、送出されるシグナルを制限したい場合

**セキュリティ機能：**
- 宣言されたルートへのファイルシステム制限をカーネルが強制
- Landlock ABI 6 のスコープにより、ワーカーのドメイン外のプロセスに対するシグナル送信と抽象 Unix ソケットへの接続を防止。ドメイン内のシグナルは引き続き使用可能
- 既定の `require_network = true` では、seccomp が新規ソケットを拒否し、TCP、UDP、パス名付き Unix ソケットを対象とします。プライベートな Unix **ストリーム**ソケットペアは引き続き使用できます。データグラムペアは、無関係なパス名付きソケットへ送信できるため拒否されます。この制限を回避できないよう、`io_uring` の操作と代替のシステムコール ABI も拒否されます
- `require_network = false` は、新規の IPv4/IPv6 ソケットを明示的に許可します。ホストの Unix ソケット、他のソケットファミリー、データグラムペア、`io_uring` を許可するものではありません。このオプションはループバックを含む IP ネットワークへのアクセスを与えるものであり、送信先の許可リストではありません
- 動的リンクされたプログラムの起動に必要な、システムの実行ファイルディレクトリとライブラリディレクトリに対する基本的な読み取り／実行権限。書き込み可能なパス、ホームディレクトリ配下、`/etc` 全体の権限は含まれません
- ルールセットは完全な強制を要求します。クレートの既定はベストエフォートであり、カーネルがサポートしない内容を黙って無視しますが、その既定は使用しません
- ルールとシステムコールフィルタは、開かれたファイルシステムオブジェクトに対して親プロセス側で構築されます。準備後にルートを差し替えても、その権限を別の対象へ向け直すことはできません。子プロセスは制限を適用し、raw システムコールを用いて stderr より上のディスクリプタに close-on-exec を設定します。宣言されたルートが存在しない場合は準備が失敗します。任意のシステムパスが存在しない場合は省略され得ます。適用に失敗した場合は起動を中止します
- 継承された余分なファイル、ソケット、リングのディスクリプタは exec 時にクローズされます。stdin、stdout、stderr は明示的なケイパビリティのままです。SDK の呼び出し元は意図したチャネルのみを渡す必要があります。同梱の MCP 経路はパイプを使用します。これは、運用者が意図して stdio 経由で渡した、または読み取り可能なルートとして与えたケイパビリティを取り消すものではありません

**移行。** ABI 4 または 5 のホストはフェイルクローズするようになりました。`abi_floor` を下げても、弱い境界を復活させることはできません。Unix サービス、データグラムペア、`io_uring`、互換性のための実行ファイルを必要とするワークロードは、適切な監視付きバックエンドを使用してください。監査のディスクリプタには、境界バージョン 5、共有された受付と cgroup による監視、有効な ABI 要件、シグナル／ソケットのスコープ、ソケットポリシー、リングの拒否、継承ディスクリプタのポリシーが含まれます。

**現在のカバー範囲。** HTTP 登録エージェントとスケジュール済みエージェント、MCP stdio、ガバナンス下のワンショットコマンド、Git スナップショット、宣言ファイルのステージング、管理 CLI ワーカーがこのバックエンドを使用します。対話型 PTY は未対応です。未対応の経路で Landlock を選択した場合は、制限なしの実行に切り替わるのではなく失敗します。

**権限のライフタイム。** 一度適用されたドメインを緩めることはできません。SDK の CLI 子プロセスは、作業ディレクトリへの書き込み権限を含むドメインを起動時に一度だけ受け取ります。直接指定されたルートは、そのライフタイムの間、設定された階層を認可します。ファイル内容のスナップショットを取るわけではなく、書き込みを新規ファイルの公開に限定するものでもありません。宣言ファイルを伴わない MCP のディスカバリーと呼び出しでは、設定されたホストルートはクリアされます。ガバナンス下の MCP と低レベル SDK の CLI ワーカーは、cgroup が削除されるまで、共有された CPU／メモリ／ワーカーの予約を永続的に保持します。委譲された cgroup はリソース上限を強制し、プロセスグループを離れた子孫も停止します。スーパーバイザーの障害と watchdog の期限切れは、独立したサービスマネージャーが処理します。raw の `PreparedDomain` プリミティブはカーネルのアクセス制御を適用するだけで、リースは取得しません。

**フェイルクローズ。** 必要な Landlock ABI とネイティブアーキテクチャは、認可の前に検査されます。ルールセットの構築や適用の失敗（seccomp フィルタリングが利用できない場合を含む）は、ワーカーの実行ファイルが起動する前に起動を中止させます。部分的な適用も、制限なしのホスト実行へのフォールバックもありません。

**受付セマンティクス。** `SecurityTier` は半順序です。Landlock は明示的な Landlock 要件または分離なしの最小要件を満たしますが、ホスト型実行や番号付きの Docker/gVisor/Firecracker のはしごとは比較できません。ネイティブワーカーがコンテナや VM の要件を暗黙に満たすことを防ぎます。

**検証。** `crates/runtime/tests/landlock_sandbox.rs` は、差し替えられた読み取り／書き込みルートと元のオブジェクト経由の正当なアクセス、ソケットとシグナルの制限、継承ディスクリプタ、プライベートなストリーム IPC、明示的な IP アクセス、代替システムコール ABI の拒否を含め、実際に制限された子プロセスを検証します。`scripts/test-landlock-boundary.py --binary /path/to/symbi
--report /path/to/report.json` は、ローカルの合成フィクスチャを用いて、同梱の署名付き MCP ディスパッチ、有用な出力、ファイルシステム／TCP／UDP／Unix ソケットおよびシグナルの拒否、必須の監査、未サポートカーネルでの拒否を検証します。保護されたオブザーバーが、メッセージとシグナルの到達有無を独立して確認します。これらの検査は、適応的な脱出への耐性を立証するものではありません。別途 `scripts/test-landlock-supervision.py` が、実際の cgroup ライフサイクルの失敗を検証します。[カーネルの Landlock 仕様](https://docs.kernel.org/userspace-api/landlock.html)を参照してください。

### Tier 1: Docker

`symbiont.toml` の `[sandbox.docker]` で設定します。デフォルト値は次のとおりです。

```toml
[sandbox.docker]
image = "python:3.12-slim"
memory_limit = "512m"
cpu_limit = 1.0
pids_limit = 128
network_mode = "none"
user = "65534:65534"
working_dir = "/workspace"
```

ランタイムは常に次を適用します。

- すべての Linux ケイパビリティを削除して何も追加せず、`no-new-privileges` を設定
- 非 root の数値ユーザー。root と数値でないユーザーは拒否
- プロセス数、オープンファイル数、コアダンプ、ファイルサイズの上限
- プライベートな IPC 名前空間と cgroup 名前空間
- 各実行後のコンテナ削除

`network_mode` は `none` または `bridge` のみを受け付けます。ホスト名前空間と共有名前空間は拒否され、`bridge` は本番環境では拒否されます。外向きリクエストが必要なエージェントは、代わりにガバナンス下の HTTP ツールを使用します。[外向きアクセス制御（outbound capabilities）](/outbound-capabilities)を参照してください。`extra_flags` は `--label=value` のみを受け付けます。完全な契約については [Docker の封じ込め](/docker-containment)を参照してください。

### Tier 2: gVisor

gVisor は、Docker ティアを `runsc` OCI ランタイム上で実行し、コンテナのシステムコールをユーザー空間カーネルで傍受します。それに応じてホストカーネルの攻撃対象領域は縮小します。上記の Docker の堅牢化も引き続き適用されます。

```toml
[sandbox.gvisor]
runtime_name = "runsc"   # registered Docker runtime name
runsc_binary = "runsc"   # binary used for the preflight check

[sandbox.gvisor.docker]
# The same keys as [sandbox.docker]
```

**前提条件：** [`runsc`](https://gvisor.dev/docs/user_guide/install/) をインストールし、`/etc/docker/daemon.json` で Docker ランタイムとして登録します。`symbi doctor` は `runsc` が到達可能かを報告します。

### Tier 3: Firecracker

**使用例：**
- 最高レベルの分離が必要なワークロード（信頼されないコード、マルチテナント、規制対象データ）
- syscall フィルタの粒度（gVisor）では不十分で、実際のカーネル境界が必要な場合
- ブラスト半径をより強力に封じ込める実行ごとの VM ライフサイクル

**セキュリティ機能：**
- KVM によるハードウェア仮想化
- 運用者が提供するカーネル + rootfs を用いた実行ごとの microVM
- 読み取り専用のルートファイルシステム。書き込み可能な rootfs は拒否されます
- ホストとカーネル表面を共有しない
- **ゲスト認証：** ハンドシェイクでプロトコルバージョンとゲストサービスのソースのフィンガープリントを検証し、古いイメージや一致しないイメージはコマンド送信前に拒否されます
- **独立した VMM 所有権：** 推論ループの外にあるスーパーバイザが VM のライフタイムを所有するため、VM がスーパーバイザより長く存続することはなく、孤立した VM は再利用可能な PID ではなく検証済みのプロセス識別子に対して回収されます
- **非特権のゲストワークロード：** コマンドは非 root のゲストユーザーとして実行され、`no_new_privs` とプロセス数・ファイルディスクリプタ数の明示的な上限が適用されます

**設定：** `symbiont.toml` の `[sandbox.firecracker]`：

```toml
[sandbox]
tier = "tier3"

[sandbox.firecracker]
kernel_image_path = "/var/lib/firecracker/vmlinux"
rootfs_path       = "/var/lib/firecracker/rootfs.ext4"
vcpus             = 1
mem_mib           = 512
rootfs_read_only  = true
```

**前提条件：** 運用者は (a) Firecracker 互換のカーネルイメージと (b) 対応するコンパイル済みゲストサービスを含むルートファイルシステムイメージの両方を用意する必要があります。**ステップバイステップのクイックスタート、VM 内 init コントラクト、ハードニングチェックリストについては [`docs/firecracker-setup.md`](/firecracker-setup) を参照してください。** `symbi doctor` は `firecracker` バイナリが到達可能かを報告します。

両方の成果物が揃ったら、次のコマンドで tier3 プロジェクトをスキャフォールドできます：

```bash
symbi init --profile assistant --sandbox tier3 \
  --firecracker-kernel /var/lib/firecracker/vmlinux \
  --firecracker-rootfs /var/lib/firecracker/rootfs.ext4
```

`symbi init` は `symbiont.toml` を書き出す前に両方のファイルが存在することを検証するため、設定ミスは最初のエージェント実行時ではなくスキャフォールド時に表面化します。

### ホスト型実行：E2B

DSL と設定は `e2b` を受け付けますが、ガバナンス下の実行は "hosted command transport is unavailable" というエラーで拒否します。ホストへのフォールバックはありません。受付順序において、ホスト型実行はホスト分離の要件も Landlock の要件も満たしません（`SecurityTier::satisfies`）。

---

## ポリシーの強制

推論ループが提案するすべてのアクションは、実行前にポリシーゲートを通過します。効果を生じさせるには、インライン DSL ポリシー、Cedar ポリシー、および必要な人間の承認のすべてが許可しなければなりません。

### フェイルクローズのデフォルト

推論ループはデフォルトで**フェイルクローズ**です。ポリシーバックエンドが設定されていない場合、`DefaultPolicyGate::new()` はすべての `ToolCall` および `Delegate` アクションを、理由 `"No policy gate configured (DefaultPolicyGate::new is
fail-closed; wire OpaPolicyGateBridge or pass --insecure-allow-all)"` を付けて拒否します。`Respond` アクションは引き続き許可されるため、エージェントはテキストで応答できます。

ローカル開発に限り、許可モードですべてのアクションを許可できます。

- `symbi up --insecure-allow-all`、または
- `symbi up` と `symbi run` に対する `SYMBI_INSECURE_ALLOW_ALL=1`。

このモードでは、ランタイムは起動時に警告バナーを表示し、評価されたすべてのアクションをログに記録します。[ガバナンス下の改善](/governed-improvements)の実行はこのモードを拒否します。

<a id="cedar-policy-engine"></a>

### Cedar ポリシー

[Cedar](https://www.cedarpolicy.com/) はデフォルトのポリシーバックエンドであり、公開されているすべてのバイナリに含まれています。`symbi up` と `symbi run` は起動時に `policies/*.cedar` を、デフォルト拒否の `CedarPolicyGate` に読み込みます。ポリシーファイルが存在しない場合は、上記のフェイルクローズのデフォルトにフォールバックします。

リクエストは次の名前を使用します。

| 要素 | 形式 |
|---------|------|
| プリンシパル | `Agent::"<agent-id>"`（エージェントの UUID） |
| テキスト応答 | `Action::"respond"` |
| ツール呼び出し | `Action::"tool_call::<tool-name>"` |
| 委譲 | `Action::"delegate::<target-agent>"` |

例えば、すべてのエージェントが `billing` に委譲するのを禁止するには次のようにします。

```cedar
forbid(
    principal,
    action == Action::"delegate::billing",
    resource
);
```

エージェントを実行せずに決定をテストするには `symbi policy evaluate` を使用します。これはツール呼び出しイベントを読み取り、指定したポリシーディレクトリに対する許可または拒否を報告します。ライブラリ利用者は `--no-default-features` で `symbi-runtime` から Cedar を除外できます。`symbi` バイナリには常に含まれます。

SDK 利用者は `CedarPolicyGate` を直接配線できます。

```rust
use symbi_runtime::reasoning::cedar_gate::CedarPolicyGate;

// Create a Cedar policy gate with deny-by-default stance
let cedar_gate = CedarPolicyGate::deny_by_default();
let agent_id = symbi_runtime::types::AgentId::new();
let (journal, audit) = symbi_runtime::reasoning::run_audit::open_run_journal(
    trusted_project, agent_id,
).await?;
println!("Audit: {}", serde_json::to_string(&audit)?);
let runner = ReasoningLoopRunner::builder()
    .provider(provider)
    .executor(executor)
    .policy_gate(Arc::new(cedar_gate))
    .journal(journal)
    .build();
```

### サーフェスごとのポリシースコープ

エントリーポイントは脅威モデルを共有しません。`symbi run` と HTTP 入力サーバーは実際のツール呼び出しをディスパッチし、`symbi shell` は独自のファイル編集ツールを持ち、`symbi up` のチャットコーディネーターはツールをまったく実行しません。そのため、ポリシーは階層化されています。

- `policies/*.cedar`：**共有**。すべてのサーフェスのゲートが読み込みます。
- `policies/<surface>/*.cedar`：名前の付いたサーフェス**のみ**が読み込みます。

サーフェス名は `run`、`coordinator`、`http-input`、`managed-cli`、`eval`、`shell`、`scheduler`、`mcp-server` です。`symbi up` はサーフェスごとに 1 つのゲートを構築するため、無人の Webhook エージェント向けの許可がオペレーターのチャット経路に届くことはありません。これらは 1 つのエスカレーションキューを共有するため、保留されたアクションは同じ承認者に届きます。

フラットなディレクトリはあらゆる場所に適用するルールのために残し、ツール固有のものは対応するサーフェスの下に配置してください。Mode B が読み込むのは `policies/managed-cli/` であり、`policies/run/` ではありません。誤ったディレクトリに置かれたポリシーはどこからも読み込まれず、ポリシーがない場合と同じように見えます。ゲートがフェイルクローズにフォールバックした場合、ログは検索した両方のディレクトリを示します。

### インライン効果ポリシー

エージェント定義は、Cedar とは独立して効果を制限する `policy` ブロックを持つことができます。ランタイムは固定されたサブセットを強制します。すなわち、セレクターがリテラル文字列、文字列配列、または真偽値である `allow` と `deny` のルールです。`require:` や `audit:` を含むサポート対象外のルールは、プロバイダー呼び出しの前に呼び出しを失敗させます。

```symbi
policy shared {
    deny: ["shell", "delegate::untrusted"]
}
```

サポートされるルールと、それらを強制するエントリーポイントについては、[インライン効果ポリシー](/inline-policies)を参照してください。

### OPA バックエンドのトランスポート

`SYMBIONT_OPA_URL` を指定して `OpaPolicyGateBridge` を使用する場合、クライアントは**非ループバックホストへの平文 HTTP を拒否し**、フェイルクローズ（拒否）します。そうしなければ、経路上の攻撃者が `allow` 判定を偽装できる可能性があるためです。平文が許可されるのは、ループバック（ローカルの OPA サイドカー）の場合、または `SYMBIONT_OPA_ALLOW_INSECURE=1` が設定されている場合（ローカルテスト専用）のみです。各認可クエリで bearer トークンを送信するには `SYMBIONT_OPA_AUTH_TOKEN` を設定します。リモートの OPA エンドポイントには `https://` を使用してください。

### エージェント間通信

`CommunicationPolicyGate` は、すべての `ask`、`delegate`、`send_to`、`parallel`、`race` 呼び出しを実行前に評価します。

- **条件：** `SenderIs(agent)`、`RecipientIs(agent)`、`Always`、および複合条件の `All`/`Any`
- **効果：** `Allow` または `Deny { reason }`
- **優先度：** ルールは優先度の高い順に評価され、最初に一致したものが適用されます
- **デフォルト：** 拒否。許可するゲートをオプトインするのは開発用 REPL サーバーのみです。

拒否は、呼び出し元のエージェントがそれを踏まえて推論できるエラーとして返されます。

ローカルバス上のメッセージは、バスインスタンスごとに 1 つの鍵を使って Ed25519 で署名されます。メッセージは**暗号化されません**。ペイロードはプロセス内を平文で移動します。リモートバスのメッセージは、送信元エージェントを識別するために AgentPin JWT を伴います。

---

## 人間による承認

一部の呼び出しは、人がまさにその呼び出しを承認するまで実行してはなりません。呼び出しに承認が必要となるのは、その ToolClad マニフェストが人間の承認を要求する場合、またはそのツール名が `SYMBIONT_REQUIRE_APPROVAL_TOOLS`（カンマ区切り。`symbi up` が読み取ります）に列挙されている場合です。

1. ゲートは、1 つの期限を付けて呼び出しを共有エスカレーションキューに保留します。
2. 承認サーフェスは完全なリクエストを表示します。期限切れのリクエストは承認できず、いかなる効果も許可しません。
3. 承認により、準備済み呼び出し、プリンシパル、セッション、信頼されたコンテキストに結び付いた、厳密で一回限りのレシートが発行されます。ディスパッチの前には、引き続きポリシー評価、レシートの検査、および効果の前に必須の監査記録が実行されます。

承認サーフェスは次のとおりです。

- `symbi run --approval-terminal [--approval-timeout SECONDS]`。回答は制御端末から読み取り、パイプやワーカーの stdin からは決して読み取りません
- `symbi-shell` の Gate パネル（Ctrl+G）
- ランタイムの認証付き承認 API

これらがいずれもない場合、承認が必要な呼び出しはフェイルクローズします。監査記録は承認者をローカルのランタイム運用者の OS アカウントとして記録します。個人を検証するものではありません。[承認ライフサイクル](/approval-lifecycle)と[準備済み呼び出し](/prepared-calls)を参照してください。

別個の `symbi-approval-relay` クレートは、ターミナルのプロンプトと Slack を競合させ、先に回答した方を受け付けるスタンドアロンのライブラリです。引数を秘匿化し、平文のログを保持します。ランタイムはこれを使用せず、第 2 チャネルによる確認も追加しません。

---

## 監査

### 保護された実行ジャーナル

通常および管理下の `symbi run`、HTTP 推論リクエスト、スケジュールされた ORGA 実行、MCP の `invoke_agent` 経路、コーディネーターのチャット、チャットプラットフォームへの応答は、`.symbiont/governed/` 配下に保護されたジャーナルを書き込みます。各レコードは Ed25519 で署名され、永続的に追記されてハッシュチェーン化され、呼び出しに結び付いたレコードはその実行 ID を持ちます。CLI は推論の前に実行 ID、ジャーナルのパス、公開鍵を表示します。ジャーナルを開けない場合や必須のレコードを書き込めない場合、実行はそれ以上の効果を生じる前に停止します。

保管しておいた公開鍵と実行 ID を使って、後から実行を検証します。

```bash
symbi audit inspect .symbiont/governed/<journal> --public-key <HEX> --run-id <UUID>
```

このコマンドは、作業を再実行することなく、不完全または不明な結果を報告します。保護されたジャーナルは現在 Unix を必要とします。形式、鍵の保管、カバー範囲の制限については[実行監査](/run-audit)を参照してください。

SDK の `ReasoningLoopRunner::builder()` は明示的なジャーナルを必要とします。`BufferedJournal` はテストと表示専用であり、永続性を提供しません。

### その他の署名付きレコード

- 批評者（critic）監査チェーン（`reasoning/critic_audit.rs`）は、署名されハッシュチェーン化されたライブラリ型ですが、同梱のエントリーポイントは使用していません。
- セッショントランスクリプトは署名されハッシュチェーン化されますが、デフォルトで無効の `session` フィーチャーが必要です。

---

## ランタイム API の認証

`symbi up --api-keys-file PATH` は、キーストアを使って `/api/v1/*` を保護します。キーは `symbi api-key create KEY_ID --file PATH` で作成します。このコマンドはキーを一度だけ表示し、ファイル（モード `0600` で保持される JSON ストア）にはその Argon2 ハッシュのみが書き込まれます。レガシーの単一の `SYMBIONT_API_TOKEN` も引き続き動作しますが、非推奨であり、警告をログに記録します。

---

## ツールのセキュリティ

Symbiont はツールのセキュリティのために、相補的な 2 つのレイヤーを提供します。

- **SchemaPin**：MCP ツールスキーマの暗号学的検証（同一性と完全性）
- **[ToolClad](/toolclad)**：引数の検証、スコープの強制、インジェクション防止、Cedar ポリシー生成を備えた宣言的なツール契約

ToolClad はツールが*どのように*実行されるか（入力検証、スコープの境界、エビデンスの取得）を統制します。SchemaPin はツールの同一性を信頼する*かどうか*（署名検証、鍵のピン留め）を統制します。

### SchemaPin の検証

```mermaid
sequenceDiagram
    participant Tool as Tool Provider
    participant SP as SchemaPin
    participant Runtime as Symbiont Runtime
    participant Agent as Agent

    Tool->>Tool: Sign schema with provider private key
    Tool->>SP: Publish signed schema + public key

    Agent->>Runtime: Request Tool Use
    Runtime->>SP: Verify schema signature against pinned key
    SP-->>Runtime: Verification Result (valid / invalid / unknown key)
    Runtime-->>Agent: Allow/Deny Tool Use
```

MCP スキーマ検証は、SDK の `call_tool` を含め、**デフォルトで強制されます**（`enforce_mcp_verification = true`）。鍵の欠如や未署名のスキーマは呼び出しをブロックします。サーバーエントリーは `public_key_pem` で鍵をプロビジョニングできます。指定がない場合、鍵は初回使用時にローカルの鍵ストアにピン留めされます（TOFU）。ローカル開発では `ToolCladExecutor::with_mcp_verification(false)` でオプトアウトできます。本番環境はこのオプトアウトを拒否します。[MCP ツール](/mcp-tools#verification-and-local-development)を参照してください。

検証は純粋に暗号学的なものです。ツールが何をするかをレビューするものではありません。

これとは別に、`symbi schemapin pin` と `symbi schemapin verify` は、セッション開始フックでの利用向けに、`.mcp.json` 内の各 MCP サーバーエントリーのハッシュをピン留めし、検査します。

### ガバナンス下の Blob ブローカー

[Blob](/mcp-tools#blob-task-handoffs) 統合は、ローカルデーモンへのランタイム所有の接続を通じて、Blob の 5 つのストレージツールのみを公開します。ランタイムは Cedar 認可の前にエンドポイントとスコープ付きトークンを固定し、Blob の SchemaPin 署名を検証します。この検証は無効化できません。デーモンの認証情報、ロッカーのマウント、ホストプロセスがサンドボックスワーカーに到達することはありません。保存されたコンテンツは引き続き信頼されない入力として扱われます。

### 外向き HTTP

ガバナンス下の HTTP ツールがネットワークに到達するのは、運用者が所有する[外向きアクセス制御（outbound capabilities）](/outbound-capabilities)を通じてのみです。これは各ツールを、名前付き操作、接続先、認証情報源、ライフタイムに結び付けます。

---

## ClawHavocスキルスキャナー

ClawHavoc スキャナーは、エージェントスキルに対するコンテンツレベルの防御を提供します。認識されたテキストファイルはロード前にスキャンされます。Critical または High の検出結果はスキャンを失敗させます。検出や読み取りの失敗、リンク、特殊ファイル、上限超過もスキャンを失敗させます。部分的なスキャンがクリーンと報告されることはありません。

コンテンツスキャンはデフォルトで有効であり、`SkillsConfig::scan_enabled` で任意に切り替えられます。ライブラリの呼び出し元は、`LoadedSkill` のスキャン状態と署名状態を強制する必要があります。検証は取得されたバンドルに適用されるものであり、元のディレクトリからの後続の読み取りや実行を不変にするものではありません。

### 制限された読み取りと署名検証

スキルの読み込みとスキャンは、ディレクトリハンドルを保持し、バンドル内のリンクを拒否します。ローダーは返却する命令テキストとして取得したものをスキャンするため、`SKILL.md` を読み取った後に差し替えても、未スキャンの命令に置き換えることはできません。シンボリックリンクされたスキルルートは拒否されます。信頼された親パスのエイリアスは選択時に解決されます。

署名検証は、まず 1,000 ファイル、ディレクトリ階層 20、ファイルあたり 16 MiB、合計 64 MiB を上限とするプライベートなスナップショットを作成します。これにはバイナリアセットと署名ファイルが含まれます。上限を超えるバンドルやリンクを含むバンドルは、暗号学的検証の前に拒否されます。署名は現在 `symbi-skill-v2` エンベロープを使用します。ルートのみのレガシー署名は拒否されるため、`symbi skills sign DIR --key KEY.pem --domain publisher.example` で再署名する必要があります。

`verify_skill_with_discovery(path, discovery, expected_domain)` は、明示的に信頼された DNS 権威と、その権威を通じて取得したディスカバリー文書を必要とします。署名が主張するドメインを検査し、取得されたコンテンツと信頼された鍵から、名前、コンテンツハッシュ、マニフェスト、鍵識別子を導出します。署名されたエンベロープは、形式、正規化されたドメイン、名前、鍵識別子、署名タイムスタンプ、順序付けられた完全なマニフェストを結び付けます。マニフェストの各エントリーは、ファイル内容をそのパスとは別にハッシュ化し、パスと内容の境界の曖昧さを防ぎます。タイムスタンプは発行者の主張であり、信頼できる時刻のエビデンスではありません。キャッシュされたピンは鍵を識別するものであり、現在のコンテンツを検証するものではありません。ディスカバリー文書を持たないローダーは、署名されたコンテンツを未検証として報告します。`symbi skills verify` はすべての検証失敗とディスカバリー失敗で非ゼロ終了し、`symbi skills scan` は不完全なスキャンで非ゼロ終了します。

エンベロープは、形式、ドメイン、名前、鍵識別子、タイムスタンプ、そして可搬なスラッシュ区切りの UTF-8 パスを `sha256:HEX` のコンテンツダイジェストに対応付ける辞書順のオブジェクトを、この順に並べたコンパクトな UTF-8 JSON 配列です。除外されるのはルートの `.schemapin.sig` ファイルのみです。ペイロードは ECDSA P-256 と SHA-256 で署名されます。`.schemapin.sig` はメタデータのフィールド名を維持し、`schemapin_version = "symbi-skill-v2"` と `skill_hash = SHA256(payload)` を持ちます。利用側はこの形式をサポートする必要があります。レガシーの SchemaPin スキル検証ツールはこれを検証できません。ツールスキーマの署名とディスカバリー文書は、既存のプロトコルを維持します。`scripts/resign_skill.sh` は更新された実行ファイルを必要とし、公開済み署名を置き換える前に発行者の同一性を検査します。

### 重大度モデル

| レベル | アクション | 説明 |
|--------|----------|------|
| **Critical** | スキャン失敗 | アクティブな悪用パターン（リバースシェル、コードインジェクション） |
| **High** | スキャン失敗 | 認証情報窃取、権限昇格、プロセスインジェクション |
| **Medium** | 警告 | 疑わしいが潜在的に正当（ダウンローダー、シンボリックリンク） |
| **Warning** | 警告 | 低リスク指標（envファイル参照、chmod） |
| **Info** | ログ | 情報的な検出結果 |

### 検出カテゴリ（40ルール）

**オリジナル防御ルール（10）**
- `pipe-to-shell`、`wget-pipe-to-shell` -- パイプされたダウンロードによるリモートコード実行
- `eval-with-fetch`、`fetch-with-eval` -- eval + ネットワークによるコードインジェクション
- `base64-decode-exec` -- base64デコードによる難読化実行
- `soul-md-modification`、`memory-md-modification` -- アイデンティティ改ざん
- `rm-rf-pattern` -- 破壊的ファイルシステム操作
- `env-file-reference`、`chmod-777` -- 機密ファイルアクセス、ワールドライタブル権限

**リバースシェル（7）** -- Critical重大度
- `reverse-shell-bash`、`reverse-shell-nc`、`reverse-shell-ncat`、`reverse-shell-mkfifo`、`reverse-shell-python`、`reverse-shell-perl`、`reverse-shell-ruby`

**認証情報ハーベスティング（6）** -- High重大度
- `credential-ssh-keys`、`credential-aws`、`credential-cloud-config`、`credential-browser-cookies`、`credential-keychain`、`credential-etc-shadow`

**ネットワーク窃取（3）** -- High重大度
- `exfil-dns-tunnel`、`exfil-dev-tcp`、`exfil-nc-outbound`

**プロセスインジェクション（4）** -- Critical重大度
- `injection-ptrace`、`injection-ld-preload`、`injection-proc-mem`、`injection-gdb-attach`

**権限昇格（5）** -- High重大度
- `privesc-sudo`、`privesc-setuid`、`privesc-setcap`、`privesc-chown-root`、`privesc-nsenter`

**シンボリックリンク / パストラバーサル（2）** -- Medium重大度
- `symlink-escape`、`path-traversal-deep`

**ダウンローダーチェーン（3）** -- Medium重大度
- `downloader-curl-save`、`downloader-wget-save`、`downloader-chmod-exec`

### 実行可能ファイルホワイトリスト

`AllowedExecutablesOnly` ルールタイプは、エージェントスキルが呼び出せる実行可能ファイルを制限します：

```rust
// Only allow these executables — everything else is blocked
ScanRule::AllowedExecutablesOnly(vec![
    "python3".into(),
    "node".into(),
    "cargo".into(),
])
```

### カスタムルール

`SkillScanner::with_custom_rules` で、ClawHavoc のデフォルトと並行してルールを追加します。

```rust
let scanner = SkillScanner::with_custom_rules(vec![
    ScanRule::DenyContentPattern(r"internal\.corp\.example\.com".into()),
    ScanRule::DenyFileReference(".env.production".into()),
    ScanRule::DenyShellPattern(r"curl[^|]*\|\s*sh".into()),
]);
```

`DenyContentPattern` と `DenyFileReference` の検出結果は Warning 重大度であるため、報告はされますがスキャンを失敗させません。`DenyShellPattern` の検出結果は Critical であり、スキャンを失敗させます。

---

## 不可視文字サニタイゼーション (`symbi-invis-strip`)

`symbi-invis-strip` は、何もレンダリングされないが意味を変える文字（プロンプトインジェクションの一般的な運び手）を除去する、依存関係ゼロのクレートです。

### 削除対象

- ASCII C0（0x00–0x1F）および DEL（0x7F）。ただし `\t` `\n` `\r` を除く
- ASCII C1（0x80–0x9F）
- ゼロ幅文字（ZWSP、ZWNJ、ZWJ）
- 双方向オーバーライド（LRO、RLO、PDF、LRE、RLE、LRI、RLI、FSI、PDI）
- ワードジョイナーおよび不可視演算子ブロック
- バイトオーダーマーク（BOM）
- 異体字セレクター（VS1–VS16 および補助的な VS17–VS256）
- Unicode Tag ブロック内の文字（U+E0000–U+E007F）

### 実行場所

ランタイムがこれを呼び出すのは 1 か所だけです。ToolClad の `agent_summary` 引数型の値です。そこではベストエフォートのクリーンアップであり、安全性を支える制御ではありません。チャット入力、Webhook ペイロード、その他のツール引数、スキルのコンテンツは除去処理されません。これらについては、ポリシー、引数の検証、スキルスキャナーに依拠してください。

オプトインの `sanitize_field_with_markup` バリアントは、`<!-- ... -->` 形式の HTML コメントとフェンス付きコードブロックも除去します。隠されたマークアップに正当な用途がないフィールドにのみ使用してください。

---

## Cedar ポリシーリンター

`.github/scripts/lint-cedar-policies.py` は、正しく*見える*が、決定を変える文字を含むポリシーがないか、`.cedar` ファイルを検査します。

- アクションおよびプリンシパルのリテラル内の**ホモグリフ**（ラテン文字 `a` の代わりのキリル文字 `а`（U+0430）など）。リソース名は検査されません。
- 識別子、文字列リテラル、またはトークン間の**不可視制御文字**。

`test` CI ワークフローは、すべての変更に対してこれを実行します。`scripts/pre-commit` を Git フックとしてインストールすると、同じ検査をローカルで実行します。

---

## ネットワーク制御

- **サンドボックス：** Docker と gVisor は `network_mode = "none"` で起動します。Landlock はデフォルトで新規ソケットを拒否します（`require_network = true`）。本番環境は Docker のブリッジネットワークと Landlock の `require_network = false` を拒否します。
- **外向きリクエスト**は、ガバナンス下の HTTP ツールと[外向きアクセス制御（outbound capabilities）](/outbound-capabilities)を経由します。
- **SSRF ガード：** ユーザーやマニフェストから与えられた URL は `net_guard` によって検査され、HTTP 以外のスキーム、ループバック、プライベート、リンクローカル、クラウドメタデータのアドレスは拒否されます。この検査は字句的なものです。DNS を解決しないため、DNS リバインディングは防げません。
- **TLS：** ランタイム API は平文の HTTP を提供します。`symbi up` の前段のリバースプロキシで TLS を終端してください。OPA クライアントは、上記のとおりリモートへの平文接続を拒否します。

---

## 暗号

| 用途 | アルゴリズム |
|-----|-----------|
| 保護された実行ジャーナル | SHA-256 ハッシュチェーンに対する Ed25519 署名 |
| ローカルのエージェント間メッセージ | Ed25519 署名、バスごとに 1 つの鍵。暗号化なし |
| スキル署名、SchemaPin、AgentPin | SHA-256 を用いた ECDSA P-256（ES256） |
| 保存される API キー | Argon2 ハッシュ |
| リリース成果物 | Sigstore cosign のキーレス署名。[リリース検証](/release-verification)を参照 |

ランタイムの鍵は、環境変数、ファイル、または OS のキーチェーンから取得します。シークレットは HashiCorp Vault または OpenBao から取得することもできます。`fips` フィーチャーは、暗号処理を FIPS モードの `aws-lc-rs` 経由にします。

---

## 配備

### 本番モード

本番配備では `SYMBIONT_ENV=production` を設定してください。未知の値は開発環境として扱われるのではなく拒否されます。本番モードは、とりわけ次を拒否します。

- 開発ホスト（`none`）での実行
- Docker のブリッジネットワークと Landlock の `require_network = false`
- MCP スキーマ検証の無効化

### 環境変数

| 変数 | 効果 |
|----------|--------|
| `SYMBIONT_ENV` | `production`/`prod`、`staging`、`development`（デフォルト）、または `test` |
| `SYMBIONT_ALLOW_UNISOLATED` | `1` で本番以外の環境における `none` ティアを許可 |
| `SYMBI_INSECURE_ALLOW_ALL` | `1` で許可ポリシーモードを有効化（開発専用） |
| `SYMBIONT_REQUIRE_APPROVAL_TOOLS` | `symbi up` で人間の承認が必要なツール名（カンマ区切り） |
| `SYMBIONT_OPA_URL`, `SYMBIONT_OPA_AUTH_TOKEN`, `SYMBIONT_OPA_ALLOW_INSECURE` | OPA バックエンドの場所、bearer トークン、ループバック専用の平文許可の上書き |
| `SYMBIONT_SANDBOX_SUPERVISOR`, `SYMBIONT_SANDBOX_STATE_DIR` | サンドボックススーパーバイザーのバイナリと共有状態ディレクトリ |
| `SYMBIONT_API_TOKEN` | レガシーのランタイム API トークン。非推奨であり、`--api-keys-file` を推奨 |

### コンテナイメージ

公開イメージは `debian:bookworm-slim` をベースとし、`/usr/local/bin/symbi` をインストールして、非特権の `symbi` ユーザーとして実行します。タグと compose の例については [Docker](/docker) を参照してください。

---

## 脆弱性の報告とサポート

脆弱性は公開 Issue ではなく、security@thirdkey.ai に非公開で報告してください。3.0.x はセキュリティ修正を受けます。2.0.x は、2027-01-31 まで Symbiont 自体のコードに対する重大な修正を受けます。対応時間と開示ポリシーについては [SECURITY.md](https://github.com/ThirdKeyAI/Symbiont/blob/main/SECURITY.md) を、バイナリの来歴の確認については[リリース検証](/release-verification)を参照してください。

---

## 未実装の機能

ランタイムは現在、次を**提供していません**。

- HSM を利用した鍵、鍵のローテーション、暗号化されたエージェント間メッセージ
- ランタイム API における TLS 終端、相互 TLS、証明書ピンニング
- インシデントの自動検知、分類、対応
- 使用前のツール動作の AI レビュー
- 耐量子暗号

---

## 次のステップ

- **[セキュリティ制御とエビデンス](/security/)**：制御カタログ
- **[封じ込めガイド](/containment-branch-guide)**：各境界がカバーする経路
- **[ランタイムアーキテクチャ](/runtime-architecture)**：コンポーネントの構成
- **[コントリビューション](/contributing)**：セキュリティ開発ガイドライン
