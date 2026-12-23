//! O desenho: camadas, entidades e o histórico de desfazer/refazer.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};

use crate::geom::{Ponto, Transf, Vertice};

/// Identificador estável de uma entidade.
pub type Id = u64;

/// Uma camada. A cor é `0xRRGGBB`.
#[derive(Clone, Debug, PartialEq)]
pub struct Camada {
    pub nome: String,
    pub cor: u32,
    /// Ativada (a lâmpada): desligada não aparece, mas o objeto continua contando nos cálculos do desenho.
    pub ligada: bool,
    /// Congelada: some do desenho e das escolhas.
    pub congelada: bool,
    /// Bloqueada: aparece, mas os objetos não podem ser escolhidos nem editados.
    pub bloqueada: bool,
    /// Plotar: sai na impressão (ainda não há impressão; o valor só é guardado).
    pub plotar: bool,
    pub tipo_linha: TipoLinha,
    /// Espessura de linha em mm; `None` = padrão.
    pub espessura: Option<f32>,
    /// Transparência, de 0 (opaca) a 90.
    pub transparencia: u8,
}

impl Camada {
    /// Uma camada comum: ligada, livre, plotável, contínua, sem espessura própria.
    pub fn nova(nome: impl Into<String>, cor: u32) -> Self {
        Self { nome: nome.into(), cor, ligada: true, congelada: false, bloqueada: false, plotar: true, tipo_linha: TipoLinha::Continua, espessura: None, transparencia: 0 }
    }

    /// Aparece no desenho? (ligada e não congelada)
    pub fn visivel(&self) -> bool {
        self.ligada && !self.congelada
    }
}

/// Alinhamento horizontal do texto em relação ao ponto.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlinhaH {
    Esquerda,
    Centro,
    Direita,
}

/// Alinhamento vertical do texto em relação ao ponto.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlinhaV {
    Base,
    Baixo,
    Meio,
    Topo,
}

/// Uma família de linhas paralelas de um padrão de hachura, **já no tamanho e no giro finais**
/// (é assim que o DXF guarda). A linha `k` passa por `base + k·(dx, dy)` — o deslocamento está em
/// coordenadas do **mundo** — e segue a direção `angulo`. Tracejado não é guardado (linha contínua).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LinhaDePadrao {
    pub angulo: f64,
    pub base: Ponto,
    pub dx: f64,
    pub dy: f64,
    /// Traço e vão ao longo da linha (como o `.pat` do AutoCAD): positivo = traço, negativo = vão, `0` = ponto.
    /// Vazio = linha contínua. A fase de cada linha da família anda `dx·cos + dy·sen` (o deslocamento ao longo dela).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tracos: Vec<f64>,
}

/// A forma de uma entidade.
#[derive(Clone, Debug, PartialEq)]
pub enum Geometria {
    Linha { a: Ponto, b: Ponto },
    /// Segmentos retos e arcos (por *bulge*); `fechada` liga o último ao primeiro.
    Polilinha { vertices: Vec<Vertice>, fechada: bool },
    Circulo { centro: Ponto, raio: f64 },
    /// Arco de circunferência: do ângulo `inicio` ao `fim`, em graus, no sentido anti-horário.
    Arco { centro: Ponto, raio: f64, inicio: f64, fim: f64 },
    /// Uma cópia de um bloco (`Documento::blocos()[bloco]`) em `ponto`, com escala e giro (graus).
    /// Ponto (`POINT`): uma marca de tamanho fixo na tela.
    Ponto { p: Ponto },
    /// Face 3D no espaço (`3DFACE`): polígono plano no espaço tridimensional com até 4 vértices.
    Face3D { p1: Ponto, p2: Ponto, p3: Ponto, p4: Ponto },
    /// Hachura: região delimitada por `contornos` (par-ímpar: ilha dentro de laço fica vazada).
    /// `padrao` vazio = preenchimento sólido; senão, as famílias de linhas que a cobrem.
    Hachura { contornos: Vec<Vec<Vertice>>, padrao: Vec<LinhaDePadrao>, nome: String },
    Insercao { bloco: usize, ponto: Ponto, escala_x: f64, escala_y: f64, rotacao: f64 },
    /// Texto de uma linha. `rotacao` em graus; `altura` em unidades do desenho.
    Texto { ponto: Ponto, altura: f64, rotacao: f64, conteudo: String, h: AlinhaH, v: AlinhaV },
    /// Imagem raster (`IMAGE`) ligada a um arquivo: `origem` é o canto de baixo à esquerda, `u` o vetor da
    /// largura inteira e `v` o da altura inteira (giro e inclinação vêm deles). O arquivo não entra no desenho.
    Imagem { origem: Ponto, u: Ponto, v: Ponto, arquivo: String },
}

/// Os quatro cantos de uma imagem: baixo-esquerda, baixo-direita, cima-direita, cima-esquerda.
pub fn cantos_da_imagem(origem: Ponto, u: Ponto, v: Ponto) -> [Ponto; 4] {
    let s = |a: Ponto, b: Ponto| Ponto::novo3d(a.x + b.x, a.y + b.y, a.z + b.z);
    [origem, s(origem, u), s(s(origem, u), v), s(origem, v)]
}

/// O nome da hachura que é uma máscara (o `WIPEOUT` do DXF): em vez de aparecer, cobre com a cor do fundo o que foi
/// desenhado antes dela.
pub const MASCARA: &str = "WIPEOUT";

/// Largura aproximada de um caractere, em alturas da maiúscula (para enquadrar, recortar e clicar).
pub const LARGURA_DO_CARACTERE: f64 = 0.8;

/// O retângulo de um texto em relação ao ponto dele e antes do giro: `(x mínimo, y mínimo, x máximo, y máximo)`.
pub fn caixa_do_texto(altura: f64, conteudo: &str, h: AlinhaH, v: AlinhaV) -> (f64, f64, f64, f64) {
    let largura = altura * LARGURA_DO_CARACTERE * conteudo.chars().count() as f64;
    let x = match h {
        AlinhaH::Esquerda => 0.0,
        AlinhaH::Centro => -largura / 2.0,
        AlinhaH::Direita => -largura,
    };
    let y = match v {
        AlinhaV::Base | AlinhaV::Baixo => 0.0,
        AlinhaV::Meio => -altura / 2.0,
        AlinhaV::Topo => -altura,
    };
    (x, y, x + largura, y + altura)
}

impl Geometria {
    /// É uma máscara ([`MASCARA`]), e não uma área cheia?
    pub fn eh_mascara(&self) -> bool {
        matches!(self, Geometria::Hachura { padrao, nome, .. } if padrao.is_empty() && nome == MASCARA)
    }

