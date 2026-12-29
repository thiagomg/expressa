# Expressa Aula

IDE integrada para ser usada por alunos

| Crate | Função |
|-------|--------|
| `expressa` (raiz do repositório) | Linguagem: analisador léxico, analisador sintático, executor |
| `expressa-aula-proto` | protobuf do gRPC |
| `expressa-aula-storage` | gravação atômica e revisões dos arquivos do projeto |
| `expressa-aula-server` | Repositório de arquivos: diretórios dos estudantes e local |
| `expressa-aula` (`aula/ui`) | editor de texto: lista, Executar (F5) / Depurar (F6) no próprio processo |

## Recursos incorporados ao Aula

A compilação requer `glib-compile-resources` no PATH. No Ubuntu, a ferramenta vem em `libglib2.0-dev-bin`. O [build.rs](ui/build.rs) compila o [manifesto](ui/res/aula.gresource.xml) em um único GResource e o Aula o registra uma vez por processo. Ao criar uma interface, folha de estilos ou outro recurso, inclua seu caminho relativo a `aula/ui/res/` no manifesto. O projeto `aula.cmb` serve apenas para edição.

O GtkBuilder carrega as interfaces de `/dev/expressa/aula/ui/`. O GtkSourceView lê a gramática incorporada e, a partir da versão 5.16, também os esquemas do editor. Para versões anteriores, incluindo o Ubuntu 24.04, os pacotes mantêm uma cópia de `styles/` em disco.

## Editar a barra de menus

Abra [aula.cmb](ui/res/ui/aula.cmb) no Cambalache. O projeto usa GTK 4.10, a versão mínima do Aula, e referencia [menus.ui](ui/res/ui/menus.ui) por caminho relativo. O fluxo abaixo foi validado com o Cambalache 1.0.3.

1. Na árvore de `menus.ui`, expanda o menu `principal` e escolha um submenu. Para experimentar, abra Ajuda e selecione Tutoriais.
2. Edite a propriedade `label`. O sublinhado marca o mnemônico. Para mudar a ordem, arraste o item entre os filhos do mesmo submenu. Preserve `action` se o comando continuar o mesmo.
3. Salve o projeto com Ctrl+S. Confira as alterações em `menus.ui` e `aula.cmb` e versione ambos quando modificados. O Cambalache 1.0.3 grava no projeto o SHA-256 do XML.
4. Na raiz do repositório, rode `cargo run -p expressa-aula --locked` e confira o menu na janela. Recompile depois de salvar para atualizar o XML incorporado ao executável. O Cambalache é opcional para compilar e executar.

Mantenha o ID `principal`. Em Arquivo, Local e Remoto são seções. O atributo `hidden-when` com valor `action-disabled` oculta os comandos exclusivos de uma conexão ativa. O atributo `accel` indica o atalho exibido. Os comandos e atalhos efetivos ficam em Rust.

Para conferir o menu em uma tela virtual no Linux, execute na raiz do repositório.

```sh
xvfb-run -a -s '-screen 0 1920x1080x24' env GDK_BACKEND=x11 GSK_RENDERER=cairo cargo test -p expressa-aula --locked menu -- --test-threads=1
```

Os [testes do menu](ui/src/menu_contract_tests.rs) conferem também os rótulos e a ordem. Se a edição for experimental, restaure os valores originais e salve de novo antes de rodar os testes. Para uma mudança intencional, revise as expectativas junto com o XML.

## Editar os diálogos de entrada

No mesmo [projeto do Cambalache](ui/res/ui/aula.cmb), abra [ir-para-linha.ui](ui/res/ui/ir-para-linha.ui) para editar o diálogo de Ctrl+G ou [perguntar-linha.ui](ui/res/ui/perguntar-linha.ui) para editar o pedido de nome ao criar, renomear ou salvar um arquivo.

Preserve os IDs `janela`, `entrada` e `confirmar` nas duas telas. O pedido de nome usa também `cancelar` e `pergunta`. O título e o texto da pergunta são definidos pelo Aula ao abrir a janela. Salve o XML e o projeto juntos. Para conferir os diálogos, execute `cargo test -p expressa-aula --locked dialogos_tests` em uma sessão gráfica.

