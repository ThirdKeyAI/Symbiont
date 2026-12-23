# Modelo de Seguridad

Como Symbiont contiene las acciones de los agentes, decide cuales pueden ejecutarse y
registra lo sucedido.

## Otros idiomas



---

## Descripcion General

Esta pagina describe los controles que implementa el runtime 3.0. El
[catalogo de controles de seguridad](/security/) asocia cada control con su codigo y
sus pruebas, y separa la implementacion de la evidencia de validacion conservada. La
[guia de contencion](/containment-branch-guide) enumera que puntos de entrada usan cada
frontera y que debe proporcionar cada despliegue. Un control descrito aqui se aplica
unicamente a las rutas que enumeran esas paginas.

### Supuestos de confianza

Se confia en los administradores del runtime y del host. Los controles que siguen
restringen a los agentes, la salida de los modelos, las herramientas y el contenido que
leen. No protegen contra quien pueda modificar el binario del runtime, su
configuracion o el host.

### Principios

- **Fallo cerrado:** la ausencia de una politica, un verificador, una superficie de
  aprobacion o un almacen de auditoria deniega la accion en lugar de permitirla.
- **Privilegio minimo:** los sandboxes arrancan sin acceso a la red ni montajes del
  host, y cada herramienta recibe unicamente los archivos y credenciales que se
  conceden a su invocacion.
- **Autorizacion exacta:** las decisiones de politica y de aprobacion se vinculan a la
  llamada preparada que se va a ejecutar, no a un nombre de herramienta ni a una
  descripcion de ella.
- **Evidencia antes que afirmaciones:** las ejecuciones cubiertas escriben un diario
  firmado y encadenado por hash que puede verificarse despues.

---

## Sandboxing

Los comandos, los parsers, los servidores MCP stdio y los workers de CLI administrada
se ejecutan en un sandbox elegido por configuracion. Seleccione uno por agente en el
DSL con `with sandbox = "..." { }`, o establezca un valor predeterminado del proyecto
con `[sandbox] tier = "..."` en `symbiont.toml`. El runtime no elige el nivel
evaluando el riesgo.

| Nivel | Nombre de configuracion | Frontera | Notas |
|-------|-------------------------|----------|-------|
| Host de desarrollo | `none` (`tier0`) | Ninguna | Requiere `SYMBIONT_ALLOW_UNISOLATED=1`; se rechaza en produccion |
| Landlock | `landlock` | Control de acceso del kernel sobre un proceso nativo | Solo Linux; sin demonio |
| Nivel 1 | `docker` (`tier1`) | Contenedor | Predeterminado |
| Nivel 2 | `gvisor` (`tier2`) | Contenedor sobre el kernel en espacio de usuario de gVisor | Requiere `runsc` |
| Nivel 3 | `firecracker` (`tier3`) | microVM KVM | Requiere un kernel y una imagen rootfs |
| Alojado | `e2b` | Ninguna en este host | No disponible; vea mas abajo |