    /// Chama `f` em cada ponto onde o cursor pode grudar (extremidades, vértices, pontos de inserção).
    pub fn para_cada_ponto_notavel(&self, f: &mut impl FnMut(Ponto)) {
        match self {
            Geometria::Linha { a, b } => {
                f(*a);
                f(*b);
            }
            Geometria::Face3D { p1, p2, p3, p4 } => {
                f(*p1);
                f(*p2);
                f(*p3);
                f(*p4);
            }
            Geometria::Imagem { origem, u, v, .. } => cantos_da_imagem(*origem, *u, *v).into_iter().for_each(f),
            Geometria::Polilinha { vertices, .. } => vertices.iter().for_each(|v| f(v.p)),
            Geometria::Texto { ponto, .. } | Geometria::Insercao { ponto, .. } | Geometria::Ponto { p: ponto } => f(*ponto),
            // A hachura não é ponto de snap: o contorno já existe como entidade própria.
            Geometria::Hachura { .. } => {}
            Geometria::Circulo { centro, raio } => {
                f(*centro);
                for (dx, dy) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
                    f(Ponto::novo(centro.x + raio * dx, centro.y + raio * dy));
                }
            }
            Geometria::Arco { centro, raio, inicio, fim } => {
                f(*centro);
                for ang in [*inicio, *fim] {
                    f(Ponto::novo(centro.x + raio * ang.to_radians().cos(), centro.y + raio * ang.to_radians().sin()));
                }
            }
        }
    }

    /// Chama `f` nos pontos que limitam a forma (para enquadrar). O arco conta só pelos vértices.
    pub fn para_cada_ponto_de_caixa(&self, f: &mut impl FnMut(Ponto)) {
        if let Geometria::Arco { centro, raio, inicio, fim } = self {
            // As pontas e os quadrantes que o arco atravessa.
            let varredura = crate::geom::varredura_graus(*inicio, *fim);
            let mut ponto = |ang: f64| f(Ponto::novo(centro.x + raio * ang.to_radians().cos(), centro.y + raio * ang.to_radians().sin()));
            ponto(*inicio);
            ponto(*fim);
            for quadrante in [0.0, 90.0, 180.0, 270.0] {
                if crate::geom::normalizar_graus(quadrante - inicio) <= varredura {
                    ponto(quadrante);
                }
            }
            return;
        }
        if let Geometria::Hachura { contornos, .. } = self {
            contornos.iter().flatten().for_each(|v| f(v.p));
            return;
        }
        self.para_cada_ponto_notavel(f);
        if let Geometria::Texto { ponto, altura, rotacao, conteudo, h, v } = self {
            let (x0, y0, x1, y1) = caixa_do_texto(*altura, conteudo, *h, *v);
            let (seno, cosseno) = rotacao.to_radians().sin_cos();
            for (x, y) in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)] {
                f(Ponto::novo(ponto.x + x * cosseno - y * seno, ponto.y + x * seno + y * cosseno));
            }
        }
    }
}

/// O espaço de trabalho: Modelo (infinito 2D) ou Layout (papel).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Espaco {
    #[default]
    Modelo,
    Layout(String),
}

/// Uma Janela de Visualização (Viewport / MVIEW) inserida no Paper Space de um Layout.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Viewport {
    pub id: Id,
    /// O meio da moldura e o tamanho dela, em milímetros de papel (a origem é o canto de baixo à esquerda da folha).
    pub centro_papel: Ponto,
    pub largura_papel: f64,
    pub altura_papel: f64,
    /// O ponto do Modelo no meio da moldura.
    pub centro_modelo: Ponto,
    /// O denominador da escala (100 = 1:100); `0` = automática: a menor escala padrão em que o desenho todo cabe.
    pub escala_modelo: f64,
    /// Sem uso: fica porque as versões anteriores exigem o campo no `.fcdz`.
    pub ativa: bool,
    /// Zoom e pan dentro dela não mudam a escala.
    pub bloqueada: bool,
}

/// Um Layout (Paper Space) contendo a folha configurada e suas Viewports.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InfoLayout {
    pub nome: String,
    pub papel: String,
    pub largura_mm: f64,
    pub altura_mm: f64,
    pub viewports: Vec<Viewport>,
    /// Sem uso, como `Viewport::ativa`.
    pub viewport_ativa: Option<Id>,
}

/// Algo desenhado: geometria + camada + cor própria (`None` = `PorCamada`).
#[derive(Clone, Debug, PartialEq)]
pub struct Entidade {
    pub id: Id,
    pub camada: usize,
    pub cor: Option<u32>,
    pub geometria: Geometria,
    pub props: Propriedades,
    #[allow(dead_code)]
    pub espaco: Espaco,
}

/// Um bloco: um pedaço de desenho com nome, para ser inserido várias vezes (`INSERT`).
#[derive(Clone, Debug, PartialEq)]
pub struct Bloco {
    pub nome: String,
    /// O ponto do bloco que cai sobre o ponto de inserção.
    pub base: Ponto,
    pub entidades: Vec<NovaEntidade>,
}

/// Blocos dentro de blocos: até aqui se desce (protege de bloco que se insere em si mesmo).
pub const PROFUNDIDADE_MAXIMA: u8 = 8;

/// O tipo de linha (o traçado: contínuo, tracejado…). Os comprimentos do traço são de tela, não do desenho.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TipoLinha {
    Continua,
    Tracejada,
    Oculta,
    Eixo,
    Pontilhada,
    Fantasma,
}

impl TipoLinha {
    /// Todos, na ordem em que aparecem para escolher.
    pub const TODOS: [TipoLinha; 6] = [TipoLinha::Continua, TipoLinha::Tracejada, TipoLinha::Oculta, TipoLinha::Eixo, TipoLinha::Pontilhada, TipoLinha::Fantasma];

    /// O nome no DXF (`CONTINUOUS`, `DASHED`…).
    pub fn nome_dxf(self) -> &'static str {
        match self {
            TipoLinha::Continua => "CONTINUOUS",
            TipoLinha::Tracejada => "DASHED",
            TipoLinha::Oculta => "HIDDEN",
            TipoLinha::Eixo => "CENTER",
            TipoLinha::Pontilhada => "DOT",
            TipoLinha::Fantasma => "PHANTOM",
        }
    }

    /// O tipo de um nome de DXF (`DASHED2`, `HIDDENX2`, `ACAD_ISO02W100`… casam pelo começo); `None` = por camada ou desconhecido.
    pub fn de_nome_dxf(nome: &str) -> Option<Self> {
        let n = nome.trim().to_uppercase();
        [("CONTINUOUS", Self::Continua), ("DASHED", Self::Tracejada), ("HIDDEN", Self::Oculta), ("CENTER", Self::Eixo), ("DOT", Self::Pontilhada), ("PHANTOM", Self::Fantasma)]
            .into_iter()
            .find(|(prefixo, _)| n.starts_with(prefixo))
            .map(|(_, t)| t)
    }

    /// O padrão de traço e vão, em pixels (`traço, vão, traço, vão…`); vazio = contínuo.
    pub fn padrao_px(self) -> &'static [f64] {
        match self {
            TipoLinha::Continua => &[],
            TipoLinha::Tracejada => &[9.0, 5.0],
            TipoLinha::Oculta => &[5.0, 3.0],
            TipoLinha::Eixo => &[18.0, 3.0, 3.0, 3.0],
            TipoLinha::Pontilhada => &[1.0, 5.0],
            TipoLinha::Fantasma => &[18.0, 3.0, 3.0, 3.0, 3.0, 3.0],
        }
    }
}

