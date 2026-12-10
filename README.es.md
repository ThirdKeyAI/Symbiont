<img src="logo-hz.png" alt="Symbi">

> **Migración de la API Rust a 3.0:** Consulte los nuevos campos y el orden parcial de los entornos de aislamiento en [acceso saliente](docs/es/outbound-capabilities.md). Verifique las descargas con la [guía de publicación](docs/es/release-verification.md).

[English](README.md) | [中文简体](README.zh-cn.md) | **Español** | [Português](README.pt.md) | [日本語](README.ja.md) | [Deutsch](README.de.md)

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

**Runtime de agentes gobernado por políticas para producción.**
*El mismo agente. Runtime seguro.*

![A Cedar policy denies a live agent's privileged tool call](https://raw.githubusercontent.com/ThirdKeyAI/Symbiont/main/docs/media/cedar-demo.gif)

> **Lo que estás viendo:** un modelo real (`claude-haiku-4.5`) pide listar la flota de agentes. Una regla `forbid` de Cedar deniega la llamada en **cada reintento** — sin cambios de código, solo política. [Reprodúcelo en un solo comando ↓](#mira-la-compuerta-de-políticas-denegar-una-herramienta--un-solo-comando-sin-configuración) · [▶ Tutorial completo](https://www.youtube.com/watch?v=RPyKpqKz5ik)

Symbiont es un runtime nativo de Rust para ejecutar agentes de IA y herramientas bajo controles explícitos de políticas, identidad y auditoría.

La mayoría de los frameworks de agentes se centran en la orquestación. Symbiont se centra en lo que sucede cuando los agentes necesitan ejecutarse en entornos reales con riesgo real: herramientas no confiables, datos sensibles, límites de aprobación, requisitos de auditoría y aplicación repetible de reglas.

---

**Symbiont 2.0:** Antes de actualizar, consulta la [guía de migración](docs/migration-2.0.md) y la [verificación de la versión](docs/es/release-verification.md). La caché de prompts y las mejoras gobernadas siguen siendo opcionales y requieren activación explícita; no se habilitan automáticamente para los agentes existentes.

## Por qué Symbiont

Los agentes de IA son fáciles de demostrar y difíciles de confiar.

Una vez que un agente puede llamar herramientas, acceder a archivos, enviar mensajes o invocar servicios externos, necesitas más que prompts y código improvisado. Necesitas:

* **Aplicación de políticas** para lo que un agente puede hacer — DSL integrado y autorización [Cedar](https://www.cedarpolicy.com/)
* **Verificación de herramientas** para que la ejecución no sea confianza ciega — verificación criptográfica de herramientas MCP con [SchemaPin](https://github.com/ThirdKeyAI/SchemaPin)
* **Contratos de herramientas** para regular cómo se ejecutan — [ToolClad](https://github.com/ThirdKeyAI/ToolClad) con validación declarativa de argumentos, aplicación de scope y prevención de inyección
* **Identidad de agentes** para saber quién está actuando — identidad ES256 anclada al dominio con [AgentPin](https://github.com/ThirdKeyAI/AgentPin)
* **Sandboxing** para cargas de trabajo riesgosas — elige Docker, gVisor (`runsc`) o microVM Firecracker por agente
* **Rastros de auditoría** de lo que sucedió y por qué — logs criptográficamente resistentes a manipulación
* **Puertas de aprobación** para acciones sensibles — revisión humana antes de la ejecución cuando la política lo requiere

Symbiont está construido para esa capa.

### Open Agent Trust Stack (OATS) — implementación de referencia

Symbiont es la **implementación de referencia del [Open Agent Trust Stack (OATS)](https://openagenttruststack.org)** — una especificación abierta (CC BY 4.0) para asegurar la ejecución de agentes de IA mediante aplicación estructural en lugar de interceptación posterior ("definir lo que está permitido y hacer que todo lo demás sea estructuralmente inexpresable"). La especificación OATS se basa en la experiencia operativa en producción de Symbiont, y el diseño de Symbiont sigue directamente las capas de OATS:

| Capa OATS | Mapeo en Symbiont |
|---|---|
| **Capa 1 — Bucle ORGA** (Observe-Reason-Gate-Act con typestate) | `crates/runtime/src/reasoning/` — fases aplicadas mediante typestate; la compuerta de políticas no puede saltarse en tiempo de compilación. Véase [Wanger 2026 / DOI 10.5281/zenodo.19896446](https://doi.org/10.5281/zenodo.19896446). |
| **Capa 2 — Contratos de herramientas** | Manifiestos declarativos `.clad.toml` de [ToolClad](https://github.com/ThirdKeyAI/ToolClad) + la barrera typestate `agent_summary` en `crates/runtime/src/toolclad/`. Véase [Wanger 2026 / DOI 10.5281/zenodo.19957596](https://doi.org/10.5281/zenodo.19957596). |
| **Capa 3 — Identidad** | [SchemaPin](https://github.com/ThirdKeyAI/SchemaPin) para herramientas MCP + identidad de agente ES256 anclada al dominio con [AgentPin](https://github.com/ThirdKeyAI/AgentPin). |
| **Capa 4 — Motor de políticas** | Compuerta de políticas Cedar (`crates/runtime/src/reasoning/cedar_gate.rs`) + `CommunicationPolicyGate` para llamadas entre agentes; ambos fail-closed por defecto desde la v1.14.0. |
| **Capa 5 — Diario de auditoría** | `BufferedJournal` encadenado por hash y firmado con Ed25519 en el bucle de razonamiento; logs cifrados de entrada/salida del modelo en `crates/runtime/src/logging.rs`. |

Symbiont cumple con **OATS Extended** (C1–C7 + E1–E8). La comparación empírica de runtimes de aplicación estructural que sustenta la especificación es [Wanger 2026 / DOI 10.5281/zenodo.20043247](https://doi.org/10.5281/zenodo.20043247).

---

## Inicio rápido

### Mira la compuerta de políticas: denegar una herramienta — un solo comando, sin configuración

Un `forbid` de Cedar bloquea una herramienta privilegiada mientras una segura pasa. Copia y pega esto contra la imagen publicada (sin clonar, sin compilar):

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

Esa es la misma compuerta Cedar que el runtime conecta al bucle de razonamiento en vivo — exactamente la denegación que se muestra en la demo de arriba.

### Instala la CLI

```bash
# Linux / macOS — instala la última versión en ~/.symbi/bin
curl -fsSL https://raw.githubusercontent.com/ThirdKeyAI/Symbiont/main/scripts/install.sh | bash
export PATH="$HOME/.symbi/bin:$PATH"
symbi --help
```

El instalador del repositorio verifica la suma SHA-256 del manifiesto HTTPS antes de extraer, mediante `sha256sum` o `shasum`. Instala la última versión en `~/.symbi/bin`; no realiza la comprobación independiente de identidad Sigstore. El instalador solo instala el binario: no modifica tu perfil de shell, no crea archivos de proyecto ni genera tokens. Define `SYMBI_INSTALL_DIR` para el proceso `bash` si necesitas otra raíz de instalación. Usa una descarga manual para fijar una versión. [Verificar la versión 2.0](docs/es/release-verification.md).

El sandboxing depende del host. En macOS, los agentes se ejecutan en el nivel Docker (`tier1`); Landlock, gVisor, Firecracker y las funciones del broker de archivos requieren Linux. La ejecución gobernada no es compatible con Windows. Consulta la [compatibilidad de plataformas](docs/es/getting-started.md#platform-support).

### Prerrequisitos

* Docker (recomendado) o Rust 1.89+

### Crea y ejecuta un proyecto (Docker, ~60 segundos)

```bash
# 1. Create the project in the current directory.
#    Generates symbiont.toml, agents/, policies/, docker-compose.yml, and
#    a .env with a freshly generated SYMBIONT_MASTER_KEY.
docker run --rm -v $(pwd):/workspace ghcr.io/thirdkeyai/symbi:latest \
  init --profile assistant --no-interact --dir /workspace

# 2. Start the runtime. Reads .env automatically.
docker compose up
```

Eso es todo — API del runtime en `http://localhost:8080`, entrada HTTP en `http://localhost:8081`.
Usa `symbi init --catalog list` (o el equivalente en Docker) para explorar agentes preconstruidos.

### Otras recetas de Docker

```bash
# Ad-hoc runtime without a project (ephemeral, no master key)
docker run --rm -p 8080:8080 -p 8081:8081 ghcr.io/thirdkeyai/symbi:latest up

# MCP server only
docker run --rm -p 8080:8080 ghcr.io/thirdkeyai/symbi:latest mcp

# Parse an agent definition (`.symbi`; legacy `.dsl` also accepted)
docker run --rm -v $(pwd):/workspace ghcr.io/thirdkeyai/symbi:latest \
  dsl -f /workspace/agent.symbi
```

### Construir desde código fuente

```bash
cargo build --release
./target/release/symbi --help

# Scaffold a project locally, then start the runtime
./target/release/symbi init --profile assistant --no-interact
./target/release/symbi up
```

> Para despliegues en producción, revisa `SECURITY.md` y la [guía de despliegue](https://docs.symbiont.dev/getting-started) antes de habilitar la ejecución de herramientas no confiables.

---

## Cómo funciona

Symbiont separa la intención del agente de la autoridad de ejecución:

1. **Los agentes proponen** acciones a través del ciclo de razonamiento (Observe-Reason-Gate-Act)
2. **El runtime evalúa** cada acción contra controles de políticas, identidad y confianza
3. **La política decide** — las acciones permitidas se ejecutan; las denegadas se bloquean o se envían para aprobación
4. **Todo queda registrado** — rastro de auditoría resistente a manipulación para cada decisión

La salida del modelo nunca se trata como autoridad de ejecución. El runtime controla lo que realmente sucede.

### Ejemplo: herramienta no confiable bloqueada por política

Un agente intenta llamar a una herramienta MCP no verificada. El runtime:

1. Verifica el estado de verificación SchemaPin — la firma de la herramienta falta o es inválida
2. Evalúa la política Cedar — `forbid(action == Action::"tool_call") when { !resource.verified }`
3. Bloquea la ejecución y registra la denegación con contexto completo
4. Opcionalmente envía a un operador para aprobación manual

No se requiere cambio de código. La política gobierna la ejecución.

---

## Ejemplo de DSL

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

Consulta la [guía del DSL](https://docs.symbiont.dev/dsl-guide) para la gramática completa incluyendo bloques `metadata`, `schedule`, `webhook` y `channel`.

> **Extensión de archivo:** las definiciones de agentes de Symbiont usan `.symbi` como su extensión canónica (p. ej. `agents/assistant.symbi`). La extensión heredada `.dsl` se sigue parseando indefinidamente por compatibilidad hacia atrás, pero los proyectos nuevos generados con `symbi init` y todos los ejemplos de este repositorio usan `.symbi`.

---

## Capacidades principales

| Capacidad | Qué hace |
|-----------|----------|
| **Motor de políticas** | Autorización granular [Cedar](https://www.cedarpolicy.com/) para acciones de agentes, llamadas a herramientas y acceso a recursos |
| **Verificación de herramientas** | Verificación criptográfica [SchemaPin](https://github.com/ThirdKeyAI/SchemaPin) de esquemas de herramientas MCP antes de la ejecución |
| **Contratos de herramientas** | Contratos declarativos [ToolClad](https://github.com/ThirdKeyAI/ToolClad) con validación de argumentos, aplicación de scope y generación de políticas Cedar |
| **Identidad de agentes** | Identidad ES256 anclada al dominio [AgentPin](https://github.com/ThirdKeyAI/AgentPin) para agentes y tareas programadas |
| **Ciclo de razonamiento** | Ciclo Observe-Reason-Gate-Act con estado tipificado, puertas de política y circuit breakers |
| **Sandboxing** | Docker, gVisor (`runsc`) o microVM Firecracker — seleccionable por agente mediante el bloque `with { sandbox = ... }` del DSL |
| **Registro de auditoría** | Logs resistentes a manipulación con registros estructurados para cada decisión de política |
| **Gestión de secretos** | Integración Vault/OpenBao, almacenamiento cifrado AES-256-GCM, con alcance por agente |
| **Integración MCP** | Soporte nativo del Model Context Protocol con acceso gobernado a herramientas |

Capacidades adicionales: escaneo de amenazas para contenido de herramientas/skills (40 reglas, 10 categorías de ataque), programación cron, memoria persistente de agentes, búsqueda RAG híbrida (LanceDB/Qdrant), verificación de webhooks, enrutamiento de entregas, telemetría OTLP, hardening de seguridad HTTP, y plugins de gobernanza para [Claude Code](https://github.com/thirdkeyai/symbi-claude-code) y [Gemini CLI](https://github.com/thirdkeyai/symbi-gemini-cli). Consulta la [documentación completa](https://docs.symbiont.dev) para más detalles.

Los benchmarks representativos están disponibles en el [harness de benchmarks](crates/runtime/benches/performance_claims.rs) y las [pruebas de umbral](crates/runtime/tests/performance_claims.rs).

---

## Modelo de seguridad

Symbiont está diseñado en torno a un principio simple: **la salida del modelo nunca debe tratarse como autoridad de ejecución.**

Las acciones fluyen a través de controles del runtime:

* **Confianza cero** — todas las entradas de agentes son no confiables por defecto
* **Verificación de políticas** — autorización Cedar antes de cada llamada a herramienta y acceso a recursos
* **Verificación de herramientas** — verificación criptográfica SchemaPin de esquemas de herramientas
* **Límites de sandbox** — elige el nivel de aislamiento por agente: Docker (por defecto), gVisor (filtro de syscalls `runsc`) o Firecracker (microVM)
* **Aprobación del operador** — puertas de revisión humana para acciones sensibles
* **Control de secretos** — backends Vault/OpenBao, almacenamiento local cifrado, namespaces de agentes
* **Registro de auditoría** — registros criptográficamente resistentes a manipulación de cada decisión

Si estás ejecutando código no confiable o herramientas riesgosas, no dependas de un modelo de ejecución local débil como tu única barrera. Consulta [`SECURITY.md`](SECURITY.md) y la [documentación del modelo de seguridad](https://docs.symbiont.dev/security-model).

---

## Workspace

| Crate | Descripción |
|-------|-------------|
| `symbi` | Binario CLI unificado |
| `symbi-runtime` | Runtime principal de agentes y motor de ejecución |
| `symbi-dsl` | Parser y evaluador del DSL |
| `symbi-channel-adapter` | Adaptadores para Slack/Teams/Mattermost |
| `repl-core` / `repl-proto` / `repl-cli` | REPL interactivo y servidor JSON-RPC |
| `repl-lsp` | Soporte del Language Server Protocol |
| `symbi-shell` | TUI interactiva para autoría, orquestación y attach remoto (beta) |
| `symbi-a2ui` | Panel de administración (Lit/TypeScript, alpha) |

Plugins de gobernanza: [`symbi-claude-code`](https://github.com/thirdkeyai/symbi-claude-code) | [`symbi-gemini-cli`](https://github.com/thirdkeyai/symbi-gemini-cli)

---

## Documentación

* [Primeros pasos](https://docs.symbiont.dev/getting-started)
* [Modelo de seguridad](https://docs.symbiont.dev/security-model)
* [Arquitectura del runtime](https://docs.symbiont.dev/runtime-architecture)
* [Guía del ciclo de razonamiento](https://docs.symbiont.dev/reasoning-loop)
* [Guía del DSL](https://docs.symbiont.dev/dsl-guide)
* [Referencia de la API](https://docs.symbiont.dev/api-reference)

Si estás evaluando Symbiont para producción, comienza con la documentación del modelo de seguridad y primeros pasos.

---

## SDKs

SDKs oficiales para integrar el runtime de Symbiont desde tu aplicación:

| Lenguaje | Paquete | Repositorio |
|----------|---------|-------------|
| **JavaScript/TypeScript** | [symbiont-sdk-js](https://www.npmjs.com/package/symbiont-sdk-js) | [GitHub](https://github.com/ThirdKeyAI/symbiont-sdk-js) |
| **Python** | [symbiont-sdk](https://pypi.org/project/symbiont-sdk/) | [GitHub](https://github.com/ThirdKeyAI/symbiont-sdk-python) |

> **Recomendación para producción:** los SDKs de JS y Python son clientes HTTP pensados para la integración de aplicaciones y la creación de prototipos. Para cargas de trabajo de agentes en producción, recomendamos construir directamente sobre la **implementación en Rust** para aprovechar todas las garantías de seguridad basadas en typestate de Symbiont — autorización de capacidades, aplicación de políticas e invariantes de ciclo de vida garantizados en tiempo de compilación en lugar de en tiempo de ejecución. Los clientes en lenguajes dinámicos solo pueden verificar estas propiedades después de que una petición cruza el límite del runtime.

---

## Licencia

* **Community Edition** (Apache 2.0): Runtime principal, DSL, motor de políticas, verificación de herramientas, sandboxing, memoria de agentes, programación, integración MCP, RAG, registro de auditoría, y todas las herramientas CLI/REPL.
* **Enterprise Edition** (comercial): Exportaciones de auditoría de cumplimiento, revisión de herramientas con IA, colaboración multi-agente cifrada, paneles de monitoreo y soporte dedicado. (Los tres backends de sandbox — Docker, gVisor y Firecracker — son OSS.)

Contacta a [ThirdKey](https://thirdkey.ai) para licenciamiento empresarial.

---

<div align="right">
  <img src="symbi-trans.png" alt="Logo de Symbi" width="120">
</div>
