# Modelo de Segurança

Como o Symbiont contém as ações dos agentes, decide quais podem ser executadas e
registra o que aconteceu.

## Outros idiomas



---

## Visão Geral

Esta página descreve os controles que o runtime 3.0 implementa. O
[catálogo de controles de segurança](/security/) mapeia cada controle para o seu
código e seus testes e separa a implementação das evidências de validação
preservadas. O [guia de contenção](/containment-branch-guide) lista quais pontos de
entrada usam cada limite e o que cada implantação precisa fornecer. Um controle
descrito aqui se aplica apenas aos caminhos que essas páginas listam.

### Premissas de confiança

Os administradores do runtime e do host são considerados confiáveis. Os controles
abaixo restringem agentes, saídas de modelos, ferramentas e o conteúdo que eles
leem. Eles não protegem contra alguém que possa alterar o binário do runtime, a
configuração dele ou o host.

### Princípios

- **Falha fechada:** uma política, um verificador, uma superfície de aprovação ou
  um armazenamento de auditoria ausente nega a ação em vez de permiti-la.
- **Menor privilégio:** os sandboxes iniciam sem acesso à rede nem montagens do
  host, e cada ferramenta recebe apenas os arquivos e as credenciais concedidos à
  sua invocação.
- **Autorização exata:** as decisões de política e de aprovação são vinculadas à
  chamada preparada que será executada, não a um nome de ferramenta nem a uma
  descrição dela.
- **Evidência acima de alegações:** as execuções cobertas gravam um journal assinado
  e encadeado por hash que pode ser verificado posteriormente.

---

## Sandboxing

Comandos, parsers, servidores MCP stdio e workers de CLI gerenciada são executados
em um sandbox escolhido por configuração. Selecione um por agente na DSL com
`with sandbox = "..." { }`, ou defina um padrão de projeto com
`[sandbox] tier = "..."` em `symbiont.toml`. O runtime não escolhe uma camada com
base em avaliação de risco.

| Camada | Nome na configuração | Limite | Observações |
|------|-------------|----------|-------|
| Host de desenvolvimento | `none` (`tier0`) | Nenhum | Exige `SYMBIONT_ALLOW_UNISOLATED=1`; recusado em produção |
| Landlock | `landlock` | Controle de acesso do kernel sobre um processo nativo | Somente Linux; sem daemon |
| Camada 1 | `docker` (`tier1`) | Contêiner | Padrão |
| Camada 2 | `gvisor` (`tier2`) | Contêiner sobre o kernel em espaço de usuário do gVisor | Exige `runsc` |
| Camada 3 | `firecracker` (`tier3`) | microVM KVM | Exige um kernel e uma imagem de rootfs |
| Hospedada | `e2b` | Nenhum neste host | Indisponível; veja abaixo |