/// O que uma entidade tem além da forma, da camada e da cor. `None` = o padrão (por camada).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Propriedades {
    /// Espessura de linha em milímetros.
    #[serde(default)]
    pub espessura: Option<f32>,
    #[serde(default)]
    pub tipo_linha: Option<TipoLinha>,
    /// O grupo (agrupar): quem tem o mesmo número seleciona junto.
    #[serde(default)]
    pub grupo: Option<u32>,
    /// Texto: a largura da letra em relação à da fonte (0,8 = mais estreita). `None` = 1.
    /// shortcut: a área de clique e a caixa do texto não a levam em conta; passar a contar se o clique errar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub largura_texto: Option<f32>,
}

/// Uma entidade que ainda não tem id (vinda de um arquivo).
#[derive(Clone, Debug, PartialEq)]
pub struct NovaEntidade {
    pub camada: usize,
    pub cor: Option<u32>,
    pub geometria: Geometria,
    pub props: Propriedades,
    pub espaco: Espaco,
}

/// Um passo do histórico: o que **desfazer** faz para voltar.
#[derive(Clone, Debug)]
pub(crate) enum Passo {
    /// A entidade foi adicionada: desfazer a remove.
    Adicionou(Id),
    /// A entidade foi removida: desfazer a devolve.
    Removeu(Entidade),
    /// A entidade foi trocada por outra de mesmo id: desfazer devolve a que estava (a que vai aqui).
    Trocou(Entidade),
    /// Vários passos de uma edição só (mover 30 objetos = um Ctrl+Z), na ordem em que se aplicam ao desfazer.
    Lote(Vec<Passo>),
    /// A tabela de camadas (e qual é a atual) como estava: propriedades de camada mudam por captura.
    Camadas { camadas: Vec<Camada>, atual: usize },
    /// Camadas, entidades e blocos como estavam (excluir camada remapeia índices por todo o desenho).
    Tudo(Box<Captura>),
    /// Os layouts (e as viewports deles) como estavam.
    Layouts(Vec<InfoLayout>),
    /// Um bloco entrou no fim da lista: desfazer o tira (cota e símbolo não copiam o desenho inteiro para o histórico).
    AdicionouBloco,
    /// O último bloco saiu: refazer o põe de volta.
    RemoveuBloco(Bloco),
}

/// Uma captura das partes do desenho que a exclusão de camada mexe.
#[derive(Clone, Debug)]
pub(crate) struct Captura {
    pub camadas: Vec<Camada>,
    pub atual: usize,
    pub entidades: Vec<Entidade>,
    pub blocos: Vec<Bloco>,
}

/// Uma mudança pedida ao documento; um lote delas é **um** passo do histórico.
#[derive(Clone, Debug, PartialEq)]
pub enum Mudanca {
    /// Uma entidade nova (com a camada e a cor dela; ganha id).
    Novo(NovaEntidade),
    Remover(Id),
    /// Troca a forma de uma entidade (mesmo id, mesma camada e cor).
    Trocar(Id, Geometria),
    /// Muda camada, cor e/ou propriedades (o que vier `Some`); a forma fica.
    Alterar { id: Id, camada: Option<usize>, cor: Option<Option<u32>>, props: Option<Propriedades> },
}

/// A unidade em que o desenho é medido. As coordenadas seguem sendo números puros; a unidade
/// é o que eles **significam** (e o que vai no `$INSUNITS` do DXF).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unidade {
    Milimetro,
    Centimetro,
    Metro,
    Polegada,
    Pe,
}

impl Unidade {
    pub const TODAS: [Unidade; 5] = [Self::Milimetro, Self::Centimetro, Self::Metro, Self::Polegada, Self::Pe];

    /// O nome curto (`mm`, `cm`, `m`, `in`, `ft`), o mesmo da ponte e do `.fcdz`.
    pub fn nome(self) -> &'static str {
        match self {
            Self::Milimetro => "mm",
            Self::Centimetro => "cm",
            Self::Metro => "m",
            Self::Polegada => "in",
            Self::Pe => "ft",
        }
    }

    pub fn de_nome(nome: &str) -> Option<Self> {
        Self::TODAS.into_iter().find(|u| u.nome() == nome)
    }

    /// Quantos milímetros vale uma unidade (para converter `10cm` digitado em `m`, por exemplo).
    pub fn em_milimetros(self) -> f64 {
        match self {
            Self::Milimetro => 1.0,
            Self::Centimetro => 10.0,
            Self::Metro => 1000.0,
            Self::Polegada => 25.4,
            Self::Pe => 304.8,
        }
    }

    /// Polegada ou pé.
    pub fn imperial(self) -> bool {
        matches!(self, Self::Polegada | Self::Pe)
    }

    /// O código do `$INSUNITS` do DXF.
    pub fn codigo_dxf(self) -> i32 {
        match self {
            Self::Milimetro => 4,
            Self::Centimetro => 5,
            Self::Metro => 6,
            Self::Polegada => 1,
            Self::Pe => 2,
        }
    }

    /// Códigos que o app não trata (milha, jarda…) ou `0` (sem unidade) viram `None`.
    pub fn de_codigo_dxf(codigo: i32) -> Option<Self> {
        Self::TODAS.into_iter().find(|u| u.codigo_dxf() == codigo)
    }
}

#[cfg(test)]
mod testes_unidade {
    use super::*;

    #[test]
    fn nome_e_codigo_do_dxf_ida_e_volta() {
        for u in Unidade::TODAS {
            assert_eq!(Unidade::de_nome(u.nome()), Some(u));
            assert_eq!(Unidade::de_codigo_dxf(u.codigo_dxf()), Some(u));
        }
        assert_eq!((Unidade::de_codigo_dxf(1), Unidade::de_codigo_dxf(2)), (Some(Unidade::Polegada), Some(Unidade::Pe)));
        assert_eq!(Unidade::de_codigo_dxf(0), None);
        assert_eq!(Unidade::de_nome("pol"), None);
    }

