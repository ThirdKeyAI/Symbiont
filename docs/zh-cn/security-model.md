# 安全模型

Symbiont 如何收容智能体的动作、决定哪些动作可以运行，并记录实际发生的情况。

## 其他语言



---

## 概述

本页介绍 3.0 运行时实现的各项控制。[安全控制目录](/security/)将每项控制映射到其代码和测试，并区分实现状态与已保存的验证证据。[收容指南](/containment-branch-guide)列出了哪些入口点使用每一种边界，以及每个部署必须提供什么。此处描述的控制仅适用于这些页面列出的路径。

### 信任假设

运行时和主机的管理员是受信任的。下述控制约束的是智能体、模型输出、工具以及它们读取的内容。它们无法防范能够更改运行时二进制文件、其配置或主机的人员。

### 原则

- **失败关闭：** 缺少策略、验证器、审批界面或审计存储时，会拒绝动作，而不是放行。
- **最小权限：** 沙箱启动时没有网络访问和主机挂载，每个工具只能获得其本次调用被授予的文件和凭据。
- **精确授权：** 策略和审批决策绑定到将要运行的预备调用，而不是工具名称或对它的描述。
- **以证据代替声明：** 覆盖范围内的运行会写入签名的哈希链日志，可在事后校验。

---

## 沙箱

命令、解析器、MCP stdio 服务器和托管 CLI 工作进程在由配置选定的沙箱中运行。可在 DSL 中使用 `with sandbox = "..." { }` 按智能体选择沙箱，或在 `symbiont.toml` 中通过 `[sandbox] tier = "..."` 设置项目默认值。运行时不会通过风险评估来选择层级。

| 层级 | 配置名称 | 边界 | 说明 |
|------|----------|------|------|
| 开发主机 | `none` (`tier0`) | 无 | 需要 `SYMBIONT_ALLOW_UNISOLATED=1`；生产环境中拒绝使用 |
| Landlock | `landlock` | 对原生进程的内核访问控制 | 仅限 Linux；无需守护进程 |
| 第 1 层 | `docker` (`tier1`) | 容器 | 默认 |
| 第 2 层 | `gvisor` (`tier2`) | 运行在 gVisor 用户空间内核上的容器 | 需要 `runsc` |
| 第 3 层 | `firecracker` (`tier3`) | KVM microVM | 需要内核和 rootfs 映像 |
| 托管 | `e2b` | 本主机上无 | 不可用；见下文 |