## Editar Preferências

Abra [preferencias.ui](ui/res/ui/preferencias.ui) no projeto [aula.cmb](ui/res/ui/aula.cmb). O contêiner `previa` aparece vazio no Cambalache. O Aula cria a prévia do GtkSourceView ao abrir a janela e preenche a lista de fontes monoespaçadas disponíveis no computador.

Preserve os IDs `janela`, `tema_escuro`, `fonte`, `tamanho`, `previa`, `restaurar` e `fechar`, assim como os vínculos dos rótulos com os controles. Para testar o comportamento em uma sessão gráfica, execute `cargo test -p expressa-aula --locked dialogos_tests::preferencias`.

## Editar a janela principal

Abra [aula.cmb](ui/res/ui/aula.cmb) no Cambalache e selecione [principal.ui](ui/res/ui/principal.ui) → `janela`. As barras de argumentos, busca, execução e status ficam no mesmo arquivo que os divisores e as abas. A busca aparece ao pesquisar e a barra de depuração aparece ao depurar. Em perfis novos, a barra de argumentos começa oculta.

O `AdwToastOverlay` chamado `avisos_editor` envolve apenas as abas de documentos. As confirmações de zoom, cópia do caminho e substituição em lote aparecem por dois segundos sobre o editor. Elas preservam o foco, o console e a mensagem da barra de estado. Mantenha avisos que exigem uma ação, como o link de atualização, fora dessa área temporária.

O [carregador](ui/src/app.rs) encontra os controles pelo ID. Ao renomear um controle, atualize também as referências em [main.rs](ui/src/main.rs) e os [testes da janela](ui/src/principal_tests.rs). Alguns espaços ficam vazios na prévia. Ao abrir a janela, o Aula encaixa a árvore de arquivos, os editores, o console, o REPL, os gráficos, a busca no projeto, a ajuda e o depurador.

Nos divisores `GtkPaned`, mantenha os filhos nas propriedades `start-child` e `end-child`. Com elementos `<child>`, o GTK pode redefinir as opções de redimensionamento durante a montagem e deixar o editor com apenas um pixel de largura.

## Editar a busca no projeto

No Cambalache, abra [aula.cmb](ui/res/ui/aula.cmb) e selecione [busca-projeto.ui](ui/res/ui/busca-projeto.ui) → `ExpressaPainelBusca`. Esse é o painel de Ctrl+Shift+F. A barra de busca de Ctrl+F fica em `principal.ui`.

O template define os controles e seus sinais. Ao renomear um controle ou o destino de um sinal, atualize também o campo `#[template_child]` ou o método `#[template_callback]` correspondente em [busca_projeto.rs](ui/src/busca_projeto.rs). A lista de resultados é preenchida durante a busca. Recompile o Aula para incorporar o XML atualizado ao GResource.

## Editar o painel de ajuda

No Cambalache, abra [aula.cmb](ui/res/ui/aula.cmb) e selecione [ajuda.ui](ui/res/ui/ajuda.ui) → `ExpressaPainelAjuda`. O template define a busca de funções nativas, a lista, os detalhes e os botões de copiar e fechar. O painel começa oculto.

O [código do painel](ui/src/ajuda.rs) cria as linhas de resultados, preenche os detalhes e controla os atalhos Esc, ↑ e ↓. Os rótulos de acessibilidade da busca e do botão de fechar também ficam em Rust porque o Cambalache 1.0.3 os remove ao salvar o XML.

## Editar o REPL

Abra [aula.cmb](ui/res/ui/aula.cmb) e selecione [repl.ui](ui/res/ui/repl.ui) → `ExpressaPainelRepl`. O template contém a área de rolagem e os botões Parar, Limpar e Reiniciar. O Aula insere o console na área de rolagem e inicia o interpretador ao usar o REPL.

## Editar o painel de depuração

