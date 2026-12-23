//! Exportar o desenho em **PDF vetorial**, uma página por folha.
//!
//! O que sai é o mesmo que o app desenha: o `quadro` do motor (blocos, hachuras, tipos de linha, espessuras,
//! textos) é montado com uma vista em que **1 pixel = 1 ponto do PDF**, e o resultado vira caminhos e textos do
//! PDF. Nada de imagem: as linhas continuam vetoriais, e o texto usa a fonte padrão Helvetica (letras gregas e setas saem
//! na fonte padrão Symbol, que o leitor de PDF já traz).
//!
//! Uma **folha** é um retângulo fechado na camada `FOLHA`; cada folha (que não está dentro de outra) vira uma
//! página, na ordem da esquerda para a direita. Sem folhas, sai uma página com o desenho inteiro.
//! Um **layout** (espaço do papel) sai com [`exportar_layouts`], no papel dele e em tamanho real.
//! No modo papel as cores claras (feitas para o fundo escuro da tela) viram preto, e os preenchimentos escuros
//! clareiam, para o texto continuar legível no papel.

use feathercad_core::documento::{AlinhaH, AlinhaV, Documento, Espaco, Geometria, InfoLayout, PROFUNDIDADE_MAXIMA};
use feathercad_core::geom::{Ponto, Transf};
use feathercad_core::quadro;
use feathercad_core::vista::Vista;

/// Pontos do PDF por milímetro.
const PT_POR_MM: f64 = 72.0 / 25.4;
/// 0,7 pt (0,25 mm, a caneta fina padrão de plotagem) para cada pixel de espessura do quadro (1 px = linha fina padrão).
const PT_POR_PX_DE_TRACO: f64 = 0.7;
/// Erro máximo, em pontos, ao transformar arco e círculo em cordas (0,04 pt ≈ 0,014 mm: invisível no papel).
const TOLERANCIA_DO_ARCO_NO_PAPEL_PX: f64 = 0.04;
/// Altura das maiúsculas da Helvetica em relação ao corpo da fonte.
const ALTURA_DA_MAIUSCULA: f64 = 0.718;

/// O tamanho do papel em milímetros (em pé: largura menor que a altura).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Papel {
    pub largura_mm: f64,
    pub altura_mm: f64,
}

impl Papel {
    pub const A4: Papel = Papel { largura_mm: 210.0, altura_mm: 297.0 };
    pub const A3: Papel = Papel { largura_mm: 297.0, altura_mm: 420.0 };
    pub const A2: Papel = Papel { largura_mm: 420.0, altura_mm: 594.0 };
    pub const A1: Papel = Papel { largura_mm: 594.0, altura_mm: 841.0 };
    pub const A0: Papel = Papel { largura_mm: 841.0, altura_mm: 1189.0 };
    /// Acima do A0 (ISO 216: cada um tem o dobro da área do anterior). O PDF aceita até 5080 mm por lado.
    pub const A2A0: Papel = Papel { largura_mm: 1189.0, altura_mm: 1682.0 };
    pub const A4A0: Papel = Papel { largura_mm: 1682.0, altura_mm: 2378.0 };
    pub const A8A0: Papel = Papel { largura_mm: 2378.0, altura_mm: 3364.0 };
    pub const A16A0: Papel = Papel { largura_mm: 3364.0, altura_mm: 4756.0 };
    /// Cada página no papel da própria folha inserida (A0 e A1 no mesmo arquivo); retângulo solto da camada `FOLHA` sai
    /// em tamanho real, pela unidade do desenho (sem unidade, 1 = 1 mm; máximo do PDF: 5 m).
    pub const AUTO: Papel = Papel { largura_mm: -1.0, altura_mm: -1.0 };

    /// `A4`…`A0`, `2A0`, `4A0`, `8A0`, `16A0` ou `FOLHA`/`AUTO` (o papel da própria folha; sem diferenciar maiúscula).
    pub fn de_nome(nome: &str) -> Option<Self> {
        match nome.trim().to_ascii_uppercase().as_str() {
            "A4" => Some(Self::A4),
            "A3" => Some(Self::A3),
            "A2" => Some(Self::A2),
            "A1" => Some(Self::A1),
            "A0" => Some(Self::A0),
            "2A0" => Some(Self::A2A0),
            "4A0" => Some(Self::A4A0),
            "8A0" => Some(Self::A8A0),
            "16A0" => Some(Self::A16A0),
            "FOLHA" | "AUTO" => Some(Self::AUTO),
            _ => None,
        }
    }
}

/// Como o papel fica na página: conforme a folha, ou forçado.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Orientacao {
    /// Deitado se a folha é mais larga que alta, em pé no resto.
    #[default]
    Automatica,
    Horizontal,
    Vertical,
}

impl Orientacao {
    /// `automatica`, `horizontal` ou `vertical` (sem diferenciar maiúscula).
    pub fn de_nome(nome: &str) -> Option<Self> {
        match nome.trim().to_ascii_lowercase().as_str() {
            "automatica" | "automática" | "auto" => Some(Self::Automatica),
            "horizontal" => Some(Self::Horizontal),
            "vertical" => Some(Self::Vertical),
            _ => None,
        }
    }
}

/// Como exportar.
#[derive(Clone, Copy, Debug)]
pub struct Opcoes {
    pub papel: Papel,
    pub orientacao: Orientacao,
    /// Cores para o papel (claras → preto; preenchimentos escuros → claros). `false` = as cores do desenho.
    pub modo_papel: bool,
}

impl Default for Opcoes {
    fn default() -> Self {
        Self { papel: Papel::A3, orientacao: Orientacao::Automatica, modo_papel: true }
    }
}

type Caixa = (Ponto, Ponto);

/// As folhas do desenho: as inseridas pelo botão (blocos `FOLHA-n`) e os retângulos fechados da camada `FOLHA` que não estão
/// dentro de outro. Ordem: primeiro as inseridas, pelo número da folha no carimbo (o `05` de `05/12`; sem número, a ordem de
/// criação, que é o número de fábrica); depois os retângulos, da esquerda para a direita. A posição no desenho só desempata.
/// Sem nenhuma, uma folha só, com o desenho inteiro.
pub fn folhas(doc: &Documento) -> Vec<Caixa> {
    let marcadas = folhas_marcadas(doc);
    if marcadas.is_empty() { caixa_do_desenho(doc).into_iter().collect() } else { marcadas }
}

