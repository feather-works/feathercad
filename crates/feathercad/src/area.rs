//! A área de desenho: pinta o quadro do motor (grade, preenchimentos, traços, textos) e, por cima, o cursor, as guias, a
//! prévia e a janela de seleção. **Só desenha o que o motor mandou**: o mouse vai cru ao app, que pergunta ao motor.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use pelicano::{
    Border, Captured, Color, CursorIcon, Event, FillRule, Font, LineCap, LineJoin, Modifiers, MouseButton, Path, PathBuilder, Point, Program, Rect, Renderer,
    Segment, Size, Stroke, Theme, Transform,
};

use crate::motor::{Cursor, Pega, Segmento};
use crate::quadro::{Imagem, Preenchimento, Quadro, Texto};

const TAMANHO_DA_MIRA: f32 = 10.0;
/// Metade do lado da pega; a de sob o mouse e a ativa são um pouco maiores (não é só a cor que as distingue).
const MEIA_PEGA: f32 = 4.0;

/// As imagens já carregadas, pelo caminho (`None` = não carregou).
pub type Imagens = HashMap<String, Option<pelicano::Image>>;

/// As cores da área no tema (as do antigo `base.ts`).
#[derive(Clone, Copy)]
pub struct Cores {
    pub fundo: Color,
    pub grade: Color,
    pub grade_principal: Color,
    pub ponto: Color,
    pub cursor: Color,
    pub previa: Color,
    pub guia: Color,
    pub osnap: Color,
    pub janela_dentro: Color,
    pub janela_toca: Color,
    pub caixa: Color,
    pub pega: Color,
    pub pega_sob: Color,
    pub pega_ativa: Color,
    pub pega_borda: Color,
}

impl Cores {
    /// No layout: a mesa cinza em volta da folha branca, e o cursor e as marcas escuros, como no tema claro.
    pub fn do_papel() -> Cores {
        Cores { fundo: Color::hex("#8d949c").unwrap_or(Color::BLACK), ..Self::do_tema(true) }
    }

    pub fn do_tema(claro: bool) -> Cores {
        let h = |s: &str| Color::hex(s).unwrap_or(Color::BLACK);
        if claro {
            Cores {
                fundo: Color::WHITE,
                grade: Color::rgba(0.0, 0.0, 0.0, 0.07),
                grade_principal: Color::rgba(0.0, 0.0, 0.0, 0.17),
                ponto: Color::rgba(0.0, 0.0, 0.0, 0.38),
                cursor: Color::BLACK,
                previa: h("#1a6fd1"),
                guia: h("#1f9d3a"),
                osnap: h("#c98a00"),
                janela_dentro: h("#1a6fd1"),
                janela_toca: h("#1f9d3a"),
                caixa: Color::WHITE,
                pega: h("#1a6fd1"),
                pega_sob: h("#f08a24"),
                pega_ativa: h("#d11f2d"),
                pega_borda: h("#0b2545"),
            }
        } else {
            Cores {
                fundo: h("#212830"),
                grade: Color::rgba(1.0, 1.0, 1.0, 0.055),
                grade_principal: Color::rgba(1.0, 1.0, 1.0, 0.13),
                ponto: Color::rgba(1.0, 1.0, 1.0, 0.28),
                cursor: Color::WHITE,
                previa: h("#9bd1ff"),
                guia: h("#66d17a"),
                osnap: h("#ffd84a"),
                janela_dentro: h("#4d9cf0"),
                janela_toca: h("#5fd07e"),
                caixa: h("#0d1520"),
                pega: h("#2b7de9"),
                pega_sob: h("#ffb454"),
                pega_ativa: h("#ff4d4d"),
                pega_borda: h("#e6f1ff"),
            }
        }
    }
}

/// Ponta e junção redondas: o pelicano só manda à GPU o traço assim (de cor opaca); o resto ele rasteriza na CPU a cada
/// repintura — o desenho inteiro a cada movimento do mouse. Numa linha de 1 px não se vê a diferença.
fn traco_na_gpu(largura: f32) -> Stroke {
    Stroke::new(largura).cap(LineCap::Round).join(LineJoin::Round)
}

/// `c` já misturada com o `fundo` (opaco): a mesma cor na tela, mas opaca — e o traço opaco vai à GPU.
fn sobre(c: Color, fundo: Color) -> Color {
    let m = |a: f32, b: f32| a * c.a + b * (1.0 - c.a);
    Color::rgb(m(c.r, fundo.r), m(c.g, fundo.g), m(c.b, fundo.b))
}

