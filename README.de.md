<img src="logo-hz.png" alt="Symbi">

> **Rust-API-Migration auf 3.0:** Neue Struct-Felder und die partielle Ordnung der Isolations-Backends sind unter [ausgehende Zugriffe](docs/de/outbound-capabilities.md) beschrieben. Prüfen Sie Downloads mit der [Release-Anleitung](docs/de/release-verification.md).

[English](README.md) | [中文简体](README.zh-cn.md) | [Español](README.es.md) | [Português](README.pt.md) | [日本語](README.ja.md) | **Deutsch**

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

**Richtliniengesteuerte Agenten-Laufzeitumgebung fuer den Produktionseinsatz.**
*Derselbe Agent. Sichere Laufzeitumgebung.*

![A Cedar policy denies a live agent's privileged tool call](https://raw.githubusercontent.com/ThirdKeyAI/Symbiont/main/docs/media/cedar-demo.gif)

> **Was Sie hier sehen:** ein echtes Modell (`claude-haiku-4.5`) fordert die Auflistung der Agentenflotte an. Eine Cedar-`forbid`-Regel verweigert den Aufruf bei **jedem erneuten Versuch** -- keine Code-Aenderung, nur policy. [Reproduzieren Sie es mit einem einzigen Befehl ↓](#das-policy-gate-verweigert-ein-tool----ein-befehl-kein-setup) · [▶ Vollstaendiger Walkthrough](https://www.youtube.com/watch?v=RPyKpqKz5ik)

Symbiont ist eine Rust-native Laufzeitumgebung fuer die Ausfuehrung von KI-Agenten und Tools unter expliziter Richtlinien-, Identitaets- und Audit-Kontrolle.

Die meisten Agenten-Frameworks konzentrieren sich auf Orchestrierung. Symbiont konzentriert sich darauf, was passiert, wenn Agenten in realen Umgebungen mit echten Risiken ausgefuehrt werden muessen: nicht vertrauenswuerdige Tools, sensible Daten, Genehmigungsgrenzen, Audit-Anforderungen und wiederholbare Durchsetzung.

---

**Symbiont 2.0:** Lesen Sie vor dem Upgrade die [Migrationsanleitung](docs/migration-2.0.md) und [Release-Verifizierung](docs/de/release-verification.md). Prompt-Caching und gesteuerte Verbesserungen bleiben ausdrücklich optional; bestehende Agenten werden nicht automatisch umgestellt.

## Warum Symbiont

KI-Agenten sind leicht zu demonstrieren und schwer zu vertrauen.

Sobald ein Agent Tools aufrufen, auf Dateien zugreifen, Nachrichten senden oder externe Dienste nutzen kann, braucht man mehr als Prompts und Glue-Code. Man braucht:

* **Richtliniendurchsetzung** fuer das, was ein Agent tun darf -- eingebaute DSL und [Cedar](https://www.cedarpolicy.com/)-Autorisierung
* **Tool-Verifikation**, damit die Ausfuehrung kein blindes Vertrauen ist -- [SchemaPin](https://github.com/ThirdKeyAI/SchemaPin) kryptografische Verifikation von MCP-Tools
* **Tool-Vertraege**, die regeln, wie Tools ausgefuehrt werden -- [ToolClad](https://github.com/ThirdKeyAI/ToolClad) deklarative Argumentvalidierung, Scope-Durchsetzung und Injection-Schutz
* **Agenten-Identitaet**, damit man weiss, wer handelt -- [AgentPin](https://github.com/ThirdKeyAI/AgentPin) domaingebundene ES256-Identitaet
* **Sandboxing** fuer riskante Workloads -- waehlen Sie Docker, gVisor (`runsc`) oder Firecracker-microVM pro Agent
* **Audit-Trails** fuer das, was passiert ist und warum -- kryptografisch manipulationssichere Logs
* **Genehmigungsgates** fuer sensible Aktionen -- menschliche Ueberpruefung vor der Ausfuehrung, wenn die Richtlinie es erfordert

Symbiont ist fuer diese Schicht gebaut.

### Open Agent Trust Stack (OATS) -- Referenzimplementierung

Symbiont ist die **Referenzimplementierung des [Open Agent Trust Stack (OATS)](https://openagenttruststack.org)** -- einer offenen Spezifikation (CC BY 4.0) zur Absicherung der Ausfuehrung von KI-Agenten durch strukturelle Durchsetzung statt nachgelagerter Interception ("define what is permitted and make everything else structurally inexpressible" -- definiere, was erlaubt ist, und mache alles Uebrige strukturell unausdrueckbar). Die OATS-Spezifikation basiert auf den operativen Produktionserfahrungen von Symbiont, und das Design von Symbiont entspricht direkt den OATS-Schichten:

| OATS-Schicht | Symbiont-Zuordnung |
|---|---|
| **Layer 1 -- ORGA Loop** (typestate-erzwungenes Observe-Reason-Gate-Act) | `crates/runtime/src/reasoning/` -- typestate-erzwungene Phasen; das Policy-Gate ist zur Compile-Zeit nicht umgehbar. Siehe [Wanger 2026 / DOI 10.5281/zenodo.19896446](https://doi.org/10.5281/zenodo.19896446). |
| **Layer 2 -- Tool Contracts** | [ToolClad](https://github.com/ThirdKeyAI/ToolClad) deklarative `.clad.toml`-Manifeste + der `agent_summary`-Typestate-Zaun in `crates/runtime/src/toolclad/`. Siehe [Wanger 2026 / DOI 10.5281/zenodo.19957596](https://doi.org/10.5281/zenodo.19957596). |
| **Layer 3 -- Identity** | [SchemaPin](https://github.com/ThirdKeyAI/SchemaPin) fuer MCP-Tools + [AgentPin](https://github.com/ThirdKeyAI/AgentPin) ES256 domaingebundene Agenten-Identitaet. |
| **Layer 4 -- Policy Engine** | Cedar-Policy-Gate (`crates/runtime/src/reasoning/cedar_gate.rs`) + `CommunicationPolicyGate` fuer Inter-Agent-Aufrufe; beide seit v1.14.0 standardmaessig fail-closed. |
| **Layer 5 -- Audit Journal** | Hash-verkettetes, Ed25519-signiertes `BufferedJournal` in der Reasoning-Schleife; verschluesselte Modell-I/O-Logs in `crates/runtime/src/logging.rs`. |

Symbiont entspricht **OATS Extended** (C1-C7 + E1-E8). Der empirische Vergleich von Runtimes mit struktureller Durchsetzung, der der Spezifikation zugrunde liegt, ist [Wanger 2026 / DOI 10.5281/zenodo.20043247](https://doi.org/10.5281/zenodo.20043247).

---

## Schnellstart

### Das Policy-Gate verweigert ein Tool -- ein Befehl, kein Setup

Ein Cedar-`forbid` blockiert ein privilegiertes Tool, waehrend ein sicheres durchgelassen wird. Kopieren Sie dies und fuehren Sie es gegen das veroeffentlichte Image aus (kein Klon, kein Build):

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

Das ist dasselbe Cedar-Gate, das die Laufzeitumgebung in die Live-Reasoning-Schleife einbindet -- genau die Ablehnung, die in der Demo oben gezeigt wird.

### CLI installieren

```bash
# Linux / macOS — neuestes Release nach ~/.symbi/bin installieren
curl -fsSL https://raw.githubusercontent.com/ThirdKeyAI/Symbiont/main/scripts/install.sh | bash
export PATH="$HOME/.symbi/bin:$PATH"
symbi --help
```

Der Repository-Installer prüft die SHA-256-Prüfsumme aus dem HTTPS-Release-Manifest vor dem Entpacken mit `sha256sum` oder `shasum`. Er installiert die neueste Version unter `~/.symbi/bin` und führt keine unabhängige Sigstore-Identitätsprüfung durch. Der Installer installiert nur die Binärdatei: Er ändert Ihr Shell-Profil nicht, legt keine Projektdateien an und erzeugt keine Tokens. Setzen Sie `SYMBI_INSTALL_DIR` für den `bash`-Prozess, um ein anderes Stammverzeichnis zu wählen. Für eine feste Version verwenden Sie einen manuellen Download. [Release 2.0 überprüfen](docs/de/release-verification.md).

Das Sandboxing hängt vom Host ab. Unter macOS laufen Agenten in der Docker-Stufe (`tier1`); Landlock, gVisor, Firecracker und die Datei-Broker-Funktionen benötigen Linux. Unter Windows wird gesteuerte Ausführung nicht unterstützt. Siehe [Plattformunterstützung](docs/de/getting-started.md#platform-support).

### Voraussetzungen

* Docker (empfohlen) oder Rust 1.89+

### Projekt anlegen und ausfuehren (Docker, ~60 Sekunden)

```bash
# 1. Create the project in the current directory.
#    Generates symbiont.toml, agents/, policies/, docker-compose.yml, and
#    a .env with a freshly generated SYMBIONT_MASTER_KEY.
docker run --rm -v $(pwd):/workspace ghcr.io/thirdkeyai/symbi:latest \
  init --profile assistant --no-interact --dir /workspace

# 2. Start the runtime. Reads .env automatically.
docker compose up
```

Das war's -- Runtime-API auf `http://localhost:8080`, HTTP Input auf `http://localhost:8081`.
Verwenden Sie `symbi init --catalog list` (oder das Docker-Aequivalent), um vorgefertigte Agenten zu durchsuchen.

### Weitere Docker-Rezepte

```bash
# Ad-hoc runtime without a project (ephemeral, no master key)
docker run --rm -p 8080:8080 -p 8081:8081 ghcr.io/thirdkeyai/symbi:latest up

# MCP server only
docker run --rm -p 8080:8080 ghcr.io/thirdkeyai/symbi:latest mcp

# Parse an agent definition (`.symbi`; legacy `.dsl` also accepted)
docker run --rm -v $(pwd):/workspace ghcr.io/thirdkeyai/symbi:latest \
  dsl -f /workspace/agent.symbi
```

### Aus Quellcode erstellen

```bash
cargo build --release
./target/release/symbi --help

# Scaffold a project locally, then start the runtime
./target/release/symbi init --profile assistant --no-interact
./target/release/symbi up
```

> Fuer Produktionsdeployments lesen Sie `SECURITY.md` und den [Deployment-Leitfaden](https://docs.symbiont.dev/getting-started), bevor Sie nicht vertrauenswuerdige Tool-Ausfuehrung aktivieren.

---

## Funktionsweise

Symbiont trennt die Absicht des Agenten von der Ausfuehrungsberechtigung:

1. **Agenten schlagen** Aktionen durch die Reasoning-Schleife vor (Observe-Reason-Gate-Act)
2. **Die Laufzeitumgebung evaluiert** jede Aktion gegen Richtlinien-, Identitaets- und Vertrauenspruefungen
3. **Richtlinien entscheiden** -- erlaubte Aktionen werden ausgefuehrt; abgelehnte Aktionen werden blockiert oder zur Genehmigung weitergeleitet
4. **Alles wird protokolliert** -- manipulationssicherer Audit-Trail fuer jede Entscheidung

Modellausgaben werden niemals als Ausfuehrungsberechtigung behandelt. Die Laufzeitumgebung kontrolliert, was tatsaechlich passiert.

### Beispiel: nicht vertrauenswuerdiges Tool durch Richtlinie blockiert

Ein Agent versucht, ein nicht verifiziertes MCP-Tool aufzurufen. Die Laufzeitumgebung:

1. Prueft den SchemaPin-Verifikationsstatus -- Tool-Signatur fehlt oder ist ungueltig
2. Evaluiert die Cedar-Richtlinie -- `forbid(action == Action::"tool_call") when { !resource.verified }`
3. Blockiert die Ausfuehrung und protokolliert die Ablehnung mit vollstaendigem Kontext
4. Leitet optional an einen Operator zur manuellen Genehmigung weiter

Keine Code-Aenderung erforderlich. Die Richtlinie steuert die Ausfuehrung.

---

## DSL-Beispiel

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

Den vollstaendigen DSL-Leitfaden mit `metadata`-, `schedule`-, `webhook`- und `channel`-Bloecken finden Sie im [DSL-Leitfaden](https://docs.symbiont.dev/dsl-guide).

> **Dateiendung:** Symbiont-Agentendefinitionen verwenden `.symbi` als ihre kanonische Endung (z. B. `agents/assistant.symbi`). Die alte Endung `.dsl` wird zur Abwaertskompatibilitaet weiterhin unbegrenzt geparst, aber neue Projekte, die mit `symbi init` angelegt werden, sowie alle Beispiele in diesem Repository verwenden `.symbi`.

---

## Kernfaehigkeiten

| Faehigkeit | Beschreibung |
|-----------|-------------|
| **Policy Engine** | Feingranulare [Cedar](https://www.cedarpolicy.com/)-Autorisierung fuer Agenten-Aktionen, Tool-Aufrufe und Ressourcenzugriff |
| **Tool-Verifikation** | [SchemaPin](https://github.com/ThirdKeyAI/SchemaPin) kryptografische Verifikation von MCP-Tool-Schemas vor der Ausfuehrung |
| **Tool-Vertraege** | [ToolClad](https://github.com/ThirdKeyAI/ToolClad) deklarative Vertraege mit Argumentvalidierung, Scope-Durchsetzung und Cedar-Policy-Generierung |
| **Agenten-Identitaet** | [AgentPin](https://github.com/ThirdKeyAI/AgentPin) domaingebundene ES256-Identitaet fuer Agenten und geplante Aufgaben |
| **Reasoning-Schleife** | Typestate-erzwungener Observe-Reason-Gate-Act-Zyklus mit Richtlinien-Gates und Circuit-Breakern |
| **Sandboxing** | Docker, gVisor (`runsc`) oder Firecracker-microVM -- pro Agent waehlbar ueber den DSL-Block `with { sandbox = ... }` |
| **Audit-Logging** | Manipulationssichere Logs mit strukturierten Datensaetzen fuer jede Richtlinienentscheidung |
| **Secrets Management** | Vault/OpenBao-Integration, AES-256-GCM-verschluesselter Speicher, pro Agent begrenzt |
| **MCP-Integration** | Native Model Context Protocol-Unterstuetzung mit gesteuertem Tool-Zugriff |

Weitere Faehigkeiten: Bedrohungsscanning fuer Tool-/Skill-Inhalte (40 Regeln, 10 Angriffskategorien), Cron-Scheduling, persistenter Agentenspeicher, hybride RAG-Suche (LanceDB/Qdrant), Webhook-Verifikation, Delivery-Routing, OTLP-Telemetrie, HTTP-Sicherheitshardening und Governance-Plugins fuer [Claude Code](https://github.com/thirdkeyai/symbi-claude-code) und [Gemini CLI](https://github.com/thirdkeyai/symbi-gemini-cli). Details finden Sie in der [vollstaendigen Dokumentation](https://docs.symbiont.dev).

Repraesentative Benchmarks sind im [Benchmark-Harness](crates/runtime/benches/performance_claims.rs) und in den [Schwellenwerttests](crates/runtime/tests/performance_claims.rs) verfuegbar.

---

## Sicherheitsmodell

Symbiont basiert auf einem einfachen Prinzip: **Modellausgaben sollten niemals als Ausfuehrungsberechtigung vertraut werden.**

Aktionen durchlaufen Laufzeitkontrollen:

* **Zero Trust** -- alle Agenten-Eingaben sind standardmaessig nicht vertrauenswuerdig
* **Richtlinienpruefungen** -- Cedar-Autorisierung vor jedem Tool-Aufruf und Ressourcenzugriff
* **Tool-Verifikation** -- SchemaPin kryptografische Verifikation von Tool-Schemas
* **Sandbox-Grenzen** -- waehlen Sie die Isolationsstufe pro Agent: Docker (Standard), gVisor (`runsc`-Syscall-Filter) oder Firecracker (microVM)
* **Operator-Genehmigung** -- menschliche Ueberpruefungsgates fuer sensible Aktionen
* **Secrets-Kontrolle** -- Vault/OpenBao-Backends, verschluesselter lokaler Speicher, Agenten-Namespaces
* **Audit-Logging** -- kryptografisch manipulationssichere Aufzeichnungen jeder Entscheidung

Wenn Sie nicht vertrauenswuerdigen Code oder riskante Tools ausfuehren, verlassen Sie sich nicht auf ein schwaches lokales Ausfuehrungsmodell als einzige Grenze. Siehe [`SECURITY.md`](SECURITY.md) und die [Sicherheitsmodell-Dokumentation](https://docs.symbiont.dev/security-model).

---

## Workspace

| Crate | Beschreibung |
|-------|-------------|
| `symbi` | Einheitliches CLI-Binary |
| `symbi-runtime` | Kern-Agenten-Laufzeitumgebung und Ausfuehrungsengine |
| `symbi-dsl` | DSL-Parser und -Evaluator |
| `symbi-channel-adapter` | Slack/Teams/Mattermost-Adapter |
| `repl-core` / `repl-proto` / `repl-cli` | Interaktive REPL und JSON-RPC-Server |
| `repl-lsp` | Language Server Protocol-Unterstuetzung |
| `symbi-shell` | Interaktive TUI fuer Autorenerstellung, Orchestrierung und Remote-Attach (Beta) |
| `symbi-a2ui` | Admin-Dashboard (Lit/TypeScript, Alpha) |

Governance-Plugins: [`symbi-claude-code`](https://github.com/thirdkeyai/symbi-claude-code) | [`symbi-gemini-cli`](https://github.com/thirdkeyai/symbi-gemini-cli)

---

## Dokumentation

* [Erste Schritte](https://docs.symbiont.dev/getting-started)
* [Sicherheitsmodell](https://docs.symbiont.dev/security-model)
* [Runtime-Architektur](https://docs.symbiont.dev/runtime-architecture)
* [Reasoning-Loop-Leitfaden](https://docs.symbiont.dev/reasoning-loop)
* [DSL-Leitfaden](https://docs.symbiont.dev/dsl-guide)
* [API-Referenz](https://docs.symbiont.dev/api-reference)

Wenn Sie Symbiont fuer den Produktionseinsatz evaluieren, beginnen Sie mit dem Sicherheitsmodell und der Erste-Schritte-Dokumentation.

---

## SDKs

Offizielle Client-SDKs zur Integration der Symbiont-Laufzeitumgebung in Ihre Anwendung:

| Sprache | Paket | Repository |
|---------|-------|------------|
| **JavaScript/TypeScript** | [symbiont-sdk-js](https://www.npmjs.com/package/symbiont-sdk-js) | [GitHub](https://github.com/ThirdKeyAI/symbiont-sdk-js) |
| **Python** | [symbiont-sdk](https://pypi.org/project/symbiont-sdk/) | [GitHub](https://github.com/ThirdKeyAI/symbiont-sdk-python) |

> **Empfehlung fuer den Produktionseinsatz:** Die JS- und Python-SDKs sind HTTP-Clients fuer die Anwendungsintegration und Prototyping. Fuer produktive Agenten-Workloads empfehlen wir, direkt auf der **Rust-Implementierung** aufzubauen, um die vollstaendigen typestate-gesteuerten Sicherheitsgarantien von Symbiont zu nutzen -- Capability-Autorisierung, Richtliniendurchsetzung und Lifecycle-Invarianten, die zur Compile-Zeit statt zur Laufzeit erzwungen werden. Clients in dynamischen Sprachen koennen diese Eigenschaften erst pruefen, nachdem eine Anfrage die Laufzeitgrenze ueberschritten hat.

---

## Lizenz

* **Community Edition** (Apache 2.0): Kern-Laufzeitumgebung, DSL, Policy Engine, Tool-Verifikation, Sandboxing, Agentenspeicher, Scheduling, MCP-Integration, RAG, Audit-Logging und alle CLI/REPL-Werkzeuge.
* **Enterprise Edition** (kommerzielle Lizenz): Compliance-Audit-Exporte, KI-gestuetzte Tool-Ueberpruefung, verschluesselte Multi-Agenten-Kollaboration, Monitoring-Dashboards und dedizierter Support. (Alle drei Sandbox-Backends -- Docker, gVisor und Firecracker -- sind OSS.)

Kontaktieren Sie [ThirdKey](https://thirdkey.ai) fuer Enterprise-Lizenzierung.

---

<div align="right">
  <img src="symbi-trans.png" alt="Symbi-Logo" width="120">
</div>