/// Só as folhas de verdade (inseridas ou retângulos na camada FOLHA): vazia quando o PDF sai com o desenho inteiro.
pub fn folhas_marcadas(doc: &Documento) -> Vec<Caixa> {
    let retangulos: Vec<Caixa> = doc
        .entidades()
        .iter()
        .filter(|e| e.espaco == Espaco::Modelo && doc.camadas().get(e.camada).is_some_and(|c| c.nome.eq_ignore_ascii_case("FOLHA")))
        .filter_map(|e| match &e.geometria {
            Geometria::Polilinha { vertices, fechada: true } if vertices.len() == 4 => Some(caixa_de(vertices.iter().map(|v| v.p))),
            _ => None,
        })
        .collect();
    // Chave de ordem: (0, número da folha, criação) para as inseridas; (1, 0, 0) para os retângulos (só a posição conta).
    let mut lista: Vec<((u8, u32, usize), Caixa)> = retangulos.into_iter().map(|c| ((1, 0, 0), c)).collect();
    lista.extend(doc.folhas_inseridas().iter().map(|f| ((0, numero_da_folha(doc, f.indice).unwrap_or(f.indice as u32 + 1), f.indice), (f.min, f.max))));
    let copia: Vec<Caixa> = lista.iter().map(|(_, c)| *c).collect();
    lista.retain(|(_, (a, b))| !copia.iter().any(|(c, d)| (c, d) != (a, b) && c.x <= a.x && c.y <= a.y && d.x >= b.x && d.y >= b.y && (d.x - c.x) * (d.y - c.y) > (b.x - a.x) * (b.y - a.y)));
    lista.sort_by(|(ka, (a, _)), (kb, (b, _))| ka.cmp(kb).then(a.x.total_cmp(&b.x)).then(b.y.total_cmp(&a.y)));
    lista.into_iter().map(|(_, c)| c).collect()
}

/// O número da folha escrito no carimbo (`05/12` → 5, `FL-3` → 3); `None` se o campo está vazio ou não tem número.
fn numero_da_folha(doc: &Documento, indice: usize) -> Option<u32> {
    let campo = doc.folha_campos(indice).ok()?.folha;
    let digitos: String = campo.chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
    digitos.parse().ok()
}

fn caixa_de(pontos: impl Iterator<Item = Ponto>) -> Caixa {
    let mut min = Ponto::novo(f64::INFINITY, f64::INFINITY);
    let mut max = Ponto::novo(f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in pontos {
        min = Ponto::novo(min.x.min(p.x), min.y.min(p.y));
        max = Ponto::novo(max.x.max(p.x), max.y.max(p.y));
    }
    (min, max)
}

/// Passa por tudo o que se vê nos espaços em que `onde` diz sim, também dentro dos blocos (cada inserção conta), com a transformação que leva ao desenho.
fn para_cada_visivel(doc: &Documento, onde: impl Fn(&Espaco) -> bool, f: &mut dyn FnMut(&Geometria, &Transf)) {
    fn descer(doc: &Documento, g: &Geometria, t: &Transf, profundidade: u8, f: &mut dyn FnMut(&Geometria, &Transf)) {
        let Geometria::Insercao { bloco, ponto, escala_x, escala_y, rotacao } = g else { return f(g, t) };
        let (Some(b), true) = (doc.blocos().get(*bloco), profundidade < PROFUNDIDADE_MAXIMA) else { return };
        let dentro = t.depois_de(&Transf::de_insercao(b.base, *ponto, *escala_x, *escala_y, *rotacao));
        for n in b.entidades.iter().filter(|n| doc.camadas().get(n.camada).is_some_and(|c| c.visivel())) {
            descer(doc, &n.geometria, &dentro, profundidade + 1, f);
        }
    }
    for e in doc.entidades().iter().filter(|e| onde(&e.espaco) && doc.visivel_em(e, &e.espaco)) {
        descer(doc, &e.geometria, &Transf::mover(0.0, 0.0), 0, f);
    }
}

/// Os cantos de um texto como o PDF o escreve (largura da Helvetica, alinhamento e giro), com folga para acento e perna.
fn cantos_do_texto(g: &Geometria, t: &Transf) -> Option<[Ponto; 4]> {
    let Geometria::Texto { ponto, altura, rotacao, conteudo, h, v } = g else { return None };
    let (p, altura) = (t.aplicar(*ponto), altura * t.escala_media());
    let (seno, cosseno) = (rotacao + t.rotacao_graus()).to_radians().sin_cos();
    let largura = largura_do_conteudo(conteudo, altura);
    let x = match h {
        AlinhaH::Esquerda => 0.0,
        AlinhaH::Centro => -largura / 2.0,
        AlinhaH::Direita => -largura,
    };
    let y = match v {
        AlinhaV::Base => 0.0,
        AlinhaV::Baixo => altura * 0.2,
        AlinhaV::Meio => -altura / 2.0,
        AlinhaV::Topo => -altura,
    };
    let (baixo, cima) = (y - altura * 0.3, y + altura * 1.3);
    Some([(x, baixo), (x + largura, baixo), (x + largura, cima), (x, cima)].map(|(x, y)| Ponto::novo(p.x + x * cosseno - y * seno, p.y + x * seno + y * cosseno)))
}

/// O que o PDF não mostra como a tela: (imagens, textos com letra que sai como `?`), também dentro dos blocos.
pub fn perdas(doc: &Documento) -> (usize, usize) {
    let (mut imagens, mut textos) = (0, 0);
    para_cada_visivel(doc, |_| true, &mut |g, _| match g {
        Geometria::Imagem { arquivo, .. } => imagens += usize::from(!crate::figura::legivel(arquivo)),
        Geometria::Texto { conteudo, .. } if conteudo.chars().any(|c| c != '?' && simbolo(c).is_none() && winansi(c) == b'?') => textos += 1,
        _ => {}
    });
    (imagens, textos)
}

/// A caixa do que se vê no desenho (blocos e textos inteiros), com 2 % de folga (`None` se está vazio).
fn caixa_do_desenho(doc: &Documento) -> Option<Caixa> {
    let mut pts: Vec<Ponto> = Vec::new();
    para_cada_visivel(doc, |e| *e == Espaco::Modelo, &mut |g, t| match cantos_do_texto(g, t) {
        Some(cantos) => pts.extend(cantos),
        None => g.para_cada_ponto_de_caixa(&mut |p| pts.push(t.aplicar(p))),
    });
    if pts.is_empty() {
        return None;
    }
    let (min, max) = caixa_de(pts.into_iter());
    let folga = ((max.x - min.x).max(max.y - min.y) * 0.02).max(1e-6);
    Some((Ponto::novo(min.x - folga, min.y - folga), Ponto::novo(max.x + folga, max.y + folga)))
}

// ---------------------------------------------------------------- ler o quadro

struct Segmento {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    cor: u32,
    espessura: f64,
}

struct Texto {
    x: f64,
    y: f64,
    altura: f64,
    giro: f64,
    largura: f64,
    h: u8,
    v: u8,
    cor: u32,
    conteudo: String,
}

/// Uma imagem raster: o canto de cima à esquerda, a largura e a altura (de cima para baixo) inteiras e o arquivo.
struct Imagem {
    canto: (f64, f64),
    u: (f64, f64),
    v: (f64, f64),
    arquivo: String,
}

struct Preenchimento {
    cor: u32,
    lacos: Vec<Vec<(f64, f64)>>,
}

/// Uma máscara: cobre o que veio antes dela (os primeiros `segmentos`, `textos` e `preenchimentos` do quadro).
struct Corte {
    camada: usize,
    segmentos: usize,
    textos: usize,
    preenchimentos: usize,
    imagens: usize,
    lacos: Vec<Vec<(f64, f64)>>,
}

#[derive(Default)]
struct Quadro {
    segmentos: Vec<Segmento>,
    textos: Vec<Texto>,
    preenchimentos: Vec<Preenchimento>,
    imagens: Vec<Imagem>,
    cortes: Vec<Corte>,
}

/// O que se desenha entre uma máscara e a seguinte (sem máscara, o quadro todo).
struct Faixa<'a> {
    segmentos: &'a [Segmento],
    textos: &'a [Texto],
    preenchimentos: &'a [Preenchimento],
    imagens: &'a [Imagem],
}