fn cor(c: u32) -> Color {
    Color::rgb8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

/// O quadro pronto para pintar: os caminhos montados uma vez quando ele chega (não a cada repintura).
#[derive(Default)]
pub struct Cena {
    pub versao: Option<u64>,
    grade: Vec<(bool, Path)>,
    pontos: Option<Path>,
    /// Uma só, a menos que haja máscaras: cada uma começa outra.
    faixas: Vec<Faixa>,
    pub imagens: Vec<Imagem>,
}

/// O que se pinta entre uma máscara e a seguinte: imagens, áreas cheias, traços e textos, nessa ordem.
struct Faixa {
    /// A máscara que cobre as faixas anteriores.
    mascara: Option<Path>,
    /// Quais das `Cena::imagens`.
    imagens: std::ops::Range<usize>,
    preenchimentos: Vec<(Color, Path)>,
    tracos: Vec<(Color, f32, Path)>,
    textos: Vec<Texto>,
    /// Os contornos dos textos, montados na primeira pintura (precisam do `Renderer`).
    textos_prontos: RefCell<Option<Vec<(Color, Path)>>>,
}

/// Um caminho por cor e espessura (como o `stroke` por cor do canvas): poucos caminhos, muitos segmentos.
fn juntar_tracos(segmentos: &[([f32; 4], u32, f32)]) -> Vec<(Color, f32, Path)> {
    let mut tracos: Vec<(Color, f32, PathBuilder)> = Vec::new();
    for ([x1, y1, x2, y2], c, e) in segmentos {
        let (c, e) = (cor(*c), e.max(1.0));
        let i = match tracos.iter().position(|(k, w, _)| *k == c && *w == e) {
            Some(i) => i,
            None => {
                tracos.push((c, e, PathBuilder::new()));
                tracos.len() - 1
            }
        };
        tracos[i].2.move_to(Point::new(*x1, *y1)).line_to(Point::new(*x2, *y2));
    }
    tracos.into_iter().filter_map(|(c, e, b)| Some((c, e, b.build()?))).collect()
}

fn caminho_dos_lacos(lacos: &[Vec<(f32, f32)>]) -> Option<Path> {
    let mut b = PathBuilder::new();
    for laco in lacos {
        let mut pts = laco.iter();
        let Some(&(x, y)) = pts.next() else { continue };
        b.move_to(Point::new(x, y));
        for &(x, y) in pts {
            b.line_to(Point::new(x, y));
        }
        b.close();
    }
    b.build()
}

impl Cena {
    /// `modo` = o fundo pedido (`nada`, `pontos`, `grade`); `tamanho` = o da área.
    pub fn nova(q: Quadro, modo: &str, tamanho: Size, vista: &feathercad_core::vista::Vista) -> Cena {
        let (grade, pontos) = if vista.rotacao_x.abs() > 1e-4 || vista.rotacao_z.abs() > 1e-4 { (grade_3d(modo, tamanho, vista), None) } else { fundo(&q, modo, tamanho) };
        let textos_total = q.textos.len();
        let (mut mascara, mut antes, mut textos) = (None, [0; 3], q.textos.into_iter());
        let mut faixa = |ate: [usize; 4], proxima: Option<Path>| {
            let [s, t, p, i] = ate;
            let [s0, p0, i0] = std::mem::replace(&mut antes, [s, p, i]);
            let ja_foram = textos_total - textos.len();
            Faixa {
                mascara: std::mem::replace(&mut mascara, proxima),
                imagens: i0..i,
                preenchimentos: q.preenchimentos[p0..p].iter().filter_map(|p: &Preenchimento| Some((cor(p.cor), caminho_dos_lacos(&p.lacos)?))).collect(),
                tracos: juntar_tracos(&q.segmentos[s0..s]),
                textos: textos.by_ref().take(t - ja_foram).collect(),
                textos_prontos: RefCell::new(None),
            }
        };
        let mut faixas: Vec<Faixa> = q.cortes.iter().map(|c| faixa([c.segmentos, c.textos, c.preenchimentos, c.imagens], caminho_dos_lacos(&c.lacos))).collect();
        faixas.push(faixa([q.segmentos.len(), textos_total, q.preenchimentos.len(), q.imagens.len()], None));
        Cena { versao: Some(q.versao), grade, pontos, faixas, imagens: q.imagens }
    }

    #[cfg(test)]
    pub fn caixa_dos_tracos(&self) -> Option<Rect> {
        self.faixas.iter().flat_map(|f| &f.tracos).next().map(|(_, _, p)| p.bounds())
    }

    /// `area` = o pedaço à vista, nas coordenadas da cena. O texto fora dele não é pintado (o arrasto traz a seleção
    /// inteira, e cada texto é um caminho à parte). As máscaras saem na cor do `fundo`.
    pub fn pintar(&self, r: &mut Renderer, area: Rect, fundo: Color, imagens: &Imagens) {
        for f in &self.faixas {
            if let Some(m) = f.mascara.as_ref().filter(|m| toca(area, m.bounds())) {
                r.fill_path(m, fundo, FillRule::EvenOdd);
            }
            pintar_imagens(r, &self.imagens[f.imagens.clone()], imagens);
            f.pintar(r, area);
        }
    }
}

fn pintar_imagens(r: &mut Renderer, quais: &[Imagem], imagens: &Imagens) {
    for im in quais {
        let Some(Some(img)) = imagens.get(&im.caminho) else { continue };
        let t = img.size();
        // O retângulo da imagem esticado no paralelogramo do motor: (x, y) + u·s + v·t.
        r.push_transform(Transform::from_row(im.u.0 / t.width, im.u.1 / t.width, im.v.0 / t.height, im.v.1 / t.height, im.x, im.y));
        r.draw_image(img, Rect { x: 0.0, y: 0.0, width: t.width, height: t.height }, [0.0; 4]);
        r.pop_transform();
    }
}

impl Faixa {
    fn pintar(&self, r: &mut Renderer, area: Rect) {
        for (c, p) in &self.preenchimentos {
            r.fill_path(p, *c, FillRule::EvenOdd);
        }
        for (c, e, p) in &self.tracos {
            r.stroke_path(p, &traco_na_gpu(*e), *c);
        }
        let mut prontos = self.textos_prontos.borrow_mut();
        let textos = prontos.get_or_insert_with(|| juntar_por_celula(self.textos.iter().filter_map(|t| contorno_do_texto(r, t))));
        for (c, p) in textos.iter().filter(|(_, p)| toca(area, p.bounds())) {
            r.fill_path(p, *c, FillRule::NonZero);
        }
    }
}

pub fn toca(a: Rect, b: Rect) -> bool {
    b.x <= a.x + a.width && b.x + b.width >= a.x && b.y <= a.y + a.height && b.y + b.height >= a.y
}

/// A grade no plano Z = 0 com a vista girada (o ramo 3D do antigo `pintura.ts`): linhas a cada potência de 10 que caiba,
/// principais a cada 5. Vista rasante (de frente/lado): só o horizonte e as verticais.
fn grade_3d(modo: &str, t: Size, v: &feathercad_core::vista::Vista) -> Vec<(bool, Path)> {
    if modo == "nada" {
        return Vec::new();
    }
    let (w, h, es) = (f64::from(t.width), f64::from(t.height), v.escala.max(1e-9));
    let (rx, rz) = (v.rotacao_x.to_radians(), v.rotacao_z.to_radians());
    let (cz, sz, cx, sx) = (rz.cos(), rz.sin(), rx.cos(), rx.sin());
    let cxp = v.centro.x * cz + v.centro.y * sz;
    let cyp = (-v.centro.x * sz + v.centro.y * cz) * cx + v.centro.z * sx;
    let tela = |px: f64, py: f64| {
        let (x1, y1) = (px * cz + py * sz, -px * sz + py * cz);
        Point::new(((x1 - cxp) * es + w / 2.0) as f32, (h / 2.0 - (y1 * cx - cyp) * es) as f32)
    };
    if cx.abs() < 0.08 {
        let horizonte = tela(v.centro.x, v.centro.y).y;
        let passo = 10f64.max(10f64.powf(((w / es) / 20.0).max(1.0).log10().floor()));
        let n = (w / (passo * es)).ceil() as i64 + 2;
        let mut b = PathBuilder::new();
        for k in -n..=n {
            let x = (w / 2.0 + k as f64 * passo * es) as f32;
            b.move_to(Point::new(x, 0.0)).line_to(Point::new(x, t.height));
        }
        return [(false, b.build()), (true, Path::new(|b| { b.move_to(Point::new(0.0, horizonte)).line_to(Point::new(t.width, horizonte)); }))].into_iter().filter_map(|(p, c)| Some((p, c?))).collect();
    }
    let mundo = |sxp: f64, syp: f64| {
        let xv = cxp + (sxp - w / 2.0) / es;
        let y1 = (cyp + (h / 2.0 - syp) / es) / cx;
        (xv * cz - y1 * sz, xv * sz + y1 * cz)
    };
    let cantos = [mundo(0.0, 0.0), mundo(w, 0.0), mundo(w, h), mundo(0.0, h)];
    let (x0, x1) = cantos.iter().fold((f64::MAX, f64::MIN), |(a, b), c| (a.min(c.0), b.max(c.0)));
    let (y0, y1) = cantos.iter().fold((f64::MAX, f64::MIN), |(a, b), c| (a.min(c.1), b.max(c.1)));
    let passo = 10f64.max(10f64.powf(((x1 - x0).max(y1 - y0).max(10.0) / 20.0).log10().floor()));
    let (i0, j0) = ((x0 / passo).floor() as i64 - 2, (y0 / passo).floor() as i64 - 2);
    let (ni, nj) = (((x1 / passo).ceil() as i64 + 2 - i0).min(150), ((y1 / passo).ceil() as i64 + 2 - j0).min(150));
    [false, true]
        .into_iter()
        .filter_map(|principal| {
            let mut b = PathBuilder::new();
            for i in (i0..=i0 + ni).filter(|i| (i.abs() % 5 == 0) == principal) {
                let x = i as f64 * passo;
                b.move_to(tela(x, j0 as f64 * passo)).line_to(tela(x, (j0 + nj) as f64 * passo));
            }
            for j in (j0..=j0 + nj).filter(|j| (j.abs() % 5 == 0) == principal) {
                let y = j as f64 * passo;
                b.move_to(tela(i0 as f64 * passo, y)).line_to(tela((i0 + ni) as f64 * passo, y));
            }
            Some((principal, b.build()?))
        })
        .collect()
}

/// O fundo nas posições que o motor mandou: linhas (normais e principais) ou pontos.
fn fundo(q: &Quadro, modo: &str, t: Size) -> (Vec<(bool, Path)>, Option<Path>) {
    match modo {
        "grade" => {
            let linhas = [false, true].into_iter().filter_map(|principal| {
                let mut b = PathBuilder::new();
                for &(x, _) in q.fundo_x.iter().filter(|(_, p)| *p == principal) {
                    let x = x.round() + 0.5;
                    b.move_to(Point::new(x, 0.0)).line_to(Point::new(x, t.height));
                }
                for &(y, _) in q.fundo_y.iter().filter(|(_, p)| *p == principal) {
                    let y = y.round() + 0.5;
                    b.move_to(Point::new(0.0, y)).line_to(Point::new(t.width, y));
                }
                Some((principal, b.build()?))
            });
            (linhas.collect(), None)
        }
        "pontos" => {
            let mut b = PathBuilder::new();
            for &(x, _) in &q.fundo_x {
                for &(y, _) in &q.fundo_y {
                    b.rect(Rect { x: x.round(), y: y.round(), width: 1.5, height: 1.5 });
                }
            }
            (Vec::new(), b.build())
        }
        _ => (Vec::new(), None),
    }
}

/// Quanto do corpo da fonte é a maiúscula: o CAD mede o texto por ela, e a fonte, pelo corpo.
fn parte_da_maiuscula(r: &mut Renderer) -> f32 {
    static PARTE: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *PARTE.get_or_init(|| r.text_path("H", 100.0, Font::DEFAULT, Point::new(0.0, 0.0), None).map_or(0.72, |p| p.bounds().height / 100.0))
}

/// O corpo em que as letras ficam guardadas; cada texto só as escala.
const CORPO_GUARDADO: f32 = 100.0;

/// O contorno e a largura do conteúdo no `CORPO_GUARDADO`: o zoom muda o tamanho e o lugar, não as letras.
fn letras_prontas(r: &mut Renderer, conteudo: &str) -> Option<(Rc<Path>, f32)> {
    /// shortcut: cheio, esvazia tudo; trocar por descarte do mais antigo se um desenho passar disto na tela.
    const MAXIMO: usize = 8192;
    thread_local!(static LETRAS: RefCell<HashMap<String, (Rc<Path>, f32)>> = RefCell::default());
    if let Some(pronto) = LETRAS.with_borrow(|l| l.get(conteudo).cloned()) {
        return Some(pronto);
    }
    let p = r.text_path(conteudo, CORPO_GUARDADO, Font::DEFAULT, Point::new(0.0, 0.0), None)?;
    let pronto = (Rc::new(p), r.measure(conteudo, CORPO_GUARDADO, Font::DEFAULT, None).width);
    LETRAS.with_borrow_mut(|l| {
        if l.len() >= MAXIMO {
            l.clear();
        }
        l.insert(conteudo.to_owned(), pronto.clone());
    });
    Some(pronto)
}

/// O contorno de um texto na posição, giro e alinhamento do motor (o `at` do pelicano é o topo da linha).
fn contorno_do_texto(r: &mut Renderer, t: &Texto) -> Option<(Color, Path)> {
    if t.altura < 1.0 || t.conteudo.trim().is_empty() {
        return None; // menor que um pixel não se lê; não vale o custo do contorno
    }
    let corpo = t.altura / parte_da_maiuscula(r);
    let (letras, largura) = letras_prontas(r, &t.conteudo)?;
    let escala = corpo / CORPO_GUARDADO;
    // Medido antes de estreitar a letra, que vem na transformação.
    let largura = largura * escala;
    let dx = match t.h {
        1 => -largura / 2.0,
        2 => -largura,
        _ => 0.0,
    };
    // Do topo da linha, que é onde o pelicano começa, para a linha de base e dela para a âncora (as mesmas do PDF).
    let dy = -0.93 * corpo
        + match t.base {
            1 => -0.2,
            2 => 0.5,
            3 => 1.0,
            _ => 0.0,
        } * t.altura;
    let giro = Transform::from_row(escala, 0.0, 0.0, escala, dx, dy).then(Transform::from_row(t.largura, 0.0, 0.0, 1.0, 0.0, 0.0)).then(Transform::rotate(t.giro.to_degrees())).then(Transform::translate(t.x, t.y));
    Some((cor(t.cor), letras.transform(giro)?))
}

/// Junta os contornos pequenos e vizinhos da mesma cor numa forma só. Cada forma vira uma textura na GPU, e o pelicano
/// guarda umas mil: com milhares de textos na tela, todas eram refeitas a cada repintura (até ao mover o mouse).
/// shortcut: entre textos pequenos de cores diferentes um sobre o outro, a cor que apareceu primeiro na célula fica
/// embaixo; guardar a ordem exata quando alguém notar.
fn juntar_por_celula(contornos: impl Iterator<Item = (Color, Path)>) -> Vec<(Color, Path)> {
    const CELULA: f32 = 256.0;
    /// O pelicano não pinta na GPU forma de mais de 4 milhões de pixels: o grupo fica bem abaixo disso, e o texto
    /// comprido vai sozinho, como antes.
    const MAIOR: f32 = 384.0;
    let mut grupos: Vec<(Color, PathBuilder)> = Vec::new();
    let mut onde: HashMap<(i32, i32, [u32; 3]), usize> = HashMap::new();
    let mut prontos = Vec::new();
    let fechar = |(c, g): (Color, PathBuilder)| Some((c, g.build()?));
    for (c, p) in contornos {
        let b = p.bounds();
        if b.width.max(b.height) > MAIOR {
            prontos.extend(grupos.drain(..).filter_map(fechar));
            onde.clear(); // os textos seguintes continuam por cima deste
            prontos.push((c, p));
            continue;
        }
        let celula = |v: f32| (v / CELULA).floor() as i32;
        let chave = (celula(b.x + b.width / 2.0), celula(b.y + b.height / 2.0), [c.r, c.g, c.b].map(f32::to_bits));
        let i = *onde.entry(chave).or_insert_with(|| {
            grupos.push((c, PathBuilder::new()));
            grupos.len() - 1
        });
        let g = &mut grupos[i].1;
        for s in p.segments() {
            match s {
                Segment::MoveTo(p) => g.move_to(p),
                Segment::LineTo(p) => g.line_to(p),
                Segment::QuadTo(c, p) => g.quadratic_to(c, p),
                Segment::CubicTo(c1, c2, p) => g.bezier_to(c1, c2, p),
                Segment::Close => g.close(),
            };
        }
    }
    prontos.extend(grupos.into_iter().filter_map(fechar));
    prontos
}

/// O que a área avisa ao app (posições já relativas à área).
#[derive(Debug, Clone)]
pub enum EventoArea {
    Mover(Point),
    /// Botão, posição na área, posição na janela (para o menu) e Shift.
    Apertar(MouseButton, Point, Point, bool),
    Soltar(MouseButton, Point),
    Roda(f32, Point),
    Saiu,
    Tamanho(Size),
}

#[derive(Default)]
pub struct EstadoArea {
    mods: Modifiers,
    ultimo: Point,
    /// Algum botão desceu aqui dentro: o soltar vale mesmo fora da área.
    apertado: bool,
}

pub struct Area<'a> {
    pub cena: &'a Cena,
    /// As imagens já carregadas, pelo caminho (`None` = não carregou).
    pub imagens: &'a Imagens,
    /// Os objetos presos ao cursor e quanto andaram desde que a cena deles foi montada.
    pub arrastados: Option<(&'a Cena, Point)>,
    /// A folha e as viewports, se um layout está na tela.
    pub papel: Option<&'a crate::papel::NaTela>,
    pub cursor: Option<&'a Cursor>,
    pub pegas: &'a [Pega],
    pub cores: Cores,
    /// O tamanho com que o app pediu o quadro: diferente do da área = avisar.
    pub tamanho: Size,
    pub textos: [String; 2],
}

impl<M> Program<M> for Area<'_>
where
    M: From<EventoArea>,
{
    type State = EstadoArea;

    fn draw(&self, _: &EstadoArea, r: &mut Renderer, b: Rect, _: &Theme, _: Option<Point>) {
        r.fill_quad(b, Some(&pelicano::Background::Color(self.cores.fundo)), Border::default(), None);
        r.push_transform(Transform::translate(b.x, b.y));
        for (principal, p) in &self.cena.grade {
            let c = if *principal { self.cores.grade_principal } else { self.cores.grade };
            r.stroke_path(p, &traco_na_gpu(1.0), sobre(c, self.cores.fundo));
        }
        if let Some(p) = &self.cena.pontos {
            r.fill_path(p, self.cores.ponto, FillRule::NonZero);
        }
        if let Some(p) = self.papel {
            p.pintar(r, b, self.imagens);
        }
        // No layout, o que as máscaras imitam é a folha, não a mesa em volta dela.
        let fundo = if self.papel.is_some() { Color::WHITE } else { self.cores.fundo };
        self.cena.pintar(r, Rect { x: 0.0, y: 0.0, ..b }, fundo, self.imagens);
        if let Some((cena, desvio)) = self.arrastados {
            r.push_transform(Transform::translate(desvio.x, desvio.y));
            // Sem imagens: a arrastada mostra só o contorno.
            cena.pintar(r, Rect { x: -desvio.x, y: -desvio.y, ..b }, fundo, &Imagens::new());
            r.pop_transform();
        }
        self.pintar_pegas(r);
        if let Some(c) = self.cursor {
            self.pintar_cursor(r, c);
        }
        r.pop_transform();
        if let Some(c) = self.cursor {
            self.caixas(r, b, c);
        }
    }

    fn update(&self, st: &mut EstadoArea, ev: &Event, b: Rect, cursor: Option<Point>, publicar: &mut dyn FnMut(M)) -> Captured {
        if (b.width - self.tamanho.width).abs() > 0.5 || (b.height - self.tamanho.height).abs() > 0.5 {
            publicar(EventoArea::Tamanho(b.size()).into());
        }
        let local = |p: Point| Point::new(p.x - b.x, p.y - b.y);
        let dentro = cursor.is_some_and(|p| b.contains(p));
        match ev {
            Event::ModifiersChanged(m) => st.mods = *m,
            Event::CursorMoved(p) if b.contains(*p) || st.apertado => {
                st.ultimo = local(*p);
                publicar(EventoArea::Mover(st.ultimo).into());
            }
            Event::CursorMoved(_) | Event::CursorLeft => publicar(EventoArea::Saiu.into()),
            Event::MousePressed(botao) if dentro => {
                st.apertado = true;
                publicar(EventoArea::Apertar(*botao, st.ultimo, Point::new(st.ultimo.x + b.x, st.ultimo.y + b.y), st.mods.shift_key()).into());
                return Captured::Yes;
            }
            Event::MouseReleased(botao) if st.apertado => {
                st.apertado = false;
                publicar(EventoArea::Soltar(*botao, st.ultimo).into());
            }
            Event::Wheel { dy, .. } if dentro => {
                publicar(EventoArea::Roda(*dy, st.ultimo).into());
                return Captured::Yes;
            }
            _ => {}
        }
        Captured::No
    }

    fn mouse_interaction(&self, _: &EstadoArea, _: Rect, _: Option<Point>) -> CursorIcon {
        CursorIcon::Crosshair
    }
}

impl Area<'_> {
    fn linha(r: &mut Renderer, s: &Segmento, c: Color, tracejada: bool) {
        let traco = if tracejada { Stroke::new(1.0).dash(vec![5.0, 4.0]) } else { Stroke::new(1.0) };
        r.stroke_path(&Path::line(Point::new(s.x1, s.y1), Point::new(s.x2, s.y2)), &traco, c);
    }

    fn pintar_pegas(&self, r: &mut Renderer) {
        let k = &self.cores;
        let sob = self.cursor.and_then(|c| c.pega);
        let quadrado = |r: &mut Renderer, x: f32, y: f32, meia: f32, cor: Color| {
            // Caminho, não `fill_quad`: ele não segue o deslocamento da área.
            let b = Rect { x: x.round() - meia + 0.5, y: y.round() - meia + 0.5, width: 2.0 * meia, height: 2.0 * meia };
            if let Some(p) = Path::rect(b) {
                r.fill_path(&p, cor, FillRule::NonZero);
                r.stroke_path(&p, &Stroke::new(1.0), k.pega_borda);
            }
        };
        for p in self.pegas.iter().filter(|p| !p.ativa) {
            quadrado(r, p.x, p.y, MEIA_PEGA, k.pega);
        }
        for p in self.pegas.iter().filter(|p| p.ativa) {
            quadrado(r, p.x, p.y, MEIA_PEGA + 1.0, k.pega_ativa);
        }
        if let Some((x, y)) = sob {
            quadrado(r, x, y, MEIA_PEGA + 1.0, k.pega_sob);
        }
    }

    fn pintar_cursor(&self, r: &mut Renderer, c: &Cursor) {
        let k = &self.cores;
        match c.janela.as_deref() {
            Some(tipo) if !c.previa.is_empty() => {
                let xs = c.previa.iter().flat_map(|s| [s.x1, s.x2]);
                let ys = c.previa.iter().flat_map(|s| [s.y1, s.y2]);
                let (x0, x1) = xs.fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)));
                let (y0, y1) = ys.fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)));
                let cor = if tipo == "dentro" { k.janela_dentro } else { k.janela_toca };
                if let Some(p) = Path::rect(Rect { x: x0 + 0.5, y: y0 + 0.5, width: x1 - x0, height: y1 - y0 }) {
                    r.fill_path(&p, cor.alpha(0.16), FillRule::NonZero);
                    let traco = if tipo == "toca" { Stroke::new(1.0).dash(vec![6.0, 4.0]) } else { Stroke::new(1.0) };
                    r.stroke_path(&p, &traco, cor);
                }
            }
            _ => c.previa.iter().for_each(|s| Self::linha(r, s, k.previa, false)),
        }
        for g in &c.guias {
            Self::linha(r, g, k.guia, true);
        }
        let (x, y, m) = (c.x, c.y, TAMANHO_DA_MIRA);
        let mira = Path::new(|b| {
            b.move_to(Point::new(x - m, y)).line_to(Point::new(x + m, y)).move_to(Point::new(x, y - m)).line_to(Point::new(x, y + m));
        });
        if let Some(p) = mira {
            r.stroke_path(&p, &Stroke::new(1.0), k.cursor);
        }
        if c.marca {
            if let Some(p) = marca_de_snap(c.snap.as_deref(), x, y) {
                r.stroke_path(&p, &Stroke::new(1.5), k.osnap);
            }
        }
    }

    /// As caixinhas da entrada dinâmica (coordenadas; distância e ângulo), ao lado do cursor.
    fn caixas(&self, r: &mut Renderer, b: Rect, c: &Cursor) {
        let mut linhas = vec![format!("{}  {}", c.texto_x, c.texto_y)];
        if let Some(d) = &c.texto_distancia {
            linhas.push(format!("{} {d}  {} {}", self.textos[0], self.textos[1], c.texto_angulo.as_deref().unwrap_or("")));
        }
        for (i, l) in linhas.iter().enumerate() {
            let tam = r.measure(l, 11.0, Font::DEFAULT, None);
            let caixa = Rect { x: b.x + c.x + 16.0, y: b.y + c.y + 16.0 + i as f32 * 22.0, width: tam.width + 10.0, height: tam.height + 2.0 };
            r.fill_quad(caixa, Some(&pelicano::Background::Color(self.cores.caixa)), Border::default().color(self.cores.previa, 1.0), None);
            r.draw_text(l, 11.0, Font::DEFAULT, self.cores.cursor, Point::new(caixa.x + 5.0, caixa.y + 1.0), None);
        }
    }
}

