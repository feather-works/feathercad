# FeatherCAD — instruções de trabalho

**Repositório próprio desde 16/11/2026:** `feather-works/feathercad` (pasta `GitHub/feathercad`). Saiu do FeatherOffice; a pasta `FeatherOffice/feathercad` não existe mais. Não há `Cargo.toml` na raiz: cada crate em `crates/` compila em separado.

**Direção atual — tudo em Rust, interface no pelicano (o app Tauri foi apagado em 14/12/2026)** (o Iced foi apagado da suíte em 02/11/2026).

## ⚠ EM ANDAMENTO (17/11/2026): interface no pelicano — `crates/feathercad` — RETOMAR DAQUI

Pedido do usuário: "passa tudo para Rust usando pelicano". **Feito em 14/12/2026 (pedido do usuário: "tem que fazer tudo
em Rust"):** o app Tauri/TypeScript foi apagado (`src/`, `src-tauri/`, `index.html`, `package*.json`, `test/`, o `.wasm` da
ponte); os textos estão em `crates/feathercad/idiomas/*.json`, os ícones em `crates/feathercad/icones/`. Release v0.2.0
é a primeira só em Rust. **Pacote Linux:** `scripts/deb-linux.sh` (podman, Ubuntu 22.04 → glibc 2.35; compilar na
máquina daqui, glibc 2.43, dá binário que não abre em Debian 12/Ubuntu 22.04/Mint) e `.github/workflows/linux.yml`
(tag `v*` → anexa `.deb`/`.tar.gz` à release); os dois chamam `scripts/empacotar-linux.sh`.
- Arquitetura: a casca fala com o motor **só pela `Ponte`** (`motor.rs`, mesmo contrato JSON do `src/ponte/index.ts`);
  o desenho vem do `quadro` FCQ1 (`quadro.rs`, decodificador com teste contra o motor) e é pintado em `area.rs` (um
  `pelicano::Program`: caminhos montados uma vez por quadro, um por cor/espessura; contornos dos textos guardados na
  1ª pintura). MCP ao vivo em `mcp_vivo.rs` (pedido chega ao `update` por subscription, documento troca de lugar com o
  do `Agente`); segundo FeatherCAD entrega os arquivos ao primeiro (`main.rs`, `pedir_foco`).
- **Feito (17/11/2026, 10 testes, clippy limpo, compila para Windows; conferido por vídeo com `PELICANO_ROTEIRO`+`PELICANO_GRAVAR`):**
  todas as janelas do TS. Abas de desenho (`doc.rs`: **cada aba tem o próprio motor e o próprio Ctrl+Z**; no TS trocar de
  aba regravava o desenho e perdia o histórico), "Alterações não salvas" ao fechar aba e ao sair (um desenho por vez),
  página inicial (`inicio.rs`: Recentes/Projetos, lista/miniaturas em segundo plano), unidade, camadas (`camadas.rs`),
  paleta de propriedades (`propriedades.rs`, Ctrl+1; só os campos que o motor tem — os 3D que o TS listava davam erro),
  Configurações (`configuracoes.rs`: tema/destaque, fundo, Snap/Orto/OSNAP, cota, ângulo do Orto, formato, idioma,
  apelidos, MCP com Testar, Sobre/FPS), hachura, folha (inserir/escala/carimbo) e exportar PDF (`caixas.rs`), faixa
  completa com camada atual e cor/espessura/tipo (`faixa.rs`; ícones SVG do TS em `icones.rs`), cubo de vista de verdade (`cubo.rs`: faces, arestas,
  quinas, arrastar = órbita, bússola, ⌂) e barra de navegação, grade 3D girada, imagens do quadro, abas de layout,
  menu de tipos de snap, avisos flutuantes, Monitor F12 (`feather_ui::monitor`, janela à parte), recarregar quando o
  arquivo muda no disco, MCP ao vivo (testado ponta a ponta com o `feathercad-mcp` real). Preferências em
  `<dados>/br.feathercad.app/config.json` (`config.rs`).
- Consertos de JSON junto: `estender.clique/semLimite/naoSuporta` estavam dentro de `ribbon.botoes` (prompt do Estender
  saía como chave crua); textos fixos do TS ("FRENTE", "Modelo", "Novo layout", cobrir seleção) viraram chaves.
- **Ainda não feito / diferente do TS:** fonte e corpo da interface, "pintar em segundo plano", "texto no movimento" e
  zoom suave (eram da webview); data da página inicial em UTC (sem fuso). **Defeito visto 2×, intermitente:** o pelicano
  desenhou texto errado num campo ("drag", "> e L") com DXF cheio de textos — o valor real estava certo; suspeita no
  cache/atlas de glifos do pelicano; não reproduziu ao repetir.
- Rodar: `cargo run --release --manifest-path crates/feathercad/Cargo.toml [desenho.dxf]`.

Inventário anterior (abaixo) registra funcionalidades do app Tauri (apagado); não presumir que já existem no pelicano.

## Auditoria de 14/12/2026 (corrigido)

- **Perda de desenho na interface:** salvar a aba B fechava a aba A que esperava o "Salvar como" (o pendente agora
  só vale para a aba gravada, `depois_de_salvar(id)`); dois "Salvar como" abertos trocavam de desenho
  (`Msg::Destino(id, …)`, sem o campo `salvando`); caixa aberta (carimbo, escala, PDF…) sobrevivia à troca de aba
  (`ativar` fecha a caixa); faixa/propriedades guardadas pela posição da aba agiam na camada errada (chave = `Doc::id`);
  nuvem `.csv` virava aba `<nome>.dxf` e podia sobrescrever o DXF de mesmo nome (agora fica sem arquivo); segunda
  janela apagava o socket da primeira (`DONO_DO_CANAL`); `dxf_perderia` recalculado ao recarregar do disco e passado
  ao MCP ao vivo; `cad_salvar` da IA no mesmo arquivo não gera mais "mudou no disco".
- **Motor:** aparar contorno fechado com um corte só apagava a forma; copiar/matriz/espelhar/aparar/concordância
  perdiam espessura e tipo de linha; aparar/estender/deslocar/concordância zeravam o Z; trocar de comando por botão
  jogava fora a polilinha em andamento; janela cruzando pegava linha colinear distante; colar herdava o grupo; arco de
  3 pontos impreciso em UTM; `1e308m` virava ponto infinito.