impl Quadro {
    /// A faixa entre a máscara `i - 1` e a `i`.
    fn faixa(&self, i: usize) -> Faixa<'_> {
        let ate = |i: usize| self.cortes.get(i).map_or((self.segmentos.len(), self.textos.len(), self.preenchimentos.len(), self.imagens.len()), |c| (c.segmentos, c.textos, c.preenchimentos, c.imagens));
        let ((s0, t0, p0, i0), (s, t, p, im)) = (if i == 0 { (0, 0, 0, 0) } else { ate(i - 1) }, ate(i));
        Faixa { segmentos: &self.segmentos[s0..s], textos: &self.textos[t0..t], preenchimentos: &self.preenchimentos[p0..p], imagens: &self.imagens[i0..im] }
    }
}

impl Faixa<'_> {
    fn vazia(&self) -> bool {
        self.segmentos.is_empty() && self.textos.is_empty() && self.preenchimentos.is_empty()
    }
}

struct Leitor<'a> {
    b: &'a [u8],
    i: usize,
}

impl Leitor<'_> {
    fn pegar(&mut self, n: usize) -> Result<&[u8], String> {
        let fim = self.i.checked_add(n).filter(|f| *f <= self.b.len()).ok_or("quadro truncado")?;
        let r = &self.b[self.i..fim];
        self.i = fim;
        Ok(r)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.pegar(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.pegar(2)?.try_into().map_err(|_| "quadro truncado")?))
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.pegar(4)?.try_into().map_err(|_| "quadro truncado")?))
    }
    fn f32(&mut self) -> Result<f64, String> {
        Ok(f64::from(f32::from_le_bytes(self.pegar(4)?.try_into().map_err(|_| "quadro truncado")?)))
    }
    fn lacos(&mut self) -> Result<Vec<Vec<(f64, f64)>>, String> {
        let n = self.u32()?;
        (0..n)
            .map(|_| {
                let nv = self.u32()?;
                (0..nv).map(|_| Ok((self.f32()?, self.f32()?))).collect()
            })
            .collect()
    }
}

/// Lê um quadro `FCQ1` (o fundo, se houver, é ignorado).
fn ler_quadro(bytes: &[u8]) -> Result<Quadro, String> {
    let mut l = Leitor { b: bytes, i: 0 };
    if l.pegar(4)? != quadro::MAGIA_NOVO {
        return Err("quadro inesperado".into());
    }
    l.pegar(8)?; // versão
    let mut q = Quadro::default();
    for _ in 0..l.u32()? {
        let (x1, y1, x2, y2) = (l.f32()?, l.f32()?, l.f32()?, l.f32()?);
        let cor = l.u32()?;
        let espessura = l.f32()?;
        q.segmentos.push(Segmento { x1, y1, x2, y2, cor, espessura });
    }
    for _ in 0..l.u32()? {
        let (x, y, altura, giro, largura) = (l.f32()?, l.f32()?, l.f32()?, l.f32()?, l.f32()?);
        let (h, v) = (l.u8()?, l.u8()?);
        let cor = l.u32()?;
        let n = usize::from(l.u16()?);
        let conteudo = String::from_utf8_lossy(l.pegar(n)?).into_owned();
        q.textos.push(Texto { x, y, altura, giro, largura, h, v, cor, conteudo });
    }
    for _ in 0..l.u32()? {
        q.preenchimentos.push(Preenchimento { cor: l.u32()?, lacos: l.lacos()? });
    }
    let marcas = l.u32()? as usize + l.u32()? as usize;
    l.pegar(marcas * quadro::BYTES_POR_MARCA)?;
    for _ in 0..l.u32()? {
        let [canto, u, v] = [(l.f32()?, l.f32()?), (l.f32()?, l.f32()?), (l.f32()?, l.f32()?)];
        let n = usize::from(l.u16()?);
        q.imagens.push(Imagem { canto, u, v, arquivo: String::from_utf8_lossy(l.pegar(n)?).into_owned() });
    }
    if l.i < bytes.len() {
        for _ in 0..l.u32()? {
            let [camada, segmentos, textos, preenchimentos, imagens] = [l.u32()?, l.u32()?, l.u32()?, l.u32()?, l.u32()?].map(|n| n as usize);
            q.cortes.push(Corte { camada, segmentos, textos, preenchimentos, imagens, lacos: l.lacos()? });
        }
    }
    Ok(q)
}

// ---------------------------------------------------------------- cores e texto

fn canais(cor: u32) -> (f64, f64, f64) {
    (f64::from((cor >> 16) & 0xFF) / 255.0, f64::from((cor >> 8) & 0xFF) / 255.0, f64::from(cor & 0xFF) / 255.0)
}

fn luminancia((r, g, b): (f64, f64, f64)) -> f64 {
    0.299 * r + 0.587 * g + 0.114 * b
}