    #[test]
    fn distancia_digitada_e_passo_do_f9_em_pes_e_polegadas() {
        use crate::sessao::{passo_da_grade, Sessao};
        let mut s = Sessao::default();
        s.unidade = Some(Unidade::Pe);
        for (texto, pes) in [("6in", 0.5), ("2ft", 2.0), ("3048mm", 10.0), ("3", 3.0)] {
            assert!((s.ler_distancia(texto).unwrap() - pes).abs() < 1e-12, "{texto}");
        }
        assert_eq!(passo_da_grade(Some(Unidade::Polegada)), 0.5);
        assert!((passo_da_grade(Some(Unidade::Pe)) * 24.0 - 1.0).abs() < 1e-12, "o F9 cai no pé inteiro");
        assert_eq!(passo_da_grade(Some(Unidade::Metro)), 0.01);
    }

    #[test]
    fn trocar_a_unidade_suja_mas_criar_com_ela_nao() {
        let d = Documento::default().com_unidade(Some(Unidade::Metro));
        assert!(!d.sujo());
        let mut d = d;
        d.definir_unidade(Some(Unidade::Metro));
        assert!(!d.sujo());
        d.definir_unidade(Some(Unidade::Centimetro));
        assert!(d.sujo());
    }
}

/// A versão do desenho para a qual o mapa id → posição foi montado, e o mapa.
type IndiceDeIds = Option<(u64, Arc<HashMap<Id, usize>>)>;
/// Uma caixa medida e a versão do Modelo em que ela vale.
type CaixaGuardada = RwLock<Option<(u64, Option<(Ponto, Ponto)>)>>;

/// A versão do desenho para a qual as caixas do snap foram calculadas, e as caixas, na ordem de `entidades`.
type CaixasDoSnap = Option<(u64, Arc<Vec<crate::snap::CaixaDoSnap>>)>;

/// O documento aberto.
#[derive(Debug)]
pub struct Documento {
    /// Em que unidade o desenho é trabalhado (perguntada ao começar); `None` = arquivo sem essa informação.
    pub(crate) unidade: Option<Unidade>,
    pub(crate) camadas: Vec<Camada>,
    pub(crate) camada_atual: usize,
    pub(crate) blocos: Vec<Bloco>,
    /// A caixa de cada bloco no seu próprio espaço (para recortar e enquadrar sem descer neles).
    pub(crate) caixas_dos_blocos: Vec<Option<(Ponto, Ponto)>>,
    pub(crate) entidades: Vec<Entidade>,
    pub(crate) proximo_id: Id,
    pub(crate) layouts: Vec<InfoLayout>,
    /// O layout na tela (`None` = a aba Modelo) e a viewport em que se entrou nele. Não vão ao arquivo.
    pub(crate) aba: Option<String>,
    pub(crate) viewport_aberta: Option<Id>,
    /// Onde se desenha e se escolhe: segue a aba, e dentro de uma viewport é o Modelo (ver `papel::acertar_espaco`).
    pub(crate) espaco_ativo: Espaco,
    versao: u64,
    /// Quantas das mudanças da `versao` só mexeram em layout ou viewport (ver `versao_do_modelo`).
    pub(crate) mudancas_do_papel: u64,
    /// A caixa do Modelo e a versão dele em que foi medida (a viewport automática a pede a cada quadro).
    pub(crate) caixa_do_modelo: CaixaGuardada,
    /// Posição de cada id em `entidades`, montada sob demanda e válida só para a `versao` em que foi feita
    /// (toda mudança passa por `mudou()`, que sobe a versão). Troca a busca linear por uma consulta.
    indice: RwLock<IndiceDeIds>,
    /// Onde cada entidade pode grudar o cursor, também sob demanda e por `versao`.
    caixas_do_snap: RwLock<CaixasDoSnap>,
    limpo_na_versao: u64,
    pub(crate) desfazer: Vec<Passo>,
    pub(crate) refazer: Vec<Passo>,
}

impl Default for Documento {
    fn default() -> Self {
        Self {
            unidade: None,
            camadas: vec![Camada::nova("0", 0xFF_FF_FF)],
            camada_atual: 0,
            blocos: Vec::new(),
            caixas_dos_blocos: Vec::new(),
            entidades: Vec::new(),
            proximo_id: 1,
            layouts: crate::papel::layouts_de_fabrica(),
            aba: None,
            viewport_aberta: None,
            espaco_ativo: Espaco::Modelo,
            mudancas_do_papel: 0,
            caixa_do_modelo: RwLock::new(None),
            versao: 0,
            indice: RwLock::new(None),
            caixas_do_snap: RwLock::new(None),
            limpo_na_versao: 0,
            desfazer: Vec::new(),
            refazer: Vec::new(),
        }
    }
}

impl Documento {
    /// Monta um documento a partir de um arquivo lido: camadas e entidades. Nasce
    /// limpo (sem alteração não salva) e sem histórico. Sempre há ao menos uma
    /// camada; entidade com camada inexistente vai para a `0`.
    pub fn de_partes(camadas: Vec<Camada>, camada_atual: usize, entidades: Vec<NovaEntidade>) -> Self {
        Self::de_partes_com_blocos(camadas, camada_atual, Vec::new(), entidades)
    }

    /// Como `de_partes`, com as definições de bloco que os `Insercao` referenciam (por índice).
    pub fn de_partes_com_blocos(mut camadas: Vec<Camada>, camada_atual: usize, blocos: Vec<Bloco>, entidades: Vec<NovaEntidade>) -> Self {
        if camadas.is_empty() {
            camadas.push(Camada::nova("0", 0xFF_FF_FF));
        }
        let total = camadas.len();
        let mut doc = Self { camada_atual: if camada_atual < total { camada_atual } else { 0 }, camadas, ..Self::default() };
        for n in entidades {
            let id = doc.proximo_id;
            doc.proximo_id += 1;
            let camada = if n.camada < total { n.camada } else { 0 };
            doc.entidades.push(Entidade { id, camada, cor: n.cor, geometria: n.geometria, props: n.props, espaco: n.espaco });
        }
        doc.blocos = blocos;
        doc.caixas_dos_blocos = (0..doc.blocos.len()).map(|i| doc.caixa_do_bloco(i, 0)).collect();
        doc.versao = 1;
        doc.limpo_na_versao = 1;
        doc
    }

    pub fn blocos(&self) -> &[Bloco] {
        &self.blocos
    }