- **Arquivos:** preto gravava como ACI 18 (vermelho); arco horário de HATCH com ângulo errado; layouts de papel não
  ativos sumiam sem aviso (agora avisam; ainda não são lidos); `.fcdz` com NaN não abria mais (recusa gravar);
  emoji no DXF (par UTF-16) e CP1252 0x80–0x9F. (A regra `dxf_mais_novo_que_r12` saiu em 22/12: ver "DXF R2004".)
- **MCP:** expressão do `cad_lote` com teto de aninhamento (200) e de tamanho (5000 peças); `cad_salvar` recusa
  regravar um DXF que perderia objetos sem `sobrescrever`; tetos em `cad_tabela_estacas`/`cad_greide`
  (`linhas_no_passo`), `cad_via` (espaço dos dormentes), `cad_topografia`/`cad_tin` (10 mil níveis),
  `cad_alinhamento_ajustar` (20 voltas), `cad_malha_coordenadas` (50 mil cruzamentos); o proxy ao vivo não repassa
  `tools/call` sem `id`; pedido inválido recebe -32600; o lote de exemplo `eletrica` roda (teste cobre todos).
- **Plano do objeto (OCS, 23/12/2026):** `dxf/plano.rs`. Virado para baixo (230 < 0) é espelhado; de lado passa pela conta 3D
  e aparece visto de cima (curva vira polilinha; texto e área de perfil somem). O bloco de lado ganha uma cópia já nesse
  plano, `NOME_VISTAn`. MTEXT não tem OCS.
- **Ficou de fora:** HATCH com spline + objetos associados.

## Opinião, miniaturas e arrasto (21/12/2026)

- **Enviar opinião** (`feather_ui::opiniao`, v0.3.21; `App::opiniao`): Configurações ▸ Sobre, e sozinha uma vez, na 10ª
  abertura sem arquivo (`Config::aberturas`; não pergunta se a conta não ficou gravada). Nada do desenho vai junto e o
  app não acessa a rede: `arquivos::abrir_endereco` entrega o rascunho ao programa de e-mail ou ao navegador. Com ela
  aberta, `App::tecla` só deixa passar o Esc. Os textos em inglês ficam em `featherUi` no `en-US.json` (chave = o texto
  em português; um teste confere todos).
- **Miniaturas:** cada uma guarda a data do arquivo de quando foi pedida (`Inicio::faltando`); arquivo salvo depois pede
  outra, e a velha fica na tela até a nova chegar. `App::update` pede ao voltar à página inicial, inclusive ao fechar a
  última aba.
- **Arrastar objetos:** `Doc::arrastados` monta a cena do que está preso ao cursor uma vez e, a cada movimento, só muda o
  `desvio` com que ela é pintada; refaz se a vista, o desenho, a seleção ou o tema mudam, e sempre com a vista girada.
  Por isso `quadro::montar_deslocado` não recorta pela janela; `Cena::pintar` pula os textos fora dela.
  Medido em release, por movimento do mouse: 50 mil linhas + 5 mil textos, 63 ms → 1,2 ms; 2 mil + 200, 0,75 → 0,02 ms.
- `config.json` estragado vira `config.json.ruim` em vez de ser regravado por cima ao abrir.
- **Trocar a unidade** (`definir_unidade`) não converte nada: a escala das janelas de layout muda junto, para elas seguirem
  mostrando o mesmo pedaço (DXF marcado em pés e desenhado em mm: 1:304,8 vira 1:1).
- **Snap** (22/12/2026): `snap::achar` percorre só as caixas das entidades (`Documento::caixas_do_snap`, 32 bytes cada, uma
  vez por `versao`, como o mapa de ids) e abre as que contêm o cursor. A camada é conferida na hora. Por movimento: 2 mil
  0,063 → 0,006 ms; 50 mil 1,6 → 0,17; 200 mil 6,6 → 0,64. O 1º movimento depois de editar refaz as caixas e custa
  de 6 a 13 ms em 200 mil. Medir: `cargo run --release --example medir_snap` no core.
- **Visto e não corrigido:** imagem arrastada só mostra o contorno (`Cena::pintar` não desenha `imagens`); a folga de recorte de polilinha com arco
  ignora o trecho que fecha e bulge maior que 1 (`segmentos_da`), a barriga pode sumir na beira da tela; em janela de
  800×480 o aviso fica em parte atrás do diálogo.

## Uso de quem vem do AutoCAD (21/12/2026)

- **PDF no papel da folha:** `AUTO` (padrão quando há folha inserida) usa o papel dela; `FOLHA` é o mesmo, hoje certo em metros.
- **Linha de comando:** Enter vazio repete o último comando; o espaço confirma onde `Sessao::espaco_confirma` deixa; os
  apelidos do AutoCAD valem também em pt-BR; `U`/Ctrl+Z no meio do comando tira só o último ponto; `C` fecha a linha.
  O foco do campo não chega ao app: `App::no_comando` o deduz para um só Esc cancelar e limpar.
- **Escolher objeto** (`Sessao::escolhendo_objeto`) usa o ponto cru do mouse; só quem marca ponto usa snap, grade e orto. Em
  "Selecione os objetos" o clique soma e Shift tira (Esticar segue com a última janela). Passo do F9: 10 mm em mm, cm e
  m; meia polegada em `in` e `ft`.
- **Recuperação** (`recuperacao.rs`): cópia `.fcdz` por minuto de cada desenho por salvar que mudou, em
  `<dados>/recuperacao/<execução>/` com trava; a cópia do documento sai na janela, compactar e gravar em segundo plano.
  Salvar ou fechar apaga; depois de uma queda os desenhos voltam em abas, sem arquivo e por salvar.
  O desenho que derruba o app ao abrir é pulado na vez seguinte (marca `abrindo`), e a cópia fica na pasta que o aviso diz.
  A cópia que não abre vai para `recuperacao/nao-abriram/`. A cópia do documento em memória roda na thread da janela, uma
  vez por minuto.

## Auditoria de 19/11/2026 (corrigido)

- **Arquivos:** HATCH com contagem `79` absurda travava a abertura; handles `330` com letras derrubavam hachura com ilha;
  POLYLINE 3D (as curvas de nível que o próprio app grava) era descartada ao reabrir; `.fcdz` e DXF agora guardam o
  espaço de papel (`espaco`, `67 1`) e os `layouts`; `.fcdz` recusa o que passa de 1 GB descompactado; no máximo
  200 mil inserções por DXF (MINSERT). Gravações: `.parcial` + `sync_all` + rename (app e MCP).