Abra [aula.cmb](ui/res/ui/aula.cmb) e selecione [depuracao.ui](ui/res/ui/depuracao.ui) → `ExpressaPainelDepuracao`. O template define o campo de observação, os botões e as colunas de Observados, Variáveis e Pilha. Cada atributo `text` aponta para a coluna correspondente do modelo, preenchido em [depuracao.rs](ui/src/depuracao.rs) quando a execução pausa.

## Editar a seleção de projetos remotos

Abra [aula.cmb](ui/res/ui/aula.cmb) no Cambalache e selecione [selecionar-projeto.ui](ui/res/ui/selecionar-projeto.ui) → `janela`. A lista é preenchida com os projetos do aluno ao abrir o diálogo.

## Editar a conexão ao servidor remoto

No [projeto do Cambalache](ui/res/ui/aula.cmb), selecione [servidor-remoto.ui](ui/res/ui/servidor-remoto.ui) → `janela` para editar os campos de endereço e aluno e os botões de conexão.

## Editar a janela de sincronização

No [projeto do Cambalache](ui/res/ui/aula.cmb), selecione [sincronizacao.ui](ui/res/ui/sincronizacao.ui) → `janela`. O Aula preenche a origem do projeto e os resumos de arquivos e edições ao abrir ou atualizar a janela.

## Editar as opções e a comparação de conflito

Abra [aula.cmb](ui/res/ui/aula.cmb) no Cambalache. Em [conflito.ui](ui/res/ui/conflito.ui), a ordem dos botões corresponde às respostas em [conflitos.rs](ui/src/conflitos.rs). Em [comparar-conflito.ui](ui/res/ui/comparar-conflito.ui), edite a janela que mostra a aba e a versão salva lado a lado.

## Editar o seletor e a janela de atalhos

Abra [aula.cmb](ui/res/ui/aula.cmb) e selecione [seletor.ui](ui/res/ui/seletor.ui) ou [atalhos.ui](ui/res/ui/atalhos.ui). O Aula preenche os resultados do seletor conforme a consulta e as seções de atalhos com as teclas da plataforma.

## Editar os estilos

A libadwaita desenha a janela, os menus e os controles. A Aula aplica o tema claro ou escuro pelo `AdwStyleManager`. O alto contraste segue o ambiente. O arquivo [componentes.css](ui/res/css/componentes.css) contém apenas os estilos da ajuda e a largura mínima das sugestões de código.

Para alterar a sintaxe e a seleção do editor, edite os esquemas [claro](ui/res/styles/expressa-aula.xml) e [escuro](ui/res/styles/expressa-aula-dark.xml) do GtkSourceView. A fonte e o tamanho do código vêm das preferências. Recompile para atualizar os recursos incorporados.

Para testar a troca de tema e a restauração das preferências no Linux, execute `xvfb-run -a cargo test -p expressa-aula --locked preferencias_ -- --test-threads=1`. Para repetir com alto contraste, defina `ADW_DEBUG_HIGH_CONTRAST=1` antes do comando.

## Layout no disco

```text
--root /var/expressa-aula
  local/           # loopback / casa
  ana/
    bhaskara.lep
  bruno/
```

## Execução dos programas

O editor executa e depura os programas; o servidor só guarda arquivos. Em Executar/Depurar o editor cria uma pasta exclusiva em `execucoes/`, dentro dos dados locais de `expressa-aula` (`~/.local/share/expressa-aula/` no Linux, respeitando `$XDG_DATA_HOME`). Copia o projeto inteiro e sobrepõe os textos das abas abertas. A identidade usa o caminho canônico local ou o endereço normalizado do servidor, aluno e projeto; nomes de exibição iguais não compartilham a pasta. Cada execução faz uma cópia nova, sem reutilizar ou apagar a de outra execução.

Quando o programa termina, arquivos novos ou alterados (`salve_arquivo`, `salve_csv`, …) voltam ao projeto com a revisão original. Falhas ficam preservadas com a origem e o motivo, inclusive após outra execução ou reinício. Em projetos no servidor, **Arquivo → Sincronização…** abre uma janela com duas áreas: **Arquivos ainda não enviados ao servidor**, para arquivos que o programa gerou ou alterou, e **Edições não salvas**, para o texto das abas guardado neste computador. As listas mostram somente o projeto aberto. Você pode tentar salvar novamente, exportar uma cópia para outra pasta ou descartar as cópias após confirmação; as tentativas não substituem versões mais recentes. Registros danificados também podem ser exportados como cópias brutas.