Todos los niveles en el host vienen incluidos en el runtime de codigo abierto. Cuales
puede ejecutar un host depende de su sistema operativo; consulte la
[compatibilidad de plataformas](/getting-started#platform-support).

> El aislamiento fuerte es una base, no una venta adicional. Los niveles permanecen
> en el runtime de codigo abierto para que la comunidad pueda leer, auditar y
> reproducir la frontera de la que depende. La atestacion del invitado es el caso mas
> claro: una huella sobre fuentes que no se pueden leer no atestigua nada, por lo que
> el servicio invitado es de codigo abierto precisamente porque es un control de
> seguridad.

### Rutas protegidas del proyecto

Todos los niveles rechazan un montaje o una raiz que exponga la configuracion o el
almacenamiento de auditoria del propio proyecto: `symbiont.toml`, `toolclad.toml`,
`mcp-config.toml`, `scope`, `agents`, `tools`, `policies`, `.symbiont` y `.git`.
La comprobacion se ejecuta sobre rutas canonicas en ambas direcciones, de modo que
tambien se rechaza montar un directorio padre de una ruta protegida.

### Host de desarrollo (`none`)

`tier = "none"` ejecuta los comandos como procesos ordinarios del host. Proporciona
controles del ciclo de vida de los procesos, no contencion. Requiere
`SYMBIONT_ALLOW_UNISOLATED=1` y se rechaza siempre que `SYMBIONT_ENV=production`,
incluso con esa variable establecida.

<a id="landlock-daemon-free"></a>

### Landlock (workers nativos)

Se llama `landlock`, no lleva numero. Este backend opcional de Linux usa procesos
nativos y un supervisor delegado gestionado externamente. No necesita imagen de
contenedor ni demonio de contenedores. Docker sigue siendo el valor predeterminado.
Consulte [configuracion del servicio y migracion](/landlock-supervision).

**Configuracion:** Seleccione `with sandbox = "landlock"` por agente o defina
`[sandbox] tier = "landlock"` en `symbiont.toml`. Los agentes registrados por HTTP
y los programados deben seleccionarlo explicitamente; su valor predeterminado
sigue siendo Docker/Tier1.
Los techos de solo lectura y de escritura provienen de `[sandbox.roots]`, compartido
con los demas backends. `[sandbox.landlock]` contiene `abi_floor`, `require_network`,
los limites de memoria, CPU, PID, vida util y salida, ademas de su configuracion de
`supervisor`.
La ABI predeterminada y minima soportada ahora es la 6, aunque una configuracion
antigua fije un minimo inferior. Un minimo configurado mas alto sigue aplicandose. Se
requieren arquitecturas nativas little-endian x86_64 o aarch64 y un filtrado seccomp
operativo.

**Casos de uso:**
- Una estacion de trabajo o un escritorio donde ejecutar un demonio de contenedores
  por agente no es razonable
- Confinar el alcance en el sistema de archivos, los sockets y las senales salientes
  de un proceso local sin aprovisionar una imagen

**Caracteristicas de seguridad:**
- Confinamiento del sistema de archivos a las raices declaradas, aplicado por el kernel
- Los scopes de la ABI 6 de Landlock impiden enviar senales y conectar con sockets Unix
  abstractos de procesos fuera del dominio del worker. Las senales dentro del dominio
  siguen siendo utilizables.
- Con el valor predeterminado `require_network = true`, seccomp deniega los sockets
  nuevos, lo que cubre TCP, UDP y los sockets Unix con ruta. Los pares privados de
  sockets Unix de tipo **stream** siguen siendo utilizables. Los pares de datagramas se
  deniegan porque pueden enviar a sockets con ruta no relacionados. Las operaciones
  `io_uring` y las ABI de llamadas al sistema alternativas se rechazan para que no
  puedan eludir esta restriccion.
- `require_network = false` permite explicitamente sockets IPv4/IPv6 nuevos. No permite
  sockets Unix del host, otras familias de sockets, pares de datagramas ni `io_uring`.
  Esta opcion concede acceso a la red IP, incluido loopback; no es una lista de salida
  permitida.
- Una concesion base de lectura y ejecucion para los directorios de ejecutables y
  bibliotecas del sistema, necesaria antes de que pueda arrancar cualquier programa
  enlazado dinamicamente. No incluye ninguna ruta de escritura, nada bajo un directorio
  personal ni una concesion amplia sobre `/etc`.
- Los rulesets exigen aplicacion completa. El valor predeterminado del crate es de mejor
  esfuerzo, que ignora en silencio lo que el kernel no soporta; ese valor no se usa.
- Las reglas y el filtro de llamadas al sistema se construyen en el proceso padre sobre
  objetos del sistema de archivos ya abiertos. Reemplazar una raiz despues de la
  preparacion no puede redirigir su concesion. El proceso hijo instala las restricciones
  y marca los descriptores por encima de stderr como close-on-exec mediante llamadas al
  sistema en bruto. Las raices declaradas que falten hacen fallar la preparacion; las
  rutas opcionales del sistema que no existan pueden omitirse. Una instalacion fallida
  aborta el lanzamiento.
- Los descriptores adicionales heredados de archivos, sockets y rings se cierran en el
  exec. Stdin, stdout y stderr siguen siendo capacidades explicitas: quien use el SDK
  debe proporcionar unicamente los canales previstos. La ruta MCP que se distribuye usa
  pipes. Esto no revoca las capacidades que un operador pasa deliberadamente por stdio
  o concede mediante raices legibles.

**Migracion.** Los hosts con ABI 4 o 5 ahora fallan de forma cerrada; bajar `abi_floor`
no puede restaurar la frontera mas debil. Las cargas de trabajo que requieran servicios
Unix, pares de datagramas, `io_uring` o ejecutables de compatibilidad deben usar un
backend supervisado adecuado.
Los descriptores de auditoria incluyen la version 5 de la frontera, la admision compartida y la supervision por cgroup, el requisito de ABI efectivo,
los scopes de senales y sockets, la politica de sockets, el rechazo de rings y la politica de descriptores heredados.

**Cobertura actual.** Los agentes registrados por HTTP y los programados, MCP stdio,
los comandos oneshot gobernados, las instantaneas Git, la preparacion de archivos
declarados y los workers de CLI administrada usan este backend. Los PTY interactivos
siguen sin soporte. Seleccionar Landlock en una ruta no soportada falla en lugar de
cambiar a una ejecucion sin restricciones.

**Vida util de las concesiones.** Un dominio no puede relajarse una vez aplicado. El
proceso hijo de la CLI del SDK recibe su dominio una sola vez al lanzarse, incluido el
acceso de escritura a su directorio de trabajo. Las raices directas autorizan la
jerarquia configurada durante esa vida util; no capturan una instantanea del contenido
de los archivos ni restringen las escrituras a la publicacion de archivos nuevos. El
descubrimiento y las llamadas MCP sin archivos declarados limpian las raices del host
configuradas. Los workers MCP gobernados y los de CLI de bajo nivel del SDK conservan
reservas compartidas y duraderas de CPU, memoria y workers hasta que se elimina el
cgroup. Los cgroups delegados aplican los limites de recursos y detienen a los
descendientes incluso cuando salen del grupo de procesos. El gestor de servicios
independiente se encarga del fallo del supervisor y de la expiracion del watchdog. La
primitiva `PreparedDomain` en bruto solo aplica los controles de acceso del kernel y no
adquiere una concesion.

**Fallo cerrado.** La ABI de Landlock requerida y la arquitectura nativa se comprueban
antes de la autorizacion. Los fallos al construir o instalar el ruleset, incluido un
filtrado seccomp no disponible, abortan el lanzamiento antes de que arranque el
ejecutable del worker. No hay aplicacion parcial ni recurso a una ejecucion sin
restricciones en el host.

**Semantica de admision.** `SecurityTier` tiene un orden parcial. Landlock satisface
un requisito explicito de Landlock o un minimo sin aislamiento, pero no es comparable
con la ejecucion alojada ni con la escalera numerada Docker/gVisor/Firecracker. Asi un
worker nativo no satisface silenciosamente un requisito de contenedor o VM.

**Validacion.** `crates/runtime/tests/landlock_sandbox.rs` ejercita procesos hijo
realmente restringidos, incluidas raices de lectura y escritura reemplazadas y el acceso
legitimo a traves de los objetos originales, las restricciones de sockets y senales, los
descriptores heredados, la IPC privada de tipo stream, el acceso IP explicito y el
rechazo de ABI de llamadas al sistema alternativas.
`scripts/test-landlock-boundary.py --binary /path/to/symbi
--report /path/to/report.json` ejercita el despacho MCP firmado que se distribuye, la
salida util, las denegaciones de sistema de archivos, TCP, UDP, sockets Unix y senales,
la auditoria obligatoria y el rechazo en kernels no soportados con fixtures sinteticos
locales. Observadores protegidos comprueban de forma independiente los mensajes y las
senales entregados. Estas comprobaciones no establecen resistencia adaptativa al escape.
El script aparte `scripts/test-landlock-supervision.py` ejercita fallos reales del ciclo
de vida de los cgroups. Consulte el
[contrato de Landlock del kernel](https://docs.kernel.org/userspace-api/landlock.html).

### Nivel 1: Docker

Se configura en `[sandbox.docker]` en `symbiont.toml`. Los valores predeterminados son:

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

El runtime siempre aplica:

- Eliminacion de todas las capabilities de Linux, sin volver a anadir ninguna, y
  `no-new-privileges`
- Un usuario numerico no root; se rechazan root y los usuarios no numericos
- Limites de procesos, archivos abiertos, volcados de memoria y tamano de archivo
- Espacios de nombres IPC y cgroup privados
- Eliminacion del contenedor despues de cada ejecucion

`network_mode` solo acepta `none` o `bridge`. Se rechazan los espacios de nombres del
host y compartidos, y `bridge` se rechaza en produccion. Los agentes que necesiten
hacer solicitudes salientes usan en su lugar herramientas HTTP gobernadas; vea las
[capacidades salientes](/outbound-capabilities). `extra_flags` solo acepta
`--label=value`. Consulte [contencion con Docker](/docker-containment) para el contrato
completo.

### Nivel 2: gVisor

gVisor ejecuta el nivel Docker bajo el runtime OCI `runsc`, que intercepta las llamadas
al sistema del contenedor en un kernel en espacio de usuario. La superficie de ataque
del kernel del host se reduce en consecuencia; el endurecimiento de Docker descrito
arriba sigue aplicandose.

```toml
[sandbox.gvisor]
runtime_name = "runsc"   # registered Docker runtime name
runsc_binary = "runsc"   # binary used for the preflight check

[sandbox.gvisor.docker]
# The same keys as [sandbox.docker]
```

**Prerrequisitos:** Instale [`runsc`](https://gvisor.dev/docs/user_guide/install/)
y registrelo como runtime de Docker en `/etc/docker/daemon.json`. `symbi doctor`
reporta si `runsc` es alcanzable.

### Nivel 3: Firecracker

**Casos de Uso:**
- Cargas de trabajo de maximo aislamiento (codigo no confiable, multi-inquilino, datos regulados)
- Cuando la granularidad del filtro de syscalls (gVisor) es insuficiente y se requiere una frontera de kernel real
- Ciclo de vida de VM por ejecucion para una contencion mas fuerte del radio de impacto

**Caracteristicas de Seguridad:**
- Virtualizacion por hardware via KVM
- microVM por ejecucion con kernel + rootfs proporcionados por el operador
- Sistema de archivos raiz de solo lectura; se rechaza un rootfs con escritura
- Sin superficie de kernel compartida con el host
- **Atestacion del invitado:** el handshake verifica la version del protocolo y una
  huella de las fuentes del servicio invitado, y rechaza una imagen obsoleta o que no
  coincide antes de enviar cualquier comando
- **Propiedad independiente del VMM:** un supervisor externo al bucle de razonamiento
  posee el ciclo de vida de la VM, por lo que una VM no puede sobrevivir a su
  supervisor, y una VM huerfana se recupera contra una identidad de proceso
  verificada en lugar de un PID reutilizable
- **Carga de trabajo invitada sin privilegios:** los comandos se ejecutan como
  usuario invitado no root con `no_new_privs` y limites explicitos de procesos y
  descriptores de archivo

**Configuracion:** `[sandbox.firecracker]` en `symbiont.toml`:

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

**Prerrequisitos:** El operador debe proporcionar (a) una imagen de kernel compatible con Firecracker y (b) una imagen de sistema de archivos raiz con el servicio invitado compilado correspondiente. **Consulte [`docs/firecracker-setup.md`](/firecracker-setup) para una guia rapida paso a paso, el contrato de init dentro de la VM y una lista de verificacion de endurecimiento.** `symbi doctor` reporta si el binario `firecracker` es alcanzable.

Una vez que tenga ambos artefactos, genere el esqueleto de un proyecto tier3 con:

```bash
symbi init --profile assistant --sandbox tier3 \
  --firecracker-kernel /var/lib/firecracker/vmlinux \
  --firecracker-rootfs /var/lib/firecracker/rootfs.ext4
```

`symbi init` valida que ambos archivos existan antes de escribir `symbiont.toml`, de modo que las configuraciones erroneas afloran en tiempo de scaffolding y no en la primera ejecucion del agente.

### Ejecucion alojada: E2B

El DSL y la configuracion aceptan `e2b`, pero la ejecucion gobernada lo rechaza con
"hosted command transport is unavailable". No hay recurso al host como alternativa. En
el orden de admision, la ejecucion alojada no satisface ni un requisito de aislamiento
del host ni uno de Landlock (`SecurityTier::satisfies`).

---

## Aplicacion de Politicas

Cada accion que propone el bucle de razonamiento pasa por una compuerta de politicas
antes de ejecutarse. Las politicas en linea del DSL, las politicas Cedar y cualquier
aprobacion humana requerida deben permitir todas ellas un efecto.

### Fallo cerrado por defecto

El bucle de razonamiento es **fail-closed** por defecto. Sin ningun backend de
politicas configurado, `DefaultPolicyGate::new()` deniega cada accion `ToolCall` y
`Delegate` con el motivo `"No policy gate configured (DefaultPolicyGate::new is
fail-closed; wire OpaPolicyGateBridge or pass --insecure-allow-all)"`. Las acciones
`Respond` siguen permitidas para que el agente aun pueda responder con texto.

Unicamente para desarrollo local, el modo permisivo permite todas las acciones:

- `symbi up --insecure-allow-all`, o
- `SYMBI_INSECURE_ALLOW_ALL=1` para `symbi up` y `symbi run`.

El runtime imprime un banner de advertencia al arrancar y registra cada accion evaluada
en este modo. Las ejecuciones de [mejora gobernada](/governed-improvements) lo
rechazan.

<a id="cedar-policy-engine"></a>

### Politicas Cedar

[Cedar](https://www.cedarpolicy.com/) es el backend de politicas predeterminado y se
incluye en todos los binarios publicados. `symbi up` y `symbi run` cargan
`policies/*.cedar` al arranque en un `CedarPolicyGate` que deniega por defecto. Si no
hay archivos de politica, recurren al valor fail-closed descrito arriba.

Las solicitudes usan estos nombres:

| Elemento | Forma |
|----------|-------|
| Principal | `Agent::"<agent-id>"` (el UUID del agente) |
| Respuesta de texto | `Action::"respond"` |
| Llamada a herramienta | `Action::"tool_call::<tool-name>"` |
| Delegacion | `Action::"delegate::<target-agent>"` |

Por ejemplo, para impedir que cualquier agente delegue a `billing`:

```cedar
forbid(
    principal,
    action == Action::"delegate::billing",
    resource
);
```

Pruebe una decision sin ejecutar un agente con `symbi policy evaluate`, que lee un
evento de llamada a herramienta y reporta permitir o denegar para un directorio de
politicas.
Quienes usen la biblioteca pueden quitar Cedar de `symbi-runtime` con
`--no-default-features`; el binario `symbi` siempre lo incluye.

Quienes usen el SDK pueden conectar `CedarPolicyGate` directamente:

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

### Alcance de politicas por superficie

Los puntos de entrada no comparten un modelo de amenazas: `symbi run` y el servidor de
entrada HTTP despachan llamadas reales a herramientas, `symbi shell` tiene sus propias
herramientas de edicion de archivos, y el coordinador de chat de `symbi up` no ejecuta
herramienta alguna. Por ello las politicas se aplican en capas:

- `policies/*.cedar`: **compartidas**, cargadas por la compuerta de todas las superficies.
- `policies/<surface>/*.cedar`: cargadas **solo** por la superficie que nombran.

Los nombres de superficie son `run`, `coordinator`, `http-input`, `managed-cli`, `eval`,
`shell`, `scheduler` y `mcp-server`. `symbi up` construye una compuerta por superficie,
de modo que un permiso para agentes de webhook desatendidos no alcanza la ruta de chat
del operador.
Comparten una unica cola de escalado, para que las acciones retenidas lleguen a los
mismos aprobadores.

Reserve el directorio plano para las reglas que se apliquen en todas partes y coloque
todo lo especifico de herramientas bajo su superficie. Mode B lee
`policies/managed-cli/`, no `policies/run/`: una politica en el directorio equivocado
no se carga en ninguna parte y se ve igual que no tener ninguna politica. Cuando una
compuerta recae en fail-closed, el log nombra los dos directorios en los que busco.

### Politicas de efectos en linea

Las definiciones de agentes pueden llevar bloques `policy` que restringen los efectos
independientemente de Cedar. El runtime aplica un subconjunto fijo: reglas `allow` y
`deny` cuyos selectores son cadenas literales, arreglos de cadenas o booleanos. Las
reglas no soportadas, incluidas `require:` y `audit:`, hacen fallar la invocacion antes
de cualquier llamada al proveedor.

```symbi
policy shared {
    deny: ["shell", "delegate::untrusted"]
}
```

Consulte las [politicas de efectos en linea](/inline-policies) para ver las reglas
soportadas y los puntos de entrada que las aplican.

### Transporte del backend OPA

Al usar `OpaPolicyGateBridge` con `SYMBIONT_OPA_URL`, el cliente **rechaza HTTP en
texto plano hacia un host no-loopback** y falla en cerrado (deniega), porque de lo
contrario un atacante en la ruta podria falsificar una decision `allow`. El texto plano
solo se permite para loopback (un sidecar OPA local) o cuando
`SYMBIONT_OPA_ALLOW_INSECURE=1` esta establecido (solo pruebas locales). Establezca
`SYMBIONT_OPA_AUTH_TOKEN` para enviar un token bearer con cada consulta de
autorizacion.
Use `https://` para cualquier endpoint OPA remoto.

### Comunicacion inter-agente

`CommunicationPolicyGate` evalua cada llamada a `ask`, `delegate`, `send_to`,
`parallel` y `race` antes de que se ejecute.

- **Condiciones:** `SenderIs(agent)`, `RecipientIs(agent)`, `Always`, y compuestas
  `All`/`Any`
- **Efectos:** `Allow` o `Deny { reason }`
- **Prioridad:** las reglas se evaluan de mayor a menor prioridad; la primera
  coincidencia gana
- **Por defecto:** denegar. Solo el servidor REPL de desarrollo opta por una compuerta
  permisiva.

Una denegacion se devuelve al agente que llama como un error sobre el que puede
razonar.

Los mensajes del bus local se firman con Ed25519, usando una clave por instancia del
bus. **No se cifran**: la carga util viaja en texto plano dentro del proceso. Los
mensajes del bus remoto llevan JWT de AgentPin para identificar al agente emisor.

---

## Aprobacion Humana

Algunas llamadas no deben ejecutarse hasta que una persona apruebe esa llamada exacta.
Una llamada necesita aprobacion cuando su manifiesto ToolClad requiere aprobacion
humana, o cuando su nombre de herramienta figura en `SYMBIONT_REQUIRE_APPROVAL_TOOLS`
(separado por comas, lo lee `symbi up`).

1. La compuerta retiene la llamada en la cola de escalado compartida con un unico plazo.
2. Una superficie de aprobacion muestra la solicitud completa. Una solicitud expirada no
   puede aprobarse y no permite ningun efecto.
3. La aprobacion emite un recibo exacto y de un solo uso vinculado a la llamada
   preparada, el principal, la sesion y el contexto de confianza. La evaluacion de
   politicas, la comprobacion del recibo y el registro de auditoria obligatorio previo
   al efecto siguen ejecutandose antes del despacho.

Las superficies de aprobacion son:

- `symbi run --approval-terminal [--approval-timeout SECONDS]`, que lee la respuesta
  desde la terminal de control, nunca desde un pipe ni desde el stdin de un worker
- El panel Gate de `symbi-shell` (Ctrl+G)
- La API de aprobacion autenticada del runtime

Sin una de ellas, las llamadas que requieren aprobacion fallan cerradas. El registro de
auditoria identifica al aprobador como la cuenta del sistema operativo del operador
local del runtime; no verifica a una persona individual. Consulte el
[ciclo de vida de las aprobaciones](/approval-lifecycle) y las
[llamadas preparadas](/prepared-calls).

El crate aparte `symbi-approval-relay` es una biblioteca independiente que pone a
competir un prompt de terminal con Slack y acepta lo que responda primero. Censura los
argumentos y mantiene un log sin proteccion. El runtime no lo usa, y no anade ninguna
comprobacion por un segundo canal.

---

## Auditoria

### Diario de ejecucion protegido

El `symbi run` ordinario y el administrado, las solicitudes de razonamiento HTTP, las
ejecuciones ORGA programadas, la ruta MCP `invoke_agent`, el chat del coordinador y las
respuestas en plataformas de chat escriben un diario protegido en
`.symbiont/governed/`. Cada registro se firma con Ed25519, se anexa de forma duradera y
se encadena por hash, y los registros vinculados a una invocacion llevan su ID de
ejecucion. La CLI imprime el ID de ejecucion, la ruta del diario y la clave publica
antes de la inferencia.
Si no se puede abrir el diario o no se puede escribir un registro obligatorio, la
ejecucion se detiene antes de producir mas efectos.

Verifique mas tarde una ejecucion con la clave publica y el ID de ejecucion que haya
conservado:

```bash
symbi audit inspect .symbiont/governed/<journal> --public-key <HEX> --run-id <UUID>
```

Reporta los desenlaces incompletos o desconocidos sin reproducir ningun trabajo. Los
diarios protegidos requieren actualmente Unix. Consulte la
[auditoria de ejecuciones](/run-audit) para conocer el formato, la custodia de claves y
los limites de cobertura.

El `ReasoningLoopRunner::builder()` del SDK requiere un diario explicito.
`BufferedJournal` es solo para pruebas y visualizacion y no ofrece durabilidad.

### Otros registros firmados

- La cadena de auditoria del critico (`reasoning/critic_audit.rs`) es un tipo de
  biblioteca firmado y encadenado por hash que los puntos de entrada distribuidos no
  usan.
- Las transcripciones de sesion se firman y se encadenan por hash, pero necesitan la
  feature `session`, desactivada por defecto.

---

## Autenticacion de la API del Runtime

`symbi up --api-keys-file PATH` protege `/api/v1/*` con un almacen de claves. Cree
claves con `symbi api-key create KEY_ID --file PATH`. El comando imprime la clave una
sola vez, y unicamente su hash Argon2 se escribe en el archivo, un almacen JSON que se
mantiene con modo `0600`. El antiguo `SYMBIONT_API_TOKEN` unico sigue funcionando, pero
esta obsoleto y registra una advertencia.

---

## Seguridad de Herramientas

Symbiont ofrece dos capas complementarias de seguridad de herramientas:

- **SchemaPin**: verificacion criptografica de los esquemas de herramientas MCP (identidad e integridad)
- **[ToolClad](/toolclad)**: contratos declarativos de herramientas con validacion de argumentos, aplicacion del alcance, prevencion de inyecciones y generacion de politicas Cedar

ToolClad gobierna *como* se ejecutan las herramientas (validacion de entradas, limites de alcance, captura de evidencia). SchemaPin gobierna *si* se confia en la identidad de una herramienta (verificacion de firmas, fijacion de claves).

### Verificacion con SchemaPin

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

La verificacion de esquemas MCP se **aplica por defecto**
(`enforce_mcp_verification = true`), incluido el `call_tool` del SDK. Una clave ausente
o un esquema sin firmar bloquean la invocacion. Una entrada de servidor puede
aprovisionar su clave con `public_key_pem`; de lo contrario, la clave se fija en el
almacen de claves local en el primer uso (TOFU). El desarrollo local puede
desactivarlo con `ToolCladExecutor::with_mcp_verification(false)`; produccion rechaza
esa desactivacion.
Consulte [herramientas MCP](/mcp-tools#verification-and-local-development).

La verificacion es puramente criptografica. No revisa lo que hace una herramienta.

Por separado, `symbi schemapin pin` y `symbi schemapin verify` fijan y comprueban el
hash de la entrada de cada servidor MCP en `.mcp.json`, para usarse en hooks de inicio
de sesion.

### Broker de Blob gobernado

La integracion con [Blob](/mcp-tools#blob-task-handoffs) expone unicamente las cinco
herramientas de almacenamiento de Blob a traves de una conexion, propiedad del runtime,
con un demonio local. El runtime fija el endpoint y el token con alcance limitado antes
de la autorizacion Cedar y verifica la firma SchemaPin de Blob; esta verificacion no
puede desactivarse. Ninguna credencial del demonio, montaje de locker ni proceso del
host llega a un worker en sandbox. El contenido almacenado sigue siendo entrada no
confiable.

### HTTP saliente

Las herramientas HTTP gobernadas solo acceden a la red mediante
[capacidades salientes](/outbound-capabilities) propiedad del operador, que vinculan
cada herramienta a una operacion, un destino, una fuente de credenciales y una vida
util con nombre.

---

## Escaner de Habilidades ClawHavoc

El escaner ClawHavoc proporciona defensa a nivel de contenido para las habilidades de agentes. Los archivos de texto reconocidos se escanean antes de cargarse. Los hallazgos Criticos o Altos hacen fallar el escaneo. Los fallos de descubrimiento o lectura, los enlaces, los archivos especiales y las violaciones de limites tambien hacen fallar el escaneo; un escaneo parcial nunca se reporta como limpio.

El escaneo de contenido esta activado por defecto y es opcional mediante `SkillsConfig::scan_enabled`.
Quienes usen la biblioteca deben aplicar los estados de escaneo y de firma de `LoadedSkill`.
La verificacion se aplica al paquete capturado; no hace inmutables las lecturas o
ejecuciones posteriores desde el directorio original.

### Lecturas confinadas y verificacion de firmas

La carga y el escaneo de habilidades conservan manejadores de directorio y rechazan los
enlaces dentro del paquete. El cargador escanea el texto de instrucciones capturado que
devuelve, por lo que reemplazar `SKILL.md` despues de leerlo no puede sustituirlo por
instrucciones sin escanear. Se rechazan las raices de habilidades que sean enlaces
simbolicos; los alias de confianza en rutas padre se resuelven en el momento de la
seleccion.

La verificacion de firmas crea primero una instantanea privada limitada a 1,000
archivos, 20 niveles de directorio, 16 MiB por archivo y 64 MiB en total. Esto incluye
los recursos binarios y el archivo de firma. Los paquetes sobredimensionados o con
enlaces se rechazan antes de la verificacion criptografica. Las firmas usan ahora el
sobre `symbi-skill-v2`; las antiguas firmas solo de la raiz se rechazan y deben volver
a firmarse con `symbi skills sign DIR --key KEY.pem --domain publisher.example`.

`verify_skill_with_discovery(path, discovery, expected_domain)` requiere una autoridad
DNS explicita y de confianza, y un documento de descubrimiento obtenido a traves de esa
autoridad. Comprueba el dominio declarado por la firma y deriva el nombre, el hash del
contenido, el manifiesto y el identificador de clave a partir del contenido capturado y
de la clave de confianza. El sobre firmado vincula el formato, el dominio normalizado,
el nombre, el identificador de clave, la marca de tiempo de la firma y el manifiesto
completo ordenado. Cada entrada del manifiesto calcula el hash del contenido del archivo
por separado de su ruta, lo que evita limites ambiguos entre ruta y contenido.
La marca de tiempo es una afirmacion del publicador, no una evidencia temporal de
confianza. Los pins en cache identifican claves; no verifican el contenido actual. Los
cargadores sin documento de descubrimiento reportan el contenido firmado como no
verificado. `symbi skills verify` sale con un codigo distinto de cero ante cualquier
fallo de verificacion o descubrimiento, y `symbi skills scan` sale con un codigo
distinto de cero ante escaneos incompletos.

El sobre es un arreglo JSON compacto en UTF-8 en este orden: formato, dominio, nombre,
identificador de clave, marca de tiempo y un objeto ordenado lexicograficamente que
asocia rutas UTF-8 portables separadas por barras con digests de contenido
`sha256:HEX`. Unicamente se excluye el archivo `.schemapin.sig` de la raiz. La carga
util se firma con ECDSA P-256 y SHA-256; `.schemapin.sig` conserva los nombres de los
campos de metadatos, con `schemapin_version = "symbi-skill-v2"` y
`skill_hash = SHA256(payload)`.
Los consumidores deben soportar este formato; los verificadores de habilidades SchemaPin
antiguos no pueden verificarlo. Las firmas de esquemas de herramientas y los documentos
de descubrimiento conservan sus protocolos existentes. `scripts/resign_skill.sh`
requiere el ejecutable actualizado y comprueba la identidad del publicador antes de
reemplazar la firma publicada.

### Modelo de Severidad

| Nivel | Accion | Descripcion |
|-------|--------|-------------|
| **Critico** | Fallar escaneo | Patrones de explotacion activa (shells inversos, inyeccion de codigo) |
| **Alto** | Fallar escaneo | Robo de credenciales, escalada de privilegios, inyeccion de procesos |
| **Medio** | Advertir | Sospechoso pero potencialmente legitimo (descargadores, symlinks) |
| **Advertencia** | Advertir | Indicadores de bajo riesgo (referencias a archivos env, chmod) |
| **Info** | Registrar | Hallazgos informativos |

### Categorias de Deteccion (40 Reglas)

**Reglas de Defensa Originales (10)**
- `pipe-to-shell`, `wget-pipe-to-shell` — Ejecucion remota de codigo via descargas canalizadas
- `eval-with-fetch`, `fetch-with-eval` — Inyeccion de codigo via eval + red
- `base64-decode-exec` — Ejecucion ofuscada via decodificacion base64
- `soul-md-modification`, `memory-md-modification` — Manipulacion de identidad
- `rm-rf-pattern` — Operaciones destructivas del sistema de archivos
- `env-file-reference`, `chmod-777` — Acceso a archivos sensibles, permisos de escritura mundial

**Shells Inversos (7)** — Severidad critica
- `reverse-shell-bash`, `reverse-shell-nc`, `reverse-shell-ncat`, `reverse-shell-mkfifo`, `reverse-shell-python`, `reverse-shell-perl`, `reverse-shell-ruby`

**Recoleccion de Credenciales (6)** — Severidad alta
- `credential-ssh-keys`, `credential-aws`, `credential-cloud-config`, `credential-browser-cookies`, `credential-keychain`, `credential-etc-shadow`

**Exfiltracion de Red (3)** — Severidad alta
- `exfil-dns-tunnel`, `exfil-dev-tcp`, `exfil-nc-outbound`

**Inyeccion de Procesos (4)** — Severidad critica
- `injection-ptrace`, `injection-ld-preload`, `injection-proc-mem`, `injection-gdb-attach`

**Escalada de Privilegios (5)** — Severidad alta
- `privesc-sudo`, `privesc-setuid`, `privesc-setcap`, `privesc-chown-root`, `privesc-nsenter`

**Symlink / Travesia de Ruta (2)** — Severidad media
- `symlink-escape`, `path-traversal-deep`

**Cadenas de Descarga (3)** — Severidad media
- `downloader-curl-save`, `downloader-wget-save`, `downloader-chmod-exec`

### Lista Blanca de Ejecutables

El tipo de regla `AllowedExecutablesOnly` restringe que ejecutables puede invocar una habilidad de agente:

```rust
// Only allow these executables — everything else is blocked
ScanRule::AllowedExecutablesOnly(vec![
    "python3".into(),
    "node".into(),
    "cargo".into(),
])
```

### Reglas personalizadas

Anada reglas junto a las predeterminadas de ClawHavoc con `SkillScanner::with_custom_rules`:

```rust
let scanner = SkillScanner::with_custom_rules(vec![
    ScanRule::DenyContentPattern(r"internal\.corp\.example\.com".into()),
    ScanRule::DenyFileReference(".env.production".into()),
    ScanRule::DenyShellPattern(r"curl[^|]*\|\s*sh".into()),
]);
```

Los hallazgos de `DenyContentPattern` y `DenyFileReference` tienen severidad de
Advertencia, por lo que se reportan pero no hacen fallar un escaneo. Los hallazgos de
`DenyShellPattern` son Criticos y si lo hacen fallar.

---

## Sanitizacion de Caracteres Invisibles (`symbi-invis-strip`)

`symbi-invis-strip` es un crate sin dependencias que elimina caracteres que se
renderizan como nada pero cambian el significado, un portador habitual de inyeccion de
prompts.

### Que elimina

- ASCII C0 (0x00–0x1F) y DEL (0x7F), excepto `\t` `\n` `\r`
- ASCII C1 (0x80–0x9F)
- Caracteres de ancho cero (ZWSP, ZWNJ, ZWJ)
- Overrides bidireccionales (LRO, RLO, PDF, LRE, RLE, LRI, RLI, FSI, PDI)
- Word joiner y el bloque de operadores invisibles
- Marcas de orden de bytes (BOM)
- Selectores de variacion (VS1–VS16 y VS17–VS256 suplementarios)
- Caracteres del bloque Unicode Tag (U+E0000–U+E007F)

### Donde se ejecuta

El runtime lo invoca en un solo lugar: los valores del tipo de argumento
`agent_summary` de ToolClad. Alli es una limpieza de mejor esfuerzo, no un control
del que dependa la seguridad.
La entrada de chat, las cargas utiles de webhook, los demas argumentos de herramientas y
el contenido de las habilidades no se limpian; para ellos confie en las politicas, la
validacion de argumentos y el escaner de habilidades.

La variante opcional `sanitize_field_with_markup` tambien elimina los comentarios HTML
`<!-- ... -->` y los bloques de codigo delimitados. Usela solo en campos donde el markup
oculto no tenga ningun uso legitimo.

---

## Linter de Politicas Cedar

`.github/scripts/lint-cedar-policies.py` revisa los archivos `.cedar` en busca de
politicas que *parecen* correctas pero contienen caracteres que cambian la decision.

- **Homoglifos** en los literales de accion y principal, como una `а` cirilica
  (U+0430) en lugar de una `a` latina. Los nombres de recursos no se comprueban.
- **Caracteres de control invisibles** dentro de identificadores, literales de cadena o
  entre tokens.

El workflow de CI `test` lo ejecuta en cada cambio. `scripts/pre-commit` ejecuta la
misma comprobacion localmente una vez que lo instala como hook de Git.

---

## Controles de Red

- **Sandboxes:** Docker y gVisor arrancan con `network_mode = "none"`; Landlock
  deniega los sockets nuevos por defecto (`require_network = true`). Produccion rechaza
  la red bridge de Docker y `require_network = false` en Landlock.
- **Las solicitudes salientes** pasan por las herramientas HTTP gobernadas y las
  [capacidades salientes](/outbound-capabilities).
- **Proteccion contra SSRF:** `net_guard` comprueba las URL procedentes de usuarios o
  manifiestos y rechaza los esquemas distintos de HTTP y las direcciones loopback,
  privadas, link-local y de metadatos de la nube. La comprobacion es lexica; no resuelve
  DNS, por lo que no detiene el DNS rebinding.
- **TLS:** la API del runtime sirve HTTP plano. Termine TLS en un proxy inverso delante
  de `symbi up`. El cliente OPA rechaza el texto plano remoto, como se describe arriba.

---

## Criptografia

| Uso | Algoritmo |
|-----|-----------|
| Diarios de ejecucion protegidos | Firmas Ed25519 sobre una cadena de hash SHA-256 |
| Mensajes inter-agente locales | Firmas Ed25519, una clave por bus; sin cifrado |
| Firmas de habilidades, SchemaPin, AgentPin | ECDSA P-256 con SHA-256 (ES256) |
| Claves de API en reposo | Hashes Argon2 |
| Artefactos de release | Firmas sin clave con Sigstore cosign; vea la [verificacion de releases](/release-verification) |

Las claves del runtime provienen de una variable de entorno, un archivo o el llavero del
sistema operativo.
Los secretos tambien pueden provenir de HashiCorp Vault u OpenBao. La feature `fips`
dirige las operaciones criptograficas a traves de `aws-lc-rs` en modo FIPS.

---

## Despliegue

### Modo produccion

Establezca `SYMBIONT_ENV=production` para los despliegues en produccion. Los valores
desconocidos se rechazan en lugar de tratarse como desarrollo. El modo produccion
rechaza, entre otras cosas:

- La ejecucion en el host de desarrollo (`none`)
- La red bridge de Docker y `require_network = false` en Landlock
- La desactivacion de la verificacion de esquemas MCP

### Variables de entorno

| Variable | Efecto |
|----------|--------|
| `SYMBIONT_ENV` | `production`/`prod`, `staging`, `development` (predeterminado) o `test` |
| `SYMBIONT_ALLOW_UNISOLATED` | `1` permite el nivel `none` fuera de produccion |
| `SYMBI_INSECURE_ALLOW_ALL` | `1` activa el modo de politicas permisivo (solo desarrollo) |
| `SYMBIONT_REQUIRE_APPROVAL_TOOLS` | Nombres de herramientas, separados por comas, que necesitan aprobacion humana en `symbi up` |
| `SYMBIONT_OPA_URL`, `SYMBIONT_OPA_AUTH_TOKEN`, `SYMBIONT_OPA_ALLOW_INSECURE` | Ubicacion del backend OPA, token bearer y excepcion de texto plano solo para loopback |
| `SYMBIONT_SANDBOX_SUPERVISOR`, `SYMBIONT_SANDBOX_STATE_DIR` | Binario del supervisor de sandbox y directorio de estado compartido |
| `SYMBIONT_API_TOKEN` | Token heredado de la API del runtime; obsoleto en favor de `--api-keys-file` |

### Imagen de contenedor

La imagen publicada se basa en `debian:bookworm-slim`, instala
`/usr/local/bin/symbi` y se ejecuta como el usuario sin privilegios `symbi`. Consulte
[Docker](/docker) para ver las etiquetas y los ejemplos de compose.

---

## Reporte de Vulnerabilidades y Soporte

Reporte las vulnerabilidades en privado a security@thirdkey.ai, no en un issue publico.
3.0.x recibe correcciones de seguridad. 2.0.x recibe correcciones criticas del codigo
propio de Symbiont hasta 2027-01-31. Consulte
[SECURITY.md](https://github.com/ThirdKeyAI/Symbiont/blob/main/SECURITY.md) para conocer
los tiempos de respuesta y la politica de divulgacion, y la
[verificacion de releases](/release-verification) para comprobar la procedencia de un
binario.

---

## No Implementado

El runtime **no** proporciona actualmente:

- Claves respaldadas por HSM, rotacion de claves ni mensajes inter-agente cifrados
- Terminacion TLS, TLS mutuo ni fijacion de certificados en la API del runtime
- Deteccion, clasificacion o respuesta automatizadas ante incidentes
- Revision por IA del comportamiento de las herramientas antes de su uso
- Criptografia post-cuantica

---

## Proximos Pasos

- **[Controles de seguridad y evidencia](/security/)**: el catalogo de controles
- **[Guia de contencion](/containment-branch-guide)**: que rutas cubre cada frontera
- **[Arquitectura del runtime](/runtime-architecture)**: como encajan los componentes
- **[Contribuir](/contributing)**: directrices de desarrollo de seguridad