- **Motor:** aparar polilinha fechada no trecho que passa pelo vértice 0; `2,5` em pt-BR é distância (a vírgula só
  separa coordenadas quando o decimal não é vírgula); desfazer em lote numa passada só (`aplicar_lote_simples`) e a
  entidade apagada volta no mesmo lugar da ordem de desenho (a lista fica em ordem de id); cota/bloco/símbolo usam
  `Passo::AdicionouBloco` em vez de copiar o desenho inteiro; trocar de layout não marca o desenho como alterado.
  `viewport_inserir` (sem uso) saiu da ponte e do TS. `geom::dentro_do_laco` e `geom::distancia_ao_segmento` são as
  únicas cópias (o cruzamento de retas segue com 3 versões de tolerâncias diferentes — juntar exige testar cada uso).
- **MCP:** ao vivo, `cad_novo`/`cad_abrir`/`cad_importar {substituir}`/`cad_modelo ferrovia` recusam com alteração não
  salva, a menos de `descartar: true`; `cad_modelo` não cabe em `cad_lote` (modelo que chamava a si mesmo estourava a
  pilha); `arranjo` até 200×200, grade do luminotécnico com teto de ~5·10⁷ contas, `decimais` até 12; `cad_ver
  {arquivo}` pede `sobrescrever`; `cad_topografia {caminho}` não troca mais o arquivo da aba pelo `.csv`; pedido ao vivo
  que venceu os 300 s não roda mais depois.
- **Interface pelicano:** Salvar pela pergunta "Alterações não salvas" grava a aba perguntada (`Doc::id`, não o
  índice); Descartar ao sair fecha a aba; o aviso "mudou no disco" volta a valer após salvar/recarregar; Ctrl+S sobre
  DXF que perdeu algo ao abrir mostra o que se perderia e só então vira "Salvar como" (`Doc::dxf_perderia`); arrastar a vista desenha no
  máximo um quadro a cada 16 ms. O app Tauri não recebeu estes consertos da casca (vai ser apagado).

## Espaço do papel (22/12/2026)

- **Onde**: motor em `core/papel.rs`, pedidos em `ponte/papel.rs` (`papel_ver`, `papel_acao`, `quadro_viewport`), tela em
  `feathercad/src/papel.rs`. O papel é em **milímetros**, origem no canto de baixo à esquerda da folha.
- **Três estados do `Documento`, nenhum vai ao arquivo**: `aba` (o layout na tela), `viewport_aberta` e `espaco_ativo` (onde
  se desenha e se escolhe; sai dos dois por `acertar_espaco`). `visivel()` e `caixa()` são **do espaço ativo**: snap,
  seleção, aparar etc. já ficam no espaço certo. Quem quer outro espaço usa `visivel_em`/`caixa_em`.
- **A viewport é uma `Vista`** (`vista_da_viewport`), sem copiar nada. O mouse passa por `Ponte::mouse`, que troca a vista
  da tela pela do Modelo quando se está dentro de uma. `escala_modelo` é o denominador; `0` = automática (a menor escala
  padrão em que o desenho cabe, calculada na hora e nunca gravada: abrir a aba não suja o arquivo).
- **Editar (passo 4)**: duplo clique dentro da moldura entra na viewport, fora dela sai (`viewport_duplo_clique`). Dentro, a
  roda e o botão do meio mexem no Modelo (`viewport_navegar`; devolve `null` quando quem anda é a folha: fora de uma viewport
  ou com ela travada). Navegação seguida é **um** passo de desfazer. Nome, papel, orientação, escala, trava e apagar ficam em
  `Caixa::Layout` (`layout_configurar`/`layout_apagar`).
- **Moldura**: clicar na borda escolhe (`NaTela::escolhida`, só da tela), puxar a borda move, puxar um canto muda o tamanho
  (`viewport_moldura`), Delete apaga. O arrasto é da casca e só vai ao motor ao soltar; não usa snap nem orto.
- **Desempenho**: a cena de cada viewport cobre o dobro da parte à vista e só se translada enquanto a escala e
  `versao_do_modelo()` são as mesmas.
  Medido (50 mil objetos, duas molduras, compilação de teste): zoom na folha 30 ms, zoom dentro 15 ms, o resto < 1 ms.
- **`.fcdz` formato 2** só quando há algo no papel (`papel_de_fabrica()` = não há; aí grava 1 e a versão anterior abre). A
  versão anterior **recusa** o 2 com aviso: ela ignoraria o que não conhece e misturaria o papel no desenho. Formato 1 lido:
  o que foi desenhado com a aba aberta vem para o Modelo, onde aparecia (`aviso.papelNoModelo`).
  **Formato 3** só com o desenho em polegada ou pé, ou com máscara (a versão anterior o abriria como sem unidade, ou com a
  máscara cheia de cor).