所有主机端层级都随开源运行时一同发布。某台主机能运行哪些层级取决于其操作系统；请参阅[平台支持](/getting-started#platform-support)。

> 强隔离是基线，而非增值销售项。这些层级保留在开源运行时中，以便社区能够阅读、审计并复现自己所依赖的边界。来宾证明是最清晰的例子：针对无法阅读的源码计算的指纹并不能证明任何事情，因此来宾服务正是因为它是一项安全控制才必须开源。

### 受保护的项目路径

每个层级都会拒绝任何会暴露项目自身配置或审计存储的挂载或根目录：`symbiont.toml`、`toolclad.toml`、`mcp-config.toml`、`scope`、`agents`、`tools`、`policies`、`.symbiont` 和 `.git`。该检查针对规范化路径进行双向比对，因此挂载受保护路径的父目录同样会被拒绝。

### 开发主机（`none`）

`tier = "none"` 将命令作为普通主机进程运行。它提供进程生命周期控制，但不提供收容。它需要 `SYMBIONT_ALLOW_UNISOLATED=1`，并且只要 `SYMBIONT_ENV=production` 就会被拒绝，即使设置了该变量也是如此。

<a id="landlock-daemon-free"></a>

### Landlock（原生工作进程）

它的名称是 `landlock`，而不是编号层级。这个可选的 Linux 后端使用原生进程和一个由外部管理的委派监督进程。它不需要容器镜像，也不需要容器守护进程。Docker 仍是默认选项。参见[服务配置与迁移](/landlock-supervision)。

**配置：** 按智能体指定 `with sandbox = "landlock"`，或在 `symbiont.toml` 中设置 `[sandbox] tier = "landlock"`。通过 HTTP 注册的智能体和计划智能体必须明确选择它；其现有默认值仍为 Docker/Tier1。只读和可写的上限来自 `[sandbox.roots]`，与其他后端共用。`[sandbox.landlock]` 包含 `abi_floor`、`require_network`、内存、CPU、PID、生命周期和输出限制，以及它的 `supervisor` 配置。默认且最低支持的 ABI 现在是 6，即使旧配置设置了更低的下限也是如此。配置更高的下限仍然有效。要求原生的小端 x86_64 或 aarch64，并且 seccomp 过滤可用。

**使用场景：**
- 为每个智能体运行一个容器守护进程并不现实的工作站或桌面环境
- 在不准备镜像的情况下限制本地进程可触及的文件系统、套接字和对外发送的信号

**安全特性：**
- 由内核强制执行的文件系统限制，只允许访问已声明的根目录
- Landlock ABI-6 的 scope 机制可阻止向工作进程所属域之外的进程发送信号和连接抽象 Unix 套接字。域内的信号仍可使用。
- 在默认的 `require_network = true` 下，seccomp 会拒绝新建套接字，涵盖 TCP、UDP 和路径名 Unix 套接字。私有的 Unix **流**套接字对仍可使用。数据报套接字对会被拒绝，因为它们可以向无关的路径名套接字发送数据。`io_uring` 操作和替代的系统调用 ABI 也会被拒绝，以免绕过这项限制。
- `require_network = false` 显式允许新建 IPv4/IPv6 套接字。它不会允许主机 Unix 套接字、其他套接字族、数据报套接字对或 `io_uring`。该选项授予的是 IP 网络访问（包括回环），它不是一份出站允许列表。
- 对系统可执行文件和库目录授予基础的读/执行权限，任何动态链接的程序启动前都需要它。它不包含任何可写路径，不包含家目录下的任何内容，也不包含对 `/etc` 的宽泛授权。
- Ruleset 要求完整强制执行。该 crate 的默认行为是尽力而为，会静默忽略内核不支持的部分；这里不使用该默认值。
- 规则和系统调用过滤器在父进程中针对已打开的文件系统对象构建。在准备完成之后替换某个根目录无法改变其授权指向。子进程使用原始系统调用安装这些限制，并把 stderr 以上的描述符标记为 close-on-exec。已声明的根目录缺失会导致准备失败；可选的系统路径缺失时可以省略。安装失败会中止启动。
- 额外继承的文件、套接字和 ring 描述符会在 exec 时关闭。stdin、stdout 和 stderr 仍然是显式的能力：SDK 调用方必须只提供预期的通道。随产品发布的 MCP 路径使用管道。这并不会撤销运维方有意通过 stdio 传入、或通过可读根目录授予的能力。

**迁移。** ABI 为 4 或 5 的主机现在会失败关闭；调低 `abi_floor` 无法恢复更弱的边界。需要 Unix 服务、数据报套接字对、`io_uring` 或兼容性可执行文件的工作负载，必须改用合适的受监督后端。审计描述符包含边界版本 5、共享准入与 cgroup 监督、生效的 ABI 要求、信号/套接字 scope、套接字策略、ring 拒绝策略和继承描述符策略。

**当前覆盖范围。** 通过 HTTP 注册的智能体和计划智能体、MCP stdio、受治理的一次性命令、Git 快照、已声明文件的暂存，以及托管 CLI 工作进程使用该后端。交互式 PTY 仍不受支持。在不受支持的路径上选择 Landlock 会失败，而不会切换到不受限制的执行。

**授权生命周期。** 域一经应用便无法放宽。SDK 的 CLI 子进程在启动时一次性获得其域，其中包含对其工作目录的写权限。直接根目录在该生命周期内授权所配置的目录层级；它们不会对文件内容做快照，也不会把写入限制为仅发布新文件。未声明文件的 MCP 发现和调用会清除已配置的主机根目录。受治理的 MCP 和底层 SDK CLI 工作进程会持有持久的共享 CPU/内存/工作进程预留，直到 cgroup 被移除。委派的 cgroup 强制执行资源限制，并且即使子进程离开进程组也能将其停止。独立的服务管理器负责处理监督进程故障和 watchdog 到期。原始的 `PreparedDomain` 原语只应用内核访问控制，不会获取租约。

**失败关闭。** 所需的 Landlock ABI 和原生架构会在授权之前进行检查。Ruleset 构建或安装失败（包括 seccomp 过滤不可用）会在工作进程可执行文件启动之前中止启动。不存在部分应用，也不会回退到不受限制的主机执行。

**准入语义。** `SecurityTier` 采用偏序。Landlock 满足明确的 Landlock 要求或无隔离最低要求，但它与托管执行及编号的 Docker/gVisor/Firecracker 阶梯不可比较。这可防止原生工作进程静默满足容器或虚拟机要求。

**验证。** `crates/runtime/tests/landlock_sandbox.rs` 会运行真实的受限子进程，覆盖被替换的读/写根目录以及通过原始对象进行的合法访问、套接字和信号限制、继承描述符、私有流 IPC、显式 IP 访问以及替代系统调用 ABI 的拒绝。`scripts/test-landlock-boundary.py --binary /path/to/symbi
--report /path/to/report.json` 会用本地合成夹具，覆盖随产品发布的签名 MCP 派发、有效输出、文件系统/TCP/UDP/Unix 套接字和信号拒绝、必需审计，以及对不受支持内核的拒绝。受保护的观察者会独立检查是否有消息和信号被送达。这些检查并不能证明具备自适应的抗逃逸能力。另有 `scripts/test-landlock-supervision.py` 用于验证真实的 cgroup 生命周期故障。参见[内核的 Landlock 契约](https://docs.kernel.org/userspace-api/landlock.html)。

### 第 1 层：Docker

在 `symbiont.toml` 的 `[sandbox.docker]` 下配置。默认值为：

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

运行时始终应用以下措施：

- 丢弃所有 Linux capabilities，不添加任何一项，并启用 `no-new-privileges`
- 使用非 root 的数字用户；root 和非数字用户会被拒绝
- 限制进程数、打开文件数、core dump 和文件大小
- 私有的 IPC 和 cgroup 命名空间
- 每次执行后移除容器

`network_mode` 只接受 `none` 或 `bridge`。主机命名空间和共享命名空间会被拒绝，`bridge` 在生产环境中也会被拒绝。需要发起出站请求的智能体应改用受治理的 HTTP 工具；参见[出站能力](/outbound-capabilities)。`extra_flags` 只接受 `--label=value`。完整契约参见 [Docker 收容](/docker-containment)。

### 第 2 层：gVisor

gVisor 在 `runsc` OCI 运行时下运行 Docker 层级，该运行时在用户空间内核中拦截容器的系统调用。主机内核的攻击面随之缩小；上述 Docker 加固措施仍然适用。

```toml
[sandbox.gvisor]
runtime_name = "runsc"   # registered Docker runtime name
runsc_binary = "runsc"   # binary used for the preflight check

[sandbox.gvisor.docker]
# The same keys as [sandbox.docker]
```

**前置条件：** 安装 [`runsc`](https://gvisor.dev/docs/user_guide/install/) 并在 `/etc/docker/daemon.json` 中将其注册为 Docker 运行时。`symbi doctor` 会报告 `runsc` 是否可用。

### 第 3 层：Firecracker

**使用场景：**
- 最高隔离级别工作负载（不受信任代码、多租户、受监管数据）
- 当系统调用过滤粒度（gVisor）不够，且需要真正的内核边界时
- 通过逐次执行的 VM 生命周期获得更强的爆炸半径控制

**安全功能：**
- 通过 KVM 实现硬件虚拟化
- 每次执行使用一个由运维方提供的内核 + rootfs 的 microVM
- 只读的根文件系统；可写的 rootfs 会被拒绝
- 与主机不共享任何内核表面
- **来宾证明：** 握手会校验协议版本以及来宾服务源码的指纹，并在发送任何命令之前拒绝过期或不匹配的镜像
- **独立的 VMM 所有权：** 推理循环之外的监督进程拥有 VM 生命周期，因此 VM 无法比其监督进程存活更久；孤立的 VM 会针对经过验证的进程标识（而非可复用的 PID）进行回收
- **非特权来宾工作负载：** 命令以非 root 的来宾用户身份运行，并施加 `no_new_privs` 以及明确的进程数和文件描述符上限

**配置：** `symbiont.toml` 中的 `[sandbox.firecracker]`：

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

**前置条件：** 运维方必须提供 (a) 一个与 Firecracker 兼容的内核映像，以及 (b) 一个带有与之匹配的、已编译来宾服务的根文件系统映像。**详见 [`docs/firecracker-setup.md`](/firecracker-setup)，其中提供了分步快速指南、VM 内 init 契约以及加固清单。** `symbi doctor` 会报告 `firecracker` 二进制是否可用。

在准备好两个工件后，可以通过以下命令脚手架一个第 3 层项目：

```bash
symbi init --profile assistant --sandbox tier3 \
  --firecracker-kernel /var/lib/firecracker/vmlinux \
  --firecracker-rootfs /var/lib/firecracker/rootfs.ext4
```

`symbi init` 会在写入 `symbiont.toml` 之前先校验两个文件是否存在，因此配置错误会在脚手架阶段就暴露出来，而不会等到第一次运行智能体时才发现。

### 托管执行：E2B

DSL 和配置接受 `e2b`，但受治理的执行会以 "hosted command transport is unavailable" 拒绝它。不会回退到主机。在准入顺序中，托管执行既不满足主机隔离要求，也不满足 Landlock 要求（`SecurityTier::satisfies`）。

---

## 策略执行

推理循环提议的每个动作在运行之前都要通过策略门控。内联 DSL 策略、Cedar 策略以及任何所需的人工审批必须全部允许，效果才会发生。

### 失败关闭默认值

推理循环默认**失败关闭**。在未配置策略后端时，`DefaultPolicyGate::new()` 会拒绝每个 `ToolCall` 和 `Delegate` 动作，原因为 `"No policy gate configured (DefaultPolicyGate::new is
fail-closed; wire OpaPolicyGateBridge or pass --insecure-allow-all)"`。`Respond` 动作仍被允许，以便智能体依然可以用文本作答。

仅用于本地开发时，宽松模式允许所有动作：

- `symbi up --insecure-allow-all`，或
- 对 `symbi up` 和 `symbi run` 设置 `SYMBI_INSECURE_ALLOW_ALL=1`。

在此模式下，运行时会在启动时打印警告横幅，并记录每一个被评估的动作。[受治理的改进](/governed-improvements)运行会拒绝该模式。

<a id="cedar-policy-engine"></a>

### Cedar 策略

[Cedar](https://www.cedarpolicy.com/) 是默认的策略后端，并包含在每一个已发布的二进制文件中。`symbi up` 和 `symbi run` 会在启动时将 `policies/*.cedar` 加载到默认拒绝的 `CedarPolicyGate` 中。当不存在任何策略文件时，它们会回退到上述失败关闭默认值。

请求使用以下名称：

| 元素 | 形式 |
|------|------|
| Principal | `Agent::"<agent-id>"`（智能体的 UUID） |
| 文本响应 | `Action::"respond"` |
| 工具调用 | `Action::"tool_call::<tool-name>"` |
| 委派 | `Action::"delegate::<target-agent>"` |

例如，要阻止所有智能体向 `billing` 委派：

```cedar
forbid(
    principal,
    action == Action::"delegate::billing",
    resource
);
```

使用 `symbi policy evaluate` 可以在不运行智能体的情况下测试决策，它读取一个工具调用事件，并针对某个策略目录报告允许或拒绝。库用户可以通过 `--no-default-features` 从 `symbi-runtime` 中去掉 Cedar；`symbi` 二进制始终包含它。

SDK 用户可以直接接入 `CedarPolicyGate`：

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

### 按界面划分的策略作用域

各入口点的威胁模型并不相同：`symbi run` 与 HTTP 输入服务器会派发真实的工具调用，`symbi shell` 拥有自己的文件编辑工具，而 `symbi up` 的聊天协调器根本不运行任何工具。因此策略采用分层加载：

- `policies/*.cedar`：**共享**，由每个界面的门控加载。
- `policies/<surface>/*.cedar`：**仅**由其命名的界面加载。

界面名称为 `run`、`coordinator`、`http-input`、`managed-cli`、`eval`、`shell`、`scheduler` 和 `mcp-server`。`symbi up` 按界面各构建一个门控，因此为无人值守 Webhook 智能体授予的权限不会波及操作员聊天路径。它们共享同一个升级队列，因此被保留的动作会送达相同的审批人。

请将扁平目录保留给处处适用的规则，并把任何与工具相关的内容放到其所属界面之下。Mode B 读取的是 `policies/managed-cli/`，而非 `policies/run/`：放错目录的策略不会在任何地方加载，看起来却和根本没有策略一样。当门控回退到失败关闭时，日志会指明它搜索过的两个目录。

### 内联效果策略

智能体定义可以携带 `policy` 块，独立于 Cedar 对效果进行限制。运行时强制执行一个固定子集：选择器为字面字符串、字符串数组或布尔值的 `allow` 和 `deny` 规则。不受支持的规则（包括 `require:` 和 `audit:`）会使调用在任何提供商调用之前失败。

```symbi
policy shared {
    deny: ["shell", "delegate::untrusted"]
}
```

受支持的规则以及强制执行它们的入口点参见[内联效果策略](/inline-policies)。

### OPA 后端传输

在配合 `SYMBIONT_OPA_URL` 使用 `OpaPolicyGateBridge` 时，客户端**拒绝向非环回主机发送明文 HTTP**，并失败关闭（拒绝），因为否则路径上的攻击者可能伪造 `allow` 决策。仅在环回（本地 OPA sidecar）或设置了 `SYMBIONT_OPA_ALLOW_INSECURE=1`（仅限本地测试）时才允许明文。设置 `SYMBIONT_OPA_AUTH_TOKEN` 可在每次授权查询中发送 bearer 令牌。任何远程 OPA 端点都应使用 `https://`。

### 智能体间通信

`CommunicationPolicyGate` 会在每次 `ask`、`delegate`、`send_to`、`parallel` 和 `race` 调用运行之前对其进行评估。

- **条件：** `SenderIs(agent)`、`RecipientIs(agent)`、`Always`，以及组合 `All`/`Any`
- **效果：** `Allow` 或 `Deny { reason }`
- **优先级：** 规则按优先级从高到低评估；首个匹配生效
- **默认：** 拒绝。只有开发 REPL 服务器选择使用宽松门控。

拒绝结果会作为错误返回给调用方智能体，供其进行推理。

本地总线上的消息使用 Ed25519 签名，每个总线实例使用一个密钥。它们**未加密**：载荷在进程内以明文传递。远程总线消息携带 AgentPin JWT 以标识发送方智能体。

---

## 人工审批

有些调用必须在有人批准该确切调用之后才能运行。当某个调用的 ToolClad 清单要求人工审批，或其工具名称列在 `SYMBIONT_REQUIRE_APPROVAL_TOOLS`（逗号分隔，由 `symbi up` 读取）中时，该调用需要审批。

1. 门控将调用保留在共享升级队列中，并设定一个截止时间。
2. 审批界面显示完整请求。已过期的请求无法被批准，也不允许产生任何效果。
3. 批准会签发一张精确的一次性回执，绑定到预备调用、principal、会话和受信任上下文。策略评估、回执检查以及所需的效果前审计记录仍会在派发之前执行。

审批界面包括：

- `symbi run --approval-terminal [--approval-timeout SECONDS]`，它从控制终端读取答复，绝不从管道或工作进程的 stdin 读取
- `symbi-shell` 中的 Gate 面板（Ctrl+G）
- 运行时经过身份验证的审批 API

若没有任何审批界面，需要审批的调用会失败关闭。审计记录将审批人记为本地运行时操作员的操作系统账户；它不会核实具体个人。参见[审批生命周期](/approval-lifecycle)和[预备调用](/prepared-calls)。

独立的 `symbi-approval-relay` crate 是一个单独的库，它让终端提示与 Slack 竞速，并接受先到达的答复。它会对参数做脱敏处理，并保留一份普通日志。运行时不使用它，它也不增加任何第二通道校验。

---

## 审计

### 受保护的运行日志

普通和托管的 `symbi run`、HTTP 推理请求、计划中的 ORGA 运行、MCP `invoke_agent` 路由、协调器聊天以及聊天平台响应都会在 `.symbiont/governed/` 下写入受保护日志。每条记录都使用 Ed25519 签名、持久追加并构成哈希链，与调用绑定的记录带有其运行 ID。CLI 会在推理之前打印运行 ID、日志路径和公钥。如果日志无法打开或必需的记录无法写入，运行会在产生进一步效果之前停止。

事后可使用你保存的公钥和运行 ID 校验某次运行：

```bash
symbi audit inspect .symbiont/governed/<journal> --public-key <HEX> --run-id <UUID>
```

它会报告不完整或未知的结果，而不会重放任何工作。受保护日志目前要求 Unix。格式、密钥保管和覆盖范围限制参见[运行审计](/run-audit)。

SDK 的 `ReasoningLoopRunner::builder()` 要求显式提供日志。`BufferedJournal` 仅用于测试和显示，不提供任何持久性。

### 其他签名记录

- critic 审计链（`reasoning/critic_audit.rs`）是一个签名的哈希链库类型，随产品发布的入口点并不使用它。
- 会话记录经过签名并构成哈希链，但需要默认关闭的 `session` 特性。

---

## 运行时 API 身份验证

`symbi up --api-keys-file PATH` 使用密钥存储保护 `/api/v1/*`。使用 `symbi api-key create KEY_ID --file PATH` 创建密钥。该命令只打印一次密钥，并且只有其 Argon2 哈希会写入该文件，即一个以 `0600` 模式保存的 JSON 存储。旧版的单一 `SYMBIONT_API_TOKEN` 仍然可用，但已弃用并会记录一条警告。

---

## 工具安全

Symbiont 为工具安全提供两个互补的层次：

- **SchemaPin**：对 MCP 工具模式进行密码学验证（身份与完整性）
- **[ToolClad](/toolclad)**：声明式工具契约，包含参数校验、作用域强制执行、注入防护和 Cedar 策略生成

ToolClad 管控工具*如何*执行（输入校验、作用域边界、证据采集）。SchemaPin 管控*是否*信任工具的身份（签名验证、密钥固定）。

### SchemaPin 验证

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

MCP 模式验证**默认强制执行**（`enforce_mcp_verification = true`），包括 SDK 的 `call_tool`。密钥缺失或模式未签名会阻止调用。服务器条目可以通过 `public_key_pem` 预置其密钥；否则密钥会在首次使用时固定到本地密钥存储中（TOFU）。本地开发可以通过 `ToolCladExecutor::with_mcp_verification(false)` 选择关闭；生产环境会拒绝该选项。参见 [MCP 工具](/mcp-tools#verification-and-local-development)。

该验证纯粹是密码学层面的。它不审查工具的行为。

另外，`symbi schemapin pin` 和 `symbi schemapin verify` 会固定并检查 `.mcp.json` 中每个 MCP 服务器条目的哈希，供会话启动钩子使用。

### 受治理的 Blob 代理

[Blob](/mcp-tools#blob-task-handoffs) 集成仅通过运行时自有的、到本地守护进程的连接暴露 Blob 的五个存储工具。运行时在 Cedar 授权之前固定端点和限定范围的令牌，并验证 Blob 的 SchemaPin 签名；该验证无法禁用。任何守护进程凭据、locker 挂载或主机进程都不会到达沙箱工作进程。存储的内容仍属于不受信任的输入。

### 出站 HTTP

受治理的 HTTP 工具只能通过运维方所有的[出站能力](/outbound-capabilities)访问网络，这些能力将每个工具绑定到命名的操作、目标地址、凭据来源和生命周期。

---

## ClawHavoc 技能扫描器

ClawHavoc 扫描器为智能体技能提供内容级防御。可识别的文本文件在加载前接受扫描。Critical 或 High 级别的发现会使扫描失败。发现/读取失败、链接、特殊文件以及超出限制同样会使扫描失败；部分完成的扫描绝不会被报告为干净。

内容扫描默认启用，并可通过 `SkillsConfig::scan_enabled` 选择关闭。库调用方必须强制执行 `LoadedSkill` 中的扫描和签名状态。验证适用于所捕获的捆绑包；它并不会使之后从原始目录进行的读取或执行变为不可变。

### 受限读取与签名验证

技能加载和扫描会持有目录句柄，并拒绝捆绑包内的链接。加载器扫描的是它所返回的已捕获指令文本，因此在读取之后替换 `SKILL.md` 无法代入未经扫描的指令。符号链接形式的技能根目录会被拒绝；受信任的父路径别名在选择时解析。

签名验证首先创建一个私有快照，限制为 1,000 个文件、20 层目录、每个文件 16 MiB、总计 64 MiB。其中包括二进制资产和签名文件。过大或带链接的捆绑包会在密码学验证之前被拒绝。签名现在使用 `symbi-skill-v2` 信封；旧版仅针对根文件的签名会被拒绝，必须使用 `symbi skills sign DIR --key KEY.pem --domain publisher.example` 重新签名。

`verify_skill_with_discovery(path, discovery, expected_domain)` 要求提供显式受信任的 DNS 权威以及经由该权威获取的发现文档。它检查签名所声称的域名，并从已捕获内容和受信任密钥推导出名称、内容哈希、清单和密钥标识符。签名信封绑定了格式、规范化域名、名称、密钥标识符、签名时间戳以及完整的有序清单。每个清单条目将文件内容与其路径分开哈希，从而避免路径/内容边界的歧义。时间戳是发布者的声明，而非可信的时间证据。缓存的固定密钥用于识别密钥；它们不验证当前内容。没有发现文档的加载器会将已签名内容报告为未验证。`symbi skills verify` 在任何验证或发现失败时以非零状态退出，`symbi skills scan` 在扫描不完整时以非零状态退出。

该信封是一个紧凑的 UTF-8 JSON 数组，按以下顺序排列：格式、域名、名称、密钥标识符、时间戳，以及一个按字典序排序的对象，将可移植的、以斜杠分隔的 UTF-8 路径映射到 `sha256:HEX` 内容摘要。只有根目录下的 `.schemapin.sig` 文件被排除。载荷使用 ECDSA P-256 和 SHA-256 签名；`.schemapin.sig` 保留元数据字段名称，其中 `schemapin_version = "symbi-skill-v2"`，`skill_hash = SHA256(payload)`。使用方必须支持该格式；旧版 SchemaPin 技能验证器无法验证它。工具模式签名和发现文档保留其现有协议。`scripts/resign_skill.sh` 要求使用更新后的可执行文件，并在替换已发布签名之前检查发布者身份。

### 严重性模型

| 级别 | 操作 | 描述 |
|------|------|------|
| **Critical** | 扫描失败 | 主动利用模式（反向 shell、代码注入） |
| **High** | 扫描失败 | 凭据窃取、权限提升、进程注入 |
| **Medium** | 警告 | 可疑但可能合法（下载器、符号链接） |
| **Warning** | 警告 | 低风险指标（环境文件引用、chmod） |
| **Info** | 记录 | 信息性发现 |

### 检测类别（40 条规则）

**原始防御规则（10 条）**
- `pipe-to-shell`、`wget-pipe-to-shell` — 通过管道下载的远程代码执行
- `eval-with-fetch`、`fetch-with-eval` — 通过 eval + 网络的代码注入
- `base64-decode-exec` — 通过 base64 解码的混淆执行
- `soul-md-modification`、`memory-md-modification` — 身份篡改
- `rm-rf-pattern` — 破坏性文件系统操作
- `env-file-reference`、`chmod-777` — 敏感文件访问、全球可写权限

**反向 Shell（7 条）** — Critical 级别
- `reverse-shell-bash`、`reverse-shell-nc`、`reverse-shell-ncat`、`reverse-shell-mkfifo`、`reverse-shell-python`、`reverse-shell-perl`、`reverse-shell-ruby`

**凭据窃取（6 条）** — High 级别
- `credential-ssh-keys`、`credential-aws`、`credential-cloud-config`、`credential-browser-cookies`、`credential-keychain`、`credential-etc-shadow`

**网络外泄（3 条）** — High 级别
- `exfil-dns-tunnel`、`exfil-dev-tcp`、`exfil-nc-outbound`

**进程注入（4 条）** — Critical 级别
- `injection-ptrace`、`injection-ld-preload`、`injection-proc-mem`、`injection-gdb-attach`

**权限提升（5 条）** — High 级别
- `privesc-sudo`、`privesc-setuid`、`privesc-setcap`、`privesc-chown-root`、`privesc-nsenter`

**符号链接/路径遍历（2 条）** — Medium 级别
- `symlink-escape`、`path-traversal-deep`

**下载链（3 条）** — Medium 级别
- `downloader-curl-save`、`downloader-wget-save`、`downloader-chmod-exec`

### 可执行文件白名单

`AllowedExecutablesOnly` 规则类型限制智能体技能可以调用的可执行文件：

```rust
// Only allow these executables — everything else is blocked
ScanRule::AllowedExecutablesOnly(vec![
    "python3".into(),
    "node".into(),
    "cargo".into(),
])
```

### 自定义规则

使用 `SkillScanner::with_custom_rules` 可在 ClawHavoc 默认规则之外添加规则：

```rust
let scanner = SkillScanner::with_custom_rules(vec![
    ScanRule::DenyContentPattern(r"internal\.corp\.example\.com".into()),
    ScanRule::DenyFileReference(".env.production".into()),
    ScanRule::DenyShellPattern(r"curl[^|]*\|\s*sh".into()),
]);
```

`DenyContentPattern` 和 `DenyFileReference` 的发现属于 Warning 级别，因此会被报告，但不会使扫描失败。`DenyShellPattern` 的发现属于 Critical 级别，会使扫描失败。

---

## 不可见字符净化（`symbi-invis-strip`）

`symbi-invis-strip` 是一个零依赖的 crate，用于剥离渲染为空但会改变含义的字符，这类字符是提示注入的常见载体。

### 会移除的内容

- ASCII C0（0x00–0x1F）和 DEL（0x7F），但 `\t` `\n` `\r` 除外
- ASCII C1（0x80–0x9F）
- 零宽字符（ZWSP、ZWNJ、ZWJ）
- 双向覆盖字符（LRO、RLO、PDF、LRE、RLE、LRI、RLI、FSI、PDI）
- 单词连接符和不可见操作符块
- 字节序标记（BOM）
- 变体选择器（VS1–VS16 以及补充 VS17–VS256）
- Unicode Tag 块中的字符（U+E0000–U+E007F）

### 运行位置

运行时只在一个地方调用它：ToolClad `agent_summary` 参数类型的值。它在那里只是尽力而为的清理，而不是承担安全职责的控制。聊天输入、webhook 负载、其他工具参数和技能内容不会被剥离；这些内容请依靠策略、参数校验和技能扫描器。

选择启用的 `sanitize_field_with_markup` 变体还会移除 `<!-- ... -->` HTML 注释和围栏代码块。仅将其用于隐藏标记没有合法用途的字段。

---

## Cedar 策略 Linter

`.github/scripts/lint-cedar-policies.py` 检查 `.cedar` 文件中那些*看起来*正确但包含会改变决策的字符的策略。

- action 和 principal 字面量中的**同形字**，例如用西里尔字母 `а`（U+0430）代替拉丁字母 `a`。资源名称不做检查。
- 标识符内、字符串字面量内或标记之间的**不可见控制字符**。

`test` CI 工作流会在每次变更时运行它。将 `scripts/pre-commit` 安装为 Git 钩子后，它会在本地运行同样的检查。

---

## 网络控制

- **沙箱：** Docker 和 gVisor 以 `network_mode = "none"` 启动；Landlock 默认拒绝新建套接字（`require_network = true`）。生产环境会拒绝 Docker bridge 网络和 Landlock 的 `require_network = false`。
- **出站请求**通过受治理的 HTTP 工具和[出站能力](/outbound-capabilities)进行。
- **SSRF 防护：** 来自用户或清单的 URL 由 `net_guard` 检查，它会拒绝非 HTTP 协议、环回地址、私有地址、链路本地地址和云元数据地址。该检查是词法层面的；它不解析 DNS，因此无法阻止 DNS 重绑定。
- **TLS：** 运行时 API 提供明文 HTTP。请在 `symbi up` 前面的反向代理中终止 TLS。如上所述，OPA 客户端拒绝远程明文连接。

---

## 密码学

| 用途 | 算法 |
|------|------|
| 受保护的运行日志 | 基于 SHA-256 哈希链的 Ed25519 签名 |
| 本地智能体间消息 | Ed25519 签名，每个总线一个密钥；未加密 |
| 技能签名、SchemaPin、AgentPin | ECDSA P-256 配合 SHA-256（ES256） |
| 静态存储的 API 密钥 | Argon2 哈希 |
| 发布工件 | Sigstore cosign 无密钥签名；参见[发布验证](/release-verification) |

运行时密钥来自环境变量、文件或操作系统钥匙串。密钥类机密也可以来自 HashiCorp Vault 或 OpenBao。`fips` 特性将密码学操作路由到 FIPS 模式下的 `aws-lc-rs`。

---

## 部署

### 生产模式

生产部署请设置 `SYMBIONT_ENV=production`。未知值会被拒绝，而不会被当作开发环境处理。生产模式会拒绝的内容包括但不限于：

- 开发主机（`none`）执行
- Docker bridge 网络和 Landlock 的 `require_network = false`
- 禁用 MCP 模式验证

### 环境变量

| 变量 | 作用 |
|------|------|
| `SYMBIONT_ENV` | `production`/`prod`、`staging`、`development`（默认）或 `test` |
| `SYMBIONT_ALLOW_UNISOLATED` | `1` 允许在生产环境之外使用 `none` 层级 |
| `SYMBI_INSECURE_ALLOW_ALL` | `1` 启用宽松策略模式（仅限开发） |
| `SYMBIONT_REQUIRE_APPROVAL_TOOLS` | 在 `symbi up` 中需要人工审批的工具名称，逗号分隔 |
| `SYMBIONT_OPA_URL`, `SYMBIONT_OPA_AUTH_TOKEN`, `SYMBIONT_OPA_ALLOW_INSECURE` | OPA 后端地址、bearer 令牌，以及仅限环回的明文覆盖选项 |
| `SYMBIONT_SANDBOX_SUPERVISOR`, `SYMBIONT_SANDBOX_STATE_DIR` | 沙箱监督进程二进制文件和共享状态目录 |
| `SYMBIONT_API_TOKEN` | 旧版运行时 API 令牌；已弃用，请改用 `--api-keys-file` |

### 容器镜像

发布的镜像基于 `debian:bookworm-slim`，安装 `/usr/local/bin/symbi`，并以非特权用户 `symbi` 运行。标签和 compose 示例参见 [Docker](/docker)。

---

## 漏洞报告与支持

请将漏洞私下报告至 security@thirdkey.ai，不要在公开 issue 中提交。3.0.x 会获得安全修复。2.0.x 在 2027-01-31 之前会获得针对 Symbiont 自身代码的严重问题修复。响应时间和披露政策参见 [SECURITY.md](https://github.com/ThirdKeyAI/Symbiont/blob/main/SECURITY.md)，检查二进制文件的来源参见[发布验证](/release-verification)。

---

## 尚未实现

运行时目前**不**提供：

- 由 HSM 支持的密钥、密钥轮换或加密的智能体间消息
- 运行时 API 中的 TLS 终止、双向 TLS 或证书固定
- 自动化的事件检测、分类或响应
- 使用前对工具行为的 AI 审查
- 后量子密码学

---

## 下一步

- **[安全控制与证据](/security/)**：控制目录
- **[收容指南](/containment-branch-guide)**：每种边界覆盖哪些路径
- **[运行时架构](/runtime-architecture)**：各组件如何协同工作
- **[贡献指南](/contributing)**：安全开发指南