Projetos locais não exibem o menu nem a janela de sincronização. As cópias de segurança continuam automáticas. Se um arquivo gerado não puder ser gravado na pasta do projeto, a IDE avisa e oferece tentar salvar novamente ou exportar. Ao reabrir o projeto, arquivos preservados por uma falha anterior também podem ser revisados.

Execuções sem pendências são removidas. Novas execuções são recusadas quando há pelo menos 100 execuções retidas ou 512 MiB de dados retidos verificáveis, até que o usuário gerencie os arquivos preservados. Esses limites controlam a admissão de novas execuções, não são uma cota de escrita para o programa em execução. Não há expiração nem remoção automática de arquivos ainda não salvos. Cópias antigas sem registro, em `~/.cache/expressa-aula/`, não são apagadas ou reenviadas automaticamente; confira essas pastas manualmente.

A execução não lê nem grava fora da pasta do projeto (`..`, caminhos absolutos). Não há limite de tempo: jogos e outros laços infinitos (`exemplos/jogos/conway_jogo_da_vida.lep`) continuam até **Parar**. O painel de saída guarda as últimas 5000 linhas; depois de `cls()`/`casa()` funciona como um terminal (cada linha substitui o quadro anterior).

## REPL

Em um projeto local, o REPL usa a pasta do projeto para `pasta_atual()`, caminhos relativos e importações. Ao mudar de pasta de projeto, o REPL começa uma nova sessão e conserva a saída anterior.

**Ver → REPL** abre o painel para experimentar expressões. As variáveis ficam disponíveis para os próximos comandos. A saída aparece enquanto o código executa; mensagens de erro aparecem em vermelho. **Parar** interrompe a avaliação atual, inclusive durante impressão contínua, e permite continuar usando a sessão. **Reiniciar** cancela a sessão anterior, abandona seus comandos na fila e esquece as variáveis. Fechar a IDE encerra também o REPL.

O painel conserva até 5000 linhas e 262144 caracteres, removendo o texto mais antigo. **Limpar** apaga apenas o texto exibido. A fila aceita até 16 avaliações, cada uma com até 64 KiB de código; se estiver cheia, o comando fica na entrada para tentar novamente. Resultados muito longos são abreviados com um aviso. `saia()` encerra a sessão do painel; **Reiniciar** permite começar outra. Se a sessão falhar ou perder a conexão com seu interpretador, o painel informa o problema e oferece o mesmo reinício.

## Computadores antigos

A IDE é usada em laboratórios com PCs fracos (Intel Core 2 Duo e semelhantes). Use um binário de *release*, não o de depuração. O `cargo build --release` é o padrão, mais rápido de compilar. Os pacotes da pipeline (Actions → Build packages) usam `--profile release-lto`. Para gerar o mesmo localmente:

```bash
cargo build -p expressa-aula --profile release-lto
# Se você usar outra versão do ubuntu, troque 26.04 pela sua versão
CARGO_PROFILE=release-lto ./empacotar-deb.sh 26.04
```

O binário sai em `target/release-lto/`.

Nessas máquinas a Aula escolhe sozinha o desenho em software do GTK (`GSK_RENDERER=cairo`) quando há no máximo dois núcleos e a CPU não tem AVX. Para forçar: `GSK_RENDERER=cairo expressa-aula`. Para o acelerador padrão do GTK: `GSK_RENDERER=ngl expressa-aula`.

A análise do texto usa um worker só em dual-core, para o editor continuar desenhando enquanto o arquivo é verificado.

A escolha de tema claro ou escuro vale apenas para a Aula e independe do modo claro ou escuro do ambiente de trabalho.

## Operações e responsividade

Abrir, salvar, listar arquivos e analisar a sintaxe usam trabalho em segundo plano. **Operações**, na barra inferior, mostra o que está em andamento e permite cancelar leituras, conexões e a preparação de uma execução. A edição continua disponível enquanto você aguarda.