    /// Quais blocos têm máscara, também nos blocos de dentro deles; `None` = não há máscara no documento.
    pub fn blocos_com_mascara(&self) -> Option<Vec<bool>> {
        let mut tem: Vec<bool> = self.blocos.iter().map(|b| b.entidades.iter().any(|n| n.geometria.eh_mascara())).collect();
        if !tem.contains(&true) && !self.entidades.iter().any(|e| e.geometria.eh_mascara()) {
            return None;
        }
        loop {
            let insere_um = |b: &Bloco| b.entidades.iter().any(|n| matches!(n.geometria, Geometria::Insercao { bloco, .. } if tem.get(bloco) == Some(&true)));
            let novos: Vec<usize> = (0..tem.len()).filter(|i| !tem[*i] && insere_um(&self.blocos[*i])).collect();
            if novos.is_empty() {
                return Some(tem);
            }
            novos.into_iter().for_each(|i| tem[i] = true);
        }
    }

    /// O índice do bloco de nome `nome` (sem diferenciar maiúscula de minúscula).
    pub fn bloco_por_nome(&self, nome: &str) -> Option<usize> {
        self.blocos.iter().position(|b| b.nome.eq_ignore_ascii_case(nome.trim()))
    }

    /// Os nomes dos blocos que fazem sentido inserir à mão (sem os anônimos `*D1`, `*U2`…).
    pub fn nomes_de_blocos_inseriveis(&self) -> Vec<String> {
        self.blocos.iter().filter(|b| !b.nome.starts_with('*')).map(|b| b.nome.clone()).collect()
    }

    /// A caixa do bloco no espaço dele, já calculada.
    pub fn caixa_guardada_do_bloco(&self, indice: usize) -> Option<(Ponto, Ponto)> {
        self.caixas_dos_blocos.get(indice).copied().flatten()
    }

    /// Calcula a caixa de um bloco descendo nos blocos de dentro (com limite de profundidade).
    pub(crate) fn caixa_do_bloco(&self, indice: usize, profundidade: u8) -> Option<(Ponto, Ponto)> {
        let mut caixa: Option<(Ponto, Ponto)> = None;
        let mut juntar = |p: Ponto| {
            caixa = Some(match caixa {
                None => (p, p),
                Some((min, max)) => (Ponto::novo(min.x.min(p.x), min.y.min(p.y)), Ponto::novo(max.x.max(p.x), max.y.max(p.y))),
            });
        };
        for n in &self.blocos.get(indice)?.entidades {
            match &n.geometria {
                Geometria::Insercao { bloco, ponto, escala_x, escala_y, rotacao } if profundidade < PROFUNDIDADE_MAXIMA => {
                    let dentro = self.blocos.get(*bloco).map(|b| b.base).unwrap_or(*ponto);
                    if let Some((min, max)) = self.caixa_do_bloco(*bloco, profundidade + 1) {
                        let t = Transf::de_insercao(dentro, *ponto, *escala_x, *escala_y, *rotacao);
                        for c in [min, Ponto::novo(max.x, min.y), max, Ponto::novo(min.x, max.y)] {
                            juntar(t.aplicar(c));
                        }
                    }
                }
                Geometria::Insercao { .. } => {}
                g => g.para_cada_ponto_de_caixa(&mut juntar),
            }
        }
        caixa
    }

    pub fn unidade(&self) -> Option<Unidade> {
        self.unidade
    }

    /// Troca a unidade **depois** de o desenho existir: conta como alteração (fica "sujo").
    pub fn definir_unidade(&mut self, u: Option<Unidade>) {
        if self.unidade != u {
            let antes = self.milimetros_da_unidade();
            self.unidade = u;
            // Nada é convertido: a janela do layout segue mostrando o mesmo pedaço do desenho, e o que muda é a escala escrita.
            let k = self.milimetros_da_unidade() / antes;
            for v in self.layouts.iter_mut().flat_map(|l| &mut l.viewports).filter(|v| !v.automatica()) {
                v.escala_modelo *= k;
            }
            self.mudou();
        }
    }

    /// A unidade de quem acabou de abrir/criar o documento: não conta como alteração.
    #[must_use]
    pub fn com_unidade(mut self, u: Option<Unidade>) -> Self {
        self.unidade = u;
        self
    }

    /// Sobe a versão: tudo que muda o desenho passa por aqui.
    pub(crate) fn mudou(&mut self) {
        self.versao += 1;
    }

    /// Número que sobe a cada mudança (a interface compara para saber se o quadro vale).
    pub fn versao(&self) -> u64 {
        self.versao
    }

    /// Há alteração não salva?
    pub fn sujo(&self) -> bool {
        self.versao != self.limpo_na_versao
    }

    /// O desenho não está em arquivo nenhum (voltou de uma queda): fica por salvar mesmo sem mudança nova.
    pub fn marcar_por_salvar(&mut self) {
        self.mudou();
    }

    /// Uma cópia só do que se grava, sem o histórico do Ctrl+Z: dá para gravar em segundo plano enquanto se desenha.
    pub fn copia_sem_historico(&self) -> Self {
        Self {
            unidade: self.unidade,
            camadas: self.camadas.clone(),
            camada_atual: self.camada_atual,
            blocos: self.blocos.clone(),
            caixas_dos_blocos: self.caixas_dos_blocos.clone(),
            entidades: self.entidades.clone(),
            proximo_id: self.proximo_id,
            layouts: self.layouts.clone(),
            espaco_ativo: self.espaco_ativo.clone(),
            versao: self.versao,
            limpo_na_versao: self.limpo_na_versao,
            ..Self::default()
        }
    }

    /// Marca o estado atual como salvo.
    pub fn marcar_salvo(&mut self) {
        self.limpo_na_versao = self.versao;
    }

    pub fn camadas(&self) -> &[Camada] {
        &self.camadas
    }

    pub fn camada_atual(&self) -> usize {
        self.camada_atual
    }

    /// Torna atual a camada de índice `indice`.
    pub fn definir_camada_atual(&mut self, indice: usize) -> Result<(), String> {
        if indice >= self.camadas.len() {
            return Err(format!("não existe a camada de número {indice}"));
        }
        self.camada_atual = indice;
        Ok(())
    }

    pub fn entidades(&self) -> &[Entidade] {
        &self.entidades
    }

    /// A entidade de id `id`, se ainda existe.
    pub fn entidade(&self, id: Id) -> Option<&Entidade> {
        self.posicao(id).map(|p| &self.entidades[p])
    }