/// A cor de um traço ou texto. No modo papel, o que foi feito para o fundo escuro da tela precisa ficar legível no branco:
/// cinza claro (texto secundário, guias) vira preto; cor viva e clara (amarelo, ciano) escurece mantendo o tom.
fn cor_do_traco(cor: u32, papel: bool) -> (f64, f64, f64) {
    let c = canais(cor);
    if !papel {
        return c;
    }
    let l = luminancia(c);
    let saturacao = c.0.max(c.1).max(c.2) - c.0.min(c.1).min(c.2);
    if saturacao < 0.15 {
        return if l > 0.7 { (0.0, 0.0, 0.0) } else { c };
    }
    if l > 0.55 {
        let f = 0.45 / l;
        (c.0 * f, c.1 * f, c.2 * f)
    } else {
        c
    }
}

/// Largura e altura dos laços juntos.
fn lados(lacos: &[Vec<(f64, f64)>]) -> (f64, f64) {
    let lado = |eixo: fn(&(f64, f64)) -> f64| {
        let (menor, maior) = lacos.iter().flatten().map(eixo).fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
        maior - menor
    };
    (lado(|p| p.0), lado(|p| p.1))
}

/// A cor de um preenchimento: no modo papel, o claro vira preto se é símbolo cheio ou tira fina (o menor lado até `PONTA_MAXIMA`; na área maior a cor fica) e o escuro
/// clareia (fundo de peça). O branco puro é a cor 7 do AutoCAD, que imprime preta em qualquer tamanho.
fn cor_do_preenchimento(cor: u32, lacos: &[Vec<(f64, f64)>], papel: bool) -> (f64, f64, f64) {
    let c = canais(cor);
    if !papel {
        return c;
    }
    let l = luminancia(c);
    if l > 0.8 {
        let (largura, altura) = lados(lacos);
        if cor & 0xFF_FF_FF == 0xFF_FF_FF || largura.min(altura) <= PONTA_MAXIMA { (0.0, 0.0, 0.0) } else { c }
    } else if l < 0.5 {
        let t = ((0.85 - l) / (1.0 - l)).clamp(0.0, 1.0);
        (c.0 + (1.0 - c.0) * t, c.1 + (1.0 - c.1) * t, c.2 + (1.0 - c.2) * t)
    } else {
        c
    }
}

/// O maior lado (pontos do PDF, 3,5 mm) de um triângulo ou círculo cheio que ainda é ponta de seta, não fundo de peça.
const PONTA_MAXIMA: f64 = 10.0;
/// O mesmo para o triângulo esguio (dois lados iguais, base de até meio comprimento), que é seta e não peça: 21 mm.
const PONTA_ESGUIA_MAXIMA: f64 = 60.0;

/// É a ponta de uma seta ou a bolinha de uma chamada? Ela sai na cor da linha dela, sem clarear.
fn ponta_de_seta(lacos: &[Vec<(f64, f64)>]) -> bool {
    let [laco] = lacos else { return false };
    let mut pts = laco.clone();
    pts.dedup();
    if pts.len() > 1 && pts.first() == pts.last() {
        pts.pop();
    }
    let (largura, altura) = lados(lacos);
    if let [a, b, c] = pts[..] {
        let d = |p: (f64, f64), q: (f64, f64)| (p.0 - q.0).hypot(p.1 - q.1);
        let mut lados = [d(a, b), d(b, c), d(c, a)];
        lados.sort_by(f64::total_cmp);
        if lados[2] - lados[1] < lados[2] * 0.02 && lados[0] <= lados[2] * 0.5 && lados[2] <= PONTA_ESGUIA_MAXIMA {
            return true;
        }
    }
    if pts.len() < 3 || largura.max(altura) > PONTA_MAXIMA {
        return false;
    }
    let n = pts.len() as f64;
    let centro = (pts.iter().map(|p| p.0).sum::<f64>() / n, pts.iter().map(|p| p.1).sum::<f64>() / n);
    let raio = largura.max(altura) / 2.0;
    pts.len() == 3 || (pts.len() > 6 && pts.iter().all(|p| ((p.0 - centro.0).hypot(p.1 - centro.1) - raio).abs() < raio * 0.1))
}

/// Larguras da Helvetica (por mil do corpo) para ASCII de 32 a 126.
const LARGURAS: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667,
    556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722,
    500, 500, 500, 334, 260, 334, 584,
];

/// O byte do caractere na codificação WinAnsi (`?` se não existe nela).
fn winansi(c: char) -> u8 {
    match c {
        '\u{2013}' => 0x96,
        '\u{2014}' => 0x97,
        '\u{2022}' => 0x95,
        '\u{2026}' => 0x85,
        '\u{2018}' => 0x91,
        '\u{2019}' => 0x92,
        '\u{201C}' => 0x93,
        '\u{201D}' => 0x94,
        '\u{20AC}' => 0x80,
        c if (c as u32) < 256 => c as u32 as u8,
        _ => b'?',
    }
}

/// Largura do texto em relação ao corpo da fonte (1.0 = o corpo).
fn largura_do_texto(bytes: &[u8]) -> f64 {
    bytes.iter().map(|&b| if (32..=126).contains(&b) { f64::from(LARGURAS[usize::from(b) - 32]) } else if b == 0xD8 { 778.0 } else { 556.0 }).sum::<f64>() / 1000.0
}

/// Largura de `conteudo` desenhado com letra de `altura` (a mesma métrica Helvetica do PDF), na unidade da altura.
pub fn largura_do_conteudo(conteudo: &str, altura: f64) -> f64 {
    trechos(conteudo).iter().map(largura_do_trecho).sum::<f64>() * altura / ALTURA_DA_MAIUSCULA
}

/// O byte da letra grega ou seta na fonte Symbol (`None` = não é dela).
fn simbolo(c: char) -> Option<u8> {
    Some(match c {
        '\u{0394}' => b'D',
        '\u{0398}' => b'Q',
        '\u{039B}' => b'L',
        '\u{03A0}' => b'P',
        '\u{03A3}' => b'S',
        '\u{03A6}' => b'F',
        '\u{03A9}' => b'W',
        '\u{03B1}' => b'a',
        '\u{03B2}' => b'b',
        '\u{03B3}' => b'g',
        '\u{03B4}' => b'd',
        '\u{03B5}' => b'e',
        '\u{03B8}' => b'q',
        '\u{03BB}' => b'l',
        '\u{03BC}' => b'm',
        '\u{03C0}' => b'p',
        '\u{03C1}' => b'r',
        '\u{03C3}' => b's',
        '\u{03C4}' => b't',
        '\u{03C6}' => b'f',
        '\u{03C9}' => b'w',
        '\u{2190}' => 0xAC,
        '\u{2191}' => 0xAD,
        '\u{2192}' => 0xAE,
        '\u{2193}' => 0xAF,
        '\u{2264}' => 0xA3,
        '\u{2265}' => 0xB3,
        '\u{2248}' => 0xBB,
        '\u{2260}' => 0xB9,
        '\u{221E}' => 0xA5,
        _ => return None,
    })
}