- **Unidades**: `mm`, `cm`, `m`, `in`, `ft` (`Unidade`, com o fator e o `$INSUNITS`). Abrir nunca converte a geometria. DXF em
  `in`/`ft` pede para conferir a escala (`feathercad_io::conferir_unidade`), fora de `Aberto::avisos`: esses são perdas e
  barram o gravar por cima. Cota arquitetônica (5'-3") não existe.
- **PDF**: `pdf::exportar_layouts` (uma página por layout, no papel dele, 1:1; a moldura da viewport não sai). O das folhas
  do Modelo não mudou e não vê o papel.
- **DXF lido** (`leitor::montar_papeis`, 23/12/2026): cada papel entra com nome, tamanho e as `VIEWPORT` dele (escala, centro,
  trava); o canto dos limites do LAYOUT é o canto da folha, e o que é de papel vai junto para mm. Fica como antes, com aviso, a
  janela girada, em perspectiva, recortada, desligada ou com camada congelada só nela (o motor não tem isso).
- **DXF gravado (R2004)** (23/12/2026): todos os layouts vão, o primeiro como papel ativo (`*Paper_Space`, em ENTITIES) e os
  outros em `*Paper_Space0`… (em BLOCKS), cada um com a `VIEWPORT` 1, que é a folha. O DXF não tem escala automática: vai a
  resolvida, com a marca `FEATHERCAD` (XDATA), e na volta ela só vale se a escala e o centro ainda forem os mesmos. As janelas
  ficam na camada `FEATHERCAD_JANELAS`, que não plota e não volta para o desenho. Papel de fábrica sai sem janelas. O R12
  continua sem layout (`aviso.layoutNaoGravado`).
- O MCP ao vivo trabalha sempre no Modelo (`trabalhar_no_modelo`/`retomar_aba` no `mcp_vivo.rs`).

## Onde está cada coisa

- `README.md` — o que é, formatos (`.fcdz`, `.dxf`), versões de DXF.
- `docs/INTERFACE.md` — composição da tela (referência AutoCAD LT 2026),
  Ribbon com várias sub-abas, quem é dono de quê, ordem sugerida.
- `docs/DESDE-O-DIA-1.md` — o que o FeatherSheet fez tarde e aqui nasce
- `docs/ATALHOS.md` — as teclas e os apelidos do AutoCAD, e onde cada um mora.
- `docs/FUNCIONALIDADES.md` — o que do AutoCAD 2D entra, em que fase, e o que não entra.
  certo: língua em JSON, motor só Rust, lints ligados, fonte única da Ribbon.
- `docs/DXF-REFERENCIA.md` — estrutura do DXF (ezdxf).
- `docs/PLANO-MCP.md` — plano (01/10/2026) para o MCP fazer sozinho o que hoje exige Python:
  formato `.fct`, tabela/gráfico/detalhe, alinhamento/superelevação/greide/via, nuvem de pontos;
  com os valores de referência do projeto ferroviário de teste.
- `docs/PLANO-10X.md` — plano (07/10/2026) para superar o CADCraft (`storytold/cadcraft`): metas medíveis,
  fase 0 = seleção em desenho pesado (mapa de ids + R-tree), depois 2D diário, DXF R2000+/DWG, layout de papel.
- `testes/amostras/` (ezdxf, ver `LEIA-ME.md`) e `testes/amostras-terceiros/`
  — corpus para o teste de ida e volta.

## Arquitetura (o que existe)

- `crates/feathercad-core` — motor: `documento` (camadas, entidades, desfazer),
  `cursor` (snap/orto/grade), `vista` (zoom/pan), `sessao` (ferramenta, linha
  de comando, interruptores), `atalhos` (teclas do AutoCAD), `comandos`
  (apelidos por língua), `formato` (número na língua), `quadro` (binário).
- `crates/feathercad-io` — `dxf::leitor` (cerca de 20 tipos de entidade; o que não lê vira
  aviso), `dxf::escritor_2004` (**R2004/AC1018, o padrão**), `dxf::escritor` (R12, para programas antigos), `fcdz` (ZIP + JSON), `aci`, `inicio`
  (recentes, pastas de projeto, listagem — tudo local). Testado contra as 46
  amostras de `testes/` (todas abrem; o que não é `LINE` é avisado).
- **Distância digitada** (29/09/2026, `sessao.rs::ler_ponto`): com uma ferramenta que tem ponto
  anterior (linha, polilinha, mover/copiar, retângulo…), um número solto vira ponto **a essa
  distância, na direção do cursor** (já com orto/snap, guardado pela ponte em `ultimo_cursor`);
  no círculo, com o centro marcado, é o raio. O número vale na unidade do desenho; aceita
  sufixo (`10cm`, `2,5m`, `300mm`, `6in`, `2ft`) e converte. Sem direção (cursor parado na base) a linha de
  comando avisa (`comando.semDirecao`).
- **Tamanho da cota**: Configurações → Desenho; `cota_tamanho_definir` (Rust, `Sessao::altura_cota`,
  `None` = o do texto). A preferência fica no `localStorage` (`feathercad.cota`, na unidade do
  desenho) e é reenviada ao motor na largada — não vai dentro do arquivo.
- **Ângulo na linha de comando** (29/09/2026, como no AutoCAD; `sessao.rs::ler_ponto` e `digitar`): polar
  `@10<45` (a partir do ponto anterior) e `10<45` (a partir da origem); ângulo em graus, anti-horário do
  eixo X, distância com unidade opcional (`@50cm<30`, decimal na língua: `@2,5<30`). `<45` sozinho, com um
  ponto anterior, **trava a direção** (`Sessao::angulo_travado` → `Ajudas.direcao`: o cursor passa a andar
  só nessa reta) e a próxima distância digitada sai nela; o lado (frente/trás) é o que o cursor indica.
  A trava some no próximo ponto, ao cancelar ou ao trocar de comando.
- **Projeto ferroviário completo (04/10/2026, feito e testado, commitado):** `exemplos/ferrovia_completa.py nuvem.csv saida_base [--vivo] [--so C6,T7]` (módulos
  `ferrovia_lib/_elementos/_nuvem/_resumo.py`) dirige o MCP: `cad_modelo ferrovia` (18 folhas-base, agora com **perfil longitudinal** em A1 e greide compensado) +
  **uma folha A3 por curva e por tangente** (criticidade, aterro/escavação, dormentes) + **folha da nuvem de pontos** com detalhe geográfico + **resumo/quantitativos**;
  renumera o carimbo e grava `.fcdz/.dxf/.pdf` (47 folhas no caso de teste, 41 s). **Por pedido do usuário o cálculo auxiliar é em Python** (a meta "sem Python" do
  plano ficou de lado aqui); o que já estava em Rust ficou: `viario/criticidade.rs` (Criterios ajustáveis, `analisar`), `geodesia.rs` (UTM→graus; a zona 23 S é
  premissa), `perfil.rs`, e as ferramentas `cad_analise`, `cad_geografico`, `cad_alinhamento_ponto {de,ate,passo}`, `cad_tabela_estacas {de,ate}`, `cad_verificar {limite}`.
  Achados do caso de teste: ripagem de 0,8 m deixa C6 e T1 CRÍTICOS; 17 em ATENÇÃO; **282 de 299 pares têm os 2 trilhos na mesma cota** (cota copiada, a superelevação
  medida não é confiável); aterro ≈ escavação ≈ 420 m³ (estimativa, plataforma de 4 m). Limites: limiares da criticidade são premissas (não norma); volumes sem seção do terreno.
- **MCP e cores/tema (04/10/2026, feito e testado):** o prompt inicial (`rpc.rs::INSTRUCOES`) agora manda escolher cores que contrastem com o fundo do tema
  (claro/escuro): #FFFFFF e #000000 são automáticos (`quadro::cor_na_tela` troca), nada quase branco no tema claro nem quase preto no escuro. O app informa o
  tema ao motor pelos pedidos de `quadro` (`Ponte::tema_claro`), o `mcp_vivo` o passa ao `Agente.tema_claro`, `cad_resumo` devolve `tema`, e `cad_criar` devolve
  `aviso` quando a cor (ou a da camada) tem contraste < 2 com o fundo (`cores.rs`). Cores do modelo `ferrovia` e do carimbo (`CARIMBO` era #E0E0E0, sumia no tema
  claro) foram escurecidas. Falta: avisar também nas outras ferramentas que aceitam `cor` (via, tabela, gráfico…) e nas cores por camada de `cad_camadas`.
- **MCP: plano de 01/10 (04/10/2026, feito, testado, não commitado):** ver o topo de `docs/PLANO-MCP.md`. Em resumo: `cad_modelo ferrovia` (e modelos do
  usuário em `~/.config/feathercad/modelos/*.json`, que rodam como `cad_lote`), `cad_alinhamento/_ajustar`, `cad_superelevacao`, `cad_greide`, `cad_via`
  (trilho/dormente vêm de `biblioteca/ferrovia/*.fct`), `cad_nuvem_secoes|feicoes (trilhos, bordos)|qualidade`, `cad_tabela_estacas`, `cad_projetar`,
  `.fct` com `camera`+`L3`/`P3`, `cad_pdf papel:"auto"`, `cad_verificar {leiaute}`. Falta `meio-fio` (HATCH no DXF: feito em 22/12).
- **MCP guia a IA: `cad_projeto` (04/10/2026, `receita.rs`, feito e testado, não commitado):** funil pedido pelo usuário. Pedido SIMPLES (desenhar um círculo) vai direto
  às ferramentas; pedido de PROJETO começa por `cad_projeto {acao:iniciar}` → pergunta a disciplina (elétrica/civil/ferroviário) → `escolher {caminho:[…]}` até a
  RECEITA (perguntar antes, regras, fases e itens obrigatórios com a ferramenta de cada um) → `status {caminho}` confere cada item contra o desenho aberto
  (camadas/textos esperados; `feito|pendente|manual`), dá o `proximo` passo e **o equilíbrio por folha** (ocupação da área útil, caixas NOTAS/LEGENDA vazias; limiar 60 %,
  calibrado nos A1 de referência: 89–98 %). Receitas: `eletrica/luminotecnico` (completa), `eletrica/eletrica_geral` (básica), `civil/planta_baixa` (esboço),
  `ferroviario/tracado_nuvem` (aponta a cadeia viária existente); `outra` = projeto sem receita. Receita nova = entrada em `receita.rs` (itens com `Detecta`).
  As `INSTRUCOES` do MCP (`rpc.rs`) mandam usar o funil só em pedido de projeto. O v3 do galpão passa nos itens (23/26) mas **reprova no equilíbrio** (31–50 % de ocupação).
- **MCP elétrico: lições do apartamento (04/11/2026, feito e testado, não commitado):** `cad_parede`, `cad_ambiente`,
  `cad_ramais`, `cad_simbolo {encostar, bloco}`, `cad_contar {simbolos}`, leiaute ligado no `cad_salvar`; detalhes na
  "Fase elétrica" de `docs/PLANO-MCP.md`. **Para testar uma correção do MCP**: `cargo build --release` no
  `crates/feathercad-mcp` e reiniciar o MCP; a sessão em curso continua com o binário antigo.
  O `serverInfo` diz o commit do binário (`0.1.0+cd91d4a.2026-12-22`); mudança não commitada não aparece nele.
- **Avisos do motor no MCP** saem como frase (`frases.rs`, lendo o `idiomas/pt-BR.json` do app): chave `aviso.*` nova em
  core/io precisa da frase no JSON, e um teste do MCP confere.
- Botão e atalho usam o **nome interno** do comando (`executar`); o texto
  digitado só vale pela tabela da língua (no en-US `LINHA` não existe).

## Decisões

- **Língua em JSON desde o primeiro texto** (`src/idiomas/<código>.json`,
  como no FeatherSheet), inclusive nome/alias de comando por língua; ver
  `docs/DESDE-O-DIA-1.md`. Nenhum texto de interface no código.
- Sem conta, login, nuvem ou loja (regra 5 da suíte). A aba "Colaborar" do
  AutoCAD, se existir, só faz coisa local (comparar, exportar).
- Ribbon com **sub-abas como dados**: aba nova entra sem tocar nas outras.
  Comando novo entra na Ribbon **e** no menu, a partir da mesma fonte.
- Primeira sub-aba: **Início** (Home). As demais são descritas e confirmadas
  uma por vez antes de codar.

## ⚠ EM ANDAMENTO (29/09/2026): blocos (INSERT) — RETOMAR DAQUI

**FEITO em 29/09 (a, b, c):** leitor de BLOCK/INSERT/DIMENSION (`leitor.rs`: `Leitura`, `numerar_blocos`, aviso
`aviso.dentroDeBlocos`), escritor da seção BLOCKS + INSERT, `.fcdz` com `blocos`, testes em `tests/arquivos.rs`
("blocos (INSERT)"). Não há biblioteca de blocos: só existem os do arquivo aberto (o comando INSERIR pede o nome;
a lista para escolher entrou: `Estado.blocos` enquanto o Inserir espera o nome, botões na linha de comando). `ATTRIB` visível vira `TEXT` solto
(sem ligação com o bloco); `ATTDEF` e `ATTRIB` invisível são pulados com `aviso.atributoSolto`. **MTEXT e HATCH (e) FEITOS em 29/09:** `MTEXT` vira um `Texto` por linha (`limpar_mtext`, ancoragem `71`,
entrelinha 5/3 da altura; quebra nos espaços pela largura `41`, com a medida do PDF, `largura_do_conteudo`; colunas saem uma
embaixo da outra; o miolo do objeto embutido `101` fica em `Objeto::embutido`, fora das tags da entidade). `HATCH` = `Geometria::Hachura{contornos, padrao,
nome}` (contorno de polilinha ou arestas linha/arco/elipse/spline-pelo-polígono-de-controle; `padrao` vazio = sólida).
O quadro ganhou a seção de **preenchimentos** (`FCQ1`: contador após os textos, par-ímpar) — sólida vira área cheia,
de padrão vira linhas recortadas pelo contorno (linha contínua, tracejado não; se as linhas ficam a < 3 px, vira
preenchimento). O deslocamento do padrão no DXF está em coordenadas do **mundo**. **Limites:** o DXF R12 (hoje só a opção para programas antigos)
**não tem HATCH** — ela vira `SOLID`/`LINE` (ver abaixo) e só o `.fcdz` guarda a hachura de verdade; gradiente vira sólida da cor
da entidade; ilha/detecção de contorno pelo desenho e criar hachura (comando) não existem. `serde_json` ganhou
`float_roundtrip` (o `.fcdz` perdia a última casa dos decimais). **Bateria (29/09):** `corpus_de_amostras_abre_sem_panico` exige que **todos os 46 DXF** de `testes/` abram, gravem em
DXF e `.fcdz` e reabram; relatório por arquivo: `cargo test --manifest-path crates/feathercad-io/Cargo.toml bateria
-- --nocapture --ignored`. Lidos desde 29/09 (tarde): ELLIPSE e SPLINE (viram `Polilinha` amostrada; spline = B-spline racional, de Boor),
SOLID/TRACE (viram `Hachura` sólida, cantos na ordem 1-2-4-3), 3DFACE (contorno fechado, Z some), POINT
(`Geometria::Ponto`, cruz de 3 px), MINSERT (matriz expandida, máx. 5000), ACAD_TABLE / ARC_DIMENSION /
LARGE_RADIAL_DIMENSION (INSERT do bloco anônimo). MULTILEADER (linhas até o pouso + dogleg + texto, com o topo no ponto, o lado do `171` e o giro do `42`) e
LEADER (polilinha pelos vértices, reta também no trajeto spline), os dois com a ponta de seta (`Setas`: cheia, `_Dot`, `_Open*`, `_None`; outros blocos saem cheios). No PDF a ponta pequena sai na cor da linha (`ponta_de_seta`; o triângulo esguio até 21 mm), sem o clareamento dos fundos de peça; o preenchimento claro só vira preto se o menor lado tem até 3,5 mm ou se é branco puro (cor 7). **Máscara (WIPEOUT):** é uma
`Hachura` sem padrão de nome `documento::MASCARA` (`Geometria::eh_mascara`): cobre o que vem antes dela na lista e nada do que vem
depois. O FCQ1 guarda os cortes no fim (sem máscara a seção não existe) e quem pinta (`area.rs`, `imagem.rs` do MCP, `pdf.rs`) vai
faixa a faixa; no PDF cada pedaço sai no `/OC` da sua camada, e o quadro de cada camada traz os cortes de todas. Na vista girada
não corta. A ordem vem do `SORTENTSTABLE` (`Ordem`, no leitor), usado só se o arquivo tem máscara (sem ela, aviso como antes);
invertida ou com o recorte desligado fica de fora (`aviso.mascaraIgnorada`). Grava no R2004; o R12 não tem
(`aviso.mascaraNaoGravada`). REGION do R2013+: `dxf/regiao.rs` lê o contorno do SAB na seção `ACDSDATA` (reta, círculo, elipse, NURBS) e ela entra como polilinha fechada, uma por laço; a de R2010 para trás e a que não se reconhece ficam com o aviso. OLE2FRAME que é uma figura só: `dxf/colado.rs` tira o PNG e o recorte do EMF+ e ela vira `Geometria::Imagem` embutida (`figura.rs`: o campo `arquivo` é `data:image/png;base64,…`, até 64 KB; vai no `.fcdz`). O objeto OLE original vai comprimido depois do fim do PNG (`figura::origem`), e o R2004 o grava de volta como `OLE2FRAME`; girado, espelhado, maior que os 64 KB ou no R12, avisa. **Imagens no PDF:** saem por baixo do resto da faixa, com transparência (`escrever_imagens`, `objetos_da_imagem`); sem o arquivo, contam em `pdf::perdas`. A imagem que a IA vê também as desenha (`desenhar_figuras`). Ainda de fora (aviso): planilha e texto colados, RAY/XLINE (linhas infinitas), 3DSOLID, MESH. **DXF R12 gravado:** elipse/spline saem como POLYLINE; hachura de padrão
sai como `LINE`s (traço contínuo) e sólida sem ilha como triângulos `SOLID` (`geom::triangular`, corte de orelhas) —
avisa `aviso.hachuraDecomposta`; sólida com ilha sai em trapézios `SOLID` (`geom::faixas_cheias`), e a que passa do
teto (ou padrão com > 20 mil traços) sai só com o contorno: `aviso.hachuraSoContorno`. O `.fcdz` guarda a hachura de verdade. Não há `.dwg` (formato fechado).
**Falta d) reiniciar o app.** O texto abaixo é o plano original.
  **Invisível no arquivo** (`60 = 1`, as peças que o bloco dinâmico esconde) fica de fora com `aviso.invisivelIgnorado`: o motor não tem objeto
  invisível. **Hachura de padrão** só vira mancha pelo espaço que se enxerga (`espaco_visivel`: conta os vãos da família tracejada, como na brita).
  O `inicio.json` só se muda por `arquivos::mudar_em`, com a vez presa em `inicio.trava`.