    /// Onde `id` está em `entidades`. O mapa id → posição é montado uma vez por versão do desenho (O(n)) e depois
    /// cada consulta é O(1); antes, cada consulta varria a lista toda, e selecionar N objetos custava N × tamanho.
    pub(crate) fn posicao(&self, id: Id) -> Option<usize> {
        let versao = self.versao;
        if let Some((v, mapa)) = self.indice.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
            if *v == versao {
                return mapa.get(&id).copied();
            }
        }
        let mapa: HashMap<Id, usize> = self.entidades.iter().enumerate().map(|(i, e)| (e.id, i)).collect();
        let achada = mapa.get(&id).copied();
        *self.indice.write().unwrap_or_else(|e| e.into_inner()) = Some((versao, Arc::new(mapa)));
        achada
    }

    /// A caixa do snap de cada entidade, na ordem de `entidades`: calculada uma vez por versão do desenho. A camada não
    /// entra na conta (quem usa confere `visivel` na hora).
    pub(crate) fn caixas_do_snap(&self) -> Arc<Vec<crate::snap::CaixaDoSnap>> {
        if let Some((v, caixas)) = self.caixas_do_snap.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
            if *v == self.versao {
                return caixas.clone();
            }
        }
        let caixas: Arc<Vec<_>> = Arc::new(self.entidades.iter().map(|e| crate::snap::caixa_do_snap(&e.geometria)).collect());
        *self.caixas_do_snap.write().unwrap_or_else(|e| e.into_inner()) = Some((self.versao, caixas.clone()));
        caixas
    }

    /// Aplica as mudanças como **um** passo de desfazer. Devolve os ids das entidades novas, na ordem.
    /// Pedido sobre id que não existe é ignorado; se nada mudou, o histórico não ganha passo.
    pub fn aplicar_mudancas(&mut self, mudancas: Vec<Mudanca>) -> Vec<Id> {
        let (mut inversos, mut novos) = (Vec::new(), Vec::new());
        // Durante o lote nada sai da lista (as posições não andam): as remoções só são anotadas e feitas de uma vez no fim,
        // e as entidades novas ganham a posição num mapa à parte. Assim o lote custa O(n + mudanças), não O(n × mudanças).
        let mut removidas: HashSet<Id> = HashSet::new();
        let mut recentes: HashMap<Id, usize> = HashMap::new();
        for m in mudancas {
            match m {
                Mudanca::Novo(n) => {
                    let id = self.proximo_id;
                    self.proximo_id += 1;
                    let camada = if n.camada < self.camadas.len() { n.camada } else { 0 };
                    recentes.insert(id, self.entidades.len());
                    self.entidades.push(Entidade { id, camada, cor: n.cor, geometria: n.geometria, props: n.props, espaco: n.espaco });
                    inversos.push(Passo::Adicionou(id));
                    novos.push(id);
                }
                Mudanca::Remover(id) => {
                    if removidas.contains(&id) {
                        continue;
                    }
                    if let Some(pos) = recentes.get(&id).copied().or_else(|| self.posicao(id)) {
                        inversos.push(Passo::Removeu(self.entidades[pos].clone()));
                        removidas.insert(id);
                    }
                }
                Mudanca::Alterar { id, camada, cor, props } => {
                    let total = self.camadas.len();
                    let pos = if removidas.contains(&id) { None } else { recentes.get(&id).copied().or_else(|| self.posicao(id)) };
                    if let Some(e) = pos.map(|p| &mut self.entidades[p]) {
                        let antiga = e.clone();
                        if let Some(c) = camada.filter(|c| *c < total) {
                            e.camada = c;
                        }
                        if let Some(c) = cor {
                            e.cor = c;
                        }
                        if let Some(p) = props {
                            e.props = p;
                        }
                        inversos.push(Passo::Trocou(antiga));
                    }
                }
                Mudanca::Trocar(id, geometria) => {
                    let pos = if removidas.contains(&id) { None } else { recentes.get(&id).copied().or_else(|| self.posicao(id)) };
                    if let Some(e) = pos.map(|p| &mut self.entidades[p]) {
                        let antiga = Entidade { geometria: std::mem::replace(&mut e.geometria, geometria), ..e.clone() };
                        inversos.push(Passo::Trocou(antiga));
                    }
                }
            }
        }
        if !removidas.is_empty() {
            self.entidades.retain(|e| !removidas.contains(&e.id));
        }
        if !inversos.is_empty() {
            inversos.reverse();
            self.desfazer.push(Passo::Lote(inversos));
            self.refazer.clear();
            self.mudou();
        }
        novos
    }

    /// Os layouts (Paper Space) do documento.
    pub fn layouts(&self) -> &[InfoLayout] {
        &self.layouts
    }

    pub fn layouts_mut(&mut self) -> &mut Vec<InfoLayout> {
        &mut self.layouts
    }

    /// A cor final de uma entidade: a própria, ou a da camada (`PorCamada`).
    pub fn cor_resolvida(&self, e: &Entidade) -> u32 {
        e.cor.unwrap_or_else(|| self.camadas.get(e.camada).map_or(0xFF_FF_FF, |c| c.cor))
    }

    /// A camada da entidade está bloqueada? (aparece, mas não se escolhe nem se edita)
    pub fn bloqueada(&self, e: &Entidade) -> bool {
        self.camadas.get(e.camada).is_some_and(|c| c.bloqueada)
    }

    /// A entidade aparece onde se está trabalhando? (camada ligada e não congelada, e do mesmo espaço)
    pub fn visivel(&self, e: &Entidade) -> bool {
        self.visivel_em(e, &self.espaco_ativo)
    }

    /// Como `visivel`, num espaço dado (o PDF e a viewport olham o Modelo com um layout na tela).
    pub fn visivel_em(&self, e: &Entidade, espaco: &Espaco) -> bool {
        e.espaco == *espaco && self.camadas.get(e.camada).is_some_and(Camada::visivel)
    }

    /// Acrescenta uma entidade pronta (na camada atual) e devolve o id.
    fn acrescentar(&mut self, geometria: Geometria) -> Id {
        let id = self.proximo_id;
        self.proximo_id += 1;
        self.entidades.push(Entidade { id, camada: self.camada_atual, cor: None, geometria, props: Propriedades::default(), espaco: self.espaco_ativo.clone() });
        self.desfazer.push(Passo::Adicionou(id));
        self.refazer.clear();
        self.mudou();
        id
    }

    /// Acrescenta uma forma pronta na camada atual (retângulo, elipse, hachura…).
    pub fn adicionar_geometria(&mut self, geometria: Geometria) -> Id {
        self.acrescentar(geometria)
    }

    /// Desenha uma polilinha na camada atual. Precisa de ao menos dois vértices.
    pub fn adicionar_polilinha(&mut self, vertices: Vec<Vertice>, fechada: bool) -> Option<Id> {
        (vertices.len() >= 2).then(|| self.acrescentar(Geometria::Polilinha { vertices, fechada }))
    }

    /// Insere uma cópia do bloco `bloco` em `ponto` (escala 1, sem giro), na camada atual.
    pub fn adicionar_insercao(&mut self, bloco: usize, ponto: Ponto) -> Option<Id> {
        (bloco < self.blocos.len()).then(|| self.acrescentar(Geometria::Insercao { bloco, ponto, escala_x: 1.0, escala_y: 1.0, rotacao: 0.0 }))
    }

    /// Desenha um círculo na camada atual. O raio precisa ser positivo.
    pub fn adicionar_circulo(&mut self, centro: Ponto, raio: f64) -> Option<Id> {
        (raio > 0.0 && raio.is_finite()).then(|| self.acrescentar(Geometria::Circulo { centro, raio }))
    }

    /// Desenha um arco (graus, anti-horário do início ao fim) na camada atual.
    pub fn adicionar_arco(&mut self, centro: Ponto, raio: f64, inicio: f64, fim: f64) -> Option<Id> {
        (raio > 0.0 && raio.is_finite()).then(|| self.acrescentar(Geometria::Arco { centro, raio, inicio, fim }))
    }

    /// A menor caixa que contém tudo o que se vê onde se está trabalhando; `None` se não há nada.
    pub fn caixa(&self) -> Option<(Ponto, Ponto)> {
        self.caixa_em(&self.espaco_ativo)
    }

    /// Como `caixa`, num espaço dado.
    pub fn caixa_em(&self, espaco: &Espaco) -> Option<(Ponto, Ponto)> {
        let mut caixa: Option<(Ponto, Ponto)> = None;
        for e in self.entidades.iter().filter(|e| self.visivel_em(e, espaco)) {
            let mut juntar = |p: Ponto| {
                caixa = Some(match caixa {
                    None => (p, p),
                    Some((min, max)) => (
                        Ponto::novo3d(min.x.min(p.x), min.y.min(p.y), min.z.min(p.z)),
                        Ponto::novo3d(max.x.max(p.x), max.y.max(p.y), max.z.max(p.z)),
                    ),
                });
            };
            if let Geometria::Insercao { bloco, ponto, escala_x, escala_y, rotacao } = &e.geometria {
                if let (Some((min, max)), Some(b)) = (self.caixa_guardada_do_bloco(*bloco), self.blocos.get(*bloco)) {
                    let t = Transf::de_insercao(b.base, *ponto, *escala_x, *escala_y, *rotacao);
                    for c in [
                        min,
                        Ponto::novo3d(max.x, min.y, min.z),
                        Ponto::novo3d(min.x, max.y, min.z),
                        Ponto::novo3d(max.x, max.y, min.z),
                        Ponto::novo3d(min.x, min.y, max.z),
                        Ponto::novo3d(max.x, min.y, max.z),
                        Ponto::novo3d(min.x, max.y, max.z),
                        max,
                    ] {
                        juntar(t.aplicar(c));
                    }
                }
            } else {
                e.geometria.para_cada_ponto_de_caixa(&mut juntar);
            }
        }
        caixa
    }

    /// Desenha uma linha na camada atual e devolve o id dela.
    pub fn adicionar_linha(&mut self, a: Ponto, b: Ponto) -> Id {
        self.acrescentar(Geometria::Linha { a, b })
    }

    pub fn pode_desfazer(&self) -> bool {
        !self.desfazer.is_empty()
    }

    pub fn pode_refazer(&self) -> bool {
        !self.refazer.is_empty()
    }

    /// Quantos passos o histórico tem agora: a "marca" para [`Documento::juntar_historico`] e [`Documento::desfazer_ate`].
    pub fn marca_do_historico(&self) -> usize {
        self.desfazer.len()
    }

    /// Junta em **um** passo de desfazer tudo o que entrou no histórico depois de `marca` (um lote de ferramentas = um Ctrl+Z).
    pub fn juntar_historico(&mut self, marca: usize) {
        if self.desfazer.len() <= marca + 1 {
            return;
        }
        let mut passos = self.desfazer.split_off(marca);
        passos.reverse(); // o último feito é o primeiro a desfazer
        self.desfazer.push(Passo::Lote(passos));
        self.refazer.clear();
    }

    /// Desfaz tudo o que entrou no histórico depois de `marca` e esquece o refazer (cancelar um lote pela metade).
    pub fn desfazer_ate(&mut self, marca: usize) {
        while self.desfazer.len() > marca && self.desfazer() {}
        self.refazer.clear();
    }

    /// Desfaz o último passo; `false` se não há nada a desfazer.
    pub fn desfazer(&mut self) -> bool {
        let Some(passo) = self.desfazer.pop() else { return false };
        let inverso = self.aplicar(passo);
        self.refazer.push(inverso);
        true
    }

    /// Refaz o último passo desfeito; `false` se não há nada a refazer.
    pub fn refazer(&mut self) -> bool {
        let Some(passo) = self.refazer.pop() else { return false };
        let inverso = self.aplicar(passo);
        self.desfazer.push(inverso);
        true
    }

    /// Aplica um passo e devolve o passo que o desfaz.
    fn aplicar(&mut self, passo: Passo) -> Passo {
        self.mudou();
        match passo {
            Passo::Adicionou(id) => {
                let pos = self.entidades.iter().position(|e| e.id == id);
                // O histórico só guarda ids que existem; se sumiu, o passo inverso é vazio.
                let entidade = pos.map(|p| self.entidades.remove(p));
                match entidade {
                    Some(e) => Passo::Removeu(e),
                    None => Passo::Adicionou(id),
                }
            }
            Passo::Removeu(e) => {
                // Volta no lugar de antes (a lista fica em ordem de id), não por cima de tudo.
                let id = e.id;
                let i = self.entidades.partition_point(|x| x.id < id);
                self.entidades.insert(i, e);
                Passo::Adicionou(id)
            }
            Passo::Trocou(nova) => match self.entidades.iter_mut().find(|e| e.id == nova.id) {
                Some(e) => Passo::Trocou(std::mem::replace(e, nova)),
                None => Passo::Trocou(nova),
            },
            Passo::Camadas { camadas, atual } => {
                let antes = Passo::Camadas { camadas: std::mem::replace(&mut self.camadas, camadas), atual: self.camada_atual };
                self.camada_atual = atual;
                antes
            }
            Passo::Tudo(captura) => {
                let Captura { camadas, atual, entidades, blocos } = *captura;
                let antes = Captura {
                    camadas: std::mem::replace(&mut self.camadas, camadas),
                    atual: std::mem::replace(&mut self.camada_atual, atual),
                    entidades: std::mem::replace(&mut self.entidades, entidades),
                    blocos: std::mem::replace(&mut self.blocos, blocos),
                };
                self.caixas_dos_blocos = (0..self.blocos.len()).map(|i| self.caixa_do_bloco(i, 0)).collect();
                Passo::Tudo(Box::new(antes))
            }
            Passo::Layouts(antes) => Passo::Layouts(self.repor_layouts(antes)),
            Passo::AdicionouBloco => match self.blocos.pop() {
                Some(b) => {
                    self.caixas_dos_blocos.pop();
                    Passo::RemoveuBloco(b)
                }
                None => Passo::AdicionouBloco,
            },
            Passo::RemoveuBloco(b) => {
                self.blocos.push(b);
                self.caixas_dos_blocos.push(self.caixa_do_bloco(self.blocos.len() - 1, 0));
                Passo::AdicionouBloco
            }
            Passo::Lote(passos) => {
                // Os trechos seguidos de adicionar/remover/trocar vão numa passada só (ver `aplicar_lote_simples`).
                let simples = |p: &Passo| matches!(p, Passo::Adicionou(_) | Passo::Removeu(_) | Passo::Trocou(_));
                let mut inversos = Vec::new();
                let mut corrida = Vec::new();
                for p in passos {
                    if simples(&p) {
                        corrida.push(p);
                        continue;
                    }
                    if !corrida.is_empty() {
                        inversos.push(self.aplicar_lote_simples(std::mem::take(&mut corrida)));
                    }
                    inversos.push(self.aplicar(p));
                }
                if !corrida.is_empty() {
                    inversos.push(self.aplicar_lote_simples(corrida));
                }
                // Um só inverso não ganha outra camada de lote (senão cada desfazer/refazer aninharia mais um).
                if inversos.len() == 1 {
                    return inversos.pop().unwrap_or(Passo::Lote(Vec::new()));
                }
                inversos.reverse();
                Passo::Lote(inversos)
            }
        }
    }

    /// Um lote só de adicionar/remover/trocar numa passada: O(n + passos), não O(n × passos)
    /// (desfazer "mover 50 mil objetos" levava segundos). Mesmo resultado de aplicar um por um.
    fn aplicar_lote_simples(&mut self, passos: Vec<Passo>) -> Passo {
        let pos: HashMap<Id, usize> = self.entidades.iter().enumerate().map(|(i, e)| (e.id, i)).collect();
        // `fora`: das que estão na lista, as que saem no fim; `voltam`: as que entram no fim.
        let mut fora: HashSet<Id> = HashSet::new();
        let mut voltam: HashMap<Id, Entidade> = HashMap::new();
        let mut inversos = Vec::with_capacity(passos.len());
        for p in passos {
            inversos.push(match p {
                Passo::Adicionou(id) => {
                    if let Some(e) = voltam.remove(&id) {
                        Passo::Removeu(e)
                    } else if let Some(&i) = pos.get(&id).filter(|_| !fora.contains(&id)) {
                        fora.insert(id);
                        Passo::Removeu(self.entidades[i].clone())
                    } else {
                        Passo::Adicionou(id)
                    }
                }
                Passo::Removeu(e) => {
                    let id = e.id;
                    match pos.get(&id) {
                        Some(&i) if fora.remove(&id) => self.entidades[i] = e,
                        _ => {
                            voltam.insert(id, e);
                        }
                    }
                    Passo::Adicionou(id)
                }
                Passo::Trocou(nova) => {
                    let id = nova.id;
                    if let Some(e) = voltam.get_mut(&id) {
                        Passo::Trocou(std::mem::replace(e, nova))
                    } else if let Some(&i) = pos.get(&id).filter(|_| !fora.contains(&id)) {
                        Passo::Trocou(std::mem::replace(&mut self.entidades[i], nova))
                    } else {
                        Passo::Trocou(nova)
                    }
                }
                outro => outro,
            });
        }
        if !fora.is_empty() {
            self.entidades.retain(|e| !fora.contains(&e.id));
        }
        if !voltam.is_empty() {
            let mut novas: Vec<Entidade> = voltam.into_values().collect();
            novas.sort_by_key(|e| e.id);
            let mut novas = novas.into_iter().peekable();
            let antigas = std::mem::take(&mut self.entidades);
            self.entidades.reserve(antigas.len() + novas.len());
            for e in antigas {
                while let Some(n) = novas.next_if(|n| n.id < e.id) {
                    self.entidades.push(n);
                }
                self.entidades.push(e);
            }
            self.entidades.extend(novas);
        }
        inversos.reverse();
        Passo::Lote(inversos)
    }
}