/// Um pedaço de texto todo na mesma fonte: Helvetica (WinAnsi) ou Symbol.
struct Trecho {
    simbolo: bool,
    bytes: Vec<u8>,
}

/// Divide o texto em pedaços de Helvetica e de Symbol.
fn trechos(texto: &str) -> Vec<Trecho> {
    let mut v: Vec<Trecho> = Vec::new();
    for c in texto.chars() {
        let (e_simbolo, b) = simbolo(c).map_or_else(|| (false, winansi(c)), |b| (true, b));
        match v.last_mut() {
            Some(t) if t.simbolo == e_simbolo => t.bytes.push(b),
            _ => v.push(Trecho { simbolo: e_simbolo, bytes: vec![b] }),
        }
    }
    v
}

/// Largura de um pedaço em relação ao corpo (Symbol: 0,6 por letra; setas 1,0).
fn largura_do_trecho(t: &Trecho) -> f64 {
    if t.simbolo {
        t.bytes.iter().map(|&b| if (0xAC..=0xAF).contains(&b) { 1.0 } else { 0.6 }).sum()
    } else {
        largura_do_texto(&t.bytes)
    }
}

fn escapar(bytes: &[u8], saida: &mut Vec<u8>) {
    for &b in bytes {
        if matches!(b, b'(' | b')' | b'\\') {
            saida.push(b'\\');
        }
        saida.push(b);
    }
}

fn n(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" { "0".into() } else { s.to_string() }
}

// ---------------------------------------------------------------- uma página

/// A espessura do traço em pontos. A linha fina (1 px no quadro) sai como fio de cabelo (`0 w`): o leitor a desenha com 1 pixel
/// da tela em qualquer zoom, como o próprio FeatherCAD, e os detalhes não se fundem quando se aproxima. Só a linha grossa tem largura fixa.
fn largura_do_traco(espessura_px: f64) -> f64 {
    if espessura_px <= 1.0 {
        0.0
    } else {
        espessura_px * PT_POR_PX_DE_TRACO
    }
}

/// Uma área cheia (par-ímpar).
fn encher(lacos: &[Vec<(f64, f64)>], (r, g, b): (f64, f64, f64), altura_pt: f64, o: &mut Vec<u8>) {
    o.extend(format!("{} {} {} rg\n", n(r), n(g), n(b)).bytes());
    for laco in lacos.iter().filter(|l| l.len() >= 3) {
        for (i, (px, py)) in laco.iter().enumerate() {
            o.extend(format!("{} {} {}\n", n(*px), n(altura_pt - *py), if i == 0 { "m" } else { "l" }).bytes());
        }
        o.extend(b"h\n");
    }
    o.extend(b"f*\n");
}

/// O nome de uma imagem no PDF, o mesmo em todas as páginas.
fn nome_da_imagem(arquivo: &str) -> String {
    let mut h = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(arquivo, &mut h);
    format!("I{:016x}", std::hash::Hasher::finish(&h))
}

fn escrever_imagens(imagens: &[Imagem], altura_pt: f64) -> Vec<u8> {
    let uma = |i: &Imagem| {
        // O PDF desenha no quadrado de lado 1, com o Y para cima.
        let m = [i.u.0, -i.u.1, -i.v.0, i.v.1, i.canto.0 + i.v.0, altura_pt - i.canto.1 - i.v.1].map(n);
        format!("q {} cm /{} Do Q\n", m.join(" "), nome_da_imagem(&i.arquivo))
    };
    imagens.iter().map(uma).collect::<String>().into_bytes()
}

/// Os objetos do PDF de uma imagem: a transparência (se há) e os pontos. Sem o arquivo, um desenho vazio, que não pinta nada.
fn objetos_da_imagem(arquivo: &str, id_da_mascara: usize) -> Result<(Option<Vec<u8>>, Vec<u8>), String> {
    let comprimido = |cabeca: &str, dados: &[u8]| {
        let z = comprimir(dados)?;
        Ok::<_, String>([format!("<< {cabeca} /Length {} /Filter /FlateDecode >>\nstream\n", z.len()).as_bytes(), &z, b"\nendstream"].concat())
    };
    // shortcut: a foto JPEG vai recomprimida sem perda (PDF maior); copiar os bytes dela com `DCTDecode` se pesar.
    let Some(figura) = crate::figura::bytes(arquivo).and_then(|b| image::load_from_memory(&b).ok()) else {
        return Ok((None, comprimido("/Type /XObject /Subtype /Form /BBox [0 0 1 1]", b"")?));
    };
    let (transparente, pontos) = (figura.color().has_alpha(), figura.to_rgba8());
    let cabeca = |cor: &str, mais: &str| format!("/Type /XObject /Subtype /Image /Width {} /Height {} /BitsPerComponent 8 /ColorSpace /{cor}{mais}", pontos.width(), pontos.height());
    let mascara = transparente.then(|| comprimido(&cabeca("DeviceGray", ""), &pontos.pixels().map(|p| p.0[3]).collect::<Vec<_>>())).transpose()?;
    let mais = if transparente { format!(" /SMask {id_da_mascara} 0 R") } else { String::new() };
    let cores: Vec<u8> = pontos.pixels().flat_map(|p| [p.0[0], p.0[1], p.0[2]]).collect();
    Ok((mascara, comprimido(&cabeca("DeviceRGB", &mais), &cores)?))
}

fn comprimir(dados: &[u8]) -> Result<Vec<u8>, String> {
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    std::io::Write::write_all(&mut z, dados).and_then(|()| z.finish()).map_err(|e| e.to_string())
}

/// O conteúdo de uma faixa da página (`altura_pt`: para virar o eixo Y).
fn conteudo(q: &Faixa<'_>, altura_pt: f64, papel: bool) -> Vec<u8> {
    let mut o: Vec<u8> = Vec::new();
    let y = |v: f64| altura_pt - v;
    for p in q.preenchimentos {
        let cor = if ponta_de_seta(&p.lacos) { cor_do_traco(p.cor, papel) } else { cor_do_preenchimento(p.cor, &p.lacos, papel) };
        encher(&p.lacos, cor, altura_pt, &mut o);
    }
    o.extend(b"1 J 1 j\n");
    let mut atual: Option<(u32, i64)> = None;
    let mut aberto = false;
    for s in q.segmentos {
        let chave = (s.cor, (s.espessura * 100.0).round() as i64);
        if atual != Some(chave) {
            if aberto {
                o.extend(b"S\n");
            }
            let (r, g, b) = cor_do_traco(s.cor, papel);
            o.extend(format!("{} {} {} RG {} w\n", n(r), n(g), n(b), n(largura_do_traco(s.espessura))).bytes());
            atual = Some(chave);
        }
        o.extend(format!("{} {} m {} {} l\n", n(s.x1), n(y(s.y1)), n(s.x2), n(y(s.y2))).bytes());
        aberto = true;
    }
    if aberto {
        o.extend(b"S\n");
    }
    for t in q.textos {
        escrever_texto(t, altura_pt, papel, &mut o);
    }
    o
}

