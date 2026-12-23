# Sicherheitsmodell

Wie Symbiont Agentenaktionen eindaemmt, entscheidet, welche ausgefuehrt werden
duerfen, und aufzeichnet, was geschehen ist.

## Andere Sprachen


---

## Inhaltsverzeichnis


---

## Ueberblick

Diese Seite beschreibt die Kontrollen, die die 3.0-Runtime implementiert. Der
[Katalog der Sicherheitskontrollen](/security/) ordnet jeder Kontrolle ihren Code
und ihre Tests zu und trennt die Implementierung von aufbewahrten
Pruefnachweisen. Der [Eindaemmungs-Leitfaden](/containment-branch-guide) listet
auf, welche Einstiegspunkte welche Grenze nutzen und was jedes Deployment
bereitstellen muss. Eine hier beschriebene Kontrolle gilt nur fuer die Pfade, die
diese Seiten auffuehren.

### Vertrauensannahmen

Runtime- und Host-Administratoren gelten als vertrauenswuerdig. Die nachfolgenden
Kontrollen beschraenken Agenten, Modellausgaben, Werkzeuge und die Inhalte, die
diese lesen. Sie schuetzen nicht vor jemandem, der das Runtime-Binary, seine
Konfiguration oder den Host veraendern kann.

### Prinzipien

- **Fail-closed:** Fehlt eine Richtlinie, ein Verifizierer, eine
  Genehmigungsoberflaeche oder ein Audit-Speicher, wird die Aktion abgelehnt statt
  zugelassen.
- **Least Privilege:** Sandboxes starten ohne Netzwerkzugriff und Host-Mounts, und
  jedes Werkzeug erhaelt nur die Dateien und Zugangsdaten, die seinem Aufruf
  gewaehrt wurden.
- **Exakte Autorisierung:** Richtlinien- und Genehmigungsentscheidungen sind an den
  vorbereiteten Aufruf gebunden, der ausgefuehrt wird, nicht an einen
  Werkzeugnamen oder dessen Beschreibung.
- **Nachweise statt Behauptungen:** Abgedeckte Laeufe schreiben ein signiertes,
  hash-verkettetes Journal, das nachtraeglich verifiziert werden kann.

---

## Sandboxing

Befehle, Parser, MCP-stdio-Server und verwaltete CLI-Worker laufen in einer
Sandbox, die per Konfiguration gewaehlt wird. Waehlen Sie eine pro Agent in der
DSL mit `with sandbox = "..." { }` oder setzen Sie einen Projekt-Standard mit
`[sandbox] tier = "..."` in `symbiont.toml`. Die Runtime waehlt keine Stufe anhand
einer Risikobewertung.

| Stufe | Konfigurationsname | Grenze | Hinweise |
|-------|--------------------|--------|----------|
| Entwicklungs-Host | `none` (`tier0`) | Keine | Erfordert `SYMBIONT_ALLOW_UNISOLATED=1`; in Produktion abgelehnt |
| Landlock | `landlock` | Kernel-Zugriffskontrolle fuer einen nativen Prozess | Nur Linux; ohne Daemon |
| Stufe 1 | `docker` (`tier1`) | Container | Standard |
| Stufe 2 | `gvisor` (`tier2`) | Container auf dem User-Space-Kernel gVisor | Erfordert `runsc` |
| Stufe 3 | `firecracker` (`tier3`) | KVM-microVM | Erfordert ein Kernel- und ein rootfs-Image |
| Hosted | `e2b` | Keine auf diesem Host | Nicht verfuegbar; siehe unten |