**Altura de texto = altura da maiúscula**, na tela (`area.rs::parte_da_maiuscula`), na imagem do MCP (`fonte.rs::altura_da_fonte`)
e no PDF. **Limites de tela não valem no papel** (`Contexto::papel` em `quadro.rs`): o PDF leva texto de qualquer tamanho, só troca
hachura por mancha abaixo de 0,5 pt entre linhas, e deixa de fora os pontos de bloco em camada sem "Plotar" (cotas). Só os pontos:
há carimbo real com o logotipo numa camada dessas.
**Largura da letra:** `Propriedades::largura_texto` (o `41` do TEXT, o `\W` do MTEXT), um f32 a mais no Texto do FCQ1; tela, PDF, MCP,
DXF e `.fcdz` a levam. No MTEXT cada linha tem a altura (`\H`) e a largura do começo dela; troca no meio da linha não aparece. No painel de
propriedades é "Largura da letra" (só muda os textos da seleção). Falta: a caixa do texto (`documento::caixa_do_texto`: clique, janela, silhueta) ainda conta a largura normal.

**Perguntas ainda sem resposta do usuário** (`docs/FUNCIONALIDADES.md`, fim): hachura na fase 1? linguagem de
macro (só `.SCR` ou a da suíte)? georreferência só UTM/WGS84? importar PDF vetorial pelo FeatherPDF?