#[cfg(test)]
mod testes_do_lote {
    use super::*;

    #[test]
    fn desfazer_apagar_devolve_na_mesma_ordem_e_cota_desfaz_e_refaz() {
        let mut d = Documento::default();
        let ids: Vec<Id> = (0..4).map(|i| d.adicionar_linha(Ponto::novo(0.0, f64::from(i)), Ponto::novo(1.0, f64::from(i)))).collect();
        d.aplicar_mudancas(vec![Mudanca::Remover(ids[1]), Mudanca::Remover(ids[2]), Mudanca::Trocar(ids[3], Geometria::Ponto { p: Ponto::novo(9.0, 9.0) })]);
        assert!(d.desfazer());
        assert_eq!(d.entidades().iter().map(|e| e.id).collect::<Vec<_>>(), ids, "a ordem de desenho volta como era");
        assert!(matches!(d.entidade(ids[3]).unwrap().geometria, Geometria::Linha { .. }));
        for _ in 0..3 {
            assert!(d.refazer());
            assert_eq!(d.entidades().len(), 2);
            assert!(d.desfazer());
            assert_eq!(d.entidades().len(), 4);
        }
        let blocos = d.blocos().len();
        let cota = d.adicionar_cota(vec![Geometria::Ponto { p: Ponto::novo(0.0, 0.0) }], Ponto::novo(0.0, 0.0)).unwrap();
        assert!(d.desfazer());
        assert!(d.entidade(cota).is_none() && d.blocos().len() == blocos);
        assert!(d.refazer());
        assert!(d.entidade(cota).is_some() && d.blocos().len() == blocos + 1);
    }

    #[test]
    fn juntar_historico_vira_um_passo_e_desfazer_ate_volta_ao_inicio() {
        let mut d = Documento::default();
        d.adicionar_linha(Ponto::novo(0.0, 0.0), Ponto::novo(1.0, 0.0));
        let marca = d.marca_do_historico();
        for i in 0..3 {
            d.adicionar_linha(Ponto::novo(0.0, f64::from(i)), Ponto::novo(5.0, f64::from(i)));
        }
        assert_eq!(d.marca_do_historico(), marca + 3);
        d.juntar_historico(marca);
        assert_eq!(d.marca_do_historico(), marca + 1, "três passos viram um");
        assert!(d.desfazer());
        assert_eq!(d.entidades().len(), 1, "um desfazer tira as três");
        assert!(d.refazer());
        assert_eq!(d.entidades().len(), 4);
        d.desfazer_ate(marca);
        assert_eq!((d.entidades().len(), d.pode_refazer()), (1, false), "cancelar o lote volta ao começo");
    }
}