Jede Stufe auf dem Host wird in der Open-Source-Runtime ausgeliefert. Welche davon
ein Host ausfuehren kann, haengt vom Betriebssystem ab; siehe
[Plattformunterstuetzung](/getting-started#platform-support).

> Starke Isolation ist eine Grundlage, kein Upsell. Die Stufen bleiben in der
> Open-Source-Runtime, damit die Community die Grenze, auf die sie sich verlaesst,
> lesen, pruefen und reproduzieren kann. Die Gast-Attestierung ist der klarste Fall:
> Ein Fingerabdruck ueber Quellen, die man nicht lesen kann, bezeugt nichts. Der
> Gastdienst ist gerade deshalb quelloffen, weil er eine Sicherheitskontrolle ist.

### Geschuetzte Projektpfade

Jede Stufe verweigert einen Mount oder Root, der die eigene Konfiguration oder den
Audit-Speicher des Projekts offenlegen wuerde: `symbiont.toml`, `toolclad.toml`,
`mcp-config.toml`, `scope`, `agents`, `tools`, `policies`, `.symbiont` und `.git`.
Die Pruefung erfolgt in beide Richtungen gegen kanonische Pfade, sodass auch das
Mounten eines uebergeordneten Verzeichnisses eines geschuetzten Pfads abgelehnt
wird.

### Entwicklungs-Host (`none`)

`tier = "none"` fuehrt Befehle als gewoehnliche Host-Prozesse aus. Dies bietet
Kontrolle ueber den Prozesslebenszyklus, keine Eindaemmung. Es erfordert
`SYMBIONT_ALLOW_UNISOLATED=1` und wird bei `SYMBIONT_ENV=production` immer
abgelehnt, auch wenn diese Variable gesetzt ist.

<a id="landlock-daemon-free"></a>

### Landlock (native Worker)

Benannt als `landlock`, nicht nummeriert. Dieses optionale Linux-Backend
verwendet native Prozesse und einen extern verwalteten delegierten Supervisor. Es
benoetigt weder ein Container-Image noch einen Container-Daemon. Docker bleibt der
Standard. Siehe [Diensteinrichtung und Migration](/landlock-supervision).

**Konfiguration:** Waehlen Sie `with sandbox = "landlock"` pro Agent oder setzen
Sie `[sandbox] tier = "landlock"` in `symbiont.toml`. Registrierte HTTP- und
geplante Agenten muessen Landlock explizit waehlen; ihr bestehender Standard
bleibt Docker/Tier1.
Schreibgeschuetzte und beschreibbare Obergrenzen stammen aus `[sandbox.roots]` und
werden mit den anderen Backends geteilt. `[sandbox.landlock]` enthaelt
`abi_floor`, `require_network`, Speicher-, CPU-, PID-, Lebensdauer- und
Ausgabelimits sowie seine `supervisor`-Konfiguration.
Die standardmaessige und mindestens unterstuetzte ABI ist nun 6, auch wenn eine
aeltere Konfiguration eine niedrigere Untergrenze setzt. Eine hoeher
konfigurierte Untergrenze gilt weiterhin. Natives Little-Endian-x86_64 oder
-aarch64 sowie funktionierende seccomp-Filterung sind erforderlich.

**Anwendungsfaelle:**
- Eine Workstation oder ein Desktop, auf dem der Betrieb eines Container-Daemons
  pro Agent nicht sinnvoll ist
- Beschraenkung der Dateisystemreichweite, Sockets und ausgehenden Signale eines
  lokalen Prozesses, ohne ein Image bereitzustellen

**Sicherheitsmerkmale:**
- Dateisystembeschraenkung auf deklarierte Roots, vom Kernel durchgesetzt
- Landlock-ABI-6-Scopes verhindern Signale und Verbindungen zu abstrakten
  Unix-Sockets von Prozessen ausserhalb der Domaene des Workers. Signale innerhalb
  der Domaene bleiben nutzbar.
- Mit dem Standardwert `require_network = true` verweigert seccomp neue Sockets,
  was TCP, UDP und Pfadnamen-Unix-Sockets abdeckt. Private
  Unix-**Stream**-Socket-Paare bleiben nutzbar. Datagramm-Paare werden verweigert,
  da sie an unbeteiligte Pfadnamen-Sockets senden koennen. `io_uring`-Operationen
  und alternative Syscall-ABIs werden abgelehnt, damit sie diese Beschraenkung
  nicht umgehen koennen.
- `require_network = false` erlaubt ausdruecklich neue IPv4-/IPv6-Sockets. Es
  erlaubt keine Host-Unix-Sockets, keine anderen Socket-Familien, keine
  Datagramm-Paare und kein `io_uring`. Diese Option gewaehrt
  IP-Netzwerkzugriff einschliesslich Loopback; sie ist keine Egress-Allowlist.
- Eine Basis-Lese-/Ausfuehrungsberechtigung fuer System-Verzeichnisse mit
  ausfuehrbaren Dateien und Bibliotheken, die erforderlich ist, bevor ein
  dynamisch gelinktes Programm starten kann. Sie umfasst keinen beschreibbaren
  Pfad, nichts unterhalb eines Home-Verzeichnisses und keine breite
  `/etc`-Berechtigung.
- Rulesets verlangen vollstaendige Durchsetzung. Der Standard der Crate ist
  Best-Effort und ignoriert stillschweigend, was der Kernel nicht unterstuetzt;
  dieser Standard wird nicht verwendet.
- Regeln und der Syscall-Filter werden im Elternprozess gegen geoeffnete
  Dateisystemobjekte konstruiert. Das Ersetzen eines Roots nach der Vorbereitung
  kann dessen Berechtigung nicht umleiten. Das Kind installiert die
  Beschraenkungen und markiert Deskriptoren oberhalb von stderr mittels roher
  Syscalls als close-on-exec. Fehlende deklarierte Roots lassen die Vorbereitung
  fehlschlagen; nicht vorhandene optionale Systempfade duerfen entfallen. Eine
  fehlgeschlagene Installation bricht den Spawn ab.
- Zusaetzlich geerbte Datei-, Socket- und Ring-Deskriptoren werden bei exec
  geschlossen. Stdin, stdout und stderr bleiben explizite Capabilities:
  SDK-Aufrufer muessen ausschliesslich die beabsichtigten Kanaele bereitstellen.
  Der ausgelieferte MCP-Pfad verwendet Pipes. Dies entzieht keine Capabilities,
  die ein Betreiber bewusst ueber stdio durchreicht oder ueber lesbare Roots
  gewaehrt.

**Migration.** Hosts mit ABI 4 oder 5 schlagen nun fail-closed fehl; ein Absenken
von `abi_floor` kann die schwaechere Grenze nicht wiederherstellen. Workloads, die
Unix-Dienste, Datagramm-Paare, `io_uring` oder Kompatibilitaets-Executables
benoetigen, muessen ein geeignetes beaufsichtigtes Backend verwenden.
Audit-Deskriptoren enthalten Grenzversion 5, geteilte Zulassung und
cgroup-Beaufsichtigung, die effektive ABI-Anforderung, Signal-/Socket-Scopes, die
Socket-Richtlinie, die Ring-Ablehnung und die Richtlinie fuer geerbte
Deskriptoren.

**Aktuelle Abdeckung.** Registrierte HTTP- und geplante Agenten, MCP-stdio,
kontrollierte Oneshot-Befehle, Git-Snapshots, das Staging deklarierter Dateien
und verwaltete CLI-Worker verwenden dieses Backend. Interaktive PTYs bleiben
nicht unterstuetzt. Die Auswahl von Landlock auf einem nicht unterstuetzten Pfad
schlaegt fehl, statt auf unbeschraenkte Ausfuehrung umzuschalten.

**Lebensdauer der Berechtigung.** Eine Domaene kann nach ihrer Anwendung nicht
gelockert werden. Das SDK-CLI-Kind erhaelt seine Domaene einmalig beim Spawn,
einschliesslich Schreibzugriff auf sein Arbeitsverzeichnis. Direkte Roots
autorisieren die konfigurierte Hierarchie fuer diese Lebensdauer; sie erstellen
keinen Schnappschuss von Dateiinhalten und beschraenken Schreibvorgaenge nicht auf
die Veroeffentlichung neuer Dateien. MCP-Discovery und Aufrufe ohne deklarierte
Dateien leeren die konfigurierten Host-Roots. Kontrollierte MCP- und
Low-Level-SDK-CLI-Worker behalten dauerhafte geteilte
CPU-/Speicher-/Worker-Reservierungen bis zur Entfernung der cgroup. Delegierte
cgroups setzen Ressourcenlimits durch und stoppen Nachkommen auch dann, wenn
diese die Prozessgruppe verlassen. Der unabhaengige Dienstmanager behandelt
Supervisor-Ausfaelle und Watchdog-Ablauf. Das rohe `PreparedDomain`-Primitiv wendet
nur Kernel-Zugriffskontrollen an und erwirbt keine Lease.

**Fail-closed.** Die erforderliche Landlock-ABI und die native Architektur werden
vor der Autorisierung geprueft. Fehler bei der Konstruktion oder Installation des
Rulesets, einschliesslich nicht verfuegbarer seccomp-Filterung, brechen den Spawn
ab, bevor die Worker-Executable startet. Es gibt keine teilweise Anwendung und
keinen Rueckfall auf unbeschraenkte Host-Ausfuehrung.

**Zulassungssemantik.** `SecurityTier` ist partiell geordnet. Landlock erfuellt
eine explizite Landlock-Anforderung oder das Minimum ohne Isolation, ist aber
mit Hosted-Ausfuehrung und der nummerierten Docker/gVisor/Firecracker-Leiter
nicht vergleichbar. So erfuellt ein nativer Worker keine Container- oder
VM-Anforderung stillschweigend.

**Validierung.** `crates/runtime/tests/landlock_sandbox.rs` ueberprueft echte
beschraenkte Kindprozesse, einschliesslich ersetzter Lese-/Schreib-Roots und
legitimen Zugriffs ueber die urspruenglichen Objekte, Socket- und
Signalbeschraenkungen, geerbter Deskriptoren, privater Stream-IPC, expliziten
IP-Zugriffs und der Ablehnung alternativer Syscall-ABIs.
`scripts/test-landlock-boundary.py --binary /path/to/symbi
--report /path/to/report.json` ueberprueft den ausgelieferten signierten
MCP-Dispatch, nutzbare Ausgabe, Dateisystem-, TCP-, UDP-, Unix-Socket- und
Signalablehnungen, das erforderliche Audit sowie die Ablehnung nicht
unterstuetzter Kernel mit lokalen synthetischen Fixtures. Geschuetzte Beobachter
pruefen unabhaengig auf zugestellte Nachrichten und Signale. Diese Pruefungen
belegen keine adaptive Ausbruchsresistenz. Das separate
`scripts/test-landlock-supervision.py` ueberprueft echte Fehlerfaelle im
cgroup-Lebenszyklus. Siehe den
[Landlock-Kontrakt des Kernels](https://docs.kernel.org/userspace-api/landlock.html).

### Stufe 1: Docker

Die Konfiguration erfolgt unter `[sandbox.docker]` in `symbiont.toml`. Die
Standardwerte sind:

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

Die Runtime wendet immer Folgendes an:

- Alle Linux-Capabilities entzogen, keine wieder hinzugefuegt, und
  `no-new-privileges`
- Ein numerischer Nicht-Root-Benutzer; root und nicht numerische Benutzer werden
  abgelehnt
- Limits fuer Prozesse, offene Dateien, Core-Dumps und Dateigroesse
- Private IPC- und cgroup-Namespaces
- Entfernung des Containers nach jeder Ausfuehrung

`network_mode` akzeptiert nur `none` oder `bridge`. Host- und geteilte Namespaces
werden abgelehnt, und `bridge` wird in Produktion abgelehnt. Agenten, die
ausgehende Anfragen benoetigen, verwenden stattdessen kontrollierte
HTTP-Werkzeuge; siehe [ausgehende Capabilities](/outbound-capabilities).
`extra_flags` akzeptiert nur `--label=value`. Den vollstaendigen Kontrakt finden
Sie unter [Docker-Eindaemmung](/docker-containment).

### Stufe 2: gVisor

gVisor fuehrt die Docker-Stufe unter der OCI-Runtime `runsc` aus, die die
Systemaufrufe des Containers in einem User-Space-Kernel abfaengt. Die
Angriffsflaeche des Host-Kernels verkleinert sich entsprechend; die oben
beschriebene Docker-Haertung gilt weiterhin.

```toml
[sandbox.gvisor]
runtime_name = "runsc"   # registered Docker runtime name
runsc_binary = "runsc"   # binary used for the preflight check

[sandbox.gvisor.docker]
# The same keys as [sandbox.docker]
```

**Voraussetzungen:** Installieren Sie
[`runsc`](https://gvisor.dev/docs/user_guide/install/) und registrieren Sie es als
Docker-Runtime in `/etc/docker/daemon.json`. `symbi doctor` meldet, ob `runsc`
erreichbar ist.

### Stufe 3: Firecracker

**Anwendungsfaelle:**
- Workloads mit hoechster Isolationsanforderung (nicht vertrauenswuerdiger Code, mandantenfaehig, regulierte Daten)
- Wenn die Granularitaet der Syscall-Filter (gVisor) unzureichend ist und eine echte Kernel-Grenze erforderlich ist
- VM-Lebenszyklus pro Ausfuehrung fuer staerkere Eindaemmung des Schadensradius

**Sicherheitsmerkmale:**
- Hardware-Virtualisierung via KVM
- microVM pro Ausfuehrung mit vom Betreiber bereitgestelltem Kernel + rootfs
- Schreibgeschuetztes Root-Dateisystem; ein beschreibbares rootfs wird abgelehnt
- Keine geteilte Kernel-Oberflaeche mit dem Host
- **Gast-Attestierung:** Der Handshake prueft die Protokollversion und einen
  Fingerabdruck der Quellen des Gastdienstes und weist ein veraltetes oder nicht
  passendes Image zurueck, bevor ein Befehl gesendet wird
- **Unabhaengige VMM-Eigentuemerschaft:** Ein Supervisor ausserhalb der
  Reasoning-Schleife besitzt die VM-Lebensdauer, sodass eine VM ihren Supervisor
  nicht ueberdauern kann; eine verwaiste VM wird anhand einer verifizierten
  Prozessidentitaet statt einer wiederverwendbaren PID zurueckgeholt
- **Unprivilegierte Gast-Workload:** Befehle laufen als Nicht-Root-Gastbenutzer mit
  `no_new_privs` sowie expliziten Prozess- und Dateideskriptor-Limits

**Konfiguration:** `[sandbox.firecracker]` in `symbiont.toml`:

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

**Voraussetzungen:** Der Betreiber muss (a) ein Firecracker-kompatibles Kernel-Image und (b) ein Root-Dateisystem-Image mit dem passenden kompilierten Gastdienst bereitstellen. **Siehe [`docs/firecracker-setup.md`](/firecracker-setup) fuer einen schrittweisen Quickstart, den In-VM-Init-Kontrakt und eine Haertungs-Checkliste.** `symbi doctor` meldet, ob das `firecracker`-Binary erreichbar ist.

Sobald Sie beide Artefakte haben, scaffolden Sie ein tier3-Projekt mit:

```bash
symbi init --profile assistant --sandbox tier3 \
  --firecracker-kernel /var/lib/firecracker/vmlinux \
  --firecracker-rootfs /var/lib/firecracker/rootfs.ext4
```

`symbi init` validiert, dass beide Dateien existieren, bevor `symbiont.toml` geschrieben wird, sodass Fehlkonfigurationen zur Scaffold-Zeit auftreten und nicht erst beim ersten Agent-Lauf.

### Hosted-Ausfuehrung: E2B

DSL und Konfiguration akzeptieren `e2b`, aber die kontrollierte Ausfuehrung lehnt
es mit "hosted command transport is unavailable" ab. Es gibt keinen Rueckfall auf
den Host. In der Zulassungsordnung erfuellt Hosted-Ausfuehrung weder eine
Host-Isolations- noch eine Landlock-Anforderung (`SecurityTier::satisfies`).

---

## Richtliniendurchsetzung

Jede Aktion, die die Reasoning-Schleife vorschlaegt, durchlaeuft vor der
Ausfuehrung ein Policy-Gate. Inline-DSL-Richtlinien, Cedar-Richtlinien und jede
erforderliche menschliche Genehmigung muessen einen Effekt alle erlauben.

### Fail-closed als Standard

Die Reasoning-Schleife ist standardmaessig **fail-closed**. Ist kein
Policy-Backend konfiguriert, lehnt `DefaultPolicyGate::new()` jede `ToolCall`- und
`Delegate`-Aktion ab, mit der Begruendung `"No policy gate configured
(DefaultPolicyGate::new is fail-closed; wire OpaPolicyGateBridge or pass
--insecure-allow-all)"`. `Respond`-Aktionen bleiben erlaubt, damit der Agent
weiterhin in Textform antworten kann.

Ausschliesslich fuer die lokale Entwicklung erlaubt der permissive Modus jede
Aktion:

- `symbi up --insecure-allow-all` oder
- `SYMBI_INSECURE_ALLOW_ALL=1` fuer `symbi up` und `symbi run`.

Die Runtime gibt beim Start ein Warnbanner aus und protokolliert in diesem Modus
jede ausgewertete Aktion. Laeufe der
[kontrollierten Verbesserung](/governed-improvements) lehnen ihn ab.

<a id="cedar-policy-engine"></a>

### Cedar-Richtlinien

[Cedar](https://www.cedarpolicy.com/) ist das Standard-Policy-Backend und in
jeder veroeffentlichten Binary enthalten. `symbi up` und `symbi run` laden beim
Start `policies/*.cedar` in ein `CedarPolicyGate`, das standardmaessig ablehnt.
Sind keine Richtliniendateien vorhanden, fallen sie auf den oben beschriebenen
fail-closed-Standard zurueck.

Anfragen verwenden diese Namen:

| Element | Form |
|---------|------|
| Principal | `Agent::"<agent-id>"` (die UUID des Agenten) |
| Textantwort | `Action::"respond"` |
| Tool-Aufruf | `Action::"tool_call::<tool-name>"` |
| Delegation | `Action::"delegate::<target-agent>"` |

Um beispielsweise jedem Agenten die Delegation an `billing` zu untersagen:

```cedar
forbid(
    principal,
    action == Action::"delegate::billing",
    resource
);
```

Mit `symbi policy evaluate` testen Sie eine Entscheidung, ohne einen Agenten
auszufuehren; der Befehl liest ein Tool-Call-Event und meldet fuer ein
Richtlinienverzeichnis, ob erlaubt oder abgelehnt wird. Bibliotheksnutzer koennen
Cedar mit `--no-default-features` aus `symbi-runtime` entfernen; das
`symbi`-Binary enthaelt es immer.

SDK-Nutzer koennen `CedarPolicyGate` direkt verdrahten:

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

### Richtlinien-Scoping pro Surface

Die Einstiegspunkte haben nicht dasselbe Bedrohungsmodell: `symbi run` und der
HTTP-Input-Server fuehren echte Tool-Aufrufe aus, `symbi shell` hat eigene
Werkzeuge zum Bearbeiten von Dateien, und der Chat-Koordinator von `symbi up`
fuehrt ueberhaupt keine Werkzeuge aus. Richtlinien sind daher geschichtet:

- `policies/*.cedar`: **gemeinsam**, wird vom Gate jedes Surface geladen.
- `policies/<surface>/*.cedar`: wird **nur** von dem benannten Surface geladen.

Die Surface-Namen sind `run`, `coordinator`, `http-input`, `managed-cli`, `eval`,
`shell`, `scheduler` und `mcp-server`. `symbi up` baut ein Gate pro Surface,
sodass eine Berechtigung fuer unbeaufsichtigte Webhook-Agenten nicht den
Chat-Pfad des Betreibers erreicht. Sie teilen sich eine Eskalations-Queue, damit
zurueckgehaltene Aktionen dieselben Genehmiger erreichen.

Reservieren Sie das flache Verzeichnis fuer Regeln, die ueberall gelten, und
legen Sie alles Werkzeugspezifische unter das jeweilige Surface. Mode B liest
`policies/managed-cli/`, nicht `policies/run/`: Eine Richtlinie im falschen
Verzeichnis wird nirgends geladen und sieht genauso aus wie gar keine Richtlinie.
Faellt ein Gate auf fail-closed zurueck, nennt das Log beide durchsuchten
Verzeichnisse.

### Inline-Effektrichtlinien

Agentendefinitionen koennen `policy`-Bloecke enthalten, die Effekte unabhaengig
von Cedar beschraenken. Die Runtime setzt eine feste Teilmenge durch: `allow`-
und `deny`-Regeln, deren Selektoren literale Strings, String-Arrays oder
Booleans sind. Nicht unterstuetzte Regeln, einschliesslich `require:` und
`audit:`, lassen den Aufruf vor jedem Provider-Aufruf fehlschlagen.

```symbi
policy shared {
    deny: ["shell", "delegate::untrusted"]
}
```

Die unterstuetzten Regeln und die Einstiegspunkte, die sie durchsetzen, finden
Sie unter [Inline-Effektrichtlinien](/inline-policies).

### Transport des OPA-Backends

Bei Verwendung von `OpaPolicyGateBridge` mit `SYMBIONT_OPA_URL` **verweigert der
Client unverschluesseltes HTTP zu einem Nicht-Loopback-Host** und faellt
fail-closed aus (lehnt ab), da ein Angreifer auf dem Pfad andernfalls eine
`allow`-Entscheidung faelschen koennte. Klartext ist nur fuer Loopback (ein
lokaler OPA-Sidecar) erlaubt oder wenn `SYMBIONT_OPA_ALLOW_INSECURE=1` gesetzt ist
(nur fuer lokale Tests). Setzen Sie `SYMBIONT_OPA_AUTH_TOKEN`, um bei jeder
Autorisierungsabfrage ein Bearer-Token mitzusenden. Verwenden Sie `https://` fuer
jeden entfernten OPA-Endpunkt.

### Inter-Agent-Kommunikation

`CommunicationPolicyGate` wertet jeden Aufruf von `ask`, `delegate`, `send_to`,
`parallel` und `race` vor der Ausfuehrung aus.

- **Bedingungen:** `SenderIs(agent)`, `RecipientIs(agent)`, `Always` sowie
  zusammengesetzte `All`/`Any`
- **Wirkungen:** `Allow` oder `Deny { reason }`
- **Prioritaet:** Regeln werden mit der hoechsten Prioritaet zuerst ausgewertet;
  der erste Treffer gewinnt
- **Standard:** Ablehnen. Nur der REPL-Entwicklungsserver aktiviert ein
  permissives Gate.

Eine Ablehnung wird dem aufrufenden Agenten als Fehler zurueckgegeben, ueber den
er nachdenken kann.

Nachrichten auf dem lokalen Bus werden mit Ed25519 signiert, mit einem Schluessel
pro Bus-Instanz. Sie sind **nicht verschluesselt**: Die Nutzlast wird innerhalb
des Prozesses im Klartext uebertragen. Nachrichten auf dem entfernten Bus tragen
AgentPin-JWTs, um den sendenden Agenten zu identifizieren.

---

## Menschliche Genehmigung

Manche Aufrufe duerfen erst ausgefuehrt werden, wenn eine Person genau diesen
Aufruf genehmigt hat. Ein Aufruf benoetigt eine Genehmigung, wenn sein
ToolClad-Manifest eine menschliche Genehmigung verlangt oder wenn sein
Werkzeugname in `SYMBIONT_REQUIRE_APPROVAL_TOOLS` aufgefuehrt ist
(kommagetrennt, gelesen von `symbi up`).

1. Das Gate haelt den Aufruf mit einer einzigen Frist in der gemeinsamen
   Eskalations-Queue zurueck.
2. Eine Genehmigungsoberflaeche zeigt die vollstaendige Anfrage. Eine abgelaufene
   Anfrage kann nicht genehmigt werden und erlaubt keinen Effekt.
3. Die Genehmigung stellt eine exakte, einmal verwendbare Quittung aus, die an
   den vorbereiteten Aufruf, den Principal, die Sitzung und den
   vertrauenswuerdigen Kontext gebunden ist. Richtlinienauswertung,
   Quittungspruefung und der erforderliche Audit-Eintrag vor dem Effekt erfolgen
   weiterhin vor dem Dispatch.

Die Genehmigungsoberflaechen sind:

- `symbi run --approval-terminal [--approval-timeout SECONDS]`, das die Antwort
  vom steuernden Terminal liest, niemals aus einer Pipe oder vom stdin eines
  Workers
- Das Gate-Panel in `symbi-shell` (Ctrl+G)
- Die authentifizierte Genehmigungs-API der Runtime

Ohne eine davon scheitern genehmigungspflichtige Aufrufe fail-closed. Der
Audit-Eintrag nennt als Genehmiger das Betriebssystemkonto des lokalen
Runtime-Betreibers; er verifiziert keine Einzelperson. Siehe
[Genehmigungslebenszyklus](/approval-lifecycle) und
[vorbereitete Aufrufe](/prepared-calls).

Die separate Crate `symbi-approval-relay` ist eine eigenstaendige Bibliothek, die
eine Terminal-Abfrage gegen Slack antreten laesst und die zuerst eintreffende
Antwort akzeptiert. Sie schwaerzt Argumente und fuehrt ein einfaches Log. Die
Runtime verwendet sie nicht, und sie fuegt keine Pruefung ueber einen zweiten
Kanal hinzu.

---

## Audit

### Geschuetztes Lauf-Journal

Gewoehnliches und verwaltetes `symbi run`, HTTP-Reasoning-Anfragen, geplante
ORGA-Laeufe, die MCP-Route `invoke_agent`, der Koordinator-Chat und Antworten auf
Chat-Plattformen schreiben ein geschuetztes Journal unter `.symbiont/governed/`.
Jeder Eintrag ist mit Ed25519 signiert, dauerhaft angehaengt und hash-verkettet,
und an einen Aufruf gebundene Eintraege enthalten dessen Lauf-ID. Die CLI gibt vor
der Inferenz die Lauf-ID, den Journalpfad und den oeffentlichen Schluessel aus.
Kann das Journal nicht geoeffnet oder ein erforderlicher Eintrag nicht geschrieben
werden, stoppt der Lauf vor weiteren Effekten.

Verifizieren Sie einen Lauf spaeter mit dem oeffentlichen Schluessel und der
Lauf-ID, die Sie aufbewahrt haben:

```bash
symbi audit inspect .symbiont/governed/<journal> --public-key <HEX> --run-id <UUID>
```

Der Befehl meldet unvollstaendige oder unbekannte Ergebnisse, ohne Arbeit erneut
auszufuehren. Geschuetzte Journale erfordern derzeit Unix. Format,
Schluesselverwahrung und Grenzen der Abdeckung beschreibt [Lauf-Audit](/run-audit).

Der `ReasoningLoopRunner::builder()` des SDK verlangt ein explizites Journal.
`BufferedJournal` ist nur fuer Tests und Anzeige gedacht und bietet keine
Dauerhaftigkeit.

### Weitere signierte Aufzeichnungen

- Die Kritiker-Audit-Kette (`reasoning/critic_audit.rs`) ist ein signierter,
  hash-verketteter Bibliothekstyp, den die ausgelieferten Einstiegspunkte nicht
  verwenden.
- Sitzungstranskripte sind signiert und hash-verkettet, benoetigen aber das
  standardmaessig deaktivierte Feature `session`.

---

## Authentifizierung der Runtime-API

`symbi up --api-keys-file PATH` schuetzt `/api/v1/*` mit einem Schluesselspeicher.
Erzeugen Sie Schluessel mit `symbi api-key create KEY_ID --file PATH`. Der Befehl
gibt den Schluessel einmalig aus, und nur sein Argon2-Hash wird in die Datei
geschrieben, einen JSON-Speicher mit dem Modus `0600`. Das veraltete einzelne
`SYMBIONT_API_TOKEN` funktioniert weiterhin, ist aber als veraltet gekennzeichnet
und protokolliert eine Warnung.

---

## Tool-Sicherheit

Symbiont bietet zwei sich ergaenzende Schichten fuer die Tool-Sicherheit:

- **SchemaPin**: kryptographische Verifikation von MCP-Tool-Schemas (Identitaet und Integritaet)
- **[ToolClad](/toolclad)**: deklarative Tool-Kontrakte mit Argumentvalidierung, Durchsetzung des Geltungsbereichs, Injection-Praevention und Generierung von Cedar-Richtlinien

ToolClad regelt, *wie* Werkzeuge ausgefuehrt werden (Eingabevalidierung, Grenzen des Geltungsbereichs, Beweissicherung). SchemaPin regelt, *ob* der Identitaet eines Werkzeugs vertraut wird (Signaturverifikation, Key Pinning).

### SchemaPin-Verifikation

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

Die MCP-Schema-Verifikation wird **standardmaessig durchgesetzt**
(`enforce_mcp_verification = true`), auch beim `call_tool` des SDK. Ein fehlender
Schluessel oder ein unsigniertes Schema blockiert den Aufruf. Ein Servereintrag
kann seinen Schluessel mit `public_key_pem` bereitstellen; andernfalls wird der
Schluessel bei der ersten Verwendung im lokalen Schluesselspeicher angeheftet
(TOFU). Die lokale Entwicklung kann sich mit
`ToolCladExecutor::with_mcp_verification(false)` davon ausnehmen; in Produktion
wird diese Ausnahme abgelehnt. Siehe
[MCP-Tools](/mcp-tools#verification-and-local-development).

Die Verifikation ist rein kryptographisch. Sie prueft nicht, was ein Werkzeug tut.

Unabhaengig davon heften und pruefen `symbi schemapin pin` und
`symbi schemapin verify` den Hash des Eintrags jedes MCP-Servers in `.mcp.json`,
zur Verwendung in Session-Start-Hooks.

### Kontrollierter Blob-Broker

Die [Blob](/mcp-tools#blob-task-handoffs)-Integration stellt ausschliesslich die
fuenf Speicherwerkzeuge von Blob ueber eine der Runtime gehoerende Verbindung zu
einem lokalen Daemon bereit. Die Runtime legt den Endpunkt und das auf den
Geltungsbereich beschraenkte Token vor der Cedar-Autorisierung fest und verifiziert
die SchemaPin-Signatur von Blob; diese Verifikation kann nicht deaktiviert werden.
Weder Daemon-Zugangsdaten noch ein Locker-Mount oder ein Host-Prozess erreichen
einen Sandbox-Worker. Gespeicherte Inhalte bleiben nicht vertrauenswuerdige
Eingaben.

### Ausgehendes HTTP

Kontrollierte HTTP-Werkzeuge erreichen das Netzwerk nur ueber dem Betreiber
gehoerende [ausgehende Capabilities](/outbound-capabilities), die jedes Werkzeug
an eine benannte Operation, ein Ziel, eine Zugangsdatenquelle und eine
Lebensdauer binden.

---

## ClawHavoc Skill-Scanner

Der ClawHavoc-Scanner bietet inhaltsbezogene Verteidigung fuer Agent-Skills. Erkannte Textdateien werden vor dem Laden gescannt. Befunde mit Critical- oder High-Schweregrad lassen den Scan fehlschlagen. Fehler bei Discovery oder Lesen, Links, Spezialdateien und Limitueberschreitungen lassen den Scan ebenfalls fehlschlagen; ein Teilscan wird niemals als sauber gemeldet.

Der Inhaltsscan ist standardmaessig aktiviert und ueber `SkillsConfig::scan_enabled` abschaltbar.
Bibliotheksaufrufer muessen den Scan- und den Signaturstatus in `LoadedSkill` durchsetzen.
Die Verifikation gilt fuer das erfasste Bundle; sie macht spaetere Lesezugriffe oder
Ausfuehrungen aus dem urspruenglichen Verzeichnis nicht unveraenderlich.

### Eingeschraenkte Lesezugriffe und Signaturverifikation

Beim Laden und Scannen von Skills werden Verzeichnis-Handles beibehalten und
Links innerhalb des Bundles abgelehnt. Der Loader scannt den erfassten
Instruktionstext, den er zurueckgibt, sodass ein Ersetzen von `SKILL.md` nach dem
Lesen keine ungescannten Instruktionen einschleusen kann. Skill-Roots, die
Symlinks sind, werden abgelehnt; vertrauenswuerdige Aliasse in uebergeordneten
Pfaden werden bei der Auswahl aufgeloest.

Die Signaturverifikation erstellt zunaechst einen privaten Snapshot, der auf
1.000 Dateien, 20 Verzeichnisebenen, 16 MiB pro Datei und 64 MiB insgesamt
begrenzt ist. Dazu gehoeren auch binaere Assets und die Signaturdatei. Zu grosse
oder verlinkte Bundles werden vor der kryptographischen Verifikation abgelehnt.
Signaturen verwenden nun den Umschlag `symbi-skill-v2`; aeltere Signaturen, die
nur das Root abdecken, werden abgelehnt und muessen mit
`symbi skills sign DIR --key KEY.pem --domain publisher.example` neu signiert
werden.

`verify_skill_with_discovery(path, discovery, expected_domain)` verlangt eine
explizit vertrauenswuerdige DNS-Autoritaet und ein ueber diese Autoritaet
bezogenes Discovery-Dokument. Die Funktion prueft die in der Signatur behauptete
Domain und leitet Name, Content-Hash, Manifest und Schluesselkennung aus dem
erfassten Inhalt und dem vertrauenswuerdigen Schluessel ab. Der signierte
Umschlag bindet das Format, die normalisierte Domain, den Namen, die
Schluesselkennung, den Signaturzeitstempel und das vollstaendige geordnete
Manifest. Jeder Manifesteintrag hasht den Dateiinhalt getrennt von seinem Pfad,
wodurch mehrdeutige Grenzen zwischen Pfad und Inhalt verhindert werden.
Der Zeitstempel ist eine Behauptung des Herausgebers, kein vertrauenswuerdiger
Zeitnachweis. Zwischengespeicherte Pins identifizieren Schluessel; sie
verifizieren nicht den aktuellen Inhalt. Loader ohne Discovery-Dokument melden
signierte Inhalte als nicht verifiziert. `symbi skills verify` beendet sich bei
allen Verifikations- oder Discovery-Fehlern mit einem Exit-Code ungleich null,
und `symbi skills scan` tut dies bei unvollstaendigen Scans.

Der Umschlag ist ein kompaktes UTF-8-JSON-Array in dieser Reihenfolge: Format,
Domain, Name, Schluesselkennung, Zeitstempel und ein lexikographisch geordnetes
Objekt, das portable, durch Schraegstriche getrennte UTF-8-Pfade auf
`sha256:HEX`-Inhalts-Digests abbildet. Nur die Datei `.schemapin.sig` im Root ist
ausgenommen. Die Nutzlast wird mit ECDSA P-256 und SHA-256 signiert;
`.schemapin.sig` behaelt die Namen der Metadatenfelder bei, mit
`schemapin_version = "symbi-skill-v2"` und `skill_hash = SHA256(payload)`.
Konsumenten muessen dieses Format unterstuetzen; aeltere
SchemaPin-Skill-Verifizierer koennen es nicht verifizieren. Signaturen von
Tool-Schemas und Discovery-Dokumente behalten ihre bestehenden Protokolle bei.
`scripts/resign_skill.sh` erfordert die aktualisierte Executable und prueft die
Identitaet des Herausgebers, bevor die veroeffentlichte Signatur ersetzt wird.

### Schweregrad-Modell

| Stufe | Aktion | Beschreibung |
|-------|--------|-------------|
| **Critical** | Scan fehlschlagen | Aktive Ausnutzungsmuster (Reverse Shells, Code-Injektion) |
| **High** | Scan fehlschlagen | Zugangsdatendiebstahl, Privilegien-Eskalation, Prozessinjektion |
| **Medium** | Warnen | Verdaechtig, aber moeglicherweise legitim (Downloader, Symlinks) |
| **Warning** | Warnen | Indikatoren mit geringem Risiko (Env-Datei-Referenzen, chmod) |
| **Info** | Protokollieren | Informationsbefunde |

### Erkennungskategorien (40 Regeln)

**Urspruengliche Verteidigungsregeln (10)**
- `pipe-to-shell`, `wget-pipe-to-shell` — Entfernte Code-Ausfuehrung ueber weitergeleitete Downloads
- `eval-with-fetch`, `fetch-with-eval` — Code-Injektion ueber eval + Netzwerk
- `base64-decode-exec` — Verschleierte Ausfuehrung ueber Base64-Dekodierung
- `soul-md-modification`, `memory-md-modification` — Identitaetsmanipulation
- `rm-rf-pattern` — Destruktive Dateisystemoperationen
- `env-file-reference`, `chmod-777` — Sensibler Dateizugriff, weltbeschreibbare Berechtigungen

**Reverse Shells (7)** — Critical Schweregrad
- `reverse-shell-bash`, `reverse-shell-nc`, `reverse-shell-ncat`, `reverse-shell-mkfifo`, `reverse-shell-python`, `reverse-shell-perl`, `reverse-shell-ruby`

**Credential Harvesting (6)** — High Schweregrad
- `credential-ssh-keys`, `credential-aws`, `credential-cloud-config`, `credential-browser-cookies`, `credential-keychain`, `credential-etc-shadow`

**Netzwerk-Exfiltration (3)** — High Schweregrad
- `exfil-dns-tunnel`, `exfil-dev-tcp`, `exfil-nc-outbound`

**Prozessinjektion (4)** — Critical Schweregrad
- `injection-ptrace`, `injection-ld-preload`, `injection-proc-mem`, `injection-gdb-attach`

**Privilegien-Eskalation (5)** — High Schweregrad
- `privesc-sudo`, `privesc-setuid`, `privesc-setcap`, `privesc-chown-root`, `privesc-nsenter`

**Symlink- / Pfadtraversal (2)** — Medium Schweregrad
- `symlink-escape`, `path-traversal-deep`

**Downloader-Ketten (3)** — Medium Schweregrad
- `downloader-curl-save`, `downloader-wget-save`, `downloader-chmod-exec`

### Ausfuehrbare-Whitelisting

Der `AllowedExecutablesOnly`-Regeltyp beschraenkt, welche ausfuehrbaren Dateien ein Agent-Skill aufrufen kann:

```rust
// Only allow these executables — everything else is blocked
ScanRule::AllowedExecutablesOnly(vec![
    "python3".into(),
    "node".into(),
    "cargo".into(),
])
```

### Benutzerdefinierte Regeln

Fuegen Sie mit `SkillScanner::with_custom_rules` Regeln neben den
ClawHavoc-Standards hinzu:

```rust
let scanner = SkillScanner::with_custom_rules(vec![
    ScanRule::DenyContentPattern(r"internal\.corp\.example\.com".into()),
    ScanRule::DenyFileReference(".env.production".into()),
    ScanRule::DenyShellPattern(r"curl[^|]*\|\s*sh".into()),
]);
```

Befunde von `DenyContentPattern` und `DenyFileReference` haben den Schweregrad
Warning; sie werden also gemeldet, lassen den Scan aber nicht fehlschlagen.
Befunde von `DenyShellPattern` sind Critical und tun dies.

---

## Bereinigung unsichtbarer Zeichen (`symbi-invis-strip`)

`symbi-invis-strip` ist eine abhaengigkeitsfreie Crate, die Zeichen entfernt, die
als nichts dargestellt werden, aber die Bedeutung veraendern, ein haeufiger
Traeger fuer Prompt Injection.

### Was sie entfernt

- ASCII C0 (0x00–0x1F) und DEL (0x7F), ausser `\t` `\n` `\r`
- ASCII C1 (0x80–0x9F)
- Zero-Width-Zeichen (ZWSP, ZWNJ, ZWJ)
- Bidirektionale Overrides (LRO, RLO, PDF, LRE, RLE, LRI, RLI, FSI, PDI)
- Word Joiner und den Block unsichtbarer Operatoren
- Byte-Order-Marks (BOM)
- Variation Selectors (VS1–VS16 und ergaenzende VS17–VS256)
- Zeichen im Unicode-Tag-Block (U+E0000–U+E007F)

### Wo sie laeuft

Die Runtime ruft sie an einer einzigen Stelle auf: fuer Werte des
ToolClad-Argumenttyps `agent_summary`. Dort ist sie eine Best-Effort-Bereinigung,
keine tragende Kontrolle. Chat-Eingaben, Webhook-Payloads, andere
Werkzeugargumente und Skill-Inhalte werden nicht bereinigt; verlassen Sie sich
dafuer auf Richtlinien, Argumentvalidierung und den Skill-Scanner.

Die optionale Variante `sanitize_field_with_markup` entfernt zusaetzlich
`<!-- ... -->`-HTML-Kommentare und Fenced-Codebloecke. Verwenden Sie sie nur fuer
Felder, in denen verborgenes Markup keine legitime Verwendung hat.

---

## Cedar Policy Linter

`.github/scripts/lint-cedar-policies.py` prueft `.cedar`-Dateien auf Richtlinien,
die *korrekt aussehen*, aber Zeichen enthalten, die die Entscheidung veraendern.

- **Homoglyphen** in Action- und Principal-Literalen, etwa das kyrillische `а`
  (U+0430) anstelle des lateinischen `a`. Ressourcennamen werden nicht geprueft.
- **Unsichtbare Steuerzeichen** innerhalb von Bezeichnern, String-Literalen oder
  zwischen Tokens.

Der CI-Workflow `test` fuehrt ihn bei jeder Aenderung aus. `scripts/pre-commit`
fuehrt dieselbe Pruefung lokal aus, sobald Sie es als Git-Hook installieren.

---

## Netzwerkkontrollen

- **Sandboxes:** Docker und gVisor starten mit `network_mode = "none"`; Landlock
  verweigert standardmaessig neue Sockets (`require_network = true`). Produktion
  lehnt das Docker-Bridge-Netzwerk und Landlock mit `require_network = false` ab.
- **Ausgehende Anfragen** laufen ueber kontrollierte HTTP-Werkzeuge und
  [ausgehende Capabilities](/outbound-capabilities).
- **SSRF-Schutz:** URLs von Benutzern oder aus Manifesten werden von `net_guard`
  geprueft, das Nicht-HTTP-Schemata sowie Loopback-, private, Link-Local- und
  Cloud-Metadaten-Adressen ablehnt. Die Pruefung ist rein lexikalisch; sie loest
  kein DNS auf und verhindert daher kein DNS-Rebinding.
- **TLS:** Die Runtime-API stellt unverschluesseltes HTTP bereit. Terminieren Sie
  TLS in einem Reverse-Proxy vor `symbi up`. Der OPA-Client lehnt entfernten
  Klartext ab, wie oben beschrieben.

---

## Kryptographie

| Verwendung | Algorithmus |
|------------|-------------|
| Geschuetzte Lauf-Journale | Ed25519-Signaturen ueber einer SHA-256-Hash-Kette |
| Lokale Inter-Agent-Nachrichten | Ed25519-Signaturen, ein Schluessel pro Bus; nicht verschluesselt |
| Skill-Signaturen, SchemaPin, AgentPin | ECDSA P-256 mit SHA-256 (ES256) |
| Gespeicherte API-Schluessel | Argon2-Hashes |
| Release-Artefakte | Schluessellose Sigstore-cosign-Signaturen; siehe [Release-Verifikation](/release-verification) |

Runtime-Schluessel stammen aus einer Umgebungsvariable, einer Datei oder dem
Schluesselbund des Betriebssystems. Secrets koennen auch aus HashiCorp Vault oder
OpenBao stammen. Das Feature `fips` leitet kryptographische Operationen ueber
`aws-lc-rs` im FIPS-Modus.

---

## Deployment

### Produktionsmodus

Setzen Sie `SYMBIONT_ENV=production` fuer Produktions-Deployments. Unbekannte
Werte werden abgelehnt, statt als Entwicklung behandelt zu werden. Der
Produktionsmodus lehnt unter anderem Folgendes ab:

- Ausfuehrung auf dem Entwicklungs-Host (`none`)
- Docker-Bridge-Netzwerk und Landlock mit `require_network = false`
- Das Deaktivieren der MCP-Schema-Verifikation

### Umgebungsvariablen

| Variable | Wirkung |
|----------|---------|
| `SYMBIONT_ENV` | `production`/`prod`, `staging`, `development` (Standard) oder `test` |
| `SYMBIONT_ALLOW_UNISOLATED` | `1` erlaubt die Stufe `none` ausserhalb der Produktion |
| `SYMBI_INSECURE_ALLOW_ALL` | `1` aktiviert den permissiven Richtlinienmodus (nur Entwicklung) |
| `SYMBIONT_REQUIRE_APPROVAL_TOOLS` | Kommagetrennte Werkzeugnamen, die in `symbi up` eine menschliche Genehmigung benoetigen |
| `SYMBIONT_OPA_URL`, `SYMBIONT_OPA_AUTH_TOKEN`, `SYMBIONT_OPA_ALLOW_INSECURE` | Adresse des OPA-Backends, Bearer-Token und auf Loopback beschraenkte Klartext-Ausnahme |
| `SYMBIONT_SANDBOX_SUPERVISOR`, `SYMBIONT_SANDBOX_STATE_DIR` | Binary des Sandbox-Supervisors und gemeinsames Zustandsverzeichnis |
| `SYMBIONT_API_TOKEN` | Altes Runtime-API-Token; veraltet, stattdessen `--api-keys-file` verwenden |

### Container-Image

Das veroeffentlichte Image basiert auf `debian:bookworm-slim`, installiert
`/usr/local/bin/symbi` und laeuft als unprivilegierter Benutzer `symbi`. Tags und
Compose-Beispiele finden Sie unter [Docker](/docker).

---

## Meldung von Schwachstellen und Support

Melden Sie Schwachstellen vertraulich an security@thirdkey.ai, nicht in einem
oeffentlichen Issue. 3.0.x erhaelt Sicherheitskorrekturen. 2.0.x erhaelt bis zum
2027-01-31 kritische Korrekturen am eigenen Code von Symbiont. Antwortzeiten und
Offenlegungsrichtlinie finden Sie in
[SECURITY.md](https://github.com/ThirdKeyAI/Symbiont/blob/main/SECURITY.md); wie
Sie die Herkunft eines Binaries pruefen, beschreibt die
[Release-Verifikation](/release-verification).

---

## Nicht implementiert

Die Runtime bietet derzeit **nicht**:

- HSM-gestuetzte Schluessel, Schluesselrotation oder verschluesselte Inter-Agent-Nachrichten
- TLS-Terminierung, Mutual TLS oder Zertifikat-Pinning in der Runtime-API
- Automatisierte Erkennung, Klassifizierung oder Behandlung von Vorfaellen
- KI-Ueberpruefung des Werkzeugverhaltens vor der Verwendung
- Post-Quantum-Kryptographie

---

## Naechste Schritte

- **[Sicherheitskontrollen und Nachweise](/security/)**: der Kontrollkatalog
- **[Eindaemmungs-Leitfaden](/containment-branch-guide)**: welche Pfade jede Grenze abdeckt
- **[Runtime-Architektur](/runtime-architecture)**: wie die Komponenten zusammenpassen
- **[Beitraege](/contributing)**: Richtlinien fuer die Sicherheitsentwicklung