## ✅ Edição da aba Início (29/09/2026, noite) — feito, testado, **não commitado**

Comandos novos (todos no Rust; botões da faixa ligados; apelidos pt/en em `comandos.<língua>.json`):
**apagar, mover, copiar, girar, escala, espelhar, esticar, matriz, aparar, concordância, retângulo, elipse, hachura.**
- **Fluxo** (como o AutoCAD): com objetos já selecionados o comando pula a escolha; senão pede objetos + Enter. Mover/copiar/girar/
  escala: ponto base, depois destino (girar e escala também aceitam número digitado; escala clicada = distância). Copiar repete até
  Enter. Espelhar mantém o original (sem a pergunta de apagar). Esticar exige janela cruzando. Matriz: digita `linhas colunas
  espaço-linha espaço-coluna` (máx. 10 mil cópias). Aparar: cada clique apara o trecho entre os dois cortes vizinhos (as arestas
  são todas as outras formas; linha, arco, círculo, polilinha só de trechos retos). Concordância: só entre 2 linhas; raio digitado
  no prompt (0 = só encontrar). Hachura: clique **dentro** de círculo/polilinha fechada → o menor contorno que contém o ponto, com os
  contornos fechados de dentro como ilhas; `S`/`P` alterna sólida/linhas a 45°. Retângulo = polilinha fechada; elipse = polilinha de 72 lados.
