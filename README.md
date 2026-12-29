# Expressa

Linguagem de programação em **português brasileiro**, para quem quer aprender a escrever código com uma passagem mais simples do que já se sabe da escola para a programação.

Arquivos `.lep`. Índices começam em **0**. Inspirada em SML, Rust, Lua, C, Pascal, D e algumas ideias próprias.

- **Um tipo número** — não há `i16`, `i32`, `i64`, `f32`, `f64`. Contas de caderno são: `0.1 + 0.2` é `0.3`.
- **Pouca ambiguidade** — uma leitura, um significado; o par de bloco combina (`{` com `}`, `inicio` com `fim`).
- **Baterias inclusas** — texto, listas, mapas, arquivo, tela, matemática, matriz, data (`crono`) e gráfico cartesiano, sem baixar biblioteca para o primeiro programa.
- **REPL com introspecção** — `ajuda`, `ajuda escreva`, `ls`, `ls mat`, `tipo`, `tipos`.
- **Editor com executar e depurar** — [expressa-aula](aula/README.md).
- **Manual e exemplos** — [tutorial](docs/tutoriais/basico.md), [avançado](docs/tutoriais/avancado.md), [manual](docs/manual.md), [folha](docs/folha-de-consulta.md), [exemplos/](exemplos/).

Implementada em Rust.

```text
nome = leia("Qual o seu nome? ")
escreva("Olá, " + nome)

notas = [7, 8, 6.5]
soma = 0
para n em notas {
    soma += n
}
escreva("média: " + (soma / tamanho(notas)))
```

## Executando

O binário `expressa` (`expressa.exe` no Windows) no PATH:

```text
expressa                 REPL
expressa prog.lep        arquivo
expressa debug prog.lep  depurador
expressa compilar prog.lep -o prog.lepc
expressa prog.lepc        bytecode previamente compilado
lep-exec prog.lepc [args…]    runner dedicado de programas compilados
```

No REPL: `2 + 3`, `escreva("oi")`, `ajuda("escreva")`. `sair` ou Ctrl+D encerra.
Depois de editar os arquivos importados, execute `.reimporte` para recarregá-los na
mesma sessão e testar as funções atualizadas com as variáveis que você já criou.

Um diretório com `principal.lep` pode ser executado diretamente: `expressa exemplos/tetris-cx`. No programa, `define_opcao(:fechar_janelas, verdadeiro)` fecha suas janelas ao terminar.

Compilar: `cargo build --release` (Rust, edition 2024; CMake e compilador C/C++ para o SDL2 incluído no build gráfico). Binários em `target/release/`, incluindo o runner `lep-exec`, compilado por padrão e incluído nos pacotes `.deb` e no instalador `.exe`. A pipeline empacota com `--profile release-lto` (`target/release-lto/`).

No macOS, `./build-macos.sh` compila a Expressa e o Texted com Rust e as
Command Line Tools da Apple. O script baixa e verifica o CMake, e instala os
binários do Texted em `target/macos-build/texted/bin/`.

### Expressa Aula no macOS 12 ou posterior

Para compilar localmente, instale o mise, o Rust via rustup e as Command Line
Tools da Apple. Na raiz do repositório, execute:

```sh
mise install pixi
mise exec -- pixi run --locked package-macos
```

O Pixi instala as dependências nativas em `.pixi/`. Abra
`target/macos-build/Expressa Aula.app` no Finder ou com
`open "target/macos-build/Expressa Aula.app"`. Esse aplicativo usa as bibliotecas
do ambiente Pixi no caminho em que foram instaladas. Mantenha a pasta `.pixi/`
nesse local.

Em uma sessão gráfica, execute `mise exec -- pixi run --locked test-macos`
para testar a Aula com o GTK na thread principal exigida pelo AppKit.
Depois de gerar o aplicativo, execute `packaging/macos/smoke-ui.sh` para
verificar a assinatura, os recursos e a abertura de uma cópia temporária.