Todas as camadas no host são entregues no runtime de código aberto. Quais delas um
host pode executar depende do sistema operacional; consulte o
[suporte a plataformas](/getting-started#platform-support).

> Isolamento forte é uma base, não um upsell. As camadas permanecem no runtime de
> código aberto para que a comunidade possa ler, auditar e reproduzir o limite do
> qual depende. A atestação do convidado é o caso mais claro: uma impressão digital
> sobre fontes que você não pode ler não atesta nada, por isso o serviço convidado é
> de código aberto justamente por ser um controle de segurança.

### Caminhos de projeto protegidos

Todas as camadas recusam uma montagem ou raiz que exporia a própria configuração do
projeto ou o armazenamento de auditoria: `symbiont.toml`, `toolclad.toml`,
`mcp-config.toml`, `scope`, `agents`, `tools`, `policies`, `.symbiont` e `.git`.
A verificação é feita contra caminhos canônicos nas duas direções, de modo que
montar um diretório pai de um caminho protegido também é recusado.

### Host de desenvolvimento (`none`)

`tier = "none"` executa comandos como processos comuns do host. Ele fornece
controles de ciclo de vida de processos, não contenção. Exige
`SYMBIONT_ALLOW_UNISOLATED=1` e é recusado sempre que `SYMBIONT_ENV=production`,
mesmo com essa variável definida.

<a id="landlock-daemon-free"></a>

### Landlock (workers nativos)

Chamada de `landlock`, sem número. Este backend opcional do Linux usa processos
nativos e um supervisor delegado gerenciado externamente. Ele não precisa de
imagem nem de daemon de contêiner. O Docker continua sendo o padrão. Veja
[configuração e migração do serviço](/landlock-supervision).

**Configuração:** selecione `with sandbox = "landlock"` por agente ou defina
`[sandbox] tier = "landlock"` em `symbiont.toml`. Agentes registrados por HTTP e
agendados devem selecioná-lo explicitamente; o padrão continua Docker/Tier1. Os tetos de
somente leitura e de escrita vêm de `[sandbox.roots]`, compartilhado com os demais
backends. `[sandbox.landlock]` carrega `abi_floor`, `require_network`, os limites
de memória, CPU, PIDs, tempo de vida e saída, além da configuração de
`supervisor` dele. A ABI padrão e mínima suportada agora é a 6, mesmo quando uma
configuração antiga define um piso menor. Um piso configurado mais alto continua
valendo. São exigidos x86_64 ou aarch64 nativos little-endian e filtragem seccomp
funcional.

**Casos de uso:**
- Uma estação de trabalho ou desktop onde executar um daemon de contêiner por
  agente não é razoável
- Confinar o alcance de sistema de arquivos, os sockets e os sinais de saída de um
  processo local sem provisionar uma imagem

**Recursos de segurança:**
- Confinamento do sistema de arquivos às raízes declaradas, aplicado pelo kernel
- Os escopos da ABI 6 do Landlock impedem sinais e conexões a sockets Unix
  abstratos para processos fora do domínio do worker. Sinais dentro do domínio
  continuam utilizáveis.
- Com o padrão `require_network = true`, o seccomp nega novos sockets, cobrindo
  TCP, UDP e sockets Unix com pathname. Pares privados de sockets Unix de
  **stream** continuam utilizáveis. Pares de datagrama são negados porque podem
  enviar a sockets com pathname não relacionados. Operações `io_uring` e ABIs
  alternativas de syscall são recusadas para que não contornem essa restrição.
- `require_network = false` permite explicitamente novos sockets IPv4/IPv6. Ele
  não permite sockets Unix do host, outras famílias de socket, pares de datagrama
  nem `io_uring`. Essa opção concede acesso à rede IP, inclusive ao loopback; não
  é uma allowlist de egresso.
- Uma concessão básica de leitura/execução para os diretórios de executáveis e
  bibliotecas do sistema, necessária antes que qualquer programa com ligação
  dinâmica possa iniciar. Ela não carrega nenhum caminho de escrita, nada sob um
  diretório home e nenhuma concessão ampla de `/etc`.
- Os rulesets exigem aplicação integral. O padrão da crate é o de melhor esforço,
  que ignora silenciosamente o que o kernel não suporta; esse padrão não é usado.
- As regras e o filtro de syscalls são construídos no processo pai contra objetos
  de sistema de arquivos abertos. Substituir uma raiz após a preparação não
  consegue redirecionar a concessão dela. O filho instala as restrições e marca os
  descritores acima do stderr como close-on-exec usando syscalls brutas. Raízes
  declaradas ausentes fazem a preparação falhar; caminhos de sistema opcionais
  ausentes podem ser omitidos. Uma instalação malsucedida aborta o spawn.
- Descritores extras herdados de arquivos, sockets e rings são fechados no exec.
  Stdin, stdout e stderr permanecem capacidades explícitas: quem chama pelo SDK
  deve fornecer apenas os canais pretendidos. O caminho MCP entregue usa pipes.
  Isso não revoga capacidades que um operador repasse deliberadamente via stdio ou
  conceda através de raízes legíveis.

**Migração.** Hosts com ABI 4 ou 5 agora falham de forma fechada; baixar o
`abi_floor` não restaura o limite mais fraco. Cargas de trabalho que exigem
serviços Unix, pares de datagrama, `io_uring` ou executáveis de compatibilidade
precisam usar um backend supervisionado adequado. Os descritores de auditoria
incluem a versão 5 do limite, a admissão compartilhada e a supervisão por cgroup,
o requisito efetivo de ABI, os escopos de sinal/socket, a política de sockets, a
recusa de rings e a política de descritores herdados.

**Cobertura atual.** Agentes registrados por HTTP e agendados, MCP stdio, comandos
governados de execução única, snapshots Git, preparação de arquivos declarados e
workers de CLI gerenciada usam este backend. PTYs interativas continuam sem suporte.
Selecionar o Landlock em um caminho sem suporte falha, em vez de passar para a
execução irrestrita.

**Tempo de vida da concessão.** Um domínio não pode ser relaxado depois de
aplicado. O filho de CLI do SDK recebe o domínio dele uma vez, no spawn, incluindo
acesso de escrita ao próprio diretório de trabalho. As raízes diretas autorizam a
hierarquia configurada por esse tempo de vida; elas não tiram um snapshot do
conteúdo dos arquivos nem restringem as escritas à publicação de arquivos novos. A
descoberta e as chamadas MCP sem arquivos declarados limpam as raízes de host
configuradas. Os workers de MCP governado e de CLI de baixo nível do SDK mantêm
reservas duráveis e compartilhadas de CPU/memória/workers até a remoção do cgroup.
Os cgroups delegados aplicam os limites de recursos e param os descendentes mesmo
quando estes deixam o grupo de processos. O gerenciador de serviços independente
lida com a falha do supervisor e a expiração do watchdog. A primitiva bruta
`PreparedDomain` apenas aplica os controles de acesso do kernel e não adquire um
lease.

**Falha fechada.** A ABI Landlock exigida e a arquitetura nativa são verificadas
antes da autorização. Falhas na construção ou na instalação do ruleset, inclusive
a indisponibilidade da filtragem seccomp, abortam o spawn antes de o executável do
worker iniciar. Não há aplicação parcial nem fallback para execução irrestrita no
host.

**Semântica de admissão.** `SecurityTier` tem ordem parcial. Landlock satisfaz um
requisito explícito de Landlock ou um mínimo sem isolamento, mas é incomparável com
execução hospedada e com a escada numerada Docker/gVisor/Firecracker. Isso impede
que um worker nativo satisfaça silenciosamente um requisito de contêiner ou VM.

**Validação.** `crates/runtime/tests/landlock_sandbox.rs` exercita filhos
restritos reais, incluindo raízes de leitura/escrita substituídas e o acesso
legítimo através dos objetos originais, restrições de socket e de sinal,
descritores herdados, IPC privado por stream, acesso IP explícito e a recusa de
ABIs alternativas de syscall. O `scripts/test-landlock-boundary.py --binary
/path/to/symbi --report /path/to/report.json` exercita o dispatch MCP assinado tal
como entregue, a saída útil, as negações de sistema de arquivos/TCP/UDP/sockets
Unix e de sinais, a auditoria obrigatória e a recusa em kernels não suportados,
com fixtures sintéticas locais. Observadores protegidos verificam de forma
independente a entrega de mensagens e de sinais. Essas verificações não
estabelecem resistência adaptativa a escapes. O
`scripts/test-landlock-supervision.py`, à parte, exercita falhas reais no ciclo de
vida dos cgroups. Veja o
[contrato Landlock do kernel](https://docs.kernel.org/userspace-api/landlock.html).

### Camada 1: Docker

Configure em `[sandbox.docker]` no `symbiont.toml`. Os padrões são:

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

O runtime sempre aplica:

- Todas as capabilities do Linux removidas, nenhuma adicionada de volta, e
  `no-new-privileges`
- Um usuário numérico não root; root e usuários não numéricos são rejeitados
- Limites de processos, arquivos abertos, core dumps e tamanho de arquivo
- Namespaces privados de IPC e cgroup
- Remoção do contêiner após cada execução

`network_mode` aceita apenas `none` ou `bridge`. Namespaces do host e
compartilhados são recusados, e `bridge` é recusado em produção. Agentes que
precisam fazer requisições de saída usam ferramentas HTTP governadas; veja
[capacidades de saída](/outbound-capabilities). `extra_flags` aceita apenas
`--label=value`. Veja [contenção Docker](/docker-containment) para o contrato
completo.

### Camada 2: gVisor

O gVisor executa a camada Docker sob o runtime OCI `runsc`, que intercepta as
chamadas de sistema do contêiner em um kernel em espaço de usuário. A superfície de
ataque do kernel do host diminui na mesma medida; o hardening do Docker descrito
acima continua se aplicando.

```toml
[sandbox.gvisor]
runtime_name = "runsc"   # registered Docker runtime name
runsc_binary = "runsc"   # binary used for the preflight check

[sandbox.gvisor.docker]
# The same keys as [sandbox.docker]
```

**Pré-requisitos:** Instale o [`runsc`](https://gvisor.dev/docs/user_guide/install/)
e registre-o como runtime do Docker em `/etc/docker/daemon.json`. `symbi doctor`
informa se o `runsc` está acessível.

### Camada 3: Firecracker

**Casos de Uso:**
- Cargas de trabalho de mais alto isolamento (código não confiável, multi-tenant, dados regulamentados)
- Onde a granularidade do filtro de syscalls (gVisor) não é suficiente e um limite real de kernel é necessário
- Ciclo de vida de VM por execução para contenção mais forte do raio de impacto

**Recursos de Segurança:**
- Virtualização de hardware via KVM
- microVM por execução com kernel + rootfs fornecidos pelo operador
- Sistema de arquivos raiz somente leitura; um rootfs gravável é rejeitado
- Sem superfície de kernel compartilhada com o host
- **Atestação do convidado:** o handshake verifica a versão do protocolo e uma
  impressão digital das fontes do serviço convidado, e recusa uma imagem obsoleta ou
  incompatível antes de qualquer comando ser enviado
- **Propriedade independente do VMM:** um supervisor fora do loop de raciocínio
  detém o ciclo de vida da VM, de modo que uma VM não pode sobreviver ao seu
  supervisor, e uma VM órfã é recuperada contra uma identidade de processo
  verificada em vez de um PID reutilizável
- **Carga de trabalho convidada sem privilégios:** os comandos são executados como
  usuário convidado não root com `no_new_privs` e limites explícitos de processos e
  descritores de arquivo

**Configuração:** `[sandbox.firecracker]` em `symbiont.toml`:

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

**Pré-requisitos:** O operador deve fornecer (a) uma imagem de kernel compatível com Firecracker e (b) uma imagem de sistema de arquivos raiz com o serviço convidado compilado correspondente. **Veja [`docs/firecracker-setup.md`](/firecracker-setup) para um guia rápido passo a passo, o contrato de init dentro da VM e uma checklist de hardening.** `symbi doctor` reporta se o binário `firecracker` está acessível.

Uma vez que você tenha ambos os artefatos, faça scaffolding de um projeto tier3 com:

```bash
symbi init --profile assistant --sandbox tier3 \
  --firecracker-kernel /var/lib/firecracker/vmlinux \
  --firecracker-rootfs /var/lib/firecracker/rootfs.ext4
```

`symbi init` valida que ambos os arquivos existem antes de escrever `symbiont.toml`, de modo que configurações incorretas aparecem no momento do scaffold em vez da primeira execução do agente.

### Execução hospedada: E2B

A DSL e a configuração aceitam `e2b`, mas a execução governada o rejeita com
"hosted command transport is unavailable". Não há fallback para o host. Na ordem de
admissão, a execução hospedada não satisfaz nem um requisito de isolamento no host
nem um requisito de Landlock (`SecurityTier::satisfies`).

---

## Aplicação de Políticas

Toda ação que o loop de raciocínio propõe passa por um policy gate antes de ser
executada. Políticas DSL inline, políticas Cedar e qualquer aprovação humana exigida
precisam todas permitir um efeito.

### Padrão de falha fechada

O loop de raciocínio é de **falha fechada** por padrão. Sem nenhum backend de
políticas configurado, `DefaultPolicyGate::new()` nega toda ação `ToolCall` e
`Delegate` com o motivo `"No policy gate configured (DefaultPolicyGate::new is
fail-closed; wire OpaPolicyGateBridge or pass --insecure-allow-all)"`. Ações
`Respond` continuam permitidas para que o agente ainda possa responder em texto.

Somente para desenvolvimento local, o modo permissivo permite todas as ações:

- `symbi up --insecure-allow-all`, ou
- `SYMBI_INSECURE_ALLOW_ALL=1` para `symbi up` e `symbi run`.

O runtime imprime um banner de aviso na inicialização e registra toda ação avaliada
nesse modo. As execuções de [melhoria governada](/governed-improvements) o recusam.

<a id="cedar-policy-engine"></a>

### Políticas Cedar

[Cedar](https://www.cedarpolicy.com/) é o backend de políticas padrão e está
incluído em todos os binários publicados. `symbi up` e `symbi run` carregam
`policies/*.cedar` na inicialização em um `CedarPolicyGate` que nega por padrão. Sem
arquivos de política presentes, eles recorrem ao padrão de falha fechada descrito
acima.

As requisições usam estes nomes:

| Elemento | Formato |
|---------|------|
| Principal | `Agent::"<agent-id>"` (o UUID do agente) |
| Resposta em texto | `Action::"respond"` |
| Chamada de ferramenta | `Action::"tool_call::<tool-name>"` |
| Delegação | `Action::"delegate::<target-agent>"` |

Por exemplo, para impedir que qualquer agente delegue para `billing`:

```cedar
forbid(
    principal,
    action == Action::"delegate::billing",
    resource
);
```

Teste uma decisão sem executar um agente com `symbi policy evaluate`, que lê um
evento de chamada de ferramenta e informa permissão ou negação para um diretório de
políticas. Usuários da biblioteca podem remover o Cedar do `symbi-runtime` com
`--no-default-features`; o binário `symbi` sempre o inclui.

Usuários do SDK podem conectar o `CedarPolicyGate` diretamente:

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

### Escopo de políticas por superfície

Os pontos de entrada não compartilham um mesmo modelo de ameaças: `symbi run` e o
servidor de entrada HTTP despacham chamadas de ferramentas reais, o `symbi shell`
tem suas próprias ferramentas de edição de arquivos, e o coordenador de chat do
`symbi up` não executa nenhuma ferramenta. Por isso, as políticas são organizadas em
camadas:

- `policies/*.cedar`: **compartilhadas**, carregadas pelo gate de todas as
  superfícies.
- `policies/<surface>/*.cedar`: carregadas **apenas** pela superfície que nomeiam.

Os nomes das superfícies são `run`, `coordinator`, `http-input`, `managed-cli`,
`eval`, `shell`, `scheduler` e `mcp-server`. O `symbi up` constrói um gate por
superfície, de modo que uma concessão para agentes de webhook não assistidos não
alcança o caminho de chat do operador. Eles compartilham uma única fila de
escalonamento, de modo que as ações retidas chegam aos mesmos aprovadores.

Reserve o diretório plano para regras que se aplicam em todo lugar e coloque tudo o
que for específico de ferramentas sob a sua superfície. O Mode B lê
`policies/managed-cli/`, não `policies/run/`: uma política no diretório errado não é
carregada em lugar nenhum e parece o mesmo que não ter política. Quando um gate cai
no padrão de falha fechada, o log nomeia os dois diretórios pesquisados.

### Políticas de efeito inline

Definições de agentes podem conter blocos `policy` que restringem efeitos
independentemente do Cedar. O runtime aplica um subconjunto fixo: regras `allow` e
`deny` cujos seletores são strings literais, arrays de strings ou booleanos. Regras
não suportadas, incluindo `require:` e `audit:`, fazem a invocação falhar antes de
qualquer chamada ao provedor.

```symbi
policy shared {
    deny: ["shell", "delegate::untrusted"]
}
```

Veja [políticas de efeito inline](/inline-policies) para as regras suportadas e os
pontos de entrada que as aplicam.

### Transporte do backend OPA

Ao usar `OpaPolicyGateBridge` com `SYMBIONT_OPA_URL`, o cliente **recusa HTTP em
texto plano para um host que não seja loopback** e falha de forma fechada (nega),
porque um atacante no caminho poderia, de outra forma, falsificar uma decisão
`allow`. Texto plano é permitido apenas para loopback (um sidecar OPA local) ou
quando `SYMBIONT_OPA_ALLOW_INSECURE=1` está definido (somente testes locais).
Defina `SYMBIONT_OPA_AUTH_TOKEN` para enviar um bearer token com cada consulta de
autorização. Use `https://` para qualquer endpoint OPA remoto.

### Comunicação entre agentes

O `CommunicationPolicyGate` avalia toda chamada `ask`, `delegate`, `send_to`,
`parallel` e `race` antes que ela seja executada.

- **Condições:** `SenderIs(agent)`, `RecipientIs(agent)`, `Always` e as compostas
  `All`/`Any`
- **Efeitos:** `Allow` ou `Deny { reason }`
- **Prioridade:** as regras são avaliadas da maior prioridade para a menor; a
  primeira correspondência vence
- **Padrão:** negar. Apenas o servidor REPL de desenvolvimento opta por um gate
  permissivo.

Uma negação é devolvida ao agente chamador como um erro sobre o qual ele pode
raciocinar.

As mensagens no barramento local são assinadas com Ed25519, usando uma chave por
instância do barramento. Elas **não são criptografadas**: o payload trafega em texto
plano dentro do processo. Mensagens em barramento remoto carregam JWTs AgentPin para
identificar o agente remetente.

---

## Aprovação Humana

Algumas chamadas não podem ser executadas até que uma pessoa aprove exatamente
aquela chamada. Uma chamada precisa de aprovação quando seu manifesto ToolClad exige
aprovação humana, ou quando o nome da ferramenta está listado em
`SYMBIONT_REQUIRE_APPROVAL_TOOLS` (separado por vírgulas, lido pelo `symbi up`).

1. O gate retém a chamada na fila de escalonamento compartilhada com um único prazo.
2. Uma superfície de aprovação mostra a requisição completa. Uma requisição expirada
   não pode ser aprovada e não permite nenhum efeito.
3. A aprovação emite um recibo exato, de uso único, vinculado à chamada preparada,
   ao principal, à sessão e ao contexto confiável. A avaliação de políticas, a
   verificação do recibo e o registro de auditoria obrigatório anterior ao efeito
   ainda são executados antes do dispatch.

As superfícies de aprovação são:

- `symbi run --approval-terminal [--approval-timeout SECONDS]`, que lê a resposta do
  terminal controlador, nunca de um pipe nem do stdin de um worker
- O painel Gate no `symbi-shell` (Ctrl+G)
- A API de aprovação autenticada do runtime

Sem uma delas, chamadas que exigem aprovação falham de forma fechada. O registro de
auditoria identifica o aprovador como a conta de sistema operacional do operador
local do runtime; ele não verifica um indivíduo. Veja
[ciclo de vida da aprovação](/approval-lifecycle) e
[chamadas preparadas](/prepared-calls).

A crate separada `symbi-approval-relay` é uma biblioteca independente que coloca um
prompt de terminal em corrida com o Slack e aceita o que responder primeiro. Ela
oculta os argumentos e mantém um log simples. O runtime não a utiliza, e ela não
acrescenta uma verificação por segundo canal.

---

## Auditoria

### Journal de execução protegido

O `symbi run` comum e gerenciado, as requisições de raciocínio HTTP, as execuções
ORGA agendadas, a rota MCP `invoke_agent`, o chat do coordenador e as respostas em
plataformas de chat gravam um journal protegido em `.symbiont/governed/`. Cada
registro é assinado com Ed25519, anexado de forma durável e encadeado por hash, e os
registros vinculados a uma invocação carregam o run ID dela. A CLI imprime o run ID,
o caminho do journal e a chave pública antes da inferência. Se o journal não puder
ser aberto ou um registro obrigatório não puder ser gravado, a execução para antes
de novos efeitos.

Verifique uma execução posteriormente com a chave pública e o run ID que você
guardou:

```bash
symbi audit inspect .symbiont/governed/<journal> --public-key <HEX> --run-id <UUID>
```

O comando informa resultados incompletos ou desconhecidos sem reexecutar nenhum
trabalho. Os journals protegidos atualmente exigem Unix. Veja
[auditoria de execução](/run-audit) para o formato, a custódia de chaves e os
limites de cobertura.

O `ReasoningLoopRunner::builder()` do SDK exige um journal explícito.
`BufferedJournal` serve apenas para testes e exibição e não oferece durabilidade.

### Outros registros assinados

- A cadeia de auditoria do crítico (`reasoning/critic_audit.rs`) é um tipo de
  biblioteca assinado e encadeado por hash que os pontos de entrada entregues não
  utilizam.
- Os transcripts de sessão são assinados e encadeados por hash, mas exigem a feature
  `session`, desativada por padrão.

---

## Autenticação da API do Runtime

`symbi up --api-keys-file PATH` protege `/api/v1/*` com um armazenamento de chaves.
Crie chaves com `symbi api-key create KEY_ID --file PATH`. O comando imprime a chave
uma única vez, e apenas o hash Argon2 dela é gravado no arquivo, um armazenamento
JSON mantido com modo `0600`. O antigo `SYMBIONT_API_TOKEN` único ainda funciona,
mas está obsoleto e registra um aviso.

---

## Segurança de Ferramentas

O Symbiont fornece duas camadas complementares para a segurança de ferramentas:

- **SchemaPin**: verificação criptográfica de esquemas de ferramentas MCP (identidade e integridade)
- **[ToolClad](/toolclad)**: contratos declarativos de ferramentas com validação de argumentos, aplicação de escopo, prevenção de injeção e geração de políticas Cedar

O ToolClad governa *como* as ferramentas são executadas (validação de entrada,
limites de escopo, captura de evidências). O SchemaPin governa *se* a identidade de
uma ferramenta deve ser confiável (verificação de assinatura, fixação de chaves).

### Verificação SchemaPin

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

A verificação de esquemas MCP é **aplicada por padrão**
(`enforce_mcp_verification = true`), incluindo o `call_tool` do SDK. Uma chave
ausente ou um esquema não assinado bloqueia a invocação. Uma entrada de servidor
pode provisionar sua chave com `public_key_pem`; caso contrário, a chave é fixada no
armazenamento local de chaves no primeiro uso (TOFU). O desenvolvimento local pode
desativar a verificação com `ToolCladExecutor::with_mcp_verification(false)`; a
produção rejeita essa desativação. Veja
[ferramentas MCP](/mcp-tools#verification-and-local-development).

A verificação é puramente criptográfica. Ela não analisa o que uma ferramenta faz.

Separadamente, `symbi schemapin pin` e `symbi schemapin verify` fixam e conferem o
hash da entrada de cada servidor MCP em `.mcp.json`, para uso em hooks de início de
sessão.

### Broker Blob governado

A integração [Blob](/mcp-tools#blob-task-handoffs) expõe apenas as cinco
ferramentas de armazenamento do Blob por meio de uma conexão, pertencente ao
runtime, com um daemon local. O runtime fixa o endpoint e o token com escopo antes
da autorização Cedar e verifica a assinatura SchemaPin do Blob; essa verificação não
pode ser desativada. Nenhuma credencial do daemon, montagem do locker ou processo do
host chega a um worker em sandbox. O conteúdo armazenado continua sendo entrada não
confiável.

### HTTP de saída

As ferramentas HTTP governadas alcançam a rede apenas por meio de
[capacidades de saída](/outbound-capabilities) pertencentes ao operador, que
vinculam cada ferramenta a uma operação nomeada, um destino, uma fonte de
credenciais e um tempo de vida.

---

## Scanner de Skills ClawHavoc

O scanner ClawHavoc fornece defesa em nível de conteúdo para skills de agentes. Os arquivos de texto reconhecidos são varridos antes do carregamento. Descobertas Críticas ou Altas fazem a varredura falhar. Falhas de descoberta/leitura, links, arquivos especiais e violações de limites também fazem a varredura falhar; uma varredura parcial nunca é reportada como limpa.

A varredura de conteúdo é habilitada por padrão e opcional por meio de `SkillsConfig::scan_enabled`.
Quem usa a biblioteca deve aplicar os status de varredura e de assinatura em `LoadedSkill`.
A verificação se aplica ao pacote capturado; ela não torna imutáveis leituras ou
execuções posteriores a partir do diretório original.

### Leituras confinadas e verificação de assinatura

O carregamento e a varredura de skills mantêm handles de diretório e recusam links
dentro do pacote. O loader varre o texto de instruções capturado que ele retorna, de
modo que substituir o `SKILL.md` depois da leitura não consegue introduzir
instruções não varridas. Raízes de skills que sejam symlinks são recusadas; aliases
confiáveis de caminhos pai são resolvidos no momento da seleção.

A verificação de assinatura primeiro cria um snapshot privado limitado a 1.000
arquivos, 20 níveis de diretório, 16 MiB por arquivo e 64 MiB no total. Isso inclui
assets binários e o arquivo de assinatura. Pacotes grandes demais ou com links são
rejeitados antes da verificação criptográfica. As assinaturas agora usam o envelope
`symbi-skill-v2`; assinaturas antigas somente da raiz são recusadas e precisam ser
refeitas com `symbi skills sign DIR --key KEY.pem --domain publisher.example`.

`verify_skill_with_discovery(path, discovery, expected_domain)` exige uma autoridade
DNS confiável explícita e um documento de descoberta obtido por meio dessa
autoridade. Ela confere o domínio declarado pela assinatura e deriva o nome, o hash
de conteúdo, o manifesto e o identificador de chave a partir do conteúdo capturado e
da chave confiável. O envelope assinado vincula o formato, o domínio normalizado, o
nome, o identificador de chave, o timestamp de assinatura e o manifesto ordenado
completo. Cada entrada do manifesto calcula o hash do conteúdo do arquivo
separadamente do seu caminho, evitando limites ambíguos entre caminho e conteúdo. O
timestamp é uma alegação do publicador, não uma evidência de tempo confiável. Pins
em cache identificam chaves; eles não verificam o conteúdo atual. Loaders sem um
documento de descoberta reportam o conteúdo assinado como não verificado.
`symbi skills verify` sai com código diferente de zero em todas as falhas de
verificação ou de descoberta, e `symbi skills scan` sai com código diferente de zero
em varreduras incompletas.

O envelope é um array JSON UTF-8 compacto nesta ordem: formato, domínio, nome,
identificador de chave, timestamp e um objeto ordenado lexicograficamente que mapeia
caminhos UTF-8 portáveis, separados por barras, para digests de conteúdo
`sha256:HEX`. Apenas o arquivo `.schemapin.sig` da raiz é excluído. O payload é
assinado com ECDSA P-256 e SHA-256; o `.schemapin.sig` mantém os nomes dos campos de
metadados, com `schemapin_version = "symbi-skill-v2"` e
`skill_hash = SHA256(payload)`. Os consumidores precisam suportar esse formato;
verificadores de skill SchemaPin antigos não conseguem verificá-lo. As assinaturas
de esquemas de ferramentas e os documentos de descoberta mantêm seus protocolos
existentes. O `scripts/resign_skill.sh` exige o executável atualizado e verifica a
identidade do publicador antes de substituir a assinatura publicada.

### Modelo de Severidade

| Nível | Ação | Descrição |
|-------|------|-----------|
| **Crítica** | Falhar varredura | Padrões de exploração ativa (reverse shells, injeção de código) |
| **Alta** | Falhar varredura | Roubo de credenciais, escalação de privilégio, injeção de processo |
| **Média** | Avisar | Suspeito mas potencialmente legítimo (downloaders, symlinks) |
| **Aviso** | Avisar | Indicadores de baixo risco (referências a arquivos env, chmod) |
| **Info** | Registrar | Descobertas informativas |

### Categorias de Detecção (40 Regras)

**Regras de Defesa Originais (10)**
- `pipe-to-shell`, `wget-pipe-to-shell` — Execução remota de código via downloads canalizados
- `eval-with-fetch`, `fetch-with-eval` — Injeção de código via eval + rede
- `base64-decode-exec` — Execução ofuscada via decodificação base64
- `soul-md-modification`, `memory-md-modification` — Adulteração de identidade
- `rm-rf-pattern` — Operações destrutivas no sistema de arquivos
- `env-file-reference`, `chmod-777` — Acesso a arquivos sensíveis, permissões world-writable

**Reverse Shells (7)** — Severidade Crítica
- `reverse-shell-bash`, `reverse-shell-nc`, `reverse-shell-ncat`, `reverse-shell-mkfifo`, `reverse-shell-python`, `reverse-shell-perl`, `reverse-shell-ruby`

**Coleta de Credenciais (6)** — Severidade Alta
- `credential-ssh-keys`, `credential-aws`, `credential-cloud-config`, `credential-browser-cookies`, `credential-keychain`, `credential-etc-shadow`

**Exfiltração de Rede (3)** — Severidade Alta
- `exfil-dns-tunnel`, `exfil-dev-tcp`, `exfil-nc-outbound`

**Injeção de Processo (4)** — Severidade Crítica
- `injection-ptrace`, `injection-ld-preload`, `injection-proc-mem`, `injection-gdb-attach`

**Escalação de Privilégio (5)** — Severidade Alta
- `privesc-sudo`, `privesc-setuid`, `privesc-setcap`, `privesc-chown-root`, `privesc-nsenter`

**Symlink / Travessia de Caminho (2)** — Severidade Média
- `symlink-escape`, `path-traversal-deep`

**Cadeias de Download (3)** — Severidade Média
- `downloader-curl-save`, `downloader-wget-save`, `downloader-chmod-exec`

### Whitelist de Executáveis

O tipo de regra `AllowedExecutablesOnly` restringe quais executáveis uma skill de agente pode invocar:

```rust
// Only allow these executables — everything else is blocked
ScanRule::AllowedExecutablesOnly(vec![
    "python3".into(),
    "node".into(),
    "cargo".into(),
])
```

### Regras Personalizadas

Adicione regras junto com os padrões ClawHavoc usando `SkillScanner::with_custom_rules`:

```rust
let scanner = SkillScanner::with_custom_rules(vec![
    ScanRule::DenyContentPattern(r"internal\.corp\.example\.com".into()),
    ScanRule::DenyFileReference(".env.production".into()),
    ScanRule::DenyShellPattern(r"curl[^|]*\|\s*sh".into()),
]);
```

Descobertas de `DenyContentPattern` e `DenyFileReference` têm severidade Aviso,
portanto são reportadas, mas não fazem a varredura falhar. Descobertas de
`DenyShellPattern` são Críticas e fazem.

---

## Sanitização de Caracteres Invisíveis (`symbi-invis-strip`)

`symbi-invis-strip` é uma crate sem dependências que remove caracteres que são
renderizados como nada mas alteram o significado, um veículo comum para prompt
injection.

### O que ele remove

- ASCII C0 (0x00–0x1F) e DEL (0x7F), exceto `\t` `\n` `\r`
- ASCII C1 (0x80–0x9F)
- Caracteres de largura zero (ZWSP, ZWNJ, ZWJ)
- Sobrescritas bidirecionais (LRO, RLO, PDF, LRE, RLE, LRI, RLI, FSI, PDI)
- Word joiner e o bloco de operadores invisíveis
- Marcas de ordem de bytes (BOM)
- Seletores de variação (VS1–VS16 e suplementares VS17–VS256)
- Caracteres no bloco Unicode Tag (U+E0000–U+E007F)

### Onde é executado

O runtime o chama em um único lugar: nos valores do tipo de argumento
`agent_summary` do ToolClad. Ali ele é uma limpeza de melhor esforço, não um
controle do qual a segurança dependa. Entradas de chat, payloads de webhook, outros
argumentos de ferramentas e conteúdo de skills não são limpos; para esses, confie na
política, na validação de argumentos e no scanner de skills.

A variante opcional `sanitize_field_with_markup` também remove comentários HTML
`<!-- ... -->` e blocos de código cercados. Use-a apenas em campos onde marcação
oculta não tem uso legítimo.

---

## Linter de Políticas Cedar

`.github/scripts/lint-cedar-policies.py` verifica arquivos `.cedar` em busca de
políticas que *parecem* corretas, mas contêm caracteres que mudam a decisão.

- **Homóglifos** em literais de action e principal, como o `а` cirílico (U+0430) no
  lugar do `a` latino. Os nomes de resource não são verificados.
- **Caracteres de controle invisíveis** dentro de identificadores, literais de string
  ou entre tokens.

O workflow de CI `test` o executa a cada alteração. O `scripts/pre-commit` executa a
mesma verificação localmente depois que você o instala como hook do Git.

---

## Controles de Rede

- **Sandboxes:** Docker e gVisor iniciam com `network_mode = "none"`; o Landlock nega
  novos sockets por padrão (`require_network = true`). A produção recusa a rede
  bridge do Docker e o `require_network = false` do Landlock.
- **Requisições de saída** passam por ferramentas HTTP governadas e
  [capacidades de saída](/outbound-capabilities).
- **Proteção contra SSRF:** URLs vindas de usuários ou manifestos são verificadas
  pelo `net_guard`, que rejeita esquemas que não sejam HTTP e endereços de loopback,
  privados, link-local e de metadados de nuvem. A verificação é léxica; ela não
  resolve DNS, portanto não impede DNS rebinding.
- **TLS:** a API do runtime serve HTTP simples. Termine o TLS em um proxy reverso à
  frente do `symbi up`. O cliente OPA recusa texto plano remoto, como descrito
  acima.

---

## Criptografia

| Uso | Algoritmo |
|-----|-----------|
| Journals de execução protegidos | Assinaturas Ed25519 sobre uma cadeia de hash SHA-256 |
| Mensagens locais entre agentes | Assinaturas Ed25519, uma chave por barramento; não criptografadas |
| Assinaturas de skills, SchemaPin, AgentPin | ECDSA P-256 com SHA-256 (ES256) |
| Chaves de API em repouso | Hashes Argon2 |
| Artefatos de release | Assinaturas keyless do Sigstore cosign; veja [verificação de releases](/release-verification) |

As chaves do runtime vêm de uma variável de ambiente, de um arquivo ou do keychain do
sistema operacional. Os segredos também podem vir do HashiCorp Vault ou do OpenBao. A
feature `fips` encaminha as operações criptográficas pelo `aws-lc-rs` em modo FIPS.

---

## Implantação

### Modo de produção

Defina `SYMBIONT_ENV=production` em implantações de produção. Valores desconhecidos
são recusados em vez de tratados como desenvolvimento. O modo de produção recusa,
entre outras coisas:

- Execução no host de desenvolvimento (`none`)
- Rede bridge do Docker e `require_network = false` do Landlock
- Desativação da verificação de esquemas MCP

### Variáveis de ambiente

| Variável | Efeito |
|----------|--------|
| `SYMBIONT_ENV` | `production`/`prod`, `staging`, `development` (padrão) ou `test` |
| `SYMBIONT_ALLOW_UNISOLATED` | `1` permite a camada `none` fora de produção |
| `SYMBI_INSECURE_ALLOW_ALL` | `1` habilita o modo permissivo de políticas (somente desenvolvimento) |
| `SYMBIONT_REQUIRE_APPROVAL_TOOLS` | Nomes de ferramentas, separados por vírgulas, que exigem aprovação humana no `symbi up` |
| `SYMBIONT_OPA_URL`, `SYMBIONT_OPA_AUTH_TOKEN`, `SYMBIONT_OPA_ALLOW_INSECURE` | Localização do backend OPA, bearer token e exceção de texto plano somente para loopback |
| `SYMBIONT_SANDBOX_SUPERVISOR`, `SYMBIONT_SANDBOX_STATE_DIR` | Binário do supervisor de sandbox e diretório de estado compartilhado |
| `SYMBIONT_API_TOKEN` | Token antigo da API do runtime; obsoleto em favor de `--api-keys-file` |

### Imagem de contêiner

A imagem publicada é baseada em `debian:bookworm-slim`, instala
`/usr/local/bin/symbi` e é executada como o usuário sem privilégios `symbi`. Veja
[Docker](/docker) para tags e exemplos de compose.

---

## Relato de Vulnerabilidades e Suporte

Relate vulnerabilidades de forma privada para security@thirdkey.ai, não em uma issue
pública. A versão 3.0.x recebe correções de segurança. A 2.0.x recebe correções
críticas no código do próprio Symbiont até 2027-01-31. Veja o
[SECURITY.md](https://github.com/ThirdKeyAI/Symbiont/blob/main/SECURITY.md) para os
tempos de resposta e a política de divulgação, e a
[verificação de releases](/release-verification) para conferir a procedência de um
binário.

---

## Não Implementado

O runtime atualmente **não** fornece:

- Chaves protegidas por HSM, rotação de chaves ou mensagens criptografadas entre
  agentes
- Terminação TLS, TLS mútuo ou fixação de certificados na API do runtime
- Detecção, classificação ou resposta automatizada a incidentes
- Revisão por IA do comportamento de ferramentas antes do uso
- Criptografia pós-quântica

---

## Próximos Passos

- **[Controles de segurança e evidências](/security/)**: o catálogo de controles
- **[Guia de contenção](/containment-branch-guide)**: quais caminhos cada limite cobre
- **[Arquitetura do runtime](/runtime-architecture)**: como os componentes se encaixam
- **[Contribuindo](/contributing)**: diretrizes de desenvolvimento de segurança