fn escrever_texto(t: &Texto, altura_pt: f64, papel: bool, o: &mut Vec<u8>) {
    let partes = trechos(&t.conteudo);
    let corpo = t.altura / ALTURA_DA_MAIUSCULA;
    let largura = partes.iter().map(largura_do_trecho).sum::<f64>() * corpo * t.largura;
    let angulo = -t.giro; // o quadro guarda o giro no sentido do canvas (Y para baixo)
    let (seno, cosseno) = angulo.sin_cos();
    let deslocamento_h = match t.h {
        1 => -largura / 2.0,
        2 => -largura,
        _ => 0.0,
    };
    let deslocamento_v = match t.v {
        1 => t.altura * 0.2,
        2 => -t.altura / 2.0,
        3 => -t.altura,
        _ => 0.0,
    };
    let (x, y) = (t.x, altura_pt - t.y);
    let px = x + cosseno * deslocamento_h - seno * deslocamento_v;
    let py = y + seno * deslocamento_h + cosseno * deslocamento_v;
    let (r, g, b) = cor_do_traco(t.cor, papel);
    o.extend(format!("BT {} {} {} rg {} {} {} {} {} {} Tm\n", n(r), n(g), n(b), n(cosseno * t.largura), n(seno * t.largura), n(-seno), n(cosseno), n(px), n(py)).bytes());
    if partes.is_empty() {
        o.extend(format!("/F1 {} Tf () Tj\n", n(corpo)).bytes());
    }
    for p in &partes {
        o.extend(format!("/{} {} Tf (", if p.simbolo { "F2" } else { "F1" }, n(corpo)).bytes());
        escapar(&p.bytes, o);
        o.extend(b") Tj\n");
    }
    o.extend(b"ET\n");
}

/// Uma página: o quadro da `janela` cabendo no papel (em pé ou deitado, conforme a janela).
/// O conteúdo da página desenhado camada por camada, cada uma marcada como camada do PDF (`/OC /Ln BDC ... EMC`),
/// para o leitor poder ligar e desligar; camada desligada ou congelada fica de fora (sem "Plotar" entra, mas começa
/// desligada no leitor: ver `exportar`). A máscara cobre o que veio antes dela em qualquer camada: com máscaras, a página
/// sai faixa a faixa, e cada máscara na camada dona dela. Devolve também os índices das camadas que entraram, em ordem.
fn por_camadas(doc: &Documento, vista: &Vista, altura_pt: f64, papel: bool, onde: (&Espaco, Caixa)) -> Result<(Vec<u8>, Vec<usize>), String> {
    let mascaras = doc.blocos_com_mascara();
    let mut quadros = Vec::new();
    for (i, c) in doc.camadas().iter().enumerate() {
        if !c.visivel() || !doc.entidades().iter().any(|e| e.camada == i && e.espaco == *onde.0) {
            continue;
        }
        let q = ler_quadro(&quadro::montar_fino_da_camada(doc, vista, true, TOLERANCIA_DO_ARCO_NO_PAPEL_PX, i, onde, mascaras.as_deref()))?;
        quadros.push((i, q));
    }
    let mut o = Vec::new();
    let mut usadas = std::collections::BTreeSet::new();
    let mut na_camada = |i: usize, corpo: Vec<u8>| {
        o.extend(format!("/OC /L{i} BDC\n").bytes());
        o.extend(corpo);
        o.extend(b"EMC\n");
        usadas.insert(i);
    };
    // Os cortes são os mesmos no quadro de cada camada.
    let cortes = quadros.first().map_or(&[][..], |(_, q)| &q.cortes);
    for k in 0..=cortes.len() {
        // Como na tela: as imagens de todas as camadas ficam por baixo do resto da faixa.
        for (i, q) in &quadros {
            let imagens = q.faixa(k).imagens;
            if !imagens.is_empty() {
                na_camada(*i, escrever_imagens(imagens, altura_pt));
            }
        }
        for (i, q) in &quadros {
            let faixa = q.faixa(k);
            if !faixa.vazia() {
                na_camada(*i, conteudo(&faixa, altura_pt, papel));
            }
        }
        if let Some(c) = cortes.get(k) {
            let mut mascara = Vec::new();
            encher(&c.lacos, (1.0, 1.0, 1.0), altura_pt, &mut mascara);
            na_camada(c.camada, mascara);
        }
    }
    Ok((o, usadas.into_iter().collect()))
}

/// Uma página desenhada: largura, altura (pt), conteúdo e camadas usadas.
type Pagina = (f64, f64, Vec<u8>, Vec<usize>);

fn pagina(doc: &Documento, janela: Caixa, op: &Opcoes) -> Result<Pagina, String> {
    let (largura_u, altura_u) = (janela.1.x - janela.0.x, janela.1.y - janela.0.y);
    if largura_u <= 0.0 || altura_u <= 0.0 {
        return Err("folha sem tamanho".into());
    }
    if op.papel == Papel::AUTO {
        // O papel da folha inserida que tem essa janela (mm de papel reais); sem folha inserida, o tamanho real da janela.
        let perto = |a: f64, b: f64| (a - b).abs() <= 1e-6 * (1.0 + a.abs());
        let inserida = doc.folhas_inseridas().into_iter().find(|f| perto(f.min.x, janela.0.x) && perto(f.min.y, janela.0.y) && perto(f.max.x, janela.1.x) && perto(f.max.y, janela.1.y));
        let (w, h) = match inserida {
            Some(f) => (f.largura_mm * PT_POR_MM, f.altura_mm * PT_POR_MM),
            None => {
                let pt = doc.unidade().map_or(1.0, |u| u.em_milimetros()) * PT_POR_MM;
                let f = (14400.0 / pt / largura_u.max(altura_u)).min(1.0);
                (largura_u * f * pt, altura_u * f * pt)
            }
        };
        let vista = Vista { centro: Ponto::novo((janela.0.x + janela.1.x) / 2.0, (janela.0.y + janela.1.y) / 2.0), escala: (w / largura_u).min(h / altura_u), largura: w, altura: h, rotacao_x: 0.0, rotacao_z: 0.0 };
        let (c, usadas) = por_camadas(doc, &vista, h, op.modo_papel, (&Espaco::Modelo, quadro::area_de_corte(&vista)))?;
        return Ok((w, h, c, usadas));
    }
    let (menor, maior) = (op.papel.largura_mm.min(op.papel.altura_mm) * PT_POR_MM, op.papel.largura_mm.max(op.papel.altura_mm) * PT_POR_MM);
    let deitado = match op.orientacao {
        Orientacao::Automatica => largura_u >= altura_u,
        Orientacao::Horizontal => true,
        Orientacao::Vertical => false,
    };
    let (w, h) = if deitado { (maior, menor) } else { (menor, maior) };
    let escala = (w / largura_u).min(h / altura_u);
    let vista = Vista { centro: Ponto::novo((janela.0.x + janela.1.x) / 2.0, (janela.0.y + janela.1.y) / 2.0), escala, largura: w, altura: h, rotacao_x: 0.0, rotacao_z: 0.0 };
    let (c, usadas) = por_camadas(doc, &vista, h, op.modo_papel, (&Espaco::Modelo, quadro::area_de_corte(&vista)))?;
    Ok((w, h, c, usadas))
}