- **Histórico:** uma edição = **um** Ctrl+Z (`Documento::aplicar_mudancas` com `Passo::Lote`; `Mudanca::{Novo, Remover, Trocar}`).
- **Módulos:** `edicao.rs` (transformar, esticar, escolher, janela, matriz, retângulo, elipse), `aparar.rs` (aparar, concordância,
  hachura por ponto), `edicao_sessao.rs` (seleção e fluxo dos comandos), `geom::Transf::{mover,girar,escalar,espelhar,inversa}`.
- **Hachura por linhas soltas** (29/09/2026, `regiao.rs`): clicar dentro de uma área delimitada por linhas/arcos/polilinhas
  soltas (um quadrado de quatro linhas) também hachura: as curvas viram segmentos, são cortadas onde se cruzam ou encostam
  (T inclusive), as pontas soltas caem, e a menor face que contém o ponto vence. Abertura no contorno = sem região (como no
  AutoCAD). Círculo/polilinha fechada continuam tendo prioridade (com bulge exato) quando são o menor contorno. Ilhas só
  entre contornos fechados; blocos e texto não delimitam; teto de 20 mil segmentos.
- **Limites conhecidos:** aparar não trata polilinha com arco nem texto/bloco; sem pegas (grips); **Estender (`EX`, 30/09/2026, `estender.rs`, não commitado)**: clique perto da ponta de linha, arco ou polilinha aberta (trechos retos) leva a ponta até a primeira outra forma visível no caminho (as mesmas arestas do Aparar; sem "borda implícita" nem escolha prévia das arestas); falta polilinha com arco e a opção de estender ao encontro de uma projeção; **Deslocar (`O`, 30/09/2026, `deslocar.rs`, não commitado)**: linha, círculo, arco e polilinha só de trechos retos (quinas em esquadro; recusa se a distância engole o contorno), distância digitada fica guardada e `0` = passar pelo ponto clicado, repete até Enter; falta polilinha com arco; o espelho de bloco
  usa escala Y negativa; a seleção não mostra "N selecionados" na tela (só no histórico). Janela é por 2 cliques (arrastar ainda não).
- **Desempenho:** o desenho no canvas agora agrupa os segmentos por cor (um `stroke` por cor, não por segmento) e o cursor consulta o
  motor 1× por quadro de tela (antes: a cada evento do mouse) — corrigia a lentidão com muitos elementos sem gastar CPU/RAM.

## ✅ Camadas, propriedades e o resto da aba Início (29/09/2026, noite) — feito, testado, **não commitado**

- `Camada{nome, cor, ligada, congelada, bloqueada, plotar, tipo_linha, espessura, transparencia}`. Congelada some do desenho e das escolhas;
  bloqueada aparece mas **não se escolhe nem se edita**; transparência mistura a cor com o fundo (`quadro::misturar_com_o_fundo`);
  espessura e tipo de linha da camada valem para o objeto "por camada". Plotar só é guardado (não há impressão).
- O gerenciador (botão "Propriedades de camada") tem o layout do AutoCAD: Status, Nome (duplo clique renomeia), Ativada, Congelar, Bloquear,
  Plotar, Cor (seletor do sistema), Tipo de linha, Espessura, Transparência; árvore de filtros (Todas / Todas as usadas); busca com `*` e `?`;
  clicar no cabeçalho ordena; várias linhas (Ctrl/Shift) recebem a mesma mudança; contagem "N camadas exibidas de M". **Filtrar, buscar, ordenar,
  validar nome e aplicar são do Rust** (`camadas` e `camada_acao` na ponte). Regras: `0` não se renomeia/exclui; a atual não se congela/exclui;
  só se excluem camadas sem objetos (índices se remapeiam; um Ctrl+Z restaura); nome único sem diferenciar maiúscula; sem `< > / \ " : ; ? * | = , \``.
- Histórico: mudança de camada = captura da tabela (`Passo::Camadas`); excluir = captura de tudo (`Passo::Tudo`). Um Ctrl+Z por ação.

## Arquivos sem perda calada e texto denso (22/12/2026)

- **Pergunta antes de gravar DXF que perde algo** (`Caixa::Perdas`, `App::gravar_em`): lista do que some, "Salvar em
  .fcdz" (principal), "Gravar DXF assim mesmo" e "Cancelar" (mantém a aba e o não salvo). Só repete se aparecer perda nova
  (`Doc::perdas_aceitas`); depois de aceito, a aba e o título dizem "(DXF incompleto)" (`Doc::incompleto`) e o disco não
  recarrega por cima da memória. Todo aviso novo do escritor entra na pergunta sozinho.
- **O que o DXF perde é contado** (`leitor::Perdas`, `escritor::avisos`), uma mensagem por tipo: largura de polilinha, fonte/
  largura/inclinação de texto, tipo de linha e `$LTSCALE`, convertidos, atributos, elevação/3D, transparência, XDATA, GROUP; na
  gravação, layout, grupo, camada sem plotar/transparente. O Z de círculo, arco e bloco e a linha contínua própria agora
  ficam. `o_dxf_do_proprio_app_reabre_e_regrava_sem_aviso` impede alarme falso. **Não avisa:** estilos de cota (DIMSTYLE).
- **Folha automática do PDF** (sem folha no desenho): caixa do que se vê, com blocos e textos inteiros (`pdf::caixa_do_desenho`).
- **Exportar PDF avisa antes** quantas imagens sem o arquivo e textos com letra fora da fonte (sairia `?`) não aparecem (`pdf::perdas`).
- As páginas do PDF saem comprimidas (`flate2`, que o `zip` já trazia), e o mouse procura o snap uma vez só.
- **A faixa nunca rola** (`faixa::Encaixe`, 22/12/2026): mede os painéis no layout e recolhe os que não cabem, do último para o
  primeiro, num botão com o nome e ▾ que abre o painel por baixo (`App::painel_faixa`).