Salvar grava a versão enviada ao iniciar a operação. Se você continuar digitando, as novas alterações permanecem marcadas na aba e serão gravadas na próxima vez que salvar. Fechar a janela ou trocar de projeto aguarda a confirmação dos salvamentos; uma gravação antiga não autoriza descartar edições mais novas.

Leituras de texto aceitam até 8 MiB em projetos locais; o servidor aceita até 3 MiB por arquivo de texto. O servidor recusa gravações acima desse limite antes de substituir o arquivo existente. Listagens têm limite de 20000 entradas e 64 níveis de pastas.

## Aviso de atualização

A Aula verifica em segundo plano se há uma versão estável mais recente após abrir a janela. Quando encontra uma atualização, aparece um aviso acima da barra inferior com um link para a página de download. Se a consulta automática falhar, a Aula não interrompe a edição.

Use **Ajuda → Verificar atualizações** para repetir a consulta, inclusive após dispensar o aviso. A Aula mostra o link para baixar uma versão mais recente, confirma que a versão instalada está em dia ou informa que não conseguiu verificar.

Para testar com o endpoint local no Linux, execute:

```bash
EXPRESSA_UPDATE_URL=http://127.0.0.1:8001/updates/latest/ cargo run -p expressa-aula
```

No Windows, defina `$env:EXPRESSA_UPDATE_URL` antes de iniciar a Aula. O endpoint retorna JSON no formato `{"expressa":"0.6.1"}`. Disponibilize os instaladores na [página de downloads da Expressa](https://expressa.blogaro.com.br/page/downloads/) antes de anunciar a nova versão no endpoint.

## Subir o servidor

O editor **não** inicia o `expressa-aula-server` e fechar a IDE não o encerra. O servidor precisa já estar no ar. Em casa, no loopback, com uma pasta absoluta (o padrão `./aula-data` é relativo à pasta de trabalho; um atalho pode gravar os dados dos alunos em `Program Files` ou em `/usr/bin`):

```bash
cargo run -p expressa-aula-server -- --root "$HOME/expressa-aula-data" --bind 127.0.0.1:50051

# editor
cargo run -p expressa-aula
```

Na sala, o atalho **Servidor da sala** (menu Iniciar no Windows, aplicativo no Linux) sobe o servidor escutando a rede. O comando equivalente, com `--root` absoluto:

```bash
expressa-aula-server --root "$HOME/expressa-aula-data" --bind 0.0.0.0:50051
```

No Windows o atalho usa `%LOCALAPPDATA%\Expressa Aula\aula-data` e `--bind 0.0.0.0:50051`. Libere a porta 50051 no firewall do computador do professor; sem isso os alunos não conectam.

No Windows, o instalador copia os exemplos para `Documentos/Expressa/exemplos` do usuário que iniciou a instalação. No Linux, os modelos ficam em `/usr/share/expressa/exemplos` e a cópia é oferecida pela Aula. Arquivos existentes são preservados. Na primeira abertura, o diálogo de projeto começa na pasta dos exemplos instalados; nas próximas, o editor restaura o último projeto.

Se os exemplos pessoais não forem encontrados, a Aula oferece instalá-los uma única vez por usuário. O aviso inclui os caminhos para copiar a pasta manualmente no futuro, inclusive no Windows. Recusar ou fechar o aviso também registra que a pergunta já foi feita.

**Ajuda → Tutoriais** abre o binário `expressa-tutorial`. A Aula reabre a última pasta e o último arquivo. A barra de baixo mostra `linha:coluna`. **Navegar → Ir para linha** (Ctrl+G) salta para um número.

Os comandos ficam no menu do topo (**Arquivo**, **Navegar**, **Executar**, **Depurar**, **Ver**, **Ajuda**), cada um com o atalho à direita. **Arquivo → Sair** (Ctrl+Q) fecha o editor (com pergunta se houver alterações). F5 executa a aba atual ou **continua uma depuração pausada**, **F6 inicia a depuração**, F7 mostra/oculta arquivos, F8 o **Painel depurar**, **Ctrl+J** o painel inferior (Saída, Busca, REPL e gráficos acoplados) e **Shift+F8** (ou **Executar → Argumentos**) a linha de argumentos. A visibilidade de Argumentos, Painel depurar e Painel inferior fica salva em `~/.config/expressa-aula/prefs` e é restaurada ao reabrir a IDE. **Ver → Esconder/restaurar painéis** (Ctrl+Shift+F12) esconde esses painéis para dar espaço ao código; repetir restaura a disposição anterior. Se todos já estiverem escondidos, o comando revela todos. Abrir a Busca, o REPL ou executar um programa revela o painel inferior. F9 (ou clique no número da linha) ponto de parada, F10 próximo, F11 entrar, Shift+F11 sair da função, Ctrl+S salva. Durante uma execução comum, **Parar** aparece no cabeçalho. Durante a depuração, a barra mostra **Continuar**, **Próximo**, **Entrar**, **Sair da função** e **Parar**. O caminho do projeto aparece à direita da barra de baixo. `mostre()` do módulo `cartesiano` abre o painel **Gráficos** (Destacar vira janela irmã e fica assim até Acoplar ou fechar). `mostre()` de `tela_grafica` abre uma janela irmã por `nova()`. Clique e tecla nessa janela voltam em `evento()`. O desenho ocupa o retângulo que o painel ou a janela lhe dão, como o `expressa-grafico`.

No macOS, os comandos principais usam Command (⌘), como ⌘S para salvar e ⌘F para buscar. Use Control+Tab ou ⌘⌥→ para avançar uma aba, Control+Shift+Tab ou ⌘⌥← para voltar e ⌘1 a ⌘9 para selecionar uma aba. ⌘⇧H abre a busca e troca, e Control+Shift+Espaço mostra sugestões de código. **Ajuda → Atalhos do teclado** mostra as combinações da plataforma. Se a fileira superior controla brilho ou volume, use Fn com a tecla de função.

Em perfis novos, abra **Executar → Argumentos** (Shift+F8) para preencher o campo. O primeiro valor fica em `argumentos[0]`. Ocultar o campo mantém os valores nas próximas execuções. Clique em **Argumentos ativos** no cabeçalho para editar ou apagar os valores. `escreva_erro` aparece em vermelho. **Parar** encerra Executar e Depurar. Clique na linha `erro: … em arquivo:linha` abre o arquivo na linha. Executar usa o texto de todas as abas abertas, salvas ou não.

**Abas**: cada arquivo abre na sua aba, com desfazer (Ctrl+Z / Ctrl+Shift+Z) e pontos de parada próprios; `●` marca alterações não salvas. Ctrl+N abre uma aba nova, Ctrl+W fecha. Fechar uma aba, trocar de projeto ou fechar a janela com alterações pergunta se quer salvar.

**Salvar e conflitos**: salvar grava uma cópia completa antes de substituir o arquivo.
Se outra pessoa ou programa alterou o arquivo desde a leitura, a aba continua com
suas alterações e oferece **Comparar**, **Recarregar**, **Salvar como…** ou **Substituir**.
Mesmo **Substituir** verifica novamente a versão comparada. Se o arquivo mudou
outra vez, aparece outro conflito. Recarregar descarta explicitamente as alterações
da aba; Cancelar as preserva. Um conflito durante Salvar ao fechar interrompe o
fechamento; depois de resolvê-lo, feche novamente.

Substituir no projeto e os arquivos gerados pela execução também verificam a versão
lida. Uma saída de programa em conflito não sobrescreve o projeto: texto abre em
uma aba nova com cópia de recuperação; os resultados também permanecem no registro
de arquivos ainda não salvos. Arquivos binários podem ser exportados pela janela
de sincronização, em projetos no servidor, ou pelo aviso de falha local. PNG e
outros arquivos que não são UTF-8 sobem e descem pelo servidor com a mesma
revisão dos textos. Um servidor antigo (sem os métodos de bytes) recusa o envio
com uma mensagem para atualizá-lo e preserva a saída para exportar. Clicar num
PNG na árvore não abre aba de texto.

Atualize editor e servidor juntos. O servidor recusa atualizações sem revisão de
editores antigos; o editor novo recusa gravar em servidores sem o método de gravação
protegida, preservando a aba. A compilação da IDE e do servidor requer Rust 1.89 ou
mais recente.

**Proteção das edições**: a cada cinco segundos, o editor guarda uma cópia do texto alterado, inclusive de abas sem título e antes de escolher um projeto. Em projetos locais, ao reabrir após uma interrupção, a IDE oferece **Abrir texto em abas** para conferir e salvar. Em projetos no servidor, essas cópias ficam em **Arquivo → Sincronização… → Edições não salvas**, sem abrir perguntas automaticamente. Abrir uma cópia não envia nem substitui arquivos. Se o original não estiver disponível, o texto abre em uma nova aba, com o nome original na dica da aba. **Depois** ou fechar a pergunta mantém as cópias para outra tentativa, mesmo ao sair normalmente. Também é possível salvar cópias em outra pasta, sem substituir arquivos existentes ou apagar as cópias de segurança. Registros com formato inválido podem ser exportados no formato original.
Salvar ou descartar uma aba remove somente as cópias dessa aba. Ao escolher o
primeiro projeto, as abas que já estavam abertas continuam abertas para serem salvas.

**Edição**: Tab indenta como no Emacs (com linhas selecionadas, desloca o bloco; Shift+Tab volta), Ctrl+Alt+\\ reindenta a seleção, Enter já indenta a linha nova e `}`/`]`/`)`/`fim` voltam sozinhos. Ctrl+/ comenta ou descomenta, Ctrl+D duplica a linha, Alt+↑/↓ move. O par `inicio`/`fim` ou `{`/`}` do cursor fica destacado. **Ctrl+F** busca (Esc fecha). Clique direito na árvore (arquivo, pasta ou área vazia): novo arquivo/pasta (na pasta clicada), renomear, apagar. Delete também apaga o item selecionado.

**Ajuda da linguagem**: **Ajuda → Funções nativas** (ou **F1** fora de um nome) abre uma janela com todas as funções nativas, agrupadas por tema no núcleo (texto, coleção, …) e por `importe` nos módulos. A ficha de cada uma é a mesma de `ajuda("matriz::zeros")`. O filtro casa nome, tema e o resumo (`data` acha `crono::agora` e `formate_data`). **Ctrl+Espaço** mostra sugestões de funções nativas, do arquivo e dos `importe` (escolher `pinte` acrescenta `importe "tela"`); dentro de `importe "` sugere os módulos e os arquivos. **F1** no nome mostra a ficha; dentro de uma chamada também pode mostrar a assinatura e o argumento atual. Erros sob o cursor também aparecem na ajuda de F1. **Esc** fecha as sugestões ou a ficha. Não há balões automáticos ao digitar ou passar o mouse, evitando interrupções e trabalho de análise desnecessário em computadores antigos. **Ctrl+clique** ou **F12** vai para a definição (inclusive em outro arquivo e no próprio `importe`). Erros de sintaxe aparecem sublinhados enquanto digita, com a mensagem na barra de baixo.

**Arquivo → Preferências…** (⌘, no macOS ou Ctrl+, nos demais sistemas) permite escolher uma fonte monoespaçada instalada, ajustar o tamanho e alternar o tema escuro. A prévia, o editor e o console mudam na hora. A Aula salva as alterações automaticamente. **Restaurar fonte e tamanho** volta à fonte padrão do sistema em 11 pt e mantém o tema escolhido.

**Sala de aula**: Ctrl+= / Ctrl+- (ou **Ver → Letra maior** e **Ver → Letra menor**) aumentam e diminuem a letra, Ctrl+0 volta. Em **Arquivo → Preferências…**, a opção **Tema escuro** altera a aparência de menus, painéis, editor e saída. A escolha fica em `~/.config/expressa-aula/prefs`.

Fechar o editor fecha as janelas irmãs (gráficos destacados e Ajuda). O servidor, se estiver no ar, continua. A janela abre maximizada; o código ocupa a maior parte da tela. Em janela estreita os painéis encolhem.

No depurador: a linha atual fica amarela na aba **Execução: arquivo**, uma cópia somente para leitura da fonte executada (inclusive módulos importados). Um erro durante a depuração para na linha em vermelho, com as variáveis visíveis, e Continuar encerra. **Observados** guarda nomes para ver o valor a cada passo; **Variáveis** lista o que está no escopo; **Pilha** as chamadas.

**Parar** fecha essa aba imediatamente e devolve o foco ao editor, enquanto o interpretador termina. Pausas que já estavam na fila não reabrem a visualização. Quando o programa termina normalmente ou encerra após um erro, a aba temporária também fecha. Se você já voltou a editar outra aba, ela continua selecionada.

Erros de **Executar (F5)** permanecem no console e destacam a linha na aba editável quando seu texto corresponde ao código executado. Se houve edições durante a execução, a IDE preserva o cursor e avisa que a posição pertence à versão anterior. **Depurar → Ver código executado** abre essa versão somente quando solicitado; ela fica disponível até a próxima execução preparada ou a troca de projeto. Clicar em erros e na pilha após o término também navega para o editor, sem abrir automaticamente uma cópia somente leitura.

Cada execução usa uma fonte fixa e os pontos de parada definidos ao iniciá-la. Editar ou salvar um arquivo durante a execução não altera o programa em andamento: as mudanças, inclusive nos pontos de parada, valem na próxima execução. O editor mostra um aviso quando a fonte foi editada; **Ver fonte em execução** abre a cópia executada, e **Voltar ao editor** retorna à aba editável. F5/F6 na aba de execução inicia a próxima execução usando a versão atual do editor depois que a anterior terminar.

Os pontos de parada acompanham inserções e exclusões de linhas. Ao apagar o texto de um ponto, ele segue a próxima posição sobrevivente (ou o fim do arquivo); desfazer/refazer acompanha essa posição. Pontos que coincidem aparecem uma só vez. Um círculo cinza vazado indica uma linha sem instrução executável, ou uma fonte com erro de sintaxe; esse ponto fica inativo e é informado na saída ao depurar.


O menu **Arquivo** agrupa os comandos de projeto em duas seções.

- **Local** reúne **Abrir projeto…** para escolher uma pasta e **Projetos recentes…** para voltar a uma das dez últimas pastas usadas.
- **Remoto** reúne **Conectar ao servidor…** e **Servidores anteriores…**. A Aula lembra até dez combinações de servidor e aluno. Ao reconectar, o último projeto usado fica selecionado.

Com um projeto remoto aberto, **Arquivo → Projetos do servidor…** consulta a lista atual e seleciona o projeto em uso. Use as setas e Enter para abrir outro projeto. **Novo projeto…** abre a mesma janela com o cursor no campo de criação. **Sincronização…** mostra os arquivos locais e remotos. A barra de status identifica a pasta ou o servidor e o aluno.

`leia("Seu nome:")` espera a resposta na própria saída: digite e aperte Enter, como num terminal (o interpretador avisa com `<<<EXPRESSA-LEIA>>>`). Na linha de comando:

```bash
expressa --marcador-leia arquivo.lep
```

Em casa: o servidor escuta no loopback, aluno `local`. Na sala: um servidor no computador do professor; os clientes GTK falam por RPC.

## Testes

```bash
cargo test -p expressa-aula -p expressa-aula-server -p expressa-aula-storage
cargo clippy -p expressa-aula -p expressa-aula-server -p expressa-aula-storage --all-targets -- -D warnings
```

Os testes GTK precisam de uma tela disponível e falham explicitamente quando não
conseguem inicializá-la. Em Linux sem sessão gráfica, com Xvfb instalado:

```bash
xvfb-run -a cargo test -p expressa-aula -p expressa-aula-server
```

Com `-- --nocapture`, a mensagem `GTK initialized: executing GUI test assertions`
confirma que o corpo dos testes GTK foi executado. Os testes do controlador de
documentos usam arquivos temporários e dispensam a janela completa da aplicação;
os testes de `execution_state` dispensam também o GTK.