/// O PDF com uma página por janela de `paginas` (em unidades do desenho).
pub fn exportar(doc: &Documento, paginas: &[Caixa], op: &Opcoes) -> Result<Vec<u8>, String> {
    if paginas.is_empty() {
        return Err("não há o que exportar: o desenho está vazio".into());
    }
    let corpos = paginas.iter().map(|p| pagina(doc, *p, op)).collect::<Result<Vec<_>, _>>()?;
    montar_pdf(doc, &corpos)
}

/// Um layout no papel dele, em tamanho real: o Modelo por cada viewport, recortado na moldura, e o papel por cima. A
/// moldura da viewport é só da tela, não sai.
fn pagina_do_layout(doc: &Documento, l: &InfoLayout, modo_papel: bool) -> Result<Pagina, String> {
    let (w, h) = (l.largura_mm * PT_POR_MM, l.altura_mm * PT_POR_MM);
    let papel = Vista { centro: Ponto::novo(l.largura_mm / 2.0, l.altura_mm / 2.0), escala: PT_POR_MM, largura: w, altura: h, rotacao_x: 0.0, rotacao_z: 0.0 };
    let (mut o, mut usadas) = (Vec::new(), Vec::new());
    for v in &l.viewports {
        let (min, max) = v.caixa();
        let vista = doc.vista_da_viewport(v, &papel);
        let do_modelo = |p: Ponto| {
            let (x, y) = papel.para_tela(p);
            vista.para_mundo(x, y)
        };
        let (c, camadas) = por_camadas(doc, &vista, h, modo_papel, (&Espaco::Modelo, (do_modelo(min), do_modelo(max))))?;
        let [x, y, lado_x, lado_y] = [min.x, min.y, max.x - min.x, max.y - min.y].map(|mm| n(mm * PT_POR_MM));
        o.extend(format!("q {x} {y} {lado_x} {lado_y} re W n\n").bytes());
        o.extend(c);
        o.extend(b"Q\n");
        usadas.extend(camadas);
    }
    let (c, camadas) = por_camadas(doc, &papel, h, modo_papel, (&Espaco::Layout(l.nome.clone()), l.caixa()))?;
    o.extend(c);
    usadas.extend(camadas);
    usadas.sort_unstable();
    usadas.dedup();
    Ok((w, h, o, usadas))
}

/// O PDF com uma página por layout de `nomes`, na ordem dada, cada uma no papel e na escala dele.
pub fn exportar_layouts(doc: &Documento, nomes: &[String], modo_papel: bool) -> Result<Vec<u8>, String> {
    if nomes.is_empty() {
        return Err("nenhum layout escolhido".into());
    }
    let paginas = nomes.iter().map(|nome| pagina_do_layout(doc, doc.layout(nome).ok_or_else(|| format!("o layout `{nome}` não existe"))?, modo_papel)).collect::<Result<Vec<_>, _>>()?;
    montar_pdf(doc, &paginas)
}