- **Tecla segurada:** Shift inverte o Orto e Ctrl inverte o OSNAP até soltar (`Ponte::segurar`), sem mudar os interruptores.
- **Desenho novo salva em `.fcdz`**; quem já tinha `dxf` gravado na configuração continua com ele. A faixa só mostra o que
  funciona: a aba Paramétrico e os botões 3D sem motor saíram.
- **Janela pequena** (`telas::na_janela`): diálogos, página inicial e rodapé se ajustam a 800×480; o aviso fica por cima do diálogo.
- **Texto denso** (`area::juntar_por_celula`): textos vizinhos da mesma cor viram uma forma só por célula de 256 px, porque o
  pelicano rasteriza cada forma e guarda umas mil. Medido com 6.555 textos: quadro novo 430 → 231 ms, repintar 303 → 92 ms;
  com 1.482: 130 → 60 e 98 → 24. O contorno das letras fica guardado por conteúdo (`area::letras_prontas`) e o zoom só o
  escala: 6 mil textos, 28–40 → 7 ms por passo (`medir_textos_no_zoom`). O que sobra é a chave por ponto, no pelicano.

## Explodir (22/12/2026)

- `explodir.rs`: um nível por vez. Peça na camada `0` volta à `0` com cor por camada (como no AutoCAD); a da cota (`*D`)
  fica na camada e na cor da cota. O motor junta PorCamada e PorBloco em `cor: None`, então PorBloco também vira por camada.
- Escala desigual: círculo, arco e bulge viram polilinha (não há elipse no motor); bloco girado lá dentro ficaria inclinado,
  o que uma inserção não guarda, e desce mais um nível. Texto sai como o quadro o mostra (não espelha).
- Não explodem, com aviso: texto, hachura sólida ou de mais de 20 mil traços, imagem e formas simples.
- **Hachura:** `Plano3D::de_lacos` media o ângulo do padrão a partir do primeiro lado do contorno; no plano do desenho agora é
  o do mundo, como no DXF. Girar ou espelhar uma hachura não gira mais o padrão duas vezes.

## Pegas (22/12/2026)

- `pegas.rs`: quadradinhos da seleção sem comando (até 100 objetos e 2 mil pegas). Dois cliques, ou apertar, arrastar e soltar;
  pegas de objetos diferentes no mesmo ponto andam juntas. A ativa é a `Ferramenta::Pega`: snap, Orto, coordenada e Esc são os da sessão.
- Na área, desenhar com `fill_path`/`stroke_path`: `fill_quad` não segue o `push_transform` e sai deslocado pela altura da faixa.

## DXF R2004 (22/12/2026)

- **O padrão é o R2004 (AC1018)**, em `dxf/escritor_2004.rs`: a versão mais antiga que guarda tudo o que o motor tem (o
  R2000 não tem cor verdadeira, `420`). A escolha está em `docs/DXF-REFERENCIA.md`, seção 7. O **R12** é `Formato::DxfR12`
  (nome `dxf-r12` na ponte): Saída › Salvar DXF R12 no app, `r12: true` em `cad_salvar`/`cad_converter`. Um arquivo
  salvo em R12 continua R12 no Ctrl+S enquanto está aberto; reaberto, o Ctrl+S grava R2004.
- **A pergunta antes de regravar** depende só dos avisos: `dxf_perderia` = abriu com aviso. Ser de versão mais nova não é
  perda. Por isso **tudo o que o leitor descarta tem de virar aviso** (`Perdas`): cor/linha "do bloco", hachura associativa,
  estilos, layouts com nome ou impressora, objetos que não são de fábrica (`OBJETOS_DE_FABRICA`), recorte de imagem…
  Quem fizer o leitor ignorar algo novo acrescenta o aviso junto.
- **O leitor passou a guardar:** GROUP, elevação (`38` da LWPOLYLINE, `30` do HATCH), transparência da camada no XDATA
  `AcCmTransparency`, `$CLAYER`, arco de contorno de hachura exato (por *bulge*) e `^ ` nos textos. `SOLID` vira hachura **sem
  nome**, e é assim que volta a ser `SOLID`.
- **Imagem:** o `IMAGEDEF` pede o tamanho em pontos; lê-se do cabeçalho do arquivo (PNG, JPEG, BMP, GIF). Sem o arquivo, é
  estimado e avisa.
- **Layouts:** saem `Model` e um papel A4 vazio de janelas, com tudo que é de papel nele. O ponto de ligação está comentado
  em `escritor_2004::layouts`.
- **Conferir:** `cargo run --release --example regravar_dxf -- <entrada> <saida.dxf> [r12]` e `scripts/conferir_dxf.py <pasta>`
  (ezdxf num venv; usa o ODA File Converter se houver). **No AutoCAD ninguém abriu ainda.**

## Fila de trabalho

1. ✅ (29/09) Esqueleto, casca, ferramenta Linha, Monitor (F12), fundo, zoom, página
   inicial, DXF/`.fcdz`. **Nada commitado ainda.**
2. **Perguntas em aberto ao usuário** (`docs/FUNCIONALIDADES.md`, fim): hachura na
   fase 1? linguagem de macro (só `.SCR` ou a da suíte)? georreferência? importar PDF
   pelo FeatherPDF?
3. ✅ **DXF novo na gravação** (22/12: R2004, ver "DXF R2004"). Falta: abrir no AutoCAD de verdade; ligar os layouts
   (`escritor_2004::layouts`); leitura de `$DWGCODEPAGE` (hoje UTF-8 ou Latin-1) e DXF binário.
4. **Vários desenhos abertos** (uma aba por desenho): o motor tem um documento só; a
   aba Início já existe. Exige `Ponte` com N documentos.
6. `.fcdz` com `.git/` embutido (`FORMATO.md`, decisão de quando commitar pendente).
7. Miniaturas de verdade na página inicial (hoje um símbolo); menus "Abrir ▾/Novo ▾"
   do AutoCAD (sem itens ainda: modelos por unidade, etc.).
8. Mais entidades no motor (círculo, arco, polilinha, texto…) — cada uma leva junto a
   leitura/gravação de DXF, o apelido do AutoCAD (`docs/ATALHOS.md`) e a linha na Ribbon.
9. ✅ Edição básica (ver acima). Falta: seleção por arrasto, polar e rastreio, cotas, camadas (painel).