/// A marca de cada tipo de snap, como no AutoCAD: quadrado, triângulo, círculo, losango, X…
fn marca_de_snap(tipo: Option<&str>, x: f32, y: f32) -> Option<Path> {
    let r = 6.0;
    let p = |a: f32, b: f32| Point::new(x + a, y + b);
    Path::new(|c| {
        match tipo {
            Some("meio") => {
                c.move_to(p(-r, r - 1.0)).line_to(p(r, r - 1.0)).line_to(p(0.0, -r)).close();
            }
            Some("centro") => {
                c.circle(p(0.0, 0.0), r);
            }
            Some("quadrante") => {
                c.move_to(p(0.0, -r - 1.0)).line_to(p(r + 1.0, 0.0)).line_to(p(0.0, r + 1.0)).line_to(p(-r - 1.0, 0.0)).close();
            }
            Some("intersecao") => {
                c.move_to(p(-r, -r)).line_to(p(r, r)).move_to(p(r, -r)).line_to(p(-r, r));
            }
            Some("perpendicular") => {
                c.move_to(p(-r, -r)).line_to(p(-r, r)).line_to(p(r, r)).move_to(p(-r, 0.0)).line_to(p(0.0, 0.0)).line_to(p(0.0, r));
            }
            Some("tangente") => {
                c.circle(p(0.0, 0.0), r - 1.0).move_to(p(-r - 2.0, -r - 1.0)).line_to(p(r + 2.0, -r - 1.0));
            }
            Some("no") => {
                c.circle(p(0.0, 0.0), r).move_to(p(-r, -r)).line_to(p(r, r)).move_to(p(r, -r)).line_to(p(-r, r));
            }
            Some("proximo") => {
                c.move_to(p(-r, -r)).line_to(p(r, -r)).line_to(p(-r, r)).line_to(p(r, r)).close();
            }
            _ => {
                c.rect(Rect { x: x - 5.0, y: y - 5.0, width: 10.0, height: 10.0 });
            }
        }
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    /// A área do desenho aberto como a janela a pinta (PNG), sem o cursor.
    fn capturar(d: &crate::doc::Doc, r: &mut Renderer) -> Vec<u8> {
        let papel = d.estado.aba.is_some();
        let imagens = Imagens::new();
        let area = pelicano::program(Area {
            cena: &d.cena,
            imagens: &imagens,
            arrastados: d.arrastados.as_ref().map(|a| (&a.cena, a.desvio)),
            cursor: None,
            pegas: &[],
            papel: d.papel.na_tela.as_ref(),
            cores: if papel { Cores::do_papel() } else { Cores::do_tema(d.claro) },
            tamanho: d.tamanho(),
            textos: Default::default(),
        });
        let e = pelicano::Element::<crate::app::Msg>::from(area);
        pelicano::capture(&e, d.tamanho(), 1.0, &Theme::dark(), r, None)
    }

    /// Uma linha vermelha e um texto azul, a máscara de 0 a 80, e por cima uma linha verde e um texto amarelo.
    const COM_MASCARA: &str = "0\nLINE\n8\n0\n62\n1\n10\n-40\n20\n20\n11\n120\n21\n20\n0\nTEXT\n8\n0\n62\n5\n10\n10\n20\n30\n40\n12\n1\nHHHH\n\
0\nWIPEOUT\n8\n0\n10\n0\n20\n0\n11\n80\n21\n0\n12\n0\n22\n80\n13\n1\n23\n1\n70\n7\n280\n1\n71\n1\n91\n2\n14\n-0.5\n24\n-0.5\n14\n0.5\n24\n0.5\n\
0\nLINE\n8\n0\n62\n3\n10\n-40\n20\n60\n11\n120\n21\n60\n0\nTEXT\n8\n0\n62\n2\n10\n10\n20\n40\n40\n12\n1\nHHHH\n";

    fn aberto(entidades: &str) -> crate::doc::Doc {
        let mut d = crate::doc::Doc::novo(crate::idioma::para_o_motor(&Default::default()), &crate::config::Config::default(), String::new(), false);
        let dxf = format!("0\nSECTION\n2\nENTITIES\n{entidades}0\nENDSEC\n0\nEOF\n");
        d.motor.ponte.chamar("documento_abrir", dxf.as_bytes()).unwrap();
        d.invalidar();
        d
    }

    /// Quantos pixels vermelhos, verdes, azuis e amarelos a área mostra de `x0` a `x1`.
    fn cores_entre(d: &crate::doc::Doc, x0: f32, x1: f32) -> [usize; 4] {
        let foto = pelicano::Image::from_png(&capturar(d, &mut Renderer::new())).unwrap();
        let mut n = [0; 4];
        for x in x0 as u32..x1 as u32 {
            for y in 0..d.tamanho().height as u32 {
                let [r, g, b, _] = foto.pixel(x, y).unwrap();
                let aceso = [r, g, b].map(|c| c > 170);
                for (i, cor) in [[true, false, false], [false, true, false], [false, false, true], [true, true, false]].into_iter().enumerate() {
                    n[i] += usize::from(aceso == cor);
                }
            }
        }
        n
    }

    #[test]
    fn a_mascara_cobre_o_que_veio_antes_e_deixa_o_que_vem_depois() {
        let mut d = aberto(COM_MASCARA);
        let x = |d: &crate::doc::Doc, x: f64| d.vista.para_tela(feathercad_core::geom::Ponto::novo(x, 0.0)).0 as f32;
        let [vermelho, verde, azul, amarelo] = cores_entre(&d, x(&d, 1.0), x(&d, 79.0));
        assert_eq!((vermelho, azul), (0, 0), "a linha e o texto de antes ficam cobertos");
        assert!(verde > 0 && amarelo > 0, "os de depois aparecem: {verde} {amarelo}");
        assert!(cores_entre(&d, x(&d, -39.0), x(&d, -1.0))[0] > 0, "fora da máscara a linha segue");
        // Na viewport de um layout, igual: a máscara é da cor da folha.
        d.pedir("layout_alternar", serde_json::json!({ "nome": "Layout 1" }));
        let (largura, com) = (d.tamanho().width, |e: &str| {
            let mut d = aberto(e);
            d.pedir("layout_alternar", serde_json::json!({ "nome": "Layout 1" }));
            cores_entre(&d, 0.0, d.tamanho().width)
        });
        let [vermelho, _, azul, amarelo] = cores_entre(&d, 0.0, largura);
        let sem = com(&COM_MASCARA.replace("280\n1", "280\n0"));
        assert_eq!(azul, 0);
        assert!(vermelho > 0 && vermelho < sem[0] && sem[2] > 0 && amarelo > 0, "{vermelho} {amarelo} {sem:?}");
    }

    #[test]
    fn a_mascara_arrastada_cobre_so_onde_esta_e_o_quadro_errado_nao_derruba_o_app() {
        let mut d = aberto(COM_MASCARA);
        let borda = d.vista.para_tela(feathercad_core::geom::Ponto::novo(0.0, 50.0));
        let borda = Point::new(borda.0 as f32, borda.1 as f32);
        let e = d.motor.mouse("clique", &d.vista, f64::from(borda.x) as _, f64::from(borda.y) as _, false).unwrap();
        d.aplicar(e);
        assert_eq!(d.estado.selecionados, 1);
        d.mouse = Some(borda);
        d.area(EventoArea::Apertar(MouseButton::Left, borda, borda, false));
        d.area(EventoArea::Mover(Point::new(borda.x + 10_000.0, borda.y)));
        assert!(d.arrastados.is_some());
        let [vermelho, _, azul, _] = cores_entre(&d, 0.0, d.tamanho().width);
        assert!(vermelho > 0 && azul > 0, "levada para longe, o que ela cobria aparece");
        // Um corte que conta mais segmentos do que há é erro, não pânico.
        let doc = feathercad_core::documento::Documento::default();
        let mut q = feathercad_core::quadro::montar(&doc, &d.vista, None, None, false);
        q.extend([1u32, 0, 9, 0, 0, 0, 0].into_iter().flat_map(u32::to_le_bytes));
        assert!(crate::quadro::ler(&q).is_err());
    }

    #[test]
    fn a_maiuscula_na_tela_tem_a_altura_do_desenho() {
        let mut r = Renderer::new();
        for (base, topo) in [(0, 30.0), (2, 40.0), (3, 50.0)] {
            let t = Texto { x: 40.0, y: 50.0, altura: 20.0, giro: 0.0, largura: 1.0, h: 0, base, cor: 0, conteudo: "H".into() };
            let b = contorno_do_texto(&mut r, &t).unwrap().1.bounds();
            let estreito = contorno_do_texto(&mut r, &Texto { largura: 0.5, ..t.clone() }).unwrap().1.bounds();
            assert!((estreito.width - b.width / 2.0).abs() < 0.1 && estreito.height == b.height, "{estreito:?}");
            assert!((b.height - 20.0).abs() < 0.6 && (b.y - topo).abs() < 1.2, "{base}: {b:?}");
        }
    }

    #[test]
    fn textos_vizinhos_da_mesma_cor_viram_uma_forma_sem_mudar_de_lugar_e_o_comprido_guarda_a_vez() {
        let (a, b) = (Color::WHITE, Color::BLACK);
        let caixa = |x: f32, w: f32| Path::rect(Rect { x, y: 10.0, width: w, height: 5.0 }).unwrap();
        let v = juntar_por_celula([(a, caixa(10.0, 20.0)), (b, caixa(20.0, 20.0)), (a, caixa(100.0, 30.0)), (a, caixa(0.0, 900.0)), (a, caixa(50.0, 5.0)), (a, caixa(700.0, 5.0))].into_iter());
        let v: Vec<_> = v.iter().map(|(c, p)| (*c, p.bounds().x, p.bounds().width, p.segments().count())).collect();
        let n = caixa(0.0, 1.0).segments().count();
        assert_eq!(v, [(a, 10.0, 120.0, 2 * n), (b, 20.0, 20.0, n), (a, 0.0, 900.0, n), (a, 50.0, 5.0, n), (a, 700.0, 5.0, n)]);
    }

    #[test]
    fn as_letras_guardadas_saem_iguais_as_feitas_no_tamanho() {
        let mut r = Renderer::new();
        let parte = parte_da_maiuscula(&mut r);
        for altura in [3.0, 17.0, 240.0] {
            for conteudo in ["CABO 4x16 mm²", "Ação"] {
                let t = Texto { x: 0.0, y: 0.0, altura, giro: 0.0, largura: 1.0, h: 0, base: 0, cor: 0, conteudo: conteudo.into() };
                let b = contorno_do_texto(&mut r, &t).unwrap().1.bounds();
                let corpo = altura / parte;
                let d = r.text_path(conteudo, corpo, Font::DEFAULT, Point::new(0.0, -0.93 * corpo), None).unwrap().bounds();
                let folga = 0.01 * altura + 0.05;
                // O pelicano arredonda a linha de base e cada letra ao pixel; as guardadas ficam no lugar exato.
                assert!([b.x - d.x, b.y - d.y, b.width - d.width].iter().all(|e| e.abs() < 0.5 + folga) && (b.height - d.height).abs() < folga, "{altura} {conteudo}: {b:?} {d:?}");
            }
        }
    }

    /// O contorno de 6 mil textos (2 mil diferentes) a cada passo do zoom: `cargo test --release medir_textos -- --ignored --nocapture`.
    #[test]
    #[ignore = "medição: rode à mão"]
    fn medir_textos_no_zoom() {
        let mut r = Renderer::new();
        r.begin(Size::new(1600.0, 900.0), 1.0, Color::BLACK);
        for passo in 0..5 {
            let altura = 4.0 * 1.2f32.powi(passo);
            let textos: Vec<Texto> = (0..6000).map(|i| Texto { x: (i % 100) as f32 * 16.0, y: (i / 100) as f32 * 15.0, altura, giro: 0.0, largura: 1.0, h: 0, base: 0, cor: 0xFF_FF_FF, conteudo: format!("CABO {} mm2", i % 2000) }).collect();
            let t = std::time::Instant::now();
            let contornos: Vec<_> = textos.iter().filter_map(|t| contorno_do_texto(&mut r, t)).collect();
            let a = t.elapsed();
            let direto = std::time::Instant::now();
            for t in &textos {
                std::hint::black_box((r.measure(&t.conteudo, t.altura / 0.72, Font::DEFAULT, None), r.text_path(&t.conteudo, t.altura / 0.72, Font::DEFAULT, Point::new(t.x, t.y), None)));
            }
            println!("  sem guardar as letras: {:?}", direto.elapsed());
            let t = std::time::Instant::now();
            let juntos = juntar_por_celula(contornos.into_iter());
            println!("altura {altura:.1}: contornos {a:?}, juntar {:?}, {} formas", t.elapsed(), juntos.len());
        }
    }

    #[test]
    fn texto_arrastado_para_dentro_da_area_e_pintado() {
        let area = |dx: f32| Rect { x: -dx, y: 0.0, width: 800.0, height: 600.0 };
        let texto = Rect { x: 900.0, y: 100.0, width: 50.0, height: 20.0 };
        assert!(!toca(area(0.0), texto));
        assert!(toca(area(-120.0), texto), "andou 120 px para a esquerda");
        assert!(!toca(area(-1000.0), texto), "saiu pelo outro lado");
    }
}