/// O arquivo com as páginas já desenhadas.
fn montar_pdf(doc: &Documento, corpos: &[Pagina]) -> Result<Vec<u8>, String> {
    let mut pdf: Vec<u8> = Vec::new();
    let mut posicoes: Vec<usize> = Vec::new();
    pdf.extend(b"%PDF-1.5\n%\xE2\xE3\xCF\xD3\n");
    let mut objeto = |pdf: &mut Vec<u8>, id: usize, corpo: &[u8]| {
        if posicoes.len() < id {
            posicoes.resize(id, 0);
        }
        posicoes[id - 1] = pdf.len();
        pdf.extend(format!("{id} 0 obj\n").bytes());
        pdf.extend(corpo);
        pdf.extend(b"\nendobj\n");
    };
    // camadas do PDF (Optional Content): um objeto por camada usada em alguma página, depois das páginas
    let mut camadas: Vec<usize> = corpos.iter().flat_map(|c| c.3.iter().copied()).collect();
    camadas.sort_unstable();
    camadas.dedup();
    let id_da_camada = |i: usize| 5 + 2 * corpos.len() + camadas.binary_search(&i).unwrap_or(0);
    let lista = |filtro: &dyn Fn(usize) -> bool| camadas.iter().filter(|&&i| filtro(i)).map(|&i| format!("{} 0 R", id_da_camada(i))).collect::<Vec<_>>().join(" ");
    let refs = lista(&|_| true);
    // "Plotar" desligado = camada do PDF que começa desligada (não aparece nem imprime até ligar no leitor)
    let ligadas = lista(&|i| doc.camadas()[i].plotar);
    let desligadas = lista(&|i| !doc.camadas()[i].plotar);
    objeto(&mut pdf, 1, format!("<< /Type /Catalog /Pages 2 0 R /OCProperties << /OCGs [{refs}] /D << /Order [{refs}] /ON [{ligadas}] /OFF [{desligadas}] >> >> >>").as_bytes());
    let filhas: Vec<String> = (0..corpos.len()).map(|i| format!("{} 0 R", 5 + 2 * i)).collect();
    objeto(&mut pdf, 2, format!("<< /Type /Pages /Kids [{}] /Count {} >>", filhas.join(" "), corpos.len()).as_bytes());
    objeto(&mut pdf, 3, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>");
    objeto(&mut pdf, 4, b"<< /Type /Font /Subtype /Type1 /BaseFont /Symbol >>");
    let mut imagens = std::collections::BTreeSet::new();
    para_cada_visivel(doc, |_| true, &mut |g, _| {
        if let Geometria::Imagem { arquivo, .. } = g {
            imagens.insert(arquivo.clone());
        }
    });
    let primeira = 5 + 2 * corpos.len() + camadas.len();
    let figuras: String = imagens.iter().enumerate().map(|(i, a)| format!("/{} {} 0 R ", nome_da_imagem(a), primeira + 2 * i + 1)).collect();
    for (i, a) in imagens.iter().enumerate() {
        let (mascara, pontos) = objetos_da_imagem(a, primeira + 2 * i)?;
        objeto(&mut pdf, primeira + 2 * i, mascara.as_deref().unwrap_or(b"null"));
        objeto(&mut pdf, primeira + 2 * i + 1, &pontos);
    }
    for (i, (w, h, c, usadas)) in corpos.iter().enumerate() {
        let (pag, cont) = (5 + 2 * i, 6 + 2 * i);
        let props: String = usadas.iter().map(|&k| format!("/L{k} {} 0 R ", id_da_camada(k))).collect();
        objeto(&mut pdf, pag, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> /XObject << {figuras}>> /Properties << {props}>> >> /Contents {cont} 0 R >>", n(*w), n(*h)).as_bytes());
        let c = comprimir(c)?;
        let mut fluxo = format!("<< /Length {} /Filter /FlateDecode >>\nstream\n", c.len()).into_bytes();
        fluxo.extend(c);
        fluxo.extend(b"\nendstream");
        objeto(&mut pdf, cont, &fluxo);
    }
    for &i in &camadas {
        // nome em UTF-16BE com BOM: acento e cedilha aparecem certos no painel de camadas do leitor
        let nome: String = doc.camadas()[i].nome.encode_utf16().map(|u| format!("{u:04X}")).collect();
        objeto(&mut pdf, id_da_camada(i), format!("<< /Type /OCG /Name <FEFF{nome}> >>").as_bytes());
    }
    let inicio_xref = pdf.len();
    pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", posicoes.len() + 1).bytes());
    for p in &posicoes {
        pdf.extend(format!("{p:010} 00000 n \n").bytes());
    }
    pdf.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{inicio_xref}\n%%EOF\n", posicoes.len() + 1).bytes());
    Ok(pdf)
}

/// O PDF com uma página por folha do desenho (ver [`folhas`]).
pub fn exportar_folhas(doc: &Documento, op: &Opcoes) -> Result<Vec<u8>, String> {
    exportar(doc, &folhas(doc), op)
}

/// O PDF só com as folhas de `indices` (posições na lista de [`folhas`], na ordem dada); `None` = todas.
pub fn exportar_folhas_escolhidas(doc: &Documento, indices: Option<&[usize]>, op: &Opcoes) -> Result<Vec<u8>, String> {
    let todas = folhas(doc);
    let Some(indices) = indices else { return exportar(doc, &todas, op) };
    let escolhidas: Vec<Caixa> = indices.iter().map(|&i| todas.get(i).copied().ok_or_else(|| format!("a folha {} não existe", i + 1))).collect::<Result<_, _>>()?;
    if escolhidas.is_empty() {
        return Err("nenhuma folha escolhida".into());
    }
    exportar(doc, &escolhidas, op)
}

/// As folhas em texto para a interface: largura e altura em unidades do desenho.
pub fn descrever_folhas(doc: &Documento) -> Vec<(f64, f64)> {
    folhas(doc).iter().map(|(a, b)| (b.x - a.x, b.y - a.y)).collect()
}

/// Traços a mais que isto numa miniatura são pulados (1 a cada tantos): o desenho fica reconhecível e o SVG leve.
const MAX_TRACOS_NA_MINIATURA: usize = 20_000;

/// Uma miniatura em SVG (`largura` × `altura` px, fundo escuro como a tela) da primeira folha do desenho, ou do desenho todo
/// se não há folha. Só traços e preenchimentos; texto não entra (ilegível nesse tamanho). `None` se o desenho está vazio.
pub fn miniatura_svg(doc: &Documento, largura: f64, altura: f64) -> Option<String> {
    let janela = *folhas(doc).first()?;
    let (largura_u, altura_u) = (janela.1.x - janela.0.x, janela.1.y - janela.0.y);
    if largura_u <= 0.0 || altura_u <= 0.0 {
        return None;
    }
    let margem = 0.94;
    let escala = (largura / largura_u).min(altura / altura_u) * margem;
    let vista = Vista { centro: Ponto::novo((janela.0.x + janela.1.x) / 2.0, (janela.0.y + janela.1.y) / 2.0), escala, largura, altura, rotacao_x: 0.0, rotacao_z: 0.0 };
    let q = ler_quadro(&quadro::montar_fino(doc, &vista, false, 0.3)).ok()?;
    let cor = |c: u32| format!("#{:06X}", c & 0xFF_FFFF);
    const FUNDO: &str = "#1F252C";
    let mut svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {largura} {altura}\" preserveAspectRatio=\"xMidYMid meet\"><rect width=\"100%\" height=\"100%\" fill=\"{FUNDO}\"/>");
    let caminho = |lacos: &[Vec<(f64, f64)>]| {
        let mut d = String::new();
        for laco in lacos.iter().filter(|l| l.len() >= 3) {
            for (i, (x, y)) in laco.iter().enumerate() {
                d.push_str(&format!("{}{:.1} {:.1}", if i == 0 { "M" } else { "L" }, x, y));
            }
            d.push('Z');
        }
        d
    };
    let passo = q.segmentos.len().div_ceil(MAX_TRACOS_NA_MINIATURA).max(1);
    for k in 0..=q.cortes.len() {
        let faixa = q.faixa(k);
        for p in faixa.preenchimentos {
            svg.push_str(&format!("<path d=\"{}\" fill=\"{}\" fill-opacity=\"0.5\" fill-rule=\"evenodd\"/>", caminho(&p.lacos), cor(p.cor)));
        }
        let mut por_cor: std::collections::BTreeMap<u32, String> = std::collections::BTreeMap::new();
        for s in faixa.segmentos.iter().step_by(passo) {
            por_cor.entry(s.cor).or_default().push_str(&format!("M{:.1} {:.1}L{:.1} {:.1}", s.x1, s.y1, s.x2, s.y2));
        }
        for (c, d) in por_cor {
            svg.push_str(&format!("<path d=\"{d}\" stroke=\"{}\" stroke-width=\"0.8\" fill=\"none\" stroke-linecap=\"round\"/>", cor(c)));
        }
        if let Some(c) = q.cortes.get(k) {
            svg.push_str(&format!("<path d=\"{}\" fill=\"{FUNDO}\" fill-rule=\"evenodd\"/>", caminho(&c.lacos)));
        }
    }
    svg.push_str("</svg>");
    Some(svg)
}