Para gerar um aplicativo independente do ambiente de compilação, instale o
[MacPorts](https://www.macports.org/install.php) para a sua versão do macOS e
execute:

```sh
sudo /opt/local/bin/port install cairo +quartz -x11 pango +quartz -x11 \
  gtk4 +quartz -x11 libadwaita gtksourceview5 +quartz -x11 pkgconfig protobuf3-cpp dylibbundler
./build-macos.sh --aula
```

Copie `target/macos-build/Expressa Aula.app` para Aplicativos. O pacote inclui
as bibliotecas GTK, os exemplos, os tutoriais e os executáveis auxiliares.
Compile em um Mac Intel para gerar o pacote x86_64, ou em um Mac Apple Silicon
para gerar o pacote arm64. O script aplica uma assinatura local ad hoc.

A pipeline do GitHub Actions disponibiliza o aplicativo em arquivos ZIP para
Apple Silicon (arm64) e Intel (x86_64). Esses pacotes requerem macOS 15 ou posterior.

No Windows (MSVC x64), `cargo build --release --all` compila também a Aula.
Com os pacotes nativos extraídos em `deps/gtk/` e `deps/protoc/`
(versões em `deps/versoes.txt`), o Cargo encontra o pkgconf e o protoc
automaticamente. Para executar a interface, ative também as DLLs no PATH:
`Set-ExecutionPolicy -Scope Process Bypass` e `. .\deps\ativar.ps1` no PowerShell.

O backend padrão executa bytecode, sem JIT. Para comparar com o interpretador AST de referência: `expressa --backend ast prog.lep`; `--backend bytecode` seleciona explicitamente a VM. A opção `--ast` apenas imprime a árvore sintática. Veja [a revisão da migração](lang-tasks/BYTECODE-REVIEW.md) e [a comparação de CPU e memória](benchmarks/AST-VS-BYTECODE.md).

O formato [EXB v2](docs/exb.md) inclui fonte para diagnósticos, valida instruções no carregamento e dispensa o `.lep` original. Imports sem extensão seguem o formato do módulo: `.lep` procura `.lep` e `.lepc` procura `.lepc`. Para distribuir, compile também os módulos e preserve as pastas. Veja [a medição de CPU e memória](benchmarks/EXB-V1-REVIEW.md).

Um [perfil mínimo de compilação](docs/runtime-profiles.md) mantém bytecode, EXB e `avalie`, excluindo o executor AST, gráficos, processos e terminal interativo com `--no-default-features`. O build padrão continua completo.

Para gerar pacotes `.deb` para Ubuntu 24.04 e 26.04 via Docker, execute
`./empacotar-deb.sh`. Para escolher outras versões, passe as tags numéricas
das imagens oficiais, por exemplo, `./empacotar-deb.sh 26.10`. Os arquivos
saem em `dist/`.

No Arch Linux x86_64, instale as ferramentas de compilação e gere o pacote
nativo a partir da árvore local:

```sh
sudo pacman -S --needed base-devel
./empacotar-arch.sh --syncdeps
```

O `makepkg` deve rodar como usuário comum. Com `--syncdeps`, ele usa o
`pacman` para instalar as dependências que faltarem. Se `cargo` e `rustc`
já estiverem no `PATH`, o script usa essa instalação do Rust. O pacote completo
sai em `dist/expressa-<versão>-1-x86_64.pkg.tar.zst` e pode ser instalado
com `sudo pacman -U <arquivo-do-pacote>`. Para usar o perfil da pipeline,
execute `CARGO_PROFILE=release-lto ./empacotar-arch.sh --syncdeps`.

### Builds no GitHub

O workflow [Build packages](.github/workflows/build.yml) compila e empacota com o
perfil `release-lto` quando uma tag Git é enviada ao GitHub.

No GitHub, abra **Actions → Build packages → execução → Artifacts** para baixar:

| Artefato | Conteúdo |
| --- | --- |
| `expressa_*-1~ubuntu24.04_amd64.deb` | Pacote para Ubuntu 24.04 |
| `expressa_*-1~ubuntu26.04_amd64.deb` | Pacote para Ubuntu 26.04 |
| `expressa-*-x86_64.pkg.tar.zst` | Pacote para Arch Linux x86_64 |
| `ExpressaAula-*-Setup.exe` | Instalador Windows com executáveis, GTK e runtime do Visual C++ |

Os pacotes incluem o interpretador, visualizador de gráficos, IDE Aula,
servidor e tutoriais. O editor não inicia o `expressa-aula-server`. Na sala,
o professor abre o atalho **Servidor da sala**, com `--bind 0.0.0.0:50051` e
um `--root` absoluto (por exemplo `$HOME/expressa-aula-data` ou
`%LOCALAPPDATA%\Expressa Aula\aula-data`). O padrão `./aula-data` segue a
pasta de trabalho e pode gravar os arquivos dos alunos em `Program Files`.
Libere a porta 50051 no firewall do computador do professor. Os artefatos
ficam disponíveis por **30 dias**. No Windows,
execute `ExpressaAula-*-Setup.exe`; no Ubuntu,
instale o `.deb` correspondente com `sudo apt install ./expressa_*.deb`.
No Arch Linux, use `sudo pacman -U ./expressa-*-x86_64.pkg.tar.zst`.

Os arquivos são produzidos em `dist/` nos runners e enviados diretamente, sem
um ZIP adicional, como artefatos da execução. Esse workflow não publica uma GitHub Release. O workflow separado
**Project storage** mantém seus próprios gatilhos de testes.

Especificação: [especificacao-linguagem.md](docs/especificacao-linguagem.md).
